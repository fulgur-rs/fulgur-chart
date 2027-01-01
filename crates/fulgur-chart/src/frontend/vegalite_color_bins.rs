//! Colors of the bins of a field (`encoding.color.bin`).
//!
//! Vega-Lite gives each bin one color, also those without a record. The starts of the bins
//! become a column, and the channel one of numbers with a scale of classes, before anything
//! else reads them. The name of the column says that it holds bins, and which ones.
//!
//! With a discrete type, the bins with a record are categories. The starts stay the values of
//! the field, which sort as numbers, and only the legend writes the names of the bins.

use super::bin::{BinParams, Bins};
use super::expr::{JSON_FIELD_BYTES, Meter, Record, V};
use super::transform::{access_path, split_access_path};
use super::transform_table::to_number;
use crate::d3format::NumberFormat;
use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

/// Starts the name of a column of bins. What tells them apart follows, up to a colon.
pub(super) const PREFIX: &str = "\u{1}bin:";

/// Follows [`PREFIX`] in the name of a column whose bins are categories.
const NAMES: &str = "names/";

/// The key of a color scale for the numbers where its bins begin, and the end of the last one.
pub(super) const EDGES_KEY: &str = "\u{0}bins";

/// The key of a layer with steps of its own for the columns that keep the numbers of its bins,
/// each with the extent of these.
const SOURCES_KEY: &str = "\u{0}bin sources";

const PATH: &str = "encoding.color";

/// Vega-Lite's default `maxbins` for colors.
const DEFAULT_MAXBINS: f64 = 6.0;

/// The most bins that a legend can show.
const MAX_BINS: usize = 1_000;

/// Compositions nested deeper are errors of their own.
const MAX_DEPTH: usize = 64;

/// The work of finding the bin of a number.
const RECORD_WORK: usize = 4;

/// Longer than what tells bins apart.
const MAX_BINS_NAME: usize = 1_200;

/// The field of the data behind a column of bins.
pub(super) fn source(name: &str) -> Option<&str> {
    Some(name.strip_prefix(PREFIX)?.split_once(':')?.1)
}

/// Whether `field` is a column of bins.
pub(in crate::frontend) fn is_bins(field: &str) -> bool {
    source(field).is_some()
}

/// The bins that are the categories of a discrete scale.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Categories {
    /// The length of each.
    pub(super) step: f64,
    /// What else has to be the same for Vega to keep their order in a scale that views share:
    /// the parameters of the bins, the field and the sort.
    order: (String, String, Option<Value>),
}

impl Categories {
    /// The bins behind a color `channel`, if they are categories.
    pub(super) fn of(channel: &Value) -> Option<Self> {
        let name = channel.get("field")?.as_str()?.strip_prefix(PREFIX)?;
        let (bins, field) = name.split_once(':')?;
        let bins = bins.strip_prefix(NAMES)?;
        let sort = channel.get("sort").filter(|sort| *sort != "ascending");
        Some(Self {
            step: bins.rsplit('/').next()?.parse().ok()?,
            order: (
                bins.split('/').next()?.to_owned(),
                field.to_owned(),
                sort.cloned(),
            ),
        })
    }
}

/// Vega's name of the bin that begins at `start`.
pub(super) fn category_label(start: f64, step: f64, format: Option<&NumberFormat>) -> String {
    let plain = NumberFormat::parse("").ok();
    let write = |number: f64| match format.or(plain.as_ref()) {
        Some(format) => format.format(number),
        None => number.to_string(),
    };
    let (start, end) = (write(start), write(start + step));
    format!("{start} \u{2013} {end}")
}

/// Write the fields of the data in an error, in place of the columns of bins.
pub(super) fn name_fields(error: String) -> String {
    let mut pieces = error.split(PREFIX);
    let mut named = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        let colon = piece
            .bytes()
            .take(MAX_BINS_NAME)
            .position(|byte| byte == b':');
        named.push_str(colon.map_or(piece, |colon| &piece[colon + 1..]));
    }
    named
}

/// Turn the bins that color marks into columns of numbers. `format` is `config.numberFormat`.
pub(super) fn write_color_bins(
    spec: &mut Value,
    format: Option<&NumberFormat>,
) -> Result<(), String> {
    let mut paths = Vec::new();
    collect(spec, ["color", "bin"], &mut Vec::new(), &mut paths);
    let meter = Meter::new();
    let mut written = HashMap::new();
    let mut names = Names {
        format,
        starts: HashMap::new(),
    };
    for path in paths {
        write_view(spec, &path, &mut names, &mut written, &meter)?;
    }
    unmark(spec, 0);
    Ok(())
}

