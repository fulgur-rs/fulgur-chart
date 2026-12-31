//! The rectangle behind a Vega-Lite view: `config.view` and the `view` of a unit or a layer.
//!
//! Vega draws every view as a group with a rectangle of its own: a 1px `#ddd` outline by
//! default when a mark has an `x` or `y` channel, nothing for pies and maps. `fill`,
//! `fillOpacity`, `stroke`, `strokeOpacity`, `strokeWidth`, `strokeDash`,
//! `strokeDashOffset`, `strokeCap`, `strokeJoin`, `strokeMiterLimit`, `cornerRadius` and
//! `opacity` change it, `clip` cuts off everything outside, and `cursor` is accepted and
//! not used.
//!
//! `config.view` is the style named `cell`, which only views with an `x` or `y` channel
//! take, unless `view.style` says otherwise. A layer has the styles of all its marks. The
//! `view` of a layer inside another layer sets nothing but its marks' styles, because the
//! layers share the rectangle of the outermost one.

use crate::color::parse_color;
use crate::ir::{Color, LineCap, LineJoin, VegaViewBox};
use serde_json::{Map, Value};

/// Vega's `lightGray`.
const OUTLINE: Color = Color {
    r: 0xdd,
    g: 0xdd,
    b: 0xdd,
    a: 1.0,
};
/// A right angle is mitered up to this ratio of the miter to the width of the stroke.
const RIGHT_ANGLE_MITER: f64 = std::f64::consts::SQRT_2;
const KEYS: &[&str] = &[
    "clip",
    "cornerRadius",
    "cursor",
    "fill",
    "fillOpacity",
    "opacity",
    "stroke",
    "strokeCap",
    "strokeDash",
    "strokeDashOffset",
    "strokeJoin",
    "strokeMiterLimit",
    "strokeOpacity",
    "strokeWidth",
];

/// The look of `config.view`: the style `cell`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::frontend) struct ViewConfig {
    look: Look,
    strict: bool,
}

/// What a style or a view says about the rectangle. `Some(None)` is an explicit `null`.
#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    fill: Option<Option<Color>>,
    fill_opacity: Option<f64>,
    stroke: Option<Option<Color>>,
    stroke_opacity: Option<f64>,
    stroke_width: Option<f64>,
    dash: Option<Vec<f64>>,
    dash_offset: Option<f64>,
    cap: Option<LineCap>,
    join: Option<LineJoin>,
    miter_limit: Option<f64>,
    corner_radius: Option<f64>,
    opacity: Option<f64>,
    clip: Option<bool>,
}

impl ViewConfig {
    /// Take the look out of `config.view`, and the objects that are empty without it. Other
    /// members stay for the parsers to reject.
    pub(super) fn take(value: &mut Value, strict: bool) -> Result<Self, String> {
        let mut own = Self {
            strict,
            ..Self::default()
        };
        let Some(top) = value.as_object_mut() else {
            return Ok(own);
        };
        let Some(config) = top.get_mut("config").and_then(Value::as_object_mut) else {
            return Ok(own);
        };
        own.look = match config.get_mut("view") {
            None | Some(Value::Null) => return Ok(own),
            Some(Value::Object(view)) => Look::take(view, "config.view")?,
            Some(_) => return Err("config.view must be an object".into()),
        };
        super::view_size::remove_if_empty(config, "view");
        super::view_size::remove_if_empty(top, "config");
        Ok(own)
    }

    /// Take `view` out of a unit view and resolve its rectangle.
    pub(in crate::frontend) fn take_unit(
        &self,
        unit: &mut Value,
    ) -> Result<Option<Box<VegaViewBox>>, String> {
        let styles = unit_styles(unit)?;
        let Some(view) = unit
            .as_object_mut()
            .and_then(|unit| unit.shift_remove("view"))
        else {
            return Ok(self.resolve(&styles, Look::default()));
        };
        Ok(self.resolve(&styles, self.own_look(view)?))
    }

    /// The rectangle of a layer whose marks have these styles.
    pub(in crate::frontend) fn layer(
        &self,
        layer: &Value,
        styles: &[Style],
    ) -> Result<Option<Box<VegaViewBox>>, String> {
        let own = match layer.get("view") {
            Some(view) => self.own_look(view.clone())?,
            None => Look::default(),
        };
        Ok(self.resolve(styles, own))
    }

