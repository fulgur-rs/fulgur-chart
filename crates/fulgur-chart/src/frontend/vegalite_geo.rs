//! Marks on maps: `longitude`, `latitude`, `longitude2` and `latitude2`.
//!
//! Vega-Lite gives a view with one of these channels a projection, as it does a geoshape. It
//! fits the projection to the data, and views of the same size whose projections say the same
//! share one that is fitted to the data of all. The marks are then drawn at the pixels where
//! the projection puts their places.
//!
//! [`place_marks`] does the same before the marks are read: it writes the pixels into the data
//! and turns the channels into `x` and `y` without a scale. The size of the view is not final
//! here, so the views also get a [`VegaMapView`] that says how the map follows it.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::guard::InputLimits;
use crate::ir::{VegaMapPlace, VegaMapView};

#[cfg(feature = "geo")]
use crate::ir::{GeoFeature, GeoGeometry, GeoProjection};

/// Starts the names of the columns that hold pixels of a map.
const PLACE_PREFIX: &str = "\u{3}place:";

/// The member of a `projection` that holds the [`VegaMapView`] of its map.
pub(super) const VIEW_KEY: &str = "\u{0}view";

const MAX_DEPTH: usize = 64;

/// The most bytes the new columns may take, as an estimate.
const MAX_COLUMN_BYTES: usize = 128 * 1024 * 1024;

/// The keys of views that Vega-Lite does not hand its encoding and projection down to.
const CONCATS: [&str; 4] = ["hconcat", "vconcat", "concat", "spec"];

/// The channels of a place, and the ones that its pixels go to.
const PAIRS: [[&str; 4]; 2] = [
    ["longitude", "latitude", "x", "y"],
    ["longitude2", "latitude2", "x2", "y2"],
];

/// The marks that can stand on a map.
const MARKS: [&str; 10] = [
    "circle", "geoshape", "image", "line", "point", "rule", "square", "text", "tick", "trail",
];

/// The properties by which Vega-Lite tells whether two projections are the same.
const SHARED_PROPERTIES: [&str; 17] = [
    "type",
    "clipAngle",
    "clipExtent",
    "center",
    "rotate",
    "precision",
    "reflectX",
    "reflectY",
    "coefficient",
    "distance",
    "fraction",
    "lobes",
    "parallel",
    "radius",
    "ratio",
    "spacing",
    "tilt",
];

const PROJECTION_KEYS: [&str; 12] = [
    "type",
    "center",
    "rotate",
    "clipAngle",
    "clipExtent",
    "parallels",
    "pointRadius",
    "precision",
    "scale",
    "translate",
    "reflectX",
    "reflectY",
];

/// What a channel of a place can have. The title would name an axis or a tooltip.
/// The last three have an error of their own.
const PLACE_KEYS: [&str; 8] = [
    "field",
    "datum",
    "value",
    "type",
    "title",
    "aggregate",
    "bin",
    "timeUnit",
];

/// Whether `field` holds pixels of a map.
pub(super) fn is_place(field: &str) -> bool {
    field.starts_with(PLACE_PREFIX)
}

/// Whether the marks of a view stand at places on a map.
pub(super) fn has_places(view: &Value) -> bool {
    let encoding = view.get("encoding");
    ["x", "y"].iter().any(|channel| {
        let definition = encoding.and_then(|encoding| encoding.get(*channel));
        let field = definition.and_then(|definition| definition.get("field")?.as_str());
        field.is_some_and(is_place)
    })
}

/// How the map of a view follows the size of the view, if other marks share it.
pub(super) fn map_view(projection: Option<&Value>) -> Option<VegaMapView> {
    let view = projection?.get(VIEW_KEY)?;
    let pair = |key: &str| {
        let pair = view.get(key)?;
        Some([pair.get(0)?.as_f64()?, pair.get(1)?.as_f64()?])
    };
    let place = match pair("content") {
        Some(content) => VegaMapPlace::Fitted(content),
        None if view.get("fixed").is_some() => VegaMapPlace::Fixed,
        None => {
            let centered = |side: usize| view.get("centered")?.get(side)?.as_bool();
            VegaMapPlace::Centered([0, 1].map(|side| centered(side).unwrap_or(true)))
        }
    };
    Some(VegaMapView {
        size: pair("size")?,
        place,
    })
}

