//! The Vega-Lite transforms `aggregate`, `joinaggregate`, `window` and `pivot`.

use super::aggregate::bootstrap_ci;
use super::expr::{BLOCK_BYTES, Meter, Record, V, VALUE_BYTES, compare, strict_equal};
use super::transform::{bounded, shown};
use super::transform_table::{
    Definition, Field, Keys, NewRecords, Operation, Order, ascending, group, is_missing, merge_sort,
};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

/// An operation on the values of a group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Aggregate {
    /// The number of records, whatever the field holds.
    Count,
    /// The number of values: those of other columns do not count (only `pivot`).
    CountValues,
    Values,
    Valid,
    Missing,
    Distinct,
    Sum,
    Product,
    Mean,
    Variance,
    VarianceP,
    Stdev,
    StdevP,
    Stderr,
    Quantile(f64),
    Ci0,
    Ci1,
    Min,
    Max,
    ArgMin,
    ArgMax,
    Exponential(f64),
    ExponentialB(f64),
}

impl Aggregate {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "count" => Self::Count,
            "values" => Self::Values,
            "valid" => Self::Valid,
            "missing" => Self::Missing,
            "distinct" => Self::Distinct,
            "sum" => Self::Sum,
            "product" => Self::Product,
            "mean" | "average" => Self::Mean,
            "variance" => Self::Variance,
            "variancep" => Self::VarianceP,
            "stdev" => Self::Stdev,
            "stdevp" => Self::StdevP,
            "stderr" => Self::Stderr,
            "median" => Self::Quantile(0.5),
            "q1" => Self::Quantile(0.25),
            "q3" => Self::Quantile(0.75),
            "ci0" => Self::Ci0,
            "ci1" => Self::Ci1,
            "min" => Self::Min,
            "max" => Self::Max,
            "argmin" => Self::ArgMin,
            "argmax" => Self::ArgMax,
            _ => return None,
        })
    }

    /// The name of an operation; `aggregate` also has `{"exponential": 0.5}`.
    fn parse(definition: &Definition<'_>, rates: bool) -> Result<(Self, String), String> {
        let value = definition.get("op");
        let found = match value {
            Some(Value::String(name)) => Self::named(name).map(|op| (op, name.clone())),
            Some(Value::Object(object)) if object.len() == 1 && rates => {
                let (name, value) = object.iter().next().expect("one entry");
                let rate = value.as_f64();
                match (name.as_str(), rate) {
                    ("exponential", Some(rate)) => Some((Self::Exponential(rate), name.clone())),
                    ("exponentialb", Some(rate)) => Some((Self::ExponentialB(rate), name.clone())),
                    _ => None,
                }
            }
            _ => None,
        };
        found.ok_or_else(|| unknown_operation(definition, value))
    }
}

fn unknown_operation(definition: &Definition<'_>, value: Option<&Value>) -> String {
    let shown = value.map_or_else(|| "null".into(), |value| bounded(&value.to_string()));
    format!("{}.op {shown} is not a known operation", definition.path)
}

/// An aggregate over a range of a column that moves forward.
struct Running {
    op: Aggregate,
    /// Values leave again, so what is sorted has to stay sorted.
    moves: bool,
    /// Below zero while a frame ahead of the first record has only removed values.
    valid: i64,
    missing: i64,
    state: State,
}

enum State {
    None,
    Sum(f64),
    Moments { mean: f64, deviation: f64 },
    Extreme(Extreme),
    Distinct(HashMap<Rc<str>, usize>),
    Sorted(Vec<f64>),
}

/// Vega follows the extreme value as long as it can.
#[derive(Clone, Copy)]
enum Extreme {
    None,
    /// The first value. `argmin` and `argmax` still search for their record.
    First(usize),
    Found(usize),
    /// The extreme value has left the range.
    Lost,
}

impl Running {
    fn new(op: Aggregate, moves: bool) -> Self {
        let state = match op {
            Aggregate::Count
            | Aggregate::CountValues
            | Aggregate::Values
            | Aggregate::Valid
            | Aggregate::Missing => State::None,
            Aggregate::Sum | Aggregate::Exponential(_) | Aggregate::ExponentialB(_) => {
                State::Sum(0.0)
            }
            Aggregate::Product => State::Sum(1.0),
            Aggregate::Mean
            | Aggregate::Variance
            | Aggregate::VarianceP
            | Aggregate::Stdev
            | Aggregate::StdevP
            | Aggregate::Stderr => State::Moments {
                mean: 0.0,
                deviation: 0.0,
            },
            Aggregate::Min | Aggregate::Max | Aggregate::ArgMin | Aggregate::ArgMax => {
                State::Extreme(Extreme::None)
            }
            Aggregate::Distinct => State::Distinct(HashMap::new()),
            Aggregate::Quantile(_) | Aggregate::Ci0 | Aggregate::Ci1 => State::Sorted(Vec::new()),
        };
        Self {
            op,
            moves,
            valid: 0,
            missing: 0,
            state,
        }
    }

