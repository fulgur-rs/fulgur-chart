//! `options.plugins.annotation` (chartjs-plugin-annotation 3.1.0): line, box, label,
//! point, ellipse and polygon annotations on bar, line and mixed charts.
//!
//! Each annotation is resolved against the defaults of its type, then `common` (the plugin's
//! last option fallback, so it only fills keys the type leaves undefined), and parsed
//! against the scales it names. Events, animations and scriptable options are not
//! drawn; strict mode rejects them.

use serde_json::Value;

use crate::color::parse_color;
use crate::ir::{
    AnnotationArrowHead, AnnotationArrows, AnnotationAxis, AnnotationCallout, AnnotationDrawTime,
    AnnotationFont, AnnotationLabel, AnnotationPosition, AnnotationShadow, AnnotationShape,
    AnnotationSize, CalloutSide, ChartJsAnnotation, ChartSpec, Color, DatasetPointStyle,
    LegendTextAlign, LineCap, LineJoin, Theme, TimeOptions,
};
use crate::schema::common::ScaleBound;

use super::{check_object, parse_temporal_string, resolve_title_line_height};

/// How a scale reads an annotation value (`scale.parse`).
#[derive(Clone, Copy)]
pub(super) enum ScaleParser<'a> {
    /// A category scale over these labels.
    Category(&'a [String]),
    /// A time scale.
    Temporal(&'a TimeOptions),
    /// A linear or logarithmic scale.
    Linear,
}

/// The scales of the chart, as the plugin finds them by id.
pub(super) struct Scales<'a> {
    /// Whether the index scale runs along y (`indexAxis: "y"`).
    pub horizontal: bool,
    /// The index scale's id: `x` (else the first declared x scale), or `y` on a
    /// horizontal chart.
    pub index_id: &'a str,
    /// Another id that finds the index scale: the scale `x` Chart.js adds when the first
    /// declared x scale has another name and a dataset names none. It shows the same
    /// labels.
    pub index_alias: Option<&'a str>,
    pub index: ScaleParser<'a>,
    /// The value scale ids, in [`AnnotationAxis::Value`] order.
    pub value_ids: &'a [String],
    pub values: Vec<ScaleParser<'a>>,
}

impl Scales<'_> {
    fn by_id(&self, id: &str) -> Option<AnnotationAxis> {
        if id == self.index_id || self.index_alias == Some(id) {
            return Some(AnnotationAxis::Index);
        }
        self.value_ids
            .iter()
            .position(|known| known == id)
            .map(AnnotationAxis::Value)
    }

    /// `retrieveScaleID`: the scale named by `xScaleID` / `yScaleID`, else the chart's first
    /// scale along that axis.
    fn along(&self, axis: char, id: Option<&str>) -> Option<AnnotationAxis> {
        if let Some(id) = id {
            return self.by_id(id);
        }
        let index_axis = if self.horizontal { 'y' } else { 'x' };
        Some(if axis == index_axis {
            AnnotationAxis::Index
        } else {
            AnnotationAxis::Value(0)
        })
    }

    fn parser(&self, axis: AnnotationAxis) -> ScaleParser<'_> {
        match axis {
            AnnotationAxis::Index => self.index,
            AnnotationAxis::Value(index) => self
                .values
                .get(index)
                .copied()
                .unwrap_or(ScaleParser::Linear),
        }
    }

    fn id(&self, axis: AnnotationAxis) -> &str {
        match axis {
            AnnotationAxis::Index => self.index_id,
            AnnotationAxis::Value(index) => self.value_ids.get(index).map_or("y", String::as_str),
        }
    }
}

/// `scaleValue`'s reading of a value: a number is used as it is, anything else goes through
/// the scale's `parse`. `None` is unset or unparsable.
fn parse_value(
    parser: ScaleParser<'_>,
    value: Option<&Value>,
    path: &str,
    strict: bool,
) -> Result<Option<f64>, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    if let Some(number) = value.as_f64() {
        return Ok(Some(number).filter(|number| number.is_finite()));
    }
    let Some(text) = value.as_str() else {
        return if strict {
            Err(format!("{path}: expected a number or a string"))
        } else {
            Ok(None)
        };
    };
    let parsed = match parser {
        // `CategoryScale.parse`: the label's index, unless the label repeats; the index is
        // rounded and kept inside the labels.
        ScaleParser::Category(labels) => {
            let mut matches = labels
                .iter()
                .enumerate()
                .filter(|(_, label)| label.as_str() == text);
            match (matches.next(), matches.next()) {
                (Some((index, _)), None) => Some(index as f64),
                (Some(_), Some(_)) => {
                    if strict {
                        return Err(format!(
                            "{path}: label `{text}` appears more than once in data.labels"
                        ));
                    }
                    None
                }
                (None, _) => {
                    // The plugin would add the label to the scale for this one value.
                    if strict {
                        return Err(format!("{path}: `{text}` is not in data.labels"));
                    }
                    None
                }
            }
        }
        ScaleParser::Temporal(options) => match parse_temporal_string(path, text, options) {
            Ok(millis) => Some(millis as f64),
            Err(error) if strict => return Err(error),
            Err(_) => None,
        },
        ScaleParser::Linear => {
            let parsed = ScaleBound::Label(text.to_owned()).number();
            if parsed.is_none() && strict {
                return Err(format!("{path}: `{text}` is not a number"));
            }
            parsed
        }
    };
    Ok(parsed)
}

/// The annotations of a chart and how far they widen its value scales.
pub(super) struct Parsed {
    pub annotations: Vec<ChartJsAnnotation>,
    /// For each value scale, the smallest and largest value its annotations name
    /// (`adjustScaleRange`).
    pub value_limits: Vec<(f64, f64)>,
    /// The same for a time or linear index scale (a category scale clamps the values it
    /// parses to its labels, so annotations never widen it).
    pub index_limits: (f64, f64),
}

/// The annotation type: `resolveType` draws a line for a missing or unknown `type`.
/// `doughnutLabel` keeps its name, and fulgur does not draw it.
fn annotation_type(options: &Value) -> &str {
    match options.get("type").and_then(Value::as_str) {
        Some(kind @ ("box" | "label" | "point" | "ellipse" | "polygon" | "doughnutLabel")) => kind,
        _ => "line",
    }
}

/// The keys an annotation of `kind` takes from `common`: the plugin looks there only after
/// the type's own defaults, so only keys the type leaves undefined come from it.
fn inherited_keys(kind: &str) -> &'static [&'static str] {
    match kind {
        "line" => &[
            "xMin", "xMax", "yMin", "yMax", "xScaleID", "yScaleID", "drawTime", "scaleID", "value",
            "endValue",
        ],
        "label" | "point" | "polygon" => &[
            "xMin", "xMax", "yMin", "yMax", "xScaleID", "yScaleID", "drawTime", "xValue", "yValue",
        ],
        _ => &[
            "xMin", "xMax", "yMin", "yMax", "xScaleID", "yScaleID", "drawTime",
        ],
    }
}

/// Every key `common` can give some annotation type.
const COMMON_INHERITED: &[&str] = &[
    "xMin", "xMax", "yMin", "yMax", "xScaleID", "yScaleID", "drawTime", "scaleID", "value",
    "endValue", "xValue", "yValue",
];

/// The `options.elements.<type>Annotation` scope an annotation of `kind` reads.
fn element_scope<'a>(elements: Option<&'a Value>, kind: &str) -> Option<&'a Value> {
    let name = super::chartjs_elements::ANNOTATION_SCOPES
        .iter()
        .find(|(_, scope_kind)| *scope_kind == kind)?
        .0;
    elements?.get(name).filter(|scope| scope.is_object())
}

/// The most values (numbers, strings, list items, object entries) an element scope may hold.
const MAX_SCOPE_VALUES: usize = 256;

/// The bytes an element scope copies into each annotation (keys and strings, and 8 for
/// every value), or `None` past [`MAX_SCOPE_VALUES`] values.
fn scope_bytes(value: &Value, budget: &mut usize) -> Option<usize> {
    *budget = budget.checked_sub(1)?;
    Some(match value {
        Value::String(text) => 8 + text.len(),
        Value::Array(items) => {
            let mut total = 8;
            for item in items {
                total += scope_bytes(item, budget)?;
            }
            total
        }
        Value::Object(entries) => {
            let mut total = 8;
            for (key, entry) in entries {
                total += key.len() + scope_bytes(entry, budget)?;
            }
            total
        }
        _ => 8,
    })
}