/// Take the [`VegaMapView`] of a view without geoshapes, which has no other use for its
/// `projection`.
pub(super) fn take_map_view(view: &mut Map<String, Value>) -> Option<VegaMapView> {
    let map = map_view(view.get("projection"))?;
    view.remove("projection");
    Some(map)
}

/// Where a longitude or a latitude comes from.
#[derive(Clone, Debug, PartialEq)]
enum Coordinate {
    Field(Vec<String>),
    Constant(Value),
}

/// A view on a map.
struct Unit {
    /// JSON pointers to the view and to the data it reads.
    path: String,
    data: Option<String>,
    is_shape: bool,
    is_path: bool,
    /// The places of the marks, and the second ones of a rule.
    pairs: [Option<[Coordinate; 2]>; 2],
    /// The channels that say something else about `x` and `y`.
    taken: Vec<&'static str>,
    has_order: bool,
    shape_field: Option<String>,
}

/// A projection, and the views that it is for.
struct Projection {
    properties: Map<String, Value>,
    /// Those of the spec, without the ones in `config`.
    is_fitted: bool,
    size: [f64; 2],
    units: Vec<usize>,
    /// The data of the view is divided for a facet.
    in_facet: bool,
    /// It belongs to a view around the ones with marks.
    is_merged: bool,
}

/// What a layer hands down to its views.
#[derive(Clone, Default)]
struct Inherited {
    encoding: Map<String, Value>,
    projection: Map<String, Value>,
    data: Option<String>,
    size: [Option<f64>; 2],
    in_facet: bool,
}

/// What a view and the views in it need.
#[derive(Default)]
struct Found {
    projection: Option<Projection>,
    /// The size of the view that its projections can name.
    size: [Option<f64>; 2],
}

struct Maps {
    config: Map<String, Value>,
    default_size: [f64; 2],
    units: Vec<Unit>,
    /// The projections that nothing else shares.
    done: Vec<Projection>,
}

/// Turn the places of all marks into pixels.
pub(super) fn place_marks(
    spec: &mut Value,
    strict: bool,
    limits: &InputLimits,
) -> Result<(), String> {
    if !has_map(spec, 0) {
        return Ok(());
    }
    if strict {
        let config = spec
            .get("config")
            .and_then(|config| config.get("projection"));
        reject_unknown_keys(config, "config.projection", &PROJECTION_KEYS)?;
        reject_unread_keys(spec, 0)?;
    }
    let mut maps = Maps {
        config: take_config(spec)?,
        default_size: default_size(spec),
        units: Vec::new(),
        done: Vec::new(),
    };
    let found = maps.visit(spec, "", &Inherited::default(), 0)?;
    maps.done.extend(found.projection);
    // Vega-Lite centers projections by the `width` and the `height` of the whole chart, which
    // are zero where its views differ in size or stand side by side.
    let centered = found.size.map(|size| size.is_some());
    clean(spec, 0);

    let mut columns = Columns {
        names: BTreeMap::new(),
        budget: MAX_COLUMN_BYTES,
    };
    for projection in &mut maps.done {
        if !projection.is_fitted {
            // What is far outside of the view would make the image huge.
            for unit in projection.units.iter().map(|index| &maps.units[*index]) {
                let view = spec.pointer_mut(&unit.path);
                if let Some(mark) = view.and_then(|view| view.get_mut("mark")) {
                    super::scale_binding::clip(mark);
                }
            }
        }
        if projection.is_merged {
            // Vega-Lite loses its own default for these, and Vega has another one.
            let kind = projection.properties.entry("type");
            kind.or_insert_with(|| "mercator".into());
        }
        write_projection(
            spec,
            projection,
            &maps.units,
            centered,
            &mut columns,
            limits,
        )?;
    }
    Ok(())
}

