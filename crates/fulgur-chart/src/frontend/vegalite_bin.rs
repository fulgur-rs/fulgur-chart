//! Vega-Lite `encoding.<x|y>.bin`.
//!
//! Like Vega-Lite, binning derives two fields per binned channel, the bin start and end,
//! using Vega's bin algorithm over the field's extent across every inline table. The
//! channel then encodes the start with `bin: "binned"` and gains the matching `x2` / `y2`
//! channel on the end, which is exactly Vega-Lite's pre-binned form. A bar with a
//! `count` (or any other) aggregate on the other axis becomes a histogram: the aggregate
//! groups records by bin, and the ranged bar draws each bin from the zero baseline.
//!
//! The derived fields are named `field (binned)` and `field (binned end)` so the default
//! axis title matches Vega-Lite's `field (binned)`.

use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Number, Value};

/// Vega's tolerance when assigning a value to a bin.
const EPSILON: f64 = 1e-14;

/// Rounds of the `base` step search before falling back to [`fitting_step`]; a
/// base of 2 or more needs far fewer for any finite span.
const MAX_STEP_SEARCH: u32 = 1024;

/// The smallest step whose bin count `ceil(span / step)` stays within `maxbins`
/// (at least one bin), nudged up past floating-point rounding.
fn fitting_step(span: f64, maxbins: f64) -> f64 {
    let bins = maxbins.floor().max(1.0);
    let mut step = span / bins;
    while step.is_finite() && step > 0.0 && (span / step).ceil() > bins {
        step = step.next_up();
    }
    step
}

/// Vega-Lite's default `maxbins` for position channels.
pub(super) const DEFAULT_MAXBINS: f64 = 10.0;

/// Parameters of `bin: {...}` (Vega's bin transform).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct BinParams {
    maxbins: f64,
    base: f64,
    divide: Vec<f64>,
    step: Option<f64>,
    steps: Option<Vec<f64>>,
    minstep: f64,
    extent: Option<(f64, f64)>,
    nice: bool,
}

impl Default for BinParams {
    fn default() -> Self {
        Self {
            maxbins: DEFAULT_MAXBINS,
            base: 10.0,
            divide: vec![5.0, 2.0],
            step: None,
            steps: None,
            minstep: 0.0,
            extent: None,
            nice: true,
        }
    }
}

impl BinParams {
    pub(super) fn parse(
        raw: &Map<String, Value>,
        path: &str,
        maxbins: f64,
    ) -> Result<Self, String> {
        let mut params = Self {
            maxbins,
            ..Self::default()
        };
        let number = |key: &str, value: &Value| {
            value
                .as_f64()
                .filter(|number| number.is_finite())
                .ok_or_else(|| format!("{path}.bin.{key} must be a finite number"))
        };
        let positive = |key: &str, value: &Value| {
            number(key, value).and_then(|number| {
                if number > 0.0 {
                    Ok(number)
                } else {
                    Err(format!("{path}.bin.{key} must be positive"))
                }
            })
        };
        let numbers = |key: &str, value: &Value| {
            let items = value
                .as_array()
                .filter(|items| !items.is_empty())
                .ok_or_else(|| format!("{path}.bin.{key} must be a non-empty array of numbers"))?;
            items
                .iter()
                .map(|item| positive(key, item))
                .collect::<Result<Vec<_>, _>>()
        };
        const KEYS: [&str; 9] = [
            "maxbins", "base", "divide", "step", "steps", "minstep", "extent", "nice", "binned",
        ];
        for (key, value) in raw {
            if value.is_null() && KEYS.contains(&key.as_str()) {
                // Like a parameter left out, but not for `nice`, which Vega reads as false.
                params.nice &= key != "nice";
                continue;
            }
            match key.as_str() {
                "maxbins" => params.maxbins = positive(key, value)?.max(1.0),
                "base" => {
                    params.base = number(key, value)?;
                    // The step search grows the step by `base` until it fits maxbins.
                    if params.base <= 1.0 {
                        return Err(format!("{path}.bin.base must be greater than 1"));
                    }
                }
                "divide" => params.divide = numbers(key, value)?,
                "step" => params.step = Some(positive(key, value)?),
                "steps" => {
                    let mut steps = numbers(key, value)?;
                    steps.sort_by(f64::total_cmp);
                    params.steps = Some(steps);
                }
                "minstep" => params.minstep = number(key, value)?.max(0.0),
                "extent" => {
                    let bounds = value
                        .as_array()
                        .filter(|bounds| bounds.len() == 2)
                        .ok_or_else(|| format!("{path}.bin.extent must be [min, max]"))?;
                    let (min, max) = (number(key, &bounds[0])?, number(key, &bounds[1])?);
                    if min > max {
                        return Err(format!("{path}.bin.extent must be [min, max]"));
                    }
                    params.extent = Some((min, max));
                }
                "nice" => {
                    params.nice = value
                        .as_bool()
                        .ok_or_else(|| format!("{path}.bin.nice must be a boolean"))?;
                }
                // `binned: false` is the default, explicit `true` was handled by the caller.
                "binned" if value == &Value::Bool(false) => {}
                other => {
                    return Err(format!(
                        "{path}.bin.{} is not supported",
                        bounded_error_fragment(other)
                    ));
                }
            }
        }
        Ok(params)
    }

