//! Vega-Lite `strokeDash` on `line` marks.
//!
//! - A `strokeDash` field splits the data into one line per value, like a color field,
//!   and gives each line a dash pattern from Vega-Lite's default range (`[1, 0]`, `[4, 2]`,
//!   `[2, 1]`, `[1, 1]`, `[1, 2, 4, 2]`, repeated) in the order of the sorted field
//!   values. Without a color field every line keeps the single mark color. The legend
//!   draws each entry as a short dashed stroke, as Vega-Lite does.
//! - A color field on the same field keeps its colors (in `color.sort` order) and merges
//!   both into one legend; `strokeDash.legend` styles it when `color` has no legend.
//! - A constant `{"value": [...]}` channel, or `mark.strokeDash`, dashes every line; the
//!   encoding wins over the mark property.
//!
//! A color field on another field (two legends), `scale` / `sort` on the channel,
//! `color.scale` or two legends with a same-field dash, `detail` with a dash field, and
//! `strokeDash` in layered or concatenated views are rejected for now.

use crate::ir::{ChartSpec, DatasetLineStyle};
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

/// The `strokeDash` of a line spec, removed from it (see [`apply_stroke_dash`]).
#[derive(Debug)]
pub(in crate::frontend) enum StrokeDash {
    /// One pattern for every line.
    Constant(Vec<f64>),
    /// A field split, dashed in sorted value order. `recolor` is set when the field was moved into a synthesized color
    /// split (there was no color field), so the lines go back to the single mark color.
    Field {
        recolor: bool,
        /// Each series label's position in Vega-Lite's ascending dash domain.
        ranks: std::collections::HashMap<String, usize>,
    },
}

fn takes_stroke_dash(top: &Map<String, Value>) -> bool {
    super::read_mark_name(top) == Some("line")
}