    fn keeps_values(&self) -> bool {
        matches!(self.state, State::Distinct(_) | State::Sorted(_))
    }

    fn is_minimum(&self) -> bool {
        matches!(self.op, Aggregate::Min | Aggregate::ArgMin)
    }

    /// Whether `left` is further out than `right`, or as far.
    fn is_beyond(
        &self,
        left: &V,
        right: &V,
        or_equal: bool,
        meter: &Meter,
    ) -> Result<bool, String> {
        let order = compare(left, right, meter)?;
        let beyond = if self.is_minimum() {
            Ordering::Less
        } else {
            Ordering::Greater
        };
        Ok(order == Some(beyond) || or_equal && order == Some(Ordering::Equal))
    }

    /// The numbers the state keeps in order, `None` for a value that is not one.
    fn sorted_number(value: &V, meter: &Meter) -> Result<Option<f64>, String> {
        let number = value.to_number(meter)?;
        Ok((!number.is_nan()).then_some(number))
    }

    fn add(&mut self, column: &[V], row: usize, meter: &Meter) -> Result<(), String> {
        meter.charge(1)?;
        let value = &column[row];
        if let State::Distinct(counts) = &mut self.state {
            let text = value.to_text(meter)?;
            meter.charge(2 + text.len() / 4)?;
            if !counts.contains_key(&text) {
                meter.allocate(2 * BLOCK_BYTES)?;
            }
            *counts.entry(text).or_default() += 1;
        }
        if is_missing(value) {
            self.missing += 1;
            return Ok(());
        }
        if matches!(value, V::Num(number) if number.is_nan()) {
            return Ok(());
        }
        self.valid += 1;
        match &mut self.state {
            State::None | State::Distinct(_) => {}
            State::Sum(total) => {
                let number = value.to_number(meter)?;
                *total = match self.op {
                    Aggregate::Product => *total * number,
                    Aggregate::Exponential(rate) | Aggregate::ExponentialB(rate) => {
                        rate * *total + number
                    }
                    _ => *total + number,
                };
            }
            State::Moments { mean, deviation } => {
                let number = value.to_number(meter)?;
                let difference = number - *mean;
                *mean += difference / self.valid as f64;
                *deviation += difference * (number - *mean);
            }
            &mut State::Extreme(extreme) => match extreme {
                Extreme::None => self.state = State::Extreme(Extreme::First(row)),
                Extreme::First(best) | Extreme::Found(best) => {
                    if self.is_beyond(value, &column[best], false, meter)? {
                        self.state = State::Extreme(Extreme::Found(row));
                    }
                }
                Extreme::Lost => {}
            },
            State::Sorted(numbers) => {
                if let Some(number) = Self::sorted_number(value, meter)? {
                    meter.allocate(2 * size_of::<f64>())?;
                    if self.moves {
                        meter.charge(8 + numbers.len() / 64)?;
                        let at = numbers.partition_point(|other| other.total_cmp(&number).is_lt());
                        numbers.insert(at, number);
                    } else {
                        numbers.push(number);
                    }
                }
            }
        }
        Ok(())
    }

    fn remove(&mut self, column: &[V], row: usize, meter: &Meter) -> Result<(), String> {
        meter.charge(1)?;
        let value = &column[row];
        if let State::Distinct(counts) = &mut self.state {
            let text = value.to_text(meter)?;
            meter.charge(2 + text.len() / 4)?;
            if let Some(count) = counts.get_mut(&text) {
                *count -= 1;
                if *count == 0 {
                    counts.remove(&text);
                }
            }
        }
        if is_missing(value) {
            self.missing -= 1;
            return Ok(());
        }
        if matches!(value, V::Num(number) if number.is_nan()) {
            return Ok(());
        }
        self.valid -= 1;
        match &mut self.state {
            State::None | State::Distinct(_) => {}
            State::Sum(total) => {
                let number = value.to_number(meter)?;
                // Windows have no exponential averages.
                *total = match self.op {
                    Aggregate::Product => *total / number,
                    _ => *total - number,
                };
            }
            State::Moments { mean, deviation } => {
                let number = value.to_number(meter)?;
                let difference = number - *mean;
                *mean -= if self.valid != 0 {
                    difference / self.valid as f64
                } else {
                    *mean
                };
                *deviation -= difference * (number - *mean);
            }
            &mut State::Extreme(extreme) => {
                if let Extreme::First(best) | Extreme::Found(best) = extreme
                    && self.is_beyond(value, &column[best], true, meter)?
                {
                    self.state = State::Extreme(Extreme::Lost);
                }
            }
            State::Sorted(numbers) => {
                if let Some(number) = Self::sorted_number(value, meter)? {
                    meter.charge(8 + numbers.len() / 64)?;
                    let at = numbers.partition_point(|other| other.total_cmp(&number).is_lt());
                    if at < numbers.len() {
                        numbers.remove(at);
                    }
                }
            }
        }
        Ok(())
    }

