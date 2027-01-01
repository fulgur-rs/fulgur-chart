//! Vega-Lite `facet`: the same view for each part of the data, with headers.
//!
//! [`prepare`] turns the `row`, `column` and `facet` channels of a unit view and the `facet`
//! operator into a `concat` of one view that keeps its facet definition beside it, so that
//! transforms, bins and time units see one view with the whole data, as in Vega-Lite.
//! [`split`] then divides the data and puts one view for each part into that `concat`.

use super::axis_titles::title_text;
use super::expr::{Expression, Meter, Record, V};
use crate::guard::InputLimits;
use crate::ir::{ChartJsTitleAlign, VegaFacet, VegaFacetHeader, VegaHeaderOrient, VegaHeaderText};
use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Value, json};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// Deeper views are left to the composition guard, which rejects them.
const MAX_DEPTH: usize = 64;
/// JSON values that all copies of the views hold together, without the divided data.
const MAX_COPIED_VALUES: usize = 2_000_000;
/// Beside `facet` in a prepared node: the views within that have data of their own.
const OWN_DATA: &str = "own";
const CHANNELS: [&str; 3] = ["row", "column", "facet"];
/// The members of a facet channel that place the grid.
const LAYOUT_KEYS: [&str; 4] = ["align", "center", "spacing", "columns"];
/// Records of the views with the whole data that all facets but the first keep, as JSON values.
const MAX_WHOLE_VALUES: usize = 1_000_000;
const DEFINITION_KEYS: [&str; 7] = [
    "field", "type", "bin", "timeUnit", "title", "sort", "header",
];
/// Vega-Lite's `config.header`.
const HEADER_PADDING: f64 = 10.0;
/// Vega's `guide-label` and `guide-title` styles.
const LABEL_FONT_SIZE: f64 = 10.0;
const TITLE_FONT_SIZE: f64 = 11.0;
const DATE_FORMAT: &str = "%b %d, %Y";

/// The defaults of facets in the top-level `config`.
#[derive(Debug, Default)]
struct Config {
    spacing: Option<Value>,
    columns: Option<Value>,
    header: Map<String, Value>,
    /// Those of one channel, in the order of [`CHANNELS`].
    channels: [Map<String, Value>; 3],
    /// How the default titles name the fields, of axes and legends too.
    titles: super::field_titles::FieldTitles,
    /// How numbers and dates are written, likewise.
    formats: super::format_config::FormatConfig,
}

/// The facets of a spec between [`prepare`] and [`split`].
#[derive(Debug, Default)]
pub(super) struct Prepared {
    config: Config,
    /// The path of the one view of each facet, and its place in the spec.
    places: Vec<(String, String)>,
}

/// The facets of a spec whose views were divided.
#[derive(Clone, Debug, Default)]
pub(in crate::frontend) struct Facets {
    nodes: BTreeMap<String, Divided>,
}

#[derive(Clone, Debug)]
struct Divided {
    facet: VegaFacet,
    /// The view with the whole data, by which the shared scales are ordered.
    whole: Value,
    /// The layers in it with data of their own, as JSON pointers.
    own: Vec<String>,
}

impl Facets {
    pub(in crate::frontend) fn get(&self, path: &str) -> Option<&VegaFacet> {
        self.nodes.get(path).map(|node| &node.facet)
    }

    pub(in crate::frontend) fn whole(&self, path: &str) -> Option<&Value> {
        self.nodes.get(path).map(|node| &node.whole)
    }

    pub(in crate::frontend) fn own_data(&self, path: &str) -> &[String] {
        self.nodes.get(path).map_or(&[], |node| &node.own)
    }

    /// The path that the view at `path` had before its facet was divided.
    pub(in crate::frontend) fn undivided<'a>(&self, path: &'a str) -> Cow<'a, str> {
        for node in self.nodes.keys() {
            let prefix = join_path(node, "concat[");
            if let Some(rest) = path.strip_prefix(&prefix)
                && let Some((_, rest)) = rest.split_once(']')
            {
                return Cow::Owned(format!("{prefix}0]{rest}"));
            }
        }
        Cow::Borrowed(path)
    }
}

fn join_path(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

// --- One view ------------------------------------------------------------------------------

/// Replace every facet of `spec` by a node with one view.
pub(super) fn prepare(spec: &mut Value, strict: bool) -> Result<Prepared, String> {
    let mut prepared = Prepared {
        config: take_config(spec, strict)?,
        places: Vec::new(),
    };
    prepared.visit(spec, "", 0, strict)?;
    Ok(prepared)
}

fn take_config(spec: &mut Value, strict: bool) -> Result<Config, String> {
    let mut taken = Config::default();
    let Some(config) = spec.get_mut("config").and_then(Value::as_object_mut) else {
        return Ok(taken);
    };
    taken.titles = super::field_titles::FieldTitles::take(config)?;
    taken.formats = super::format_config::FormatConfig::take(config, strict)?;
    let mut object = |key: &str| match config.remove(key) {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(object)) => Ok(object),
        Some(_) => Err(format!("config.{key} must be an object")),
    };
    let facet = object("facet")?;
    for (key, value) in facet {
        match key.as_str() {
            "spacing" | "columns" if value.is_null() => {}
            "spacing" if value.is_number() => taken.spacing = Some(value),
            "columns" if whole_number(&value).is_some() => {
                taken.columns = whole_number(&value).map(Value::from);
            }
            "spacing" => return Err("config.facet.spacing must be a number".into()),
            "columns" => return Err("config.facet.columns must be a whole number".into()),
            _ if strict => {
                return Err(format!(
                    "unknown key: config.facet.{}",
                    bounded_error_fragment(&key)
                ));
            }
            _ => {}
        }
    }
    let mut headers = [
        ("header", Map::new()),
        ("headerRow", Map::new()),
        ("headerColumn", Map::new()),
        ("headerFacet", Map::new()),
    ];
    for (name, header) in &mut headers {
        *header = object(name)?;
        if strict {
            check_header(header, &format!("config.{name}"))?;
        }
    }
    let [header, row, column, facet] = headers.map(|(_, header)| header);
    taken.header = header;
    taken.channels = [row, column, facet];
    if config.is_empty() {
        spec.as_object_mut().and_then(|top| top.remove("config"));
    }
    Ok(taken)
}

fn whole_number(value: &Value) -> Option<u64> {
    let is_whole = |number: &f64| *number >= 0.0 && number.fract() == 0.0 && *number < 1e15;
    value
        .as_u64()
        .or_else(|| value.as_f64().filter(is_whole).map(|number| number as u64))
}

impl Prepared {
    /// The names that the default titles of the whole spec use.
    pub(super) fn titles(&self) -> &super::field_titles::FieldTitles {
        &self.config.titles
    }

    /// The formats of the whole spec.
    pub(super) fn formats(&self) -> &super::format_config::FormatConfig {
        &self.config.formats
    }

