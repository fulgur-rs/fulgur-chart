//! `config.mark`, `config.<mark type>` and `config.style`: the defaults of the marks.
//!
//! Vega-Lite reads a property from the mark, then from the styles it names, then from the
//! configuration of its type, then from that of all marks. Writing the defaults into the
//! marks has the same result, and the parsers only read marks. Only the `config` of the whole
//! spec counts.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use serde_json::{Map, Value};

pub(super) const MAX_DEPTH: usize = 64;

/// The keys that hold the views of a composition.
pub(super) const VIEWS: [&str; 5] = ["layer", "hconcat", "vconcat", "concat", "spec"];

/// The member of a mark that holds what its legend takes from the defaults
/// ([`LegendDefaults`]). No text of a spec reads it.
const LEGEND_KEY: &str = "\u{0}legend";

/// About the most bytes to copy into marks.
const MAX_COPIED: usize = 16 * 1024 * 1024;

/// Properties that change nothing on a static image, or that Vega-Lite reads from the marks
/// alone.
const IDLE: [&str; 12] = [
    "aria",
    "ariaRole",
    "ariaRoleDescription",
    "clip",
    "cursor",
    "description",
    "href",
    "tooltip",
    "x2Offset",
    "xOffset",
    "y2Offset",
    "yOffset",
];

const BAR: &[&str] = &[
    "orient",
    "filled",
    "fill",
    "opacity",
    "fillOpacity",
    "size",
    "width",
    "height",
    "binSpacing",
    "cornerRadius",
    "cornerRadiusTopLeft",
    "cornerRadiusTopRight",
    "cornerRadiusBottomRight",
    "cornerRadiusBottomLeft",
    "cornerRadiusEnd",
    "stroke",
    "strokeWidth",
    "strokeOpacity",
];
const RECT: &[&str] = &[
    "filled",
    "fill",
    "opacity",
    "fillOpacity",
    "size",
    "width",
    "height",
    "cornerRadius",
    "cornerRadiusTopLeft",
    "cornerRadiusTopRight",
    "cornerRadiusBottomRight",
    "cornerRadiusBottomLeft",
    "stroke",
    "strokeWidth",
    "strokeOpacity",
];
const SYMBOL: &[&str] = &[
    "fill",
    "stroke",
    "opacity",
    "fillOpacity",
    "strokeOpacity",
    "strokeWidth",
    "filled",
    "size",
    "angle",
];
const ARC: &[&str] = &[
    "innerRadius",
    "outerRadius",
    "padAngle",
    "cornerRadius",
    "fill",
    "stroke",
    "opacity",
    "fillOpacity",
    "strokeOpacity",
    "strokeWidth",
    "filled",
];
const POINT: &[&str] = &[
    "fill",
    "stroke",
    "opacity",
    "fillOpacity",
    "strokeOpacity",
    "strokeWidth",
    "filled",
    "size",
    "angle",
    "shape",
];
const LINE: &[&str] = &[
    "orient",
    "point",
    "interpolate",
    "tension",
    "stroke",
    "strokeDash",
    "opacity",
    "strokeOpacity",
    "strokeWidth",
    "fill",
    "fillOpacity",
];
const AREA: &[&str] = &[
    "point",
    "line",
    "interpolate",
    "tension",
    "fill",
    "opacity",
    "fillOpacity",
];
const RULE: &[&str] = &[
    "orient",
    "stroke",
    "opacity",
    "strokeOpacity",
    "strokeWidth",
    "strokeDash",
];
const TEXT: &[&str] = &[
    "text",
    "opacity",
    "font",
    "fontSize",
    "fontWeight",
    "fontStyle",
    "align",
    "baseline",
    "angle",
    "dx",
    "dy",
    "lineBreak",
    "lineHeight",
    "limit",
    "ellipsis",
];
const BOXPLOT: &[&str] = &[
    "extent", "size", "box", "median", "outliers", "rule", "ticks",
];

