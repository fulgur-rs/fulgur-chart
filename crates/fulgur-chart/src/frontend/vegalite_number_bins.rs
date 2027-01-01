//! Bins of the numbers that set sizes, opacities, line widths and angles (`size.bin`, ...).
//!
//! Vega-Lite scales the middle of each bin as it does other numbers, over a domain from the
//! first bin to the last, and lists the bins in the legend. The middles become a column, and
//! the scale gets the domain and the edges, before anything else reads the channel.

use super::bin::Bins;
use super::channels::{NUMBER_CHANNELS, RANGED, drawn_mark, takes_field};
use super::color_bins::{EDGES_KEY, PREFIX, read_params, source_of};
use super::expr::{JSON_FIELD_BYTES, Meter};
use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

/// Vega-Lite's default `maxbins` for these channels, and for angles.
const MAXBINS: (f64, f64) = (6.0, 10.0);

/// Follows [`PREFIX`] in the name of a column of middles.
const MIDDLES: &str = "middle/";

/// The field behind a column of middles, or `field` itself.
pub(super) fn source(field: &str) -> &str {
    field
        .strip_prefix(PREFIX)
        .and_then(|name| name.strip_prefix(MIDDLES))
        .and_then(|name| Some(name.split_once(':')?.1))
        .unwrap_or(field)
}

/// The key of a scale whose domain is that of its bins, and not a given one.
pub(super) const ENDS_KEY: &str = "\u{0}bin ends";

/// The work of finding the bin of a number.
const RECORD_WORK: usize = 4;

/// Turn the bins of the channels of numbers into columns of their middles.
pub(super) fn write_number_bins(spec: &mut Value) -> Result<(), String> {
    let meter = Meter::new();
    // The columns, with whether they hold any number.
    let mut written = HashMap::new();
    for channel in NUMBER_CHANNELS {
        let collect = |spec: &Value, key: &str| {
            let mut paths = Vec::new();
            super::color_bins::collect(spec, [channel, key], &mut Vec::new(), &mut paths);
            paths
        };
        for path in collect(spec, "sort") {
            reverse_sorted(spec, &path, channel)?;
        }
        for path in collect(spec, "bin") {
            write_view(spec, &path, channel, &mut written, &meter)?;
        }
    }
    Ok(())
}

/// `sort: "descending"` turns the scale of numbers around, unless `scale.reverse` decides.
fn reverse_sorted(spec: &mut Value, view: &[String], channel: &str) -> Result<(), String> {
    // The other marks report it.
    if check_marks(spec, view, channel, true).is_err() {
        return Ok(());
    }
    let definition = super::bin::object_at_path_mut(spec, view)
        .and_then(|view| view.get_mut("encoding")?.get_mut(channel)?.as_object_mut());
    let Some(definition) = definition.filter(|own| own.get("value").is_none()) else {
        return Ok(());
    };
    let is_reversed = match definition.shift_remove("sort") {
        None | Some(Value::Null) => false,
        // No other order means anything to a scale of numbers.
        Some(sort) => sort == "descending",
    };
    if is_reversed {
        let scale = definition
            .entry("scale")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(scale) = scale.as_object_mut()
            && scale.get("reverse").is_none_or(Value::is_null)
        {
            scale.insert("reverse".to_owned(), true.into());
        }
    }
    Ok(())
}

