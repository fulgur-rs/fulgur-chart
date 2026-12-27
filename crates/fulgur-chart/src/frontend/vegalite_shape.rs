//! Vega-Lite `shape` on `point` marks.
//!
//! - A `shape` field splits the points into one series per value, like a color field, and
//!   gives each series a symbol from Vega's default `symbol` range (`circle`, `square`,
//!   `triangle-up`, `cross`, `diamond`, `triangle-right`, `triangle-down`, `triangle-left`,
//!   repeated) in the order of the sorted field values. Without a color field every series
//!   keeps the single mark color. The legend draws each entry as its symbol, as Vega-Lite
//!   does.
//! - A color field on the same field keeps its colors (in `color.sort` order) and merges
//!   both into one legend; `shape.legend` styles it when `color` has no legend.
//! - A constant `{"value": "<symbol>"}` channel, or `mark.shape`, sets one of those
//!   symbols for every point; the encoding wins over the mark property.
//!
//! A color field on another field (two legends), `scale` / `sort` / `timeUnit` on the
//! channel, `color.scale` or two legends with a same-field shape, other symbol names or SVG
//! paths, values of different types sharing a label, and `shape` in layered or
//! concatenated views are rejected for now.

use crate::ir::{ChartSpec, DatasetLineStyle, DatasetPointStyle, LegendSymbol};
use serde_json::{Map, Value};

const SHAPE_TYPES: &[&str] = &["nominal", "ordinal"];

/// Vega's default `symbol` range (`vega-parser` config `range.symbol`).
/// From a circle radius sqrt(area / π) to the half side sqrt(area) / 2 of Vega's symbol box.
const SYMBOL_BOX_SCALE: f64 = 0.886_226_925_452_758;

/// Half the side of Vega's symbol box at the default size 30.
const DEFAULT_SYMBOL_HALF_EXTENT: f64 = 2.738_612_787_525_830_6;

const DEFAULT_SYMBOLS: &[DatasetPointStyle] = &[
    DatasetPointStyle::Circle,
    DatasetPointStyle::Rect,
    DatasetPointStyle::VegaTriangleUp,
    DatasetPointStyle::VegaCross,
    DatasetPointStyle::RectRot,
    DatasetPointStyle::VegaTriangleRight,
    DatasetPointStyle::VegaTriangleDown,
    DatasetPointStyle::VegaTriangleLeft,
];

/// The `shape` of a point spec, removed from it (see [`apply_shape`]).
#[derive(Debug)]
pub(in crate::frontend) enum Shape {
    /// One symbol for every point.
    Constant(DatasetPointStyle),
    /// A field split, given symbols in sorted value order. `recolor` is set when the field
    /// was moved into a synthesized color split (there was no color field), so the points
    /// go back to the single mark color.
    Field {
        recolor: bool,
        /// Each series label's position in Vega-Lite's ascending shape domain.
        ranks: std::collections::HashMap<String, usize>,
    },
}

fn takes_shape(top: &Map<String, Value>) -> bool {
    super::read_mark_name(top) == Some("point")
}

fn symbol(raw: &Value, path: &str) -> Result<DatasetPointStyle, String> {
    let Some(name) = raw.as_str() else {
        return Err(format!("{path} must be a string"));
    };
    Ok(match name {
        "circle" => DatasetPointStyle::Circle,
        "square" => DatasetPointStyle::Rect,
        "triangle-up" => DatasetPointStyle::VegaTriangleUp,
        "cross" => DatasetPointStyle::VegaCross,
        "diamond" => DatasetPointStyle::RectRot,
        "triangle-right" => DatasetPointStyle::VegaTriangleRight,
        "triangle-down" => DatasetPointStyle::VegaTriangleDown,
        "triangle-left" => DatasetPointStyle::VegaTriangleLeft,
        other => {
            return Err(format!(
                "{path} {} is not supported yet (use circle, square, cross, diamond or \
                 triangle-up / -down / -left / -right)",
                crate::temporal::bounded_error_fragment(other)
            ));
        }
    })
}

