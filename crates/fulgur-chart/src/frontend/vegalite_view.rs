//! Top-level Vega-Lite view properties shared by every unit mark: `title`, `padding`,
//! `background` and `description`.
//!
//! - `title` is a string, an array of lines, or a title object with `text`, `subtitle`,
//!   `anchor`, `orient`, `color`, `fontSize`, `fontWeight`, `subtitleColor`,
//!   `font`, `fontStyle`, `subtitleFont`, `subtitleFontSize`, `subtitleFontStyle`, `subtitleFontWeight`, `offset` and `subtitlePadding`. It is drawn
//!   with Vega's defaults: a 13px bold black title, a 12px black subtitle, anchored in the
//!   middle of the view, `offset` 4 and `subtitlePadding` 3. Other title properties are
//!   rejected rather than silently ignored.
//! - `padding` (also `config.padding`) is the space around everything drawn, 5 by default:
//!   a number, or an object with `left`, `top`, `right` and `bottom`.
//! - `background` fills the whole canvas.
//! - `description` is accessibility metadata. It is accepted and not drawn.
//!
//! The properties are taken out of the unit spec before the mark is parsed and applied to
//! the parsed chart. Composed views share the title and the padding; the title of a
//! concatenation starts at its left (or bottom) edge by default.

use crate::color::parse_color;
use crate::ir::{
    ChartJsTitle, ChartJsTitleAlign, ChartJsTitlePadding, ChartJsTitlePosition, ChartSpec, Color,
    VegaTitle, ViewFrame, ViewPadding, ViewSide,
};
use serde_json::{Map, Value};

/// Vega `config.title.offset`.
const TITLE_OFFSET: f64 = 4.0;
/// Vega `config.title.subtitlePadding`.
const SUBTITLE_PADDING: f64 = 3.0;
/// Vega `group-title` font size.
const TITLE_FONT_SIZE: f64 = 13.0;
/// Vega `group-subtitle` font size.
const SUBTITLE_FONT_SIZE: f64 = 12.0;
/// Vega's default `padding` around the whole chart.
const VIEW_PADDING: f64 = 5.0;
/// Vega's `black` style color.
const BLACK: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 1.0,
};

/// Title object properties accepted here.
const TITLE_KEYS: &[&str] = &[
    "text",
    "subtitle",
    "anchor",
    "orient",
    "frame",
    "color",
    "font",
    "fontSize",
    "fontStyle",
    "fontWeight",
    "subtitleColor",
    "subtitleFont",
    "subtitleFontSize",
    "subtitleFontStyle",
    "subtitleFontWeight",
    "offset",
    "subtitlePadding",
];

/// View properties removed from a unit spec.
#[derive(Debug, Default)]
pub(super) struct ViewProperties {
    title: Option<VegaTitle>,
    background: Option<Color>,
    padding: Option<ViewPadding>,
}

/// Take `title`, `background` and `description` out of a unit spec.
pub(super) fn take_view_properties(
    value: &mut Value,
    limits: &crate::guard::InputLimits,
) -> Result<ViewProperties, String> {
    let mut view = ViewProperties::default();
    let Some(top) = value.as_object_mut() else {
        return Ok(view);
    };
    if let Some(background) = top.remove("background").filter(|value| !value.is_null()) {
        view.background = Some(
            background
                .as_str()
                .and_then(parse_color)
                .ok_or_else(|| "background must be a valid color".to_string())?,
        );
    }
    view.padding = take_padding(top)?;
    if let Some(description) = top.remove("description")
        && !description.is_null()
        && !description.is_string()
    {
        return Err("description must be a string".to_string());
    }
    if let Some(title) = top.remove("title") {
        view.title = resolve_title(&title, ChartJsTitleAlign::Center, limits)?;
    }
    Ok(view)
}

/// Apply the properties taken by [`take_view_properties`] to the parsed chart.
pub(super) fn apply_view_properties(spec: &mut ChartSpec, view: ViewProperties) {
    if let Some(background) = view.background {
        spec.theme.background = Some(background);
    }
    spec.view_frame = Some(view_frame(view.padding));
    if let Some(title) = view.title {
        spec.title = None;
        spec.chartjs_title = Some(title.title);
        spec.chartjs_subtitle = title.subtitle;
    }
}

