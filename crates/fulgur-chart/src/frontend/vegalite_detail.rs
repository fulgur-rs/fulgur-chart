//! Vega-Lite `encoding.detail` on `line`, `area` and `trail` marks.
//!
//! `detail` groups the data like a `color` field (one line, trail or stacked area per
//! value) without changing the color and without a legend, as in Vega-Lite.
//!
//! - The records of a line or trail that share a color become several paths of one series
//!   (`PathPlan` in `vegalite_path.rs`).
//! - The field of an area is turned into a color series split before the mark is parsed, and
//!   every series is then drawn in the single mark color. `detail` together with a `color`
//!   field, and `detail` in layered or concatenated views, are not supported yet there and
//!   are rejected.

use crate::ir::{ChartSpec, LegendPos};
use serde_json::{Map, Value};

const DETAIL_TYPES: &[&str] = &["nominal", "ordinal", "quantitative", "temporal"];

/// A `detail` field turned into a series split (see [`apply_detail`]).
#[derive(Debug)]
pub(in crate::frontend) struct DetailSplit;

fn takes_detail(top: &Map<String, Value>) -> bool {
    super::read_mark_name(top) == Some("area") && !super::is_ranged_area(top)
}

/// Move `encoding.detail` of an area into a `color` series split.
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
        return Err(
            "encoding.detail with a color field is not supported for area marks yet".into(),
        );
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
    fields(encoding.remove("detail").as_ref(), true).map(drop)
}

/// Check a `detail` of one definition or several, and return its fields. Without `strict`,
/// keys that change nothing on a channel that only groups, such as `title`, are let through.
pub(super) fn fields(detail: Option<&Value>, strict: bool) -> Result<Vec<&str>, String> {
    let details = match detail {
        None | Some(Value::Null) => &[],
        Some(Value::Array(details)) => details.as_slice(),
        Some(detail) => std::slice::from_ref(detail),
    };
    details
        .iter()
        .map(|detail| {
            let detail = detail
                .as_object()
                .ok_or("encoding.detail must be an object or an array of objects")?;
            if strict {
                super::check_object(detail, &["field", "type"], "encoding.detail")?;
            }
            let changes = ["aggregate", "bin", "timeUnit"].into_iter().find(|key| {
                let value = detail.get(*key).unwrap_or(&Value::Null);
                !matches!(value, Value::Null | Value::Bool(false))
            });
            if let Some(key) = changes {
                return Err(format!("encoding.detail.{key} is not supported yet"));
            }
            check_type(detail)?;
            detail
                .get("field")
                .and_then(Value::as_str)
                .ok_or_else(|| "encoding.detail.field must be a string".to_string())
        })
        .collect()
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
        return Err(
            "encoding.detail of area marks is not supported in layered or concatenated views yet"
                .into(),
        );
    }
    Ok(())
}
