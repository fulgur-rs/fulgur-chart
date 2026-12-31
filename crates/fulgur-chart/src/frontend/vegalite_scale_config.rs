//! Vega-Lite `config.scale`: the defaults of the position scales.
//!
//! Like in Vega-Lite, only the `config` of the whole spec counts, and a scale uses its
//! members for the properties that no view sets.

use crate::ir::{VegaBandConfig, VegaImplicitScale};
use serde_json::Value;

/// The defaults of the position scales of a spec.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::frontend) struct ScaleConfig {
    bands: VegaBandConfig,
    continuous_padding: Option<f64>,
    clamp: Option<bool>,
    reverse_x: Option<bool>,
    zero: Option<bool>,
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

    /// Whether marks other than bars and areas have the zero on their scale.
    pub(super) fn zero(&self) -> bool {
        self.zero != Some(false)
    }

    /// Whether the missing rounding of a continuous scale, of half a pixel, is an error.
    pub(super) fn rejects_round(&self) -> bool {
        self.strict && self.bands.round == Some(true)
    }
}
