//! Vega-Lite `config.scale`: the defaults of the scales.
//!
//! Like in Vega-Lite, only the `config` of the whole spec counts, and a scale uses its
//! members for the properties that no view sets.

use crate::ir::{VegaBandConfig, VegaImplicitScale};
use serde_json::{Map, Value};

/// The ends of the ranges of scales of numbers, where `config` sets them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct NumberRanges {
    pub(super) opacity: [Option<f64>; 2],
    /// Those of point, circle and square marks.
    pub(super) size: [Option<f64>; 2],
    /// Of strokes, trails, lines and rules.
    pub(super) width: [Option<f64>; 2],
    /// Of bars and ticks.
    band: [Option<f64>; 2],
    font: [Option<f64>; 2],
}

/// The largest size, width or font size of `config.scale`.
const MAX_NUMBER: f64 = 1e6;

/// The defaults of the scales of a spec.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::frontend) struct ScaleConfig {
    bands: VegaBandConfig,
    continuous_padding: Option<f64>,
    clamp: Option<bool>,
    reverse_x: Option<bool>,
    zero: Option<bool>,
    numbers: NumberRanges,
    /// Strict mode does not leave out what continuous scales cannot do yet.
    strict: bool,
}

impl ScaleConfig {
    /// Take the defaults out of a whole spec. Only `strict` rejects members for other
    /// channels, as anywhere in `config`.
    pub(in crate::frontend) fn take(value: &mut Value, strict: bool) -> Result<Self, String> {
        let mut defaults = Self {
            strict,
            ..Self::default()
        };
        let Some(Value::Object(config)) = value.get_mut("config") else {
            return Ok(defaults);
        };
        let emptied = match config.get_mut("scale") {
            None => return Ok(defaults),
            Some(Value::Null) => true,
            Some(Value::Object(scale)) => {
                let bands = &mut defaults.bands;
                for (key, slot) in [
                    ("bandPaddingInner", &mut bands.inner),
                    ("bandPaddingOuter", &mut bands.outer),
                    ("barBandPaddingInner", &mut bands.bar_inner),
                    ("rectBandPaddingInner", &mut bands.rect_inner),
                    ("tickBandPaddingInner", &mut bands.tick_inner),
                    ("bandWithNestedOffsetPaddingInner", &mut bands.nested_inner),
                    ("bandWithNestedOffsetPaddingOuter", &mut bands.nested_outer),
                    ("pointPadding", &mut bands.point),
                    ("continuousPadding", &mut defaults.continuous_padding),
                ] {
                    *slot = match scale.remove(key) {
                        None | Some(Value::Null) => None,
                        Some(value) => Some(
                            value
                                .as_f64()
                                .filter(|value| (0.0..=super::scale::MAX_PADDING).contains(value))
                                .ok_or_else(|| {
                                    format!(
                                        "config.scale.{key} must be from 0 to {}",
                                        super::scale::MAX_PADDING
                                    )
                                })?,
                        ),
                    };
                }
                for (key, slot) in [
                    ("clamp", &mut defaults.clamp),
                    ("round", &mut bands.round),
                    ("xReverse", &mut defaults.reverse_x),
                    ("zero", &mut defaults.zero),
                ] {
                    *slot = match scale.remove(key) {
                        None | Some(Value::Null) => None,
                        Some(Value::Bool(value)) => Some(value),
                        Some(_) => return Err(format!("config.scale.{key} must be a boolean")),
                    };
                }
                let numbers = &mut defaults.numbers;
                for (keys, ends, most) in [
                    (["minOpacity", "maxOpacity"], &mut numbers.opacity, 1.0),
                    (["minSize", "maxSize"], &mut numbers.size, MAX_NUMBER),
                    (
                        ["minStrokeWidth", "maxStrokeWidth"],
                        &mut numbers.width,
                        MAX_NUMBER,
                    ),
                    (
                        ["minBandSize", "maxBandSize"],
                        &mut numbers.band,
                        MAX_NUMBER,
                    ),
                    (
                        ["minFontSize", "maxFontSize"],
                        &mut numbers.font,
                        MAX_NUMBER,
                    ),
                ] {
                    for (key, end) in keys.into_iter().zip(ends) {
                        *end = match scale.remove(key) {
                            None | Some(Value::Null) => None,
                            Some(value) => Some(
                                value
                                    .as_f64()
                                    .filter(|value| (0.0..=most).contains(value))
                                    .ok_or_else(|| {
                                        format!("config.scale.{key} must be from 0 to {most}")
                                    })?,
                            ),
                        };
                    }
                }
                // Vega-Lite takes a `maxSize` of 0 for none.
                numbers.size[1] = numbers.size[1].filter(|size| *size > 0.0);
                // `vegalite_missing.rs` reads this one.
                if strict && let Some(key) = scale.keys().find(|key| *key != "invalid") {
                    return Err(format!(
                        "unknown key: config.scale.{}",
                        crate::temporal::bounded_error_fragment(key)
                    ));
                }
                scale.is_empty()
            }
            Some(_) => return Err("config.scale must be an object".to_owned()),
        };
        if emptied {
            config.remove("scale");
        }
        if config.is_empty()
            && let Some(top) = value.as_object_mut()
        {
            top.remove("config");
        }
        Ok(defaults)
    }