    fn visit(
        &mut self,
        node: &mut Value,
        path: &str,
        depth: usize,
        strict: bool,
    ) -> Result<(), String> {
        let Some(object) = node.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
            return Ok(());
        };
        if object.get("facet").is_some_and(|facet| !facet.is_null()) {
            return self.prepare_operator(object, path, strict);
        }
        if object.contains_key("mark") {
            return self.prepare_channels(object, path, strict);
        }
        // Vega-Lite drops the facet channels of layers.
        for key in ["hconcat", "vconcat", "concat"] {
            let views = object.get_mut(key).and_then(Value::as_array_mut);
            for (index, view) in views.into_iter().flatten().enumerate() {
                let path = format!("{}[{index}]", join_path(path, key));
                self.visit(view, &path, depth + 1, strict)?;
            }
        }
        Ok(())
    }

    /// `{"facet": ..., "spec": ...}`.
    fn prepare_operator(
        &mut self,
        object: &mut Map<String, Value>,
        path: &str,
        strict: bool,
    ) -> Result<(), String> {
        let place = join_path(path, "facet");
        let spec_place = join_path(path, "spec");
        if let Some(other) = ["mark", "layer", "hconcat", "vconcat", "concat", "encoding"]
            .into_iter()
            .find(|key| object.contains_key(*key))
        {
            return Err(format!("{place} cannot be combined with {other}"));
        }
        if strict
            && let Some(key) = ["width", "height"]
                .iter()
                .find(|key| object.contains_key(**key))
        {
            return Err(format!("unknown key: {}", join_path(path, key)));
        }
        let view = match object.remove("spec") {
            Some(Value::Object(view)) => view,
            _ => return Err(format!("{spec_place} must be the view to repeat")),
        };
        if !(view.contains_key("mark") || view.contains_key("layer")) {
            return Err(format!("{spec_place} must be a unit view or a layer"));
        }
        let encoding = view.get("encoding").and_then(Value::as_object);
        if let Some(channel) = CHANNELS
            .iter()
            .find(|channel| encoding.is_some_and(|encoding| encoding.contains_key(**channel)))
        {
            return Err(format!(
                "{spec_place}.encoding.{channel} is not supported in the view of a facet"
            ));
        }
        if view.get("data").is_some_and(|data| !data.is_null()) {
            return Err(format!(
                "{spec_place}.data is not supported: a facet divides the data beside it"
            ));
        }
        let facet = match object.remove("facet") {
            Some(Value::Object(facet)) => facet,
            _ => return Err(format!("{place} must be an object")),
        };
        let mut view = view;
        group_transforms(&mut view, &facet, &spec_place, true, 0)?;
        let mut channels = Map::new();
        if facet.contains_key("row") || facet.contains_key("column") {
            for (key, definition) in facet {
                match key.as_str() {
                    _ if definition.is_null() => {}
                    "row" | "column" => {
                        channels.insert(key, definition);
                    }
                    _ if strict => {
                        return Err(format!(
                            "unknown key: {place}.{}",
                            bounded_error_fragment(&key)
                        ));
                    }
                    _ => {}
                }
            }
        } else {
            channels.insert("facet".to_owned(), Value::Object(facet));
        }
        self.finish(object, channels, view, path, place, spec_place, strict)
    }

    /// The facet channels of a unit view.
    fn prepare_channels(
        &mut self,
        object: &mut Map<String, Value>,
        path: &str,
        strict: bool,
    ) -> Result<(), String> {
        let Some(encoding) = object.get_mut("encoding").and_then(Value::as_object_mut) else {
            return Ok(());
        };
        let mut channels = Map::new();
        for channel in CHANNELS {
            if let Some(definition) = encoding.remove(channel).filter(|value| !value.is_null()) {
                channels.insert(channel.to_owned(), definition);
            }
        }
        if channels.is_empty() {
            return Ok(());
        }
        let encoding_place = join_path(path, "encoding");
        if strict && object.contains_key("columns") {
            return Err(format!("unknown key: {}", join_path(path, "columns")));
        }
        if channels.contains_key("row") || channels.contains_key("column") {
            // Vega-Lite drops `facet` beside the other two.
            channels.remove("facet");
        }
        for channel in CHANNELS {
            let Some(definition) = channels.get_mut(channel).and_then(Value::as_object_mut) else {
                continue;
            };
            if strict {
                let place = format!("{encoding_place}.{channel}");
                if channel != "facet" && definition.contains_key("columns") {
                    return Err(format!("unknown key: {place}.columns"));
                }
                let mut layout = definition.clone();
                layout.retain(|key, _| key == "field" || LAYOUT_KEYS.contains(&key.as_str()));
                if layout.get("field").is_some_and(Value::is_string) {
                    check_types::<crate::schema::vegalite::VlFacetChannel>(&layout, &place)?;
                }
            }
            for key in LAYOUT_KEYS {
                let Some(value) = definition.remove(key).filter(|value| !value.is_null()) else {
                    continue;
                };
                if channel == "facet" {
                    // Vega-Lite takes a spacing of 0 for none given.
                    if value.as_f64() != Some(0.0) && value != Value::Bool(false) {
                        object.insert(key.to_owned(), value);
                    }
                } else if key != "columns" {
                    let sides = object.entry(key).or_insert_with(|| json!({}));
                    if !sides.is_object() {
                        *sides = json!({});
                    }
                    sides[channel] = value;
                }
            }
        }
        let mut view = Map::new();
        for key in [
            "mark",
            "width",
            "height",
            "view",
            "projection",
            "params",
            "encoding",
        ] {
            if let Some(value) = object.remove(key) {
                view.insert(key.to_owned(), value);
            }
        }
        self.finish(
            object,
            channels,
            view,
            path,
            encoding_place,
            path.to_owned(),
            strict,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finish(
        &mut self,
        object: &mut Map<String, Value>,
        channels: Map<String, Value>,
        view: Map<String, Value>,
        path: &str,
        place: String,
        view_place: String,
        strict: bool,
    ) -> Result<(), String> {
        let wrapped = channels.contains_key("facet");
        for (channel, definition) in &channels {
            check_definition(definition, &channel_place(&place, channel), strict)?;
        }
        if !wrapped {
            // Vega-Lite ignores the columns of rows and columns.
            object.remove("columns");
        } else if let Some(columns) = &self.config.columns {
            set_default(object, "columns", columns);
        }
        if let Some(spacing) = &self.config.spacing {
            match object.get_mut("spacing") {
                Some(Value::Object(sides)) => {
                    set_default(sides, "row", spacing);
                    set_default(sides, "column", spacing);
                }
                _ => set_default(object, "spacing", spacing),
            }
        }
        let independent = |channel: &str| {
            let resolve = object.get("resolve");
            let mode = resolve.and_then(|resolve| resolve.get("scale")?.get(channel));
            mode.and_then(Value::as_str) == Some("independent")
        };
        let align = if (!channels.contains_key("row") && independent("x"))
            || (!channels.contains_key("column") && independent("y"))
        {
            "none"
        } else {
            "all"
        };
        set_default(object, "align", &align.into());

        let mut own = Vec::new();
        find_own_data(&view, "", 0, &mut own);
        self.places.push((join_path(path, "concat[0]"), view_place));
        let mut facet = Map::from_iter([("channels".to_owned(), Value::Object(channels))]);
        facet.insert(OWN_DATA.to_owned(), own.into());
        facet.insert("place".to_owned(), place.into());
        object.insert("facet".to_owned(), Value::Object(facet));
        object.insert("concat".to_owned(), Value::Array(vec![Value::Object(view)]));
        Ok(())
    }

    /// Name the views of facets in an error as the spec does.
    pub(super) fn rename_places(&self, error: String) -> String {
        let mut error = error;
        for (path, place) in self.places.iter().rev() {
            let prefix = &path[..path.len() - "0]".len()];
            let mut renamed = String::with_capacity(error.len());
            let mut rest = error.as_str();
            while let Some(at) = rest.find(prefix) {
                let tail = &rest[at + prefix.len()..];
                let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
                // Not within a longer path.
                let starts = !rest[..at].ends_with(|before: char| {
                    before.is_ascii_alphanumeric() || matches!(before, '.' | '_')
                });
                let Some(tail) = tail[digits..]
                    .strip_prefix(']')
                    .filter(|_| starts && digits > 0)
                else {
                    renamed.push_str(&rest[..at + prefix.len()]);
                    rest = tail;
                    continue;
                };
                renamed.push_str(&rest[..at]);
                renamed.push_str(place);
                rest = tail;
                if place.is_empty() {
                    rest = rest
                        .strip_prefix(": ")
                        .or_else(|| rest.strip_prefix('.'))
                        .unwrap_or(rest);
                }
            }
            renamed.push_str(rest);
            error = renamed;
        }
        error
    }
}

/// Where the definition of a channel is: `facet` itself is one without rows and columns.
fn channel_place(place: &str, channel: &str) -> String {
    if channel == "facet" && !place.ends_with("encoding") {
        place.to_owned()
    } else {
        format!("{place}.{channel}")
    }
}

fn set_default(object: &mut Map<String, Value>, key: &str, value: &Value) {
    if object.get(key).is_none_or(Value::is_null) {
        object.insert(key.to_owned(), value.clone());
    }
}

/// The paths of the views in a layer with data of their own, which is not divided.
fn find_own_data(view: &Map<String, Value>, path: &str, depth: usize, own: &mut Vec<Value>) {
    if view.get("data").is_some_and(|data| !data.is_null()) {
        own.push(path.into());
        return;
    }
    if depth > MAX_DEPTH {
        return;
    }
    let layers = view.get("layer").and_then(Value::as_array);
    for (index, layer) in layers.into_iter().flatten().enumerate() {
        if let Some(layer) = layer.as_object() {
            find_own_data(layer, &format!("{path}/layer/{index}"), depth + 1, own);
        }
    }
}

/// Make the transforms of `view` that read several records read those of one part each, as
/// Vega-Lite's `moveFacetDown` does. Those of a single line of steps (`is_chain`) that it
/// does not know to divide read all records there.
fn group_transforms(
    view: &mut Map<String, Value>,
    facet: &Map<String, Value>,
    place: &str,
    is_chain: bool,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let definitions = || {
        let sides = ["row", "column"].iter().filter_map(|side| facet.get(*side));
        std::iter::once(facet)
            .chain(sides.filter_map(Value::as_object))
            .filter(|definition| definition.contains_key("field"))
    };
    let steps = view.get_mut("transform").and_then(Value::as_array_mut);
    for (index, step) in steps.into_iter().flatten().enumerate() {
        let Some(step) = step.as_object_mut() else {
            continue;
        };
        let has = |kinds: &[&str]| kinds.iter().any(|kind| step.contains_key(*kind));
        let divides = has(&["aggregate", "stack", "window", "joinaggregate"]);
        let divides_in_layer = has(&[
            "pivot",
            "impute",
            "density",
            "regression",
            "loess",
            "quantile",
        ]);
        if !divides && (is_chain || !divides_in_layer) {
            continue;
        }
        let place = format!("{place}.transform[{index}]");
        let aggregates = step.contains_key("aggregate");
        let mut parts = Vec::new();
        let groups = step
            .entry("groupby")
            .or_insert_with(|| Value::Array(Vec::new()));
        let Some(groups) = groups.as_array_mut() else {
            continue;
        };
        for definition in definitions() {
            let given = |key: &str| {
                let value = definition.get(key);
                value.is_some_and(|value| !value.is_null() && *value != Value::Bool(false))
            };
            if given("bin") || given("timeUnit") {
                return Err(format!(
                    "{place} is not supported in a facet by bin or timeUnit yet"
                ));
            }
            if aggregates && definition.get("sort").is_some_and(Value::is_object) {
                return Err(format!(
                    "{place} is not supported in a facet with a sort field yet"
                ));
            }
            let field = definition.get("field").cloned().unwrap_or_default();
            if !groups.contains(&field) {
                groups.push(field.clone());
            }
            parts.push(field);
        }
        if divides_in_layer {
            // These read the other groups, too, but only those of their part.
            step.insert(super::transform::PARTS.to_owned(), Value::Array(parts));
        }
    }
    let layers = view.get_mut("layer").and_then(Value::as_array_mut);
    for (index, layer) in layers.into_iter().flatten().enumerate() {
        let place = format!("{place}.layer[{index}]");
        if let Some(layer) = layer
            .as_object_mut()
            .filter(|layer| layer.get("data").is_none_or(Value::is_null))
        {
            group_transforms(layer, facet, &place, false, depth + 1)?;
        }
    }
    Ok(())
}

fn check_definition(definition: &Value, place: &str, strict: bool) -> Result<(), String> {
    let definition = definition
        .as_object()
        .ok_or_else(|| format!("{place} must be an object"))?;
    if !definition.get("field").is_some_and(Value::is_string) {
        return Err(format!("{place}.field must be the name of a field"));
    }
    if definition.get("aggregate").is_some_and(|op| !op.is_null()) {
        return Err(format!("{place}.aggregate is not supported"));
    }
    if strict {
        if let Some(key) = definition
            .keys()
            .find(|key| !DEFINITION_KEYS.contains(&key.as_str()))
        {
            return Err(format!(
                "unknown key: {place}.{}",
                bounded_error_fragment(key)
            ));
        }
        if let Some(header) = definition.get("header").and_then(Value::as_object) {
            check_header(header, &format!("{place}.header"))?;
        }
        check_types::<crate::schema::vegalite::VlFacetDefinition>(definition, place)?;
    }
    if strict
        && let Some(title) = definition.get("title")
        && !title.is_null()
        && title_text(title).is_none()
    {
        return Err(format!(
            "{place}.title must be a string, an array of strings or null"
        ));
    }
    match definition.get("header") {
        None | Some(Value::Null | Value::Object(_)) => Ok(()),
        Some(_) => Err(format!("{place}.header must be an object or null")),
    }
}

/// Check the values of a definition, whose keys are known, against the published schema.
fn check_types<T: serde::de::DeserializeOwned>(
    definition: &Map<String, Value>,
    place: &str,
) -> Result<(), String> {
    let mut given = definition.clone();
    given.retain(|_, value| !value.is_null());
    match serde_json::from_value::<T>(Value::Object(given)) {
        Ok(_) => Ok(()),
        Err(error) => Err(format!(
            "{place} is not valid: {}",
            bounded_error_fragment(&error.to_string())
        )),
    }
}

fn check_header(header: &Map<String, Value>, place: &str) -> Result<(), String> {
    check_header_keys(header, place)?;
    check_types::<crate::schema::vegalite::VlHeader>(header, place)?;
    match header.get("title") {
        None | Some(Value::Null) => Ok(()),
        Some(title) if title_text(title).is_some() => Ok(()),
        Some(_) => Err(format!(
            "{place}.title must be a string, an array of strings or null"
        )),
    }
}

fn check_header_keys(header: &Map<String, Value>, place: &str) -> Result<(), String> {
    const PARTS: [&str; 13] = [
        "Align",
        "Anchor",
        "Angle",
        "Baseline",
        "Color",
        "Font",
        "FontSize",
        "FontStyle",
        "FontWeight",
        "Limit",
        "LineHeight",
        "Orient",
        "Padding",
    ];
    let known = |key: &str| {
        matches!(
            key,
            "title" | "labels" | "labelExpr" | "format" | "formatType" | "orient"
        ) || key
            .strip_prefix("title")
            .or_else(|| key.strip_prefix("label"))
            .is_some_and(|part| PARTS.contains(&part))
    };
    match header.keys().find(|key| !known(key)) {
        Some(key) => Err(format!(
            "unknown key: {place}.{}",
            bounded_error_fragment(key)
        )),
        None => Ok(()),
    }
}

// --- The parts -----------------------------------------------------------------------------

/// Divide the data of every facet that [`prepare`] found.
pub(super) fn split(
    spec: &mut Value,
    prepared: &Prepared,
    limits: &InputLimits,
) -> Result<Facets, String> {
    let mut facets = Facets::default();
    if !prepared.places.is_empty() {
        let mut division = Division {
            prepared,
            limits,
            meter: Meter::new(),
            copied: 0,
            defaults: 0,
            wholes: 0,
            cells: 0,
            facets: &mut facets,
        };
        division.visit(spec, None, "", 0)?;
    }
    Ok(facets)
}

struct Division<'a> {
    prepared: &'a Prepared,
    limits: &'a InputLimits,
    meter: Meter,
    copied: usize,
    /// The colors and symbols of `config.range` in the views.
    defaults: usize,
    /// The values of the views with the whole data so far.
    wholes: usize,
    /// The views of all facets so far, with the empty ones.
    cells: usize,
    facets: &'a mut Facets,
}

