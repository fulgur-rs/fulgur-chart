//! Chart.js matrix charts (chartjs-chart-matrix) with real scales.
//!
//! The plugin draws one rectangle per datum at its position on two ordinary Chart.js scales,
//! so this module rewrites the chart as a scatter chart with the same scales, lets the scatter
//! parser read it, and then hands the rectangles back to it. Category scales, which scatter
//! charts have no notion of, become label positions here.

use crate::ir::{BandPadding, ChartKind, ChartSpec, Color, LegendBoxStroke, MatrixCell};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// What an element gets when some dataset of the chart sets a color and it does not
/// (Chart.js `defaults.backgroundColor` / `defaults.borderColor`).
const DEFAULT_COLOR: &str = "rgba(0,0,0,0.1)";
/// Most labels of one category scale.
const MAX_LABELS: usize = 10_000;
/// The dataset options of a rectangle, also read from `options.elements.matrix`.
pub(super) const ELEMENT_KEYS: &[&str] = &[
    "backgroundColor",
    "borderColor",
    "borderWidth",
    "borderRadius",
    "width",
    "height",
    "anchorX",
    "anchorY",
];

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
const CORNERS: [&str; 4] = ["topLeft", "topRight", "bottomRight", "bottomLeft"];

/// Strict check of the per-side and per-corner values in a rectangle's options.
pub(super) fn check_element_keys(options: &Map<String, Value>, path: &str) -> Result<(), String> {
    for (key, sides) in [("borderWidth", &SIDES), ("borderRadius", &CORNERS)] {
        let values = match options.get(key) {
            Some(Value::Array(values)) => values.as_slice(),
            Some(value) => std::slice::from_ref(value),
            None => &[],
        };
        for value in values.iter().filter_map(Value::as_object) {
            super::chartjs::check_object(value, sides, &format!("{path}.{key}"))?;
        }
    }
    // The schema's types, which the lenient reading would otherwise skip.
    let each = |key: &str| match options.get(key) {
        Some(Value::Array(values)) => values.iter().collect::<Vec<_>>(),
        Some(Value::Null) | None => Vec::new(),
        Some(value) => vec![value],
    };
    for key in ["width", "height"] {
        if each(key).iter().any(|value| !value.is_number()) {
            return Err(format!(
                "{path}.{key}: expected a number or an array of numbers"
            ));
        }
    }
    for (key, names) in [
        ("anchorX", ["left", "start", "center", "right", "end"]),
        ("anchorY", ["top", "start", "center", "bottom", "end"]),
    ] {
        if each(key)
            .iter()
            .any(|value| !value.as_str().is_some_and(|name| names.contains(&name)))
        {
            return Err(format!(
                "{path}.{key}: expected one of {} or an array of them",
                names.join(", ")
            ));
        }
    }
    Ok(())
}

/// A matrix chart rewritten as a scatter chart.
pub(super) struct Lowered {
    /// The scatter chart's JSON.
    pub(super) chart: Value,
    x: Axis,
    y: Axis,
    /// The rectangles of each shown dataset, one per remaining point.
    datasets: Vec<Vec<Cell>>,
}

struct Axis {
    /// The visible labels of a category scale.
    labels: Option<Vec<String>>,
    offset: bool,
    reverse: bool,
}

/// A rectangle before its colors are parsed.
struct Cell {
    shape: MatrixCell,
    fill: Option<String>,
    stroke: Option<String>,
}

/// Whether the chart is one the plugin draws: a scale names its type, or some datum has a
/// numeric position. Without either, positions are texts on linear scales, where the plugin
/// draws nothing; fulgur keeps drawing its own heat map for those.
pub(super) fn has_scales(chart: &Value) -> bool {
    let typed = |axis: &str| {
        scale_options(chart, axis)
            .is_some_and(|scale| scale.get("type").is_some_and(Value::is_string))
    };
    typed("x")
        || typed("y")
        || datasets(chart)
            .iter()
            .filter_map(|dataset| dataset.get("data")?.as_array())
            .flatten()
            .any(|datum| {
                ["x", "y"]
                    .iter()
                    .any(|key| datum.get(*key).is_some_and(Value::is_number))
            })
}

