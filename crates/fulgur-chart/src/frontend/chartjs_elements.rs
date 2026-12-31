//! Chart.js `options.elements` and the chart-wide `backgroundColor` / `borderColor`.
//!
//! Chart.js resolves an element's options through scopes: the dataset, then
//! `options.elements.<element>`, then the root `options`, then its defaults
//! (`datasetElementScopeKeys`). A line dataset's points look every key up first with the
//! `point` prefix through all scopes and only then without it, so the dataset's own
//! `backgroundColor` beats `options.elements.point.backgroundColor`, while
//! `options.elements.line.backgroundColor` never reaches the points.
//!
//! This module writes the values the dataset leaves unset into the dataset itself before
//! the typed parse, so the rest of the frontend reads one place.

use crate::schema::chartjs::ElementsOptions;
use serde_json::{Map, Value};

/// Chart.js `defaults.backgroundColor` / `defaults.borderColor`: what an element gets when
/// the Colors plugin stands down and no scope sets a color.
const DEFAULT_COLOR: &str = "rgba(0,0,0,0.1)";
/// Chart.js `PointElement.defaults.borderWidth`.
const DEFAULT_POINT_BORDER_WIDTH: f64 = 1.0;
/// The most bytes of defaults written into the datasets of one chart. Every default is
/// cloned once per dataset, so a long value (a padded color string) times many datasets
/// would otherwise grow far past the input's own size.
pub(super) const MAX_ELEMENT_DEFAULT_BYTES: usize = 1 << 20;

/// The element keys a dataset reads from `options.elements.line`.
const LINE_KEYS: &[&str] = &[
    "backgroundColor",
    "borderColor",
    "borderWidth",
    "borderDash",
    "borderDashOffset",
    "borderCapStyle",
    "borderJoinStyle",
    "tension",
    "fill",
    "stepped",
    "cubicInterpolationMode",
    "spanGaps",
];
/// The element keys a dataset reads from `options.elements.bar`.
const BAR_KEYS: &[&str] = &[
    "backgroundColor",
    "borderColor",
    "borderWidth",
    "borderSkipped",
    "borderRadius",
];
/// The element keys a dataset reads from `options.elements.arc`. `spacing` is left out:
/// the doughnut controller sizes its rings from the dataset's own `spacing`, not the
/// element's.
const ARC_KEYS: &[&str] = &[
    "backgroundColor",
    "borderColor",
    "borderWidth",
    "offset",
    "borderRadius",
];
/// The `options.elements.point` keys, with the dataset key a line dataset sets for each.
const POINT_KEYS: &[(&str, &str)] = &[
    ("backgroundColor", "pointBackgroundColor"),
    ("borderColor", "pointBorderColor"),
    ("borderWidth", "pointBorderWidth"),
    ("radius", "pointRadius"),
    ("pointStyle", "pointStyle"),
    ("rotation", "pointRotation"),
];
/// The option keys the root `options` scope supplies to every element.
const ROOT_KEYS: &[&str] = &["backgroundColor", "borderColor"];
/// Element width keys whose explicit `null` stops Chart.js's resolution and draws like 0
/// (an element skips a falsy border width or a radius under 0.1).
const NULL_AS_ZERO_KEYS: &[&str] = &["borderWidth", "radius"];
/// What a [`NULL_AS_ZERO_KEYS`] `null` resolves to.
static ZERO: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| Value::from(0.0));
/// Option keys that name a color, for the Colors plugin's check.
const COLOR_KEYS: &[&str] = &["backgroundColor", "borderColor"];

/// The element options keys this frontend reads, by element.
/// chartjs-plugin-annotation's element scopes, `options.elements.<type>Annotation`, by the
/// annotation type that reads them.
pub(super) const ANNOTATION_SCOPES: &[(&str, &str)] = &[
    ("boxAnnotation", "box"),
    ("ellipseAnnotation", "ellipse"),
    ("labelAnnotation", "label"),
    ("lineAnnotation", "line"),
    ("pointAnnotation", "point"),
    ("polygonAnnotation", "polygon"),
];

pub(super) const ELEMENT_KEYS: &[(&str, &[&str])] = &[
    ("line", LINE_KEYS),
    ("bar", BAR_KEYS),
    ("arc", ARC_KEYS),
    (
        "point",
        &[
            "backgroundColor",
            "borderColor",
            "borderWidth",
            "radius",
            "pointStyle",
            "rotation",
        ],
    ),
];

