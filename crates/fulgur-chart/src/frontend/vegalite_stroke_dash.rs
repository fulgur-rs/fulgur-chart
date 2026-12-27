//! Vega-Lite `strokeDash` and `strokeWidth` on `line` marks.
//!
//! - A `strokeDash` or `strokeWidth` field splits the data into one line per value, like a
//!   color field. `strokeDash` gives each line a dash pattern from Vega-Lite's default range
//!   (`[1, 0]`, `[4, 2]`, `[2, 1]`, `[1, 1]`, `[1, 2, 4, 2]`, repeated) and a nominal or
//!   ordinal `strokeWidth` a width on Vega-Lite's point scale over `[1, 4]` (evenly spaced,
//!   2.5 for a single value), in the order of the sorted field values. Without a color
//!   field every line keeps the single mark color. The legend draws each entry as a short
//!   stroke with the line's dash and width, as Vega-Lite does.
//! - A color field on the same field keeps its colors (in `color.sort` order) and merges
//!   all channels into one legend; a stroke channel's `legend` styles it when `color` has
//!   no legend.
//! - A constant `{"value": [...]}` channel, or `mark.strokeDash`, dashes every line; the
//!   encoding wins over the mark property. (A constant `strokeWidth` is a mark style, see
//!   `vegalite_mark.rs`.)
//!
//! Channels on different fields (several legends), a quantitative `strokeWidth`,
//! `scale` / `sort` on the channels, `color.scale` or two legends with a same-field
//! channel, `detail` with a field channel, and these channels in layered or concatenated
//! views are rejected for now.

use crate::ir::{ChartSpec, DatasetLineStyle, LegendStroke};
use serde_json::{Map, Value};

const DASH_TYPES: &[&str] = &["nominal", "ordinal"];

/// Vega-Lite's default `strokeDash` scale range (`compile/scale/range.ts`).
const DEFAULT_DASHES: &[&[f64]] = &[
    &[1.0, 0.0],
    &[4.0, 2.0],
    &[2.0, 1.0],
    &[1.0, 1.0],
    &[1.0, 2.0, 4.0, 2.0],
];

/// Vega-Lite's `config.scale.minStrokeWidth` / `maxStrokeWidth`.
const MIN_STROKE_WIDTH: f64 = 1.0;
const MAX_STROKE_WIDTH: f64 = 4.0;

/// Vega-Lite's legend `symbolStrokeWidth`, used when the width is not encoded.
const LEGEND_STROKE_WIDTH: f64 = 1.5;

/// The `strokeDash` / `strokeWidth` of a line spec, removed from it (see
/// [`apply_line_stroke`]).
#[derive(Debug, Default)]
pub(in crate::frontend) struct LineStroke {
    /// One dash pattern for every line.
    constant_dash: Option<Vec<f64>>,
    /// A field split by `strokeDash` and / or `strokeWidth`.
    split: Option<StrokeSplit>,
}

#[derive(Debug)]
struct StrokeSplit {
    /// `strokeDash` names the split field.
    dash: bool,
    /// `strokeWidth` names the split field.
    width: bool,
    /// The field was moved into a synthesized color split (there was no color field), so
    /// the lines go back to the single mark color.
    recolor: bool,
    /// Each series label's position in Vega-Lite's ascending domain.
    ranks: std::collections::HashMap<String, usize>,
}

impl LineStroke {
    /// Whether the field was moved into a synthesized color split, whose legend this
    /// split then owns.
    pub(in crate::frontend) fn synthesized_color(&self) -> bool {
        self.split.as_ref().is_some_and(|split| split.recolor)
    }
}

/// A channel's `legend` with its path, for error messages.
pub(in crate::frontend) type ChannelLegend = (String, Value);

fn takes_stroke_dash(top: &Map<String, Value>) -> bool {
    super::read_mark_name(top) == Some("line")
}

/// A field channel removed from the encoding.
struct FieldChannel {
    name: &'static str,
    field: String,
    legend: Option<Value>,
}