/// The image around a view with `padding`, 5 on every side by default.
pub(in crate::frontend) fn view_frame(padding: Option<ViewPadding>) -> ViewFrame {
    ViewFrame {
        padding: padding.unwrap_or(ViewPadding {
            left: VIEW_PADDING,
            top: VIEW_PADDING,
            right: VIEW_PADDING,
            bottom: VIEW_PADDING,
        }),
        width: ViewSide::Pad,
        height: ViewSide::Pad,
    }
}

/// Take `padding` and `config.padding` out of a top-level spec.
pub(in crate::frontend) fn take_padding(
    top: &mut Map<String, Value>,
) -> Result<Option<ViewPadding>, String> {
    let config_padding = take_config_padding(top)
        .map(|padding| resolve_padding(&padding, "config.padding"))
        .transpose()?;
    match top.remove("padding").filter(|value| !value.is_null()) {
        Some(padding) => resolve_padding(&padding, "padding").map(Some),
        None => Ok(config_padding),
    }
}

/// Take `config.padding`, and `config` itself when nothing else is in it.
fn take_config_padding(top: &mut Map<String, Value>) -> Option<Value> {
    let config = top.get_mut("config")?.as_object_mut()?;
    let padding = config.remove("padding")?;
    if config.is_empty() {
        top.remove("config");
    }
    Some(padding).filter(|padding| !padding.is_null())
}

/// Vega-Lite `padding`: one number for every side, or an object whose missing sides are 0.
fn resolve_padding(value: &Value, path: &str) -> Result<ViewPadding, String> {
    let side = |value: Option<&Value>, path: &str| -> Result<f64, String> {
        // Large sides are fine as long as the image stays within its size limit.
        match value {
            None | Some(Value::Null) => Ok(0.0),
            Some(value) => value
                .as_f64()
                .filter(|value| value.is_finite() && *value >= 0.0)
                .ok_or_else(|| format!("{path} must be a number of at least 0")),
        }
    };
    let Some(object) = value.as_object() else {
        let all = side(Some(value), path)?;
        return Ok(ViewPadding {
            left: all,
            top: all,
            right: all,
            bottom: all,
        });
    };
    if let Some(key) = object
        .keys()
        .find(|key| !matches!(key.as_str(), "left" | "top" | "right" | "bottom"))
    {
        return Err(format!(
            "{path}.{} is not supported",
            crate::temporal::bounded_error_fragment(key)
        ));
    }
    let named = |name: &str| side(object.get(name), &format!("{path}.{name}"));
    Ok(ViewPadding {
        left: named("left")?,
        top: named("top")?,
        right: named("right")?,
        bottom: named("bottom")?,
    })
}

