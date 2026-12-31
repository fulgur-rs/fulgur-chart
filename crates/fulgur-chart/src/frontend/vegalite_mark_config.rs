//! `config.mark`, `config.<mark type>` and `config.style`: the defaults of the marks.
//!
//! Vega-Lite reads a property from the mark, then from the styles it names, then from the
//! configuration of its type, then from that of all marks. Writing the defaults into the
//! marks has the same result, and the parsers only read marks. Only the `config` of the whole
//! spec counts.

use serde_json::{Map, Value};

const MAX_DEPTH: usize = 64;

/// The keys that hold the views of a composition.
const VIEWS: [&str; 5] = ["layer", "hconcat", "vconcat", "concat", "spec"];

/// Properties that change nothing on a static image, or that Vega-Lite reads from the marks
/// alone.
const IDLE: [&str; 8] = [
    "aria",
    "ariaRole",
    "ariaRoleDescription",
    "clip",
    "cursor",
    "description",
    "href",
    "tooltip",
];

const BAR: &[&str] = &[
    "orient",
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
    "xOffset",
    "yOffset",
    "x2Offset",
    "y2Offset",
];
const RECT: &[&str] = &[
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
    "xOffset",
    "yOffset",
    "x2Offset",
    "y2Offset",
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
    "point",
    "interpolate",
    "tension",
    "stroke",
    "strokeDash",
    "opacity",
    "strokeOpacity",
    "strokeWidth",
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
    "xOffset",
    "yOffset",
    "x2Offset",
    "y2Offset",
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
    "xOffset",
    "yOffset",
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
        "arc" => (
            &["innerRadius", "outerRadius", "padAngle", "cornerRadius"],
            None,
            Some(("outerRadius", "radius")),
            false,
        ),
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
}

impl Defaults {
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
        if let Some(Value::Object(styles)) = config.get_mut("style") {
            let names: Vec<String> = styles
                .iter()
                .filter(|(name, style)| style.is_object() && !is_guide_style(name))
                .map(|(name, _)| name.clone())
                .collect();
            for name in names {
                if let Some(style) = styles.shift_remove(&name) {
                    defaults.styles.insert(name, style);
                }
            }
            if styles.is_empty() {
                config.shift_remove("style");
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
        let before = mark.len();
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
        }
        let mut style = Map::new();
        for name in &names {
            if let Some(Value::Object(properties)) = self.styles.get(name) {
                if self.strict
                    && let Some(key) = properties
                        .keys()
                        .find(|key| !traits.takes(key) && !IDLE.contains(&key.as_str()))
                {
                    return Err(unknown(&format!("style.{name}"), key));
                }
                style.extend(properties.clone());
            }
        }
        if let Some(Value::Object(own)) = self.types.get(&name) {
            merge_parts(&mut mark, own);
        }
        let level = |key: &str| self.types.get(key).and_then(Value::as_object);
        let is_filled = [Some(&mark), Some(&style), level(&name), level("mark")]
            .into_iter()
            .flatten()
            .find_map(|level| level.get("filled")?.as_bool());
        let paint = match is_filled {
            Some(true) => traits.paint.map(|_| "fill"),
            Some(false) => traits.paint.map(|_| "stroke"),
            None => traits.paint,
        };
        // Vega-Lite looks for the names it knows in styles, not for those of Vega: a style
        // colors marks by `color`, and its `size` hides any `fontSize`.
        if let Some(paint) = paint {
            style.shift_remove(paint);
        }
        let named = traits.alias.and_then(|(name, alias)| {
            if style.contains_key(alias) {
                style.shift_remove(name);
                return None;
            }
            style.shift_remove(name).map(|value| (name, value))
        });
        fill_in(&mut mark, &style, &traits, paint, |_| true);
        if let Some(own) = level(&name) {
            fill_in(&mut mark, own, &traits, paint, |_| true);
        }
        if let Some(all) = level("mark") {
            // Vega-Lite reads the size of all marks for symbols only.
            let is_symbol = matches!(name.as_str(), "point" | "circle" | "square");
            fill_in(&mut mark, all, &traits, paint, |key| match key {
                "size" => is_symbol,
                "thickness" | "binSpacing" => false,
                key if key == "color" || Some(key) == paint => !traits.own_color,
                _ => true,
            });
        }
        // Vega finds the rest in the end.
        if let Some((name, value)) = named {
            let last = Map::from_iter([(name.to_string(), value)]);
            fill_in(&mut mark, &last, &traits, paint, |_| true);
        }
        if has_style || mark.len() != before {
            view.insert("mark".into(), Value::Object(mark));
        }
        Ok(())
    }
}

/// The looks of the parts of a composite mark, part by part: `config.boxplot.median` keeps
/// what `mark.median` does not say.
fn merge_parts(mark: &mut Map<String, Value>, defaults: &Map<String, Value>) {
    for part in [
        "box", "median", "outliers", "rule", "ticks", "band", "borders",
    ] {
        if let (Some(Value::Object(own)), Some(Value::Object(default))) =
            (mark.get_mut(part), defaults.get(part))
        {
            for (key, value) in default {
                own.entry(key.clone()).or_insert_with(|| value.clone());
            }
        }
    }
}

/// Write the properties of one level that the mark does not have yet.
fn fill_in(
    mark: &mut Map<String, Value>,
    level: &Map<String, Value>,
    traits: &Traits,
    paint: Option<&str>,
    applies: impl Fn(&str) -> bool,
) {
    let has_paint =
        paint.is_some_and(|paint| mark.contains_key("color") || mark.contains_key(paint));
    for (key, value) in level.iter().filter(|(key, _)| applies(key)) {
        let key = key.as_str();
        if key == "color" || Some(key) == paint {
            let is_hidden = key == "color" && paint.is_some_and(|paint| level.contains_key(paint));
            if paint.is_some() && !has_paint && !is_hidden {
                mark.insert("color".into(), value.clone());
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
            mark.insert(name.into(), value.clone());
        }
    }
}

fn check(name: &str, properties: &Map<String, Value>) -> Result<(), String> {
    let is_known = |key: &str| match name {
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
            Some(layers) => layers.iter().map(|layer| layer["mark"].clone()).collect(),
            None => spec["mark"].clone(),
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
                {"type": "circle", "size": 7},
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