    /// Vega's `extentIndex`, which also looks at empty strings.
    fn search(
        &self,
        column: &[V],
        range: Range<usize>,
        meter: &Meter,
    ) -> Result<Option<usize>, String> {
        let mut found = None;
        for row in range {
            meter.charge(1)?;
            let value = &column[row];
            let is_better = match found {
                _ if value.is_nullish() => false,
                None => !matches!(value, V::Num(number) | V::Date(number) if number.is_nan()),
                Some(best) => self.is_beyond(value, &column[best], false, meter)?,
            };
            if is_better {
                found = Some(row);
            }
        }
        Ok(found)
    }

    /// The result for the values in `range`, which are those added and not removed.
    fn value(
        &mut self,
        column: &[V],
        range: Range<usize>,
        object: &dyn Fn(usize) -> Result<V, String>,
        meter: &Meter,
    ) -> Result<V, String> {
        meter.charge(1)?;
        let is_record = matches!(self.op, Aggregate::ArgMin | Aggregate::ArgMax);
        if let State::Extreme(extreme) = self.state
            && (matches!(extreme, Extreme::Lost)
                || is_record && !matches!(extreme, Extreme::Found(_)))
        {
            let found = self.search(column, range.clone(), meter)?;
            self.state = State::Extreme(match found {
                Some(row) if is_record => {
                    // The search is repeated until another value takes its place.
                    let result = object(row);
                    self.state = State::Extreme(extreme);
                    return result;
                }
                Some(row) => Extreme::Found(row),
                None => Extreme::None,
            });
        }
        let valid = self.valid as f64;
        let number = match (self.op, &mut self.state) {
            (Aggregate::Count, _) => range.len() as f64,
            (Aggregate::CountValues, _) => (self.valid + self.missing) as f64,
            (Aggregate::Valid, _) => valid,
            (Aggregate::Missing, _) => self.missing as f64,
            (Aggregate::Values, _) => {
                meter.allocate(BLOCK_BYTES + range.len() * VALUE_BYTES)?;
                let records = range.map(object).collect::<Result<_, _>>()?;
                return Ok(V::Array(Rc::new(records)));
            }
            (_, State::Distinct(counts)) => counts.len() as f64,
            (_, &mut State::Extreme(extreme)) => {
                return match extreme {
                    Extreme::First(row) | Extreme::Found(row) if is_record => object(row),
                    Extreme::First(row) | Extreme::Found(row) => Ok(column[row].clone()),
                    _ if is_record => Ok(V::Object(Rc::default())),
                    _ => Ok(V::Undefined),
                };
            }
            (Aggregate::Ci0 | Aggregate::Ci1, State::Sorted(numbers)) => {
                // 1000 samples of all numbers.
                meter.charge(numbers.len().saturating_mul(400))?;
                meter.allocate(numbers.len() * size_of::<f64>() + 1000 * size_of::<f64>())?;
                let Some((low, high)) = bootstrap_ci(numbers) else {
                    return Ok(V::Undefined);
                };
                if self.op == Aggregate::Ci0 { low } else { high }
            }
            (Aggregate::Quantile(share), State::Sorted(numbers)) => {
                if !self.moves {
                    let count = numbers.len();
                    meter.charge(count.saturating_mul(1 + count.max(2).ilog2() as usize) / 4)?;
                    numbers.sort_by(f64::total_cmp);
                }
                let Some(value) = quantile(numbers, share) else {
                    return Ok(V::Undefined);
                };
                value
            }
            _ if self.valid == 0 => return Ok(V::Undefined),
            (Aggregate::Exponential(rate), State::Sum(total)) => {
                *total * (1.0 - rate) / (1.0 - rate.powf(valid))
            }
            (Aggregate::ExponentialB(rate), State::Sum(total)) => *total * (1.0 - rate),
            (_, State::Sum(total)) => *total,
            (Aggregate::Mean, State::Moments { mean, .. }) => *mean,
            (op, State::Moments { deviation, .. }) => {
                let deviation = if *deviation < 0.0 { 0.0 } else { *deviation };
                match op {
                    Aggregate::VarianceP => deviation / valid,
                    Aggregate::StdevP => (deviation / valid).sqrt(),
                    _ if self.valid < 2 => return Ok(V::Undefined),
                    Aggregate::Variance => deviation / (valid - 1.0),
                    Aggregate::Stdev => (deviation / (valid - 1.0)).sqrt(),
                    _ => (deviation / (valid * (valid - 1.0))).sqrt(),
                }
            }
            _ => return Ok(V::Undefined),
        };
        Ok(V::Num(number))
    }
}