/// The paths of the views, or layers of them, whose `channel` has a `key`.
pub(super) fn collect(
    view: &Value,
    [channel, key]: [&str; 2],
    path: &mut Vec<String>,
    found: &mut Vec<Vec<String>>,
) {
    let depth = path.len();
    if depth > 2 * MAX_DEPTH {
        return;
    }
    let definition = view.get("encoding").and_then(|all| all.get(channel));
    if definition.is_some_and(|definition| definition.get(key).is_some()) {
        found.push(path.clone());
    }
    for views in ["layer", "hconcat", "vconcat", "concat", "spec"] {
        match view.get(views) {
            Some(Value::Array(children)) => {
                for (index, child) in children.iter().enumerate() {
                    path.extend([views.to_owned(), index.to_string()]);
                    collect(child, [channel, key], path, found);
                    path.truncate(depth);
                }
            }
            Some(child) => {
                path.push(views.to_owned());
                collect(child, [channel, key], path, found);
                path.truncate(depth);
            }
            None => {}
        }
    }
}

/// The parameters of `bin`. Without any, the channel has no bins to make: Vega-Lite takes a
/// color for data that comes in bins like any other number.
pub(super) fn read_params(
    bin: &Value,
    path: &str,
    maxbins: f64,
) -> Result<Option<BinParams>, String> {
    match bin {
        Value::Null | Value::Bool(false) => Ok(None),
        Value::String(binned) if binned == "binned" => Ok(None),
        Value::Object(params) if params.get("binned") == Some(&Value::Bool(true)) => {
            match params.keys().find(|key| *key != "binned") {
                None => Ok(None),
                Some(key) => Err(format!(
                    "{path}.bin.{} is not supported with binned: true",
                    bounded_error_fragment(key)
                )),
            }
        }
        Value::Bool(true) => BinParams::parse(&Map::new(), path, maxbins).map(Some),
        Value::Object(params) => BinParams::parse(params, path, maxbins).map(Some),
        _ => Err(format!(
            "{path}.bin must be a boolean, \"binned\", or an object"
        )),
    }
}