/// What a facet channel makes of the records.
struct Partition {
    /// The part of each record. Some have none, see [`drawn_records`].
    part_of: Vec<Option<usize>>,
    /// The parts in their final order.
    order: Vec<usize>,
    labels: Vec<String>,
}

/// A value to divide by.
#[derive(Clone, Debug)]
struct Key {
    /// Vega groups values by their text.
    text: String,
    rank: Rank,
    /// `datum.value` and `datum.label` of the header.
    value: Value,
    label: Option<String>,
    end: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
enum Rank {
    Missing,
    Number(f64),
    Text(String),
}

impl Rank {
    fn compare(&self, other: &Self) -> Ordering {
        let kind = |rank: &Self| match rank {
            Self::Missing => 0,
            Self::Number(_) => 1,
            Self::Text(_) => 2,
        };
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            _ => kind(self).cmp(&kind(other)),
        }
    }
}

impl Division<'_> {
    fn visit(
        &mut self,
        node: &mut Value,
        inherited: Option<&Value>,
        path: &str,
        depth: usize,
    ) -> Result<(), String> {
        let Some(object) = node.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
            return Ok(());
        };
        let own = object.remove("data");
        let data = own.as_ref().or(inherited);
        if let Some(Value::Object(facet)) = object.remove("facet") {
            // The parts have the data now.
            return self.divide(object, &facet, data, path);
        }
        for key in ["hconcat", "vconcat", "concat"] {
            let views = object.get_mut(key).and_then(Value::as_array_mut);
            for (index, view) in views.into_iter().flatten().enumerate() {
                let path = format!("{}[{index}]", join_path(path, key));
                self.visit(view, data, &path, depth + 1)?;
            }
        }
        if let Some(own) = own {
            object.insert("data".to_owned(), own);
        }
        Ok(())
    }

    /// Every facet holds the divided data beside the whole, so the views of all of them count.
    fn check_cells(&self, cells: usize, place: &str) -> Result<(), String> {
        let limit = self.limits.max_vega_composition_views;
        if self.cells.saturating_add(cells) <= limit {
            return Ok(());
        }
        let others = match self.cells {
            0 => String::new(),
            count => format!(" beside the {count} of other facets"),
        };
        Err(format!(
            "{} the facet has {cells} views{others}, exceeding max_vega_composition_views ({limit})",
            place_or_root(place)
        ))
    }

    fn divide(
        &mut self,
        object: &mut Map<String, Value>,
        facet: &Map<String, Value>,
        data: Option<&Value>,
        path: &str,
    ) -> Result<(), String> {
        let view_path = join_path(path, "concat[0]");
        let place = &self
            .prepared
            .places
            .iter()
            .find(|(path, _)| *path == view_path)
            .ok_or("a facet cannot be nested")?
            .1;
        let mut view = object
            .get_mut("concat")
            .and_then(Value::as_array_mut)
            .and_then(Vec::pop)
            .ok_or("a facet has no view")?;
        let own: Vec<&str> = facet
            .get(OWN_DATA)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        // The view with the whole data beside its layers.
        if inherits_data(&view)
            && let (Some(data), Some(view)) = (data, view.as_object_mut())
        {
            view.insert("data".to_owned(), data.clone());
        }
        let mut tables = Vec::new();
        find_tables(&view, "", &own, 0, &mut tables);
        if tables.is_empty()
            && let (Some(data), Some(view)) = (data, view.as_object_mut())
        {
            // No view draws the divided data, but there is one for each part of it.
            view.insert("data".to_owned(), data.clone());
            tables.push(String::new());
        }
        let mut records = Vec::new();
        for table in &tables {
            let values = view.pointer(&format!("{table}/data/values"));
            let values = values.and_then(Value::as_array).ok_or_else(|| {
                format!(
                    "{} a facet needs data.values with a list of records",
                    place_or_root(place)
                )
            })?;
            records.extend(values.iter().filter_map(Value::as_object));
        }

        let empty = Map::new();
        let channels = facet
            .get("channels")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let is_drawn = drawn_records(&view, &own, &records, || {
            let mut parts = vec![String::new(); records.len()];
            for channel in CHANNELS {
                let Some(definition) = channels.get(channel).and_then(Value::as_object) else {
                    continue;
                };
                let place = facet.get("place").and_then(Value::as_str);
                let place = channel_place(place.unwrap_or_default(), channel);
                let keys = self.keys(&records, definition, channel, &place)?;
                for (part, key) in parts.iter_mut().zip(keys) {
                    part.push_str(&Value::from(key.text).to_string());
                }
            }
            Ok(parts)
        })?;
        let mut parts = [None, None, None];
        let mut out = VegaFacet::default();
        for (index, channel) in CHANNELS.into_iter().enumerate() {
            let Some(definition) = channels.get(channel).and_then(Value::as_object) else {
                continue;
            };
            let header = Header::new(definition, &self.prepared.config, index);
            let place = facet.get("place").and_then(Value::as_str);
            let place = channel_place(place.unwrap_or_default(), channel);
            let partition =
                self.partition(&records, &is_drawn, definition, &header, channel, &place)?;
            let built = header.build(definition, &partition.labels, &place)?;
            match channel {
                "row" => out.row = Some(built),
                "column" => out.column = Some(built),
                _ => out.facet = Some(built),
            }
            parts[index] = Some(partition);
        }
        let [row, column, single] = parts;
        let (rows, columns) = (row, column.or(single));
        let count = |partition: &Option<Partition>| {
            partition
                .as_ref()
                .map_or(1, |partition| partition.order.len())
        };
        let (row_count, column_count) = (count(&rows), count(&columns));
        let cells = row_count.saturating_mul(column_count);
        self.check_cells(cells, place)?;
        if cells == 0 {
            let why = if is_drawn.is_empty() {
                "the facet has no data to divide"
            } else {
                "no record has a value for all quantitative and temporal channels, which leaves the facet without views"
            };
            return Err(format!("{} {why}", place_or_root(place)));
        }
        let ranks = |partition: &Option<Partition>| {
            partition.as_ref().map(|partition| {
                let mut ranks = vec![0; partition.order.len()];
                for (rank, part) in partition.order.iter().enumerate() {
                    ranks[*part] = rank;
                }
                ranks
            })
        };
        let (row_ranks, column_ranks) = (ranks(&rows), ranks(&columns));
        let rank = |partition: &Option<Partition>, ranks: &Option<Vec<usize>>, record: usize| {
            let (Some(partition), Some(ranks)) = (partition, ranks) else {
                return Some(0);
            };
            partition.part_of[record].map(|part| ranks[part])
        };
        let mut cell_of: Vec<Option<usize>> = (0..records.len())
            .map(|record| {
                let row = rank(&rows, &row_ranks, record)?;
                Some(row * column_count + rank(&columns, &column_ranks, record)?)
            })
            .collect();
        drop(records);

        self.cells += cells;

        // The first facet costs no more than its data does.
        let size = count_values(&view);
        if self.wholes > 0 && self.wholes.saturating_add(size) > MAX_WHOLE_VALUES {
            return Err(format!(
                "{} the facets hold more than {MAX_WHOLE_VALUES} values of data",
                place_or_root(place)
            ));
        }
        self.wholes = self.wholes.saturating_add(size);
        let whole = view.clone();
        // Take the tables out, so that the copies of the view are small.
        let mut taken = Vec::with_capacity(tables.len());
        for table in &tables {
            let values = view.pointer_mut(&format!("{table}/data/values"));
            taken.push(values.map(Value::take).unwrap_or_default());
        }
        let mut drawn = vec![false; cells];
        for (cell, _) in cell_of.iter().zip(&is_drawn).filter(|(_, drawn)| **drawn) {
            if let Some(cell) = cell {
                drawn[*cell] = true;
            }
        }
        for cell in &mut cell_of {
            *cell = cell.filter(|cell| drawn[*cell]);
        }
        let mut views = Vec::new();
        let mut index_of = vec![None; cells];
        let size = count_values(&view);
        let drawn_cells = drawn.iter().filter(|drawn| **drawn).count();
        let defaults = super::range_config::count_defaults(&view, 0);
        self.defaults = self
            .defaults
            .saturating_add(defaults.saturating_mul(drawn_cells));
        super::range_config::check(self.defaults, self.limits.max_total_data_points)
            .map_err(|error| format!("{} {error}", place_or_root(place)))?;
        for cell in (0..cells).filter(|cell| drawn[*cell]) {
            self.copied = self.copied.saturating_add(size);
            if self.copied > MAX_COPIED_VALUES {
                return Err(format!(
                    "{} the views of the facet hold more than {MAX_COPIED_VALUES} values",
                    place_or_root(place)
                ));
            }
            index_of[cell] = Some(views.len());
            views.push(view.clone());
        }
        let mut cell_of = cell_of.into_iter();
        for (table, values) in tables.iter().zip(taken) {
            let mut divided = vec![Vec::new(); views.len()];
            for record in values.as_array().into_iter().flatten() {
                // The records without fields were left out above.
                let index = record
                    .is_object()
                    .then(|| cell_of.next())
                    .flatten()
                    .flatten()
                    .and_then(|cell| index_of[cell]);
                if let Some(index) = index {
                    divided[index].push(record.clone());
                }
            }
            for (view, records) in views.iter_mut().zip(divided) {
                if let Some(slot) = view.pointer_mut(&format!("{table}/data/values")) {
                    *slot = Value::Array(records);
                }
            }
        }
        super::arc::share_radius(&mut views);
        if !channels.contains_key("facet") {
            object.insert("columns".to_owned(), column_count.into());
        }
        object.insert("concat".to_owned(), Value::Array(views));
        out.cells = index_of;
        let node = Divided {
            facet: out,
            whole,
            own: own.into_iter().map(str::to_owned).collect(),
        };
        self.facets.nodes.insert(path.to_owned(), node);
        Ok(())
    }

    fn partition(
        &self,
        records: &[&Map<String, Value>],
        is_drawn: &[bool],
        definition: &Map<String, Value>,
        header: &Header,
        channel: &str,
        place: &str,
    ) -> Result<Partition, String> {
        let keys = self.keys(records, definition, channel, place)?;
        let mut parts: Vec<Key> = Vec::new();
        let mut indexes: HashMap<String, usize> = HashMap::new();
        let mut part_of = Vec::with_capacity(keys.len());
        for (key, is_drawn) in keys.iter().zip(is_drawn) {
            if *is_drawn && !indexes.contains_key(&key.text) {
                indexes.insert(key.text.clone(), parts.len());
                parts.push(key.clone());
            }
        }
        self.check_cells(parts.len(), place)?;
        for key in &keys {
            part_of.push(indexes.get(&key.text).copied());
        }
        let mut order: Vec<usize> = (0..parts.len()).collect();
        let by_value = |order: &mut Vec<usize>, descending: bool| {
            order.sort_by(|a, b| {
                let compared = parts[*a].rank.compare(&parts[*b].rank);
                if descending {
                    compared.reverse()
                } else {
                    compared
                }
            });
        };
        match definition.get("sort") {
            None | Some(Value::Null) => by_value(&mut order, false),
            Some(Value::String(direction)) => {
                by_value(&mut order, is_descending(direction, place)?);
            }
            Some(Value::Array(listed)) => {
                let is_dated = definition
                    .get("timeUnit")
                    .is_some_and(|unit| !unit.is_null());
                let mut positions: HashMap<(u8, String), usize> = HashMap::new();
                for (position, value) in listed.iter().enumerate() {
                    if value.is_object() || value.is_array() || (is_dated && !value.is_string()) {
                        return Err(format!(
                            "{place}.sort[{position}] must be a value of the field{}",
                            if is_dated {
                                " as its label shows it"
                            } else {
                                ""
                            }
                        ));
                    }
                    let key = (kind_of(value), self.text(value)?);
                    positions.entry(key).or_insert(position);
                }
                order.sort_by_cached_key(|part| {
                    let part = &parts[*part];
                    let key = match &part.label {
                        Some(label) if is_dated => (kind_of(&Value::from("")), label.clone()),
                        _ => (kind_of(&part.value), part.text.clone()),
                    };
                    positions.get(&key).copied().unwrap_or(listed.len())
                });
            }
            Some(Value::Object(sort)) => {
                let descending = match sort.get("order") {
                    None | Some(Value::Null) => false,
                    Some(Value::String(direction)) => is_descending(direction, place)?,
                    Some(_) => return Err(format!("{place}.sort.order must be a direction")),
                };
                let field = sort.get("field").and_then(Value::as_str);
                let op = sort.get("op").and_then(Value::as_str);
                if field.is_none() && op != Some("count") {
                    return Err(format!("{place}.sort.field must be the name of a field"));
                }
                let (ranked, groups): (Vec<_>, Vec<_>) = records
                    .iter()
                    .zip(&part_of)
                    .zip(is_drawn)
                    .filter(|(_, is_drawn)| **is_drawn)
                    .filter_map(|((record, part), _)| Some((*record, (*part)?)))
                    .unzip();
                order = super::sort::rank_groups(
                    &ranked,
                    &groups,
                    parts.len(),
                    field,
                    op.unwrap_or("min"),
                    descending,
                )
                .map_err(|error| format!("{place}.{error}"))?;
            }
            Some(_) => {
                return Err(format!(
                    "{place}.sort must be a direction, an array or an object"
                ));
            }
        }
        let labels = order
            .iter()
            .map(|part| self.label(&parts[*part], header, place))
            .collect::<Result<_, _>>()?;
        Ok(Partition {
            part_of,
            order,
            labels,
        })
    }

    /// The value of a facet channel in each record.
    fn keys(
        &self,
        records: &[&Map<String, Value>],
        definition: &Map<String, Value>,
        channel: &str,
        place: &str,
    ) -> Result<Vec<Key>, String> {
        let field = definition
            .get("field")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let given = |key: &str| {
            definition
                .get(key)
                .filter(|value| !value.is_null() && **value != Value::Bool(false))
        };
        if !records.is_empty() && !records.iter().any(|record| record.contains_key(field)) {
            return Err(format!(
                "{place}.field {} is not in the data",
                bounded_error_fragment(field)
            ));
        }
        let missing = || Key {
            text: "null".into(),
            rank: Rank::Missing,
            value: Value::Null,
            label: None,
            end: None,
        };
        let date = |millis: i64, label: Option<String>| Key {
            text: millis.to_string(),
            rank: Rank::Number(millis as f64),
            value: millis.into(),
            label,
            end: None,
        };
        if let Some(bin) = given("bin") {
            // Vega-Lite's `autoMaxBins`.
            let maxbins = if channel == "facet" { 10.0 } else { 6.0 };
            let bins = super::bin::record_bins(records, field, bin, maxbins, place)?;
            return Ok(bins
                .into_iter()
                .map(|bin| match bin {
                    None => missing(),
                    Some((start, end)) => Key {
                        text: start.to_string(),
                        rank: Rank::Number(start),
                        value: start.into(),
                        label: None,
                        end: Some(end),
                    },
                })
                .collect());
        }
        if let Some(unit) = given("timeUnit") {
            let dates = super::timeunit::record_dates(records, field, unit, place)?;
            return Ok(dates
                .into_iter()
                .map(|found| match found {
                    None => missing(),
                    Some((millis, label)) => date(millis, Some(label)),
                })
                .collect());
        }
        let temporal = definition.get("type").and_then(Value::as_str) == Some("temporal");
        records
            .iter()
            .map(|record| {
                let value = record.get(field);
                if temporal && let Some(value) = value.filter(|value| !value.is_null()) {
                    return Ok(date(crate::temporal::vega_millis(field, value)?, None));
                }
                let text = match value {
                    Some(value) => self.text(value)?,
                    None => "undefined".to_owned(),
                };
                let rank = match value {
                    None | Some(Value::Null) => Rank::Missing,
                    Some(Value::Number(number)) => Rank::Number(number.as_f64().unwrap_or(0.0)),
                    Some(Value::Bool(flag)) => Rank::Number(f64::from(u8::from(*flag))),
                    Some(_) => Rank::Text(text.clone()),
                };
                Ok(Key {
                    label: Some(text.clone()),
                    text,
                    rank,
                    value: value.cloned().unwrap_or_default(),
                    end: None,
                })
            })
            .collect()
    }

    /// The text of a value in JavaScript.
    fn text(&self, value: &Value) -> Result<String, String> {
        match value {
            Value::String(text) => Ok(text.clone()),
            value => {
                let text = V::from_json(value, &self.meter)?.to_text(&self.meter)?;
                Ok(text.to_string())
            }
        }
    }

    fn label(&self, key: &Key, header: &Header, place: &str) -> Result<String, String> {
        let format = |function: &str, value: f64, format: &str| {
            let format = Value::from(format);
            self.evaluate(
                &format!("{function}(datum.value, {format})"),
                &json!({"value": value}),
            )
        };
        let number_format = header.format.as_deref();
        let label = match (key.end, &key.value, &key.label) {
            (Some(end), start, _) => {
                let number_format = number_format.unwrap_or_default();
                let start = format("format", start.as_f64().unwrap_or(0.0), number_format)?;
                let end = format("format", end, number_format)?;
                format!("{start} – {end}")
            }
            (None, Value::Null, None) => "null".to_owned(),
            (None, Value::Number(date), label) if header.is_date => {
                match (label, header.format.as_deref()) {
                    (Some(label), None) => label.clone(),
                    (_, given) => {
                        let date = date.as_f64().unwrap_or(0.0);
                        format("timeFormat", date, given.unwrap_or(DATE_FORMAT))?
                    }
                }
            }
            // A formatted text is read as a date, and stays as it is when it is none.
            (None, value @ Value::String(text), _) if header.is_date && number_format.is_some() => {
                match crate::temporal::vega_millis("", value) {
                    Ok(date) => {
                        format("timeFormat", date as f64, number_format.unwrap_or_default())?
                    }
                    Err(_) => text.clone(),
                }
            }
            (None, Value::Number(number), _) if number_format.is_some() => {
                let number = number.as_f64().unwrap_or(0.0);
                format("format", number, number_format.unwrap_or_default())?
            }
            (None, _, label) => label.clone().unwrap_or_default(),
        };
        let Some(expression) = &header.label_expr else {
            return Ok(label);
        };
        self.evaluate(expression, &json!({"label": label, "value": key.value}))
            .map_err(|error| format!("{place}.header.labelExpr: {error}"))
    }

    fn evaluate(&self, expression: &str, datum: &Value) -> Result<String, String> {
        let expression = Expression::parse(expression, &self.meter)?;
        let datum = datum.as_object().cloned().unwrap_or_default();
        let record = Record {
            base: Rc::new(datum),
            changes: Vec::new(),
        };
        let value = expression.evaluate(&record, &self.meter)?;
        Ok(value.to_text(&self.meter)?.to_string())
    }
}