    /// The bins of the numbers that `field` has in the data of `tables`.
    pub(super) fn over(
        &self,
        spec: &mut Value,
        tables: &[Vec<String>],
        field: &str,
        path: &str,
    ) -> Result<Bins, String> {
        let mut extent = None;
        if self.extent.is_none() {
            for owner in tables {
                field_extent(table_at(spec, owner), field, &mut extent)?;
            }
        }
        self.over_extent(extent, field, path)
    }

    /// The bins of numbers from the first to the second of `extent`, which is `None` without
    /// any. An extent of the parameters wins.
    pub(super) fn over_extent(
        &self,
        extent: Option<(f64, f64)>,
        field: &str,
        path: &str,
    ) -> Result<Bins, String> {
        // A field without values has no bins: VL draws nothing.
        let (min, max) = self.extent.or(extent).unwrap_or((0.0, 0.0));
        let bins = self.bins(min, max).aligned();
        if !(bins.start.is_finite() && bins.stop.is_finite() && bins.step > 0.0) {
            return Err(format!(
                "{path}.bin could not derive finite bins for field {}",
                bounded_error_fragment(field)
            ));
        }
        Ok(bins)
    }

    pub(super) fn has_extent(&self) -> bool {
        self.extent.is_some()
    }

    /// Vega's `bin` (vega-statistics): bin start, stop and step for `[min, max]`.
    pub(super) fn bins(&self, min: f64, max: f64) -> Bins {
        let (min, max) = self.extent.unwrap_or((min, max));
        let log_base = self.base.ln();
        let span = if max - min != 0.0 {
            max - min
        } else if min != 0.0 {
            min.abs()
        } else {
            1.0
        };
        let step = if let Some(step) = self.step {
            step
        } else if let Some(steps) = &self.steps {
            let target = span / self.maxbins;
            let index = steps.iter().take_while(|step| **step < target).count();
            steps[index.saturating_sub(1)]
        } else {
            let level = (self.maxbins.ln() / log_base).ceil();
            let mut step = self
                .minstep
                .max(self.base.powf((span.ln() / log_base).round() - level));
            // A zero step (minstep 0 and an underflowing power) would never grow.
            let mut iterations = 0;
            while step > 0.0 && (span / step).ceil() > self.maxbins {
                let next = step * self.base;
                iterations += 1;
                // A base barely above 1 can round the product back to `step`, or need
                // an impractical number of rounds to reach a fitting step: take the
                // smallest step that fits directly instead.
                if next <= step || iterations > MAX_STEP_SEARCH {
                    step = fitting_step(span, self.maxbins);
                    break;
                }
                step = next;
            }
            for divide in &self.divide {
                let candidate = step / divide;
                // `ceil` matches Vega's `span / v <= maxbins` for whole `maxbins` and
                // keeps a fractional one from admitting an extra bin.
                if candidate >= self.minstep && (span / candidate).ceil() <= self.maxbins {
                    step = candidate;
                }
            }
            step
        };
        let log_step = step.ln();
        let precision = if log_step >= 0.0 {
            0.0
        } else {
            (-log_step / log_base).trunc() + 1.0
        };
        let eps = self.base.powf(-precision - 1.0);
        let (mut start, mut stop) = (min, max);
        if self.nice {
            let floor = (min / step + eps).floor() * step;
            start = if min < floor { floor - step } else { floor };
            stop = (max / step).ceil() * step;
        }
        Bins {
            start,
            stop: if stop == start { start + step } else { stop },
            step,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bins {
    pub(super) start: f64,
    pub(super) stop: f64,
    pub(super) step: f64,
}

impl Bins {
    /// Vega's bin transform extends `stop` to a whole number of steps from `start`, so
    /// a non-nice extent still gets a final (partial-data) bin.
    pub(super) fn aligned(self) -> Self {
        Self {
            stop: self.start + ((self.stop - self.start) / self.step).ceil() * self.step,
            ..self
        }
    }

    /// Vega's bin assignment: values inside `[start, stop]` (within a few ulps of
    /// `stop`) are clamped into `[start, stop - step]`; values outside the bins (an
    /// explicit `extent`) get no bin, where Vega yields ±Infinity that never draws.
    pub(super) fn bin_start(self, value: f64) -> Option<f64> {
        let eps = EPSILON * self.start.abs().max(self.stop.abs());
        if value < self.start || value > self.stop + eps {
            return None;
        }
        let value = value.max(self.start).min(self.stop - self.step);
        Some(self.start + self.step * (EPSILON + (value - self.start) / self.step).floor())
    }
}

/// One binned channel awaiting the field's extent.
struct PendingBin {
    /// Object keys from the spec root down to the channel's `encoding` object.
    path: Vec<String>,
    channel: String,
    field: String,
    params: BinParams,
}

/// Rewrite every binned `x` / `y` channel of `spec` into a pre-binned channel pair and
/// add the bin fields to every inline data table.
pub(super) fn apply_bins(
    spec: &mut Value,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    let mut pending = Vec::new();
    // Runs before the composition preflight, so bound the recursion here too.
    collect_bins(spec, &mut Vec::new(), 0, limits, &mut pending)?;
    // (data table owner, field, bins): each bin only reads and extends the tables its
    // view draws from, so independent concat views keep their own data and bins.
    let mut resolved: Vec<(Vec<String>, String, Bins)> = Vec::new();
    let mut ranges = Vec::with_capacity(pending.len());
    for bin in &pending {
        let owners = view_tables(spec, &bin.path[..bin.path.len() - 1], &bin.channel);
        let path = format!("encoding.{}", bin.channel);
        let bins = bin.params.over(spec, &owners, &bin.field, &path)?;
        ranges.push(bins);
        for owner in owners {
            match resolved
                .iter()
                .find(|(table, field, _)| table == &owner && field == &bin.field)
            {
                Some((_, _, existing)) if *existing != bins => {
                    return Err(format!(
                        "field {} is binned with different parameters over the same data",
                        bounded_error_fragment(&bin.field)
                    ));
                }
                Some(_) => {}
                None => resolved.push((owner, bin.field.clone(), bins)),
            }
        }
    }
    // Bound the derived fields before allocating them (the row limits run later).
    let mut owners: Vec<&Vec<String>> = resolved.iter().map(|(owner, _, _)| owner).collect();
    owners.sort();
    owners.dedup();
    let mut rows = 0usize;
    for owner in owners {
        rows = rows.saturating_add(table_at(spec, owner).map_or(0, |records| records.len()));
    }
    if rows > limits.max_total_data_points {
        return Err(format!(
            "binned data has {rows} rows, exceeding max_total_data_points ({})",
            limits.max_total_data_points
        ));
    }
    for (owner, field, bins) in &resolved {
        if let Some(records) = table_at(spec, owner) {
            add_bin_fields(records, field, *bins)?;
        }
    }
    for (bin, range) in pending.into_iter().zip(ranges) {
        let Some(encoding) = object_at_path_mut(spec, &bin.path) else {
            continue;
        };
        if let Some(channel) = encoding
            .get_mut(&bin.channel)
            .and_then(Value::as_object_mut)
        {
            channel.insert("field".into(), Value::String(start_name(&bin.field)));
            channel.insert(SOURCE_KEY.into(), Value::from(bin.field.as_str()));
            channel.insert("bin".into(), Value::String("binned".into()));
        }
        let secondary = format!("{}2", bin.channel);
        let mut end = Map::new();
        end.insert("field".into(), Value::String(end_name(&bin.field)));
        let numbers = [range.start, range.stop, range.step].map(number);
        end.insert(RANGE_KEY.into(), Value::Array(numbers.into()));
        encoding.insert(secondary.clone(), Value::Object(end));
        // The generated endpoint must not leak into layer children that override the
        // binned channel: a null secondary drops the inherited one when merging.
        if let Some(view) = object_at_path_mut(spec, &bin.path[..bin.path.len() - 1]) {
            block_inherited_endpoint(view, &bin.channel, &secondary);
        }
    }
    Ok(())
}

fn block_inherited_endpoint(view: &mut Map<String, Value>, channel: &str, secondary: &str) {
    let Some(Value::Array(children)) = view.get_mut("layer") else {
        return;
    };
    for child in children.iter_mut().filter_map(Value::as_object_mut) {
        let overrides = child
            .get("encoding")
            .and_then(Value::as_object)
            .is_some_and(|encoding| encoding.contains_key(channel));
        if overrides {
            if let Some(Value::Object(encoding)) = child.get_mut("encoding") {
                encoding.entry(secondary.to_owned()).or_insert(Value::Null);
            }
        } else {
            block_inherited_endpoint(child, channel, secondary);
        }
    }
}

/// Holds the first bin's start, the last one's end and the step in a derived end channel,
/// or only the step in the start channel of bins that came with the data:
/// the scale covers the bins without a record too.
pub(super) const RANGE_KEY: &str = "\u{0}bins";

/// Marks a channel that [`apply_bins`] rewrote. Holds the field of the numbers.
pub(super) const SOURCE_KEY: &str = "\u{0}binOf";

/// The field behind a channel that [`apply_bins`] rewrote.
pub(super) fn source(channel: &Value) -> Option<&str> {
    let source = channel.get(SOURCE_KEY)?.as_str()?;
    // Another view may have replaced the field of the channel.
    (binned_source(channel.get("field")?.as_str()?)? == source).then_some(source)
}

/// The range that [`apply_bins`] wrote into the end channel `end`, and the step.
pub(super) fn derived_range(end: &Map<String, Value>) -> Option<((f64, f64), f64)> {
    let numbers = end.get(RANGE_KEY)?.as_array()?;
    let number = |index: usize| numbers.get(index).and_then(Value::as_f64);
    Some(((number(0)?, number(1)?), number(2)?))
}

/// Take the step out of the start channel of bins that came with the data.
pub(super) fn take_given_step(start: &mut Map<String, Value>) -> Option<f64> {
    start.remove(RANGE_KEY)?.as_f64()
}

/// Remove those ranges, which the typed schema does not know.
pub(in crate::frontend) fn forget_ranges(top: &mut Map<String, Value>) {
    let encoding = top.get_mut("encoding").and_then(Value::as_object_mut);
    let Some(encoding) = encoding else {
        return;
    };
    // The spec itself has no ends of units.
    encoding.retain(|_, definition| definition.get(super::time_bars::UNIT_KEY).is_none());
    for definition in encoding.values_mut() {
        if let Some(definition) = definition.as_object_mut() {
            definition.retain(|key, _| !super::is_internal_key(key));
            if let Some(Value::Object(sort)) = definition.get_mut("sort") {
                sort.retain(|key, _| !super::is_internal_key(key));
            }
        }
    }
}

/// The field behind a derived start field.
pub(super) fn binned_source(field: &str) -> Option<&str> {
    field.strip_suffix(" (binned)")
}

/// The definition with the `bin` that [`apply_bins`] rewrote on `channel`, if it did. The
/// field's name alone does not say so: other data may hold a field of that name.
pub(super) fn source_definition(
    encoding: &Map<String, Value>,
    channel: &str,
) -> Option<Map<String, Value>> {
    derived_range(encoding.get(&format!("{channel}2"))?.as_object()?)?;
    let field = binned_source(encoding.get(channel)?.get("field")?.as_str()?)?;
    let members = [("field", field.into()), ("bin", true.into())];
    Some(
        members
            .map(|(key, value)| (key.to_owned(), value))
            .into_iter()
            .collect(),
    )
}

/// Whether `end` is the end channel that [`apply_bins`] derived for `start`.
pub(super) fn is_derived_end(start: &Map<String, Value>, end: &Map<String, Value>) -> bool {
    let field =
        |definition: &Map<String, Value>| Some(definition.get("field")?.as_str()?.to_owned());
    let Some((start, end)) = field(start).zip(field(end)) else {
        return false;
    };
    start
        .strip_suffix(" (binned)")
        .is_some_and(|source| end == end_name(source))
}

fn start_name(field: &str) -> String {
    format!("{field} (binned)")
}

fn end_name(field: &str) -> String {
    format!("{field} (binned end)")
}

fn collect_bins(
    node: &mut Value,
    path: &mut Vec<String>,
    depth: usize,
    limits: &crate::guard::InputLimits,
    pending: &mut Vec<PendingBin>,
) -> Result<(), String> {
    let Some(object) = node.as_object_mut() else {
        return Ok(());
    };
    let is_composition = ["layer", "hconcat", "vconcat", "concat", "spec"]
        .iter()
        .any(|key| object.contains_key(*key));
    let depth = depth + usize::from(is_composition);
    if depth > limits.max_vega_composition_depth {
        return Err(format!(
            "Vega-Lite composition depth {depth} exceeds max_vega_composition_depth ({})",
            limits.max_vega_composition_depth
        ));
    }
    if let Some(Value::Object(encoding)) = object.get_mut("encoding") {
        let names: Vec<String> = encoding.keys().cloned().collect();
        for name in names {
            let Some(channel) = encoding.get_mut(&name).and_then(Value::as_object_mut) else {
                continue;
            };
            // Only this step writes it.
            channel.remove(RANGE_KEY);
            let Some(bin) = channel.get("bin").cloned() else {
                continue;
            };
            let channel_path = format!("encoding.{name}");
            let mut given_step = None;
            let params = match &bin {
                Value::Bool(false) | Value::Null => {
                    channel.remove("bin");
                    continue;
                }
                Value::String(binned) if binned == "binned" => None,
                Value::Object(params) if params.get("binned") == Some(&Value::Bool(true)) => {
                    if let Some(key) = params.keys().find(|key| *key != "binned" && *key != "step")
                    {
                        return Err(format!(
                            "{channel_path}.bin.{} means nothing with binned: true",
                            bounded_error_fragment(key)
                        ));
                    }
                    given_step = match params.get("step").filter(|step| !step.is_null()) {
                        None => None,
                        Some(step) => Some(
                            step.as_f64()
                                .filter(|step| *step > 0.0 && step.is_finite())
                                .ok_or_else(|| {
                                    format!("{channel_path}.bin.step must be a positive number")
                                })?,
                        ),
                    };
                    None
                }
                Value::Bool(true) => Some(BinParams::default()),
                Value::Object(params) => {
                    Some(BinParams::parse(params, &channel_path, DEFAULT_MAXBINS)?)
                }
                _ => {
                    return Err(format!(
                        "{channel_path}.bin must be a boolean, \"binned\", or an object"
                    ));
                }
            };
            if !matches!(name.as_str(), "x" | "y") {
                return Err(format!(
                    "{channel_path}.bin is only supported on the x, y and color channels"
                ));
            }
            match channel.get("type").and_then(Value::as_str) {
                None | Some("quantitative") => {}
                Some(other) => {
                    return Err(format!(
                        "{channel_path}.type must be \"quantitative\" when bin is set, got {}",
                        bounded_error_fragment(other)
                    ));
                }
            }
            channel.insert("type".into(), Value::String("quantitative".into()));
            let Some(params) = params else {
                channel.insert("bin".into(), Value::String("binned".into()));
                if let Some(step) = given_step {
                    channel.insert(RANGE_KEY.into(), number(step));
                }
                continue;
            };
            let field = channel
                .get("field")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{channel_path}.bin requires a field"))?
                .to_owned();
            if encoding.contains_key(&format!("{name}2")) {
                return Err(format!(
                    "encoding.{name}2 cannot be combined with a binned {channel_path}; use bin: \"binned\""
                ));
            }
            pending.push(PendingBin {
                path: {
                    let mut encoding_path = path.clone();
                    encoding_path.push("encoding".into());
                    encoding_path
                },
                channel: name,
                field,
                params,
            });
        }
    }
    for key in ["layer", "hconcat", "vconcat", "concat"] {
        if let Some(Value::Array(children)) = object.get_mut(key) {
            for (index, child) in children.iter_mut().enumerate() {
                path.push(key.to_owned());
                path.push(index.to_string());
                collect_bins(child, path, depth, limits, pending)?;
                path.truncate(path.len() - 2);
            }
        }
    }
    if let Some(child) = object.get_mut("spec") {
        path.push("spec".to_owned());
        collect_bins(child, path, depth, limits, pending)?;
        path.pop();
    }
    Ok(())
}

/// The bin start and end of `field` in each record, for a channel that bins its field without
/// drawing the bins on an axis.
pub(super) fn record_bins(
    records: &[&Map<String, Value>],
    field: &str,
    raw: &Value,
    maxbins: f64,
    path: &str,
) -> Result<Vec<Option<(f64, f64)>>, String> {
    let mut params = match raw {
        Value::Bool(true) => BinParams::default(),
        Value::Object(raw) => BinParams::parse(raw, path, DEFAULT_MAXBINS)?,
        _ => return Err(format!("{path}.bin must be a boolean or an object")),
    };
    if raw.get("maxbins").is_none() {
        params.maxbins = maxbins;
    }
    let values = records
        .iter()
        .map(|record| bin_value(record, field))
        .collect::<Result<Vec<_>, _>>()?;
    let given = || values.iter().flatten().copied();
    let extent = given().reduce(f64::min).zip(given().reduce(f64::max));
    let (min, max) = params.extent.or(extent).unwrap_or((0.0, 0.0));
    let bins = params.bins(min, max).aligned();
    if !(bins.start.is_finite() && bins.stop.is_finite() && bins.step > 0.0) {
        return Err(format!(
            "{path}.bin could not derive finite bins for field {}",
            bounded_error_fragment(field)
        ));
    }
    // Vega's `bin` transform computes the end this way.
    let end = |start: f64| bins.start + bins.step * (1.0 + (start - bins.start) / bins.step);
    Ok(values
        .into_iter()
        .map(|value| bins.bin_start(value?).map(|start| (start, end(start))))
        .collect())
}

/// Numeric value of `field` in a record; `None` for missing / null values.
pub(super) fn bin_value(record: &Map<String, Value>, field: &str) -> Result<Option<f64>, String> {
    match record.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => number
            .as_f64()
            .filter(|number| number.is_finite())
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "binned field {} must contain finite numbers",
                    bounded_error_fragment(field)
                )
            }),
        Some(_) => Err(format!(
            "binned field {} must contain numbers",
            bounded_error_fragment(field)
        )),
    }
}