/// How a mark takes defaults.
struct Traits {
    /// The properties it draws, `color` and the keys of `invalid` data aside.
    keys: &'static [&'static str],
    /// `color` colors this channel; none for a mark whose `color` is not a default.
    paint: Option<&'static str>,
    /// Another name of a property, which counts after it.
    alias: Option<(&'static str, &'static str)>,
    /// Vega-Lite has its own color for the type, which hides that of `config.mark`.
    own_color: bool,
}

fn traits(mark: &str) -> Option<Traits> {
    let (keys, paint, alias, own_color): (_, _, _, bool) = match mark {
        "bar" => (BAR, Some("fill"), None, false),
        "rect" => (RECT, Some("fill"), None, false),
        "point" => (POINT, Some("stroke"), None, false),
        "circle" | "square" => (SYMBOL, Some("fill"), None, false),
        "line" => (LINE, Some("stroke"), Some(("strokeWidth", "size")), false),
        "trail" => (
            &["fill", "opacity", "fillOpacity"] as &[_],
            Some("fill"),
            None,
            false,
        ),
        "area" => (AREA, Some("fill"), None, false),
        "rule" => (RULE, Some("stroke"), Some(("strokeWidth", "size")), true),
        "tick" => (
            &["orient", "opacity", "size", "thickness"],
            Some("fill"),
            None,
            false,
        ),
        "text" => (TEXT, Some("fill"), Some(("fontSize", "size")), true),
        "arc" => (ARC, Some("fill"), Some(("outerRadius", "radius")), false),
        "image" => (&["width", "height"], None, None, false),
        "geoshape" => (
            &["fill", "stroke", "strokeWidth"],
            Some("fill"),
            None,
            false,
        ),
        "boxplot" => (BOXPLOT, None, None, false),
        "errorbar" => (&["extent", "rule", "ticks"], None, None, false),
        "errorband" => (
            &["extent", "band", "borders", "interpolate", "tension"],
            None,
            None,
            false,
        ),
        _ => return None,
    };
    Some(Traits {
        keys,
        paint,
        alias,
        own_color,
    })
}

impl Traits {
    /// Every name [`Self::takes`] knows.
    fn names(&self) -> impl Iterator<Item = &'static str> {
        let color = self.paint.map(|_| "color");
        let paint = self.paint.filter(|paint| !self.keys.contains(paint));
        let others = [
            Some("invalid"),
            color,
            paint,
            self.alias.map(|alias| alias.1),
        ];
        self.keys
            .iter()
            .copied()
            .chain(others.into_iter().flatten())
    }

    fn takes(&self, key: &str) -> bool {
        key == "invalid"
            || self.keys.contains(&key)
            || self.alias.is_some_and(|(_, alias)| alias == key)
            || self
                .paint
                .is_some_and(|paint| key == "color" || key == paint)
    }
}

/// The types of marks that `config` has defaults for.
const TYPES: [&str; 17] = [
    "bar",
    "rect",
    "point",
    "circle",
    "square",
    "line",
    "trail",
    "area",
    "rule",
    "tick",
    "text",
    "arc",
    "image",
    "geoshape",
    "boxplot",
    "errorbar",
    "errorband",
];

/// Names of `config.style` that belong to axes, legends, titles and views.
fn is_guide_style(name: &str) -> bool {
    name == "cell" || name.starts_with("guide-") || name.starts_with("group-")
}

/// What the legend of a mark takes from its defaults. Vega-Lite reads the look of the symbols
/// from the configuration alone, and their opacity from the mark alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct LegendDefaults {
    /// The mark has its opacity from the configuration, which the symbols do not follow.
    pub(super) hides_opacity: bool,
    /// The fill of a hollow symbol comes from a style, which the symbols do not follow.
    pub(super) hides_fill: bool,
    /// So does its shape, from anywhere in the configuration.
    pub(super) hides_shape: bool,
    pub(super) stroke_width: Option<f64>,
    pub(super) stroke_opacity: Option<f64>,
    pub(super) fill_opacity: Option<f64>,
    pub(super) dash: Vec<f64>,
}