fn scale_options<'a>(chart: &'a Value, axis: &str) -> Option<&'a Map<String, Value>> {
    chart.get("options")?.get("scales")?.get(axis)?.as_object()
}

fn datasets(chart: &Value) -> &[Value] {
    chart
        .get("data")
        .and_then(|data| data.get("datasets"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// `value[index % value.length]` for an array (Chart.js indexable options), else `value`.
fn indexed(value: Option<&Value>, index: usize) -> Option<&Value> {
    match value? {
        Value::Array(values) if values.is_empty() => None,
        Value::Array(values) => values.get(index % values.len()),
        Value::Null => None,
        value => Some(value),
    }
}

fn number(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
}

/// Top, right, bottom and left (or the corners from the top left clockwise) of an option
/// given once or per side.
fn four(value: Option<&Value>, keys: [&str; 4]) -> [f64; 4] {
    match value {
        Some(Value::Object(sides)) => keys.map(|key| number(sides.get(key)).unwrap_or(0.0)),
        value => [number(value).unwrap_or(0.0); 4],
    }
    .map(|side| side.max(0.0))
}

/// A category scale while the chart is read.
struct Category {
    /// Index into the label lists: scales without labels of their own share `data.labels`.
    list: usize,
    min: Option<Value>,
    max: Option<Value>,
}

/// The labels scales look their positions up in.
#[derive(Default)]
struct Labels {
    texts: Vec<Value>,
    /// First and last place of each label.
    places: HashMap<LabelKey, (usize, usize)>,
}

/// A label compared like JavaScript's `===`: a number never equals its text.
#[derive(PartialEq, Eq, Hash)]
enum LabelKey {
    Text(String),
    Number(u64),
}

impl LabelKey {
    fn new(label: &Value) -> Option<Self> {
        match label {
            Value::String(text) => Some(Self::Text(text.clone())),
            // Adding 0 turns -0 into 0.
            Value::Number(number) => Some(Self::Number((number.as_f64()? + 0.0).to_bits())),
            _ => None,
        }
    }
}

impl Labels {
    fn new(texts: Vec<Value>) -> Result<Self, String> {
        if texts.len() > MAX_LABELS {
            return Err(too_many_labels());
        }
        let mut places = HashMap::new();
        for (place, label) in texts.iter().enumerate() {
            if let Some(key) = LabelKey::new(label) {
                places.entry(key).or_insert((place, place)).1 = place;
            }
        }
        Ok(Self { texts, places })
    }

    fn clamp(&self, place: f64) -> f64 {
        place
            .round()
            .clamp(0.0, self.texts.len().saturating_sub(1) as f64)
    }

    /// Chart.js's `CategoryScale.parse`: the label's place, or `fallback` when it is there
    /// twice or is an unknown number. An unknown text is added at the end.
    fn parse(&mut self, raw: &Value, fallback: f64) -> Result<Option<f64>, String> {
        let Some(key) = LabelKey::new(raw) else {
            return Ok(None);
        };
        let place = match self.places.get(&key) {
            Some((first, last)) if first == last => *first as f64,
            Some(_) => fallback,
            None if raw.is_string() => {
                let place = self.texts.len();
                if place >= MAX_LABELS {
                    return Err(too_many_labels());
                }
                self.texts.push(raw.clone());
                self.places.insert(key, (place, place));
                place as f64
            }
            None => fallback,
        };
        Ok(Some(self.clamp(place)))
    }
}

fn too_many_labels() -> String {
    format!("matrix: a category scale has more than {MAX_LABELS} labels")
}

/// `+raw` of a linear or logarithmic scale.
fn parse_number(raw: &Value) -> Option<f64> {
    match raw {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => Some(super::chartjs::js_string_to_number(text)),
        Value::Bool(value) => Some(f64::from(u8::from(*value))),
        _ => None,
    }
    .filter(|value| value.is_finite())
}

/// Rewrites a chart that [`has_scales`].
pub(super) fn lower(mut chart: Value) -> Result<Lowered, String> {
    let element = chart
        .get("options")
        .and_then(|options| options.get("elements"))
        .and_then(|elements| elements.get("matrix"))
        .cloned()
        .unwrap_or_default();
    let list = |key: &str| {
        chart
            .get("data")
            .and_then(|data| data.get(key))
            .and_then(Value::as_array)
            .cloned()
    };
    // `scale.options.labels || data.xLabels / data.yLabels || data.labels || []`.
    let mut lists = vec![list("labels").unwrap_or_default()];
    let mut category = |axis: &str, data_key: &str| {
        let scale = scale_options(&chart, axis)?;
        (scale.get("type")?.as_str()? == "category").then(|| {
            let own = scale
                .get("labels")
                .and_then(Value::as_array)
                .cloned()
                .or_else(|| list(data_key));
            let bound = |key: &str| scale.get(key).filter(|value| !value.is_null()).cloned();
            Category {
                list: own.map_or(0, |labels| {
                    lists.push(labels);
                    lists.len() - 1
                }),
                min: bound("min"),
                max: bound("max"),
            }
        })
    };
    let categories = [category("x", "xLabels"), category("y", "yLabels")];
    let mut lists = lists
        .into_iter()
        .map(Labels::new)
        .collect::<Result<Vec<_>, _>>()?;
    let is_time = |axis: &str| {
        scale_options(&chart, axis)
            .and_then(|scale| scale.get("type")?.as_str())
            .is_some_and(|kind| matches!(kind, "time" | "timeseries"))
    };
    let time = [is_time("x"), is_time("y")];

    // The bounds are parsed when the scales are set up, before any datum.
    let mut bounds = [(None, None); 2];
    for (axis, category) in categories.iter().enumerate() {
        let Some(category) = category else { continue };
        let labels = &mut lists[category.list];
        let mut bound = |raw: &Option<Value>| match raw {
            Some(raw) => labels.parse(raw, raw.as_f64().unwrap_or(0.0)),
            None => Ok(None),
        };
        bounds[axis] = (bound(&category.min)?, bound(&category.max)?);
    }

    let colored = datasets(&chart).iter().chain([&element]).any(|options| {
        ["backgroundColor", "borderColor"].iter().any(|key| {
            options
                .get(*key)
                .is_some_and(|color| !color.is_null() && color.as_str() != Some(""))
        })
    });
    let mut cells = Vec::new();
    let raw_datasets = chart
        .get_mut("data")
        .and_then(|data| data.get_mut("datasets"))
        .and_then(Value::as_array_mut)
        .filter(|datasets| !datasets.is_empty())
        .ok_or("matrix チャートには dataset が 1 つ必要です")?;
    for (dataset_index, dataset) in raw_datasets.iter_mut().enumerate() {
        let dataset = dataset
            .as_object_mut()
            .ok_or_else(|| format!("data.datasets[{dataset_index}] must be an object"))?;
        let mut options: Map<String, Value> = Map::new();
        for key in ELEMENT_KEYS {
            let own = dataset.remove(*key).filter(|value| !value.is_null());
            if let Some(value) = own.or_else(|| element.get(*key).cloned()) {
                options.insert((*key).to_owned(), value);
            }
        }
        let data = match dataset.remove("data") {
            Some(Value::Array(data)) => data,
            None | Some(Value::Null) => Vec::new(),
            Some(_) => {
                return Err(format!(
                    "data.datasets[{dataset_index}].data must be an array"
                ));
            }
        };
        let mut points = Vec::with_capacity(data.len());
        let mut shapes = Vec::with_capacity(data.len());
        for (index, datum) in data.iter().enumerate() {
            let mut position = |axis: usize, key: &str| -> Result<Option<Value>, String> {
                let raw = datum.get(key).unwrap_or(&Value::Null);
                if let Some(category) = &categories[axis] {
                    return Ok(lists[category.list]
                        .parse(raw, index as f64)?
                        .map(|place| json!(place)));
                }
                if time[axis] {
                    return Ok(Some(raw.clone()).filter(|raw| !raw.is_null()));
                }
                Ok(parse_number(raw).map(|value| json!(value)))
            };
            let (x, y) = (position(0, "x")?, position(1, "y")?);
            // A datum without a position on both scales is not drawn.
            let (Some(x), Some(y)) = (x, y) else { continue };
            points.push(json!({"x": x, "y": y}));
            shapes.push(cell(&options, index));
        }
        dataset.insert("data".to_owned(), Value::Array(points));
        dataset.remove("type");
        // The legend shows the first rectangle's colors.
        for key in ["backgroundColor", "borderColor"] {
            let color = indexed(options.get(key), 0)
                .and_then(Value::as_str)
                .filter(|color| !color.is_empty())
                .or(colored.then_some(DEFAULT_COLOR));
            if let Some(color) = color {
                dataset.insert(key.to_owned(), json!(color));
            }
        }
        if !dataset
            .get("hidden")
            .is_some_and(super::chartjs::json_truthy)
        {
            cells.push(shapes);
        }
    }

    // Shift every position so that the first visible label is 0.
    let mut axes = Vec::with_capacity(2);
    for (axis, (key, offset, reverse)) in [("x", true, false), ("y", false, true)]
        .into_iter()
        .enumerate()
    {
        let scale = scale_options(&chart, key);
        let flag = |name: &str, default: bool| {
            scale
                .and_then(|scale| scale.get(name)?.as_bool())
                .unwrap_or(default)
        };
        let (offset, reverse) = (flag("offset", offset), flag("reverse", reverse));
        let labels = categories[axis].as_ref().map(|category| {
            let labels = &lists[category.list].texts;
            let last = labels.len().saturating_sub(1);
            let start = bounds[axis].0.map_or(0, |min| min as usize).min(last);
            let end = bounds[axis].1.map_or(last, |max| max as usize).min(last);
            let visible = labels
                .get(start..=end)
                .unwrap_or_default()
                .iter()
                .map(super::chartjs_parsing::js_text)
                .collect::<Vec<_>>();
            (start, visible)
        });
        let labels = labels.map(|(start, visible)| {
            if start > 0 {
                shift_positions(&mut chart, key, start as f64);
            }
            // Bounds in the wrong order leave a scale of one step without labels.
            if visible.is_empty() {
                vec![String::new()]
            } else {
                visible
            }
        });
        axes.push(Axis {
            // A category scale puts its first label at the top or left; a vertical one is
            // drawn upside down compared to the other scales.
            reverse: reverse != (labels.is_some() && key == "y"),
            labels,
            offset,
        });
    }
    let (Some(y), Some(x)) = (axes.pop(), axes.pop()) else {
        unreachable!("two axes were pushed")
    };

    let Some(top) = chart.as_object_mut() else {
        return Err("matrix: the chart must be an object".to_owned());
    };
    top.insert("type".to_owned(), json!("scatter"));
    if let Some(data) = top.get_mut("data").and_then(Value::as_object_mut) {
        for key in ["labels", "xLabels", "yLabels"] {
            data.remove(key);
        }
    }
    // `null` is the same as leaving the options out.
    let object = |value: &mut Value| {
        if value.is_null() {
            *value = json!({});
        }
    };
    let options = top.entry("options").or_insert_with(|| json!({}));
    object(options);
    if let Some(options) = options.as_object_mut() {
        options.remove("elements");
        let scales = options.entry("scales").or_insert_with(|| json!({}));
        object(scales);
        if let Some(scales) = scales.as_object_mut() {
            for (key, axis) in [("x", &x), ("y", &y)] {
                let scale = scales.entry(key).or_insert_with(|| json!({}));
                object(scale);
                let Some(scale) = scale.as_object_mut() else {
                    continue;
                };
                scale.insert("reverse".to_owned(), json!(axis.reverse));
                scale.remove("labels");
                if axis.labels.is_some() {
                    scale.insert("type".to_owned(), json!("linear"));
                    scale.remove("min");
                    scale.remove("max");
                }
            }
        }
    }
    Ok(Lowered {
        chart,
        x,
        y,
        datasets: cells,
    })
}

fn shift_positions(chart: &mut Value, key: &str, by: f64) {
    let datasets = chart
        .get_mut("data")
        .and_then(|data| data.get_mut("datasets"))
        .and_then(Value::as_array_mut);
    for datum in datasets
        .into_iter()
        .flatten()
        .filter_map(|dataset| dataset.get_mut("data")?.as_array_mut())
        .flatten()
    {
        if let Some(place) = datum.get_mut(key)
            && let Some(value) = place.as_f64()
        {
            *place = json!(value - by);
        }
    }
}

/// Datum `index`'s rectangle.
fn cell(options: &Map<String, Value>, index: usize) -> Cell {
    let option = |key: &str| indexed(options.get(key), index);
    let size = |key: &str| number(option(key)).unwrap_or(20.0).max(0.0);
    let (width, height) = (size("width"), size("height"));
    let share = |key: &str, start: &str, end: &str| match option(key).and_then(Value::as_str) {
        Some(anchor) if anchor == start || anchor == "start" => 0.0,
        Some(anchor) if anchor == end || anchor == "end" => 1.0,
        _ => 0.5,
    };
    let text = |key: &str| option(key).and_then(Value::as_str).map(str::to_owned);
    let [top, right, bottom, left] = four(option("borderWidth"), SIDES);
    let radius = four(option("borderRadius"), CORNERS);
    Cell {
        shape: MatrixCell {
            index,
            width,
            height,
            anchor: [
                share("anchorX", "left", "right"),
                share("anchorY", "top", "bottom"),
            ],
            border: [
                top.min(height / 2.0),
                right.min(width / 2.0),
                bottom.min(height / 2.0),
                left.min(width / 2.0),
            ],
            radius,
            fill: Color {
                r: 0,
                g: 0,
                b: 0,
                a: 0.0,
            },
            stroke: None,
        },
        fill: text("backgroundColor"),
        stroke: text("borderColor"),
    }
}

impl Lowered {
    /// Turns the parsed scatter chart into the matrix chart.
    pub(super) fn raise(
        self,
        mut spec: ChartSpec,
        parse_color: impl Fn(&str) -> Option<Color>,
    ) -> Result<ChartSpec, String> {
        for (axis, lowered) in [(&mut spec.x_axis, &self.x), (&mut spec.y_axis, &self.y)] {
            axis.offset = lowered.offset;
            axis.border.color.get_or_insert(spec.theme.grid_color);
            if let Some(labels) = &lowered.labels {
                axis.ticks.point_labels.clone_from(labels);
                if !lowered.offset {
                    // The first and last label sit on the edges.
                    axis.band_padding = BandPadding {
                        // A single label stands at the start.
                        align: 0.0,
                        ..BandPadding::new(1.0, 0.0)
                    };
                }
            }
        }
        if let Some(labels) = self.x.labels {
            spec.categories = labels;
        }
        if spec.series.len() != self.datasets.len() {
            return Err("matrix: some datasets could not be read".to_owned());
        }
        let mut cells = Vec::with_capacity(self.datasets.len());
        for (series, dataset) in spec.series.iter_mut().zip(self.datasets) {
            if series.points.len() != dataset.len() {
                return Err("matrix: some data could not be read".to_owned());
            }
            // The Colors plugin or the defaults color what the options leave out; the
            // scatter parser has resolved that for the dataset.
            let (fill, stroke) = (series.fill_at(0), series.stroke_at(0));
            let dataset: Vec<MatrixCell> = dataset
                .into_iter()
                .map(|cell| MatrixCell {
                    fill: cell.fill.as_deref().and_then(&parse_color).unwrap_or(fill),
                    stroke: cell.shape.border.iter().any(|side| *side > 0.0).then(|| {
                        cell.stroke
                            .as_deref()
                            .and_then(&parse_color)
                            .unwrap_or(stroke)
                    }),
                    ..cell.shape
                })
                .collect();
            series.series_type = crate::ir::SeriesType::Bar;
            series.line_style = None;
            series.point_fill = None;
            series.legend_stroke = dataset.first().and_then(|cell| {
                Some(LegendBoxStroke::solid(
                    cell.stroke?,
                    cell.border.iter().sum::<f64>() / 4.0,
                ))
            });
            cells.push(dataset);
        }
        spec.kind = ChartKind::MatrixCells(cells);
        Ok(spec)
    }
}