/// The element scopes that may be copied into the annotations of `list`: a scope is
/// copied into every annotation of its type, so all its copies together stay within
/// [`crate::guard::DEFAULT_MAX_TOTAL_TEXT_BYTES`]. Returns the scopes that do and, for
/// strict mode, the name of the first that does not.
fn usable_scopes(
    elements: Option<&Value>,
    list: &[(String, &Value)],
) -> (Option<Value>, Option<&'static str>) {
    let Some(elements) = elements.and_then(Value::as_object) else {
        return (None, None);
    };
    let mut usable = serde_json::Map::new();
    let mut refused = None;
    for (name, kind) in super::chartjs_elements::ANNOTATION_SCOPES {
        let Some(scope) = elements.get(*name).filter(|scope| scope.is_object()) else {
            continue;
        };
        let copies = list
            .iter()
            .filter(|(_, raw)| raw.is_object() && annotation_type(raw) == *kind)
            .count();
        let fits = scope_bytes(scope, &mut MAX_SCOPE_VALUES.clone()).is_some_and(|bytes| {
            bytes.saturating_mul(copies) <= crate::guard::DEFAULT_MAX_TOTAL_TEXT_BYTES
        });
        if fits {
            usable.insert((*name).to_owned(), scope.clone());
        } else if refused.is_none() {
            refused = Some(*name);
        }
    }
    (Some(Value::Object(usable)), refused)
}

/// Each annotation's options with what it takes from its element scope and `common`, for
/// checks outside this module.
pub(super) fn resolved_annotations(plugin: Option<&Value>, elements: Option<&Value>) -> Vec<Value> {
    let Some(plugin) = plugin.filter(|plugin| plugin.is_object()) else {
        return Vec::new();
    };
    let common = plugin.get("common").filter(|common| common.is_object());
    let list = annotation_list(plugin);
    let (scopes, _) = usable_scopes(elements, &list);
    list.iter()
        .map(|(_, raw)| with_defaults(raw, scopes.as_ref(), common))
        .collect()
}

/// Fills in what `options` leaves unset from `scope`: an own value, `null` included, wins,
/// and an object on both sides is filled in key by key, as Chart.js's option resolver does.
fn fill_from_scope(
    options: &mut serde_json::Map<String, Value>,
    scope: &serde_json::Map<String, Value>,
) {
    for (key, value) in scope {
        match (options.get_mut(key), value) {
            (Some(Value::Object(own)), Value::Object(inner)) => fill_from_scope(own, inner),
            (Some(_), _) => {}
            (None, _) => {
                options.insert(key.clone(), value.clone());
            }
        }
    }
}

/// An annotation's options with what it takes from its element scope
/// (`options.elements.<type>Annotation`, every key, after its own) and from `common`.
/// `elements` holds only the scopes [`usable_scopes`] lets through.
fn with_defaults(raw: &Value, elements: Option<&Value>, common: Option<&Value>) -> Value {
    let scope = element_scope(elements, annotation_type(raw)).and_then(Value::as_object);
    match (scope, raw.as_object()) {
        (Some(scope), Some(map)) => {
            let mut map = map.clone();
            fill_from_scope(&mut map, scope);
            with_common(&Value::Object(map), common)
        }
        _ => with_common(raw, common),
    }
}

/// An annotation's options with the keys it takes from `common`. Only scalar values are
/// copied, and strings only up to the label length limit, so a large `common` is not
/// copied into every annotation.
fn with_common(raw: &Value, common: Option<&Value>) -> Value {
    let mut options = raw.clone();
    let (Some(common), Some(map)) = (common, options.as_object_mut()) else {
        return options;
    };
    for key in inherited_keys(annotation_type(raw)) {
        // An own value, `null` included, stops the lookup before `common`.
        if map.contains_key(*key) {
            continue;
        }
        let Some(value) = common.get(*key) else {
            continue;
        };
        let small = match value {
            Value::Number(_) | Value::Bool(_) => true,
            Value::String(text) => text.len() <= crate::guard::DEFAULT_MAX_LABEL_BYTES,
            _ => false,
        };
        if small {
            map.insert((*key).to_owned(), value.clone());
        }
    }
    if annotation_type(raw) == "line"
        && let Some(common_label) = common.get("label").and_then(Value::as_object)
        && let Some(Value::Object(label)) = map.get_mut("label")
    {
        fill_line_label_from_common(label, common_label);
    }
    options
}

/// The keys of a line label that `common.label` gives: the ones the line type's label
/// defaults leave undefined (a box or ellipse label falls back to its box instead).
const COMMON_LABEL_KEYS: &[&str] = &["drawTime", "z", "textStrokeColor", "font"];
/// The same for the label's `font`.
const COMMON_LABEL_FONT_KEYS: &[&str] = &["family", "lineHeight", "size", "style"];

/// A short scalar `common` may hand down to every annotation.
fn small_common_value(value: &Value) -> bool {
    match value {
        Value::Number(_) | Value::Bool(_) => true,
        Value::String(text) => text.len() <= crate::guard::DEFAULT_MAX_LABEL_BYTES,
        _ => false,
    }
}

/// Fills a line label's unset [`COMMON_LABEL_KEYS`] from `common.label`; an own font
/// object is filled key by key. A font list is left as it is.
fn fill_line_label_from_common(
    label: &mut serde_json::Map<String, Value>,
    common: &serde_json::Map<String, Value>,
) {
    for key in ["drawTime", "z", "textStrokeColor"] {
        if label.contains_key(key) {
            continue;
        }
        if let Some(value) = common.get(key).filter(|value| small_common_value(value)) {
            label.insert(key.to_owned(), value.clone());
        }
    }
    let Some(common_font) = common.get("font").and_then(Value::as_object) else {
        return;
    };
    let font = match label
        .entry("font")
        .or_insert_with(|| Value::Object(serde_json::Map::new()))
    {
        Value::Object(font) => font,
        _ => return,
    };
    for key in COMMON_LABEL_FONT_KEYS {
        if font.contains_key(*key) {
            continue;
        }
        if let Some(value) = common_font
            .get(*key)
            .filter(|value| small_common_value(value))
        {
            font.insert((*key).to_owned(), value.clone());
        }
    }
}

/// The annotations of `options.plugins.annotation` as an object (by id) or an array.
fn annotation_list(plugin: &Value) -> Vec<(String, &Value)> {
    match plugin.get("annotations") {
        Some(Value::Object(map)) => map
            .iter()
            .map(|(id, value)| (format!("annotations.{id}"), value))
            .collect(),
        Some(Value::Array(items)) => items
            .iter()
            .enumerate()
            .map(|(index, value)| (format!("annotations[{index}]"), value))
            .collect(),
        _ => Vec::new(),
    }
}

/// Chart.js's default color (`Chart.defaults.color`).
const DEFAULT_COLOR: Color = Color {
    r: 0x66,
    g: 0x66,
    b: 0x66,
    a: 1.0,
};

const BLACK: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 1.0,
};

const WHITE: Color = Color {
    r: 255,
    g: 255,
    b: 255,
    a: 1.0,
};

/// Reads `options.plugins.annotation`.
pub(super) fn parse(
    plugin: Option<&Value>,
    elements: Option<&Value>,
    scales: &Scales<'_>,
    theme: &Theme,
    strict: bool,
) -> Result<Parsed, String> {
    let mut parsed = Parsed {
        annotations: Vec::new(),
        value_limits: vec![(f64::INFINITY, f64::NEG_INFINITY); scales.value_ids.len().max(1)],
        index_limits: (f64::INFINITY, f64::NEG_INFINITY),
    };
    let Some(plugin) = plugin.filter(|plugin| plugin.is_object()) else {
        return Ok(parsed);
    };
    let clip = plugin.get("clip").and_then(Value::as_bool).unwrap_or(true);
    let common = plugin.get("common").filter(|common| common.is_object());
    let list = annotation_list(plugin);
    // Each annotation copies `common`: refuse a list past the limit before copying.
    if list.len() > crate::guard::MAX_ANNOTATIONS {
        return Err(format!(
            "options.plugins.annotation has {} annotations, more than the limit {}",
            list.len(),
            crate::guard::MAX_ANNOTATIONS
        ));
    }
    let (scopes, _) = usable_scopes(elements, &list);
    for (path, raw) in list {
        let path = format!("options.plugins.annotation.{path}");
        if !raw.is_object() {
            if strict {
                return Err(format!("{path}: expected an object"));
            }
            continue;
        }
        let options = with_defaults(raw, scopes.as_ref(), common);
        // `afterDataLimits` widens the scales for every displayed annotation, whether or
        // not it draws anything.
        // `isNotDoughnutLabel`: doughnut labels never widen a scale.
        if annotation_type(&options) != "doughnutLabel"
            && options.get("display").and_then(Value::as_bool) != Some(false)
            && options.get("adjustScaleRange").and_then(Value::as_bool) != Some(false)
        {
            widen_limits(&options, &path, scales, &mut parsed, strict)?;
        }
        if let Some(annotation) = resolve(&options, &path, scales, theme, clip, strict)? {
            parsed.annotations.push(annotation);
        }
    }
    Ok(parsed)
}