    /// [`Self::layer`] for a layer whose children are units as they were written.
    pub(super) fn flat_layer(&self, layer: &Value) -> Result<Option<Box<VegaViewBox>>, String> {
        let shared = layer.get("encoding").and_then(Value::as_object);
        let mut styles = Vec::new();
        for unit in layer
            .get("layer")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let mut encoding = shared.cloned().unwrap_or_default();
            if let Some(Value::Object(own)) = unit.get("encoding") {
                encoding.extend(own.clone());
            }
            let mut merged = serde_json::json!({ "encoding": encoding });
            if let Some(view) = unit.get("view") {
                merged["view"] = view.clone();
            }
            merge_styles(&mut styles, unit_styles(&merged)?);
        }
        self.layer(layer, &styles)
    }

    fn own_look(&self, view: Value) -> Result<Look, String> {
        match view {
            Value::Null => Ok(Look::default()),
            Value::Object(mut view) => {
                let look = Look::take(&mut view, "view")?;
                let names = match view.shift_remove("style") {
                    Some(Value::Array(names)) => names,
                    style => style.into_iter().collect(),
                };
                let unknown = names
                    .iter()
                    .filter_map(Value::as_str)
                    .find(|name| known_style(name).is_none());
                if let Some(name) = unknown.filter(|_| self.strict) {
                    return Err(format!(
                        "view.style {name:?} is not supported, only \"cell\" and \"view\""
                    ));
                }
                match view.keys().next() {
                    Some(key) if self.strict => Err(format!("view.{key} is not supported")),
                    _ => Ok(look),
                }
            }
            _ => Err("view must be an object".into()),
        }
    }

    fn resolve(&self, styles: &[Style], own: Look) -> Option<Box<VegaViewBox>> {
        let mut look = Look::default();
        for style in styles {
            match style {
                Style::Cell => {
                    look.set(Look {
                        fill: Some(None),
                        stroke: Some(Some(OUTLINE)),
                        ..Look::default()
                    });
                    look.set(self.look.clone());
                }
                Style::View => look.fill = Some(None),
            }
        }
        look.set(own);
        look.draw()
    }
}

/// The styles for views. Other names set nothing, and strict mode rejects them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::frontend) enum Style {
    Cell,
    View,
}

fn known_style(name: &str) -> Option<Style> {
    match name {
        "cell" => Some(Style::Cell),
        "view" => Some(Style::View),
        _ => None,
    }
}

/// The styles of a unit view: those of `view.style`, or one by its channels.
pub(in crate::frontend) fn unit_styles(unit: &Value) -> Result<Vec<Style>, String> {
    let error = || "view.style must be a string or an array of strings".to_string();
    match unit.get("view").and_then(|view| view.get("style")) {
        Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(name)) => Ok(known_style(name).into_iter().collect()),
        Some(Value::Array(names)) => {
            let mut styles = Vec::new();
            for name in names {
                styles.extend(known_style(name.as_str().ok_or_else(error)?));
            }
            Ok(styles)
        }
        Some(_) => Err(error()),
        None => {
            let has = |channel: &str| {
                unit.get("encoding")
                    .and_then(|encoding| encoding.get(channel))
                    .and_then(Value::as_object)
                    // A place on a map is no position.
                    .is_some_and(|channel| {
                        let field = channel.get("field").and_then(Value::as_str);
                        !channel.is_empty() && !field.is_some_and(super::geo::is_place)
                    })
            };
            Ok(vec![if has("x") || has("y") {
                Style::Cell
            } else {
                Style::View
            }])
        }
    }
}

/// The styles of the marks in a layer, each where it comes first.
pub(in crate::frontend) fn merge_styles(styles: &mut Vec<Style>, more: Vec<Style>) {
    for style in more {
        if !styles.contains(&style) {
            styles.push(style);
        }
    }
}

