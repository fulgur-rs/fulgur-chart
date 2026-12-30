//! Vega-Lite `config.axis`, `config.axisX`, `config.axisBand`, ...: the defaults of the
//! position axes.
//!
//! The members are taken out of the spec before any view is parsed. An axis uses them for
//! the properties that neither the spec nor the other views of the axis set, see
//! [`AxisConfig::defaults`]. Like in Vega-Lite, only the `config` of the whole spec counts.

use super::axis::ChannelAxis;
use super::axis_condition::conditions;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The members of `config` that hold defaults of position axes.
const MEMBERS: [&str; 22] = [
    "axis",
    "axisBand",
    "axisBottom",
    "axisDiscrete",
    "axisLeft",
    "axisPoint",
    "axisQuantitative",
    "axisRight",
    "axisTemporal",
    "axisTop",
    "axisX",
    "axisXBand",
    "axisXDiscrete",
    "axisXPoint",
    "axisXQuantitative",
    "axisXTemporal",
    "axisY",
    "axisYBand",
    "axisYDiscrete",
    "axisYPoint",
    "axisYQuantitative",
    "axisYTemporal",
];

/// Properties that Vega-Lite writes into its axes itself. There the channel (`axisX`) wins
/// over the side (`axisBottom`); Vega, which reads the other ones, does it the other way.
/// If a layer moves an axis to its other side, these stay as they were.
const RESOLVED_BY_VEGALITE: [&str; 6] = [
    "disable",
    "grid",
    "orient",
    "position",
    "tickCount",
    "tickMinStep",
];

/// The key of the `offset` that the grid lines take from `config`.
pub(super) const GRID_OFFSET: &str = "gridOffset";

/// The key of the side that Vega-Lite aligns turned labels for, if the axis is elsewhere.
pub(super) const LABEL_SIDE: &str = "labelSide";

/// The kind of scale that an axis shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScaleClass {
    Band,
    Point,
    Quantitative,
    Temporal,
}

/// The defaults of the position axes, by the member of `config` that sets them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::frontend) struct AxisConfig {
    members: Arc<Map<String, Value>>,
    /// How numbers are written that have no format.
    formats: Arc<super::format_config::FormatConfig>,
}

impl AxisConfig {
    /// Take the defaults out of a whole spec. Only `strict` rejects unknown properties, as
    /// anywhere in `config`.
    pub(in crate::frontend) fn take(value: &mut Value, strict: bool) -> Result<Self, String> {
        let Some(Value::Object(config)) = value.get_mut("config") else {
            return Ok(Self::default());
        };
        let mut members = Map::new();
        for name in MEMBERS {
            let properties = match config.remove(name) {
                None | Some(Value::Null) => continue,
                Some(Value::Object(properties)) => properties,
                Some(_) => return Err(format!("config.{name} must be an object")),
            };
            let properties = ChannelAxis::check_config(properties, name, strict)?;
            if !properties.is_empty() {
                members.insert(name.to_owned(), Value::Object(properties));
            }
        }
        if config.is_empty()
            && let Some(top) = value.as_object_mut()
        {
            top.remove("config");
        }
        Ok(Self {
            members: Arc::new(members),
            ..Self::default()
        })
    }

    pub(super) fn with(self, formats: &super::format_config::FormatConfig) -> Self {
        Self {
            formats: Arc::new(formats.clone()),
            ..self
        }
    }

    /// The format of an axis of numbers without one: that of the first layer that has any.
    /// `is_share` is whether the first layer shows percents, and `has_share` whether one does.
    pub(super) fn number_format(&self, is_share: bool, has_share: bool) -> Option<&str> {
        let number = self.formats.number.as_deref();
        if !has_share || number.is_some() && !is_share {
            return number;
        }
        let normalized = self.formats.normalized.as_deref();
        // The axis has the default format of shares already.
        normalized.or(number).or(Some(",f"))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.members.is_empty() && *self.formats == Default::default()
    }

    /// Whether properties depend on the tick.
    pub(super) fn has_conditions(&self) -> bool {
        let mut members = self.members.values().filter_map(Value::as_object);
        members.any(super::axis_condition::any)
    }

