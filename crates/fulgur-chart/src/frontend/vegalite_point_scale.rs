//! Discrete and temporal positions on Vega-Lite `point`, `circle` and `square` marks.
//!
//! The scatter layout draws numeric positions. A nominal or ordinal `x` / `y` becomes a
//! point scale: each record's value is replaced by its category index, and the axis
//! labels those indexes (padding 0.5, as Vega-Lite's point scale). A temporal `x` / `y`
//! becomes a time axis over the records' Unix milliseconds. A binned `x` / `y` draws each
//! record in the middle of its bin, on an axis from the first bin to the last.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::sort;
use crate::ir::{ChartSpec, ScaleKind, TimeOptions};

/// What [`take_point_axes`] rewrote, to finish on the parsed chart.
#[derive(Debug, Default)]
pub(super) struct PointAxes {
    x: Option<PointAxis>,
    y: Option<PointAxis>,
    /// The bins behind a rewritten x.
    pub(super) x_bins: Option<BinFields>,
}

/// The fields with the start and the end of each record's bin.
#[derive(Debug)]
pub(super) struct BinFields {
    start: String,
    end: String,
}

impl BinFields {
    /// Where the mark of `record` stands.
    pub(super) fn middle(&self, record: &Map<String, Value>) -> Option<f64> {
        let number = |field: &str| record.get(field).and_then(Value::as_f64);
        Some(number(&self.start)? / 2.0 + number(&self.end)? / 2.0)
    }
}

#[derive(Debug)]
enum PointAxis {
    Discrete(Vec<String>),
    Temporal,
    Binned {
        bins: Bins,
        /// `bin` cut them here, rather than the data itself.
        derived: bool,
    },
}

/// The bins of a channel, as far as records are in them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bins {
    pub(super) extent: (f64, f64),
    /// The smallest bin.
    pub(super) step: Option<f64>,
}

impl Bins {
    /// All the bins that `bin` cut the data into, from the end channel it derived.
    pub(super) fn derived(end: &Map<String, Value>) -> Option<Self> {
        let (extent, step) = super::bin::derived_range(end)?;
        Some(Self {
            extent,
            step: Some(step),
        })
    }

    fn of<'a>(
        records: impl Iterator<Item = &'a Map<String, Value>>,
        start: &str,
        end: &str,
    ) -> Option<Self> {
        let mut bins: Option<Self> = None;
        for record in records {
            let [Some(start), Some(end)] =
                [start, end].map(|field| record.get(field).and_then(Value::as_f64))
            else {
                continue;
            };
            let (low, high) = (start.min(end), start.max(end));
            let width = Some(high - low).filter(|width| *width > 0.0);
            let known = bins.get_or_insert(Self {
                extent: (low, high),
                step: width,
            });
            known.extent = (known.extent.0.min(low), known.extent.1.max(high));
            known.step = match (known.step, width) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        }
        bins
    }
}

/// The ends of a channel with `bin: "binned"`: its field and that of the second channel.
fn bin_ends<'a>(encoding: &'a Map<String, Value>, channel: &str) -> Option<(&'a str, &'a str)> {
    let start = encoding.get(channel)?.as_object()?;
    let end = encoding.get(&format!("{channel}2"))?.as_object()?;
    (start.get("bin")?.as_str()? == "binned")
        .then_some((start.get("field")?.as_str()?, end.get("field")?.as_str()?))
}

/// Forget the bins of a point-like unit, for the strict check of composed views.
pub(in crate::frontend) fn strip_bins(value: &mut Value) {
    let channels = value.as_object().map_or(&[][..], binned_channels);
    let Some(encoding) = value.get_mut("encoding").and_then(Value::as_object_mut) else {
        return;
    };
    for channel in channels {
        if bin_ends(encoding, channel).is_some() {
            forget_bin(encoding, channel);
        }
    }
}

fn forget_bin(encoding: &mut Map<String, Value>, channel: &str) {
    encoding.remove(&format!("{channel}2"));
    if let Some(definition) = encoding.get_mut(channel).and_then(Value::as_object_mut) {
        definition.remove("bin");
    }
}