/// Paths of the nodes whose inline `data` the view at `view` draws from: for each unit
/// view under it that still inherits the binned channel, the nearest ancestor-or-self
/// with `data`. Tables no such leaf uses (an overridden parent table, or a child that
/// re-encodes the channel) stay out of the bins.
pub(super) fn view_tables(spec: &Value, view: &[String], channel: &str) -> Vec<Vec<String>> {
    let mut leaves = Vec::new();
    if let Some(node) = value_at_path(spec, view) {
        inheriting_leaves(node, channel, &mut view.to_vec(), &mut leaves);
    }
    let has_data = |path: &[String]| {
        value_at_path(spec, path)
            .and_then(Value::as_object)
            .is_some_and(|object| object.contains_key("data"))
    };
    let mut owners: Vec<Vec<String>> = Vec::new();
    for leaf in leaves {
        if let Some(len) = (0..=leaf.len()).rev().find(|len| has_data(&leaf[..*len])) {
            let owner = leaf[..len].to_vec();
            if !owners.contains(&owner) {
                owners.push(owner);
            }
        }
    }
    owners
}

/// Unit views under `node` that inherit `channel`: layer children inherit the parent
/// encoding unless they re-encode the channel; concat / facet children never do.
pub(super) fn inheriting_leaves(
    node: &Value,
    channel: &str,
    path: &mut Vec<String>,
    leaves: &mut Vec<Vec<String>>,
) {
    let Some(Value::Array(children)) = node.get("layer") else {
        leaves.push(path.clone());
        return;
    };
    for (index, child) in children.iter().enumerate() {
        let overrides = child
            .get("encoding")
            .and_then(Value::as_object)
            .is_some_and(|encoding| encoding.contains_key(channel));
        if overrides {
            continue;
        }
        path.push("layer".to_owned());
        path.push(index.to_string());
        inheriting_leaves(child, channel, path, leaves);
        path.truncate(path.len() - 2);
    }
}