/// d3's `quantileSorted`.
pub(super) fn quantile(sorted: &[f64], share: f64) -> Option<f64> {
    let last = sorted.len().checked_sub(1)?;
    if share.is_nan() {
        return None;
    }
    if share <= 0.0 || last == 0 {
        return Some(sorted[0]);
    }
    if share >= 1.0 {
        return Some(sorted[last]);
    }
    let at = last as f64 * share;
    let below = at.floor();
    let low = sorted[below as usize];
    let high = sorted[(below as usize + 1).min(last)];
    Some(low + (high - low) * (at - below))
}

/// One operation of an aggregate and where its result goes.
struct Measure {
    op: Aggregate,
    /// Only `count` may have none.
    field: Option<Field>,
    name: Rc<str>,
}

impl Measure {
    fn parse(
        definition: &Definition<'_>,
        field: fn(&str) -> Result<Field, String>,
        rates: bool,
    ) -> Result<Self, String> {
        definition.allow(&["op", "field", "as"])?;
        let (op, _) = Aggregate::parse(definition, rates)?;
        Self::with(definition, op, field)
    }

    fn with(
        definition: &Definition<'_>,
        op: Aggregate,
        field: fn(&str) -> Result<Field, String>,
    ) -> Result<Self, String> {
        let field = if op == Aggregate::Count {
            None
        } else {
            Some(field(definition.required_text("field")?)?)
        };
        let name = definition.required_text("as")?.into();
        Ok(Self { op, field, name })
    }

    /// The result for all of `rows`.
    fn evaluate(&self, records: &[Record], rows: &[usize], meter: &Meter) -> Result<V, String> {
        let column = match &self.field {
            Some(field) => field.column(records, rows, meter)?,
            None => Vec::new(),
        };
        evaluate(self.op, &column, records, rows, meter)
    }
}

/// The result of `op` for a whole column, one value for each of `rows`.
fn evaluate(
    op: Aggregate,
    column: &[V],
    records: &[Record],
    rows: &[usize],
    meter: &Meter,
) -> Result<V, String> {
    let mut running = Running::new(op, false);
    for row in 0..column.len() {
        running.add(column, row, meter)?;
    }
    let object = |row: usize| records[rows[row]].to_object(meter);
    let value = running.value(column, 0..rows.len(), &object, meter)?;
    check(value, op, meter)
}

/// Records in records could nest without end.
fn check(value: V, op: Aggregate, meter: &Meter) -> Result<V, String> {
    if matches!(
        op,
        Aggregate::Values | Aggregate::ArgMin | Aggregate::ArgMax
    ) {
        value.check_depth(meter)?;
    }
    Ok(value)
}

/// `aggregate`: one record for each group.
struct Summary {
    measures: Vec<Measure>,
    groupby: Vec<Field>,
}

pub(super) fn aggregate(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["aggregate", "groupby"])?;
    // Vega-Lite reads these fields by their flat names.
    let mut measures =
        definition.items("aggregate", |item| Measure::parse(&item, Field::flat, true))?;
    // It keeps one name for the count.
    let last = measures.iter().rposition(|m| m.op == Aggregate::Count);
    // `exponentialb` only has the rate of an `exponential` average of the field.
    let mut rates = HashMap::new();
    for measure in &measures {
        if let (Aggregate::Exponential(rate), Some(field)) = (measure.op, &measure.field) {
            rates.entry(field.name.clone()).or_insert(rate);
        }
    }
    for measure in &mut measures {
        if let (Aggregate::ExponentialB(rate), Some(field)) = (&mut measure.op, &measure.field) {
            *rate = rates.get(&field.name).copied().unwrap_or(f64::NAN);
        }
    }
    let mut index = 0..;
    measures.retain(|m| {
        let index = index.next();
        m.op != Aggregate::Count || index == last
    });
    let groupby: Vec<_> = definition
        .texts("groupby")?
        .into_iter()
        .map(Field::flat)
        .collect::<Result<_, _>>()?;
    if measures.is_empty() && groupby.is_empty() {
        return definition.error("aggregate", "needs an operation or groupby");
    }
    Ok(Box::new(Summary { measures, groupby }))
}

impl Operation for Summary {
    fn apply(&self, records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        let new = NewRecords::new();
        let mut result = Vec::new();
        for rows in group(&records, &self.groupby, Keys::Bars, meter)? {
            let mut record = new.make(self.groupby.len() + self.measures.len(), meter)?;
            for field in &self.groupby {
                let value = field.read(&records[rows[0]], meter)?;
                record.set(&field.name, value, false, meter)?;
            }
            for measure in &self.measures {
                let value = measure.evaluate(&records, &rows, meter)?;
                record.set(&measure.name, value, false, meter)?;
            }
            result.push(record);
        }
        Ok(result)
    }
}

/// `joinaggregate`: the results of its group for each record.
struct Join {
    measures: Vec<Measure>,
    groupby: Vec<Field>,
}