/// Values of different kinds are never the same one.
fn kind_of(value: &Value) -> u8 {
    match value {
        Value::Null => 0,
        Value::Bool(_) => 1,
        Value::Number(_) => 2,
        _ => 3,
    }
}

fn place_or_root(place: &str) -> String {
    if place.is_empty() {
        "root:".to_owned()
    } else {
        format!("{place}:")
    }
}

fn is_descending(direction: &str, place: &str) -> Result<bool, String> {
    match direction {
        "ascending" => Ok(false),
        "descending" => Ok(true),
        _ => Err(format!(
            "{place}.sort must be \"ascending\" or \"descending\""
        )),
    }
}

/// Whether a unit view of `view` has no data of its own.
fn inherits_data(view: &Value) -> bool {
    let Some(view) = view.as_object().filter(|view| !view.contains_key("data")) else {
        return false;
    };
    match view.get("layer").and_then(Value::as_array) {
        Some(layers) => layers.iter().any(inherits_data),
        None => true,
    }
}

/// The JSON pointers of the views whose data is divided.
fn find_tables(view: &Value, path: &str, own: &[&str], depth: usize, tables: &mut Vec<String>) {
    if own.contains(&path) || depth > MAX_DEPTH {
        return;
    }
    if view.get("data").is_some() {
        tables.push(path.to_owned());
    }
    let layers = view.get("layer").and_then(Value::as_array);
    for (index, layer) in layers.into_iter().flatten().enumerate() {
        find_tables(
            layer,
            &format!("{path}/layer/{index}"),
            own,
            depth + 1,
            tables,
        );
    }
}