impl LegendDefaults {
    pub(super) fn of(mark: &Value) -> Self {
        let Some(defaults) = mark.get(LEGEND_KEY) else {
            return Self::default();
        };
        let number = |key: &str| {
            let number = defaults.get(key).and_then(Value::as_f64);
            number.filter(|number| (0.0..=1e4).contains(number))
        };
        let is_on = |key: &str| defaults.get(key).is_some();
        Self {
            hides_opacity: is_on("opacity"),
            hides_fill: is_on("fill"),
            hides_shape: is_on("shape"),
            stroke_width: number("strokeWidth"),
            stroke_opacity: number("strokeOpacity").map(|opacity| opacity.min(1.0)),
            fill_opacity: number("fillOpacity").map(|opacity| opacity.min(1.0)),
            dash: defaults
                .get("strokeDash")
                .and_then(Value::as_array)
                .map(|dash| dash.iter().filter_map(Value::as_f64).collect())
                .unwrap_or_default(),
        }
    }
}

/// Take away what [`LegendDefaults::of`] reads, before the parsers of marks see it.
pub(in crate::frontend) fn drop_legend_defaults(unit: &mut Value) {
    if let Some(mark) = unit.get_mut("mark").and_then(Value::as_object_mut) {
        mark.shift_remove(LEGEND_KEY);
    }
}

/// Whether a key of a mark is ours and not from the spec.
pub(super) fn is_own_key(key: &str) -> bool {
    key == LEGEND_KEY
}

/// Write the defaults of `config` into the marks of all views.
pub(super) fn write_mark_defaults(spec: &mut Value, strict: bool) -> Result<(), String> {
    let mut defaults = Defaults::take(spec, strict)?;
    defaults.strict = strict;
    defaults.write(spec, 0)
}

#[derive(Default)]
struct Defaults {
    /// `config.mark` and the configurations of the types.
    types: Map<String, Value>,
    styles: Map<String, Value>,
    strict: bool,
    /// The styles that strict mode has checked for a type of mark.
    checked: RefCell<HashSet<(String, String)>>,
    copied: Cell<usize>,
}

impl Defaults {
    /// Count the bytes of a value to copy.
    fn copy(&self, value: &Value) -> Result<Value, String> {
        let copied = self.copied.get().saturating_add(size_of_value(value));
        self.copied.set(copied);
        if copied > MAX_COPIED {
            return Err("the defaults of marks in config are too large for so many marks".into());
        }
        Ok(value.clone())
    }

    fn take(spec: &mut Value, strict: bool) -> Result<Self, String> {
        let mut defaults = Self::default();
        let Some(top) = spec.as_object_mut() else {
            return Ok(defaults);
        };
        let Some(config) = top.get_mut("config").and_then(Value::as_object_mut) else {
            return Ok(defaults);
        };
        let count = config.len();
        for key in TYPES.into_iter().chain(["mark"]) {
            match config.get(key) {
                Some(Value::Object(properties)) => {
                    if strict {
                        check(key, properties)?;
                    }
                    if let Some(properties) = config.shift_remove(key) {
                        defaults.types.insert(key.into(), properties);
                    }
                }
                Some(Value::Null) => {
                    config.shift_remove(key);
                }
                _ => {}
            }
        }
        if let Some(styles @ Value::Object(_)) = config.get_mut("style")
            && let Value::Object(styles) = styles.take()
        {
            let (guides, styles): (Map<_, _>, Map<_, _>) = styles
                .into_iter()
                .partition(|(name, style)| is_guide_style(name) || !style.is_object());
            defaults.styles = styles;
            if guides.is_empty() {
                config.shift_remove("style");
            } else {
                config["style"] = Value::Object(guides);
            }
        }
        // Strict mode rejects a `config` that nothing else reads, even an empty one.
        if config.is_empty() && count > 0 {
            top.shift_remove("config");
        }
        Ok(defaults)
    }