pub(super) fn joinaggregate(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["joinaggregate", "groupby"])?;
    Ok(Box::new(Join {
        measures: definition.items("joinaggregate", |item| {
            Measure::parse(&item, Field::nested, false)
        })?,
        groupby: definition.fields("groupby")?,
    }))
}

impl Operation for Join {
    fn apply(&self, mut records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        for rows in group(&records, &self.groupby, Keys::Bars, meter)? {
            let mut results = Vec::with_capacity(self.measures.len());
            for field in &self.groupby {
                results.push((&field.name, field.read(&records[rows[0]], meter)?));
            }
            for measure in &self.measures {
                let value = measure.evaluate(&records, &rows, meter)?;
                results.push((&measure.name, value));
            }
            for row in rows {
                for (index, (name, value)) in results.iter().enumerate() {
                    // The values of the first record replace those with the same text.
                    if index < self.groupby.len()
                        && is_same(&records[row].get(name, meter)?, value, meter)?
                    {
                        continue;
                    }
                    records[row].set(name, value.clone(), false, meter)?;
                }
            }
        }
        Ok(records)
    }
}

fn is_same(left: &V, right: &V, meter: &Meter) -> Result<bool, String> {
    match (left, right) {
        (V::Date(left), V::Date(right)) => Ok(left == right),
        (V::Date(_) | V::Array(_) | V::Object(_), _)
        | (_, V::Date(_) | V::Array(_) | V::Object(_)) => Ok(false),
        _ => strict_equal(left, right, meter),
    }
}

/// An operation that depends on the position in a window.
#[derive(Clone, Copy)]
enum Ranked {
    RowNumber,
    Rank,
    DenseRank,
    PercentRank,
    CumeDist,
    Ntile(f64),
    /// The value so many records ahead.
    Ahead(f64),
    First,
    Last,
    Nth(usize),
    Previous,
    Next,
}

enum WindowOperation {
    Aggregate(Aggregate),
    Ranked(Ranked),
}

struct WindowMeasure {
    op: WindowOperation,
    /// The position of the field in [`Window::fields`].
    field: Option<usize>,
    name: Rc<str>,
    /// The positions of the fields that have this name.
    written: Rc<[usize]>,
}

/// `window`: running results over the ordered records of each group.
pub(super) struct Window {
    measures: Vec<WindowMeasure>,
    fields: Vec<Field>,
    groupby: Vec<Field>,
    order: Order,
    /// The first and last record of the window, counted from the current one.
    frame: [Option<f64>; 2],
    ignore_peers: bool,
}

pub(super) fn window(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["window", "groupby", "sort", "frame", "ignorePeers"])?;
    let frame = frame(definition)?.unwrap_or([None, Some(0.0)]);
    let measures = definition.items("window", |item| {
        item.allow(&["op", "field", "as", "param"])?;
        if let Some(name) = item.get("op").and_then(Value::as_str)
            && let Some((ranked, needs_field)) = ranked(name, &item)?
        {
            // Not every operation uses them.
            item.text("field")?;
            item.number("param")?;
            let field = needs_field.then(|| item.field("field")).transpose()?;
            let name = item.required_text("as")?.into();
            return Ok((WindowOperation::Ranked(ranked), field, name));
        }
        let (op, _) = Aggregate::parse(&item, false)?;
        item.number("param")?;
        let measure = Measure::with(&item, op, Field::nested)?;
        Ok((WindowOperation::Aggregate(op), measure.field, measure.name))
    })?;
    let groupby = definition.fields("groupby")?;
    let order = definition.order("sort")?;
    let ignore_peers = match definition.get("ignorePeers") {
        None => false,
        Some(Value::Bool(ignore)) => *ignore,
        Some(_) => return definition.error("ignorePeers", "must be a boolean"),
    };
    let whole = frame == [None, None];
    if whole
        && measures
            .iter()
            .all(|(op, ..)| matches!(op, WindowOperation::Aggregate(_)))
    {
        // Vega-Lite does the same.
        let measures = measures
            .into_iter()
            .filter_map(|(op, field, name)| match op {
                WindowOperation::Aggregate(op) => Some(Measure { op, field, name }),
                WindowOperation::Ranked(_) => None,
            });
        return Ok(Box::new(Join {
            measures: measures.collect(),
            groupby,
        }));
    }
    // Vega would compare the new values of some records with the old ones of others.
    let roots = order.roots();
    if let Some((.., name)) = measures.iter().find(|(.., name)| roots.contains(&**name)) {
        let what = format!(
            "of the field {} that the window writes is not supported yet",
            shown(name)
        );
        return definition.error("sort", &what);
    }
    Ok(Box::new(Window::new(
        measures,
        groupby,
        order,
        frame,
        ignore_peers,
    )))
}