/// Check a channel's keys and type and return its field. `None` for a value channel.
fn field_channel(
    channel: &mut Map<String, Value>,
    name: &'static str,
    strict: bool,
) -> Result<Option<FieldChannel>, String> {
    if strict {
        super::check_object(
            channel,
            &["field", "type", "value", "legend"],
            &format!("encoding.{name}"),
        )?;
    }
    for key in ["scale", "sort"] {
        if channel.get(key).is_some_and(|value| !value.is_null()) {
            return Err(format!("encoding.{name}.{key} is not supported yet"));
        }
    }
    let field = match channel.get("field") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(field)) => field.clone(),
        Some(_) => return Err(format!("encoding.{name}.field must be a string")),
    };
    if channel.get("value").is_some_and(|value| !value.is_null()) {
        return Err(format!(
            "encoding.{name} cannot have both a field and a value"
        ));
    }
    match channel.get("type") {
        None | Some(Value::Null) => {}
        Some(Value::String(kind)) if DASH_TYPES.contains(&kind.as_str()) => {}
        Some(Value::String(_)) => {
            return Err(format!(
                "encoding.{name}.type other than nominal or ordinal is not supported yet"
            ));
        }
        Some(_) => return Err(format!("encoding.{name}.type must be a string")),
    }
    Ok(Some(FieldChannel {
        name,
        field,
        legend: channel.remove("legend"),
    }))
}

/// Take `strokeDash` and a `strokeWidth` field out of a line spec. A field without a color
/// field becomes a color split. The channel legend (if any) is returned with its path: it
/// becomes the color legend of a synthesized split, or styles the shared legend of a
/// same-field color.
///
/// Run before `detail` (whose synthesized color it would mistake for a color field), after
/// the color legend and mark style are taken out, so neither sees the synthesized `color`
/// field.
pub(in crate::frontend) fn take_line_stroke(
    value: &mut Value,
    strict: bool,
) -> Result<(Option<LineStroke>, Option<ChannelLegend>), String> {
    let Some(top) = value.as_object_mut() else {
        return Ok((None, None));
    };
    if !takes_stroke_dash(top) {
        return Ok((None, None));
    }
    let mut stroke = LineStroke::default();
    if let Some(Value::Object(mark)) = top.get_mut("mark")
        && let Some(raw) = mark.remove("strokeDash").filter(|raw| !raw.is_null())
    {
        stroke.constant_dash = Some(parse_pattern(&raw, "mark.strokeDash")?);
    }
    let mut fields = Vec::new();
    if let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) {
        match encoding.remove("strokeDash").filter(|dash| !dash.is_null()) {
            None => {}
            Some(Value::Object(mut channel)) => {
                match field_channel(&mut channel, "strokeDash", strict)? {
                    Some(field) => fields.push(field),
                    None => {
                        // A constant takes no field options; reject them rather than drop them.
                        let has_value = channel.get("value").is_some_and(|value| !value.is_null());
                        if has_value
                            && let Some(key) = channel.keys().find(|key| key.as_str() != "value")
                        {
                            return Err(format!(
                                "encoding.strokeDash.{} needs a field",
                                crate::temporal::bounded_error_fragment(key)
                            ));
                        }
                        match channel.get("value") {
                            None | Some(Value::Null) => {
                                return Err("encoding.strokeDash needs a field or a value".into());
                            }
                            Some(raw) => {
                                stroke.constant_dash =
                                    Some(parse_pattern(raw, "encoding.strokeDash.value")?);
                            }
                        }
                    }
                }
            }
            Some(_) => return Err("encoding.strokeDash must be an object".into()),
        }
        // A constant strokeWidth stays for the mark style.
        if let Some(Value::Object(channel)) = encoding.get_mut("strokeWidth")
            && channel.get("field").is_some_and(|field| !field.is_null())
            && let Some(field) = field_channel(channel, "strokeWidth", strict)?
        {
            encoding.remove("strokeWidth");
            fields.push(field);
        }
    }
    let Some(field) = fields.first().map(|channel| channel.field.clone()) else {
        return Ok((stroke.constant_dash.is_some().then_some(stroke), None));
    };
    if fields.iter().any(|channel| channel.field != field) {
        return Err(
            "encoding.strokeDash and encoding.strokeWidth on different fields are not supported yet"
                .into(),
        );
    }
    let dash = fields.iter().any(|channel| channel.name == "strokeDash");
    let width = fields.iter().any(|channel| channel.name == "strokeWidth");
    let names = fields
        .iter()
        .map(|channel| format!("encoding.{}", channel.name))
        .collect::<Vec<_>>()
        .join(" / ");
    let mut legends = fields.into_iter().filter_map(|channel| {
        channel
            .legend
            .map(|legend| (format!("encoding.{}.legend", channel.name), legend))
    });
    let legend = legends.next();
    if legends.next().is_some() {
        return Err(
            "legends on both encoding.strokeDash and encoding.strokeWidth are not supported yet"
                .into(),
        );
    }
    let ranks = ascending_ranks(top, &field, if dash { "strokeDash" } else { "strokeWidth" })?;
    let encoding = top
        .get_mut("encoding")
        .and_then(Value::as_object_mut)
        .ok_or("encoding must be an object")?;
    if encoding
        .get("detail")
        .is_some_and(|detail| !detail.is_null())
    {
        return Err(format!("{names} with encoding.detail is not supported yet"));
    }
    let recolor = match super::channel_field(encoding, "color") {
        Some(color_field) if color_field == field => {
            // A color domain (`scale.domain`) can drop or add values the stroke domain
            // keeps; `sort` only reorders the series, and strokes follow the sorted values.
            if encoding
                .get("color")
                .and_then(Value::as_object)
                .and_then(|color| color.get("scale"))
                .is_some_and(|scale| !scale.is_null())
            {
                return Err(format!(
                    "encoding.color.scale with {names} on the same field is not supported yet"
                ));
            }
            // The shared legend takes the channel legend (see `merge_field_legend`).
            false
        }
        Some(_) => {
            return Err(format!(
                "{names} with a color field on another field is not supported yet"
            ));
        }
        None => {
            let mut color = Map::new();
            color.insert("field".into(), Value::String(field));
            color.insert("type".into(), Value::from("nominal"));
            encoding.insert("color".into(), Value::Object(color));
            true
        }
    };
    stroke.split = Some(StrokeSplit {
        dash,
        width,
        recolor,
        ranks,
    });
    Ok((Some(stroke), legend))
}