    fn write(&self, view: &mut Value, depth: usize) -> Result<(), String> {
        let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
            return Ok(());
        };
        for key in VIEWS {
            match view.get_mut(key) {
                Some(Value::Array(children)) => {
                    for child in children {
                        self.write(child, depth + 1)?;
                    }
                }
                Some(child) => self.write(child, depth + 1)?,
                None => {}
            }
        }
        let Some(name) = super::read_mark_name(view).map(str::to_owned) else {
            return Ok(());
        };
        let Some(traits) = traits(&name) else {
            return Ok(());
        };
        let mut mark = match view.get("mark") {
            Some(Value::Object(mark)) => mark.clone(),
            _ => Map::from_iter([("type".to_string(), Value::from(name.as_str()))]),
        };
        // Not from the spec, whatever it says.
        let mut changed = mark.shift_remove(LEGEND_KEY).is_some();
        // The type is the first style of a mark, and the last style wins.
        let mut names = vec![name.clone()];
        let mut has_style = false;
        match mark.get("style") {
            Some(Value::String(style)) if !is_guide_style(style) => {
                names.push(style.clone());
                has_style = true;
            }
            Some(Value::Array(styles))
                if styles
                    .iter()
                    .all(|style| style.as_str().is_some_and(|style| !is_guide_style(style))) =>
            {
                names.extend(styles.iter().filter_map(Value::as_str).map(str::to_owned));
                has_style = true;
            }
            Some(Value::Null) => has_style = true,
            _ => {}
        }
        if has_style {
            mark.shift_remove("style");
            changed = true;
        }
        let mut style = Map::new();
        let mut seen = HashSet::new();
        for style_name in names.iter().rev() {
            let Some(Value::Object(properties)) = self.styles.get(style_name) else {
                continue;
            };
            if !seen.insert(style_name) {
                continue;
            }
            if self.strict {
                self.check_style(&name, style_name, properties, &traits)?;
            }
            for key in traits.names() {
                if let Some(value) = properties.get(key)
                    && !style.contains_key(key)
                {
                    style.insert(key.into(), self.copy(value)?);
                }
            }
        }
        let level = |key: &str| self.types.get(key).and_then(Value::as_object);
        if let Some(own) = level(&name) {
            changed |= self.merge_parts(&mut mark, own)?;
        }
        let legend =
            self.legend_defaults(&mark, &name, [Some(&style), level(&name), level("mark")]);
        let is_filled = [Some(&mark), Some(&style), level(&name), level("mark")]
            .into_iter()
            .flatten()
            .find_map(|level| level.get("filled")?.as_bool());
        let paint = match is_filled {
            Some(true) => traits.paint.map(|_| "fill"),
            Some(false) => traits.paint.map(|_| "stroke"),
            None => traits.paint,
        };
        let before = mark.len();
        // Vega-Lite looks for the names it knows in styles, not for those of Vega: a style
        // colors marks by `color`, and its `size` hides any `fontSize`.
        if let Some(paint) = paint {
            style.shift_remove(paint);
            // What `color` leaves empty is transparent before Vega looks for a `fill` there.
            if paint == "stroke" && matches!(&*name, "bar" | "point" | "circle" | "square") {
                style.shift_remove("fill");
            }
        }
        let named = traits.alias.and_then(|(name, alias)| {
            if style.contains_key(alias) {
                style.shift_remove(name);
                return None;
            }
            style.shift_remove(name).map(|value| (name, value))
        });
        // Only the configuration of a type adds the points and lines over it.
        let is_overlay = |key: &str| matches!(key, "point" | "line");
        self.fill_in(&mut mark, &style, &traits, paint, |key| !is_overlay(key))?;
        if let Some(own) = level(&name) {
            self.fill_in(&mut mark, own, &traits, paint, |_| true)?;
        }
        if let Some(all) = level("mark") {
            let is_paint = |key: &str| key == "color" || Some(key) == paint;
            self.fill_in(&mut mark, all, &traits, paint, |key| {
                !is_overlay(key)
                    && !(is_paint(key) && traits.own_color)
                    && !has_own_default(&name, key)
            })?;
        }
        // Vega finds the rest in the end.
        if let Some((name, value)) = named {
            let last = Map::from_iter([(name.to_string(), value)]);
            self.fill_in(&mut mark, &last, &traits, paint, |_| true)?;
        }
        if self.strict {
            self.check_drawn(&name, &mark, &traits)?;
        }
        if !legend.is_empty() {
            mark.insert(LEGEND_KEY.into(), Value::Object(legend));
        }
        if changed || mark.len() != before {
            view.insert("mark".into(), Value::Object(mark));
        }
        Ok(())
    }

    /// The members of [`LegendDefaults`]. `levels` are the styles of the mark, the
    /// configuration of its type and that of all marks.
    fn legend_defaults(
        &self,
        mark: &Map<String, Value>,
        name: &str,
        levels: [Option<&Map<String, Value>>; 3],
    ) -> Map<String, Value> {
        let mut legend = Map::new();
        let default = |key: &str| levels.iter().flatten().find_map(|level| level.get(key));
        let is_set = |key: &str| mark.contains_key(key);
        if !is_set("opacity") && (default("opacity").is_some() || default("fillOpacity").is_some())
        {
            legend.insert("opacity".into(), true.into());
        }
        if name == "point" && !is_set("shape") && default("shape").is_some() {
            legend.insert("shape".into(), true.into());
        }
        let style = levels[0];
        if name == "point"
            && !is_set("fill")
            && style.is_some_and(|style| style.contains_key("fill"))
        {
            legend.insert("fill".into(), true.into());
        }
        for key in ["strokeWidth", "strokeOpacity", "fillOpacity"] {
            if let Some(value) = default(key).filter(|value| value.is_number()) {
                legend.insert(key.into(), value.clone());
            }
        }
        // Longer patterns are not worth a copy.
        if let Some(dash) = default("strokeDash")
            && dash.as_array().is_some_and(|dash| dash.len() <= 64)
        {
            legend.insert("strokeDash".into(), dash.clone());
        }
        legend
    }

    fn check_style(
        &self,
        mark: &str,
        name: &str,
        properties: &Map<String, Value>,
        traits: &Traits,
    ) -> Result<(), String> {
        if !self
            .checked
            .borrow_mut()
            .insert((mark.to_owned(), name.to_owned()))
        {
            return Ok(());
        }
        match properties
            .keys()
            .find(|key| !traits.takes(key) && !IDLE.contains(&key.as_str()))
        {
            Some(key) => Err(unknown(&format!("style.{name}"), key)),
            None => Ok(()),
        }
    }

    /// Reject the defaults that Vega would draw on a mark and we do not.
    fn check_drawn(
        &self,
        name: &str,
        mark: &Map<String, Value>,
        traits: &Traits,
    ) -> Result<(), String> {
        if let Some(Value::Object(all)) = self.types.get("mark") {
            for (key, value) in all {
                let is_drawn = match key.as_str() {
                    "filled" => {
                        traits.keys.contains(&"filled")
                            || value.as_bool() == Some(!matches!(name, "line" | "rule"))
                    }
                    "color" | "fill" | "stroke" if traits.own_color => true,
                    key => {
                        traits.takes(key)
                            || IDLE.contains(&key)
                            || has_own_default(name, key)
                            || !concerns(name, key)
                    }
                };
                if !is_drawn {
                    return Err(format!(
                        "config.mark.{} is not supported on {name} marks yet",
                        super::bounded_error_fragment(key)
                    ));
                }
            }
        }
        let is_on = |key: &str| {
            mark.get(key)
                .is_some_and(|part| !matches!(part, Value::Null | Value::Bool(false)))
        };
        // These are there unless they are turned off.
        let is_off = |key: &str| mark.get(key) == Some(&Value::Bool(false));
        let parts: Vec<&str> = match name {
            "boxplot" => [
                ("bar", !is_off("box")),
                ("tick", !is_off("median") || is_on("ticks")),
                ("rule", !is_off("rule")),
                ("point", !is_off("outliers")),
            ]
            .into_iter()
            .filter_map(|(part, is_drawn)| is_drawn.then_some(part))
            .collect(),
            "errorbar" if is_on("ticks") => vec!["rule", "tick"],
            "errorbar" => vec!["rule"],
            "errorband" if is_on("borders") => vec!["area", "rect", "line", "rule"],
            "errorband" => vec!["area", "rect"],
            "line" | "area" => ["line", "point"]
                .into_iter()
                .filter(|key| is_on(key))
                .collect(),
            _ => Vec::new(),
        };
        // The points and lines over a line or an area have the color of all marks as well.
        if matches!(name, "line" | "area")
            && !parts.is_empty()
            && let Some(Value::Object(all)) = self.types.get("mark")
            && let Some(key) = all.keys().find(|key| {
                matches!(
                    key.as_str(),
                    "color"
                        | "fill"
                        | "stroke"
                        | "strokeWidth"
                        | "strokeOpacity"
                        | "strokeDash"
                        | "opacity"
                        | "fillOpacity"
                )
            })
        {
            return Err(format!(
                "config.mark.{key} is not supported for the parts of {name} marks yet"
            ));
        }
        for part in parts {
            for (place, defaults) in [("", &self.types), ("style.", &self.styles)] {
                if let Some(Value::Object(defaults)) = defaults.get(part)
                    && defaults
                        .keys()
                        .any(|key| key != "bandSize" && !IDLE.contains(&key.as_str()))
                {
                    return Err(format!(
                        "config.{place}{part} is not supported for the parts of {name} marks yet"
                    ));
                }
            }
        }
        if matches!(name, "boxplot" | "errorbar" | "errorband")
            && let Some(style) = self.styles.keys().find(|style| {
                style
                    .strip_prefix(name)
                    .is_some_and(|part| part.starts_with('-'))
            })
        {
            return Err(format!(
                "config.style.{} is not supported yet",
                super::bounded_error_fragment(style)
            ));
        }
        Ok(())
    }

    /// The looks of the parts of a composite mark, part by part: `config.boxplot.median`
    /// keeps what `mark.median` does not say. Returns whether the mark changed.
    fn merge_parts(
        &self,
        mark: &mut Map<String, Value>,
        defaults: &Map<String, Value>,
    ) -> Result<bool, String> {
        let mut changed = false;
        // What the whole mark says wins over the looks of a part in the configuration.
        let skipped: Vec<&str> = ["color", "opacity"]
            .into_iter()
            .filter(|key| mark.contains_key(*key))
            .collect();
        for part in [
            "box", "median", "outliers", "rule", "ticks", "band", "borders",
        ] {
            // A part that the mark does not name takes the rest of its defaults below.
            if !skipped.is_empty() && !mark.contains_key(part) && defaults.contains_key(part) {
                let is_drawn = defaults.get(part) != Some(&Value::Bool(false));
                mark.insert(part.into(), is_drawn.into());
                changed = true;
            }
            let (Some(own), Some(default @ Value::Object(_))) =
                (mark.get_mut(part), defaults.get(part))
            else {
                continue;
            };
            if own == &Value::Bool(true) {
                *own = Value::Object(Map::new());
            }
            if let Value::Object(own) = own
                && let Value::Object(default) = self.copy(default)?
            {
                for (key, value) in default {
                    if !own.contains_key(&key) && !skipped.contains(&key.as_str()) {
                        own.insert(key, value);
                        changed = true;
                    }
                }
            }
        }
        Ok(changed)
    }

    /// Write the properties of one level that the mark does not have yet.
    fn fill_in(
        &self,
        mark: &mut Map<String, Value>,
        level: &Map<String, Value>,
        traits: &Traits,
        paint: Option<&str>,
        applies: impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        let has_paint =
            paint.is_some_and(|paint| mark.contains_key("color") || mark.contains_key(paint));
        // The other of `fill` and `stroke` may be the one that `color` paints.
        let names = traits
            .names()
            .chain(["fill", "stroke"].into_iter().filter(|name| {
                Some(*name) == paint && !traits.keys.contains(name) && traits.paint != paint
            }));
        for key in names.filter(|key| applies(key)) {
            let Some(value) = level.get(key) else {
                continue;
            };
            if key == "color" || Some(key) == paint {
                let is_hidden =
                    key == "color" && paint.is_some_and(|paint| level.contains_key(paint));
                if paint.is_some() && !has_paint && !is_hidden {
                    mark.insert("color".into(), self.copy(value)?);
                }
                continue;
            }
            let name = match traits.alias {
                Some((name, alias)) if key == alias => {
                    if level.contains_key(name) || !applies(name) {
                        continue;
                    }
                    name
                }
                _ => key,
            };
            let is_set = mark.contains_key(name)
                || traits
                    .alias
                    .is_some_and(|(main, alias)| main == name && mark.contains_key(alias));
            if !is_set && (name == "invalid" || traits.keys.contains(&name)) {
                mark.insert(name.into(), self.copy(value)?);
            }
        }
        Ok(())
    }
}

