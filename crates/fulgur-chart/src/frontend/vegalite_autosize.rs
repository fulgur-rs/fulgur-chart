//! Vega-Lite `autosize` of a unit view or a layer (also `config.autosize`): whether `width` / `height`
//! are the size of the view or of the whole image.
//!
//! - `"pad"` (the default) keeps the view's size and grows the image around it.
//! - `"fit"`, `"fit-x"` and `"fit-y"` give the image the size and shrink the view, on both
//!   sides or one. A side sized by a step cannot shrink and keeps padding.
//! - `"none"` gives the image the size without making room for axes, legends and titles.
//! - `contains: "padding"` counts the padding as part of the size; otherwise it is added.
//! - A `"container"` side fits by default, padding included.
//!
//! Concatenations always pad: Vega-Lite does not `"fit"` them, and its other types cut them off.

use super::view_size::{self, ViewDefaults};
use crate::ir::{ChartSpec, ViewSide};
use serde_json::{Map, Value};

/// The smallest view side a given image size leaves.
const MIN_VIEW_SIDE: f64 = 1.0;

/// What one side's `width` / `height` measures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Side {
    #[default]
    Pad,
    Fit,
    Fixed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::frontend) struct Autosize {
    width: Side,
    height: Side,
    contains_padding: bool,
}

/// The `type` of an autosize.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Pad,
    Fit,
    FitX,
    FitY,
    None,
}

impl Kind {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "pad" => Some(Self::Pad),
            "fit" => Some(Self::Fit),
            "fit-x" => Some(Self::FitX),
            "fit-y" => Some(Self::FitY),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// Take `autosize` and `config.autosize` out of a unit spec whose `width` / `height` are
/// still as written.
pub(super) fn take_unit_autosize(
    value: &mut Value,
    defaults: ViewDefaults,
    strict: bool,
) -> Result<Autosize, String> {
    let (width, height) = view_size::axis_sizing(value, &Default::default(), defaults, strict)?;
    let autosize = view_autosize(value, (width.is_stepped(), height.is_stepped()))?;
    remove(value);
    Ok(autosize)
}

/// Remove `autosize` and `config.autosize`, and `config` itself when nothing else is in it.
pub(in crate::frontend) fn remove(value: &mut Value) {
    if let Some(top) = value.as_object_mut() {
        top.remove("autosize");
        let emptied = top
            .get_mut("config")
            .and_then(Value::as_object_mut)
            .is_some_and(|config| config.remove("autosize").is_some() && config.is_empty());
        if emptied {
            top.remove("config");
        }
    }
}

/// The autosize of a view; `stepped` says which sides are sized by a step.
pub(in crate::frontend) fn view_autosize(
    value: &Value,
    stepped: (bool, bool),
) -> Result<Autosize, String> {
    let container = |key: &str| value.get(key).and_then(Value::as_str) == Some("container");
    let mut kind = match (container("width"), container("height")) {
        (true, true) => Kind::Fit,
        (true, false) => Kind::FitX,
        (false, true) => Kind::FitY,
        (false, false) => Kind::Pad,
    };
    let mut contains_padding = kind != Kind::Pad;
    let config = value
        .get("config")
        .and_then(|config| config.get("autosize"));
    for (path, given) in [
        ("config.autosize", config),
        ("autosize", value.get("autosize")),
    ] {
        let (given_kind, given_contains) = read_autosize(given, path)?;
        kind = given_kind.unwrap_or(kind);
        contains_padding = given_contains.unwrap_or(contains_padding);
    }
    // Like Vega-Lite, a side sized by a step leaves only the other side to fit.
    let kind = match (kind, stepped) {
        (Kind::Pad | Kind::None, _) | (_, (false, false)) => kind,
        (Kind::Fit | Kind::FitX | Kind::FitY, (true, true)) => Kind::Pad,
        (Kind::Fit | Kind::FitX | Kind::FitY, (true, false)) => Kind::FitY,
        (Kind::Fit | Kind::FitX | Kind::FitY, (false, true)) => Kind::FitX,
    };
    let (width, height) = match kind {
        Kind::Pad => (Side::Pad, Side::Pad),
        Kind::Fit => (Side::Fit, Side::Fit),
        Kind::FitX => (Side::Fit, Side::Pad),
        Kind::FitY => (Side::Pad, Side::Fit),
        Kind::None => (Side::Fixed, Side::Fixed),
    };
    Ok(Autosize {
        width,
        height,
        contains_padding,
    })
}

/// `(type, whether the padding is contained)` of one `autosize` value.
fn read_autosize<'a>(
    value: Option<&'a Value>,
    path: &str,
) -> Result<(Option<Kind>, Option<bool>), String> {
    let kind = |value: &Value, path: &str| {
        Kind::parse(value).ok_or_else(|| {
            format!("{path} must be \"pad\", \"fit\", \"fit-x\", \"fit-y\" or \"none\"")
        })
    };
    let present = |object: &'a Map<String, Value>, key: &str| {
        object.get(key).filter(|value| !value.is_null())
    };
    match value.filter(|value| !value.is_null()) {
        None => Ok((None, None)),
        Some(Value::Object(object)) => {
            if let Some(key) = object
                .keys()
                .find(|key| !matches!(key.as_str(), "type" | "contains" | "resize"))
            {
                return Err(format!(
                    "{path}.{} is not supported",
                    crate::temporal::bounded_error_fragment(key)
                ));
            }
            if present(object, "resize").is_some_and(|resize| !resize.is_boolean()) {
                return Err(format!("{path}.resize must be a boolean"));
            }
            let contains = match present(object, "contains").map(Value::as_str) {
                None => None,
                Some(Some("padding")) => Some(true),
                Some(Some("content")) => Some(false),
                Some(_) => {
                    return Err(format!(
                        "{path}.contains must be \"content\" or \"padding\""
                    ));
                }
            };
            let kind = present(object, "type")
                .map(|value| kind(value, &format!("{path}.type")))
                .transpose()?;
            Ok((kind, contains))
        }
        Some(value) => Ok((Some(kind(value, path)?), None)),
    }
}

/// Turn the parsed chart's view size into the image size `autosize` asks for.
pub(in crate::frontend) fn apply(spec: &mut ChartSpec, autosize: Autosize) {
    let Some(frame) = spec.view_frame.as_mut() else {
        return;
    };
    let padding = frame.padding;
    let resolve = |side: Side, size: &mut f64, padding: f64| {
        let image = if autosize.contains_padding {
            *size
        } else {
            *size + padding
        };
        match side {
            Side::Pad => ViewSide::Pad,
            Side::Fit => ViewSide::Fit(image),
            Side::Fixed => {
                *size = (image - padding).max(MIN_VIEW_SIDE);
                ViewSide::Fixed(image)
            }
        }
    };
    frame.width = resolve(
        autosize.width,
        &mut spec.width,
        padding.left + padding.right,
    );
    frame.height = resolve(
        autosize.height,
        &mut spec.height,
        padding.top + padding.bottom,
    );
    // The ticks follow the view that is left, not the size it was parsed with.
    crate::layout::vega_view::clear_tick_extents(spec);
}