/// Parse a dash pattern: an array of at most
/// [`crate::guard::MAX_BORDER_DASH_ELEMENTS`] finite non-negative numbers.
fn parse_pattern(raw: &Value, path: &str) -> Result<Vec<f64>, String> {
    let error = || {
        format!(
            "{path} must be an array of at most {} finite non-negative numbers",
            crate::guard::MAX_BORDER_DASH_ELEMENTS
        )
    };
    let items = raw.as_array().ok_or_else(error)?;
    if items.len() > crate::guard::MAX_BORDER_DASH_ELEMENTS {
        return Err(error());
    }
    // An odd-length pattern is drawn repeated once, which must stay within the limit.
    if items.len() % 2 == 1 && items.len() * 2 > crate::guard::MAX_BORDER_DASH_ELEMENTS {
        return Err(format!(
            "{path} with an odd number of entries must have at most {}",
            crate::guard::MAX_BORDER_DASH_ELEMENTS / 2
        ));
    }
    items
        .iter()
        .map(|item| {
            item.as_f64()
                .filter(|number| number.is_finite() && *number >= 0.0)
                .ok_or_else(error)
        })
        .collect()
}

/// The pattern as the renderer draws it: an odd-length list repeats once (as in SVG and
/// canvas), and a pattern without gaps is solid (empty).
fn normalize(pattern: &[f64]) -> Vec<f64> {
    let mut dash = pattern.to_vec();
    if dash.len() % 2 == 1 {
        dash.extend_from_slice(pattern);
    }
    if dash.iter().skip(1).step_by(2).all(|gap| *gap == 0.0) {
        dash.clear();
    }
    dash
}

fn set_dash(series: &mut crate::ir::Series, dash: Vec<f64>) {
    series.line_style = (!dash.is_empty()).then(|| {
        Box::new(DatasetLineStyle {
            show_line: true,
            point_style: None,
            border_dash: dash,
            border_dash_offset: 0.0,
            chartjs: false,
            line_width: None,
            absent_categories: Vec::new(),
            points: Default::default(),
            cap: Default::default(),
            join: Default::default(),
            clip: None,
        })
    });
}

/// Each field value's position in Vega-Lite's default ascending scale-domain order (the
/// color channel's default sort, which compares the raw values: numbers numerically,
/// strings as strings), keyed by every label a series of that value can carry.
pub(in crate::frontend) fn ascending_ranks(
    top: &Map<String, Value>,
    field: &str,
    channel: &str,
) -> Result<std::collections::HashMap<String, usize>, String> {
    let records: Vec<Map<String, Value>> = top
        .get("data")
        .and_then(|data| data.get("values"))
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(Value::as_object).cloned().collect())
        .unwrap_or_default();
    reject_label_collisions(&records, field, channel)?;
    let domain = super::sort::CategoryOrders::from_encoding(&Map::new(), None)?.channel_categories(
        "color",
        &records,
        Some(field),
    );
    let mut ranks: std::collections::HashMap<String, usize> = domain
        .into_iter()
        .enumerate()
        .map(|(index, label)| (label, index))
        .collect();
    // Temporal lines name a number series by its shortest f64 spelling, which differs from
    // the exact category label for integers beyond 2^53.
    for value in records.iter().filter_map(|record| record.get(field)) {
        if let Value::Number(number) = value
            && let Some(rank) = ranks.get(&super::number_category(number)).copied()
        {
            for label in value_labels(value) {
                ranks.entry(label).or_insert(rank);
            }
        }
    }
    Ok(ranks)
}