/// Take `shape` out of a point spec. A field without a color field becomes a color split;
/// its legend (if any) is returned to be applied as the color legend.
///
/// Run after the color legend and mark style are taken out, so neither sees the
/// synthesized `color` field.
pub(in crate::frontend) fn take_shape(
    value: &mut Value,
    strict: bool,
) -> Result<(Option<Shape>, Option<Value>), String> {
    let Some(top) = value.as_object_mut() else {
        return Ok((None, None));
    };
    if !takes_shape(top) {
        return Ok((None, None));
    }
    let mark_shape = match top.get_mut("mark") {
        Some(Value::Object(mark)) => match mark.remove("shape") {
            None | Some(Value::Null) => None,
            Some(raw) => Some(symbol(&raw, "mark.shape")?),
        },
        _ => None,
    };
    let channel = top
        .get_mut("encoding")
        .and_then(Value::as_object_mut)
        .and_then(|encoding| encoding.remove("shape"))
        .filter(|channel| !channel.is_null());
    let Some(channel) = channel else {
        return Ok((mark_shape.map(Shape::Constant), None));
    };
    let Value::Object(mut channel) = channel else {
        return Err("encoding.shape must be an object".into());
    };
    if strict {
        super::check_object(
            &channel,
            &["field", "type", "value", "legend"],
            "encoding.shape",
        )?;
    }
    for key in ["scale", "sort"] {
        if channel.get(key).is_some_and(|value| !value.is_null()) {
            return Err(format!("encoding.shape.{key} is not supported yet"));
        }
    }
    let field = match channel.get("field") {
        None | Some(Value::Null) => None,
        Some(Value::String(field)) => Some(field.clone()),
        Some(_) => return Err("encoding.shape.field must be a string".into()),
    };
    let Some(field) = field else {
        // A constant takes no field options; reject them rather than drop them.
        let has_value = channel.get("value").is_some_and(|value| !value.is_null());
        if has_value && let Some(key) = channel.keys().find(|key| key.as_str() != "value") {
            return Err(format!(
                "encoding.shape.{} needs a field",
                crate::temporal::bounded_error_fragment(key)
            ));
        }
        return match channel.get("value") {
            None | Some(Value::Null) => Err("encoding.shape needs a field or a value".into()),
            Some(raw) => Ok((
                Some(Shape::Constant(symbol(raw, "encoding.shape.value")?)),
                None,
            )),
        };
    };
    if channel.get("value").is_some_and(|value| !value.is_null()) {
        return Err("encoding.shape cannot have both a field and a value".into());
    }
    match channel.get("type") {
        None | Some(Value::Null) => {}
        Some(Value::String(kind)) if SHAPE_TYPES.contains(&kind.as_str()) => {}
        Some(Value::String(_)) => {
            return Err(
                "encoding.shape.type other than nominal or ordinal is not supported yet".into(),
            );
        }
        Some(_) => return Err("encoding.shape.type must be a string".into()),
    }
    let legend = channel.remove("legend");
    let ranks = super::stroke_dash::ascending_ranks(top, &field, "shape")?;
    let encoding = top
        .get_mut("encoding")
        .and_then(Value::as_object_mut)
        .ok_or("encoding must be an object")?;
    match super::channel_field(encoding, "color") {
        Some(color_field) if color_field == field => {
            // A color domain (`scale.domain`) can drop or add values the shape domain
            // keeps; `sort` only reorders the series, and symbols follow the sorted values.
            if encoding
                .get("color")
                .and_then(Value::as_object)
                .and_then(|color| color.get("scale"))
                .is_some_and(|scale| !scale.is_null())
            {
                return Err(
                    "encoding.color.scale with a shape on the same field is not supported yet"
                        .into(),
                );
            }
            // The shared legend takes shape.legend (see `merge_field_legend`).
            Ok((
                Some(Shape::Field {
                    recolor: false,
                    ranks,
                }),
                legend,
            ))
        }
        Some(_) => {
            Err("encoding.shape with a color field on another field is not supported yet".into())
        }
        None => {
            let mut color = Map::new();
            color.insert("field".into(), Value::String(field));
            color.insert("type".into(), Value::from("nominal"));
            encoding.insert("color".into(), Value::Object(color));
            Ok((
                Some(Shape::Field {
                    recolor: true,
                    ranks,
                }),
                legend,
            ))
        }
    }
}