/// `getScaleLimits`: the values an annotation names on each value scale. A line with a
/// matching `scaleID` counts its `value` / `endValue`, any other annotation the min / max /
/// value of the axis its scale runs along.
fn widen_limits(
    options: &Value,
    path: &str,
    scales: &Scales<'_>,
    parsed: &mut Parsed,
    strict: bool,
) -> Result<(), String> {
    let scale_id = options.get("scaleID").and_then(Value::as_str);
    let value_along = if scales.horizontal { 'x' } else { 'y' };
    let index_along = if scales.horizontal { 'y' } else { 'x' };
    // A category index scale clamps the values it parses to its labels.
    let widens_index = !matches!(scales.index, ScaleParser::Category(_));
    let axes = (0..parsed.value_limits.len())
        .map(|index| (AnnotationAxis::Value(index), value_along))
        .chain(widens_index.then_some((AnnotationAxis::Index, index_along)));
    for (axis, along) in axes.collect::<Vec<_>>() {
        let id = scales.id(axis);
        let keys: &[&str] = if scale_id == Some(id) {
            &["value", "endValue"]
        } else {
            let own_id = options
                .get(if along == 'x' { "xScaleID" } else { "yScaleID" })
                .and_then(Value::as_str);
            if scales.along(along, own_id) != Some(axis) {
                continue;
            }
            if along == 'x' {
                &["xMin", "xMax", "xValue"]
            } else {
                &["yMin", "yMax", "yValue"]
            }
        };
        let limit = match axis {
            AnnotationAxis::Index => &mut parsed.index_limits,
            AnnotationAxis::Value(index) => &mut parsed.value_limits[index],
        };
        for key in keys {
            if let Some(value) = parse_value(
                scales.parser(axis),
                options.get(*key),
                &format!("{path}.{key}"),
                strict,
            )? {
                limit.0 = limit.0.min(value);
                limit.1 = limit.1.max(value);
            }
        }
    }
    Ok(())
}

/// Moves index-scale values by `start`, the first label a category `min` keeps: the
/// layout counts categories from there.
pub(super) fn shift_index_values(annotations: &mut [ChartJsAnnotation], start: f64) {
    if start == 0.0 {
        return;
    }
    let shift = |value: &mut Option<f64>| {
        if let Some(value) = value.as_mut() {
            *value -= start;
        }
    };
    for annotation in annotations {
        if annotation.x_scale == Some(AnnotationAxis::Index) {
            shift(&mut annotation.x_min);
            shift(&mut annotation.x_max);
            shift(&mut annotation.x_value);
        }
        if annotation.y_scale == Some(AnnotationAxis::Index) {
            shift(&mut annotation.y_min);
            shift(&mut annotation.y_max);
            shift(&mut annotation.y_value);
        }
        if let AnnotationShape::Line {
            scale: Some(AnnotationAxis::Index),
            value,
            end_value,
            ..
        } = &mut annotation.shape
        {
            shift(value);
            shift(end_value);
        }
    }
}

/// Widens the value scales over the annotations' values, as `adjustScaleRange` does in
/// `afterDataLimits`: only a scale bound with no `min` / `suggestedMin` (`max` /
/// `suggestedMax`) moves, and only outwards, which is what a suggested bound does.
pub(super) fn adjust_scale_ranges(spec: &mut ChartSpec, parsed: &Parsed, horizontal: bool) {
    let widen = |axis: &mut crate::ir::AxisSpec, (min, max): (f64, f64)| {
        if min.is_finite()
            && !(axis.min.is_some() || axis.ticks.min_set)
            && axis.suggested_min.is_none()
        {
            axis.suggested_min = Some(min);
        }
        if max.is_finite()
            && !(axis.max.is_some() || axis.ticks.max_set)
            && axis.suggested_max.is_none()
        {
            axis.suggested_max = Some(max);
        }
    };
    for (index, &limits) in parsed.value_limits.iter().enumerate() {
        let axis = match index {
            0 if horizontal => &mut spec.x_axis,
            0 => &mut spec.y_axis,
            k => match spec
                .value_axes
                .as_mut()
                .and_then(|axes| axes.extra.get_mut(k - 1))
            {
                Some(extra) => &mut extra.axis,
                None => continue,
            },
        };
        widen(axis, limits);
    }
    // Only a time or linear index scale collects limits (see `Parsed::index_limits`).
    let index_axis = if horizontal {
        &mut spec.y_axis
    } else {
        &mut spec.x_axis
    };
    widen(index_axis, parsed.index_limits);
}

/// A line's `arrowHeads`: `start` and `end` read their options from themselves, then
/// `arrowHeads` (defaults: hidden, length 12, width 6, no fill), then the line.
fn arrow_heads(options: &Value) -> Option<Box<AnnotationArrows>> {
    let heads = options
        .get("arrowHeads")
        .filter(|heads| heads.is_object())?;
    let maximum = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    let side = |name: &str| -> Option<AnnotationArrowHead> {
        let own = heads.get(name).filter(|own| own.is_object());
        let get = |key: &str| {
            own.and_then(|own| own.get(key))
                .filter(|value| !value.is_null())
                .or_else(|| heads.get(key).filter(|value| !value.is_null()))
        };
        if get("display").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        // Border and background options go on to the line's.
        let inherited = |key: &str| get(key).or_else(|| options.get(key).filter(|v| !v.is_null()));
        let size = |key: &str, default: f64| {
            get(key)
                .and_then(Value::as_f64)
                .filter(|value| value.is_finite())
                .unwrap_or(default)
                .clamp(-maximum, maximum)
        };
        let colour = |key: &str| inherited(key).and_then(Value::as_str).and_then(parse_color);
        Some(AnnotationArrowHead {
            length: size("length", 12.0),
            width: size("width", 6.0),
            fill: get("fill") == Some(&Value::Bool(true)),
            background_color: colour("backgroundColor"),
            border_color: colour("borderColor"),
            border_width: inherited("borderWidth")
                .and_then(Value::as_f64)
                .filter(|width| width.is_finite())
                .map(|width| width.clamp(0.0, maximum)),
            border_dash: inherited("borderDash")
                .map(|items| dash(&serde_json::json!({ "borderDash": items }))),
            border_dash_offset: inherited("borderDashOffset")
                .and_then(Value::as_f64)
                .filter(|offset| offset.is_finite())
                .map(|offset| offset.clamp(-maximum, maximum)),
            shadow: shadow(inherited),
        })
    };
    let arrows = AnnotationArrows {
        start: side("start"),
        end: side("end"),
    };
    (arrows.start.is_some() || arrows.end.is_some()).then(|| Box::new(arrows))
}

/// A curved line's `controlPoint` (`toPosition(controlPoint, 0)` over the default
/// `{y: "-50%"}`): offsets from the line's centre along and across it. `getSize` reads a
/// number as pixels, a string ending in `%` as a share of the length (`parseFloat`, so
/// what does not start with a number draws nothing), and anything else, `null` included,
/// as the whole length.
fn control_point(value: Option<&Value>) -> (AnnotationSize, AnnotationSize) {
    let maximum = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    let size = |value: Option<&Value>, default: AnnotationSize| match value {
        None => default,
        Some(Value::Number(number)) => number
            .as_f64()
            .filter(|n| n.is_finite())
            .map_or(AnnotationSize::Whole, |n| {
                AnnotationSize::Pixels(n.clamp(-maximum, maximum))
            }),
        Some(Value::String(text)) if text.ends_with('%') => {
            AnnotationSize::Percent(parse_float(text).clamp(-1e6, 1e6))
        }
        Some(_) => AnnotationSize::Whole,
    };
    match value {
        Some(Value::Object(point)) => (
            size(point.get("x"), AnnotationSize::Pixels(0.0)),
            size(point.get("y"), AnnotationSize::Percent(-50.0)),
        ),
        None | Some(Value::Null) => (AnnotationSize::Pixels(0.0), AnnotationSize::Percent(-50.0)),
        Some(other) => {
            let one = size(Some(other), AnnotationSize::Pixels(0.0));
            (one, one)
        }
    }
}

