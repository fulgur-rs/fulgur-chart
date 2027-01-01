//! Scales that sort numbers into classes: `quantize`, `quantile` and `threshold`.
//!
//! A class has one color, size or opacity. `quantize` cuts the domain into classes of one
//! length, `quantile` into classes with as many numbers each, and `threshold` where the spec
//! says. The legend shows the classes: a bar of blocks for a color alone, or symbols.

use crate::ir::{VegaClasses, VegaNumberBins};
use serde_json::{Map, Value};
use std::rc::Rc;

/// The colors of a scheme that classes take when the spec gives no other count, as in Vega.
const DEFAULT_COLORS: usize = 5;

/// The most bounds that a scale can list.
const MAX_LISTED: usize = 10_000;

/// The key of a scale of quantiles for its bounds and the ends of its numbers, which only the
/// whole of the views that share it decide.
pub(super) const QUANTILES_KEY: &str = "\u{0}quantiles";

/// How a scale makes its classes.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ClassRule {
    Quantize,
    /// Over these numbers, in ascending order, once they are known.
    Quantile(Option<Rc<Vec<f64>>>),
    /// At these numbers, or at the ends of the domain.
    Threshold(Option<Rc<Vec<f64>>>),
    /// From each of these numbers to the next one.
    Bins(Rc<Vec<f64>>),
}

fn name_of(scale: &Map<String, Value>) -> Option<&str> {
    let name = scale.get("type").and_then(Value::as_str);
    name.filter(|name| matches!(*name, "quantize" | "quantile" | "threshold" | "bin-ordinal"))
}

impl ClassRule {
    /// The rule of `scale` if it is one of classes. `path` is for errors.
    pub(super) fn parse(scale: &Map<String, Value>, path: &str) -> Result<Option<Self>, String> {
        let Some(name) = name_of(scale) else {
            return Ok(None);
        };
        if name == "bin-ordinal" {
            let edges = scale.get(super::color_bins::EDGES_KEY).and_then(numbers_of);
            let edges = edges.filter(|edges| edges.len() > 1);
            return match edges {
                Some(edges) => Ok(Some(Self::Bins(Rc::new(edges)))),
                None => Err(format!("{path}.type \"bin-ordinal\" needs a bin")),
            };
        }
        let given = scale.get("domain").filter(|domain| !domain.is_null());
        if name == "quantize" {
            let falls = |domain: &Value| {
                let end = |index: usize| domain.get(index)?.as_f64();
                end(0).zip(end(1)).is_some_and(|(first, last)| last < first)
            };
            if given.is_some_and(falls) {
                return Err(format!("{path}.domain must be in ascending order"));
            }
            return Ok(Some(Self::Quantize));
        }
        let numbers = given.map(|domain| {
            domain
                .as_array()
                .filter(|domain| (1..=MAX_LISTED).contains(&domain.len()))
                .and_then(|domain| {
                    let finite = |value: &Value| value.as_f64().filter(|value| value.is_finite());
                    domain.iter().map(finite).collect::<Option<Vec<f64>>>()
                })
                .ok_or_else(|| format!("{path}.domain must list 1 to {MAX_LISTED} numbers"))
        });
        let mut numbers = numbers.transpose()?;
        if name == "quantile" {
            if let Some(numbers) = &mut numbers {
                numbers.sort_by(f64::total_cmp);
            }
            return Ok(Some(Self::Quantile(numbers.map(Rc::new))));
        }
        if let Some(numbers) = &numbers
            && numbers.windows(2).any(|pair| pair[1] < pair[0])
        {
            return Err(format!("{path}.domain must be in ascending order"));
        }
        Ok(Some(Self::Threshold(numbers.map(Rc::new))))
    }

    /// Whether `scale.domain` lists the numbers of this rule and not two ends.
    pub(super) fn lists_domain(&self) -> bool {
        !matches!(self, Self::Quantize)
    }

    pub(super) fn is_binned(&self) -> bool {
        matches!(self, Self::Bins(_))
    }

    /// Whether the numbers of the field are still to come.
    pub(super) fn needs_numbers(&self) -> bool {
        matches!(self, Self::Quantile(None))
    }

