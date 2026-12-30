//! Vega-Lite `encoding.<x|y>.scale` on quantitative position channels.
//!
//! The scale is taken out of the channel before the mark is parsed and applied to the
//! axis of the parsed chart. Views that share a scale merge the properties they set, see
//! [`merge`]. Other scale properties, and scales on discrete or temporal axes, are rejected
//! rather than silently ignored.

use crate::ir::{AxisSpec, ChartSpec, VegaBase, VegaNice, VegaScaleSpec};
use serde_json::{Map, Value};

/// Marks without x and y scales.
const OTHER_MARKS: &[&str] = &["arc", "geoshape"];

/// Scale properties accepted on a position channel.
const SUPPORTED_KEYS: &[&str] = &[
    "domain",
    "domainMin",
    "domainMax",
    "zero",
    "nice",
    "padding",
    "reverse",
    "type",
];

/// The largest `nice` tick count and `padding`.
const MAX_NICE_COUNT: f64 = 1000.0;
const MAX_PADDING: f64 = 10_000.0;

/// The x / y scales of a unit spec, removed from its channels.
#[derive(Debug, Default, PartialEq)]
pub(in crate::frontend) struct PositionScales {
    x: Option<VegaScaleSpec>,
    y: Option<VegaScaleSpec>,
    /// The channel whose values the mark stacks from zero.
    stacked: Option<&'static str>,
}

impl PositionScales {
    /// Take `encoding.x.scale` / `encoding.y.scale` out of a unit spec whose mark this
    /// module handles. Specs with other marks are left alone.
    pub(in crate::frontend) fn take(value: &mut Value) -> Result<Self, String> {
        let mut scales = Self::default();
        let Some(top) = value.as_object_mut() else {
            return Ok(scales);
        };
        if super::read_mark_name(top).is_none_or(|mark| OTHER_MARKS.contains(&mark)) {
            return Ok(scales);
        }
        scales.stacked = stacked_from_zero(top);
        let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
            return Ok(scales);
        };
        for (name, slot) in [("x", &mut scales.x), ("y", &mut scales.y)] {
            let Some(channel) = encoding.get_mut(name).and_then(Value::as_object_mut) else {
                continue;
            };
            let Some(raw) = channel.remove("scale") else {
                continue;
            };
            if raw.is_null() {
                // The values are pixels.
                return Err(format!("encoding.{name}.scale null is not supported yet"));
            }
            *slot = Some(parse_position_scale(&raw, name)?);
            // The chart kind cannot tell a point's nominal or temporal channel from a
            // quantitative one, so check the declared type here.
            if let Some(kind) = channel.get("type").filter(|kind| !kind.is_null())
                && kind.as_str() != Some("quantitative")
            {
                return Err(only_quantitative(name));
            }
        }
        Ok(scales)
    }

    /// Apply the scales to the parsed chart's axes.
    pub(in crate::frontend) fn apply(self, spec: &mut ChartSpec) -> Result<(), String> {
        let numeric = super::axis_defaults::numeric_axes(spec);
        for (channel, scale, numeric, axis) in [
            ("x", self.x, numeric.0, &mut spec.x_axis),
            ("y", self.y, numeric.1, &mut spec.y_axis),
        ] {
            if let Some(vega) = axis.ticks.vega.as_mut() {
                vega.from_zero = numeric && self.stacked == Some(channel);
            }
            let Some(scale) = scale else {
                continue;
            };
            let Some(vega) = axis.ticks.vega.filter(|_| numeric) else {
                return Err(only_quantitative(channel));
            };
            let zero = scale.zero.unwrap_or(match scale.domain {
                Some((first, last)) => first <= 0.0 && last >= 0.0,
                None => axis.begin_at_zero,
            });
            let bounded =
                scale.domain.is_some() || scale.domain_min.is_some() || scale.domain_max.is_some();
            // The bins of a binned channel take the place of its data.
            let bins = axis.min.zip(axis.max).filter(|_| scale.domain.is_none());
            set_scale(axis, scale, zero, vega.nice && !bounded)
                .and_then(|()| bins.map_or(Ok(()), |bins| cover_bins(axis, bins)))
                .map_err(|error| format!("encoding.{channel}.scale {error}"))?;
        }
        super::path::follow_axis(spec);
        Ok(())
    }
}