/// JavaScript `parseFloat`: the longest number at the start of `text` (after spaces),
/// `NaN` when there is none.
fn parse_float(text: &str) -> f64 {
    let text = text.trim_start();
    let bytes = text.as_bytes();
    let mut end = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        end = 1;
    }
    let digits_start = end;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    if bytes.get(end) == Some(&b'.') {
        end += 1;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
    }
    if end == digits_start || (end == digits_start + 1 && bytes[digits_start] == b'.') {
        return f64::NAN;
    }
    // An exponent counts only with digits after it.
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let mut exponent = end + 1;
        if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
            exponent += 1;
        }
        if bytes.get(exponent).is_some_and(u8::is_ascii_digit) {
            while bytes.get(exponent).is_some_and(u8::is_ascii_digit) {
                exponent += 1;
            }
            end = exponent;
        }
    }
    text[..end].parse().unwrap_or(f64::NAN)
}

/// A shape's size or angle: finite, clamped to the pixel limit, `default` when unset.
fn shape_number(options: &Value, key: &str, default: f64) -> f64 {
    let maximum = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    number(options, key)
        .unwrap_or(default)
        .clamp(-maximum, maximum)
}

/// A point annotation's `pointStyle`: one of Chart.js's names, anything else the default
/// circle (`drawPointStyle`'s default branch; the plugin never hides a point by style).
fn point_style(value: Option<&Value>) -> DatasetPointStyle {
    value
        .and_then(Value::as_str)
        .and_then(super::legend_point_style)
        .map(DatasetPointStyle::from)
        .unwrap_or(DatasetPointStyle::Circle)
}

fn number(options: &Value, key: &str) -> Option<f64> {
    options
        .get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
}

/// A color option: `None` where it is unset, `Some(None)` where it does not parse.
fn color(options: &Value, key: &str) -> Option<Option<Color>> {
    match options.get(key)? {
        Value::Null => None,
        Value::String(text) => Some(parse_color(text)),
        _ => Some(None),
    }
}

fn draw_time(value: Option<&Value>) -> Option<AnnotationDrawTime> {
    Some(match value?.as_str()? {
        "beforeDraw" => AnnotationDrawTime::BeforeDraw,
        "beforeDatasetsDraw" => AnnotationDrawTime::BeforeDatasetsDraw,
        "afterDatasetsDraw" => AnnotationDrawTime::AfterDatasetsDraw,
        "afterDraw" => AnnotationDrawTime::AfterDraw,
        _ => return None,
    })
}

/// `borderDash`: canvas `setLineDash` ignores a list with a negative or non-finite entry.
fn dash(options: &Value) -> Vec<f64> {
    let Some(items) = options.get("borderDash").and_then(Value::as_array) else {
        return Vec::new();
    };
    let values: Option<Vec<f64>> = items
        .iter()
        .map(|item| item.as_f64().filter(|v| v.is_finite() && *v >= 0.0))
        .collect();
    match values {
        Some(values) if values.iter().any(|v| *v > 0.0) => values,
        _ => Vec::new(),
    }
}

/// `toPadding`: a number pads every side; an object names sides, or `x` / `y`.
fn padding(value: Option<&Value>, default: f64) -> [f64; 4] {
    let side = |value: Option<&Value>| value.and_then(Value::as_f64).filter(|v| v.is_finite());
    match value {
        None | Some(Value::Null) => [default; 4],
        Some(Value::Object(sides)) => {
            let x = side(sides.get("x"));
            let y = side(sides.get("y"));
            [
                side(sides.get("top")).or(y).unwrap_or(0.0),
                side(sides.get("right")).or(x).unwrap_or(0.0),
                side(sides.get("bottom")).or(y).unwrap_or(0.0),
                side(sides.get("left")).or(x).unwrap_or(0.0),
            ]
        }
        Some(other) => [side(Some(other)).unwrap_or(0.0); 4],
    }
}

fn position_of(value: Option<&Value>) -> AnnotationPosition {
    match value.and_then(Value::as_str) {
        Some("start") => AnnotationPosition::Start,
        Some("end") => AnnotationPosition::End,
        Some(text) => match text
            .strip_suffix('%')
            .and_then(|percent| percent.trim().parse::<f64>().ok())
            .filter(|percent| percent.is_finite())
        {
            // `toPositivePercent`: clamped to 0..1.
            Some(percent) => AnnotationPosition::Fraction((percent / 100.0).clamp(0.0, 1.0)),
            None => AnnotationPosition::Center,
        },
        None => AnnotationPosition::Center,
    }
}

/// `toPosition`: one value for both axes, or `{x, y}`.
fn position(value: Option<&Value>) -> (AnnotationPosition, AnnotationPosition) {
    match value {
        Some(Value::Object(sides)) => (position_of(sides.get("x")), position_of(sides.get("y"))),
        other => {
            let position = position_of(other);
            (position, position)
        }
    }
}

/// The text lines of `content`; `None` draws no label.
fn content(value: Option<&Value>) -> Option<Vec<String>> {
    let text = |value: &Value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(super::js_number_text(number.as_f64()?)),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    };
    let lines = match value? {
        Value::Array(items) => items.iter().map(text).collect::<Option<Vec<_>>>()?,
        // `!options.content` draws nothing: an empty string, 0 or false.
        Value::String(line) if line.is_empty() => return None,
        Value::Bool(false) => return None,
        Value::Number(number) if number.as_f64() == Some(0.0) => return None,
        other => vec![text(other)?],
    };
    (!lines.is_empty()).then_some(lines)
}

/// The defaults of a label, by the annotation type it belongs to.
struct LabelDefaults {
    color: Color,
    background_color: Option<Color>,
    border_color: Option<Color>,
    border_width: f64,
    border_radius: f64,
    bold: bool,
    text_align: LegendTextAlign,
}

fn label(
    options: &Value,
    defaults: LabelDefaults,
    theme: &Theme,
    draw_time_default: AnnotationDrawTime,
    z_default: f64,
) -> Option<AnnotationLabel> {
    let lines = content(options.get("content"))?;
    let maximum = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    // `toFonts`: an array gives one font per line; each entry still falls back to the
    // label's font defaults.
    let one_font = |font: Option<&Value>| {
        let font = font.filter(|font| font.is_object());
        let field = |key: &str| font.and_then(|font| font.get(key)).filter(|v| !v.is_null());
        let size = field("size")
            .and_then(Value::as_f64)
            .filter(|size| size.is_finite() && *size > 0.0)
            .unwrap_or(theme.font_size)
            .min(maximum);
        AnnotationFont {
            size,
            family: field("family").and_then(Value::as_str).map(str::to_owned),
            weight: match field("weight") {
                Some(Value::String(weight)) => Some(weight.clone()),
                Some(Value::Number(weight)) => Some(weight.to_string()),
                _ => defaults.bold.then(|| "bold".to_owned()),
            },
            style: field("style").and_then(Value::as_str).map(str::to_owned),
            line_height: resolve_title_line_height(field("lineHeight"), size),
        }
    };
    let fonts = match options.get("font") {
        Some(Value::Array(items)) if !items.is_empty() => {
            items.iter().map(|item| one_font(Some(item))).collect()
        }
        other => vec![one_font(other)],
    };
    let one_color = |value: &Value| match value {
        Value::String(text) => parse_color(text).unwrap_or(defaults.color),
        _ => defaults.color,
    };
    let colors = match options.get("color") {
        Some(Value::Array(items)) if !items.is_empty() => items.iter().map(one_color).collect(),
        Some(Value::Null) | None => vec![defaults.color],
        Some(other) => vec![one_color(other)],
    };
    let text_stroke = number(options, "textStrokeWidth")
        .filter(|width| *width > 0.0)
        .map(|width| {
            // An unset `textStrokeColor` leaves the canvas stroke style: Chart.js's black.
            let color = match color(options, "textStrokeColor") {
                Some(Some(color)) => color,
                _ => BLACK,
            };
            (color, width.min(maximum))
        });
    let clamp = |value: f64| value.clamp(-maximum, maximum);
    Some(AnnotationLabel {
        content: lines,
        colors,
        background_color: match color(options, "backgroundColor") {
            Some(color) => color,
            None => defaults.background_color,
        },
        border_color: match color(options, "borderColor") {
            Some(color) => color,
            None => defaults.border_color,
        },
        border_width: number(options, "borderWidth")
            .unwrap_or(defaults.border_width)
            .clamp(0.0, maximum),
        border_radius: number(options, "borderRadius")
            .unwrap_or(defaults.border_radius)
            .clamp(0.0, maximum),
        border_dash: dash(options),
        fonts,
        text_stroke,
        padding: padding(options.get("padding"), 6.0).map(clamp),
        position: position(options.get("position")),
        text_align: match options.get("textAlign").and_then(Value::as_str) {
            Some("center") => LegendTextAlign::Center,
            Some("end" | "right") => LegendTextAlign::Right,
            Some("start" | "left") => LegendTextAlign::Left,
            _ => defaults.text_align,
        },
        x_adjust: clamp(number(options, "xAdjust").unwrap_or(0.0)),
        y_adjust: clamp(number(options, "yAdjust").unwrap_or(0.0)),
        rotation: match options.get("rotation") {
            Some(Value::String(text)) if text == "auto" => None,
            _ => Some(number(options, "rotation").unwrap_or(0.0) % 360.0),
        },
        draw_time: draw_time(options.get("drawTime")).unwrap_or(draw_time_default),
        z: number(options, "z").unwrap_or(z_default),
        callout: None,
        shadow: own_shadow(options),
    })
}