/// `written` holds the columns that the tables have already, and their bins and whether some
/// of these have one name.
fn write_view(
    spec: &mut Value,
    path: &[String],
    names: &mut Names<'_>,
    written: &mut HashMap<(Vec<String>, String), (Bins, bool)>,
    meter: &Meter,
) -> Result<(), String> {
    let is_map = super::bin::value_at_path(spec, path)
        .and_then(|view| super::read_mark_name(view.as_object()?))
        == Some("geoshape");
    let color = super::bin::object_at_path_mut(spec, path)
        .and_then(|view| view.get_mut("encoding")?.get_mut("color")?.as_object_mut());
    let Some(color) = color else {
        return Ok(());
    };
    let bin = color.remove("bin").unwrap_or_default();
    let params = read_params(&bin, PATH, DEFAULT_MAXBINS)?;
    if matches!(bin, Value::Null | Value::Bool(false)) {
        return Ok(());
    }
    if is_map {
        return Err(format!("{PATH}.bin is not supported on geoshape marks yet"));
    }
    let mut color = color.clone();
    for key in ["aggregate", "timeUnit"] {
        if color.get(key).is_some_and(|value| !value.is_null()) {
            return Err(format!("{PATH}.bin with {key} is not supported yet"));
        }
    }
    let is_discrete = match color.get("type").and_then(Value::as_str) {
        None | Some("quantitative") => false,
        Some("ordinal" | "nominal") => true,
        Some(other) => {
            return Err(format!(
                "{PATH}.type {} with bin is not supported yet",
                bounded_error_fragment(other)
            ));
        }
    };
    let Some(params) = params else {
        if color.contains_key("field") && !is_discrete {
            color.insert("type".to_owned(), "quantitative".into());
        }
        write_color(spec, path, color);
        return Ok(());
    };
    let field = color
        .get("field")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{PATH}.bin requires a field"))?
        .to_owned();
    let tables = super::bin::view_tables(spec, path, "color");
    let mut sources = Vec::with_capacity(tables.len());
    for owner in tables {
        let (bins, column) = source_of(spec, &owner, &params, &field, PATH)?;
        sources.push((owner, bins, column));
    }
    // Layers with other data have bins of their own, but take the colors of the first ones.
    let bins = match sources.first() {
        Some((_, bins, _)) => *bins,
        None => params.over_extent(None, &field, PATH)?,
    };
    let edges = edges(bins).ok_or_else(|| format!("{PATH}.bin makes more than {MAX_BINS} bins"))?;
    let name = if is_discrete {
        // Views whose bins have other ends can still share their categories.
        let mut hasher = DefaultHasher::new();
        format!("{params:?}").hash(&mut hasher);
        sorted_by(spec, path, &color).hash(&mut hasher);
        format!("{PREFIX}{NAMES}{:x}/{}:{field}", hasher.finish(), bins.step)
    } else {
        format!("{PREFIX}{}/{}/{}:{field}", bins.start, bins.stop, bins.step)
    };
    if is_discrete {
        check_categories(spec, path, &color)?;
        // Vega-Lite orders the bins also without a sort.
        if color.get("sort").is_some_and(Value::is_null) {
            color.remove("sort");
        }
        if sources.iter().any(|(_, own, _)| own.step != bins.step) {
            return Err(format!(
                "{PATH}.bin makes bins of different lengths in layers with other data: give it \
                 a step"
            ));
        }
    } else {
        write_scale(&mut color, edges, PATH)?;
        color.insert("type".to_owned(), "quantitative".into());
        // The colors of bins do not turn around with it.
        color.remove("sort");
    }
    color.insert("field".to_owned(), name.clone().into());

    for (owner, own, numbers) in sources {
        // Vega has no color for what is below the bins or is missing, but keeps the records.
        // They come first, as numbers without a bin.
        let start = own.start.min(bins.start);
        let below = (start - bins.step).min(start.next_down()).max(f64::MIN);
        let missing = (below - bins.step).min(below.next_down()).max(f64::MIN);
        if !(missing < below && below < start) {
            return Err(format!("{PATH}.bin is too close to the smallest number"));
        }
        let column = (owner, name.clone());
        if let Some((known, is_joined)) = written.get(&column) {
            if *known != own {
                return Err(format!(
                    "{PATH}.bin makes different bins in layers that share their data: give it \
                     a step and an extent"
                ));
            }
            if *is_joined {
                check_joined(spec, path)?;
            }
            continue;
        }
        let mut known = HashMap::new();
        if let Some(records) = super::bin::table_at(spec, &column.0) {
            meter.charge(records.len().saturating_mul(RECORD_WORK + name.len() / 16))?;
            meter.allocate(records.len().saturating_mul(JSON_FIELD_BYTES + name.len()))?;
            // The parser of the mark reports a field that no record has.
            let has_field = records.iter().any(|record| record.get(&numbers).is_some());
            if !has_field && numbers != field && !records.is_empty() {
                return Err(format!(
                    "{PATH}.bin of field {} is not supported after a transform of the layer \
                     that makes new records",
                    bounded_error_fragment(&field)
                ));
            }
            for record in records.iter_mut().filter_map(Value::as_object_mut) {
                if has_field {
                    let value = super::bin::bin_value(record, &numbers)?;
                    let start = match value {
                        _ if is_discrete => {
                            let start =
                                value.map(|value| names.category(own, value, &mut known, meter));
                            record.insert(name.clone(), start.transpose()?.into());
                            continue;
                        }
                        Some(value) => match own.bin_start(value) {
                            Some(start) => start,
                            None if value < own.start => below,
                            // Vega gives these the color of the first bin.
                            None => own.stop.max(bins.stop),
                        },
                        None => missing,
                    };
                    record.insert(name.clone(), start.into());
                }
                if numbers != field {
                    record.shift_remove(&numbers);
                }
            }
        }
        let mut categories = HashSet::with_capacity(known.len());
        let is_joined = !known
            .into_values()
            .all(|category: f64| categories.insert(category.to_bits()));
        if is_joined {
            check_joined(spec, path)?;
        }
        written.insert(column, (own, is_joined));
    }
    write_color(spec, path, color);
    Ok(())
}