/// `frame: [first, last]`.
pub(super) fn frame(definition: &Definition<'_>) -> Result<Option<[Option<f64>; 2]>, String> {
    let Some(value) = definition.get("frame") else {
        return Ok(None);
    };
    let end = |value: &Value| match value {
        Value::Null => Some(None),
        value => value
            .as_f64()
            .filter(|number| number.fract() == 0.0)
            .map(Some),
    };
    let ends = match value.as_array().map(Vec::as_slice) {
        Some([first, last]) => end(first).zip(end(last)),
        _ => None,
    };
    match ends {
        Some((Some(first), Some(last))) if first > last => {
            definition.error("frame", "must not end before it starts")
        }
        Some((first, last)) => Ok(Some([first, last])),
        None => definition.error("frame", "must be two whole numbers or null"),
    }
}

/// The operation of that name and whether it reads a field.
fn ranked(name: &str, item: &Definition<'_>) -> Result<Option<(Ranked, bool)>, String> {
    let offset = || {
        let offset = item.number("param")?.filter(|offset| *offset != 0.0);
        match offset.unwrap_or(1.0) {
            offset if offset.fract() == 0.0 => Ok(offset),
            _ => item.error("param", "must be a whole number"),
        }
    };
    Ok(Some(match name {
        "row_number" => (Ranked::RowNumber, false),
        "rank" => (Ranked::Rank, false),
        "dense_rank" => (Ranked::DenseRank, false),
        "percent_rank" => (Ranked::PercentRank, false),
        "cume_dist" => (Ranked::CumeDist, false),
        "ntile" => match item.number("param")? {
            Some(count) if count > 0.0 => (Ranked::Ntile(count), false),
            _ => return item.error("param", "must be greater than zero"),
        },
        "lag" => (Ranked::Ahead(-offset()?), true),
        "lead" => (Ranked::Ahead(offset()?), true),
        "first_value" => (Ranked::First, true),
        "last_value" => (Ranked::Last, true),
        "nth_value" => match item.number("param")? {
            Some(nth) if nth > 0.0 && nth.fract() == 0.0 => (Ranked::Nth(nth as usize - 1), true),
            _ => return item.error("param", "must be a whole number greater than zero"),
        },
        "prev_value" => (Ranked::Previous, true),
        "next_value" => (Ranked::Next, true),
        _ => return Ok(None),
    }))
}

impl Window {
    fn new(
        measures: Vec<(WindowOperation, Option<Field>, Rc<str>)>,
        groupby: Vec<Field>,
        order: Order,
        frame: [Option<f64>; 2],
        ignore_peers: bool,
    ) -> Self {
        let mut fields = Vec::new();
        // Vega runs the aggregates first.
        let (aggregates, ranked): (Vec<_>, Vec<_>) = measures
            .into_iter()
            .partition(|(op, ..)| matches!(op, WindowOperation::Aggregate(_)));
        let mut measures: Vec<_> = aggregates
            .into_iter()
            .chain(ranked)
            .map(|(op, field, name)| WindowMeasure {
                op,
                field: field.map(|field: Field| {
                    fields.push(field);
                    fields.len() - 1
                }),
                name,
                written: Rc::default(),
            })
            .collect();
        let mut columns: HashMap<&str, Vec<usize>> = HashMap::new();
        for (column, field) in fields.iter().enumerate() {
            if let Some(key) = field.as_key() {
                columns.entry(key).or_default().push(column);
            }
        }
        let columns: HashMap<&str, Rc<[usize]>> = columns
            .into_iter()
            .map(|(key, columns)| (key, columns.into()))
            .collect();
        for measure in &mut measures {
            if let Some(columns) = columns.get(&*measure.name) {
                measure.written = columns.clone();
            }
        }
        Self {
            measures,
            fields,
            groupby,
            order,
            frame,
            ignore_peers,
        }
    }

    /// One aggregate without an order, as `impute` needs.
    pub(super) fn unordered(
        op: Aggregate,
        field: Field,
        name: Rc<str>,
        groupby: Vec<Field>,
        frame: [Option<f64>; 2],
    ) -> Self {
        let measure = (WindowOperation::Aggregate(op), Some(field), name);
        Self::new(vec![measure], groupby, Order::default(), frame, false)
    }