/// `setShadowStyle` options read through `get`. A color or blur canvas does not take
/// leaves the transparent default.
fn shadow<'a>(get: impl Fn(&str) -> Option<&'a Value>) -> AnnotationShadow {
    let maximum = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    let colour = |key: &str| {
        get(key)
            .and_then(Value::as_str)
            .and_then(parse_color)
            .filter(|color| color.a > 0.0)
    };
    let finite = |key: &str| get(key).and_then(Value::as_f64).filter(|v| v.is_finite());
    AnnotationShadow {
        background: colour("backgroundShadowColor"),
        border: colour("borderShadowColor"),
        blur: finite("shadowBlur")
            .filter(|blur| *blur >= 0.0)
            .unwrap_or(0.0)
            .min(maximum),
        offset: (
            finite("shadowOffsetX")
                .unwrap_or(0.0)
                .clamp(-maximum, maximum),
            finite("shadowOffsetY")
                .unwrap_or(0.0)
                .clamp(-maximum, maximum),
        ),
    }
}

fn own_shadow(options: &Value) -> AnnotationShadow {
    shadow(|key| options.get(key).filter(|value| !value.is_null()))
}

/// A label annotation's `callout`, drawn only with `display: true` and a positive
/// `borderWidth` (`setBorderStyle`). Its options do not fall back to the label's: an
/// unset `borderColor` resolves to Chart.js's default color, `null` leaves the canvas's
/// black.
fn callout(options: &Value) -> Option<AnnotationCallout> {
    let callout = options
        .get("callout")
        .filter(|callout| callout.is_object())?;
    if callout.get("display").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let maximum = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    // The resolver keeps an explicit `null`: a `null` width draws nothing, and a `null`
    // margin or side counts as 0.
    let explicit = |key: &str, default: f64| match callout.get(key) {
        Some(Value::Null) => 0.0,
        _ => number(callout, key).unwrap_or(default),
    };
    let border_width = explicit("borderWidth", 1.0);
    if border_width <= 0.0 {
        return None;
    }
    let clamp = |value: f64| value.clamp(-maximum, maximum);
    Some(AnnotationCallout {
        border_color: match callout.get("borderColor") {
            None => DEFAULT_COLOR,
            Some(Value::String(text)) => parse_color(text).unwrap_or(BLACK),
            Some(_) => BLACK,
        },
        border_width: border_width.min(maximum),
        border_dash: dash(callout),
        border_dash_offset: clamp(number(callout, "borderDashOffset").unwrap_or(0.0)),
        border_cap: match callout.get("borderCapStyle").and_then(Value::as_str) {
            Some("round") => LineCap::Round,
            Some("square") => LineCap::Square,
            _ => LineCap::Butt,
        },
        border_join: match callout.get("borderJoinStyle").and_then(Value::as_str) {
            Some("round") => LineJoin::Round,
            Some("bevel") => LineJoin::Bevel,
            _ => LineJoin::Miter,
        },
        margin: clamp(explicit("margin", 5.0)),
        position: match callout.get("position").and_then(Value::as_str) {
            Some("left") => Some(CalloutSide::Left),
            Some("bottom") => Some(CalloutSide::Bottom),
            Some("top") => Some(CalloutSide::Top),
            Some("right") => Some(CalloutSide::Right),
            _ => None,
        },
        side: clamp(explicit("side", 5.0)),
        // `getSize(size, start)` with positive percents; a percentage that does not start
        // with a number puts the side line nowhere, which fulgur leaves out whole.
        start: match callout.get("start") {
            None => AnnotationSize::Percent(50.0),
            Some(Value::Number(n)) => n
                .as_f64()
                .filter(|n| n.is_finite())
                .map_or(AnnotationSize::Whole, |n| AnnotationSize::Pixels(clamp(n))),
            Some(Value::String(text)) if text.ends_with('%') => {
                let percent = parse_float(text);
                if percent.is_nan() {
                    return None;
                }
                AnnotationSize::Percent(percent.clamp(0.0, 100.0))
            }
            Some(_) => AnnotationSize::Whole,
        },
    })
}

/// The `label` of a line or box, shown only with `display: true`.
fn sub_label(
    options: &Value,
    defaults: LabelDefaults,
    theme: &Theme,
    draw_time_default: AnnotationDrawTime,
    z_default: f64,
) -> Option<Box<AnnotationLabel>> {
    let label_options = options.get("label").filter(|label| label.is_object())?;
    if label_options.get("display").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    label(label_options, defaults, theme, draw_time_default, z_default).map(Box::new)
}