/// Take `strokeDash` out of a line spec. A field without a color field becomes a color
/// split; its legend (if any) is returned to be applied as the color legend.
///
/// Run after the color legend and mark style are taken out, so neither sees the
/// synthesized `color` field.
pub(in crate::frontend) fn take_stroke_dash(
    value: &mut Value,
    strict: bool,
) -> Result<(Option<StrokeDash>, Option<Value>), String> {
    let Some(top) = value.as_object_mut() else {
        return Ok((None, None));
    };
    if !takes_stroke_dash(top) {
        return Ok((None, None));
    }
    let mark_dash = match top.get_mut("mark") {
        Some(Value::Object(mark)) => match mark.remove("strokeDash") {
            None | Some(Value::Null) => None,
            Some(raw) => Some(parse_pattern(&raw, "mark.strokeDash")?),
        },
        _ => None,
    };
    let channel = top
        .get_mut("encoding")
        .and_then(Value::as_object_mut)
        .and_then(|encoding| encoding.remove("strokeDash"))
        .filter(|channel| !channel.is_null());
    let Some(channel) = channel else {
        return Ok((mark_dash.map(StrokeDash::Constant), None));
    };
    let Value::Object(mut channel) = channel else {
        return Err("encoding.strokeDash must be an object".into());
    };
    if strict {
        super::check_object(
            &channel,
            &["field", "type", "value", "legend"],
            "encoding.strokeDash",
        )?;
    }
    for key in ["scale", "sort"] {
        if channel.get(key).is_some_and(|value| !value.is_null()) {
            return Err(format!("encoding.strokeDash.{key} is not supported yet"));
        }
    }
    let field = match channel.get("field") {
        None | Some(Value::Null) => None,
        Some(Value::String(field)) => Some(field.clone()),
        Some(_) => return Err("encoding.strokeDash.field must be a string".into()),
    };
    let Some(field) = field else {
        // A constant takes no field options; reject them rather than drop them.
        let has_value = channel.get("value").is_some_and(|value| !value.is_null());
        if has_value && let Some(key) = channel.keys().find(|key| key.as_str() != "value") {
            return Err(format!(
                "encoding.strokeDash.{} needs a field",
                crate::temporal::bounded_error_fragment(key)
            ));
        }
        return match channel.get("value") {
            None | Some(Value::Null) => Err("encoding.strokeDash needs a field or a value".into()),
            Some(raw) => Ok((
                Some(StrokeDash::Constant(parse_pattern(
                    raw,
                    "encoding.strokeDash.value",
                )?)),
                None,
            )),
        };
    };
    if channel.get("value").is_some_and(|value| !value.is_null()) {
        return Err("encoding.strokeDash cannot have both a field and a value".into());
    }
    match channel.get("type") {
        None | Some(Value::Null) => {}
        Some(Value::String(kind)) if DASH_TYPES.contains(&kind.as_str()) => {}
        Some(Value::String(_)) => {
            return Err(
                "encoding.strokeDash.type other than nominal or ordinal is not supported yet"
                    .into(),
            );
        }
        Some(_) => return Err("encoding.strokeDash.type must be a string".into()),
    }
    let legend = channel.remove("legend");
    let ranks = ascending_ranks(top, &field, "strokeDash")?;
    let encoding = top
        .get_mut("encoding")
        .and_then(Value::as_object_mut)
        .ok_or("encoding must be an object")?;
    if encoding
        .get("detail")
        .is_some_and(|detail| !detail.is_null())
    {
        return Err("encoding.strokeDash with encoding.detail is not supported yet".into());
    }
    match super::channel_field(encoding, "color") {
        Some(color_field) if color_field == field => {
            // A color domain (`scale.domain`) can drop or add values the dash domain
            // keeps; `sort` only reorders the series, and dashes follow the sorted values.
            if encoding
                .get("color")
                .and_then(Value::as_object)
                .and_then(|color| color.get("scale"))
                .is_some_and(|scale| !scale.is_null())
            {
                return Err(
                    "encoding.color.scale with a strokeDash on the same field is not supported yet"
                        .into(),
                );
            }
            // The shared legend takes strokeDash.legend (see `adopt_field_legend`).
            Ok((
                Some(StrokeDash::Field {
                    recolor: false,
                    ranks,
                }),
                legend,
            ))
        }
        Some(_) => Err(
            "encoding.strokeDash with a color field on another field is not supported yet".into(),
        ),
        None => {
            let mut color = Map::new();
            color.insert("field".into(), Value::String(field));
            color.insert("type".into(), Value::from("nominal"));
            encoding.insert("color".into(), Value::Object(color));
            Ok((
                Some(StrokeDash::Field {
                    recolor: true,
                    ranks,
                }),
                legend,
            ))
        }
    }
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

/// Dash the parsed lines. A field split gets the default dash range in series order
/// (the sorted field values) and a dashed-stroke legend.
pub(in crate::frontend) fn apply_stroke_dash(
    spec: &mut ChartSpec,
    dash: Option<StrokeDash>,
    names: &[String],
) {
    match dash {
        None => {}
        Some(StrokeDash::Constant(pattern)) => {
            let dash = normalize(&pattern);
            for series in &mut spec.series {
                set_dash(series, dash.clone());
            }
        }
        Some(StrokeDash::Field { recolor, ranks }) => {
            if recolor && let Some(base) = spec.theme.palette.first().copied() {
                for series in &mut spec.series {
                    for color in series.fill.iter_mut().chain(series.stroke.iter_mut()) {
                        *color = crate::ir::Color { a: color.a, ..base };
                    }
                }
            }
            let ranks = domain_ranks(names, &ranks);
            let mut legend = Vec::with_capacity(spec.series.len());
            for (series, rank) in spec.series.iter_mut().zip(ranks) {
                let dash = normalize(DEFAULT_DASHES[rank % DEFAULT_DASHES.len()]);
                legend.push(dash.clone());
                set_dash(series, dash);
            }
            spec.legend_options.stroke_dashes = Some(legend);
        }
    }
}

/// A line split by color needs a value for every x in each group. Name `strokeDash`
/// rather than the synthesized `color` when a split hits that limit.
pub(in crate::frontend) fn stroke_dash_parse_error(error: String, split: bool) -> String {
    if split
        && (error.contains("全カテゴリに値が揃ったデータのみ対応です")
            || error.contains("sparse timestamp/group pair"))
    {
        "encoding.strokeDash needs a value for every x in each group for now \
         (sparse data is not supported yet)"
            .into()
    } else {
        error
    }
}

/// Composed views resolve shared scales across leaves, which a synthesized color field
/// would join, so `strokeDash` is rejected there for now.
pub(in crate::frontend) fn reject_composed_stroke_dash(value: &Value) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(());
    };
    let in_encoding = top
        .get("encoding")
        .and_then(Value::as_object)
        .and_then(|encoding| encoding.get("strokeDash"))
        .is_some_and(|dash| !dash.is_null());
    let on_mark = top
        .get("mark")
        .and_then(Value::as_object)
        .and_then(|mark| mark.get("strokeDash"))
        .is_some_and(|dash| !dash.is_null());
    if takes_stroke_dash(top) && (in_encoding || on_mark) {
        return Err(
            "strokeDash on lines is not supported in layered or concatenated views yet".into(),
        );
    }
    Ok(())
}

/// Reject `timeUnit` on `strokeDash` / `shape` before the time-unit rewrite replaces the
/// field with display labels: their domains would rank those lexically instead of
/// chronologically.
pub(in crate::frontend) fn reject_time_unit(value: &Value) -> Result<(), String> {
    for channel in ["strokeDash", "shape"] {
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