fn write_view(
    spec: &mut Value,
    view: &[String],
    channel: &str,
    written: &mut HashMap<(Vec<String>, String), bool>,
    meter: &Meter,
) -> Result<(), String> {
    let path = format!("encoding.{channel}");
    let definition = super::bin::object_at_path_mut(spec, view)
        .and_then(|view| view.get_mut("encoding")?.get_mut(channel)?.as_object_mut());
    let Some(definition) = definition else {
        return Ok(());
    };
    let bin = definition.get("bin").cloned().unwrap_or_default();
    let maxbins = if channel == "angle" {
        MAXBINS.1
    } else {
        MAXBINS.0
    };
    // Data that comes in bins is scaled like any other.
    let params = read_params(&bin, &path, maxbins)?;
    if params.is_none() && !matches!(bin, Value::Null | Value::Bool(false)) {
        check_marks(spec, view, channel, false)?;
    }
    let definition = super::bin::object_at_path_mut(spec, view)
        .and_then(|view| view.get_mut("encoding")?.get_mut(channel)?.as_object_mut());
    let Some(definition) = definition else {
        return Ok(());
    };
    definition.shift_remove("bin");
    let Some(params) = params else {
        return Ok(());
    };
    let mut definition = definition.clone();
    let mut has_numbers = params.has_extent();
    for key in ["aggregate", "timeUnit"] {
        if definition.get(key).is_some_and(|value| !value.is_null()) {
            return Err(format!("{path}.bin with {key} is not supported yet"));
        }
    }
    match definition.get("type").and_then(Value::as_str) {
        None | Some("quantitative") => {}
        Some(other) => {
            return Err(format!(
                "{path}.type {} with bin is not supported yet",
                bounded_error_fragment(other)
            ));
        }
    }
    let field = definition
        .get("field")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{path}.bin requires a field"))?
        .to_owned();
    check_marks(spec, view, channel, false)?;
    let tables = super::bin::view_tables(spec, view, channel);
    let mut sources = Vec::with_capacity(tables.len());
    for owner in tables {
        let (bins, column) = source_of(spec, &owner, &params, &field, &path)?;
        sources.push((owner, bins, column));
    }
    let bins = match sources.first() {
        Some((_, bins, _)) => *bins,
        None => params.over_extent(None, &field, &path)?,
    };
    if sources.iter().any(|(_, own, _)| *own != bins) {
        return Err(format!(
            "{path}.bin makes different bins in layers with other data: give it a step and an \
             extent"
        ));
    }
    write_scale(&mut definition, channel, bins, &path)?;
    let name = format!(
        "{PREFIX}{MIDDLES}{}/{}/{}:{field}",
        bins.start, bins.stop, bins.step
    );
    definition.insert("type".to_owned(), "quantitative".into());
    definition.insert("field".to_owned(), name.clone().into());
    for (owner, _, numbers) in sources {
        let has_middles = written.entry((owner.clone(), name.clone()));
        let has_middles = match has_middles {
            Entry::Occupied(known) => {
                has_numbers |= *known.get();
                continue;
            }
            Entry::Vacant(place) => place.insert(false),
        };
        let Some(records) = super::bin::table_at(spec, &owner) else {
            continue;
        };
        meter.charge(records.len().saturating_mul(RECORD_WORK + name.len() / 16))?;
        meter.allocate(records.len().saturating_mul(JSON_FIELD_BYTES + name.len()))?;
        // The parser of the mark reports a field that no record has.
        if !records.iter().any(|record| record.get(&numbers).is_some()) {
            continue;
        }
        for record in records.iter_mut().filter_map(Value::as_object_mut) {
            // Vega leaves out the records whose number is missing or beyond the bins.
            let number = super::bin::bin_value(record, &numbers)?;
            let middle = number.and_then(|number| middle(bins, number));
            *has_middles |= middle.is_some();
            record.insert(name.clone(), middle.into());
        }
        has_numbers |= *has_middles;
    }
    if !has_numbers && let Some(scale) = definition.get_mut("scale") {
        scale[EDGES_KEY] = Value::Array(Vec::new());
    }
    let encoding = super::bin::object_at_path_mut(spec, view)
        .and_then(|view| view.get_mut("encoding")?.as_object_mut());
    if let Some(encoding) = encoding {
        encoding.insert(channel.to_owned(), Value::Object(definition));
    }
    Ok(())
}

/// Give views that share a scale the ends of the bins of all, and the legend of the first.
/// `scales` are those of the views.
pub(super) fn share_ends(mut scales: Vec<&mut Map<String, Value>>) {
    let ends = |scale: &Map<String, Value>| {
        let domain = scale.get("domain")?.as_array()?;
        Some((domain.first()?.as_f64()?, domain.last()?.as_f64()?))
    };
    if !scales.iter().all(|scale| scale.contains_key(EDGES_KEY)) {
        return;
    }
    let Some(edges) = scales.first().and_then(|scale| scale.get(EDGES_KEY)) else {
        return;
    };
    let edges = edges.clone();
    let given = scales.iter().find(|scale| !scale.contains_key(ENDS_KEY));
    let domain = match given {
        Some(scale) => scale.get("domain").cloned(),
        None => scales
            .iter()
            // A view without numbers has no bins.
            .filter(|scale| scale.get(EDGES_KEY) != Some(&Value::Array(Vec::new())))
            .filter_map(|scale| ends(scale))
            .reduce(|(min, max), (first, last)| (min.min(first), max.max(last)))
            .map(|(first, last)| vec![first, last].into()),
    };
    for scale in &mut scales {
        scale.insert(EDGES_KEY.to_owned(), edges.clone());
        if let Some(domain) = &domain
            && scale.shift_remove(ENDS_KEY).is_some()
        {
            scale.insert("domain".to_owned(), domain.clone());
        }
    }
}