fn resolve(
    options: &Value,
    path: &str,
    scales: &Scales<'_>,
    theme: &Theme,
    clip: bool,
    strict: bool,
) -> Result<Option<ChartJsAnnotation>, String> {
    if options.get("display").and_then(Value::as_bool) == Some(false) {
        return Ok(None);
    }
    if strict
        && let Some(kind) = options.get("type").filter(|kind| !kind.is_null())
        && !matches!(
            kind.as_str(),
            Some("line" | "box" | "label" | "point" | "ellipse" | "polygon")
        )
    {
        return Err(format!(
            "{path}.type: expected \"line\", \"box\", \"label\", \"point\", \"ellipse\" or \"polygon\""
        ));
    }
    let kind = match annotation_type(options) {
        kind @ ("line" | "box" | "label" | "point" | "ellipse" | "polygon") => Some(kind),
        // A type fulgur does not draw (strict mode rejects it above).
        _ => return Ok(None),
    };
    let x_scale = scales.along('x', options.get("xScaleID").and_then(Value::as_str));
    let y_scale = scales.along('y', options.get("yScaleID").and_then(Value::as_str));
    let read = |axis: Option<AnnotationAxis>, key: &str| -> Result<Option<f64>, String> {
        match axis {
            Some(axis) => parse_value(
                scales.parser(axis),
                options.get(key),
                &format!("{path}.{key}"),
                strict,
            ),
            None => Ok(None),
        }
    };
    let draw_time = draw_time(options.get("drawTime")).unwrap_or_default();
    let z = number(options, "z").unwrap_or(0.0);
    let maximum = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    let (shape, border_width_default, background_default, border_default) = match kind {
        Some("line") => {
            let scale = options
                .get("scaleID")
                .and_then(Value::as_str)
                .and_then(|id| scales.by_id(id));
            let (value, end_value) = match scale {
                Some(axis) => {
                    let parser = scales.parser(axis);
                    (
                        parse_value(
                            parser,
                            options.get("value"),
                            &format!("{path}.value"),
                            strict,
                        )?,
                        parse_value(
                            parser,
                            options.get("endValue"),
                            &format!("{path}.endValue"),
                            strict,
                        )?,
                    )
                }
                None => (None, None),
            };
            let label = sub_label(
                options,
                LabelDefaults {
                    color: WHITE,
                    background_color: Some(Color {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 0.8,
                    }),
                    border_color: Some(BLACK),
                    border_width: 0.0,
                    border_radius: 6.0,
                    bold: true,
                    text_align: LegendTextAlign::Center,
                },
                theme,
                draw_time,
                z,
            );
            // `calculateT` reads `position` as one value: an object is the centre.
            let label = label.map(|mut label| {
                if options
                    .get("label")
                    .and_then(|label| label.get("position"))
                    .is_some_and(Value::is_object)
                {
                    label.position = (AnnotationPosition::Center, AnnotationPosition::Center);
                }
                label
            });
            (
                AnnotationShape::Line {
                    scale,
                    value,
                    end_value,
                    label,
                    arrows: arrow_heads(options),
                    curve: (options.get("curve").and_then(Value::as_bool) == Some(true))
                        .then(|| control_point(options.get("controlPoint"))),
                },
                2.0,
                None,
                DEFAULT_COLOR,
            )
        }
        Some("point") => (
            AnnotationShape::Point {
                style: point_style(options.get("pointStyle")),
                radius: shape_number(options, "radius", 10.0),
                rotation: shape_number(options, "rotation", 0.0),
                adjust: (
                    shape_number(options, "xAdjust", 0.0),
                    shape_number(options, "yAdjust", 0.0),
                ),
            },
            1.0,
            Some(DEFAULT_COLOR),
            DEFAULT_COLOR,
        ),
        Some("polygon") => (
            AnnotationShape::Polygon {
                sides: shape_number(options, "sides", 3.0),
                radius: shape_number(options, "radius", 10.0),
                rotation: shape_number(options, "rotation", 0.0),
                adjust: (
                    shape_number(options, "xAdjust", 0.0),
                    shape_number(options, "yAdjust", 0.0),
                ),
            },
            1.0,
            Some(DEFAULT_COLOR),
            DEFAULT_COLOR,
        ),
        Some(kind @ ("box" | "ellipse")) => {
            let border = match color(options, "borderColor") {
                Some(color) => color,
                None => Some(DEFAULT_COLOR),
            };
            let label = sub_label(
                options,
                LabelDefaults {
                    color: BLACK,
                    // `resolveLabelElementProperties` forces a transparent background.
                    background_color: None,
                    border_color: border,
                    border_width: 0.0,
                    border_radius: 0.0,
                    bold: true,
                    text_align: LegendTextAlign::Left,
                },
                theme,
                draw_time,
                z,
            )
            .map(|mut label| {
                label.background_color = None;
                // Its shadow options fall back to the box's or ellipse's (`_fallback`); a
                // `null` of its own stops the lookup.
                let own = options.get("label");
                label.shadow = shadow(|key| {
                    own.and_then(|own| own.get(key))
                        .or_else(|| options.get(key))
                        .filter(|value| !value.is_null())
                });
                label
            });
            let rotation = shape_number(options, "rotation", 0.0);
            // The label falls back to its box's or ellipse's options (`_fallback`), so it
            // turns with it unless it sets its own `rotation`.
            // A `null` of its own stops the lookup too.
            let own_rotation = options.pointer("/label/rotation").is_some();
            let label = label.map(|mut label| {
                if !own_rotation {
                    label.rotation = Some(rotation % 360.0);
                }
                label
            });
            let shape = if kind == "ellipse" {
                AnnotationShape::Ellipse { rotation, label }
            } else {
                AnnotationShape::Box { label, rotation }
            };
            (shape, 1.0, Some(DEFAULT_COLOR), DEFAULT_COLOR)
        }
        _ => {
            let Some(label) = label(
                options,
                LabelDefaults {
                    color: BLACK,
                    background_color: None,
                    border_color: Some(DEFAULT_COLOR),
                    border_width: 0.0,
                    border_radius: 0.0,
                    bold: false,
                    text_align: LegendTextAlign::Center,
                },
                theme,
                draw_time,
                z,
            ) else {
                return Ok(None);
            };
            let label = AnnotationLabel {
                callout: callout(options),
                ..label
            };
            (
                AnnotationShape::Label(Box::new(label)),
                0.0,
                None,
                DEFAULT_COLOR,
            )
        }
    };
    let styled_border = matches!(
        shape,
        AnnotationShape::Box { .. } | AnnotationShape::Label(_) | AnnotationShape::Polygon { .. }
    );
    let resolved_color = |key: &str, default: Option<Color>| match color(options, key) {
        Some(color) => color,
        None => default,
    };
    Ok(Some(ChartJsAnnotation {
        shape,
        x_scale,
        y_scale,
        x_min: read(x_scale, "xMin")?,
        x_max: read(x_scale, "xMax")?,
        y_min: read(y_scale, "yMin")?,
        y_max: read(y_scale, "yMax")?,
        x_value: read(x_scale, "xValue")?,
        y_value: read(y_scale, "yValue")?,
        border_color: resolved_color("borderColor", Some(border_default)),
        background_color: resolved_color("backgroundColor", background_default),
        border_width: number(options, "borderWidth")
            .unwrap_or(border_width_default)
            .clamp(0.0, maximum),
        border_dash: dash(options),
        border_dash_offset: number(options, "borderDashOffset")
            .unwrap_or(0.0)
            .clamp(-maximum, maximum),
        border_radius: number(options, "borderRadius")
            .unwrap_or(0.0)
            .clamp(0.0, maximum),
        // Only the types whose defaults name them read them (`setBorderStyle` sees the
        // resolved options): lines, points and ellipses keep butt caps and miter joins.
        border_cap: match options
            .get("borderCapStyle")
            .filter(|_| styled_border)
            .and_then(Value::as_str)
        {
            Some("round") => LineCap::Round,
            Some("square") => LineCap::Square,
            _ => LineCap::Butt,
        },
        border_join: match options
            .get("borderJoinStyle")
            .filter(|_| styled_border)
            .and_then(Value::as_str)
        {
            Some("round") => LineJoin::Round,
            Some("bevel") => LineJoin::Bevel,
            _ => LineJoin::Miter,
        },
        draw_time,
        z,
        clip,
        shadow: own_shadow(options),
    }))
}

/// Keys every annotation type takes.
const COMMON_KEYS: &[&str] = &[
    "type",
    "id",
    "display",
    "adjustScaleRange",
    "drawTime",
    "z",
    "xScaleID",
    "yScaleID",
    "xMin",
    "xMax",
    "yMin",
    "yMax",
    "borderColor",
    "borderWidth",
    "borderDash",
    "borderDashOffset",
    "backgroundShadowColor",
    "borderShadowColor",
    "shadowBlur",
    "shadowOffsetX",
    "shadowOffsetY",
];

const LINE_KEYS: &[&str] = &[
    "scaleID",
    "value",
    "endValue",
    "label",
    "arrowHeads",
    "curve",
    "controlPoint",
];
/// The options of `arrowHeads` and of its `start` / `end`.
const ARROW_KEYS: &[&str] = &[
    "display",
    "length",
    "width",
    "fill",
    "backgroundColor",
    "borderColor",
    "borderWidth",
    "borderDash",
    "borderDashOffset",
    "backgroundShadowColor",
    "borderShadowColor",
    "shadowBlur",
    "shadowOffsetX",
    "shadowOffsetY",
];
const BOX_KEYS: &[&str] = &[
    "backgroundColor",
    "borderRadius",
    "label",
    "rotation",
    "borderCapStyle",
    "borderJoinStyle",
];
const POINT_KEYS: &[&str] = &[
    "backgroundColor",
    "pointStyle",
    "radius",
    "rotation",
    "xValue",
    "yValue",
    "xAdjust",
    "yAdjust",
];
const ELLIPSE_KEYS: &[&str] = &["backgroundColor", "rotation", "label"];
const POLYGON_KEYS: &[&str] = &[
    "backgroundColor",
    "borderCapStyle",
    "borderJoinStyle",
    "radius",
    "rotation",
    "sides",
    "xValue",
    "yValue",
    "xAdjust",
    "yAdjust",
];