fn reject_unknown_keys(value: Option<&Value>, path: &str, known: &[&str]) -> Result<(), String> {
    let mut keys = value.and_then(Value::as_object).into_iter().flatten();
    match keys.find(|(key, _)| !known.contains(&key.as_str())) {
        Some((key, _)) => Err(format!("unknown key: {path}.{key}")),
        None => Ok(()),
    }
}

/// The error of strict mode for keys of places and projections that nothing reads.
fn reject_unread_keys(view: &Value, depth: usize) -> Result<(), String> {
    let Some(view) = view.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return Ok(());
    };
    reject_unknown_keys(view.get("projection"), "projection", &PROJECTION_KEYS)?;
    let channel = |name: &str| view.get("encoding").and_then(|encoding| encoding.get(name));
    for name in PAIRS.iter().flat_map(|pair| &pair[..2]) {
        reject_unknown_keys(channel(name), &format!("encoding.{name}"), &PLACE_KEYS)?;
    }
    views(view).try_for_each(|(_, view)| reject_unread_keys(view, depth + 1))
}

fn views(view: &Map<String, Value>) -> impl Iterator<Item = (&'static str, &Value)> {
    std::iter::once("layer")
        .chain(CONCATS)
        .filter_map(|key| Some((key, view.get(key)?)))
        .flat_map(|(key, views)| {
            let many = views.as_array().into_iter().flatten();
            many.chain(views.as_object().map(|_| views))
                .map(move |view| (key, view))
        })
}

fn has_map(view: &Value, depth: usize) -> bool {
    let Some(view) = view.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return false;
    };
    let has_place = view.get("encoding").is_some_and(|encoding| {
        let mut channels = PAIRS.iter().flat_map(|pair| &pair[..2]);
        channels.any(|channel| encoding.get(*channel).is_some_and(|value| !value.is_null()))
    });
    has_place
        || super::read_mark_name(view) == Some("geoshape")
        || views(view).any(|(_, view)| has_map(view, depth + 1))
}

/// Remove the defaults of projections from the `config`.
fn take_config(spec: &mut Value) -> Result<Map<String, Value>, String> {
    let Some(top) = spec.as_object_mut() else {
        return Ok(Map::new());
    };
    let config = top.get_mut("config").and_then(Value::as_object_mut);
    let taken = config.and_then(|config| config.remove("projection"));
    super::view_size::remove_if_empty(top, "config");
    match taken {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(projection)) => Ok(projection),
        Some(_) => Err("config.projection must be an object".into()),
    }
}

/// The size of a view without one of its own.
fn default_size(spec: &Value) -> [f64; 2] {
    let view = spec.get("config").and_then(|config| config.get("view"));
    ["continuousWidth", "continuousHeight"].map(|key| {
        let size = view.and_then(|view| view.get(key)).and_then(Value::as_f64);
        size.filter(|size| *size > 0.0 && size.is_finite())
            .unwrap_or(300.0)
    })
}