/// Parse a `title`; without an `anchor` it is aligned to `default_align`.
pub(in crate::frontend) fn resolve_title(
    value: &Value,
    default_align: ChartJsTitleAlign,
    limits: &crate::guard::InputLimits,
) -> Result<Option<VegaTitle>, String> {
    let object = match value {
        Value::Null => return Ok(None),
        Value::String(_) | Value::Array(_) => None,
        Value::Object(object) => Some(object),
        _ => return Err("title must be a string, an array of strings or an object".to_string()),
    };
    let empty = Map::new();
    let object = object.unwrap_or(&empty);
    if let Some(key) = object
        .keys()
        .find(|key| !TITLE_KEYS.contains(&key.as_str()))
    {
        return Err(format!("title.{key} is not supported"));
    }
    let text = match object.get("text") {
        Some(text) => lines(text, "title.text", limits)?,
        None if object.is_empty() => lines(value, "title", limits)?,
        None => return Err("title.text is required".to_string()),
    };
    let subtitle = match object.get("subtitle") {
        None | Some(Value::Null) => None,
        Some(subtitle) => Some(lines(subtitle, "title.subtitle", limits)?),
    };
    let align = match object.get("anchor") {
        None | Some(Value::Null) => default_align,
        Some(Value::String(anchor)) => match anchor.as_str() {
            "start" => ChartJsTitleAlign::Start,
            "middle" => ChartJsTitleAlign::Center,
            "end" => ChartJsTitleAlign::End,
            _ => return Err("title.anchor must be \"start\", \"middle\" or \"end\"".to_string()),
        },
        Some(_) => return Err("title.anchor must be \"start\", \"middle\" or \"end\"".to_string()),
    };
    // Vega-Lite names the group for the middle of a single view only. Vega takes a title
    // without a frame along the bounds.
    let along_view = match object.get("frame") {
        None | Some(Value::Null) => {
            default_align == ChartJsTitleAlign::Center && align == ChartJsTitleAlign::Center
        }
        Some(Value::String(frame)) if frame == "group" => true,
        Some(Value::String(frame)) if frame == "bounds" => false,
        Some(_) => return Err("title.frame must be \"group\" or \"bounds\"".to_string()),
    };
    let position = match object.get("orient") {
        None | Some(Value::Null) => ChartJsTitlePosition::Top,
        Some(Value::String(orient)) => match orient.as_str() {
            "top" => ChartJsTitlePosition::Top,
            "bottom" => ChartJsTitlePosition::Bottom,
            "left" => ChartJsTitlePosition::Left,
            "right" => ChartJsTitlePosition::Right,
            _ => return Err(orient_error()),
        },
        Some(_) => return Err(orient_error()),
    };
    let offset = non_negative(object.get("offset"), "title.offset")?.unwrap_or(TITLE_OFFSET);
    let subtitle_padding = non_negative(object.get("subtitlePadding"), "title.subtitlePadding")?
        .unwrap_or(SUBTITLE_PADDING);
    let title_font_size =
        font_size(object.get("fontSize"), "title.fontSize")?.unwrap_or(TITLE_FONT_SIZE);
    let subtitle_font_size = font_size(object.get("subtitleFontSize"), "title.subtitleFontSize")?
        .unwrap_or(SUBTITLE_FONT_SIZE);
    let title_color = color(object.get("color"), "title.color")?.unwrap_or(BLACK);
    let subtitle_color =
        color(object.get("subtitleColor"), "title.subtitleColor")?.unwrap_or(BLACK);
    let title_weight =
        font_weight(object.get("fontWeight"), "title.fontWeight")?.unwrap_or("bold".to_string());
    let subtitle_weight =
        font_weight(object.get("subtitleFontWeight"), "title.subtitleFontWeight")?;
    let name = |key: &str| match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) => Ok(Some(name.clone())),
        Some(_) => Err(format!("title.{key} must be a string")),
    };
    let title_face = (name("font")?, name("fontStyle")?);
    let subtitle_face = (name("subtitleFont")?, name("subtitleFontStyle")?);

    // Vega leaves out an empty text, and the subtitle with it, but not an array of empty lines.
    let is_blank = |value: Option<&Value>| value.and_then(Value::as_str) == Some("");
    if text.is_empty() || is_blank(object.get("text").or(Some(value))) {
        return Ok(None);
    }
    let subtitle = subtitle.filter(|_| !is_blank(object.get("subtitle")));

    let has_subtitle = subtitle.is_some();
    let make = |text: Vec<String>,
                font_size: f64,
                color: Color,
                weight: Option<String>,
                (font_family, font_style): (Option<String>, Option<String>),
                padding: ChartJsTitlePadding| ChartJsTitle {
        display: true,
        text,
        align,
        position,
        color,
        font_size,
        font_family,
        font_weight: weight,
        font_style,
        // Vega draws multi-line text `fontSize + 2` apart.
        line_height: font_size + 2.0,
        padding,
        full_size: false,
        along_view,
    };
    // Title boxes are stacked from the canvas edge inwards, and `padding.top` faces the
    // canvas edge on the top, left and right (as in Chart.js). Vega puts the subtitle below
    // the title text, which is towards the plot on the top, left and right, and towards the
    // canvas edge on the bottom.
    let bottom = matches!(position, ChartJsTitlePosition::Bottom);
    let edge_and_plot = |edge: f64, plot: f64| {
        if bottom {
            ChartJsTitlePadding {
                top: plot,
                bottom: edge,
            }
        } else {
            ChartJsTitlePadding {
                top: edge,
                bottom: plot,
            }
        }
    };
    let (title_padding, subtitle_padding) = match (has_subtitle, bottom) {
        (false, _) => (edge_and_plot(VIEW_PADDING, offset), None),
        // Edge, title, subtitle, plot.
        (true, false) => (
            edge_and_plot(VIEW_PADDING, 0.0),
            Some(edge_and_plot(subtitle_padding, offset)),
        ),
        // Plot, title, subtitle, edge.
        (true, true) => (
            edge_and_plot(0.0, offset),
            Some(edge_and_plot(VIEW_PADDING, subtitle_padding)),
        ),
    };
    let title = make(
        text,
        title_font_size,
        title_color,
        Some(title_weight),
        title_face,
        title_padding,
    );
    let subtitle = subtitle.zip(subtitle_padding).map(|(text, padding)| {
        make(
            text,
            subtitle_font_size,
            subtitle_color,
            subtitle_weight,
            subtitle_face,
            padding,
        )
    });
    // The wrapper stacks the title slot first (nearest the edge), so on the bottom the
    // subtitle takes the title slot to sit below the title text.
    let (title, subtitle) = match subtitle {
        Some(subtitle) if bottom => (subtitle, Some(title)),
        subtitle => (title, subtitle),
    };
    Ok(Some(VegaTitle { title, subtitle }))
}