/// Chart.js `options.plugins.colors`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ColorsPlugin {
    /// `enabled` (default `true`). `plugins.colors: false` turns the plugin off too.
    pub(super) enabled: bool,
    /// `forceOverride`: color every dataset, replacing the colors it sets.
    pub(super) force_override: bool,
}

impl ColorsPlugin {
    /// Reads the plugin options from a chart's `options`.
    pub(super) fn from_options(options: &Map<String, Value>) -> Self {
        let colors = options
            .get("plugins")
            .and_then(|plugins| plugins.get("colors"));
        // Chart.js skips a plugin whose options are `false` or `null`, and an `enabled`
        // resolved to `null` (or any falsy value) stands it down too; a missing key keeps
        // the default `true`.
        match colors {
            Some(Value::Bool(false) | Value::Null) => Self {
                enabled: false,
                force_override: false,
            },
            Some(Value::Object(colors)) => Self {
                enabled: colors.get("enabled").is_none_or(truthy),
                force_override: present(colors.get("forceOverride")).is_some_and(truthy),
            },
            _ => Self {
                enabled: true,
                force_override: false,
            },
        }
    }

    /// Whether the plugin does anything but its default (color the datasets unless a
    /// color is set somewhere).
    fn changes_defaults(self) -> bool {
        !self.enabled || self.force_override
    }
}

/// Whether `options` sets anything this module resolves into the datasets.
pub(super) fn has_element_defaults(options: &Map<String, Value>) -> bool {
    ColorsPlugin::from_options(options).changes_defaults()
        || options
            .get("elements")
            .and_then(Value::as_object)
            .is_some_and(|elements| !elements.is_empty())
        || ROOT_KEYS
            .iter()
            .any(|key| present(options.get(*key)).is_some())
}

/// Whether the dataset sets no color for `key`: missing, `null` or `""` (an empty string
/// is no color; Chart.js would keep the canvas's previous fill).
fn unset(dataset: &Map<String, Value>, key: &str) -> bool {
    present(dataset.get(key)).is_none_or(|value| value.as_str() == Some(""))
}

/// A value Chart.js finds in a scope. `null` is treated as unset here; an element scope's
/// `null` width or radius resolves to 0 instead ([`NULL_AS_ZERO_KEYS`]).
fn present(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| !value.is_null())
}

/// Whether a scope value of `key` may be copied into every dataset. Element defaults are
/// single values: a per-datum array, or an object other than a `fill` or `borderRadius`
/// object, would be cloned once per dataset.
fn copyable(key: &str, value: &Value) -> bool {
    // A color that is no string draws nothing in Chart.js; it is not copied.
    if COLOR_KEYS.contains(&key) {
        return value.is_string();
    }
    let scalar = |value: &Value| !matches!(value, Value::Array(_) | Value::Object(_));
    match value {
        Value::Array(items) => {
            key == "borderDash"
                && items.len() <= crate::guard::MAX_BORDER_DASH_ELEMENTS
                && items.iter().all(scalar)
        }
        Value::Object(entries) => {
            matches!(key, "fill" | "borderRadius")
                && entries.len() <= 4
                && entries.values().all(|entry| match entry {
                    Value::Object(inner) => inner.len() <= 4 && inner.values().all(scalar),
                    other => scalar(other),
                })
        }
        _ => true,
    }
}

/// Rejects element defaults that are not single values ([`copyable`]), for strict parsing.
pub(super) fn check_element_defaults(options: &Map<String, Value>) -> Result<(), String> {
    let check = |path: String, key: &str, value: &Value| {
        if copyable(key, value) {
            Ok(())
        } else {
            Err(format!("{path} must be a single value"))
        }
    };
    for key in ROOT_KEYS {
        if let Some(value) = present(options.get(*key)) {
            check(format!("options.{key}"), key, value)?;
        }
    }
    for key in ROOT_KEYS {
        if let Some(value) = present(options.get(*key))
            && !value.is_string()
        {
            return Err(format!("options.{key} must be a color string"));
        }
    }
    let elements = match options.get("elements") {
        None | Some(Value::Null) => return Ok(()),
        Some(Value::Object(elements)) => elements,
        Some(_) => return Err("options.elements must be an object".to_string()),
    };
    for (name, element) in elements {
        // The annotation plugin's scopes are checked with the plugin.
        if ANNOTATION_SCOPES.iter().any(|(scope, _)| scope == name) {
            continue;
        }
        let element = match element {
            Value::Null => continue,
            Value::Object(element) => element,
            _ => return Err(format!("options.elements.{name} must be an object")),
        };
        // A null value is unset, as at the root.
        for (key, value) in element.iter().filter(|(_, value)| !value.is_null()) {
            check(format!("options.elements.{name}.{key}"), key, value)?;
        }
    }
    Ok(())
}

