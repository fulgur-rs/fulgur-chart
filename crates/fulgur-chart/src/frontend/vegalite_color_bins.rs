//! Colors of the bins of a field (`encoding.color.bin`).
//!
//! Vega-Lite gives each bin one color, also those without a record. The starts of the bins
//! become a column, and the channel one of numbers with a scale of classes, before anything
//! else reads them. The name of the column says that it holds bins, and which ones.

use super::bin::{BinParams, Bins};
use super::expr::{JSON_FIELD_BYTES, Meter};
use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Value};
use std::collections::HashSet;

/// Starts the name of a column of bins. What tells them apart follows, up to a colon.
const PREFIX: &str = "\u{1}bin:";

/// The key of a color scale for the numbers where its bins begin, and the end of the last one.
pub(super) const EDGES_KEY: &str = "\u{0}bins";

/// Vega-Lite's default `maxbins` for colors.
const DEFAULT_MAXBINS: f64 = 6.0;

/// The most bins that a legend can show.
const MAX_BINS: usize = 1_000;

/// Compositions nested deeper are errors of their own.
const MAX_DEPTH: usize = 64;

/// The work of finding the bin of a number.
const RECORD_WORK: usize = 4;

/// Longer than what tells bins apart.
const MAX_BINS_NAME: usize = 128;

/// The field of the data behind a column of bins.
pub(super) fn source(name: &str) -> Option<&str> {
    Some(name.strip_prefix(PREFIX)?.split_once(':')?.1)
}

/// Whether `field` is a column of bins.
pub(in crate::frontend) fn is_bins(field: &str) -> bool {
    source(field).is_some()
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

/// Turn the bins that color marks into columns of numbers.
pub(super) fn write_color_bins(spec: &mut Value) -> Result<(), String> {
    let mut paths = Vec::new();
    collect(spec, &mut Vec::new(), &mut paths);
    let meter = Meter::new();
    let mut written = HashSet::new();
    for path in paths {
        write_view(spec, &path, &mut written, &meter)?;
    }
    Ok(())
}

/// The paths of the views, or layers of them, with a `color.bin`.
fn collect(view: &Value, path: &mut Vec<String>, found: &mut Vec<Vec<String>>) {
    let depth = path.len();
    if depth > 2 * MAX_DEPTH {
        return;
    }
    let color = view.get("encoding").and_then(|all| all.get("color"));
    if color.is_some_and(|color| color.get("bin").is_some()) {
        found.push(path.clone());
    }
    for key in ["layer", "hconcat", "vconcat", "concat", "spec"] {
        match view.get(key) {
            Some(Value::Array(children)) => {
                for (index, child) in children.iter().enumerate() {
                    path.extend([key.to_owned(), index.to_string()]);
                    collect(child, path, found);
                    path.truncate(depth);
                }
            }
            Some(child) => {
                path.push(key.to_owned());
                collect(child, path, found);
                path.truncate(depth);
            }
            None => {}
        }
    }
}

/// The parameters of `bin`. Without any, the channel has no bins to make: Vega-Lite takes a
/// color for data that comes in bins like any other number.
fn read_params(bin: &Value, path: &str) -> Result<Option<BinParams>, String> {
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
        Value::Bool(true) => BinParams::parse(&Map::new(), path, DEFAULT_MAXBINS).map(Some),
        Value::Object(params) => BinParams::parse(params, path, DEFAULT_MAXBINS).map(Some),
        _ => Err(format!(
            "{path}.bin must be a boolean, \"binned\", or an object"
        )),
    }
}