/// About how many bytes a copy takes.
fn size_of_value(value: &Value) -> usize {
    let own = std::mem::size_of::<Value>();
    own + match value {
        Value::String(text) => text.len(),
        Value::Array(items) => items.iter().map(size_of_value).sum(),
        Value::Object(members) => members
            .iter()
            .map(|(key, value)| 2 * own + key.len() + size_of_value(value))
            .sum(),
        _ => 0,
    }
}

/// Whether Vega-Lite or Vega has a default of its own that hides that of `config.mark`.
fn has_own_default(mark: &str, key: &str) -> bool {
    match mark {
        "point" | "circle" | "square" => matches!(key, "size" | "strokeWidth" | "shape"),
        "text" => matches!(key, "font" | "size"),
        // Vega-Lite reads the size of all marks for symbols only.
        _ => matches!(key, "size" | "thickness" | "binSpacing"),
    }
}

/// Properties of `config.mark` that no mark here takes, and that change few or none.
const VEGA_KEYS: [&str; 7] = [
    "aspect",
    "dir",
    "endAngle",
    "smooth",
    "startAngle",
    "theta",
    "url",
];

/// Whether a property of `config.mark` can change what a mark of this type looks like.
fn concerns(mark: &str, key: &str) -> bool {
    match key {
        "interpolate" | "tension" => matches!(mark, "line" | "area" | "errorband"),
        "font" | "fontSize" | "fontWeight" | "fontStyle" | "dx" | "dy" | "lineBreak"
        | "lineHeight" | "limit" | "ellipsis" => mark == "text",
        "angle" => matches!(mark, "point" | "circle" | "square" | "text"),
        "innerRadius" | "outerRadius" | "radius" | "padAngle" => mark == "arc",
        "align" => matches!(mark, "bar" | "rect" | "tick" | "image" | "text" | "boxplot"),
        "baseline" => mark == "text",
        "text" | "aspect" | "dir" | "smooth" | "theta" | "startAngle" | "endAngle" | "url" => false,
        "shape" | "point" | "line" | "width" | "height" | "orient" => false,
        "cornerRadiusEnd" => matches!(mark, "bar" | "boxplot"),
        key if key.starts_with("cornerRadius") => {
            matches!(mark, "bar" | "rect" | "arc" | "tick" | "boxplot")
        }
        // Outlines are there only by `stroke`, which is reported itself.
        "strokeOpacity" | "strokeWidth" | "strokeDash" => {
            !matches!(mark, "area" | "image" | "text" | "tick" | "trail")
        }
        "color" | "fill" | "stroke" | "fillOpacity" => mark != "image",
        _ => true,
    }
}