/// Keys of a label annotation besides [`COMMON_KEYS`]; they are its text's options too.
const LABEL_KEYS: &[&str] = &[
    "borderCapStyle",
    "borderJoinStyle",
    "xValue",
    "yValue",
    "backgroundColor",
    "borderRadius",
    "content",
    "color",
    "font",
    "padding",
    "position",
    "textAlign",
    "xAdjust",
    "yAdjust",
    "rotation",
    "textStrokeColor",
    "textStrokeWidth",
    "callout",
];
/// Keys of a label annotation's `callout`.
const CALLOUT_KEYS: &[&str] = &[
    "display",
    "borderCapStyle",
    "borderColor",
    "borderDash",
    "borderDashOffset",
    "borderJoinStyle",
    "borderWidth",
    "margin",
    "position",
    "side",
    "start",
];
/// Keys of the `label` of a line or box (the plugin turns their callouts off).
const SUB_LABEL_KEYS: &[&str] = &[
    "backgroundShadowColor",
    "borderShadowColor",
    "shadowBlur",
    "shadowOffsetX",
    "shadowOffsetY",
    "display",
    "drawTime",
    "z",
    "content",
    "color",
    "backgroundColor",
    "borderColor",
    "borderWidth",
    "borderRadius",
    "borderDash",
    "font",
    "padding",
    "position",
    "textAlign",
    "xAdjust",
    "yAdjust",
    "rotation",
    "textStrokeColor",
    "textStrokeWidth",
];

/// Strict mode: rejects what `parse` would not draw as the plugin does.
pub(super) fn check(plugin: &Value, path: &str, elements: Option<&Value>) -> Result<(), String> {
    let Some(options) = plugin.as_object() else {
        return Err(format!("{path}: expected an object"));
    };
    check_object(options, &["annotations", "clip", "common"], path)?;
    if let Some(clip) = options.get("clip").filter(|clip| !clip.is_null())
        && !clip.is_boolean()
    {
        return Err(format!("{path}.clip: expected a boolean"));
    }
    let common = options.get("common").filter(|common| !common.is_null());
    if let Some(common) = common {
        let Some(map) = common.as_object() else {
            return Err(format!("{path}.common: expected an object"));
        };
        // The plugin reads `common` only after each type's defaults, so only keys no type
        // defines reach an annotation; the rest would be ignored.
        let keys: Vec<&str> = COMMON_INHERITED.iter().copied().chain(["label"]).collect();
        check_object(map, &keys, &format!("{path}.common"))?;
        let mut scalars = map.clone();
        if let Some(label) = scalars.remove("label").filter(|label| !label.is_null()) {
            let label_path = format!("{path}.common.label");
            // Only a line label reads `common.label`, and only for what its defaults leave
            // undefined.
            let Some(label_map) = label.as_object() else {
                return Err(format!("{label_path}: expected an object"));
            };
            check_object(label_map, COMMON_LABEL_KEYS, &label_path)?;
            check_values(&label, &label_path)?;
            if let Some(font) = label_map.get("font").filter(|font| !font.is_null()) {
                let Some(font_map) = font.as_object() else {
                    return Err(format!("{label_path}.font: expected an object"));
                };
                check_object(
                    font_map,
                    COMMON_LABEL_FONT_KEYS,
                    &format!("{label_path}.font"),
                )?;
            }
            for (key, value) in label_map.iter().chain(
                label_map
                    .get("font")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten(),
            ) {
                if key != "font" && !value.is_null() && !small_common_value(value) {
                    return Err(format!(
                        "{label_path}.{key}: expected a number or a short string"
                    ));
                }
            }
        }
        let common = Value::Object(scalars);
        let map = common.as_object().expect("an object");
        check_values(&common, &format!("{path}.common"))?;
        for (key, value) in map {
            let ok = match value {
                Value::Null | Value::Number(_) | Value::Bool(_) => true,
                Value::String(text) => text.len() <= crate::guard::DEFAULT_MAX_LABEL_BYTES,
                _ => false,
            };
            if !ok {
                return Err(format!(
                    "{path}.common.{key}: expected a number or a short string"
                ));
            }
        }
    }
    match options.get("annotations") {
        None | Some(Value::Null) | Some(Value::Object(_)) | Some(Value::Array(_)) => {}
        Some(_) => {
            return Err(format!(
                "{path}.annotations: expected an object or an array"
            ));
        }
    }
    let list = annotation_list(plugin);
    if list.len() > crate::guard::MAX_ANNOTATIONS {
        return Err(format!(
            "{path}: {} annotations, more than the limit {}",
            list.len(),
            crate::guard::MAX_ANNOTATIONS
        ));
    }
    let (scopes, refused) = usable_scopes(elements, &list);
    if let Some(name) = refused {
        return Err(format!(
            "options.elements.{name}: too large to copy into each annotation of its type (at most {} bytes in all)",
            crate::guard::DEFAULT_MAX_TOTAL_TEXT_BYTES
        ));
    }
    for (item_path, raw) in list {
        let item_path = format!("{path}.{item_path}");
        let Some(map) = raw.as_object() else {
            return Err(format!("{item_path}: expected an object"));
        };
        let merged = with_defaults(raw, scopes.as_ref(), common);
        check_item(map, &merged, &item_path)?;
    }
    Ok(())
}

/// Strict mode: the annotation plugin's element scopes, `options.elements.<type>Annotation`.
/// Each is checked as an annotation of its type would be; it may not set a `type`, which
/// the plugin does not read there, and it is copied into every annotation, so it must stay
/// small.
pub(super) fn check_element_scopes(elements: Option<&Value>) -> Result<(), String> {
    let Some(elements) = elements.and_then(Value::as_object) else {
        return Ok(());
    };
    for (name, kind) in super::chartjs_elements::ANNOTATION_SCOPES {
        let path = format!("options.elements.{name}");
        let Some(scope) = elements.get(*name).filter(|scope| !scope.is_null()) else {
            continue;
        };
        let Some(map) = scope.as_object() else {
            return Err(format!("{path}: expected an object"));
        };
        if map.contains_key("type") {
            return Err(format!(
                "{path}.type: the plugin takes an annotation's type only from the annotation"
            ));
        }
        if scope_bytes(scope, &mut MAX_SCOPE_VALUES.clone()).is_none() {
            return Err(format!("{path}: more than {MAX_SCOPE_VALUES} values"));
        }
        let mut typed = map.clone();
        typed.insert("type".to_owned(), Value::String((*kind).to_owned()));
        check_item(map, &Value::Object(typed), &path)?;
    }
    Ok(())
}

/// Strict mode: one annotation, `map` its own options and `merged` them with what it takes
/// from its element scope and `common`.
fn check_item(
    map: &serde_json::Map<String, Value>,
    merged: &Value,
    item_path: &str,
) -> Result<(), String> {
    let item_path = item_path.to_owned();
    {
        // A missing `type` is a line (`resolveType`).
        let kind = match merged.get("type") {
            None | Some(Value::Null) => Some("line"),
            Some(kind) => kind.as_str(),
        };
        let own: &[&str] = match kind {
            Some("line") => LINE_KEYS,
            Some("box") => BOX_KEYS,
            Some("label") => LABEL_KEYS,
            Some("point") => POINT_KEYS,
            Some("ellipse") => ELLIPSE_KEYS,
            Some("polygon") => POLYGON_KEYS,
            _ => {
                return Err(format!(
                    "{item_path}.type: expected \"line\", \"box\", \"label\", \"point\", \"ellipse\" or \"polygon\" (doughnutLabel is not supported)"
                ));
            }
        };
        // Only labels turn along a line (`"auto"`); a shape's angle is a number.
        if matches!(kind, Some("box" | "point" | "ellipse" | "polygon"))
            && merged.get("rotation").is_some_and(Value::is_string)
        {
            return Err(format!("{item_path}.rotation: expected a number"));
        }
        let allowed: Vec<&str> = COMMON_KEYS.iter().chain(own).copied().collect();
        check_object(map, &allowed, &item_path)?;
        if let Some(merged_map) = merged.as_object() {
            check_object(merged_map, &allowed, &item_path)?;
        }
        check_values(merged, &item_path)?;
        // The plugin reads `controlPoint.x` of a `null` control point and fails.
        if merged.get("controlPoint").is_some_and(Value::is_null) {
            return Err(format!(
                "{item_path}.controlPoint: expected a number, a percentage or an object"
            ));
        }
        if let Some(heads) = merged.get("arrowHeads").filter(|heads| !heads.is_null()) {
            let heads_path = format!("{item_path}.arrowHeads");
            let Some(map) = heads.as_object() else {
                return Err(format!("{heads_path}: expected an object"));
            };
            let keys: Vec<&str> = ARROW_KEYS.iter().copied().chain(["start", "end"]).collect();
            check_object(map, &keys, &heads_path)?;
            check_values(heads, &heads_path)?;
            for side in ["start", "end"] {
                let Some(head) = heads.get(side).filter(|head| !head.is_null()) else {
                    continue;
                };
                let Some(map) = head.as_object() else {
                    return Err(format!("{heads_path}.{side}: expected an object"));
                };
                check_object(map, ARROW_KEYS, &format!("{heads_path}.{side}"))?;
                check_values(head, &format!("{heads_path}.{side}"))?;
            }
        }
        if let Some(callout) = merged.get("callout").filter(|callout| !callout.is_null()) {
            check_callout(callout, &format!("{item_path}.callout"))?;
        }
        if let Some(label) = merged.get("label").filter(|label| !label.is_null()) {
            let Some(label_map) = label.as_object() else {
                return Err(format!("{item_path}.label: expected an object"));
            };
            check_object(label_map, SUB_LABEL_KEYS, &format!("{item_path}.label"))?;
            check_values(label, &format!("{item_path}.label"))?;
            // A line's label takes one position along the line; the plugin centres a label
            // whose position is an object.
            if kind == Some("line") && label.get("position").is_some_and(Value::is_object) {
                return Err(format!(
                    "{item_path}.label.position: a line label takes one position (\"start\", \"center\", \"end\" or a percentage)"
                ));
            }
        }
    }
    Ok(())
}