    /// Views that share a scale agree on its classes. `rules` are those of their fields of
    /// numbers.
    pub(super) fn check_shared<'a>(
        rules: impl Iterator<Item = Option<&'a Self>>,
    ) -> Result<(), String> {
        let mut rules = rules.peekable();
        let Some(first) = rules.peek().copied() else {
            return Ok(());
        };
        let is_binned = first.is_some_and(Self::is_binned);
        if rules.any(|rule| rule != first) {
            if is_binned {
                return Err(
                    "encoding.color.bin makes different bins in views that share the scale: give \
                     them the same step and extent, or resolve the scale as independent"
                        .into(),
                );
            }
            return Err(
                "encoding.color.scale differs between views that share the scale: give them the \
                 same type and domain, or resolve the scale as independent"
                    .into(),
            );
        }
        Ok(())
    }

    /// How many colors of a scheme the classes take.
    pub(super) fn color_count(&self, given: Option<usize>) -> usize {
        match self {
            Self::Threshold(bounds) => bounds.as_ref().map_or(2, |bounds| bounds.len()) + 1,
            Self::Bins(edges) => edges.len() - 1,
            _ => given.unwrap_or(DEFAULT_COLORS),
        }
    }

    /// `count` classes over `domain`.
    pub(super) fn classes(&self, count: usize, domain: (f64, f64)) -> VegaClasses {
        let count = count.max(1);
        match self {
            Self::Quantize => {
                let (first, last) = domain;
                let share = |index: usize| {
                    let place = index as f64 / count as f64;
                    let exact =
                        (index as f64 * last + (count - index) as f64 * first) / count as f64;
                    // Large numbers must not overflow.
                    if exact.is_finite() {
                        exact
                    } else {
                        first * (1.0 - place) + last * place
                    }
                };
                VegaClasses {
                    bounds: (1..count).map(share).collect(),
                    span: domain,
                    distance: Some(last - first),
                    drops_single_labels: false,
                    is_binned: false,
                }
            }
            Self::Quantile(numbers) => {
                let ends = [domain.0, domain.1];
                let numbers = numbers.as_ref().map_or(&ends[..], |numbers| numbers);
                let bounds: Vec<f64> = (1..count)
                    .map(|index| quantile(numbers, index as f64 / count as f64))
                    .collect();
                quantile_classes(
                    bounds,
                    (numbers[0], numbers[numbers.len().saturating_sub(1)]),
                )
            }
            Self::Threshold(bounds) => {
                let ends = [domain.0, domain.1];
                let bounds = bounds.as_ref().map_or(&ends[..], |bounds| bounds).to_vec();
                let (first, last) = (bounds[0], bounds[bounds.len() - 1]);
                // The first and the last class are as long as the others are on average.
                let room = match bounds.len() - 1 {
                    0 => 0.1,
                    inner => last / inner as f64 - first / inner as f64,
                };
                VegaClasses {
                    bounds,
                    span: (first - room, last + room),
                    distance: None,
                    drops_single_labels: true,
                    is_binned: false,
                }
            }
            Self::Bins(edges) => {
                let last = edges.len() - 1;
                VegaClasses {
                    bounds: edges[1..last].to_vec(),
                    span: (edges[0], edges[last]),
                    distance: None,
                    drops_single_labels: false,
                    is_binned: true,
                }
            }
        }
    }
}

fn quantile_classes(bounds: Vec<f64>, span: (f64, f64)) -> VegaClasses {
    // The labels tell the closest bounds apart.
    let distance = match bounds[..] {
        [] => None,
        [bound] => Some(bound.abs()),
        _ => bounds
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .reduce(f64::min),
    };
    VegaClasses {
        bounds,
        span,
        distance,
        drops_single_labels: true,
        is_binned: false,
    }
}

/// The quantile at `share` of the ascending `numbers`, as in d3.
fn quantile(numbers: &[f64], share: f64) -> f64 {
    let place = (numbers.len() - 1) as f64 * share;
    let index = place.floor() as usize;
    let first = numbers[index];
    let next = numbers.get(index + 1).copied().unwrap_or(first);
    first + (next - first) * (place - index as f64)
}

/// The classes and their values of the `scale` of a channel of numbers, if it has some.
/// `values` are the numbers of the field, `domain` their ends, and `range` the default one.
pub(super) fn number_classes(
    scale: &Map<String, Value>,
    path: &str,
    values: &[f64],
    domain: (f64, f64),
    default_range: impl Fn(usize) -> Vec<f64>,
) -> Result<Option<(VegaClasses, Vec<f64>)>, String> {
    let Some(rule) = ClassRule::parse(scale, path)? else {
        return Ok(None);
    };
    let range = match scale.get("range").filter(|range| !range.is_null()) {
        None => default_range(number_count(&rule)),
        Some(range) => numbers_of(range)
            .filter(|range| (1..=MAX_LISTED).contains(&range.len()))
            .ok_or_else(|| format!("{path}.range must be an array of numbers"))?,
    };
    if let Some(known) = scale.get(QUANTILES_KEY).and_then(numbers_of)
        && let [first, bounds @ .., last] = &known[..]
    {
        let classes = quantile_classes(bounds.to_vec(), (*first, *last));
        return Ok(Some((classes, range)));
    }
    let rule = if rule.needs_numbers() {
        let mut numbers: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
        numbers.sort_by(f64::total_cmp);
        ClassRule::Quantile(Some(Rc::new(numbers)).filter(|numbers| !numbers.is_empty()))
    } else {
        rule
    };
    let classes = rule.classes(range.len(), domain);
    Ok(Some((classes, range)))
}