/// The entries of an object without the ones that say nothing.
fn members(value: Option<&Value>) -> Map<String, Value> {
    let entries = value.and_then(Value::as_object).into_iter().flatten();
    entries
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

impl Inherited {
    /// What the views in `view` get, or the view itself if it has none.
    fn within(&self, view: &Map<String, Value>, path: &str) -> Result<Self, String> {
        let mut inherited = self.clone();
        if let Some(projection) = view.get("projection").filter(|value| !value.is_null()) {
            if !projection.is_object() {
                return Err("projection must be an object".into());
            }
            // It replaces the one of the layers around it.
            inherited.projection = members(Some(projection));
        }
        let encoding = view.get("encoding").and_then(Value::as_object);
        for (channel, own) in encoding.into_iter().flatten() {
            let is_field = own.get("field").or_else(|| own.get("datum")).is_some();
            match (inherited.encoding.get_mut(channel), own) {
                (_, Value::Null) => {
                    inherited.encoding.remove(channel);
                }
                (Some(Value::Object(outer)), Value::Object(own)) if is_field => {
                    outer.extend(own.clone());
                }
                _ => {
                    inherited.encoding.insert(channel.clone(), own.clone());
                }
            }
        }
        if view.get("data").is_some_and(|data| !data.is_null()) {
            inherited.data = Some(format!("{path}/data"));
        }
        for (size, key) in inherited.size.iter_mut().zip(["width", "height"]) {
            *size = own_size(view, key).or(*size);
        }
        inherited.in_facet |= view.contains_key("facet");
        Ok(inherited)
    }
}

fn own_size(view: &Map<String, Value>, key: &str) -> Option<f64> {
    let size = view.get(key).and_then(Value::as_f64)?;
    (size > 0.0 && size.is_finite()).then_some(size)
}

/// The size that the first of the `layers` with one gives all of them.
fn size_of_layers(view: &Map<String, Value>, key: &str, depth: usize) -> Option<f64> {
    if depth > MAX_DEPTH {
        return None;
    }
    let layers = view.get("layer").and_then(Value::as_array)?;
    let mut layers = layers.iter().filter_map(Value::as_object);
    layers.find_map(|layer| own_size(layer, key).or_else(|| size_of_layers(layer, key, depth + 1)))
}

impl Maps {
    fn visit(
        &mut self,
        view: &Value,
        path: &str,
        inherited: &Inherited,
        depth: usize,
    ) -> Result<Found, String> {
        let Some(view) = view.as_object().filter(|_| depth <= MAX_DEPTH) else {
            return Ok(Found::default());
        };
        let mut around = inherited.within(view, path)?;
        if let Some(mark) = super::read_mark_name(view) {
            return self.visit_unit(view, mark, path, around);
        }
        for (index, key) in ["width", "height"].into_iter().enumerate() {
            around.size[index] = around.size[index].or_else(|| size_of_layers(view, key, 0));
        }
        let is_layer = view.contains_key("layer");
        if !is_layer {
            // The views of a concat have only the data in common.
            around = Inherited {
                data: around.data,
                in_facet: around.in_facet,
                ..Default::default()
            };
        }
        let mut found = Vec::new();
        for key in std::iter::once("layer").chain(CONCATS) {
            match view.get(key) {
                Some(Value::Array(views)) => {
                    for (index, view) in views.iter().enumerate() {
                        let path = format!("{path}/{key}/{index}");
                        found.push(self.visit(view, &path, &around, depth + 1)?);
                    }
                }
                Some(view @ Value::Object(_)) => {
                    found.push(self.visit(view, &format!("{path}/{key}"), &around, depth + 1)?);
                }
                _ => {}
            }
        }
        // Vega-Lite compares sizes by their names, which a side has in common only if it is as
        // long in all of the views.
        let has_one_size = is_layer
            || found
                .iter()
                .all(|other| other.size.iter().all(Option::is_some) && other.size == found[0].size);
        let size = if is_layer {
            [0, 1].map(|side| around.size[side].or(Some(self.default_size[side])))
        } else {
            // Views in one row have the height of the row, and those in one column its width.
            let columns = view.get("columns").and_then(Value::as_u64);
            let is_column = view.contains_key("vconcat") || columns == Some(1);
            let is_row = !is_column && columns.is_none();
            let is_divided = view.contains_key("facet");
            [is_column, is_row]
                .into_iter()
                .enumerate()
                .map(|(side, is_shared)| {
                    let first = found.first().and_then(|first| first.size[side]);
                    let is_same = found.iter().all(|other| other.size[side] == first);
                    first.filter(|_| is_shared && is_same && !is_divided)
                })
                .collect::<Vec<_>>()
                .try_into()
                .unwrap_or_default()
        };
        let children = found.into_iter().filter_map(|found| found.projection);
        Ok(Found {
            projection: self.merge(children.collect(), has_one_size),
            size,
        })
    }

    /// One projection for all views, or none if they do not agree.
    fn merge(&mut self, children: Vec<Projection>, has_one_size: bool) -> Option<Projection> {
        // Which one gives the properties, as Vega-Lite goes through them.
        let mut chosen = 0;
        for (index, child) in children.iter().enumerate().skip(1) {
            let first = &children[chosen];
            if first.is_fitted != child.is_fitted || first.is_fitted && !has_one_size {
                self.done.extend(children);
                return None;
            }
            let (first, second) = (&first.properties, &child.properties);
            let is_same = SHARED_PROPERTIES
                .iter()
                .all(|key| first.get(*key) == second.get(*key));
            if is_same || second.is_empty() {
                continue;
            }
            if !first.is_empty() {
                self.done.extend(children);
                return None;
            }
            chosen = index;
        }
        let units = children.iter().flat_map(|child| child.units.clone());
        let units = units.collect();
        let in_facet = children.iter().any(|child| child.in_facet);
        let merged = children.into_iter().nth(chosen)?;
        Some(Projection {
            units,
            in_facet,
            is_merged: true,
            ..merged
        })
    }

    fn visit_unit(
        &mut self,
        view: &Map<String, Value>,
        mark: &str,
        path: &str,
        inherited: Inherited,
    ) -> Result<Found, String> {
        let encoding = &inherited.encoding;
        let is_shape = mark == "geoshape";
        let mut pairs = [None, None];
        for (pair, channels) in pairs.iter_mut().zip(PAIRS) {
            let [longitude, latitude] = [channels[0], channels[1]];
            *pair = match (
                coordinate(encoding, longitude)?,
                coordinate(encoding, latitude)?,
            ) {
                (Some(longitude), Some(latitude)) => Some([longitude, latitude]),
                (None, None) => None,
                _ => {
                    return Err(format!(
                        "encoding.{longitude} and encoding.{latitude} are only supported together"
                    ));
                }
            };
        }
        let has_place = pairs.iter().any(Option::is_some);
        if !is_shape && !has_place {
            return Ok(Found {
                projection: None,
                size: inherited.size,
            });
        }
        if !MARKS.contains(&mark) {
            return Err(format!(
                "encoding.longitude and encoding.latitude are not supported on {mark} marks"
            ));
        }
        if !is_shape && pairs[1].is_some() && mark != "rule" {
            return Err(format!(
                "encoding.longitude2 and encoding.latitude2 are not supported on {mark} marks"
            ));
        }
        let shape_field = match encoding.get("shape").filter(|_| is_shape) {
            Some(shape) => Some(super::parse_geoshape_field_channel(shape)?),
            None => None,
        };
        let size = [0, 1].map(|side| inherited.size[side].unwrap_or(self.default_size[side]));
        let taken = PAIRS.iter().flat_map(|pair| &pair[2..]).copied();
        self.units.push(Unit {
            path: path.to_owned(),
            data: inherited.data,
            is_shape,
            is_path: matches!(mark, "line" | "trail"),
            pairs,
            taken: taken
                .filter(|channel| encoding.contains_key(*channel))
                .collect(),
            has_order: view
                .get("encoding")
                .and_then(|own| own.get("order"))
                .or_else(|| encoding.get("order"))
                .is_some_and(|order| !order.is_null()),
            shape_field,
        });
        let is_fitted = ["scale", "translate"]
            .iter()
            .all(|key| !inherited.projection.contains_key(*key));
        let mut properties = self.config.clone();
        if is_fitted {
            // Those of the spec alone keep a map from being fitted.
            properties.retain(|key, _| !matches!(key.as_str(), "scale" | "translate"));
        }
        properties.extend(inherited.projection);
        Ok(Found {
            projection: Some(Projection {
                properties,
                is_fitted,
                size,
                units: vec![self.units.len() - 1],
                in_facet: inherited.in_facet,
                is_merged: mark == "line" && has_points(view),
            }),
            size: size.map(Some),
        })
    }
}

/// Whether Vega-Lite makes layers of a line and its points.
fn has_points(view: &Map<String, Value>) -> bool {
    let points = view.get("mark").and_then(|mark| mark.get("point"));
    points.is_some_and(|points| !matches!(points, Value::Null | Value::Bool(false)))
}

/// What a channel gives for the longitude or the latitude.
fn coordinate(encoding: &Map<String, Value>, channel: &str) -> Result<Option<Coordinate>, String> {
    let Some(definition) = encoding.get(channel) else {
        return Ok(None);
    };
    let Some(definition) = definition.as_object() else {
        return Err(format!("encoding.{channel} must be an object"));
    };
    let given = |key: &str| definition.get(key).filter(|value| !value.is_null());
    for key in ["aggregate", "bin", "timeUnit"] {
        if given(key).is_some_and(|value| *value != false) {
            return Err(format!("encoding.{channel}.{key} is not supported"));
        }
    }
    if let Some(field) = given("field") {
        let Some(field) = field.as_str() else {
            return Err(format!("encoding.{channel}.field must be a string"));
        };
        let path = super::transform::split_access_path(field)?;
        return Ok(Some(Coordinate::Field(path)));
    }
    match given("datum").or_else(|| given("value")) {
        Some(value) if value.is_number() || value.is_string() => {
            Ok(Some(Coordinate::Constant(value.clone())))
        }
        Some(_) => Err(format!("encoding.{channel} must be a number")),
        None => Err(format!("encoding.{channel} needs a field or a datum")),
    }
}

/// Remove everything about projections and places, which [`write_projection`] puts back in
/// another form.
fn clean(view: &mut Value, depth: usize) {
    let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    view.remove("projection");
    if let Some(encoding) = view.get_mut("encoding").and_then(Value::as_object_mut) {
        for channel in PAIRS.iter().flat_map(|pair| &pair[..2]) {
            encoding.remove(*channel);
        }
    }
    for key in std::iter::once("layer").chain(CONCATS) {
        match view.get_mut(key) {
            Some(Value::Array(views)) => views.iter_mut().for_each(|view| clean(view, depth + 1)),
            Some(view) => clean(view, depth + 1),
            None => {}
        }
    }
}

struct Columns {
    /// How many columns the data at each pointer has.
    names: BTreeMap<String, usize>,
    budget: usize,
}

#[cfg(not(feature = "geo"))]
fn write_projection(
    spec: &mut Value,
    projection: &Projection,
    units: &[Unit],
    _: [bool; 2],
    _: &mut Columns,
    _: &InputLimits,
) -> Result<(), String> {
    for unit in projection.units.iter().map(|index| &units[*index]) {
        if !unit.is_shape {
            return Err(crate::geoshape::GEO_FEATURE_DISABLED.into());
        }
        set_projection(spec, unit, projection.properties.clone());
    }
    Ok(())
}

fn set_projection(spec: &mut Value, unit: &Unit, projection: Map<String, Value>) {
    if !projection.is_empty()
        && let Some(view) = spec.pointer_mut(&unit.path).and_then(Value::as_object_mut)
    {
        view.insert("projection".into(), projection.into());
    }
}

/// Fit a projection to the data of its views, and place their marks by it.
#[cfg(feature = "geo")]
fn write_projection(
    spec: &mut Value,
    projection: &Projection,
    units: &[Unit],
    centered: [bool; 2],
    columns: &mut Columns,
    limits: &InputLimits,
) -> Result<(), String> {
    let Projection { properties, .. } = projection;
    let members = || projection.units.iter().map(|index| &units[*index]);
    let is_alone = projection.units.len() == 1 && !projection.in_facet;
    if is_alone
        && members().all(|unit| unit.is_shape)
        && (projection.is_fitted || centered == [true; 2])
    {
        // The layout finds the place of the map of one geoshape itself.
        members().for_each(|unit| set_projection(spec, unit, properties.clone()));
        return Ok(());
    }
    let map = super::parse_geoshape_projection(Some(&properties.clone().into()))?;
    let mut features = Vec::new();
    if projection.is_fitted {
        for unit in members() {
            read_features(spec, unit, &mut features, limits)?;
        }
    }
    let max_primitives = limits.max_geo_primitives;
    let mut fit = crate::geoshape::fit_projection(features, &map, projection.size, max_primitives)?;
    if fit.content.is_none() && map.translate.is_none() {
        for side in [0, 1].into_iter().filter(|side| !centered[*side]) {
            fit.translate[side] = 0.0;
        }
    }

    let mut view = json!({"size": projection.size});
    if let Some(content) = fit.content {
        view["content"] = json!(content);
    } else if map.translate.is_some() {
        view["fixed"] = true.into();
    } else {
        view["centered"] = json!(centered);
    }
    let mut placed = properties.clone();
    placed.insert("scale".into(), json!(fit.scale));
    placed.insert("translate".into(), json!(fit.translate));
    placed.insert(VIEW_KEY.into(), view.clone());
    for unit in members() {
        if unit.is_shape && fit.scale.is_nan() {
            // Its layout finds a place even for a single point.
            set_projection(spec, unit, properties.clone());
        } else if unit.is_shape {
            set_projection(spec, unit, placed.clone());
        } else {
            let only_view = Map::from_iter([(VIEW_KEY.to_owned(), view.clone())]);
            set_projection(spec, unit, only_view);
            write_places(spec, unit, &map, &fit, columns)?;
        }
    }
    Ok(())
}

/// The records that a view on a map reads.
#[cfg(feature = "geo")]
fn records_of<'a>(spec: &'a Value, unit: &Unit) -> Result<&'a [Value], String> {
    let data = unit.data.as_deref().and_then(|path| spec.pointer(path));
    data.and_then(|data| data.get("values"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| {
            "encoding.longitude and encoding.latitude need an array of records in data.values"
                .into()
        })
}