/// Strict mode: a label annotation's `callout`.
fn check_callout(callout: &Value, path: &str) -> Result<(), String> {
    let Some(map) = callout.as_object() else {
        return Err(format!("{path}: expected an object"));
    };
    check_object(map, CALLOUT_KEYS, path)?;
    // `setLineDash(null)` throws.
    if map.get("borderDash").is_some_and(Value::is_null) {
        return Err(format!("{path}.borderDash: expected a list of numbers"));
    }
    let finite = |value: &Value| value.as_f64().is_some_and(f64::is_finite);
    let mut rest = map.clone();
    for key in ["display", "margin", "position", "side", "start"] {
        let Some(value) = rest.remove(key).filter(|value| !value.is_null()) else {
            continue;
        };
        let ok = match key {
            "display" => value.is_boolean(),
            "margin" | "side" => finite(&value),
            "position" => matches!(
                value.as_str(),
                Some("auto" | "left" | "bottom" | "top" | "right")
            ),
            _ => {
                finite(&value)
                    || value.as_str().is_some_and(|text| {
                        text.strip_suffix('%')
                            .is_some_and(|p| p.trim().parse::<f64>().is_ok_and(f64::is_finite))
                    })
            }
        };
        if !ok {
            let expected = match key {
                "display" => "a boolean",
                "margin" | "side" => "a number",
                "position" => "\"auto\", \"left\", \"bottom\", \"top\" or \"right\"",
                _ => "a number or a percentage",
            };
            return Err(format!("{path}.{key}: expected {expected}"));
        }
    }
    check_values(&Value::Object(rest), path)
}

/// Types of the options [`parse`] reads.
fn check_values(options: &Value, path: &str) -> Result<(), String> {
    let Some(map) = options.as_object() else {
        return Ok(());
    };
    let finite = |value: &Value| value.as_f64().is_some_and(f64::is_finite);
    for (key, value) in map {
        if value.is_null() {
            continue;
        }
        let ok = match key.as_str() {
            "type" | "id" | "xScaleID" | "yScaleID" | "scaleID" => value.is_string(),
            "display" | "adjustScaleRange" => value.is_boolean(),
            "drawTime" => draw_time(Some(value)).is_some(),
            "z" | "xAdjust" | "yAdjust" | "borderDashOffset" | "shadowOffsetX"
            | "shadowOffsetY" => finite(value),
            "shadowBlur" => finite(value) && value.as_f64() >= Some(0.0),
            "rotation" => finite(value) || value.as_str() == Some("auto"),
            "radius" => finite(value),
            "length" | "width" => finite(value),
            "fill" | "curve" => value.is_boolean(),
            "controlPoint" => {
                let one = |value: &Value| {
                    finite(value)
                        || value.as_str().is_some_and(|text| {
                            text.strip_suffix('%')
                                .is_some_and(|p| p.trim().parse::<f64>().is_ok_and(f64::is_finite))
                        })
                };
                match value {
                    Value::Object(point) => {
                        check_object(point, &["x", "y"], &format!("{path}.controlPoint"))?;
                        // `null` is the whole length (`getSize`).
                        point.values().all(|side| side.is_null() || one(side))
                    }
                    other => one(other),
                }
            }
            "sides" => {
                finite(value) && value.as_f64() <= Some(crate::guard::MAX_ANNOTATION_POLYGON_SIDES)
            }
            "pointStyle" => {
                value.is_boolean()
                    || value
                        .as_str()
                        .is_some_and(|name| super::legend_point_style(name).is_some())
            }
            "borderCapStyle" => matches!(value.as_str(), Some("butt" | "round" | "square")),
            "borderJoinStyle" => matches!(value.as_str(), Some("miter" | "round" | "bevel")),
            "borderWidth" | "borderRadius" => finite(value) && value.as_f64() >= Some(0.0),
            "borderColor"
            | "backgroundColor"
            | "textStrokeColor"
            | "backgroundShadowColor"
            | "borderShadowColor" => value
                .as_str()
                .is_some_and(|text| parse_color(text).is_some()),
            // One color, or one per line.
            "color" => {
                let one = |value: &Value| value.as_str().is_some_and(|t| parse_color(t).is_some());
                match value {
                    Value::Array(items) => !items.is_empty() && items.iter().all(one),
                    other => one(other),
                }
            }
            "textStrokeWidth" => finite(value) && value.as_f64() >= Some(0.0),
            "borderDash" => value.as_array().is_some_and(|items| {
                items.len() <= crate::guard::MAX_BORDER_DASH_ELEMENTS
                    && items
                        .iter()
                        .all(|item| item.as_f64().is_some_and(|v| v.is_finite() && v >= 0.0))
            }),
            "textAlign" => matches!(
                value.as_str(),
                Some("start" | "center" | "end" | "left" | "right")
            ),
            "content" => match value {
                Value::String(_) | Value::Number(_) => true,
                Value::Array(items) => items
                    .iter()
                    .all(|item| item.is_string() || item.is_number()),
                _ => false,
            },
            "position" => {
                let one = |value: &Value| {
                    value.is_null()
                        || value.as_str().is_some_and(|text| {
                            matches!(text, "start" | "center" | "end")
                                || text.strip_suffix('%').is_some_and(|p| {
                                    p.trim().parse::<f64>().is_ok_and(f64::is_finite)
                                })
                        })
                };
                match value {
                    Value::Object(sides) => {
                        check_object(sides, &["x", "y"], &format!("{path}.position"))?;
                        sides.values().all(one)
                    }
                    other => one(other),
                }
            }
            "padding" => match value {
                Value::Object(sides) => {
                    check_object(
                        sides,
                        &["top", "right", "bottom", "left", "x", "y"],
                        &format!("{path}.padding"),
                    )?;
                    sides.values().all(|side| side.is_null() || finite(side))
                }
                other => finite(other),
            },
            // One font, or one per line.
            "font" => {
                let fonts = match value {
                    Value::Array(items) if !items.is_empty() => items.iter().collect(),
                    Value::Array(_) => return Err(format!("{path}.font: expected fonts")),
                    other => vec![other],
                };
                let mut ok = true;
                for (i, font) in fonts.into_iter().enumerate() {
                    let font_path = if value.is_array() {
                        format!("{path}.font[{i}]")
                    } else {
                        format!("{path}.font")
                    };
                    let Some(font) = font.as_object() else {
                        return Err(format!("{font_path}: expected an object"));
                    };
                    check_object(
                        font,
                        &["size", "family", "weight", "style", "lineHeight"],
                        &font_path,
                    )?;
                    ok &= font
                        .get("size")
                        .filter(|size| !size.is_null())
                        .is_none_or(|size| size.as_f64().is_some_and(|s| s.is_finite() && s > 0.0));
                }
                ok
            }
            // Coordinates are checked against their scale by `parse`.
            _ => true,
        };
        if !ok {
            return Err(format!("{path}.{key}: unsupported value"));
        }
    }
    Ok(())
}