/// The position channels on which the mark stands in the middle of its bins.
fn binned_channels(top: &Map<String, Value>) -> &'static [&'static str] {
    match super::read_mark_name(top) {
        Some("point" | "circle" | "square") => &["x", "y"],
        Some("line" | "trail") => &["x"],
        Some("area") if !super::is_ranged_area(top) => &["x"],
        _ => &[],
    }
}

/// Rewrite the discrete and temporal `x` / `y` channels of a point-like unit into the
/// numeric positions the scatter layout draws.
pub(super) fn take_point_axes(
    top: &mut Map<String, Value>,
    limits: &crate::guard::InputLimits,
) -> Result<PointAxes, String> {
    let positions = matches!(
        super::read_mark_name(top),
        Some("point" | "circle" | "square" | "text")
    );
    let binned_channels = binned_channels(top);
    if !positions && binned_channels.is_empty() {
        return Ok(PointAxes::default());
    }
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(PointAxes::default());
    };
    let orders = sort::CategoryOrders::from_encoding(encoding, None)?;
    let mut plans = Vec::new();
    let mut binned = Vec::new();
    for channel in ["x", "y"] {
        if binned_channels.contains(&channel)
            && let Some((start, end)) = bin_ends(encoding, channel)
        {
            let derived = encoding[channel]
                .as_object()
                .zip(encoding[&format!("{channel}2")].as_object())
                .is_some_and(|(start, end)| super::bin::is_derived_end(start, end));
            // All the bins where `bin` cut the data, else those with a record.
            let range = encoding[&format!("{channel}2")]
                .as_object()
                .and_then(Bins::derived);
            binned.push((channel, start.to_owned(), end.to_owned(), derived, range));
            continue;
        }
        if !positions {
            // The other channels of a path are read by its own parser.
            continue;
        }
        let Some(definition) = encoding.get(channel).and_then(Value::as_object) else {
            continue;
        };
        let Some(field) = definition.get("field").and_then(Value::as_str) else {
            continue;
        };
        if definition.contains_key("aggregate") || definition.contains_key("bin") {
            continue;
        }
        match definition.get("type").and_then(Value::as_str) {
            Some("nominal" | "ordinal") => plans.push((channel, field.to_owned(), true)),
            Some("temporal") => plans.push((channel, field.to_owned(), false)),
            _ => {}
        }
    }
    if plans.is_empty() && binned.is_empty() {
        return Ok(PointAxes::default());
    }

    let records: Vec<Map<String, Value>> = match top.get("data").and_then(|data| data.get("values"))
    {
        Some(Value::Array(rows)) => rows
            .iter()
            .filter_map(|row| row.as_object().cloned())
            .collect(),
        _ => Vec::new(),
    };
    let mut axes = PointAxes::default();
    let mut rewrites: Vec<(&str, String, String, Rewrite)> = Vec::new();
    for (channel, start, end, derived, range) in binned {
        let bins = range.or_else(|| Bins::of(records.iter(), &start, &end));
        let target = synthetic_field(&records, channel);
        if let Some(bins) = bins {
            let axis = PointAxis::Binned { bins, derived };
            match channel {
                "x" => axes.x = Some(axis),
                _ => axes.y = Some(axis),
            }
        }
        if channel == "x" {
            axes.x_bins = Some(BinFields {
                start: start.clone(),
                end: end.clone(),
            });
        }
        rewrites.push((
            channel,
            start.clone(),
            target,
            Rewrite::Middle(BinFields { start, end }),
        ));
    }
    for (channel, field, discrete) in plans {
        // Write positions to a field of their own: `color`, `text` or the other position
        // channel may read the same field and must still see the original values.
        let target = synthetic_field(&records, channel);
        let axis = if discrete {
            let mut labels = orders.channel_categories(channel, &records, Some(&field));
            if channel == "y" {
                // Vega-Lite's y point scale runs top-down, so the first category is drawn at
                // the top; the scatter layout's y grows upwards.
                labels.reverse();
            }
            crate::guard::validate_point_labels(channel, &labels, limits)?;
            let indexes = labels
                .iter()
                .enumerate()
                .map(|(index, label)| (label.clone(), index))
                .collect();
            rewrites.push((channel, field, target, Rewrite::Index(indexes)));
            PointAxis::Discrete(labels)
        } else {
            rewrites.push((channel, field, target, Rewrite::Millis));
            PointAxis::Temporal
        };
        match channel {
            "x" => axes.x = Some(axis),
            _ => axes.y = Some(axis),
        }
    }

    if let Some(Value::Array(rows)) = top.get_mut("data").and_then(|data| data.get_mut("values")) {
        for (row_index, row) in rows.iter_mut().enumerate() {
            let Some(row) = row.as_object_mut() else {
                continue;
            };
            for (_, field, target, rewrite) in &rewrites {
                let Some(value) = row
                    .get(field.as_str())
                    .filter(|value| !value.is_null())
                    .cloned()
                else {
                    continue;
                };
                let number = match rewrite {
                    Rewrite::Index(indexes) => {
                        let label = super::field_category(row, Some(field.as_str()));
                        indexes.get(label.as_str()).map(|index| *index as f64)
                    }
                    Rewrite::Middle(bins) => bins.middle(row),
                    Rewrite::Millis => Some(temporal_millis(&value, field, row_index)?),
                };
                if let Some(number) = number.and_then(serde_json::Number::from_f64) {
                    row.insert(target.clone(), Value::Number(number));
                }
            }
        }
    }
    if let Some(Value::Object(encoding)) = top.get_mut("encoding") {
        for (channel, _, target, rewrite) in &rewrites {
            if matches!(rewrite, Rewrite::Middle(_)) {
                forget_bin(encoding, channel);
            }
            if let Some(Value::Object(definition)) = encoding.get_mut(*channel) {
                definition.insert("field".into(), Value::from(target.as_str()));
                definition.insert("type".into(), Value::from("quantitative"));
                // The index stands in for the category: its own sort is already applied.
                definition.remove("sort");
            }
        }
    }
    Ok(axes)
}

