//! Vega-Lite `layer` of one `arc` mark and `text` marks: the texts share the arc's polar
//! frame, as in Vega-Lite's pie-chart-with-labels and radial plot examples.
//!
//! The arc layer is parsed as a unit spec with the shared `data` and `encoding`. Each text
//! layer then places one label per slice: at the middle of a stacked slice (at its `theta`
//! value when unstacked), `mark.radius` pixels from the centre or on the arc's `radius`
//! scale when the text encodes the same `radius` field, plus `mark.radiusOffset`, then
//! `dx` / `dy`. A `color` field on the text colors each label like its slice.
//!
//! Text layers must use the arc's data, theta field, stacking, category and color field.

use super::text::{
    DEFAULT_TEXT_SIZE, parse_align, parse_baseline, parse_css_color, parse_finite_number,
    parse_font_style, parse_font_weight, parse_nonempty_string, scalar_text,
};
use super::timeunit::ColorTimeKeys;
use crate::ir::{
    ChartKind, ChartSpec, Color, TextBaseline, VegaArcLabel, VegaArcSlice, VegaLabelRadius,
    VegaTextAlign,
};
use serde_json::{Map, Value};

/// Top-level keys a polar layer takes.
const TOP_KEYS: [&str; 13] = [
    "data",
    "encoding",
    "layer",
    "$schema",
    "width",
    "height",
    "title",
    "background",
    "view",
    "description",
    "padding",
    "autosize",
    "config",
];
/// Keys of each layer.
const LAYER_KEYS: [&str; 3] = ["mark", "encoding", "data"];
/// Text mark properties a polar label takes.
const TEXT_MARK_KEYS: [&str; 14] = [
    "type",
    "text",
    "radius",
    "radiusOffset",
    "fontSize",
    "font",
    "fontWeight",
    "fontStyle",
    "align",
    "baseline",
    "dx",
    "dy",
    "fill",
    "color",
];
/// Text encoding channels a polar label takes.
/// `order`, `theta2` and `radius2` must name the arc's own fields (they are often inherited
/// from the shared encoding); labels follow the arc's slices, so they add nothing else.
const TEXT_CHANNELS: [&str; 8] = [
    "theta", "theta2", "radius", "radius2", "color", "x", "text", "order",
];

/// Vega's default text color.
const BLACK: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 1.0,
};

/// Largest radius or radius offset accepted, in pixels.
const MAX_RADIUS: f64 = 100_000.0;