/// The labels a field value can carry as a series name or domain entry, with its JSON type.
fn value_labels(value: &Value) -> Vec<String> {
    match value {
        Value::String(text) => vec![text.clone()],
        Value::Number(number) => {
            let mut labels = vec![super::number_category(number)];
            if let Some(float) = number.as_f64() {
                let short = super::canonical_number_name(super::canonical_number_bits(float));
                if short != labels[0] {
                    labels.push(short);
                }
            }
            labels
        }
        Value::Bool(flag) => vec![flag.to_string()],
        _ => Vec::new(),
    }
}

/// Series are named by their value's label, so values of different JSON types sharing a
/// label (`2` and `"2"`, `true` and `"true"`, `9007199254740993` and `"9007199254740992"`)
/// would share a dash rank while Vega-Lite gives them distinct domain entries. Reject that
/// mix rather than draw it ambiguously.
fn reject_label_collisions(
    records: &[Map<String, Value>],
    field: &str,
    channel: &str,
) -> Result<(), String> {
    let mut kinds: std::collections::HashMap<String, u8> = std::collections::HashMap::new();
    for value in records.iter().filter_map(|record| record.get(field)) {
        let kind = match value {
            Value::String(_) => 0,
            Value::Number(number) => {
                if !exact_in_f64(number) {
                    return Err(format!(
                        "encoding.{channel}.field integers beyond 2^53 that a double cannot hold exactly are not supported yet"
                    ));
                }
                1
            }
            Value::Bool(_) => 2,
            _ => continue,
        };
        for label in value_labels(value) {
            if *kinds.entry(label).or_insert(kind) != kind {
                return Err(format!(
                    "encoding.{channel}.field values of different types with the same label are not supported yet"
                ));
            }
        }
    }
    Ok(())
}

/// Whether a JSON integer survives the round trip through f64. Temporal lines group
/// values as doubles (as JavaScript does) while the domain keeps exact integers, so two
/// integers sharing a double would disagree on how many dash ranks exist.
fn exact_in_f64(number: &serde_json::Number) -> bool {
    if let Some(int) = number.as_i64() {
        (int as f64) as i64 == int && (int as f64) != 9.223_372_036_854_776e18
    } else if let Some(int) = number.as_u64() {
        let float = int as f64;
        float < 1.844_674_407_370_955_2e19 && float as u64 == int
    } else {
        // A float, or (with serde_json's `arbitrary_precision`) an integer outside the
        // 64-bit range: such an integer must spell the same as the double it rounds to.
        let text = number.to_string();
        if text.contains(['.', 'e', 'E']) {
            return true;
        }
        number
            .as_f64()
            .is_some_and(|float| float.is_finite() && format!("{float:.0}") == text)
    }
}

/// Each series' position in the dash domain, from the series names as parsed (a hidden
/// color legend clears them later). The series order itself follows `color.sort`, which
/// the dash domain ignores.
pub(in crate::frontend) fn domain_ranks(
    names: &[String],
    ranks: &std::collections::HashMap<String, usize>,
) -> Vec<usize> {
    names
        .iter()
        .enumerate()
        .map(|(index, name)| ranks.get(name).copied().unwrap_or(index))
        .collect()
}

/// Vega-Lite's point scale over `[1, 4]` (padding 0): evenly spaced, the middle for one
/// value.
fn split_width(rank: usize, count: usize) -> f64 {
    if count <= 1 {
        return (MIN_STROKE_WIDTH + MAX_STROKE_WIDTH) / 2.0;
    }
    MIN_STROKE_WIDTH + (MAX_STROKE_WIDTH - MIN_STROKE_WIDTH) * rank as f64 / (count - 1) as f64
}

/// The number of entries in the split's domain.
fn domain_len(ranks: &std::collections::HashMap<String, usize>) -> usize {
    ranks.values().max().map_or(0, |max| max + 1)
}