/// The inline records of the `data` at `owner`, if it has any.
pub(super) fn table_at<'a>(spec: &'a mut Value, owner: &[String]) -> Option<&'a mut Vec<Value>> {
    object_at_path_mut(spec, owner)?
        .get_mut("data")?
        .get_mut("values")?
        .as_array_mut()
}

fn field_extent(
    records: Option<&mut Vec<Value>>,
    field: &str,
    extent: &mut Option<(f64, f64)>,
) -> Result<(), String> {
    for record in records.into_iter().flatten().filter_map(|r| r.as_object()) {
        if let Some(value) = bin_value(record, field)? {
            *extent = Some(match *extent {
                Some((min, max)) => (min.min(value), max.max(value)),
                None => (value, value),
            });
        }
    }
    Ok(())
}

fn add_bin_fields(records: &mut [Value], field: &str, bins: Bins) -> Result<(), String> {
    let names = [start_name(field), end_name(field)];
    for record in records.iter_mut().filter_map(Value::as_object_mut) {
        for name in &names {
            if record.contains_key(name) {
                return Err(format!(
                    "data field {} collides with the field bin derives; rename it",
                    bounded_error_fragment(name)
                ));
            }
        }
        let (start, end) = match bin_value(record, field)?.and_then(|value| bins.bin_start(value)) {
            Some(start) => (number(start), number(start + bins.step)),
            None => (Value::Null, Value::Null),
        };
        let [start_name, end_name] = names.clone();
        record.insert(start_name, start);
        record.insert(end_name, end);
    }
    Ok(())
}