    /// The defaults of a discrete scale.
    pub(super) fn bands(&self, channel: &str) -> VegaBandConfig {
        VegaBandConfig {
            reverse: self.reverse_x.filter(|_| channel == "x"),
            ..self.bands
        }
    }

    /// The defaults of a continuous scale, whose channel can sort `descending`.
    pub(super) fn continuous(&self, channel: &str, descending: bool) -> VegaImplicitScale {
        let reverse = self.reverse_x.filter(|_| channel == "x");
        VegaImplicitScale {
            padding: self.continuous_padding,
            clamp: self.clamp,
            reverse: match reverse {
                Some(reverse) => Some(reverse != descending),
                None => descending.then_some(true),
            },
        }
    }

    /// Whether bars at numbers or dates have their usual room at the ends of the scale.
    pub(in crate::frontend) fn leaves_room(&self) -> bool {
        self.continuous_padding.is_none()
    }

    /// Whether the scales of numbers, such as sizes, keep to their range.
    pub(super) fn clamp(&self) -> bool {
        self.clamp == Some(true)
    }

    /// The ranges of the scales of numbers.
    pub(super) fn numbers(&self) -> NumberRanges {
        self.numbers
    }

    /// Whether marks other than bars and areas have the zero on their scale.
    pub(super) fn zero(&self) -> bool {
        self.zero != Some(false)
    }

    /// Whether the missing rounding of a continuous scale, of half a pixel, is an error.
    pub(super) fn rejects_round(&self) -> bool {
        self.strict && self.bands.round == Some(true)
    }
}

impl NumberRanges {
    /// Write the widths of a trail into its scale, and reject the ranges of marks whose scales
    /// cannot change them yet.
    pub(super) fn write_mark_ranges(&self, unit: &mut Map<String, Value>) -> Result<(), String> {
        let Some(mark) = super::read_mark_name(unit).map(str::to_owned) else {
            return Ok(());
        };
        let Some(encoding) = unit.get_mut("encoding").and_then(Value::as_object_mut) else {
            return Ok(());
        };
        let has_field = |channel: &str| {
            encoding
                .get(channel)
                .is_some_and(|channel| channel.get("field").is_some())
        };
        let set = |ends: [Option<f64>; 2]| ends.iter().any(Option::is_some);
        let sizes = match mark.as_str() {
            "tick" => self.band,
            "text" => self.font,
            _ => [None; 2],
        };
        for (channel, ends) in [("opacity", self.opacity), ("size", sizes)] {
            if matches!(mark.as_str(), "tick" | "text") && set(ends) && has_field(channel) {
                return Err(format!(
                    "the range of encoding.{channel} in config.scale is not supported on {mark} \
                     marks yet"
                ));
            }
        }
        if mark != "trail" || !set(self.width) || !has_field("size") {
            return Ok(());
        }
        let Some(size) = encoding.get_mut("size").and_then(Value::as_object_mut) else {
            return Ok(());
        };
        let scale = size.entry("scale").or_insert_with(|| Map::new().into());
        let given = |scale: &Map<String, Value>, key: &str| {
            scale.get(key).is_some_and(|value| !value.is_null())
        };
        if let Value::Object(scale) = scale
            && !given(scale, "range")
        {
            for (key, end) in ["rangeMin", "rangeMax"].into_iter().zip(self.width) {
                if let Some(end) = end.filter(|_| !given(scale, key)) {
                    scale.insert(key.into(), end.into());
                }
            }
        }
        Ok(())
    }
}