/// Dash the parsed lines and draw a stroke legend for a field split. A field split gets
/// the default dash range in the order of the sorted field values.
pub(in crate::frontend) fn apply_line_stroke(
    spec: &mut ChartSpec,
    stroke: Option<&LineStroke>,
    names: &[String],
) {
    let Some(stroke) = stroke else {
        return;
    };
    if let Some(pattern) = &stroke.constant_dash {
        let dash = normalize(pattern);
        for series in &mut spec.series {
            set_dash(series, dash.clone());
        }
    }
    let Some(split) = &stroke.split else {
        return;
    };
    if split.recolor
        && let Some(base) = spec.theme.palette.first().copied()
    {
        for series in &mut spec.series {
            for color in series.fill.iter_mut().chain(series.stroke.iter_mut()) {
                *color = crate::ir::Color { a: color.a, ..base };
            }
        }
    }
    let ranks = domain_ranks(names, &split.ranks);
    let count = domain_len(&split.ranks).max(spec.series.len());
    let mut legend = Vec::with_capacity(spec.series.len());
    for (series, rank) in spec.series.iter_mut().zip(ranks) {
        if split.dash {
            set_dash(
                series,
                normalize(DEFAULT_DASHES[rank % DEFAULT_DASHES.len()]),
            );
        }
        legend.push(LegendStroke {
            dash: series
                .line_style
                .as_ref()
                .map(|style| style.border_dash.clone())
                .unwrap_or_default(),
            width: if split.width {
                split_width(rank, count)
            } else {
                LEGEND_STROKE_WIDTH
            },
        });
    }
    spec.legend_options.legend_strokes = Some(legend);
}

/// Give a `strokeWidth` split its widths. Run after the mark style, whose `strokeWidth`
/// the field wins over.
pub(in crate::frontend) fn apply_line_stroke_width(
    spec: &mut ChartSpec,
    stroke: Option<&LineStroke>,
    names: &[String],
) {
    let Some(split) = stroke
        .and_then(|stroke| stroke.split.as_ref())
        .filter(|split| split.width)
    else {
        return;
    };
    let ranks = domain_ranks(names, &split.ranks);
    let count = domain_len(&split.ranks).max(spec.series.len());
    for (series, rank) in spec.series.iter_mut().zip(ranks) {
        series.stroke_width = split_width(rank, count);
    }
}

/// A line split by color needs a value for every x in each group. Name the stroke channel
/// rather than the synthesized `color` when a split hits that limit.
pub(in crate::frontend) fn line_stroke_parse_error(
    error: String,
    stroke: Option<&LineStroke>,
) -> String {
    let Some(split) = stroke
        .and_then(|stroke| stroke.split.as_ref())
        .filter(|split| split.recolor)
    else {
        return error;
    };
    if error.contains("全カテゴリに値が揃ったデータのみ対応です")
        || error.contains("sparse timestamp/group pair")
    {
        let channel = if split.dash {
            "encoding.strokeDash"
        } else {
            "encoding.strokeWidth"
        };
        format!(
            "{channel} needs a value for every x in each group for now \
             (sparse data is not supported yet)"
        )
    } else {
        error
    }
}

/// Composed views resolve shared scales across leaves, which a synthesized color field
/// would join, so these channels are rejected there for now.
pub(in crate::frontend) fn reject_composed_line_stroke(value: &Value) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(());
    };
    if !takes_stroke_dash(top) {
        return Ok(());
    }
    let encoding = top.get("encoding").and_then(Value::as_object);
    let dash = encoding
        .and_then(|encoding| encoding.get("strokeDash"))
        .is_some_and(|dash| !dash.is_null())
        || top
            .get("mark")
            .and_then(Value::as_object)
            .and_then(|mark| mark.get("strokeDash"))
            .is_some_and(|dash| !dash.is_null());
    if dash {
        return Err(
            "strokeDash on lines is not supported in layered or concatenated views yet".into(),
        );
    }
    let width_field = encoding
        .and_then(|encoding| encoding.get("strokeWidth"))
        .and_then(Value::as_object)
        .and_then(|width| width.get("field"))
        .is_some_and(|field| !field.is_null());
    if width_field {
        return Err(
            "a strokeWidth field on lines is not supported in layered or concatenated views yet"
                .into(),
        );
    }
    Ok(())
}

/// Reject `timeUnit` on `strokeDash` / `strokeWidth` / `shape` before the time-unit rewrite replaces the
/// field with display labels: their domains would rank those lexically instead of
/// chronologically.
pub(in crate::frontend) fn reject_time_unit(value: &Value) -> Result<(), String> {
    for channel in ["strokeDash", "strokeWidth", "shape"] {
        let has_time_unit = value
            .get("encoding")
            .and_then(|encoding| encoding.get(channel))
            .and_then(Value::as_object)
            .is_some_and(|binding| binding.get("timeUnit").is_some_and(|unit| !unit.is_null()));
        if has_time_unit {
            return Err(format!("encoding.{channel}.timeUnit is not supported yet"));
        }
    }
    Ok(())
}