fn orient_error() -> String {
    "title.orient must be \"top\", \"bottom\", \"left\" or \"right\"".to_string()
}

fn lines(
    value: &Value,
    path: &str,
    limits: &crate::guard::InputLimits,
) -> Result<Vec<String>, String> {
    let lines = match value {
        Value::String(text) => vec![text.clone()],
        Value::Array(items) => {
            if items.len() > crate::guard::MAX_CHARTJS_TITLE_LINES {
                return Err(format!("{path} has too many lines"));
            }
            items
                .iter()
                .map(|item| {
                    item.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| format!("{path} must be a string or an array of strings"))
                })
                .collect::<Result<_, _>>()?
        }
        _ => return Err(format!("{path} must be a string or an array of strings")),
    };
    if lines.iter().map(String::len).sum::<usize>() > limits.max_label_bytes {
        return Err(format!("{path} exceeds {} bytes", limits.max_label_bytes));
    }
    Ok(lines)
}

fn non_negative(value: Option<&Value>, path: &str) -> Result<Option<f64>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|value| value.is_finite() && *value >= 0.0 && *value <= 1000.0)
            .map(Some)
            .ok_or_else(|| format!("{path} must be a number from 0 to 1000")),
    }
}

pub(super) fn font_size(value: Option<&Value>, path: &str) -> Result<Option<f64>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|value| value.is_finite() && *value > 0.0 && *value <= 200.0)
            .map(Some)
            .ok_or_else(|| format!("{path} must be a positive number up to 200")),
    }
}

fn color(value: Option<&Value>, path: &str) -> Result<Option<Color>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .and_then(parse_color)
            .map(Some)
            .ok_or_else(|| format!("{path} must be a valid color")),
    }
}

pub(super) fn font_weight(value: Option<&Value>, path: &str) -> Result<Option<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(weight))
            if matches!(weight.as_str(), "normal" | "bold" | "lighter" | "bolder") =>
        {
            Ok(Some(weight.clone()))
        }
        // JSON Schema matches `600.0` against the enum value `600`, so accept any
        // integer-valued number here too.
        Some(Value::Number(weight))
            if weight.as_f64().is_some_and(|weight| {
                (100.0..=900.0).contains(&weight) && weight % 100.0 == 0.0
            }) =>
        {
            let weight = weight.as_f64().expect("checked above") as u32;
            Ok(Some(weight.to_string()))
        }
        Some(_) => Err(format!(
            "{path} must be \"normal\", \"bold\", \"lighter\", \"bolder\" or 100 to 900"
        )),
    }
}