/// A field name no record uses, holding a channel's numeric positions.
fn synthetic_field(records: &[Map<String, Value>], channel: &str) -> String {
    let mut name = format!("__fulgur_{channel}_position");
    while records.iter().any(|record| record.contains_key(&name)) {
        name.push('_');
    }
    name
}

enum Rewrite {
    /// Category label to its index on the point scale.
    Index(HashMap<String, usize>),
    /// The middle of the bin.
    Middle(BinFields),
    Millis,
}

fn temporal_millis(value: &Value, field: &str, row: usize) -> Result<f64, String> {
    crate::temporal::vega_millis(field, value)
        .map(|millis| millis as f64)
        .map_err(|error| format!("data.values[{row}].{field}: {error}"))
}

impl PointAxes {
    /// Label the rewritten axes of the parsed chart.
    pub(super) fn apply(&mut self, spec: &mut ChartSpec) {
        for (axis, plan) in [
            (&mut spec.x_axis, &mut self.x),
            (&mut spec.y_axis, &mut self.y),
        ] {
            match plan {
                Some(PointAxis::Binned { bins, .. }) => {
                    axis.begin_at_zero = false;
                    axis.min = Some(bins.extent.0);
                    axis.max = Some(bins.extent.1);
                    // Like Vega-Lite's axis.tickMinStep.
                    axis.ticks.step_size = bins.step;
                }
                Some(PointAxis::Discrete(labels)) => {
                    axis.ticks.point_labels = std::mem::take(labels);
                    axis.begin_at_zero = false;
                    axis.min = None;
                    axis.max = None;
                    // Vega-Lite draws no grid on a discrete axis.
                    axis.grid.display = false;
                }
                Some(PointAxis::Temporal) => {
                    axis.scale_kind = ScaleKind::Time;
                    axis.time.get_or_insert_with(TimeOptions::default);
                    axis.begin_at_zero = false;
                }
                None => {}
            }
        }
    }

    /// Finish binned axes after the look of the axes: they have no grid, and their labels
    /// are as precise as bins need.
    pub(super) fn finish(&self, spec: &mut ChartSpec) {
        for (axis, plan) in [(&mut spec.x_axis, &self.x), (&mut spec.y_axis, &self.y)] {
            if let Some(PointAxis::Binned { derived, bins, .. }) = plan {
                axis.grid.display = false;
                if let Some(vega) = axis.ticks.vega.as_mut() {
                    vega.binned = *derived;
                    vega.bins = derived.then_some(bins.extent);
                }
            }
        }
    }
}