    fn run(
        &self,
        records: &mut [Record],
        mut rows: Vec<usize>,
        meter: &Meter,
    ) -> Result<(), String> {
        self.order.sort(records, &mut rows, meter)?;
        let count = rows.len();
        let mut columns = self
            .fields
            .iter()
            .map(|field| field.column(records, &rows, meter))
            .collect::<Result<Vec<_>, _>>()?;
        let peers = self.peers(records, &rows, meter)?;
        let mut runs: Vec<_> = self
            .measures
            .iter()
            .map(|measure| match measure.op {
                WindowOperation::Aggregate(op) => {
                    (Some(Running::new(op, true)), Progress::default())
                }
                WindowOperation::Ranked(_) => (None, Progress::default()),
            })
            .collect();
        // Records in records are those from before.
        let mut results = Vec::with_capacity(self.measures.len());
        meter.allocate(
            count
                .saturating_mul(self.measures.len())
                .saturating_mul(VALUE_BYTES),
        )?;
        let clamp = |at: f64| at.clamp(0.0, count as f64) as usize;
        let mut range = 0..0;
        for at in 0..count {
            let previous = range.clone();
            let start = self.frame[0].map_or(0, |first| clamp(at as f64 + first));
            let end = self.frame[1].map_or(count, |last| clamp(at as f64 + last + 1.0));
            range = start..end;
            if let Some(peers) = peers.as_ref().filter(|_| !self.ignore_peers) {
                if start < count {
                    range.start = peers[start].start;
                }
                if end > 0 {
                    range.end = peers[end - 1].end;
                }
            }
            for (measure, (running, progress)) in self.measures.iter().zip(&mut runs) {
                let column: &[V] = measure.field.map_or(&[], |field| &columns[field]);
                let value = match (&measure.op, running) {
                    (WindowOperation::Aggregate(op), Some(running)) => {
                        if measure.field.is_some() {
                            // Like Vega, a frame that starts ahead removes values before it
                            // adds them, which leaves its mark on some operations.
                            let ahead = if running.keeps_values() {
                                previous.end..range.start
                            } else {
                                0..0
                            };
                            for row in previous.start..range.start {
                                if !ahead.contains(&row) {
                                    running.remove(column, row, meter)?;
                                }
                            }
                            for row in previous.end..range.end {
                                if !ahead.contains(&row) {
                                    running.add(column, row, meter)?;
                                }
                            }
                        }
                        let object = |row: usize| records[rows[row]].to_object(meter);
                        check(
                            running.value(column, range.clone(), &object, meter)?,
                            *op,
                            meter,
                        )?
                    }
                    (WindowOperation::Ranked(ranked), _) => {
                        // Without an order each record is a peer of its own.
                        let own = peers.as_ref().map_or(at..at + 1, |peers| peers[at].clone());
                        progress.next(*ranked, at, own, &range, column, count, meter)?
                    }
                    (WindowOperation::Aggregate(_), None) => V::Undefined,
                };
                // Later rows read what this one writes.
                meter.charge(measure.written.len())?;
                for &column in measure.written.iter() {
                    columns[column][at] = value.clone();
                }
                results.push(value);
            }
        }
        let mut results = results.into_iter();
        for row in rows {
            for (measure, value) in self.measures.iter().zip(&mut results) {
                records[row].set(&measure.name, value, false, meter)?;
            }
        }
        Ok(())
    }

    /// The records that each one compares equal to, when there is an order.
    fn peers(
        &self,
        records: &[Record],
        rows: &[usize],
        meter: &Meter,
    ) -> Result<Option<Vec<Range<usize>>>, String> {
        if self.order.is_empty() {
            return Ok(None);
        }
        let keys = self.order.keys(records, rows, meter)?;
        meter.charge(rows.len())?;
        meter.allocate(rows.len() * size_of::<Range<usize>>())?;
        let mut peers = Vec::with_capacity(rows.len());
        let mut start = 0;
        for end in 1..=rows.len() {
            if end == rows.len() || keys.compare(end - 1, end, meter)?.is_ne() {
                peers.extend(std::iter::repeat_n(start..end, end - start));
                start = end;
            }
        }
        Ok(Some(peers))
    }
}

/// What a [`Ranked`] operation remembers from one record to the next.
#[derive(Default)]
struct Progress {
    dense_rank: usize,
    previous: Option<V>,
    /// The record `next_value` found.
    found: Option<usize>,
}

impl Progress {
    #[allow(clippy::too_many_arguments)]
    fn next(
        &mut self,
        op: Ranked,
        at: usize,
        peers: Range<usize>,
        window: &Range<usize>,
        column: &[V],
        count: usize,
        meter: &Meter,
    ) -> Result<V, String> {
        meter.charge(1)?;
        let read = |at: usize| column.get(at).cloned().unwrap_or(V::Undefined);
        let cumulated = peers.end as f64 / count as f64;
        Ok(match op {
            Ranked::RowNumber => V::Num((at + 1) as f64),
            Ranked::Rank => V::Num((peers.start + 1) as f64),
            Ranked::DenseRank => {
                if at == peers.start {
                    self.dense_rank += 1;
                }
                V::Num(self.dense_rank as f64)
            }
            Ranked::PercentRank => V::Num(peers.start as f64 / (count as f64 - 1.0)),
            Ranked::CumeDist => V::Num(cumulated),
            Ranked::Ntile(tiles) => V::Num((tiles * cumulated).ceil()),
            Ranked::Ahead(offset) => {
                let target = at as f64 + offset;
                if target < 0.0 || target >= count as f64 {
                    V::Null
                } else {
                    read(target as usize)
                }
            }
            Ranked::First => read(window.start),
            Ranked::Last => window.end.checked_sub(1).map_or(V::Undefined, read),
            Ranked::Nth(nth) => match window.start.saturating_add(nth) {
                target if target < window.end => read(target),
                _ => V::Null,
            },
            Ranked::Previous => {
                let value = read(at);
                if !value.is_nullish() {
                    self.previous = Some(value);
                }
                self.previous.clone().unwrap_or(V::Null)
            }
            Ranked::Next => {
                if self.found.is_none_or(|found| found < at) {
                    let rest = column[at..].iter();
                    let step = rest.clone().take_while(|value| value.is_nullish()).count();
                    meter.charge(step)?;
                    self.found = Some(at + step);
                }
                self.found
                    .and_then(|found| column.get(found))
                    .cloned()
                    .unwrap_or(V::Null)
            }
        })
    }
}