fn check(name: &str, properties: &Map<String, Value>) -> Result<(), String> {
    let is_known = |key: &str| match name {
        "mark" if VEGA_KEYS.contains(&key) => true,
        "mark" => TYPES
            .into_iter()
            .filter_map(traits)
            .any(|traits| traits.takes(key)),
        // Vega-Lite does not draw ticks with `bandSize` either.
        "tick" if key == "bandSize" => true,
        name => traits(name).is_some_and(|traits| traits.takes(key)),
    };
    match properties
        .keys()
        .find(|key| !is_known(key) && !IDLE.contains(&key.as_str()))
    {
        Some(key) => Err(unknown(name, key)),
        None => Ok(()),
    }
}

fn unknown(place: &str, key: &str) -> String {
    let place = super::bounded_error_fragment(place);
    let key = super::bounded_error_fragment(key);
    format!("unknown key: config.{place}.{key}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn marks(mut spec: Value) -> Value {
        write_mark_defaults(&mut spec, true).unwrap();
        assert!(spec.get("config").is_none(), "{spec}");
        match spec.get("layer").and_then(Value::as_array) {
            Some(layers) => layers
                .iter()
                .cloned()
                .map(|mut layer| {
                    drop_legend_defaults(&mut layer);
                    layer["mark"].clone()
                })
                .collect(),
            None => {
                drop_legend_defaults(&mut spec);
                spec["mark"].clone()
            }
        }
    }

    #[test]
    fn the_nearest_level_wins() {
        assert_eq!(
            marks(json!({
                "config": {
                    "mark": {"color": "red", "opacity": 0.1, "strokeWidth": 9},
                    "bar": {"opacity": 0.2, "cornerRadius": 3},
                    "style": {"bar": {"binSpacing": 2}, "a": {"cornerRadius": 4, "opacity": 0.4},
                              "b": {"opacity": 0.5}},
                },
                "layer": [
                    {"mark": {"type": "bar", "style": ["a", "b"], "strokeWidth": 1}},
                    {"mark": "bar"},
                    {"mark": "text"},
                ],
            })),
            json!([
                {"type": "bar", "strokeWidth": 1, "binSpacing": 2, "cornerRadius": 4,
                 "opacity": 0.5, "color": "red"},
                {"type": "bar", "binSpacing": 2, "opacity": 0.2, "cornerRadius": 3,
                 "color": "red", "strokeWidth": 9},
                // Texts are black by default, whatever the color of all marks.
                {"type": "text", "opacity": 0.1},
            ])
        );
    }

    #[test]
    fn paint_and_color_are_one_property() {
        let config = json!({"point": {"stroke": "red", "color": "blue", "fill": "green"},
                            "bar": {"fill": "red"}});
        assert_eq!(
            marks(json!({"config": config, "layer": [
                {"mark": "point"},
                {"mark": {"type": "point", "filled": true}},
                {"mark": {"type": "bar", "color": "black"}},
            ]})),
            json!([
                {"type": "point", "color": "red", "fill": "green"},
                {"type": "point", "filled": true, "stroke": "red", "color": "green"},
                {"type": "bar", "color": "black"},
            ])
        );
    }

    #[test]
    fn sizes_follow_their_vega_names() {
        assert_eq!(
            marks(json!({
                "config": {"mark": {"size": 7}, "text": {"size": 20}, "rule": {"size": 3}},
                "layer": [{"mark": "text"}, {"mark": {"type": "rule", "size": 1}},
                          {"mark": "rule"}, {"mark": "circle"}, {"mark": "bar"}],
            })),
            json!([
                {"type": "text", "fontSize": 20},
                {"type": "rule", "size": 1},
                {"type": "rule", "strokeWidth": 3},
                "circle",
                "bar",
            ])
        );
    }

    #[test]
    fn styles_are_read_by_the_names_of_vega_lite() {
        assert_eq!(
            marks(json!({
                "config": {
                    "text": {"size": 12},
                    "style": {
                        "a": {"fontSize": 15, "size": 20, "fill": "red"},
                        "b": {"fontSize": 15, "color": "red"},
                        "c": {"strokeWidth": 4, "stroke": "blue"},
                    },
                },
                "layer": [
                    {"mark": {"type": "text", "style": "a"}},
                    {"mark": {"type": "text", "style": "b"}},
                    {"mark": {"type": "rule", "style": "c"}},
                    {"mark": {"type": "bar", "style": "c"}},
                ],
            })),
            json!([
                {"type": "text", "fontSize": 20},
                {"type": "text", "color": "red", "fontSize": 12},
                {"type": "rule", "strokeWidth": 4},
                {"type": "bar", "strokeWidth": 4, "stroke": "blue"},
            ])
        );
    }

    #[test]
    fn strict_mode_names_unknown_defaults() {
        for (config, key) in [
            (json!({"bar": {"foo": 1}}), "config.bar.foo"),
            (json!({"mark": {"foo": 1}}), "config.mark.foo"),
            (json!({"style": {"bar": {"dx": 1}}}), "config.style.bar.dx"),
        ] {
            let spec = json!({"mark": "bar", "config": config});
            let error = write_mark_defaults(&mut spec.clone(), true).unwrap_err();
            assert_eq!(error, format!("unknown key: {key}"));
            assert!(write_mark_defaults(&mut spec.clone(), false).is_ok());
        }
    }
}