impl Look {
    fn take(object: &mut Map<String, Value>, scope: &str) -> Result<Self, String> {
        let mut taken = Map::new();
        for key in KEYS {
            if let Some(value) = object.shift_remove(*key) {
                if value.get("expr").is_some() || value.get("signal").is_some() {
                    return Err(format!("{scope}.{key} does not support expressions"));
                }
                taken.insert((*key).to_string(), value);
            }
        }
        let error = |key: &str, what: &str| format!("{scope}.{key} must be {what}");
        let number = |key: &str, least: f64, most: f64, what: &str| match taken.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_f64()
                .filter(|value| (least..=most).contains(value))
                .map(Some)
                .ok_or_else(|| error(key, what)),
        };
        let share = |key| number(key, 0.0, 1.0, "a number from 0 to 1");
        let length = |key| number(key, 0.0, f64::MAX, "a non-negative number");
        let any = |key| number(key, f64::MIN, f64::MAX, "a number");
        let paint = |key: &str| match taken.get(key) {
            None => Ok(None),
            // An empty string draws nothing in Vega either, and takes no room.
            Some(Value::Null) => Ok(Some(None)),
            Some(Value::String(color)) if color.is_empty() => Ok(Some(None)),
            Some(Value::String(color)) if color == "none" => {
                Ok(Some(Some(Color { a: 0.0, ..OUTLINE })))
            }
            Some(value) => value
                .as_str()
                .and_then(parse_color)
                .map(|color| Some(Some(color)))
                .ok_or_else(|| error(key, "a valid color")),
        };
        let name = |key: &str| match taken.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value.as_str().map(Some).ok_or_else(|| error(key, "a name")),
        };
        let cap = match name("strokeCap")? {
            None => None,
            Some("butt") => Some(LineCap::Butt),
            Some("round") => Some(LineCap::Round),
            Some("square") => Some(LineCap::Square),
            Some(_) => return Err(error("strokeCap", "\"butt\", \"round\" or \"square\"")),
        };
        let join = match name("strokeJoin")? {
            None => None,
            Some("miter") => Some(LineJoin::Miter),
            Some("round") => Some(LineJoin::Round),
            Some("bevel") => Some(LineJoin::Bevel),
            Some(_) => return Err(error("strokeJoin", "\"miter\", \"round\" or \"bevel\"")),
        };
        name("cursor")?;
        let clip = match taken.get("clip") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(clip)) => Some(*clip),
            Some(_) => return Err(error("clip", "true or false")),
        };
        Ok(Self {
            fill: paint("fill")?,
            fill_opacity: share("fillOpacity")?,
            stroke: paint("stroke")?,
            stroke_opacity: share("strokeOpacity")?,
            stroke_width: length("strokeWidth")?,
            dash: dash(taken.get("strokeDash"), scope)?,
            dash_offset: any("strokeDashOffset")?,
            cap,
            join,
            miter_limit: length("strokeMiterLimit")?,
            corner_radius: any("cornerRadius")?,
            opacity: share("opacity")?,
            clip,
        })
    }

    /// Put what `over` says over this.
    fn set(&mut self, over: Look) {
        fn set<T>(own: &mut Option<T>, over: Option<T>) {
            if over.is_some() {
                *own = over;
            }
        }
        set(&mut self.fill, over.fill);
        set(&mut self.fill_opacity, over.fill_opacity);
        set(&mut self.stroke, over.stroke);
        set(&mut self.stroke_opacity, over.stroke_opacity);
        set(&mut self.stroke_width, over.stroke_width);
        set(&mut self.dash, over.dash);
        set(&mut self.dash_offset, over.dash_offset);
        set(&mut self.cap, over.cap);
        set(&mut self.join, over.join);
        set(&mut self.miter_limit, over.miter_limit);
        set(&mut self.corner_radius, over.corner_radius);
        set(&mut self.opacity, over.opacity);
        set(&mut self.clip, over.clip);
    }

    /// The rectangle, or `None` when it neither draws nor takes room nor clips.
    fn draw(self) -> Option<Box<VegaViewBox>> {
        let opacity = self.opacity.unwrap_or(1.0);
        let faded = |color: Option<Option<Color>>, own: Option<f64>| {
            color.flatten().map(|color| Color {
                a: color.a * (opacity * own.unwrap_or(1.0)) as f32,
                ..color
            })
        };
        let width = self.stroke_width.unwrap_or(1.0);
        let is_stroked = self.stroke.flatten().is_some();
        let cap = self.cap.unwrap_or_default();
        let bounded = is_stroked && opacity != 0.0 && self.stroke_opacity != Some(0.0);
        // Square caps count diagonally.
        let reach = if cap == LineCap::Square {
            std::f64::consts::SQRT_2
        } else {
            1.0
        };
        let join = self.join.unwrap_or_default();
        let is_cut = self
            .miter_limit
            .is_some_and(|limit| limit < RIGHT_ANGLE_MITER);
        let view_box = VegaViewBox {
            fill: faded(self.fill, self.fill_opacity).filter(|fill| fill.a > 0.0),
            stroke: faded(self.stroke, self.stroke_opacity)
                .filter(|stroke| stroke.a > 0.0 && width > 0.0),
            stroke_width: width,
            dash: self.dash.unwrap_or_default(),
            dash_offset: self.dash_offset.unwrap_or(0.0),
            cap,
            join: if join == LineJoin::Miter && is_cut {
                LineJoin::Bevel
            } else {
                join
            },
            corner_radius: self.corner_radius.unwrap_or(0.0).max(0.0),
            // Thin outlines stand on whole pixels.
            offset: if is_stroked && width > 0.5 && width < 1.5 {
                0.5 - (width - 1.0).abs()
            } else {
                0.0
            },
            reach: if bounded { reach * width / 2.0 } else { 0.0 },
            clip: self.clip == Some(true),
        };
        let is_used = view_box.fill.is_some()
            || view_box.stroke.is_some()
            || view_box.reach > 0.0
            || view_box.clip;
        is_used.then(|| Box::new(view_box))
    }
}

fn dash(value: Option<&Value>, scope: &str) -> Result<Option<Vec<f64>>, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let most = crate::guard::MAX_BORDER_DASH_ELEMENTS;
    let error = || {
        format!("{scope}.strokeDash must be an array of at most {most} finite non-negative numbers")
    };
    let pattern = value
        .as_array()
        .filter(|pattern| pattern.len() <= most)
        .ok_or_else(error)?;
    pattern
        .iter()
        .map(|dash| {
            dash.as_f64()
                .filter(|dash| dash.is_finite() && *dash >= 0.0)
                .ok_or_else(error)
        })
        .collect::<Result<_, _>>()
        .map(Some)
}