/// Types every element default by the published schema, also the ones a dataset's own
/// value hides (strict parsing, after the key names are checked).
pub(super) fn check_element_types(options: &Map<String, Value>) -> Result<(), String> {
    match options.get("elements") {
        Some(elements @ Value::Object(_)) => {
            serde_json::from_value::<ElementsOptions>(elements.clone())
                .map(drop)
                .map_err(|error| format!("options.elements is invalid: {error}"))
        }
        _ => Ok(()),
    }
}

/// The elements a dataset draws.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// A line (or radar) dataset: one line element and point elements.
    Line,
    /// Points alone (scatter without `showLine`, bubble). A bubble datum's own `r` wins
    /// over the radius default.
    Points,
    Bar,
    Arc,
}

fn dataset_kind(chart_type: &str, dataset: &Map<String, Value>) -> Option<Kind> {
    let kind = dataset
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or(chart_type);
    Some(match kind {
        "line" | "radar" => Kind::Line,
        // Chart.js scatter draws a line element only when `showLine` is set.
        "scatter" if dataset.get("showLine").is_some_and(truthy) => Kind::Line,
        "scatter" | "bubble" => Kind::Points,
        "bar" => Kind::Bar,
        "pie" | "doughnut" | "polarArea" => Kind::Arc,
        _ => return None,
    })
}

/// JavaScript truthiness of a JSON value.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// The chart's element and root scopes.
struct Scopes<'a> {
    elements: Option<&'a Map<String, Value>>,
    root: &'a Map<String, Value>,
}

impl<'a> Scopes<'a> {
    fn element(&self, element: &str, key: &str) -> Option<&'a Value> {
        let value = self
            .elements
            .and_then(|elements| elements.get(element))
            .and_then(Value::as_object)
            .and_then(|options| options.get(key));
        if value.is_some_and(Value::is_null) && NULL_AS_ZERO_KEYS.contains(&key) {
            return Some(&ZERO);
        }
        present(value).filter(|value| copyable(key, value))
    }

    /// The value of `key` from `options.elements.<element>`, then the root `options`.
    fn resolve(&self, element: &str, key: &str) -> Option<&'a Value> {
        self.element(element, key).or_else(|| {
            ROOT_KEYS
                .contains(&key)
                .then(|| present(self.root.get(key)))
                .flatten()
                .filter(|value| copyable(key, value))
        })
    }

    /// Chart.js Colors plugin: any color in the root options or an element's options turns
    /// the automatic palette off for the whole chart.
    fn sets_colors(&self) -> bool {
        let in_root = COLOR_KEYS
            .iter()
            .any(|key| self.root.get(*key).is_some_and(truthy));
        let in_elements = self.elements.is_some_and(|elements| {
            elements
                .values()
                .filter_map(Value::as_object)
                .any(|options| {
                    COLOR_KEYS
                        .iter()
                        .any(|key| options.get(*key).is_some_and(truthy))
                })
        });
        in_root || in_elements
    }
}

/// Approximate heap bytes of a JSON value, for the expansion budget.
fn value_bytes(value: &Value) -> usize {
    const NODE: usize = 16;
    NODE + match value {
        Value::String(text) => text.len(),
        Value::Array(items) => items.iter().map(value_bytes).sum(),
        Value::Object(entries) => entries
            .iter()
            .map(|(key, value)| key.len() + value_bytes(value))
            .sum(),
        _ => 0,
    }
}

/// Writes defaults into datasets within [`MAX_ELEMENT_DEFAULT_BYTES`].
#[derive(Default)]
struct Writer {
    bytes: usize,
}