    /// The members with properties that depend on the tick, if they can apply to a channel
    /// of this type.
    pub(super) fn conditional<'a>(
        &'a self,
        channel: &'a str,
        kind: Option<&'a str>,
        has_unit: bool,
    ) -> impl Iterator<Item = (&'a str, &'a Map<String, Value>)> {
        let others: &[&str] = if channel == "x" {
            &["axisY", "axisLeft", "axisRight"]
        } else {
            &["axisX", "axisBottom", "axisTop"]
        };
        let other_scales: &[&str] = match kind {
            Some("quantitative") => &["Discrete", "Band", "Point", "Temporal"],
            Some("temporal") => &["Discrete", "Band", "Point", "Quantitative"],
            Some("nominal" | "ordinal") if !has_unit => &["Quantitative", "Temporal"],
            _ => &[],
        };
        self.members
            .iter()
            .filter(|(name, _)| {
                !others.iter().any(|other| name.starts_with(other))
                    && !other_scales.iter().any(|scale| name.ends_with(scale))
            })
            .filter_map(|(name, properties)| Some((name.as_str(), properties.as_object()?)))
            .filter(|(_, properties)| super::axis_condition::any(properties))
    }

    /// Whether the two sides of the channel can look different.
    pub(super) fn has_sides(&self, channel: &str) -> bool {
        let sides = if channel == "x" {
            ["axisBottom", "axisTop"]
        } else {
            ["axisLeft", "axisRight"]
        };
        sides.iter().any(|side| self.members.contains_key(*side))
    }

    /// What the config says about an axis on the side that `own` or the config choose, or on
    /// the opposite one if a layer moved it there. `orients` are those of the layers that
    /// share the axis, `own` has what they set together.
    pub(super) fn defaults(
        &self,
        channel: &str,
        scale: ScaleClass,
        own: &Map<String, Value>,
        orients: &[Option<String>],
        moved: bool,
    ) -> Map<String, Value> {
        let axis = if channel == "x" { "axisX" } else { "axisY" };
        let sides = if channel == "x" {
            ["bottom", "top"]
        } else {
            ["left", "right"]
        };
        let orient_of = |properties: Option<&Map<String, Value>>| {
            let orient = properties?.get("orient")?.as_str()?;
            // `config.axis.orient` can only be meant for one of the two axes.
            sides.into_iter().find(|side| *side == orient)
        };
        let usual = orient_of(self.member(axis))
            .or_else(|| orient_of(self.member("axis")))
            .unwrap_or(sides[0]);
        let chosen = orient_of(Some(own)).unwrap_or(usual);
        let member_of = |side: &str| match side {
            "top" => "axisTop",
            "right" => "axisRight",
            "bottom" => "axisBottom",
            _ => "axisLeft",
        };
        let side = member_of(chosen);
        let classes: &[&str] = match scale {
            ScaleClass::Band => &["Discrete", "Band"],
            ScaleClass::Point => &["Discrete", "Point"],
            ScaleClass::Quantitative => &["Quantitative"],
            ScaleClass::Temporal => &["Temporal"],
        };
        let kinds: Vec<String> = ["axis", axis]
            .into_iter()
            .flat_map(|prefix| classes.iter().map(move |class| format!("{prefix}{class}")))
            .collect();
        // Vega-Lite takes its own defaults from the side chosen so far. Vega then draws the
        // axis where the last `orient` puts it, and takes the others from there.
        let start = kinds
            .iter()
            .rev()
            .map(String::as_str)
            .chain([axis, side, "axis"])
            .filter(|_| !own.contains_key("orient"))
            .filter_map(|name| self.member(name)?.get("orient")?.as_str())
            .find(|orient| sides.contains(orient))
            .unwrap_or(chosen);
        let end = if moved == (start == sides[0]) {
            sides[1]
        } else {
            sides[0]
        };
        let drawn = member_of(end);
        let mut defaults = Map::new();
        for name in ["axis", axis, side] {
            for (key, value) in self.member(name).into_iter().flatten() {
                let kept =
                    name == side && self.member(axis).is_some_and(|axis| axis.contains_key(key));
                if RESOLVED_BY_VEGALITE.contains(&key.as_str()) && !kept {
                    defaults.insert(key.clone(), value.clone());
                }
                if key == "title" {
                    // Vega-Lite leaves the title to Vega then, which does not know it.
                    defaults.insert(key.clone(), Value::Null);
                }
            }
        }
        for name in ["axis", axis, drawn] {
            for (key, value) in self.member(name).into_iter().flatten() {
                let none;
                let value = match conditions(key, value) {
                    None => value,
                    // Vega-Lite does not hand these on.
                    Some(_) if name == "axis" => continue,
                    // Vega does not know conditions.
                    Some(_) => match value.get("value") {
                        Some(value) if !value.is_null() => value,
                        // No color or no dashes.
                        _ if key.ends_with("Dash") => {
                            none = Value::Array(Vec::new());
                            &none
                        }
                        _ => {
                            none = Value::from("transparent");
                            &none
                        }
                    },
                };
                // Vega's own `axisBand`, which has a `tickOffset`, comes after these.
                let overruled = key == "tickOffset" && scale == ScaleClass::Band;
                if overruled || key == "title" || RESOLVED_BY_VEGALITE.contains(&key.as_str()) {
                    continue;
                }
                if key == "offset" {
                    defaults.insert(GRID_OFFSET.to_owned(), value.clone());
                }
                defaults.insert(key.clone(), value.clone());
            }
        }
        // Vega-Lite writes conditions into its axes, too, separately for every layer.
        let mut conditional = Map::new();
        for orient in orients {
            let side = member_of(orient.as_deref().unwrap_or(usual));
            let mut properties = BTreeMap::new();
            for name in ["axis", side, axis] {
                for (key, value) in self.member(name).into_iter().flatten() {
                    properties.insert(key.clone(), value);
                }
            }
            for (key, value) in properties {
                if conditions(&key, value).is_some() {
                    conditional.entry(key).or_insert_with(|| value.clone());
                }
            }
        }
        defaults.extend(conditional);
        for name in &kinds {
            for (key, value) in self.member(name).into_iter().flatten() {
                defaults.insert(key.clone(), value.clone());
            }
        }
        // Vega moves the grid lines only by an offset that it reads from the config itself.
        if own.contains_key("offset")
            || kinds.iter().any(|name| {
                self.member(name)
                    .is_some_and(|kind| kind.contains_key("offset"))
            })
        {
            defaults.remove(GRID_OFFSET);
        }
        defaults.insert("orient".to_owned(), Value::from(start));
        if start != chosen {
            defaults.insert(LABEL_SIDE.to_owned(), Value::from(chosen));
        }
        // Only the `tickBand` of a channel turns a point scale into bands. Without them,
        // both ends of a category are at its middle.
        if scale == ScaleClass::Point
            && let Some(band) = defaults.remove("tickBand")
            && band == "extent"
        {
            defaults.insert("tickOffset".to_owned(), Value::from(0));
        }
        defaults
    }

    fn member(&self, name: &str) -> Option<&Map<String, Value>> {
        self.members.get(name)?.as_object()
    }
}