/// Parse a layer of one `arc` and one or more `text` marks, or `None` for any other spec.
pub(super) fn parse_polar_layer(
    value: &Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
    color_time_keys: &ColorTimeKeys,
    legend_config: &super::legend::LegendProperties,
) -> Result<Option<ChartSpec>, String> {
    let Some(top) = value.as_object() else {
        return Ok(None);
    };
    let Some(Value::Array(layers)) = top.get("layer") else {
        return Ok(None);
    };
    let mut arc = None;
    let mut arc_index = 0;
    let mut texts = Vec::new();
    for (index, layer) in layers.iter().enumerate() {
        let Some(layer) = layer.as_object() else {
            return Ok(None);
        };
        match super::read_mark_name(layer) {
            Some("arc") if arc.is_none() => {
                arc = Some(layer);
                arc_index = index;
            }
            Some("text") => texts.push((index, layer)),
            _ => return Ok(None),
        }
    }
    let Some(arc) = arc else {
        return Ok(None);
    };
    if texts.is_empty() {
        return Ok(None);
    }
    if strict {
        super::check_object(top, &TOP_KEYS, "")?;
        for (index, layer) in layers.iter().enumerate() {
            if let Some(layer) = layer.as_object() {
                super::check_object(layer, &LAYER_KEYS, &format!("layer[{index}]"))?;
            }
        }
    }

    let data = arc.get("data").or_else(|| top.get("data"));
    let mut arc_encoding = merged_encoding(top, arc)?;
    // A shared `text` channel is for the text layers; Vega-Lite drops it from the arc.
    arc_encoding.remove("text");
    share_theta_scale(top, layers, &mut arc_encoding)?;
    let mut unit = Map::new();
    for key in ["$schema", "title", "background", "description", "padding"] {
        if let Some(value) = top.get(key) {
            unit.insert(key.into(), value.clone());
        }
    }
    // The caller applies the view size and autosize of the whole spec.
    for key in ["width", "height"] {
        if let Some(size) = top.get(key).filter(|size| size.is_number()) {
            unit.insert(key.into(), size.clone());
        }
    }
    if let Some(config) = top.get("config") {
        let mut config = config.clone();
        if let Some(object) = config.as_object_mut() {
            object.remove("autosize");
        }
        if config.as_object().is_none_or(|object| !object.is_empty()) {
            unit.insert("config".into(), config);
        }
    }
    if let Some(data) = data {
        unit.insert("data".into(), data.clone());
    }
    if let Some(mark) = arc.get("mark") {
        unit.insert("mark".into(), mark.clone());
    }
    unit.insert("encoding".into(), Value::Object(arc_encoding.clone()));
    // The labels belong to the slices that are drawn, so both leave the same records out.
    super::missing::normalize_missing_values(&mut unit, limits.max_total_data_points)?;
    // The arc is parsed as a single view: its time-unit color keys move to the root path.
    let arc_path = format!("layer[{arc_index}]");
    let mut unit_time_keys = color_time_keys.clone();
    for key in &mut unit_time_keys.colors {
        if key.leaves.contains(&arc_path) {
            key.leaves.push(String::new());
        }
    }
    let records = super::parse_data_values(unit.get("data"))?;
    let unit = Value::Object(unit);
    let labelled = texts.iter().any(|(_, text)| text.contains_key("encoding"))
        || top
            .get("encoding")
            .is_some_and(|shared| shared.get("text").is_some());
    let relabelled = labelled.then(|| unit.clone());
    let mut legends = super::guides::LegendContext::capture(
        &unit,
        legend_config,
        &color_time_keys.titles,
        Some(color_time_keys),
    );
    for (_, text) in &texts {
        if super::channel_field(&merged_encoding(top, text)?, "color").is_some() {
            legends.fill_with_colors();
        }
    }
    let mut spec = super::parse_preprocessed_unit(
        unit,
        strict,
        limits,
        &unit_time_keys,
        &legends,
        (20.0, 20.0),
    )?;

    let frame = ArcFrame::new(&arc_encoding);
    let mut labels = Vec::new();
    let mut budget = crate::guard::ArcLabelBudget::default();
    // Where labels stand that Vega-Lite stacks in another order than the slices.
    let mut places = std::collections::HashMap::<String, Vec<_>>::new();
    for (index, text) in texts {
        // A text layer without its own data inherits the top-level data, not the arc's.
        if text.get("data").or_else(|| top.get("data")) != data {
            return Err(format!("layer[{index}] must use the arc layer's data"));
        }
        let encoding = merged_encoding(top, text)?;
        let field = label_order(&spec, &frame, &encoding);
        if let (Some(field), Some(unit)) = (&field, &relabelled)
            && !places.contains_key(field)
        {
            let mut keys = unit_time_keys.clone();
            keys.arc_labels = Some(field.clone());
            let spec = super::parse_preprocessed_unit(
                unit.clone(),
                strict,
                limits,
                &keys,
                &legends,
                (20.0, 20.0),
            )?;
            if let ChartKind::Pie {
                vega: Some(geometry),
                ..
            } = spec.kind
            {
                places.insert(field.clone(), geometry.slices);
            }
        }
        text_labels(
            &spec,
            field
                .and_then(|field| places.get(&field))
                .map(Vec::as_slice),
            &frame,
            &records,
            text,
            &encoding,
            &format!("layer[{index}]"),
            index < arc_index,
            strict,
            limits,
            &mut budget,
            &mut labels,
        )?;
    }
    if let ChartKind::Pie {
        vega: Some(geometry),
        ..
    } = &mut spec.kind
    {
        geometry.labels = labels;
    }
    Ok(Some(spec))
}

/// The field that orders the texts of one color, where it can place them unlike the slices.
fn label_order(
    spec: &ChartSpec,
    frame: &ArcFrame,
    encoding: &Map<String, Value>,
) -> Option<String> {
    let ChartKind::Pie {
        vega: Some(geometry),
        ..
    } = &spec.kind
    else {
        return None;
    };
    let field = super::channel_field(encoding, "text")?;
    let repeats = frame.color.is_none()
        || geometry
            .slice_categories
            .windows(2)
            .any(|pair| pair[0] == pair[1]);
    let is_sorted = !matches!(StackSort::new(encoding), StackSort::Order(_))
        && theta_stack(encoding) == Some(true);
    (repeats && is_sorted && frame.color.as_ref() != Some(&field)).then_some(field)
}