/// The bins between `edges` that a legend names: those within the domain of their scale, like
/// `configureBins` of vega-encode. A domain that runs down holds none.
pub(super) fn bins_within(edges: &Value, ends: (f64, f64)) -> VegaNumberBins {
    let mut edges = numbers_of(edges).unwrap_or_default();
    if let [first, second, ..] = edges[..]
        && let Some(last) = edges.last().copied()
        && (first < ends.0 || last > ends.1)
    {
        let step = second - first;
        let start = if first < ends.0 {
            step * (ends.0 / step).ceil()
        } else {
            first
        };
        let stop = if last > ends.1 {
            step * (ends.1 / step).floor()
        } else {
            last
        };
        // The bins are no more than those that were there.
        let count = ((stop + step / 2.0 - start) / step).ceil().max(0.0);
        let count = (count as usize).min(edges.len());
        edges = (0..count)
            .map(|index| start + index as f64 * step)
            .collect();
    }
    VegaNumberBins { edges, ends }
}

/// How many sizes the classes of `rule` have by default.
fn number_count(rule: &ClassRule) -> usize {
    match rule {
        ClassRule::Threshold(_) => rule.color_count(None),
        // `config.scale.quantileCount` and `quantizeCount`.
        _ => 4,
    }
}

fn numbers_of(value: &Value) -> Option<Vec<f64>> {
    let finite = |value: &Value| value.as_f64().filter(|value| value.is_finite());
    value.as_array()?.iter().map(finite).collect()
}

/// Write the quantiles that views share into the scales of their `channel`. `numbers` are
/// those of all views in ascending order.
pub(in crate::frontend) fn write_quantiles(
    encodings: &mut [&mut Map<String, Value>],
    channel: &str,
    numbers: &[f64],
) {
    if numbers.is_empty() {
        return;
    }
    for encoding in encodings {
        let Some(scale) = encoding
            .get_mut(channel)
            .and_then(|definition| definition.get_mut("scale")?.as_object_mut())
        else {
            continue;
        };
        let count = match scale.get("range").and_then(Value::as_array) {
            Some(range) => range.len(),
            None if channel == "size" => 4,
            None => 2,
        };
        let bounds = (1..count).map(|index| quantile(numbers, index as f64 / count as f64));
        let ends = (numbers[0], numbers[numbers.len() - 1]);
        let known: Vec<f64> = std::iter::once(ends.0)
            .chain(bounds)
            .chain([ends.1])
            .collect();
        scale.insert(QUANTILES_KEY.into(), known.into());
    }
}

/// Whether the scale of `channel` in `encoding` waits for the numbers of all views.
pub(in crate::frontend) fn has_open_quantiles(
    encoding: &Map<String, Value>,
    channel: &str,
) -> bool {
    let scale = encoding
        .get(channel)
        .and_then(|definition| definition.get("scale")?.as_object());
    scale.is_some_and(|scale| {
        name_of(scale) == Some("quantile") && scale.get("domain").is_none_or(Value::is_null)
    })
}

/// Whether the quantiles of the scale of `channel` are written into it.
pub(super) fn has_quantiles(encoding: &Map<String, Value>, channel: &str) -> bool {
    let scale = encoding
        .get(channel)
        .and_then(|definition| definition.get("scale"));
    scale.is_some_and(|scale| scale.get(QUANTILES_KEY).is_some())
}

/// The numbers of the field of `channel` in the records of `unit`.
pub(in crate::frontend) fn numbers_in(unit: &Value, channel: &str) -> Vec<f64> {
    let field = unit
        .get("encoding")
        .and_then(|encoding| encoding.get(channel)?.get("field")?.as_str());
    let rows = unit
        .get("data")
        .and_then(|data| data.get("values")?.as_array());
    let Some((field, rows)) = field.zip(rows) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| match row.get(field)? {
            // Colors of paths may keep their text (vegalite_numbers.rs).
            Value::String(text) => super::numbers::number(text)?.as_f64(),
            value => value.as_f64(),
        })
        .filter(|value| value.is_finite())
        .collect()
}

/// Vega-Lite takes the legend of classes for one of symbols, so that the options for a color
/// bar only count in `config.legend`, although Vega draws a bar.
pub(super) fn drop_bar_options(node: &mut Value, depth: usize) {
    if depth > super::mark_config::MAX_DEPTH {
        return;
    }
    let Some(object) = node.as_object_mut() else {
        return;
    };
    if let Some(Value::Object(encoding)) = object.get_mut("encoding") {
        for channel in ["color", "fill", "stroke"] {
            let Some(Value::Object(definition)) = encoding.get_mut(channel) else {
                continue;
            };
            let is_classed = definition
                .get("scale")
                .and_then(Value::as_object)
                .is_some_and(|scale| name_of(scale).is_some());
            if let Some(Value::Object(legend)) = definition.get_mut("legend").filter(|_| is_classed)
            {
                legend.retain(|key, _| !key.starts_with("gradient"));
            }
        }
    }
    for key in super::mark_config::VIEWS {
        match object.get_mut(key) {
            Some(Value::Array(views)) => {
                for view in views {
                    drop_bar_options(view, depth + 1);
                }
            }
            Some(view) => drop_bar_options(view, depth + 1),
            None => {}
        }
    }
}