/// The channel that a bar or area stacks along, as in Vega-Lite's `stack`: by default even
/// marks without a series, unless they are aggregated.
fn stacked_from_zero(top: &Map<String, Value>) -> Option<&'static str> {
    let mark = super::read_mark_name(top)?;
    let encoding = top.get("encoding")?.as_object()?;
    let set = |channel: &str, key: &str| {
        let value = encoding.get(channel)?.get(key)?;
        (!value.is_null()).then_some(value)
    };
    let horizontal = match mark {
        "bar" => {
            let records = top
                .get("data")
                .and_then(|data| data.get("values"))
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .filter_map(Value::as_object);
            // The bar parser reports an invalid `orient`.
            super::bar_is_horizontal(top.get("mark"), encoding, records).ok()?
        }
        "area" => false,
        _ => return None,
    };
    let (channel, dimension, offset) = if horizontal {
        ("x", "y", "yOffset")
    } else {
        ("y", "x", "xOffset")
    };
    let given = |name: &str| encoding.get(name).is_some_and(|channel| !channel.is_null());
    // The `x2` of an area only ends the bins that it goes through the middle of.
    if given("y2") || mark != "area" && given("x2") {
        return None;
    }
    if let Some(stack) = encoding.get(channel)?.get("stack")
        && matches!(stack, Value::Null | Value::Bool(false))
    {
        return None;
    }
    let aggregated = encoding.keys().any(|name| set(name, "aggregate").is_some());
    let series = encoding.keys().any(|name| {
        !matches!(
            name.as_str(),
            "x" | "x2" | "y" | "xOffset" | "yOffset" | "tooltip"
        ) && set(name, "aggregate").is_none()
            && set(name, "field").is_some_and(|field| {
                // Vega-Lite groups the stacks by these.
                Some(field) != set(dimension, "field") && Some(field) != set(offset, "field")
            })
    });
    (series || !aggregated).then_some(channel)
}

const EMPTY_DOMAIN: &str = "domain minimum must be below its maximum, at a finite distance";

fn only_quantitative(channel: &str) -> String {
    format!("encoding.{channel}.scale is only supported on quantitative position channels yet")
}

/// Merge what a view and a later one set on the scale they share, as Vega-Lite does: the
/// first value wins, and a scale covers all explicit domains.
pub(in crate::frontend) fn merge(first: &VegaScaleSpec, second: &VegaScaleSpec) -> VegaScaleSpec {
    VegaScaleSpec {
        domain: match (first.domain, second.domain) {
            (Some(a), Some(b)) if a != b => Some((
                a.0.min(a.1).min(b.0).min(b.1),
                a.0.max(a.1).max(b.0).max(b.1),
            )),
            (a, b) => a.or(b),
        },
        // One domain with zero is enough, even if a bound cuts it off.
        domain_base: match (first.domain, second.domain) {
            (Some(_), Some(_)) if second.domain_base == VegaBase::Zero => VegaBase::Zero,
            (None, _) => second.domain_base,
            _ => first.domain_base,
        },
        domain_min: first.domain_min.or(second.domain_min),
        domain_max: first.domain_max.or(second.domain_max),
        zero: first.zero.or(second.zero),
        nice: first.nice.or(second.nice),
        padding: first.padding.or(second.padding),
        reverse: first.reverse.or(second.reverse),
    }
}