/// The shared encoding with the layer's own channels on top. A field takes the options that it
/// does not set from the shared definition.
fn merged_encoding(
    top: &Map<String, Value>,
    layer: &Map<String, Value>,
) -> Result<Map<String, Value>, String> {
    let mut encoding = match top.get("encoding") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(encoding)) => encoding.clone(),
        Some(_) => return Err("encoding must be an object".into()),
    };
    match layer.get("encoding") {
        None | Some(Value::Null) => {}
        Some(Value::Object(own)) => {
            for (channel, definition) in own {
                let is_field = |definition: &Map<String, Value>| {
                    ["field", "datum"]
                        .iter()
                        .any(|key| definition.get(*key).is_some_and(|value| !value.is_null()))
                        || definition.get("aggregate").and_then(Value::as_str) == Some("count")
                };
                let mut definition = definition.clone();
                if let Some(own) = definition.as_object_mut().filter(|own| is_field(own))
                    && let Some(shared) = encoding.get(channel).and_then(Value::as_object)
                {
                    // The own field wins over a shared constant, except for texts.
                    let is_kept = |key: &str| key != "value" || channel == "text";
                    for (key, value) in shared.iter().filter(|(key, _)| is_kept(key)) {
                        own.entry(key.clone()).or_insert_with(|| value.clone());
                    }
                }
                encoding.insert(channel.clone(), definition);
            }
        }
        Some(_) => return Err("layer encoding must be an object".into()),
    }
    Ok(encoding)
}