/// `written` holds the columns that the tables have already.
fn write_view(
    spec: &mut Value,
    path: &[String],
    written: &mut HashSet<(Vec<String>, String)>,
    meter: &Meter,
) -> Result<(), String> {
    const PATH: &str = "encoding.color";
    let is_map = super::bin::value_at_path(spec, path)
        .and_then(|view| super::read_mark_name(view.as_object()?))
        == Some("geoshape");
    let color = super::bin::object_at_path_mut(spec, path)
        .and_then(|view| view.get_mut("encoding")?.get_mut("color")?.as_object_mut());
    let Some(color) = color else {
        return Ok(());
    };
    let bin = color.remove("bin").unwrap_or_default();
    let params = read_params(&bin, PATH)?;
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
    match color.get("type").and_then(Value::as_str) {
        None | Some("quantitative") => {}
        Some(other) => {
            return Err(format!(
                "{PATH}.type {} with bin is not supported yet",
                bounded_error_fragment(other)
            ));
        }
    }
    let Some(params) = params else {
        color.insert("type".to_owned(), "quantitative".into());
        write_color(spec, path, color);
        return Ok(());
    };
    let field = color
        .get("field")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{PATH}.bin requires a field"))?
        .to_owned();
    let tables = super::bin::view_tables(spec, path, "color");
    let bins = bins_of(spec, &tables, &params, &field, meter)?;
    let edges = edges(bins).ok_or_else(|| format!("{PATH}.bin makes more than {MAX_BINS} bins"))?;
    let name = format!("{PREFIX}{}/{}/{}:{field}", bins.start, bins.stop, bins.step);
    write_scale(&mut color, edges, PATH)?;
    color.insert("field".to_owned(), name.clone().into());
    color.insert("type".to_owned(), "quantitative".into());
    // The colors of bins do not turn around with it.
    color.remove("sort");

    // Vega has no color for what is below the bins or is missing, but keeps the records. They
    // come first, as numbers without a bin.
    let below = (bins.start - bins.step).min(bins.start.next_down());
    let below = below.max(f64::MIN);
    let missing = (below - bins.step).min(below.next_down()).max(f64::MIN);
    for owner in tables {
        let column = (owner, name.clone());
        if written.contains(&column) {
            continue;
        }
        if let Some(records) = super::bin::table_at(spec, &column.0) {
            meter.charge(records.len().saturating_mul(RECORD_WORK + name.len() / 16))?;
            meter.allocate(records.len().saturating_mul(JSON_FIELD_BYTES + name.len()))?;
            // The parser of the mark reports a field that no record has.
            let has_field = records.iter().any(|record| record.get(&field).is_some());
            for record in records.iter_mut().filter_map(Value::as_object_mut) {
                if has_field {
                    let value = super::bin::bin_value(record, &field)?;
                    let start = match value {
                        Some(value) => match bins.bin_start(value) {
                            Some(start) => start,
                            None if value < bins.start => below,
                            // Vega gives these the color of the first bin.
                            None => bins.stop,
                        },
                        None => missing,
                    };
                    record.insert(name.clone(), start.into());
                }
            }
        }
        written.insert(column);
    }
    write_color(spec, path, color);
    Ok(())
}

fn write_color(spec: &mut Value, path: &[String], color: Map<String, Value>) {
    let encoding = super::bin::object_at_path_mut(spec, path)
        .and_then(|view| view.get_mut("encoding")?.as_object_mut());
    if let Some(encoding) = encoding {
        encoding.insert("color".to_owned(), Value::Object(color));
    }
}

/// The bins of `field` in the `tables` of the layers below a view. Vega-Lite makes them of the
/// data that the layers share, before their own filters. Without such data, each layer has bins
/// of its own.
fn bins_of(
    spec: &mut Value,
    tables: &[Vec<String>],
    params: &BinParams,
    field: &str,
    meter: &Meter,
) -> Result<Bins, String> {
    const PATH: &str = "encoding.color";
    let all = params.over(spec, tables, field, PATH)?;
    let mut whole = Vec::new();
    for table in tables {
        if params.over(spec, std::slice::from_ref(table), field, PATH)? == all {
            whole.push(table.clone());
        }
    }
    if whole.len() == tables.len() {
        return Ok(all);
    }
    let mut data = Vec::with_capacity(tables.len());
    for table in tables {
        data.push(super::bin::table_at(spec, table).map(std::mem::take));
    }
    let of = |table: &Vec<String>| {
        let index = tables.iter().position(|other| other == table)?;
        data[index].as_deref()
    };
    let mut is_shared = Ok(false);
    if let Some(source) = whole.first().and_then(of) {
        is_shared = holds_all(source, data.iter().flatten(), meter);
    }
    for (table, records) in tables.iter().zip(data) {
        if let (Some(place), Some(records)) = (super::bin::table_at(spec, table), records) {
            *place = records;
        }
    }
    match is_shared? {
        true => Ok(all),
        false => Err(format!(
            "{PATH}.bin makes different bins in the layers: give it a step and an extent"
        )),
    }
}

/// Whether the records of all `tables` come from `source`, as after a filter.
fn holds_all<'a>(
    source: &[Value],
    tables: impl Iterator<Item = &'a Vec<Value>>,
    meter: &Meter,
) -> Result<bool, String> {
    let names = |records: &[Value]| -> HashSet<String> {
        let records = records.iter().filter_map(Value::as_object);
        records.flat_map(|record| record.keys().cloned()).collect()
    };
    let own = names(source);
    for records in tables {
        // Each layer has only the columns that it reads.
        let mut shared: Vec<String> = names(records).intersection(&own).cloned().collect();
        shared.retain(|name| !name.starts_with('\u{1}'));
        let key = |record: &Value| -> Result<String, String> {
            let values: Vec<_> = shared.iter().map(|name| record.get(name)).collect();
            let key = serde_json::to_string(&values).map_err(|error| error.to_string())?;
            meter.charge(RECORD_WORK + key.len() / 8)?;
            meter.allocate(key.len())?;
            Ok(key)
        };
        let known = source.iter().map(key).collect::<Result<HashSet<_>, _>>()?;
        for record in records {
            if !known.contains(&key(record)?) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Where the bins begin, and the end of the last one.
fn edges(bins: Bins) -> Option<Vec<f64>> {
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