/// Which records a unit view draws: Vega-Lite leaves those out that lack the value of a
/// continuous scale before it divides the data, so parts that only have such ones do not
/// exist. Lines and areas keep them as gaps by default, and several layers leave them out one
/// by one later. `own` are the layers whose data is not divided, and `parts` names the part
/// of each record.
fn drawn_records(
    view: &Value,
    own: &[&str],
    records: &[&Map<String, Value>],
    parts: impl FnOnce() -> Result<Vec<String>, String>,
) -> Result<Vec<bool>, String> {
    // A single layer is like the view itself.
    let mut view = view;
    let mut pointer = String::new();
    let mut encoding = Map::new();
    loop {
        if let Some(channels) = view.get("encoding").and_then(Value::as_object) {
            encoding.extend(
                channels
                    .iter()
                    .map(|(name, channel)| (name.clone(), channel.clone())),
            );
        }
        let Some(layers) = view.get("layer").and_then(Value::as_array) else {
            break;
        };
        let mut divided = layers.iter().enumerate().filter_map(|(index, layer)| {
            let pointer = format!("{pointer}/layer/{index}");
            (!own.contains(&pointer.as_str())).then_some((layer, pointer))
        });
        let (Some((layer, next)), None) = (divided.next(), divided.next()) else {
            return Ok(vec![true; records.len()]);
        };
        (view, pointer) = (layer, next);
    }
    let mark = view.get("mark");
    let definition = mark.and_then(Value::as_object);
    let kind = definition.map_or(mark, |mark| mark.get("type"));
    let invalid = definition.and_then(|mark| mark.get("invalid"));
    let keeps = match kind.and_then(Value::as_str) {
        None | Some("boxplot" | "errorbar" | "errorband") => true,
        // The parts have the filter then.
        _ if !super::is_drawn_from_one_table(mark, &encoding) => true,
        // Areas are stacked and filled up first.
        Some("area") if super::stacks_areas(&encoding) => true,
        Some("line" | "area" | "trail") => invalid.and_then(Value::as_str) != Some("filter"),
        Some(_) => {
            invalid.is_some_and(|invalid| invalid.is_null() || invalid.as_str() == Some("show"))
        }
    };
    if keeps {
        return Ok(vec![true; records.len()]);
    }
    let mark = kind.and_then(Value::as_str).unwrap_or_default();
    let mut fields = Vec::new();
    let mut summaries = Vec::new();
    for (name, channel) in &encoding {
        let is_scaled = match name.as_str() {
            "x" | "y" | "x2" | "y2" | "color" | "fill" | "stroke" | "size" | "opacity"
            | "fillOpacity" | "strokeOpacity" | "strokeWidth" => true,
            // Vega-Lite ignores these on other marks.
            "angle" => matches!(mark, "point" | "square" | "text"),
            "theta" | "radius" => matches!(mark, "arc" | "text"),
            _ => false,
        };
        let aggregate = channel.get("aggregate").filter(|value| !value.is_null());
        let operation = aggregate.and_then(Value::as_str);
        if !is_scaled
            || matches!(operation, Some("count" | "valid" | "missing" | "distinct"))
            || channel.get("scale").is_some_and(Value::is_null)
        {
            continue;
        }
        // Without a type, Vega-Lite takes a summary for a number and a time unit for a date.
        // Any other field is nominal and keeps its records.
        let is_date = match channel.get("type").and_then(Value::as_str) {
            Some("quantitative") => false,
            Some("temporal") => true,
            None if channel.get("timeUnit").is_some_and(|unit| !unit.is_null()) => true,
            None if operation.is_some() => false,
            _ => continue,
        };
        let Some(name) = channel.get("field").and_then(Value::as_str) else {
            continue;
        };
        let field = ScaledField { name, is_date };
        let extreme = |key: &str| aggregate?.get(key)?.as_str();
        match (extreme("argmax"), extreme("argmin")) {
            (Some(by), _) => summaries.push((field, Summary::Extreme(by, Ordering::Greater))),
            (_, Some(by)) => summaries.push((field, Summary::Extreme(by, Ordering::Less))),
            _ if aggregate.is_some() => {
                // Vega's sample statistics have no value for a single record.
                let is_sample = matches!(operation, Some("stdev" | "variance" | "stderr"));
                summaries.push((field, Summary::Values(if is_sample { 2 } else { 1 })));
            }
            _ => fields.push(field),
        }
    }
    let mut is_drawn: Vec<bool> = records
        .iter()
        .map(|record| fields.iter().all(|field| field.has_value(record)))
        .collect();
    if let [(summary, Summary::Values(1))] = &summaries[..] {
        for (is_drawn, record) in is_drawn.iter_mut().zip(records) {
            *is_drawn &= summary.has_value(record);
        }
    } else if !summaries.is_empty() {
        // The summaries of one mark can come from different records.
        let marks = marks_of(&encoding, records, parts()?);
        for (field, summary) in &summaries {
            // How many records with a value each mark has. `argmin` and `argmax` have one: the
            // record that they take the value from.
            let mut known: HashMap<usize, (usize, &Map<String, Value>)> = HashMap::new();
            for (mark, record) in marks.iter().zip(records) {
                let is_known = match summary {
                    Summary::Values(_) => field.has_value(record),
                    Summary::Extreme(by, _) => record.get(*by).is_some_and(|by| !by.is_null()),
                };
                if !is_known {
                    continue;
                }
                let (count, source) = known.entry(*mark).or_insert((0, record));
                *count += 1;
                if let Summary::Extreme(by, wanted) = summary
                    && compare_values(&record[*by], &source[*by]) == Some(*wanted)
                {
                    *source = record;
                }
            }
            for (is_drawn, mark) in is_drawn.iter_mut().zip(&marks) {
                *is_drawn &= known
                    .get(mark)
                    .is_some_and(|(count, source)| match summary {
                        Summary::Values(needed) => count >= needed,
                        Summary::Extreme(..) => field.has_value(source),
                    });
            }
        }
    }
    Ok(is_drawn)
}

