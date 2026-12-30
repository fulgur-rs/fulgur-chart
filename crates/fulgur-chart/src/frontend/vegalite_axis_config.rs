//! Vega-Lite `config.axis`, `config.axisX`, `config.axisBand`, ...: the defaults of the
//! position axes.
//!
//! The members are taken out of the spec before any view is parsed. An axis uses them for
//! the properties that neither the spec nor the other views of the axis set, see
//! [`AxisConfig::defaults`]. Like in Vega-Lite, only the `config` of the whole spec counts.

use super::axis::ChannelAxis;
use serde_json::{Map, Value};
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
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.members.is_empty()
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
    /// the opposite one if a layer moved it there.
    pub(super) fn defaults(
        &self,
        channel: &str,
        scale: ScaleClass,
        own: &Map<String, Value>,
        moved: bool,
    ) -> Map<String, Value> {
        let axis = if channel == "x" { "axisX" } else { "axisY" };
        let sides = if channel == "x" {
            ["bottom", "top"]
        } else {
            ["left", "right"]
        };
        let chosen = [Some(own), self.member(axis), self.member("axis")]
            .into_iter()
            .flatten()
            .find_map(|properties| properties.get("orient")?.as_str())
            .unwrap_or(sides[0]);
        let (side, opposite) = match chosen {
            "top" => ("axisTop", "axisBottom"),
            "right" => ("axisRight", "axisLeft"),
            "bottom" => ("axisBottom", "axisTop"),
            _ => ("axisLeft", "axisRight"),
        };
        let classes: &[&str] = match scale {
            ScaleClass::Band => &["Discrete", "Band"],
            ScaleClass::Point => &["Discrete", "Point"],
            ScaleClass::Quantitative => &["Quantitative"],
            ScaleClass::Temporal => &["Temporal"],
        };
        let names = ["axis", axis, side]
            .into_iter()
            .chain(moved.then_some(opposite))
            .map(str::to_owned)
            .chain(classes.iter().map(|class| format!("axis{class}")))
            .chain(classes.iter().map(|class| format!("{axis}{class}")));
        // Vega's own `axisBand`, which has a `tickOffset`, comes after these.
        let early = |name: &str| ["axis", axis, side, opposite].contains(&name);
        let mut defaults = Map::new();
        for name in names {
            for (key, value) in self.member(&name).into_iter().flatten() {
                let early_property = RESOLVED_BY_VEGALITE.contains(&key.as_str());
                let kept = if moved && (name == side || name == opposite) {
                    // Vega sees the side where the axis is, Vega-Lite the one it came from.
                    let from = early_property || key == "title";
                    from != (name == side)
                        || early_property
                            && self.member(axis).is_some_and(|axis| axis.contains_key(key))
                } else {
                    name == side
                        && early_property
                        && self.member(axis).is_some_and(|axis| axis.contains_key(key))
                };
                // `config.axis.orient` can only be meant for one of the two axes.
                let fits = key != "orient" || sides.iter().any(|side| value == side);
                let overruled = key == "tickOffset" && scale == ScaleClass::Band && early(&name);
                if key == "offset" && early(&name) {
                    defaults.insert(GRID_OFFSET.to_owned(), value.clone());
                }
                if !kept && !overruled && fits {
                    defaults.insert(key.clone(), value.clone());
                }
            }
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