/// Add what the map has to show for a view.
#[cfg(feature = "geo")]
fn read_features(
    spec: &Value,
    unit: &Unit,
    features: &mut Vec<GeoFeature>,
    limits: &InputLimits,
) -> Result<(), String> {
    let mut push = |geometry| {
        features.push(GeoFeature {
            geometry,
            fill: None,
        });
    };
    let mut has_places = false;
    for [longitude, latitude] in unit.pairs.iter().flatten() {
        has_places = true;
        let points = records_of(spec, unit)?.iter().filter_map(|record| {
            let coordinate = |coordinate: &Coordinate| {
                let value = value_of(record, coordinate).filter(|value| !value.is_null())?;
                let value = to_number(Some(value));
                value.is_finite().then_some(value)
            };
            Some([coordinate(longitude)?, coordinate(latitude)?])
        });
        push(Some(GeoGeometry::MultiPoint(points.collect())));
    }
    if !unit.is_shape || has_places && unit.shape_field.is_none() {
        return Ok(());
    }
    let data = unit.data.as_deref().and_then(|path| spec.pointer(path));
    let Some(values) = data.and_then(|data| data.get("values")) else {
        // The parser of the mark says what is wrong with the data.
        return Ok(());
    };
    let values = super::geoshape_format_values(data.and_then(|data| data.get("format")), values)?;
    for feature in crate::geoshape::parse_geojson(values, unit.shape_field.as_deref(), limits)? {
        push(feature.geometry);
    }
    Ok(())
}