fn middle(bins: Bins, number: f64) -> Option<f64> {
    bins.bin_start(number)
        .map(|start| 0.5 * start + 0.5 * (start + bins.step))
}

/// The mark of the unit at `path` with its encoding and what the layers around it add.
fn whole_unit(spec: &Value, path: &[String]) -> Map<String, Value> {
    let mut encoding = Map::new();
    let mut node = Some(spec);
    let mut depth = 0;
    loop {
        for (channel, own) in node
            .and_then(|node| node.get("encoding")?.as_object())
            .into_iter()
            .flatten()
        {
            // The ends and the bins of an axis are all that the mark asks for.
            if matches!(channel.as_str(), "x" | "y" | "x2" | "y2") {
                encoding.insert(channel.clone(), own.clone());
            }
        }
        let Some(key) = path.get(depth) else {
            break;
        };
        if key != "layer" {
            encoding.clear();
        }
        depth += 1;
        node = node.and_then(|node| node.get(key));
        if let (Some(Value::Array(children)), Some(index)) = (node, path.get(depth)) {
            node = index.parse::<usize>().ok().and_then(|at| children.get(at));
            depth += 1;
        }
    }
    let mark = node.and_then(|node| node.get("mark")).cloned();
    Map::from_iter([
        ("mark".to_owned(), mark.unwrap_or_default()),
        ("encoding".to_owned(), encoding.into()),
    ])
}

/// Only marks that scale the numbers of a field like points do know the bins.
fn check_marks(
    spec: &Value,
    view: &[String],
    channel: &str,
    takes_bars: bool,
) -> Result<(), String> {
    let mut leaves = Vec::new();
    if let Some(node) = super::bin::value_at_path(spec, view) {
        super::bin::inheriting_leaves(node, channel, &mut view.to_vec(), &mut leaves);
    }
    for leaf in leaves {
        let unit = whole_unit(spec, &leaf);
        // Bins on an axis are still to give bars and rects an end.
        let has_bins = |mark: &str| {
            matches!(mark, "bar" | "rect")
                && ["x", "y"].iter().any(|axis| {
                    let bin = unit
                        .get("encoding")
                        .and_then(|all| all.get(*axis)?.get("bin"));
                    bin.is_some_and(|bin| !matches!(bin, Value::Null | Value::Bool(false)))
                })
        };
        if let Some(mark) = drawn_mark(&unit)
            && !(takes_bars && mark == "bar" && channel.ends_with("pacity"))
            && !takes_field(if has_bins(mark) { RANGED } else { mark }, channel)
        {
            return Err(format!(
                "encoding.{channel}.bin is not supported on {mark} marks yet"
            ));
        }
    }
    Ok(())
}

/// Give the scale the bins, and their ends as its domain.
fn write_scale(
    definition: &mut Map<String, Value>,
    channel: &str,
    bins: Bins,
    path: &str,
) -> Result<(), String> {
    let edges = super::color_bins::edges(bins)
        .ok_or_else(|| format!("{path}.bin makes too many bins for a legend"))?;
    let scale = definition
        .entry("scale")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(scale) = scale.as_object_mut() else {
        return Err(format!("{path}.scale must be an object on bins"));
    };
    scale.retain(|_, value| !value.is_null());
    if let Some(kind) = scale.get("type").and_then(Value::as_str)
        && !matches!(kind, "linear" | "sqrt" | "pow")
    {
        return Err(format!(
            "{path}.scale.type must be linear, sqrt or pow on bins for now"
        ));
    }
    if !scale.contains_key("domain") {
        let (mut first, mut last) = (bins.start, bins.stop);
        // Sizes begin at zero, also on bins.
        let zero = scale.get("zero").and_then(Value::as_bool);
        if zero.unwrap_or(channel == "size") {
            (first, last) = (first.min(0.0), last.max(0.0));
        }
        scale.insert("domain".to_owned(), vec![first, last].into());
        scale.insert(ENDS_KEY.to_owned(), true.into());
    }
    scale.insert(EDGES_KEY.to_owned(), edges.into());
    Ok(())
}