/// Extend the domain to all bins, except where the scale sets a bound.
fn cover_bins(axis: &mut AxisSpec, bins: (f64, f64)) -> Result<(), String> {
    let (mut min, mut max) = bins;
    if axis.begin_at_zero {
        (min, max) = (min.min(0.0), max.max(0.0));
    }
    let (min, max) = (axis.min.unwrap_or(min), axis.max.unwrap_or(max));
    if !(min < max && (max - min).is_finite()) {
        return Err(EMPTY_DOMAIN.into());
    }
    (axis.min, axis.max) = (Some(min), Some(max));
    Ok(())
}

/// Set a numeric scale. `zero` and `nice` stand for the defaults where the scale says
/// nothing, and for a shared scale they are the merged defaults.
pub(in crate::frontend) fn set_scale(
    axis: &mut AxisSpec,
    scale: VegaScaleSpec,
    zero: bool,
    nice: bool,
) -> Result<(), String> {
    let zero = scale.zero.unwrap_or(zero);
    axis.begin_at_zero = zero;
    (axis.min, axis.max) = (scale.domain_min, scale.domain_max);
    let mut flipped = false;
    if let Some((mut first, mut last)) = scale.domain {
        // Vega's order: zero, then the bounds.
        if zero {
            first = first.min(0.0);
            last = last.max(0.0);
        }
        first = scale.domain_min.unwrap_or(first);
        last = scale.domain_max.unwrap_or(last);
        flipped = first > last;
        (axis.min, axis.max) = (Some(first.min(last)), Some(first.max(last)));
    }
    if let (Some(min), Some(max)) = (axis.min, axis.max)
        && !(min < max && (max - min).is_finite())
    {
        return Err(EMPTY_DOMAIN.into());
    }
    axis.ticks.reverse = scale.reverse.unwrap_or(false) != flipped;
    if let Some(vega) = axis.ticks.vega.as_mut() {
        // Vega-Lite's `domainHasZero`.
        vega.base = match scale.domain {
            _ if zero => VegaBase::Zero,
            None => VegaBase::ZeroOrLower,
            Some(_) if flipped && scale.domain_base == VegaBase::Lower => VegaBase::Upper,
            Some(_) => scale.domain_base,
        };
        (vega.nice, vega.nice_count) = match scale.nice {
            None => (nice, None),
            Some(VegaNice::Off) => (false, None),
            Some(VegaNice::Count(count)) => (true, Some(count)),
        };
        vega.padding = scale.padding.unwrap_or(0.0);
    }
    axis.ticks.vega_scale = Some(Box::new(scale));
    Ok(())
}