/// Where an aggregate takes its value from.
enum Summary<'a> {
    /// At least this many records with a value.
    Values(usize),
    /// The record with the least or greatest value of another field.
    Extreme(&'a str, Ordering),
}

/// A field on a continuous scale.
struct ScaledField<'a> {
    name: &'a str,
    is_date: bool,
}

impl ScaledField<'_> {
    fn has_value(&self, record: &Map<String, Value>) -> bool {
        match record.get(self.name) {
            None | Some(Value::Null) => false,
            Some(Value::String(text)) if !self.is_date => {
                text.trim().is_empty() || text.trim().parse::<f64>().is_ok_and(f64::is_finite)
            }
            Some(_) => true,
        }
    }
}

/// How JavaScript orders two values of the same type.
fn compare_values(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
        _ => a.as_f64()?.partial_cmp(&b.as_f64()?),
    }
}

/// The number of the mark that each record is summed up in: those of one part with the same
/// values in all channels that are not aggregated. The work follows the size of the data, not
/// the number of channels.
fn marks_of(
    encoding: &Map<String, Value>,
    records: &[&Map<String, Value>],
    parts: Vec<String>,
) -> Vec<usize> {
    let dimensions: HashSet<&str> = encoding
        .values()
        .flat_map(|channel| match channel {
            Value::Array(channels) => channels.as_slice(),
            channel => std::slice::from_ref(channel),
        })
        .filter(|channel| channel.get("aggregate").is_none_or(Value::is_null))
        .filter_map(|channel| channel.get("field")?.as_str())
        .collect();
    let mut values: HashMap<(&str, String), usize> = HashMap::new();
    let mut marks: HashMap<(String, Vec<usize>), usize> = HashMap::new();
    parts
        .into_iter()
        .zip(records)
        .map(|(part, record)| {
            let mut key: Vec<usize> = record
                .iter()
                .filter(|(name, value)| !value.is_null() && dimensions.contains(name.as_str()))
                .map(|(name, value)| {
                    let next = values.len();
                    *values
                        .entry((name.as_str(), value.to_string()))
                        .or_insert(next)
                })
                .collect();
            key.sort_unstable();
            let next = marks.len();
            *marks.entry((part, key)).or_insert(next)
        })
        .collect()
}