/// Reject what Vega-Lite takes for the names of the bins, and the marks that do not color by
/// them: areas have a color for no bin at all, and those of several parts one for numbers.
fn check_categories(
    spec: &mut Value,
    path: &[String],
    color: &Map<String, Value>,
) -> Result<(), String> {
    if color.get("sort").is_some_and(Value::is_array) {
        return Err(format!("{PATH}.sort must not be an array on bins"));
    }
    match color.get("scale") {
        None => {}
        Some(Value::Object(scale)) => {
            if scale.get("domain").is_some_and(|domain| !domain.is_null()) {
                return Err(format!("{PATH}.scale.domain is not supported on bins yet"));
            }
            let kind = scale.get("type").filter(|kind| !kind.is_null());
            if kind.is_some_and(|kind| kind != "ordinal") {
                return Err(format!(
                    "{PATH}.scale.type must be \"ordinal\" on bins of a discrete type"
                ));
            }
        }
        Some(_) => return Err(format!("{PATH}.scale must be an object on bins")),
    }
    for key in ["values", "format"] {
        let legend = color.get("legend").and_then(|legend| legend.get(key));
        if legend.is_some_and(|value| !value.is_null()) {
            return Err(format!(
                "{PATH}.legend.{key} is not supported yet on dates and bins"
            ));
        }
    }
    match has_mark(spec, path, &["area", "boxplot", "errorbar", "errorband"]) {
        Some(mark) => Err(format!(
            "{PATH}.bin of a discrete type is not supported on {mark} marks yet"
        )),
        None => Ok(()),
    }
}

/// The field of the channel that a color of the view at `path` sorts by, and its aggregate.
fn sorted_by(spec: &Value, path: &[String], color: &Map<String, Value>) -> [Option<String>; 2] {
    let by = match color.get("sort") {
        Some(Value::String(sort)) => Some(sort.strip_prefix('-').unwrap_or(sort)),
        sort => sort.and_then(|sort| sort.get("encoding")?.as_str()),
    };
    // A layer inherits the channels that it does not have.
    let channel = by.and_then(|by| {
        (0..=path.len()).rev().find_map(|end| {
            let view = super::bin::value_at_path(spec, &path[..end])?;
            view.get("encoding")?.get(by)
        })
    });
    ["field", "aggregate"].map(|key| Some(channel?.get(key)?.to_string()))
}

/// The first of `marks` that takes its color from the view at `path`.
fn has_mark<'a>(spec: &'a Value, path: &[String], marks: &[&str]) -> Option<&'a str> {
    let mut leaves = Vec::new();
    let view = super::bin::value_at_path(spec, path)?;
    super::bin::inheriting_leaves(view, "color", &mut path.to_vec(), &mut leaves);
    leaves.iter().find_map(|leaf| {
        let view = super::bin::value_at_path(spec, leaf)?.as_object()?;
        super::read_mark_name(view).filter(|mark| marks.contains(mark))
    })
}

/// Vega-Lite colors by the names of bins, but aggregates the records of each bin, and draws a
/// line through them.
fn check_joined(spec: &Value, path: &[String]) -> Result<(), String> {
    if aggregates(spec, path) || has_mark(spec, path, &["line", "trail"]).is_some() {
        return Err(format!(
            "{PATH}.bin of a discrete type needs a config.numberFormat that tells its bins \
             apart on lines, trails and aggregates"
        ));
    }
    Ok(())
}

/// Whether a view at `path` or in it, or one around it, aggregates.
fn aggregates(spec: &Value, path: &[String]) -> bool {
    fn has_aggregate(view: &Value) -> bool {
        let channels = view.get("encoding").and_then(Value::as_object);
        channels.is_some_and(|channels| channels.values().any(super::is_aggregate))
    }
    fn holds_aggregate(view: &Value, depth: usize) -> bool {
        let layers = view.get("layer").and_then(Value::as_array);
        depth > MAX_DEPTH
            || has_aggregate(view)
            || layers
                .is_some_and(|layers| layers.iter().any(|layer| holds_aggregate(layer, depth + 1)))
    }
    (0..path.len())
        .filter_map(|end| super::bin::value_at_path(spec, &path[..end]))
        .any(has_aggregate)
        || super::bin::value_at_path(spec, path).is_some_and(|view| holds_aggregate(view, 0))
}

/// The names of bins that are categories. Vega-Lite makes one category of the bins with one
/// name, which are also the same bins of tables that count them from elsewhere.
struct Names<'a> {
    format: Option<&'a NumberFormat>,
    /// The start that stands for a name, with the bits of the step.
    starts: HashMap<(u64, String), f64>,
}