impl Writer {
    fn insert(
        &mut self,
        dataset: &mut Map<String, Value>,
        key: &str,
        value: Value,
    ) -> Result<(), String> {
        self.bytes = self
            .bytes
            .saturating_add(key.len())
            .saturating_add(value_bytes(&value));
        if self.bytes > MAX_ELEMENT_DEFAULT_BYTES {
            return Err(format!(
                "options.elements / root colors / plugins.colors.forceOverride would copy more than {MAX_ELEMENT_DEFAULT_BYTES} bytes into the datasets"
            ));
        }
        dataset.insert(key.to_owned(), value);
        Ok(())
    }
}

/// Writes the element defaults of `options` into every dataset that leaves them unset.
pub(super) fn apply_element_defaults(spec: &mut Value) -> Result<(), String> {
    let Some(top) = spec.as_object_mut() else {
        return Ok(());
    };
    let chart_type = top
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let Some(options) = top.get("options").and_then(Value::as_object).cloned() else {
        return Ok(());
    };
    let scopes = Scopes {
        elements: options.get("elements").and_then(Value::as_object),
        root: &options,
    };
    let colors = ColorsPlugin::from_options(&options);
    let palette_off = !colors.enabled || (!colors.force_override && scopes.sets_colors());
    let force_palette = (colors.enabled && colors.force_override).then(|| Palette::new(&options));
    let Some(datasets) = top
        .get_mut("data")
        .and_then(|data| data.get_mut("datasets"))
        .and_then(Value::as_array_mut)
    else {
        return Ok(());
    };
    let mut writer = Writer::default();
    if let Some(palette) = force_palette {
        force_colors(&mut writer, datasets, &chart_type, &palette)?;
    }
    for dataset in datasets.iter_mut().filter_map(Value::as_object_mut) {
        if let Some(kind) = dataset_kind(&chart_type, dataset) {
            apply_to_dataset(&mut writer, dataset, kind, &scopes, palette_off)?;
        } else if !colors.enabled {
            // Plugin chart types whose `options.elements` this module does not read still
            // lose the palette with the Colors plugin off. The outlabels controllers extend
            // Chart.js's pie, whose arcs keep their white border.
            let keys: &[&str] = match dataset
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or(&chart_type)
            {
                "outlabeledPie" | "outlabeledDoughnut" => &["backgroundColor"],
                "boxplot" | "violin" | "horizontalViolin" => COLOR_KEYS,
                _ => &[],
            };
            for key in keys {
                if unset(dataset, key) {
                    writer.insert(dataset, key, Value::from(DEFAULT_COLOR))?;
                }
            }
        }
    }
    Ok(())
}

fn apply_to_dataset(
    writer: &mut Writer,
    dataset: &mut Map<String, Value>,
    kind: Kind,
    scopes: &Scopes<'_>,
    palette_off: bool,
) -> Result<(), String> {
    let own = |dataset: &Map<String, Value>, key: &str| dataset.contains_key(key);
    let (element, keys) = match kind {
        Kind::Line => ("line", LINE_KEYS),
        Kind::Bar => ("bar", BAR_KEYS),
        Kind::Arc => ("arc", ARC_KEYS),
        Kind::Points => ("point", &[][..]),
    };
    // Keys the dataset sets itself, before anything is written into it.
    let set_by_dataset: Vec<bool> = POINT_KEYS
        .iter()
        .map(|(key, _)| own(dataset, key))
        .collect();
    let mut written = Vec::new();
    for key in keys {
        if own(dataset, key) {
            continue;
        }
        if let Some(value) = scopes.resolve(element, key) {
            let value = if *key == "spanGaps" {
                // The line element joins every gap whenever its `spanGaps` is truthy; only the
                // dataset's own number limits the gap length.
                Value::Bool(truthy(value))
            } else {
                value.clone()
            };
            writer.insert(dataset, key, value)?;
            written.push(*key);
        }
    }

    match kind {
        Kind::Line => {
            for (i, (key, prefixed)) in POINT_KEYS.iter().enumerate() {
                if own(dataset, prefixed) || set_by_dataset[i] {
                    continue;
                }
                let value = scopes.resolve("point", key).cloned().or_else(|| {
                    // The line's own value was written into the dataset's unprefixed key,
                    // which the points would otherwise inherit: give them Chart.js's
                    // point default instead.
                    written.contains(key).then(|| match *key {
                        "borderWidth" => Value::from(DEFAULT_POINT_BORDER_WIDTH),
                        _ => Value::from(DEFAULT_COLOR),
                    })
                });
                if let Some(value) = value {
                    writer.insert(dataset, prefixed, value)?;
                }
            }
        }
        Kind::Points => {
            for (key, prefixed) in POINT_KEYS {
                // Points alone read the unprefixed color and width keys of their dataset.
                let target = if COLOR_KEYS.contains(key) || *key == "borderWidth" {
                    *key
                } else {
                    prefixed
                };
                if own(dataset, target) || own(dataset, prefixed) {
                    continue;
                }
                if let Some(value) = scopes.resolve("point", key) {
                    writer.insert(dataset, target, value.clone())?;
                }
            }
        }
        Kind::Bar | Kind::Arc => {}
    }

    if palette_off {
        // The Colors plugin stood down: whatever no scope colors takes Chart.js's default.
        // An arc's border keeps its own white default.
        let colors: &[&str] = if kind == Kind::Arc {
            &["backgroundColor"]
        } else {
            COLOR_KEYS
        };
        for key in colors {
            if unset(dataset, key) {
                writer.insert(dataset, key, Value::from(DEFAULT_COLOR))?;
            }
        }
    }
    Ok(())
}

