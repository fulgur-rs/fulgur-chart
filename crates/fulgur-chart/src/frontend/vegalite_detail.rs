//! Vega-Lite `encoding.detail` on `line`, `area` and `trail` marks.
//!
//! `detail` groups the data like a `color` field (one line, trail or stacked area per
//! value) without changing the color and without a legend, as in Vega-Lite. The field is
//! turned into a color series split before the mark is parsed, and every series is then
//! drawn in the single mark color.
//!
//! `detail` together with a `color` field, and `detail` in layered or concatenated views,
//! are not supported yet and are rejected.

use crate::ir::{ChartSpec, LegendPos};
use serde_json::{Map, Value};

const DETAIL_MARKS: &[&str] = &["line", "area", "trail"];
const DETAIL_TYPES: &[&str] = &["nominal", "ordinal", "quantitative", "temporal"];

/// A `detail` field turned into a series split (see [`apply_detail`]).
#[derive(Debug)]
pub(in crate::frontend) struct DetailSplit;

fn takes_detail(top: &Map<String, Value>) -> bool {
    super::read_mark_name(top).is_some_and(|mark| DETAIL_MARKS.contains(&mark))
        && !super::is_ranged_area(top)
}

/// Move `encoding.detail` of a line, area or trail into a `color` series split.
///
/// Run after the color legend and mark style are taken out, so neither sees the
/// synthesized `color` field.
pub(in crate::frontend) fn take_detail(
    value: &mut Value,
    strict: bool,
) -> Result<Option<DetailSplit>, String> {
    let Some(top) = value.as_object_mut() else {
        return Ok(None);
    };
    if !takes_detail(top) {
        return Ok(None);
    }
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return Ok(None);
    };
    // `null` is the same as no detail, as for other optional channels.
    let Some(detail) = encoding.remove("detail").filter(|detail| !detail.is_null()) else {
        return Ok(None);
    };
    let Value::Object(detail) = detail else {
        return Err("encoding.detail must be an object".into());
    };
    if strict {
        super::check_object(&detail, &["field", "type"], "encoding.detail")?;
    }
    let field = match detail.get("field") {
        Some(Value::String(field)) => field.clone(),
        _ => return Err("encoding.detail.field must be a string".into()),
    };
    check_type(&detail)?;
    if super::channel_field(encoding, "color").is_some() {
        return Err("encoding.detail with a color field is not supported yet".into());
    }
    let mut color = Map::new();
    color.insert("field".into(), Value::String(field));
    color.insert("type".into(), Value::from("nominal"));
    encoding.insert("color".into(), Value::Object(color));
    Ok(Some(DetailSplit))
}

fn check_type(detail: &Map<String, Value>) -> Result<(), String> {
    match detail.get("type") {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(kind)) if DETAIL_TYPES.contains(&kind.as_str()) => Ok(()),
        Some(_) => Err(
            "encoding.detail.type must be one of nominal, ordinal, quantitative, temporal".into(),
        ),
    }
}

/// Draw every series of a `detail` split in the single mark color, without a legend.
pub(in crate::frontend) fn apply_detail(spec: &mut ChartSpec, split: Option<DetailSplit>) {
    if split.is_none() {
        return;
    }
    spec.legend = LegendPos::None;
    spec.legend_title = None;
    let Some(base) = spec.theme.palette.first().copied() else {
        return;
    };
    for series in &mut spec.series {
        for color in series.fill.iter_mut().chain(series.stroke.iter_mut()) {
            *color = crate::ir::Color { a: color.a, ..base };
        }
    }
}

/// Check and remove the `detail` of a mark that draws each record by itself. It has divided the
/// records of aggregates and stacks by now, and has no look of its own.
pub(super) fn forget_detail(top: &mut Map<String, Value>) -> Result<(), String> {
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    let details = match encoding.remove("detail") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(details)) => details,
        Some(detail) => vec![detail],
    };
    for detail in &details {
        let detail = detail
            .as_object()
            .ok_or("encoding.detail must be an object or an array of objects")?;
        super::check_object(detail, &["field", "type"], "encoding.detail")?;
        if !detail.get("field").is_some_and(Value::is_string) {
            return Err("encoding.detail.field must be a string".into());
        }
        check_type(detail)?;
    }
    Ok(())
}

/// Composed views resolve shared color scales across leaves, which a synthesized color
/// field would join, so `detail` is rejected there for now.
pub(in crate::frontend) fn reject_composed_detail(value: &Value) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(());
    };
    if takes_detail(top)
        && top
            .get("encoding")
            .and_then(Value::as_object)
            .and_then(|encoding| encoding.get("detail"))
            .is_some_and(|detail| !detail.is_null())
    {
        return Err("encoding.detail is not supported in layered or concatenated views yet".into());
    }
    Ok(())
}