impl Names<'_> {
    /// The category of the bin of `value`. `known` has those of the bins of this table.
    fn category(
        &mut self,
        bins: Bins,
        value: f64,
        known: &mut HashMap<u64, f64>,
        meter: &Meter,
    ) -> Result<f64, String> {
        let start = bins.bin_start(value).ok_or_else(|| {
            format!("{PATH}.bin of a discrete type needs an extent that holds every number")
        })?;
        if let Some(start) = known.get(&start.to_bits()) {
            return Ok(*start);
        }
        meter.charge_digits(start)?;
        meter.charge_digits(start + bins.step)?;
        let name = category_label(start, bins.step, self.format);
        meter.allocate(JSON_FIELD_BYTES + name.len())?;
        let key = (bins.step.to_bits(), name);
        let category = *self.starts.entry(key).or_insert(start);
        known.insert(start.to_bits(), category);
        Ok(category)
    }
}

fn write_color(spec: &mut Value, path: &[String], color: Map<String, Value>) {
    let encoding = super::bin::object_at_path_mut(spec, path)
        .and_then(|view| view.get_mut("encoding")?.as_object_mut());
    if let Some(encoding) = encoding {
        encoding.insert("color".to_owned(), Value::Object(color));
    }
}

/// The numbers that the bins of `field` in the table at `owner` cover, and the column of these
/// numbers. A layer with steps has kept both from before the steps.
pub(super) fn source_of(
    spec: &mut Value,
    owner: &[String],
    params: &BinParams,
    field: &str,
    path: &str,
) -> Result<(Bins, String), String> {
    let kept = super::bin::value_at_path(spec, owner)
        .and_then(|view| view.get(SOURCES_KEY)?.as_object())
        .map(|sources| sources.get(&numbers_column(field)).cloned());
    match kept {
        None => {
            let bins = params.over(spec, &[owner.to_vec()], field, path)?;
            Ok((bins, field.to_owned()))
        }
        Some(Some(extent)) => {
            let end = |index: usize| extent.get(index).and_then(Value::as_f64);
            let bins = params.over_extent(end(0).zip(end(1)), field, path)?;
            Ok((bins, numbers_column(field)))
        }
        Some(None) => Err(format!(
            "{path}.bin of field {} is not supported in a layer with transforms yet",
            bounded_error_fragment(field)
        )),
    }
}

/// The column that keeps the numbers of `field` as they are before the steps of a layer.
fn numbers_column(field: &str) -> String {
    format!("\u{1}numbers:{field}")
}

/// Give colors with a `bin` their type, and mark the layers whose own steps would change what
/// these bins see: Vega-Lite bins the numbers of a layer before its own `transform`. The steps
/// then keep the numbers with [`keep_numbers`].
pub(super) fn mark_layers(spec: &mut Value) {
    mark_views(spec, &Map::new(), false, 0);
}

fn mark_views(view: &mut Value, shared: &Map<String, Value>, in_layer: bool, depth: usize) {
    let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    let makes_bins = |color: &Value| {
        let bin = color.get("bin").unwrap_or(&Value::Null);
        !matches!(read_params(bin, PATH, DEFAULT_MAXBINS), Ok(None))
    };
    let mut own = view.get_mut("encoding").and_then(Value::as_object_mut);
    let mut colors = shared.clone();
    let channels = ["color", "fill", "stroke"];
    for channel in channels.into_iter().chain(super::channels::NUMBER_CHANNELS) {
        if let Some(definition) = own.as_mut().and_then(|own| own.get_mut(channel)) {
            // The texts that spell numbers are read for numbers only.
            if makes_bins(definition)
                && let Some(color) = definition.as_object_mut()
                && color.contains_key("field")
                && color.get("type").is_none_or(Value::is_null)
            {
                color.insert("type".to_owned(), "quantitative".into());
            }
            colors.insert(channel.to_owned(), definition.clone());
        }
    }
    let has_steps = |view: &Map<String, Value>| {
        let steps = view.get("transform").and_then(Value::as_array);
        steps.is_some_and(|steps| !steps.is_empty())
    };
    let is_unit = view.contains_key("mark") && !has_overlay(view);
    if in_layer && is_unit && has_steps(view) {
        let fields = colors.values().filter(|color| makes_bins(color));
        let fields = fields.filter_map(|color| color.get("field")?.as_str());
        let sources: Map<_, _> = fields
            .map(|field| (numbers_column(field), Value::Null))
            .collect();
        if !sources.is_empty() {
            view.insert(SOURCES_KEY.to_owned(), sources.into());
        }
    }
    for key in super::mark_config::VIEWS {
        let shared = if key == "layer" { &colors } else { &Map::new() };
        match view.get_mut(key) {
            Some(Value::Array(children)) => {
                for child in children {
                    mark_views(child, shared, key == "layer", depth + 1);
                }
            }
            Some(child) => mark_views(child, shared, false, depth + 1),
            None => {}
        }
    }
}