fn number(value: f64) -> Value {
    Number::from_f64(value).map_or(Value::Null, Value::Number)
}

pub(super) fn value_at_path<'a>(root: &'a Value, path: &[String]) -> Option<&'a Value> {
    let mut node = root;
    for key in path {
        node = match node {
            Value::Object(object) => object.get(key)?,
            Value::Array(items) => items.get(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(node)
}

pub(super) fn object_at_path_mut<'a>(
    root: &'a mut Value,
    path: &[String],
) -> Option<&'a mut Map<String, Value>> {
    let mut node = root;
    for key in path {
        node = match node {
            Value::Object(object) => object.get_mut(key)?,
            Value::Array(items) => items.get_mut(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    node.as_object_mut()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bins(params: Value, min: f64, max: f64) -> Bins {
        BinParams::parse(params.as_object().unwrap(), "encoding.x", DEFAULT_MAXBINS)
            .unwrap()
            .bins(min, max)
    }

    #[test]
    fn matches_vega_bin_steps() {
        // Values checked against vega-statistics `bin`.
        let default = |min, max| bins(json!({}), min, max);
        assert_eq!(
            default(0.0, 100.0),
            Bins {
                start: 0.0,
                stop: 100.0,
                step: 10.0
            }
        );
        assert_eq!(
            default(1.2, 9.7),
            Bins {
                start: 1.0,
                stop: 10.0,
                step: 1.0
            }
        );
        assert_eq!(
            default(-3.0, 47.0),
            Bins {
                start: -5.0,
                stop: 50.0,
                step: 5.0
            }
        );
        assert_eq!(
            default(5.0, 5.0),
            Bins {
                start: 5.0,
                stop: 5.5,
                step: 0.5
            }
        );
        let fine = bins(json!({"maxbins": 50}), 0.0, 1.0);
        assert_eq!(fine.start, 0.0);
        assert!((fine.step - 0.02).abs() < 1e-15 && (fine.stop - 1.0).abs() < 1e-12);
        let stepped = bins(json!({"step": 3}), 1.0, 10.0);
        assert_eq!(
            stepped,
            Bins {
                start: 0.0,
                stop: 12.0,
                step: 3.0
            }
        );
        let listed = bins(json!({"steps": [5, 1, 2]}), 0.0, 30.0);
        assert_eq!(listed.step, 2.0);
        let raw = bins(json!({"nice": false, "step": 4}), 1.0, 10.0);
        assert_eq!(
            raw,
            Bins {
                start: 1.0,
                stop: 10.0,
                step: 4.0
            }
        );
        let extent = bins(json!({"extent": [0, 50]}), 7.0, 8.0);
        assert_eq!(
            extent,
            Bins {
                start: 0.0,
                stop: 50.0,
                step: 5.0
            }
        );
    }

    #[test]
    fn assigns_values_like_vega() {
        let bins = Bins {
            start: 0.0,
            stop: 30.0,
            step: 10.0,
        };
        assert_eq!(bins.bin_start(0.0), Some(0.0));
        assert_eq!(bins.bin_start(9.999), Some(0.0));
        assert_eq!(bins.bin_start(10.0), Some(10.0));
        // The maximum falls into the last bin.
        assert_eq!(bins.bin_start(30.0), Some(20.0));
    }

    #[test]
    fn rewrites_a_histogram() {
        let mut spec = json!({
            "data": {"values": [{"v": 1.5}, {"v": 7}, {"v": 22}, {"v": null}]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "v", "bin": true},
                "y": {"aggregate": "count"}
            }
        });
        apply_bins(&mut spec, &crate::guard::InputLimits::default()).unwrap();
        assert_eq!(
            spec["encoding"],
            json!({
                "x": {"field": "v (binned)", "bin": "binned", "type": "quantitative", SOURCE_KEY: "v"},
                "x2": {"field": "v (binned end)", RANGE_KEY: [0.0, 25.0, 5.0]},
                "y": {"aggregate": "count"}
            })
        );
        let records = &spec["data"]["values"];
        assert_eq!(records[0]["v (binned)"], 0.0);
        assert_eq!(records[0]["v (binned end)"], 5.0);
        assert_eq!(records[2]["v (binned)"], 20.0);
        assert_eq!(records[3]["v (binned)"], Value::Null);
    }

    #[test]
    fn rejects_unsupported_bins() {
        for encoding in [
            json!({"size": {"field": "v", "bin": true}}),
            json!({"x": {"bin": true}}),
            json!({"x": {"field": "v", "bin": true, "type": "nominal"}}),
            json!({"x": {"field": "v", "bin": {"anchor": 2}}}),
            json!({"x": {"field": "v", "bin": {"maxbins": 0}}}),
            json!({"x": {"field": "v", "bin": true}, "x2": {"field": "w"}}),
            json!({"x": {"field": "v", "bin": "yes"}}),
        ] {
            let mut spec =
                json!({"data": {"values": [{"v": 1}]}, "mark": "bar", "encoding": encoding});
            assert!(
                apply_bins(&mut spec, &crate::guard::InputLimits::default()).is_err(),
                "{spec}"
            );
        }
        let mut spec = json!({
            "data": {"values": [{"v": "a"}]},
            "mark": "bar",
            "encoding": {"x": {"field": "v", "bin": true}}
        });
        assert!(apply_bins(&mut spec, &crate::guard::InputLimits::default()).is_err());
    }

    #[test]
    fn rejects_a_base_that_cannot_grow_the_step() {
        for base in [json!(0.5), json!(1), json!(-2)] {
            let params = json!({ "base": base });
            let error =
                BinParams::parse(params.as_object().unwrap(), "encoding.x", DEFAULT_MAXBINS)
                    .err()
                    .unwrap();
            assert!(error.contains("greater than 1"), "{error}");
        }
    }

    #[test]
    fn a_base_whose_product_rounds_back_still_finds_a_step() {
        let params = json!({ "base": 1.000_000_000_000_000_2 });
        let params =
            BinParams::parse(params.as_object().unwrap(), "encoding.x", DEFAULT_MAXBINS).unwrap();
        let bins = params.bins(0.0, 1e-307);
        assert!(bins.step > 0.0 && (1e-307 / bins.step).ceil() <= params.maxbins);
    }

    #[test]
    fn a_slowly_growing_step_search_stops_within_maxbins() {
        let params = json!({ "base": 1.000_000_000_000_000_2, "maxbins": 1.5, "extent": [0, 1] });
        let params =
            BinParams::parse(params.as_object().unwrap(), "encoding.x", DEFAULT_MAXBINS).unwrap();
        let bins = params.bins(0.0, 1.0);
        assert!(
            bins.step > 0.0 && (1.0 / bins.step).ceil() <= 1.5,
            "{}",
            bins.step
        );
    }

    #[test]
    fn dividing_a_fallback_step_keeps_within_maxbins() {
        let params = json!({
            "base": 1.000_000_000_000_000_2, "maxbins": 2.5, "extent": [0, 1], "divide": [1.1]
        });
        let params =
            BinParams::parse(params.as_object().unwrap(), "encoding.x", DEFAULT_MAXBINS).unwrap();
        let bins = params.bins(0.0, 1.0);
        assert!((1.0 / bins.step).ceil() <= 2.5, "{}", bins.step);
    }

    #[test]
    fn concat_views_bin_their_own_data() {
        let histogram = |values: Value| {
            json!({"mark": "bar", "data": {"values": values},
                   "encoding": {"x": {"field": "v", "bin": true}, "y": {"aggregate": "count"}}})
        };
        let mut spec = json!({"hconcat": [
            histogram(json!([{"v": 0}, {"v": 10}])),
            histogram(json!([{"v": 0}, {"v": 1000}])),
            {"mark": "bar", "data": {"values": [{"v": "a", "n": 1}]},
             "encoding": {"x": {"field": "v", "type": "nominal"}, "y": {"field": "n"}}}
        ]});
        apply_bins(&mut spec, &crate::guard::InputLimits::default()).unwrap();
        let end =
            |view: usize| spec["hconcat"][view]["data"]["values"][1]["v (binned end)"].clone();
        assert_eq!(end(0), json!(10.0));
        assert_eq!(end(1), json!(1000.0));
        assert!(
            spec["hconcat"][2]["data"]["values"][0]
                .get("v (binned)")
                .is_none()
        );
    }

    #[test]
    fn layer_encoding_bins_reach_child_tables() {
        let mut spec = json!({
            "encoding": {"x": {"field": "v", "bin": {"step": 5}}},
            "layer": [
                {"mark": "bar", "data": {"values": [{"v": 3}]}, "encoding": {"y": {"aggregate": "count"}}}
            ]
        });
        apply_bins(&mut spec, &crate::guard::InputLimits::default()).unwrap();
        assert_eq!(
            spec["layer"][0]["data"]["values"][0]["v (binned)"],
            json!(0.0)
        );
    }

    #[test]
    fn a_non_nice_extent_keeps_its_final_partial_bin() {
        let mut spec = json!({"mark": "bar",
            "data": {"values": [{"v": 1}, {"v": 9.5}, {"v": 10}, {"v": 20}]},
            "encoding": {"x": {"field": "v", "bin": {"nice": false, "step": 4, "extent": [1, 10]}},
                         "y": {"aggregate": "count"}}});
        apply_bins(&mut spec, &crate::guard::InputLimits::default()).unwrap();
        let start = |row: usize| spec["data"]["values"][row]["v (binned)"].clone();
        assert_eq!(start(0), json!(1.0));
        assert_eq!(start(1), json!(9.0));
        assert_eq!(start(2), json!(9.0));
        // Outside the explicit extent: no bin, like Vega's +Infinity.
        assert_eq!(start(3), Value::Null);
    }

    #[test]
    fn rejects_data_fields_that_collide_with_bin_fields() {
        let mut spec = json!({"mark": "bar",
            "data": {"values": [{"v": 1, "v (binned)": 100}]},
            "encoding": {"x": {"field": "v", "bin": true}, "y": {"field": "v (binned)", "aggregate": "sum"}}});
        let error = apply_bins(&mut spec, &crate::guard::InputLimits::default()).unwrap_err();
        assert!(error.contains("collides"), "{error}");
    }

    #[test]
    fn bounds_depth_and_rows_before_preprocessing() {
        let mut deep = json!({"mark": "bar"});
        for _ in 0..40 {
            deep = json!({"layer": [deep]});
        }
        let error = apply_bins(&mut deep, &crate::guard::InputLimits::default()).unwrap_err();
        assert!(error.contains("max_vega_composition_depth"), "{error}");

        let mut spec = json!({"mark": "bar", "data": {"values": [{"v": 1}, {"v": 2}]},
            "encoding": {"x": {"field": "v", "bin": true}, "y": {"aggregate": "count"}}});
        let limits = crate::guard::InputLimits {
            max_total_data_points: 1,
            ..crate::guard::InputLimits::default()
        };
        let error = apply_bins(&mut spec, &limits).unwrap_err();
        assert!(error.contains("max_total_data_points"), "{error}");
        assert!(spec["data"]["values"][0].get("v (binned)").is_none());
    }

    #[test]
    fn layer_children_overriding_a_binned_channel_drop_its_endpoint() {
        let mut spec = json!({
            "data": {"values": [{"v": 3, "w": 1}]},
            "encoding": {"x": {"field": "v", "bin": {"step": 10}}},
            "layer": [
                {"mark": "bar", "encoding": {"y": {"aggregate": "count"}}},
                {"mark": "point", "encoding": {"x": {"field": "w", "type": "quantitative"}}}
            ]
        });
        apply_bins(&mut spec, &crate::guard::InputLimits::default()).unwrap();
        assert_eq!(spec["encoding"]["x2"]["field"], json!("v (binned end)"));
        assert!(spec["layer"][0]["encoding"].get("x2").is_none());
        assert_eq!(spec["layer"][1]["encoding"].get("x2"), Some(&Value::Null));
    }

    #[test]
    fn layer_children_that_re_encode_the_channel_keep_their_data_out_of_the_bins() {
        let mut spec = json!({
            "data": {"values": [{"v": 0}, {"v": 10}]},
            "encoding": {"x": {"field": "v", "bin": true}},
            "layer": [
                {"mark": "bar", "encoding": {"y": {"aggregate": "count"}}},
                {"mark": "point", "data": {"values": [{"v": "text", "w": 1}, {"v": 999, "w": 2}]},
                 "encoding": {"x": {"field": "w", "type": "quantitative"}}}
            ]
        });
        apply_bins(&mut spec, &crate::guard::InputLimits::default()).unwrap();
        assert_eq!(spec["data"]["values"][1]["v (binned end)"], json!(10.0));
        assert!(
            spec["layer"][1]["data"]["values"][1]
                .get("v (binned)")
                .is_none()
        );
    }

    #[test]
    fn a_parent_table_every_layer_child_replaces_stays_out_of_the_bins() {
        let mut spec = json!({
            "data": {"values": [{"v": "unused"}]},
            "encoding": {"x": {"field": "v", "bin": true}},
            "layer": [
                {"mark": "bar", "data": {"values": [{"v": 0}, {"v": 10}]},
                 "encoding": {"y": {"aggregate": "count"}}}
            ]
        });
        apply_bins(&mut spec, &crate::guard::InputLimits::default()).unwrap();
        assert_eq!(
            spec["layer"][0]["data"]["values"][1]["v (binned end)"],
            json!(10.0)
        );
        assert!(spec["data"]["values"][0].get("v (binned)").is_none());
    }
}