/// The colors the Colors plugin hands out: Chart.js's seven, or a fulgur `options.theme.palette`.
struct Palette {
    colors: Vec<crate::ir::Color>,
    /// A theme palette keeps the alpha of its translucent entries.
    custom: bool,
}

impl Palette {
    fn new(options: &Map<String, Value>) -> Self {
        let custom: Vec<_> = options
            .get("theme")
            .and_then(|theme| theme.get("palette"))
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(crate::color::parse_color)
                    .collect()
            })
            .unwrap_or_default();
        if custom.is_empty() {
            Self {
                colors: crate::palette::PALETTE.to_vec(),
                custom: false,
            }
        } else {
            Self {
                colors: custom,
                custom: true,
            }
        }
    }

    /// Color `i` as a CSS color, at `alpha` unless a theme entry is translucent itself.
    fn css(&self, i: usize, alpha: f32) -> Value {
        let color = self.colors[i % self.colors.len()];
        let alpha = if self.custom && color.a < 1.0 {
            color.a
        } else {
            alpha
        };
        Value::from(format!(
            "rgba({}, {}, {}, {alpha})",
            color.r, color.g, color.b
        ))
    }
}

/// Chart.js Colors plugin with `forceOverride`: every dataset takes the palette, whatever
/// it sets (`getColorizer`). One counter runs across the datasets: a pie or doughnut ring
/// takes one solid color per slice as its `backgroundColor`, a polar area ring one
/// half-transparent color per slice, any other dataset the next color as its
/// `borderColor` and, half transparent, its `backgroundColor`. Arc borders are left alone.
fn force_colors(
    writer: &mut Writer,
    datasets: &mut [Value],
    chart_type: &str,
    palette: &Palette,
) -> Result<(), String> {
    let mut next = 0usize;
    for dataset in datasets.iter_mut().filter_map(Value::as_object_mut) {
        let kind = dataset
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or(chart_type)
            .to_owned();
        let slices = || {
            dataset
                .get("data")
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        };
        match kind.as_str() {
            "pie" | "doughnut" | "outlabeledPie" | "outlabeledDoughnut" | "polarArea" => {
                let alpha = if kind == "polarArea" { 0.5 } else { 1.0 };
                let count = slices();
                let colors = (0..count)
                    .map(|slice| palette.css(next.wrapping_add(slice), alpha))
                    .collect();
                next = next.wrapping_add(count);
                writer.insert(dataset, "backgroundColor", Value::Array(colors))?;
            }
            // Chart.js dataset types; fulgur-only types (progress, sparkline) keep their own
            // colors but still take a palette slot, as any dataset with a controller does.
            "line" | "bar" | "radar" | "scatter" | "bubble" | "boxplot" | "violin"
            | "horizontalViolin" => {
                writer.insert(dataset, "borderColor", palette.css(next, 1.0))?;
                writer.insert(dataset, "backgroundColor", palette.css(next, 0.5))?;
                next = next.wrapping_add(1);
            }
            _ => next = next.wrapping_add(1),
        }
    }
    Ok(())
}