/// Whether points or lines lie over the path of a unit view. Vega-Lite makes layers of the
/// two, and then the steps belong to what is around these layers.
fn has_overlay(view: &Map<String, Value>) -> bool {
    let overlays: &[&str] = match super::read_mark_name(view) {
        Some("line") => &["point"],
        Some("area") => &["point", "line"],
        _ => &[],
    };
    let is_set = |key: &&str| {
        let overlay = view.get("mark").and_then(|mark| mark.get(*key));
        !matches!(overlay, None | Some(Value::Null | Value::Bool(false)))
    };
    overlays.iter().any(is_set)
}

/// Keep the numbers for the bins of a view that [`mark_layers`] has marked, and their extent.
pub(super) fn keep_numbers(
    view: &mut Map<String, Value>,
    records: &mut [Record],
    meter: &Meter,
) -> Result<(), String> {
    let Some(sources) = view.get_mut(SOURCES_KEY).and_then(Value::as_object_mut) else {
        return Ok(());
    };
    for (column, extent) in sources {
        let field = column.split_once(':').map_or("", |(_, field)| field);
        let access = split_access_path(field)?;
        let name: Rc<str> = column.as_str().into();
        let mut ends: Option<(f64, f64)> = None;
        for record in records.iter_mut() {
            meter.charge(RECORD_WORK + column.len() / 8)?;
            let value = access_path(record, &access, meter)?;
            let number = to_number(&value, meter)?.filter(|number| number.is_finite());
            if let Some(number) = number {
                let (min, max) = ends.unwrap_or((number, number));
                ends = Some((min.min(number), max.max(number)));
            }
            let kept = number.map_or(V::Null, V::Num);
            record.set(&name, kept, false, meter)?;
        }
        if let Some((min, max)) = ends {
            *extent = vec![min, max].into();
        }
    }
    Ok(())
}

/// Take the marks of [`mark_layers`] out.
fn unmark(view: &mut Value, depth: usize) {
    let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    view.shift_remove(SOURCES_KEY);
    for key in super::mark_config::VIEWS {
        match view.get_mut(key) {
            Some(Value::Array(children)) => {
                children
                    .iter_mut()
                    .for_each(|child| unmark(child, depth + 1));
            }
            Some(child) => unmark(child, depth + 1),
            None => {}
        }
    }
}

/// Where the bins begin, and the end of the last one.
pub(super) fn edges(bins: Bins) -> Option<Vec<f64>> {
    let count = ((bins.stop - bins.start) / bins.step).round().max(1.0);
    (count <= MAX_BINS as f64).then(|| {
        (0..=count as usize)
            .map(|index| bins.start + bins.step * index as f64)
            .collect()
    })
}

/// Make the scale one of classes. Few options mean something on it.
fn write_scale(color: &mut Map<String, Value>, edges: Vec<f64>, path: &str) -> Result<(), String> {
    let scale = color
        .entry("scale")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(scale) = scale.as_object_mut() else {
        return Err(format!("{path}.scale must be an object on bins"));
    };
    scale.retain(|_, value| !value.is_null());
    if scale.get("type").is_some_and(|kind| kind != "bin-ordinal") {
        return Err(format!(
            "{path}.scale.type must be \"bin-ordinal\" on bins for now"
        ));
    }
    const KEYS: [&str; 5] = ["type", "scheme", "range", "reverse", "interpolate"];
    if let Some(key) = scale.keys().find(|key| !KEYS.contains(&key.as_str())) {
        return Err(format!(
            "{path}.scale.{} is not supported on bins yet",
            bounded_error_fragment(key)
        ));
    }
    scale.insert("type".to_owned(), "bin-ordinal".into());
    scale.insert(EDGES_KEY.to_owned(), edges.into());
    Ok(())
}