impl Operation for Window {
    fn apply(&self, mut records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        for rows in group(&records, &self.groupby, Keys::Bars, meter)? {
            self.run(&mut records, rows, meter)?;
        }
        Ok(records)
    }
}

/// `pivot`: one record for each group with a field for each value of `field`.
struct Pivot {
    field: Field,
    value: Field,
    groupby: Vec<Field>,
    op: Aggregate,
    /// The column of the empty string: Vega falls back to the name of the operation.
    unnamed: Rc<str>,
    /// 0 for all.
    limit: usize,
}

pub(super) fn pivot(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["pivot", "value", "groupby", "op", "limit"])?;
    let (op, name) = match definition.get("op") {
        None => (Aggregate::Sum, "sum".into()),
        Some(_) => match Aggregate::parse(definition, false)? {
            (Aggregate::Count, _) => (Aggregate::CountValues, "__count__".into()),
            found => found,
        },
    };
    let limit = match definition.number("limit")?.unwrap_or(0.0) {
        limit if limit >= 0.0 && limit.fract() == 0.0 => limit as usize,
        _ => return definition.error("limit", "must be a whole number"),
    };
    Ok(Box::new(Pivot {
        field: definition.field("pivot")?,
        value: definition.field("value")?,
        groupby: definition.fields("groupby")?,
        op,
        unnamed: name.into(),
        limit,
    }))
}

impl Operation for Pivot {
    fn apply(&self, records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        let every: Vec<usize> = (0..records.len()).collect();
        let keys = self.field.column(&records, &every, meter)?;
        meter.allocate(records.len().saturating_mul(4 * size_of::<usize>()))?;
        let mut texts: Vec<Rc<str>> = Vec::with_capacity(records.len());
        let mut seen = HashSet::new();
        let mut firsts = Vec::new();
        for (row, key) in keys.iter().enumerate() {
            let text = key.to_text(meter)?;
            meter.charge(2 + text.len() / 4)?;
            if seen.insert(text.clone()) {
                meter.allocate(2 * BLOCK_BYTES)?;
                firsts.push(row);
            }
            texts.push(text);
        }
        let sorted = merge_sort(firsts.len(), meter, |a, b| {
            ascending(&keys[firsts[a]], &keys[firsts[b]], meter)
        })?;
        let mut columns: Vec<&Rc<str>> = sorted.iter().map(|&at| &texts[firsts[at]]).collect();
        if self.limit > 0 {
            columns.truncate(self.limit);
        }
        let positions: HashMap<&str, usize> = columns
            .iter()
            .enumerate()
            .map(|(position, name)| (&***name, position))
            .collect();

        let new = NewRecords::new();
        let mut result = Vec::new();
        for rows in group(&records, &self.groupby, Keys::Bars, meter)? {
            let mut record = new.make(self.groupby.len() + columns.len(), meter)?;
            for field in &self.groupby {
                let value = field.read(&records[rows[0]], meter)?;
                record.set(&field.name, value, false, meter)?;
            }
            // Each column sees NaN for the values of the others.
            let values = self.value.column(&records, &rows, meter)?;
            let mut of_column = Vec::with_capacity(rows.len());
            for &row in &rows {
                meter.charge(1 + texts[row].len() / 4)?;
                of_column.push(positions.get(&*texts[row]).copied());
            }
            meter.allocate(rows.len().saturating_mul(2 * VALUE_BYTES))?;
            let mut column = vec![V::Num(f64::NAN); rows.len()];
            for (position, name) in columns.iter().enumerate() {
                meter.charge(rows.len())?;
                for (row, value) in values.iter().enumerate() {
                    column[row] = if of_column[row] == Some(position) {
                        value.clone()
                    } else {
                        V::Num(f64::NAN)
                    };
                }
                let value = evaluate(self.op, &column, &records, &rows, meter)?;
                let name = if name.is_empty() { &self.unnamed } else { name };
                record.set(name, value, false, meter)?;
            }
            result.push(record);
        }
        Ok(result)
    }
}