fn count_values(value: &Value) -> usize {
    match value {
        Value::Array(items) => 1 + items.iter().map(count_values).sum::<usize>(),
        Value::Object(members) => 1 + members.values().map(count_values).sum::<usize>(),
        _ => 1,
    }
}

// --- Headers -------------------------------------------------------------------------------

/// The properties of a facet channel's header, with the defaults of `config` in place.
struct Header {
    properties: Map<String, Value>,
    /// `header: null`.
    is_removed: bool,
    has_default_title: bool,
    is_date: bool,
    format: Option<String>,
    label_expr: Option<String>,
    titles: super::field_titles::FieldTitles,
}

impl Header {
    fn new(definition: &Map<String, Value>, config: &Config, channel: usize) -> Self {
        let own = definition.get("header").and_then(Value::as_object);
        let mut own = own.cloned().unwrap_or_default();
        if let Some(orient) = own.remove("orient").filter(|orient| !orient.is_null()) {
            set_default(&mut own, "labelOrient", &orient);
            set_default(&mut own, "titleOrient", &orient);
        }
        let mut properties = config.header.clone();
        properties.extend(config.channels[channel].clone());
        let title = properties.remove("title");
        // Only `config.header` has a default for the labels.
        properties.remove("labels");
        if let Some(labels) = config.header.get("labels") {
            properties.insert("labels".to_owned(), labels.clone());
        }
        properties.extend(own);
        let text = |key: &str| {
            properties
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let (format, label_expr) = (text("format"), text("labelExpr"));
        let format_type = text("formatType");
        let format = format.or_else(|| {
            let format = config.formats.of_text(definition, format_type.as_deref())?;
            Some(format.to_owned())
        });
        let has_unit = definition
            .get("timeUnit")
            .is_some_and(|unit| !unit.is_null());
        // The label of a bin is made of numbers, whatever `formatType` says.
        let is_bin = definition
            .get("bin")
            .is_some_and(|bin| bin != "binned" && !matches!(bin, Value::Null | Value::Bool(false)));
        let format = format.or_else(|| match format_type.as_deref() {
            _ if has_unit || is_bin => None,
            Some("time") => Some(DATE_FORMAT.to_owned()),
            // d3's default format, which keeps twelve digits.
            _ if definition.get("type").and_then(Value::as_str) == Some("quantitative") => {
                Some(String::new())
            }
            _ => None,
        });
        let is_date = has_unit
            || definition.get("type").and_then(Value::as_str) == Some("temporal")
            || (format_type.as_deref() == Some("time") && !is_bin);
        Self {
            is_removed: definition.get("header").is_some_and(Value::is_null),
            has_default_title: title.is_none_or(|title| match title {
                Value::Null | Value::Bool(false) => false,
                Value::String(title) => !title.is_empty(),
                _ => true,
            }),
            is_date,
            format,
            label_expr,
            properties,
            titles: config.titles.clone(),
        }
    }

    fn title(
        &self,
        definition: &Map<String, Value>,
        place: &str,
    ) -> Result<Option<String>, String> {
        let title = self
            .properties
            .get("title")
            .or_else(|| definition.get("title"));
        Ok(match title {
            Some(Value::Null | Value::Bool(false)) => None,
            Some(title) => Some(title_text(title).ok_or_else(|| {
                format!("{place}: the title of a facet must be a string or an array of strings")
            })?),
            None if !self.has_default_title => None,
            None => self.titles.title(definition, None),
        })
    }

    fn build(
        &self,
        definition: &Map<String, Value>,
        labels: &[String],
        place: &str,
    ) -> Result<VegaFacetHeader, String> {
        let title = self
            .title(definition, place)?
            .filter(|title| !title.is_empty() && !self.is_removed);
        let title = title
            .map(|title| self.text("title", vec![title], TITLE_FONT_SIZE, Some("bold"), place))
            .transpose()?;
        // A label takes one line, whatever the data holds.
        let labels = labels.iter().map(|label| label.replace('\n', " "));
        let labels = labels.collect();
        let has_labels = match self.properties.get("labels") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(labels)) => *labels,
            Some(_) => return Err(format!("{place}.header.labels must be a boolean")),
        };
        if let Some(kind) = self
            .properties
            .get("formatType")
            .filter(|kind| !(kind.is_null() || matches!(kind.as_str(), Some("number" | "time"))))
        {
            return Err(format!(
                "{place}.header.formatType {} is not supported",
                bounded_error_fragment(&kind.to_string())
            ));
        }
        Ok(VegaFacetHeader {
            title,
            label: self.text("label", labels, LABEL_FONT_SIZE, None, place)?,
            has_labels: has_labels && !self.is_removed,
        })
    }

    fn text(
        &self,
        part: &str,
        texts: Vec<String>,
        font_size: f64,
        font_weight: Option<&str>,
        place: &str,
    ) -> Result<VegaHeaderText, String> {
        let mut properties = self.properties.clone();
        properties.retain(|_, value| !value.is_null());
        let read = super::axis::Reader {
            properties: &properties,
            path: format!("{place}.header"),
        };
        let key = |name: &str| format!("{part}{name}");
        let orient = read.read(&key("Orient"), "top, bottom, left or right", |value| {
            Some(match value.as_str()? {
                "top" => VegaHeaderOrient::Top,
                "bottom" => VegaHeaderOrient::Bottom,
                "left" => VegaHeaderOrient::Left,
                "right" => VegaHeaderOrient::Right,
                _ => return None,
            })
        })?;
        let anchor = read.read(&key("Anchor"), "start, middle or end", |value| {
            Some(match value.as_str()? {
                "start" => ChartJsTitleAlign::Start,
                "middle" => ChartJsTitleAlign::Center,
                "end" => ChartJsTitleAlign::End,
                _ => return None,
            })
        })?;
        let weight = read.weight(&key("FontWeight"))?;
        Ok(VegaHeaderText {
            texts,
            line_height: read.number(&key("LineHeight"))?,
            orient,
            anchor: anchor.unwrap_or(ChartJsTitleAlign::Center),
            angle: read
                .number(&key("Angle"))?
                // Vega-Lite looks up how to align the labels before it normalizes the angle.
                .map(|angle| match part {
                    "title" => angle.rem_euclid(360.0),
                    _ => angle,
                }),
            align: read.align(&key("Align"))?,
            baseline: read.baseline(&key("Baseline"))?,
            color: read
                .color(&key("Color"))?
                .unwrap_or(super::axis_defaults::BLACK),
            font_size: read.font_size(&key("FontSize"))?.unwrap_or(font_size),
            font_family: read.text(&key("Font"))?,
            font_weight: weight.or_else(|| font_weight.map(str::to_owned)),
            font_style: read.text(&key("FontStyle"))?,
            limit: read.length(&key("Limit"))?.unwrap_or(0.0),
            padding: read.number(&key("Padding"))?.unwrap_or(HEADER_PADDING),
        })
    }
}