#[cfg(feature = "geo")]
fn value_of<'a>(record: &'a Value, coordinate: &'a Coordinate) -> Option<&'a Value> {
    match coordinate {
        Coordinate::Field(path) => super::bin::value_at_path(record, path),
        Coordinate::Constant(value) => Some(value),
    }
}

/// What JavaScript computes with for a value.
#[cfg(feature = "geo")]
fn to_number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Null) => 0.0,
        Some(Value::Bool(value)) => f64::from(u8::from(*value)),
        Some(Value::Number(value)) => value.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(text)) => match text.trim() {
            "" => 0.0,
            text if text.contains(|c: char| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E')) => {
                f64::NAN
            }
            text => text.parse().unwrap_or(f64::NAN),
        },
        _ => f64::NAN,
    }
}

/// Write the pixels of the marks of a view into its data, and read them as its positions.
#[cfg(feature = "geo")]
fn write_places(
    spec: &mut Value,
    unit: &Unit,
    map: &GeoProjection,
    fit: &crate::geoshape::GeoFit,
    columns: &mut Columns,
) -> Result<(), String> {
    let records = records_of(spec, unit)?;
    let mut positions = Map::new();
    let mut written: Vec<([String; 2], Vec<[f64; 2]>)> = Vec::new();
    let owner = unit.data.clone().unwrap_or_default();
    let has_insets = map.projection_type == crate::ir::GeoProjectionType::AlbersUsa;
    let mut lost = std::collections::BTreeSet::new();
    for (pair, channels) in unit.pairs.iter().zip(PAIRS) {
        let Some([longitude, latitude]) = pair else {
            continue;
        };
        let points: Vec<[f64; 2]> = records
            .iter()
            .map(|record| [longitude, latitude].map(|side| to_number(value_of(record, side))))
            .collect();
        let mut places = crate::geoshape::project_points(map, fit, &points)?;
        for (index, place) in places.iter_mut().enumerate() {
            if !place.iter().all(|pixel| pixel.is_finite()) {
                // A mark without a place is drawn in the corner, and a line without an end is
                // not seen.
                *place = [0.0; 2];
                if let Some((_, starts)) = written.first() {
                    *place = starts[index];
                } else if !has_insets {
                    lost.insert(index);
                }
            } else if lost.contains(&index) {
                // Neither is one without a start, but for a place that `albersUsa` leaves out.
                *place = [0.0; 2];
            }
        }
        let count = columns.names.entry(owner.clone()).or_default();
        let names = ["x", "y"].map(|side| format!("{PLACE_PREFIX}{side}{count}"));
        *count += 1;
        for (name, channel) in names.iter().zip(&channels[2..]) {
            if !unit.taken.contains(channel) {
                let mut position = json!({"field": name});
                if !channel.ends_with('2') {
                    position = json!({"field": name, "type": "quantitative", "scale": null});
                }
                positions.insert((*channel).to_owned(), position);
            }
        }
        written.push((names, places));
    }

    let bytes = written.iter().map(|(names, _)| 2 * (names[0].len() + 128));
    let bytes = bytes.sum::<usize>().saturating_mul(records.len());
    columns.budget = columns
        .budget
        .checked_sub(bytes)
        .ok_or("the places of the marks on maps take too much memory")?;
    let records = spec
        .pointer_mut(&owner)
        .and_then(|data| data.get_mut("values"))
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten();
    for (index, record) in records.enumerate() {
        let Some(record) = record.as_object_mut() else {
            continue;
        };
        for ([x, y], places) in &written {
            record.insert(x.clone(), places[index][0].into());
            record.insert(y.clone(), places[index][1].into());
        }
    }
    if unit.is_path && !unit.has_order {
        // Lines on a map connect their places in the order of the data.
        positions.insert("order".into(), json!({"value": null}));
    }
    if let Some(view) = spec.pointer_mut(&unit.path).and_then(Value::as_object_mut) {
        let encoding = view.entry("encoding").or_insert_with(|| json!({}));
        if let Some(encoding) = encoding.as_object_mut() {
            encoding.extend(positions);
        }
    }
    Ok(())
}