fn set_symbol(series: &mut crate::ir::Series, style: DatasetPointStyle) {
    // A size field gives circles the radius of their area. Vega draws every other symbol
    // within a box of side sqrt(area) (a square of side sqrt(area), as the square mark),
    // the default size 30 included.
    if style != DatasetPointStyle::Circle {
        for point in &mut series.points {
            if let Some(r) = &mut point.r {
                *r *= SYMBOL_BOX_SCALE;
            }
        }
        series
            .point_radius
            .get_or_insert(DEFAULT_SYMBOL_HALF_EXTENT);
    }
    series.line_style = Some(Box::new(DatasetLineStyle {
        show_line: false,
        point_style: Some(style),
        border_dash: Vec::new(),
        border_dash_offset: 0.0,
        chartjs: false,
        line_width: None,
        absent_categories: Vec::new(),
        points: Default::default(),
        cap: Default::default(),
        join: Default::default(),
        clip: None,
    }));
}

/// Give the parsed points their symbols. A field split gets the default symbol range in
/// series order (the sorted field values). Returns whether the legend shows symbols
/// (see [`apply_shape_legend`]).
pub(in crate::frontend) fn apply_shape(
    spec: &mut ChartSpec,
    shape: Option<Shape>,
    names: &[String],
) -> bool {
    match shape {
        None => false,
        Some(Shape::Constant(style)) => {
            for series in &mut spec.series {
                set_symbol(series, style);
            }
            // The size legend shows the plotted symbol at the plotted sizes.
            if style != DatasetPointStyle::Circle
                && let Some(guide) = &mut spec.vega_size_legend
                && !guide.square
            {
                for entry in &mut guide.entries {
                    entry.radius *= SYMBOL_BOX_SCALE;
                }
                guide.symbol = Some(style);
            }
            false
        }
        Some(Shape::Field { recolor, ranks }) => {
            if recolor && let Some(base) = spec.theme.palette.first().copied() {
                for series in &mut spec.series {
                    for color in series.fill.iter_mut().chain(series.stroke.iter_mut()) {
                        *color = crate::ir::Color { a: color.a, ..base };
                    }
                }
            }
            let ranks = super::stroke_dash::domain_ranks(names, &ranks);
            for (series, rank) in spec.series.iter_mut().zip(ranks) {
                set_symbol(series, DEFAULT_SYMBOLS[rank % DEFAULT_SYMBOLS.len()]);
            }
            true
        }
    }
}

/// Draw a shape legend's entries as the series symbols. Run after the mark style is
/// applied, so the symbols take the final fill and stroke.
pub(in crate::frontend) fn apply_shape_legend(spec: &mut ChartSpec, symbols: bool) {
    if !symbols {
        return;
    }
    spec.legend_options.point_symbols = Some(
        spec.series
            .iter()
            .map(|series| LegendSymbol {
                style: series
                    .line_style
                    .as_ref()
                    .and_then(|style| style.point_style)
                    .unwrap_or(DatasetPointStyle::Circle),
                fill: series.fill_at(0),
                stroke: series.stroke_at(0),
            })
            .collect(),
    );
}

/// Composed views resolve shared scales across leaves, which a synthesized color field
/// would join, so `shape` is rejected there for now.
pub(in crate::frontend) fn reject_composed_shape(value: &Value) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(());
    };
    let in_encoding = top
        .get("encoding")
        .and_then(Value::as_object)
        .and_then(|encoding| encoding.get("shape"))
        .is_some_and(|shape| !shape.is_null());
    let on_mark = top
        .get("mark")
        .and_then(Value::as_object)
        .and_then(|mark| mark.get("shape"))
        .is_some_and(|shape| !shape.is_null());
    if takes_shape(top) && (in_encoding || on_mark) {
        return Err("shape on points is not supported in layered or concatenated views yet".into());
    }
    Ok(())
}