fn parse_position_scale(raw: &Value, channel: &str) -> Result<VegaScaleSpec, String> {
    let path = format!("encoding.{channel}.scale");
    let Value::Object(scale) = raw else {
        return Err(format!("{path} must be an object"));
    };
    for key in scale.keys() {
        if !SUPPORTED_KEYS.contains(&key.as_str()) {
            return Err(format!(
                "{path}.{} is not supported yet",
                crate::temporal::bounded_error_fragment(key)
            ));
        }
    }
    let read = |key: &str| scale.get(key).filter(|value| !value.is_null());
    let number = |key: &str| finite(scale, key, &path);
    let boolean = |key: &str| {
        read(key)
            .map(|value| {
                value
                    .as_bool()
                    .ok_or_else(|| format!("{path}.{key} must be a boolean"))
            })
            .transpose()
    };
    let domain = match read("domain") {
        None => None,
        Some(Value::Array(bounds)) => {
            let bounds: Vec<f64> = bounds
                .iter()
                .filter_map(|bound| bound.as_f64().filter(|value| value.is_finite()))
                .take(bounds.len().min(3))
                .collect();
            match bounds[..] {
                [first, last] if scale["domain"].as_array().map(Vec::len) == Some(2) => {
                    Some((first, last))
                }
                _ => return Err(format!("{path}.domain must be two finite numbers")),
            }
        }
        Some(Value::String(_)) => {
            return Err(format!(
                "{path}.domain \"unaggregated\" is not supported yet"
            ));
        }
        Some(_) => return Err(format!("{path}.domain must be an array of two numbers")),
    };
    let nice = match read("nice") {
        None => None,
        Some(Value::Bool(true)) => Some(VegaNice::Count(10.0)),
        Some(Value::Bool(false)) => Some(VegaNice::Off),
        Some(Value::Number(count)) => match count.as_f64() {
            // Vega reads 0 as false.
            Some(0.0) => Some(VegaNice::Off),
            Some(count) if (0.0..=MAX_NICE_COUNT).contains(&count) => Some(VegaNice::Count(count)),
            _ => {
                return Err(format!(
                    "{path}.nice must be a number of ticks from 0 to {MAX_NICE_COUNT}"
                ));
            }
        },
        Some(_) => {
            return Err(format!(
                "{path}.nice must be a boolean or a number of ticks"
            ));
        }
    };
    let padding = number("padding")?;
    if padding.is_some_and(|padding| !(0.0..=MAX_PADDING).contains(&padding)) {
        return Err(format!("{path}.padding must be from 0 to {MAX_PADDING}"));
    }
    match read("type") {
        None => {}
        Some(Value::String(kind)) if kind == "linear" => {}
        Some(Value::String(kind)) => {
            return Err(format!(
                "{path}.type {} is not supported yet",
                crate::temporal::bounded_error_fragment(kind)
            ));
        }
        Some(_) => return Err(format!("{path}.type must be a string")),
    }
    Ok(VegaScaleSpec {
        domain,
        domain_base: match domain {
            Some((first, last)) if first <= 0.0 && last >= 0.0 => VegaBase::Zero,
            Some(_) => VegaBase::Lower,
            None => VegaBase::default(),
        },
        domain_min: number("domainMin")?,
        domain_max: number("domainMax")?,
        zero: boolean("zero")?,
        nice,
        padding,
        reverse: boolean("reverse")?,
    })
}

fn finite(scale: &Map<String, Value>, key: &str, path: &str) -> Result<Option<f64>, String> {
    match scale.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|number| number.is_finite())
            .map(Some)
            .ok_or_else(|| format!("{path}.{key} must be a finite number")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(scale: Value) -> Result<VegaScaleSpec, String> {
        parse_position_scale(&scale, "y")
    }

    #[test]
    fn parses_domains_zero_and_type() {
        assert_eq!(
            parse(json!({"domain": [100, 0], "nice": 5, "padding": 3})).unwrap(),
            VegaScaleSpec {
                domain: Some((100.0, 0.0)),
                domain_base: VegaBase::Lower,
                nice: Some(VegaNice::Count(5.0)),
                padding: Some(3.0),
                ..VegaScaleSpec::default()
            }
        );
        assert_eq!(
            parse(json!({"domainMax": 10, "zero": true, "nice": false, "reverse": true})).unwrap(),
            VegaScaleSpec {
                domain_max: Some(10.0),
                zero: Some(true),
                nice: Some(VegaNice::Off),
                reverse: Some(true),
                ..VegaScaleSpec::default()
            }
        );
        assert_eq!(
            parse(json!({"type": "linear", "domain": null})).unwrap(),
            VegaScaleSpec::default()
        );
    }

    #[test]
    fn rejects_unsupported_or_invalid_scales() {
        for scale in [
            json!({"reverse": 1}),
            json!({"nice": "month"}),
            json!({"nice": -1}),
            json!({"padding": -1}),
            json!({"clamp": true}),
            json!({"type": "sqrt"}),
            json!({"domain": [0]}),
            json!({"domain": [0, 1, 2]}),
            json!({"domain": ["a", "b"]}),
            json!({"domain": "unaggregated"}),
            json!({"domainMin": "0"}),
            json!({"zero": "yes"}),
            json!({"type": "log"}),
            json!(3),
        ] {
            assert!(parse(scale.clone()).is_err(), "{scale}");
        }
    }
}