/// The layers draw on one `theta` scale: its options are those that any of them sets, the
/// first one counting where they differ.
fn share_theta_scale(
    top: &Map<String, Value>,
    layers: &[Value],
    arc: &mut Map<String, Value>,
) -> Result<(), String> {
    let mut shared: Option<Map<String, Value>> = None;
    for (index, layer) in layers.iter().enumerate() {
        let Some(layer) = layer.as_object() else {
            continue;
        };
        let encoding = merged_encoding(top, layer)?;
        let Some(scale) = encoding.get("theta").and_then(|theta| theta.get("scale")) else {
            continue;
        };
        let Some(scale) = scale.as_object() else {
            // Without a scale, every layer has to do without one.
            if scale.is_null()
                && arc.get("theta").and_then(|theta| theta.get("scale")) == Some(scale)
            {
                continue;
            }
            return Err(format!(
                "layer[{index}].encoding.theta.scale must be an object like in the other layers"
            ));
        };
        let shared = shared.get_or_insert_default();
        for (key, value) in scale {
            if key == "domain" && shared.get(key).is_some_and(|domain| domain != value) {
                return Err(format!(
                    "layer[{index}].encoding.theta.scale.domain must be that of the other layers"
                ));
            }
            shared.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    if let Some(shared) = shared
        && let Some(theta) = arc.get_mut("theta").and_then(Value::as_object_mut)
    {
        if theta.get("scale").is_some_and(Value::is_null) {
            return Err("encoding.theta.scale must be null in every layer or in none".into());
        }
        theta.insert("scale".into(), Value::Object(shared));
    }
    Ok(())
}

/// What the text layers must share with the arc.
struct ArcFrame {
    theta: Option<ThetaKey>,
    radius: Option<String>,
    color: Option<String>,
    category: Option<String>,
    order: Option<String>,
    theta2: Option<String>,
    radius2: Option<String>,
    stacked: bool,
    normalized: bool,
    /// What orders the stack.
    stack_sort: StackSort,
}

/// What a stack is sorted by: `order`, else the fields that split it.
#[derive(Debug, PartialEq)]
enum StackSort {
    /// The field, its type and the direction.
    Order([Option<String>; 3]),
    Color(String),
    Text(String),
    Data,
}

impl StackSort {
    fn new(encoding: &Map<String, Value>) -> Self {
        if let Some(order) = encoding.get("order").filter(|order| !order.is_null()) {
            let option = |key: &str, default: Option<&str>| {
                let given = order.get(key).and_then(Value::as_str);
                given.or(default).map(str::to_owned)
            };
            return Self::Order([
                option("field", None),
                option("type", Some("quantitative")),
                option("sort", Some("ascending")),
            ]);
        }
        super::channel_field(encoding, "color")
            .map(Self::Color)
            .or_else(|| super::channel_field(encoding, "text").map(Self::Text))
            .unwrap_or(Self::Data)
    }
}

fn is_normalized(encoding: &Map<String, Value>) -> bool {
    let stack = encoding.get("theta").and_then(|theta| theta.get("stack"));
    stack.and_then(Value::as_str) == Some("normalize")
}

/// What a `theta` channel measures: a field, or a field-less count.
#[derive(Debug, PartialEq)]
enum ThetaKey {
    Field(String),
    Count,
}

fn theta_key(encoding: &Map<String, Value>) -> Option<ThetaKey> {
    if let Some(field) = super::channel_field(encoding, "theta") {
        return Some(ThetaKey::Field(field));
    }
    encoding
        .get("theta")
        .and_then(|theta| theta.get("aggregate"))
        .and_then(Value::as_str)
        .filter(|aggregate| *aggregate == "count")
        .map(|_| ThetaKey::Count)
}

impl ArcFrame {
    fn new(encoding: &Map<String, Value>) -> Self {
        let color = super::channel_field(encoding, "color");
        Self {
            theta: theta_key(encoding),
            radius: super::channel_field(encoding, "radius"),
            category: color
                .clone()
                .or_else(|| super::channel_field(encoding, "x")),
            color,
            order: super::channel_field(encoding, "order"),
            theta2: super::channel_field(encoding, "theta2"),
            radius2: super::channel_field(encoding, "radius2"),
            stacked: stacked(encoding),
            normalized: is_normalized(encoding),
            stack_sort: match StackSort::new(encoding) {
                // The colors may be listed in an order that texts do not know.
                StackSort::Color(field)
                    if ["sort", "scale"].iter().all(|key| {
                        let option = encoding.get("color").and_then(|color| color.get(key));
                        option.is_none_or(Value::is_null)
                    }) =>
                {
                    StackSort::Text(field)
                }
                sort => sort,
            },
        }
    }
}

/// Whether the slices stack: `theta.stack`, else stacked unless `radius` is encoded.
fn stacked(encoding: &Map<String, Value>) -> bool {
    if encoding
        .get("theta2")
        .is_some_and(|theta2| !theta2.is_null())
    {
        return false;
    }
    theta_stack(encoding).unwrap_or_else(|| {
        !encoding
            .get("radius")
            .is_some_and(|radius| !radius.is_null())
    })
}

/// What `theta.stack` says.
fn theta_stack(encoding: &Map<String, Value>) -> Option<bool> {
    let stack = encoding.get("theta")?.get("stack")?;
    Some(!matches!(stack, Value::Null | Value::Bool(false)))
}

#[allow(clippy::too_many_arguments)]
fn text_labels(
    spec: &ChartSpec,
    places: Option<&[Option<VegaArcSlice>]>,
    frame: &ArcFrame,
    records: &[Map<String, Value>],
    layer: &Map<String, Value>,
    encoding: &Map<String, Value>,
    path: &str,
    below_arcs: bool,
    strict: bool,
    limits: &crate::guard::InputLimits,
    budget: &mut crate::guard::ArcLabelBudget,
    labels: &mut Vec<VegaArcLabel>,
) -> Result<(), String> {
    let mark = layer.get("mark").and_then(Value::as_object);
    if strict {
        if let Some(mark) = mark {
            super::check_object(mark, &TEXT_MARK_KEYS, &format!("{path}.mark"))?;
        }
        super::check_object(encoding, &TEXT_CHANNELS, &format!("{path}.encoding"))?;
    }
    let ChartKind::Pie {
        vega: Some(geometry),
        ..
    } = &spec.kind
    else {
        return Ok(());
    };
    let same = |channel: &str, arc: &Option<String>| {
        let own = super::channel_field(encoding, channel);
        if own.is_some() && own != *arc {
            Err(format!(
                "{path}.encoding.{channel} must use the arc layer's field"
            ))
        } else {
            Ok(own)
        }
    };
    let theta = theta_key(encoding);
    if theta.is_some() && theta != frame.theta {
        return Err(format!(
            "{path}.encoding.theta must use the arc layer's field"
        ));
    }
    if theta.is_none() {
        return Err(format!(
            "{path}.encoding.theta is required to place text on arcs"
        ));
    }
    let text_radius = same("radius", &frame.radius)?;
    let text_color = same("color", &frame.color)?;
    if frame.color.is_none() {
        same("x", &frame.category)?;
    }
    same("order", &frame.order)?;
    same("theta2", &frame.theta2)?;
    same("radius2", &frame.radius2)?;
    // Unlike arcs, texts only stack when `theta.stack` says so.
    let text_stacked = theta_stack(encoding) == Some(true);
    if text_stacked
        && text_radius.is_none()
        && let Some(radius) = &frame.radius
        && frame.theta != Some(ThetaKey::Field(radius.clone()))
    {
        // Slices of different radii are not stacked on each other, but such texts are.
        return Err(format!(
            "{path}.encoding.radius is required to stack text like the arc layer"
        ));
    }
    let sorts_alike = match StackSort::new(encoding) {
        StackSort::Color(field) => {
            frame.color == Some(field) && !matches!(frame.stack_sort, StackSort::Order(_))
        }
        // Slices of one color stack in data order, and their texts by what they write.
        StackSort::Text(_) if frame.stack_sort == StackSort::Data => frame.category.is_none(),
        sort => sort == frame.stack_sort,
    };
    if text_stacked && !sorts_alike {
        return Err(format!(
            "{path} must repeat the color and order of the arc layer to stack its text alike"
        ));
    }
    if frame.stacked && frame.normalized && !text_stacked {
        // The values themselves would stretch the scale that the arcs share.
        return Err(format!(
            "{path}.encoding.theta must stack like the arc layer"
        ));
    }
    if text_stacked && (!frame.stacked || is_normalized(encoding) != frame.normalized) {
        return Err(format!(
            "{path}.encoding.theta must stack like the arc layer"
        ));
    }

    let number = |key: &str, max: f64| -> Result<Option<f64>, String> {
        match mark.and_then(|mark| mark.get(key)) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => {
                let number = parse_finite_number(value, &format!("{path}.mark.{key}"))?;
                if number.abs() <= max {
                    Ok(Some(number))
                } else {
                    Err(format!(
                        "{path}.mark.{key} must be at most {max} in magnitude"
                    ))
                }
            }
        }
    };
    let mark_radius = number("radius", MAX_RADIUS)?;
    if mark_radius.is_some_and(|radius| radius < 0.0) {
        return Err(format!("{path}.mark.radius must not be negative"));
    }
    let radius_offset = number("radiusOffset", MAX_RADIUS)?.unwrap_or(0.0);
    let dx = number("dx", MAX_RADIUS)?.unwrap_or(0.0);
    let dy = number("dy", MAX_RADIUS)?.unwrap_or(0.0);
    let size = match number("fontSize", limits.max_dimension_px)? {
        None => DEFAULT_TEXT_SIZE,
        Some(size) if size > 0.0 => size,
        Some(_) => return Err(format!("{path}.mark.fontSize must be positive")),
    };
    let property = |key: &str| {
        mark.and_then(|mark| mark.get(key))
            .filter(|value| !value.is_null())
    };
    let font_family = property("font")
        .map(|value| parse_nonempty_string(value, "mark.font"))
        .transpose()?;
    let font_weight = property("fontWeight").map(parse_font_weight).transpose()?;
    let font_style = property("fontStyle").map(parse_font_style).transpose()?;
    let align = property("align")
        .map(parse_align)
        .transpose()?
        .unwrap_or(VegaTextAlign::Center);
    let baseline = property("baseline")
        .map(parse_baseline)
        .transpose()?
        .unwrap_or(TextBaseline::Middle);
    // `mark.fill` wins over the colors of the encoding, and those over `mark.color`.
    let constant = encoding.get("color").and_then(|color| color.get("value"));
    let own_fill = property("fill")
        .or(constant.filter(|value| !value.is_null()))
        .map(|value| parse_css_color(value, "mark.fill"))
        .transpose()?;
    let mark_color = property("color")
        .map(|value| parse_css_color(value, "mark.color"))
        .transpose()?;

    // The text of each slice: a field read per record, or one literal.
    enum Source {
        Field { field: String, is_number: bool },
        Literal(String),
    }
    let source = match (encoding.get("text"), property("text")) {
        (Some(Value::Object(channel)), None) => {
            if strict {
                super::check_object(
                    channel,
                    &["field", "type", "value"],
                    &format!("{path}.encoding.text"),
                )?;
            }
            match (channel.get("field"), channel.get("value")) {
                (Some(Value::String(field)), None) => Source::Field {
                    field: field.clone(),
                    is_number: channel.get("type").and_then(Value::as_str) == Some("quantitative"),
                },
                // As in Vega-Lite, a constant wins over a field.
                (_, Some(value)) => {
                    Source::Literal(scalar_text(Some(value), "encoding.text.value")?)
                }
                _ => {
                    return Err(format!(
                        "{path}.encoding.text must have either field or value"
                    ));
                }
            }
        }
        (None, Some(text)) => Source::Literal(scalar_text(Some(text), "mark.text")?),
        _ => {
            return Err(format!(
                "{path} needs exactly one of encoding.text and mark.text"
            ));
        }
    };

    let default_format = crate::d3format::NumberFormat::parse("")?;

    // The record of each slice. Those of a category are in data order.
    let slice_records: Vec<&Map<String, Value>> = match &source {
        Source::Literal(_) => Vec::new(),
        Source::Field { .. } => {
            let mut by_category = std::collections::HashMap::<String, Vec<_>>::new();
            for (index, record) in records.iter().enumerate() {
                // Without a category every record has its own.
                let category = match &frame.category {
                    Some(field) => super::field_category(record, Some(field)),
                    None => index.to_string(),
                };
                by_category.entry(category).or_default().push(record);
            }
            let slots: Vec<usize> = (0..geometry.slices.len())
                .map(|index| geometry.category_of(index))
                .collect();
            let mut found = Vec::with_capacity(slots.len());
            for part in slots.chunk_by(|a, b| a == b) {
                let category = spec.categories.get(part[0]);
                let own = category.and_then(|category| by_category.get(category));
                match own {
                    Some(own) if own.len() == part.len() => found.extend(own),
                    // Aggregates and missing values leave fewer slices.
                    _ => {
                        return Err(format!(
                            "{path} needs one record per arc slice; {:?} has {} for {}",
                            category.map_or("", String::as_str),
                            own.map_or(0, Vec::len),
                            part.len()
                        ));
                    }
                }
            }
            found
        }
    };
    let series = spec.series.first();
    // Labels follow the arcs' data paint order, so overlapping labels stack as in Vega.
    let order: Vec<usize> = if geometry.paint_order.len() == geometry.slices.len() {
        geometry.paint_order.clone()
    } else {
        (0..geometry.slices.len()).collect()
    };
    for index in order {
        let slot = geometry.category_of(index);
        let Some(Some(slice)) = places.unwrap_or(&geometry.slices).get(index) else {
            continue;
        };
        let text = match &source {
            Source::Literal(text) => text.clone(),
            Source::Field { field, is_number } => {
                let record = slice_records[index];
                match record.get(field) {
                    None => super::missing::UNDEFINED_LABEL.to_owned(),
                    Some(Value::Null) => super::missing::NULL_LABEL.to_owned(),
                    // d3's default format, as on other text marks.
                    Some(Value::Number(number)) if *is_number => {
                        default_format.format(number.as_f64().unwrap_or(f64::NAN))
                    }
                    value => scalar_text(value, &format!("{path} text field {field:?}"))?,
                }
            }
        };
        let angle = if text_stacked {
            slice.middle_angle
        } else {
            slice.value_angle
        };
        let radius = match (text_radius.is_some(), slice.outer) {
            (true, Some(t)) => VegaLabelRadius::Scaled(t),
            _ => VegaLabelRadius::Pixels(mark_radius.unwrap_or(0.0)),
        };
        let fill = match own_fill {
            Some(fill) => fill,
            None if text_color.is_some() => series.map_or(BLACK, |series| series.fill_at(slot)),
            None => mark_color.unwrap_or(BLACK),
        };
        let label = VegaArcLabel {
            text,
            angle,
            radius,
            radius_offset,
            dx,
            dy,
            fill,
            size,
            align,
            baseline,
            font_family: font_family.clone(),
            font_weight: font_weight.clone(),
            font_style: font_style.clone(),
            below_arcs,
        };
        // Checked before it is kept, so repeated literals cannot outgrow the text budgets.
        budget.check(&label, limits)?;
        labels.push(label);
    }
    Ok(())
}
