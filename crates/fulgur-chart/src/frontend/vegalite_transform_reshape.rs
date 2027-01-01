//! The Vega-Lite transforms `bin`, `timeUnit`, `stack`, `fold`, `flatten` and `impute`.

use super::bin::BinParams;
use super::expr::{BLOCK_BYTES, DATE_WORK, Meter, Record, V, VALUE_BYTES};
use super::expr_date;
use super::expr_functions::from_units;
use super::timeunit::TimeUnit;
use super::transform::{bounded, shown};
use super::transform_aggregate::{Aggregate, Window, frame};
use super::transform_table::{
    Definition, Field, Keys, NewRecords, Operation, Order, derive, group, not_a, to_number,
};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::rc::Rc;

/// `as`: a name, or a pair of names. The second of a single one is `<name>_end`.
pub(super) fn pair(value: Option<&Value>) -> Option<[String; 2]> {
    match value? {
        Value::String(name) => Some([name.clone(), format!("{name}_end")]),
        Value::Array(names) => match names.as_slice() {
            [first, second] => Some([first.as_str()?.into(), second.as_str()?.into()]),
            _ => None,
        },
        _ => None,
    }
}

fn names([first, second]: [String; 2]) -> [Rc<str>; 2] {
    [first.into(), second.into()]
}

/// `bin`: the start and the end of the bin a number is in.
struct Bin {
    field: Field,
    names: [Rc<str>; 2],
    params: BinParams,
    /// A bin starts here.
    anchor: Option<f64>,
}

pub(super) fn bin(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["bin", "field", "as"])?;
    let Some(names) = pair(definition.get("as")).map(names) else {
        return definition.error("as", "must be a name or two names");
    };
    let mut anchor = None;
    let params = match definition.get("bin") {
        Some(Value::Bool(true)) => BinParams::default(),
        Some(Value::Object(params)) => {
            let mut params: Map<_, _> = params.clone();
            params.retain(|_, value| !value.is_null());
            if let Some(value) = params.remove("anchor") {
                anchor = value.as_f64();
                if anchor.is_none() {
                    return definition.error("bin.anchor", "must be a number");
                }
            }
            BinParams::parse(&params, definition.path, super::bin::DEFAULT_MAXBINS)?
        }
        _ => return definition.error("bin", "must be true or an object"),
    };
    Ok(Box::new(Bin {
        field: Field::flat(definition.required_text("field")?)?,
        names,
        params,
        anchor,
    }))
}

impl Operation for Bin {
    fn apply(&self, mut records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        meter.allocate(records.len().saturating_mul(VALUE_BYTES))?;
        let mut numbers = Vec::with_capacity(records.len());
        let mut extent: Option<(f64, f64)> = None;
        for record in &records {
            let number = to_number(&self.field.read(record, meter)?, meter)?;
            if let Some(number) = number.filter(|number| !number.is_nan()) {
                let (low, high) = extent.unwrap_or((number, number));
                extent = Some((low.min(number), high.max(number)));
            }
            numbers.push(number);
        }
        // Without any number nothing has a bin.
        let has_bins = extent.is_some() || self.params.has_extent();
        let (low, high) = extent.unwrap_or((0.0, 0.0));
        let mut bins = self.params.bins(low, high).aligned();
        if !(bins.start.is_finite() && bins.stop.is_finite() && bins.step > 0.0) {
            return Err(format!(
                "field {} could not be divided into finite bins",
                shown(&self.field.name)
            ));
        }
        if let Some(anchor) = self.anchor {
            let shift =
                anchor - (bins.start + bins.step * ((anchor - bins.start) / bins.step).floor());
            bins.start += shift;
            bins.stop += shift;
        }
        for (record, number) in records.iter_mut().zip(numbers) {
            let [start, end] = match number {
                None => [V::Null, V::Null],
                Some(number) if number.is_nan() || !has_bins => {
                    [V::Num(f64::NAN), V::Num(f64::NAN)]
                }
                Some(number) => {
                    let start = match bins.bin_start(number) {
                        Some(start) => start,
                        None if number < bins.start => f64::NEG_INFINITY,
                        None => f64::INFINITY,
                    };
                    // The way Vega rounds it.
                    let end = bins.start + bins.step * (1.0 + (start - bins.start) / bins.step);
                    [V::Num(start), V::Num(end)]
                }
            };
            record.set(&self.names[0], start, false, meter)?;
            record.set(&self.names[1], end, false, meter)?;
        }
        Ok(records)
    }
}

/// `timeUnit`: the start and the end of the unit a time is in.
struct Truncate {
    field: Field,
    names: [Rc<str>; 2],
    unit: TimeUnit,
}

pub(super) fn time_unit(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["timeUnit", "field", "as"])?;
    let unit = match definition.get("timeUnit") {
        Some(Value::String(unit)) => unit.as_str(),
        Some(Value::Object(params)) => {
            // Every time is UTC.
            let other = params
                .keys()
                .find(|key| !matches!(key.as_str(), "unit" | "utc"));
            if let Some(key) = other {
                let key = format!("timeUnit.{}", bounded(key));
                return definition.error(&key, "is not supported yet");
            }
            if params.get("utc").is_some_and(|utc| !utc.is_boolean()) {
                return definition.error("timeUnit.utc", "must be a boolean");
            }
            match params.get("unit").and_then(Value::as_str) {
                Some(unit) => unit,
                None => return definition.error("timeUnit.unit", "must be a string"),
            }
        }
        _ => return definition.error("timeUnit", "must be a string or an object"),
    };
    let name = definition.required_text("as")?;
    Ok(Box::new(Truncate {
        field: Field::flat(definition.required_text("field")?)?,
        names: names([name.into(), format!("{name}_end")]),
        unit: TimeUnit::parse(unit, definition.path)?,
    }))
}

impl Operation for Truncate {
    fn apply(&self, mut records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        for record in &mut records {
            meter.charge(2 * DATE_WORK)?;
            let value = self.field.read(record, meter)?;
            let millis = value.to_number(meter)?;
            let [start, end] = if value.is_nullish() {
                [V::Null, V::Null]
            } else if millis.is_nan() {
                [V::Date(f64::NAN), V::Date(f64::NAN)]
            } else {
                let start = expr_date::to_offset(millis).and_then(|time| self.unit.truncate(time));
                let end = start.and_then(|start| self.unit.end(start));
                let Some((start, end)) = start.zip(end) else {
                    return Err(format!(
                        "field {} is outside the supported range of dates",
                        shown(&self.field.name)
                    ));
                };
                [start, end].map(|time| {
                    V::Date((time.assume_utc().unix_timestamp_nanos() / 1_000_000) as f64)
                })
            };
            record.set(&self.names[0], start, false, meter)?;
            record.set(&self.names[1], end, false, meter)?;
        }
        Ok(records)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Offset {
    Zero,
    Center,
    Normalize,
}

/// `stack`: where a record starts and ends when those of its group are put on each other.
struct Stack {
    field: Field,
    groupby: Vec<Field>,
    order: Order,
    offset: Offset,
    names: [Rc<str>; 2],
}

/// The names `stack` writes, which are `<field>_start` and `<field>_end` by default.
pub(super) fn stack_names(step: &Map<String, Value>) -> [String; 2] {
    pair(step.get("as")).unwrap_or_else(|| {
        let field = step.get("stack").and_then(Value::as_str);
        ["start", "end"].map(|end| format!("{}_{end}", field.unwrap_or_default()))
    })
}

pub(super) fn stack(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["stack", "groupby", "offset", "sort", "as"])?;
    if definition.get("as").is_some() && pair(definition.get("as")).is_none() {
        return definition.error("as", "must be a name or two names");
    }
    let offset = match definition.text("offset")? {
        None | Some("zero") => Offset::Zero,
        Some("center") => Offset::Center,
        Some("normalize") => Offset::Normalize,
        Some(other) => {
            let what = format!("{:?} is not zero, center or normalize", bounded(other));
            return definition.error("offset", &what);
        }
    };
    Ok(Box::new(Stack {
        field: definition.field("stack")?,
        groupby: definition.fields("groupby")?,
        order: definition.order("sort")?,
        offset,
        names: names(stack_names(definition.object)),
    }))
}

impl Operation for Stack {
    fn apply(&self, mut records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        let mut groups = Vec::new();
        let mut largest = 0.0;
        for mut rows in group(&records, &self.groupby, Keys::Json, meter)? {
            let mut sum = 0.0;
            for &row in &rows {
                sum += self
                    .field
                    .read(&records[row], meter)?
                    .to_number(meter)?
                    .abs();
            }
            if sum > largest {
                largest = sum;
            }
            self.order.sort(&records, &mut rows, meter)?;
            groups.push((rows, sum));
        }
        // The start is written before the value is read again.
        let reads_start = self.field.is_key(&self.names[0]);
        for (rows, sum) in groups {
            let mut top = if self.offset == Offset::Center {
                (largest - sum) / 2.0
            } else {
                0.0
            };
            let mut below = 0.0;
            let mut total = 0.0;
            for row in rows {
                let record = &mut records[row];
                let value = self.field.read(record, meter)?.to_number(meter)?;
                let negative = self.offset == Offset::Zero && value < 0.0;
                let start = if negative { below } else { top };
                let size = if reads_start && self.offset != Offset::Zero {
                    start
                } else {
                    value
                };
                let end = match self.offset {
                    Offset::Zero => start + size,
                    Offset::Center => start + size.abs(),
                    Offset::Normalize => {
                        total += size.abs();
                        1.0 / sum * total
                    }
                };
                *(if negative { &mut below } else { &mut top }) = end;
                record.set(&self.names[0], V::Num(start), false, meter)?;
                record.set(&self.names[1], V::Num(end), false, meter)?;
            }
        }
        Ok(records)
    }
}

/// `fold`: a record for each of some fields, with the name and the value of the field.
struct Fold {
    fields: Vec<Field>,
    names: [Rc<str>; 2],
}

pub(super) fn fold_names(step: &Map<String, Value>) -> [String; 2] {
    let given = |index: usize| step.get("as").and_then(|names| names.get(index)?.as_str());
    [given(0).unwrap_or("key"), given(1).unwrap_or("value")].map(String::from)
}

pub(super) fn fold(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["fold", "as"])?;
    definition.texts("as")?;
    Ok(Box::new(Fold {
        fields: definition.fields("fold")?,
        names: names(fold_names(definition.object)),
    }))
}

impl Operation for Fold {
    fn apply(&self, records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        let mut result = Vec::new();
        for record in &records {
            for field in &self.fields {
                let mut folded = derive(record, meter)?;
                let value = field.read(record, meter)?;
                folded.set(&self.names[0], V::Str(field.name.clone()), false, meter)?;
                folded.set(&self.names[1], value, false, meter)?;
                result.push(folded);
            }
        }
        Ok(result)
    }
}

/// `flatten`: a record for each item of some arrays.
struct Flatten {
    fields: Vec<Field>,
    names: Vec<Rc<str>>,
}

pub(super) fn flatten_names(step: &Map<String, Value>) -> Vec<String> {
    let given = |index: usize| step.get("as").and_then(|names| names.get(index)?.as_str());
    let fields = step.get("flatten").and_then(Value::as_array);
    let fields = fields.into_iter().flatten().filter_map(Value::as_str);
    fields
        .enumerate()
        .map(|(index, field)| given(index).unwrap_or(field).into())
        .collect()
}

pub(super) fn flatten(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["flatten", "as"])?;
    definition.texts("as")?;
    let names = flatten_names(definition.object);
    Ok(Box::new(Flatten {
        fields: definition.fields("flatten")?,
        names: names.into_iter().map(Rc::from).collect(),
    }))
}

impl Operation for Flatten {
    fn apply(&self, records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        let mut result = Vec::new();
        'records: for record in &records {
            let mut arrays = Vec::with_capacity(self.fields.len());
            for field in &self.fields {
                match field.read(record, meter)? {
                    V::Array(items) => arrays.push(items),
                    V::Str(text) => {
                        meter.charge(text.len())?;
                        meter.allocate(text.len() * (VALUE_BYTES + BLOCK_BYTES))?;
                        let characters = text.encode_utf16().map(|unit| from_units(&[unit]));
                        arrays.push(Rc::new(characters.collect::<Result<_, _>>()?));
                    }
                    V::Undefined | V::Null => return Err(not_a(field, "an array")),
                    // Without a length there is nothing to repeat the record for.
                    _ => continue 'records,
                }
            }
            let count = arrays.iter().map(|items| items.len()).max();
            for index in 0..count.unwrap_or(0) {
                let mut flat = derive(record, meter)?;
                for (name, items) in self.names.iter().zip(&arrays) {
                    let item = items.get(index).filter(|item| !item.is_nullish());
                    flat.set(name, item.cloned().unwrap_or(V::Null), false, meter)?;
                }
                result.push(flat);
            }
        }
        Ok(result)
    }
}

/// `impute`: records for the keys a group lacks.
struct Impute {
    field: Field,
    key: Field,
    keys: Vec<V>,
    groupby: Vec<Field>,
    fill: Fill,
}

enum Fill {
    Value(V),
    /// The records get null first, then this replaces every null.
    Computed {
        window: Window,
        source: Field,
        target: Rc<str>,
    },
}

pub(super) fn impute(
    definition: &Definition<'_>,
    meter: &Meter,
) -> Result<Box<dyn Operation>, String> {
    definition.allow(&[
        "impute", "key", "keyvals", "groupby", "method", "value", "frame",
    ])?;
    let groupby = definition.fields("groupby")?;
    let field = definition.field("impute")?;
    let frame = frame(definition)?.unwrap_or([None, None]);
    let method = match definition.text("method")? {
        None | Some("value") => None,
        Some("mean") => Some(Aggregate::Mean),
        Some("median") => Some(Aggregate::Quantile(0.5)),
        Some("min") => Some(Aggregate::Min),
        Some("max") => Some(Aggregate::Max),
        Some(other) => {
            let what = format!("{:?} is not a method", bounded(other));
            return definition.error("method", &what);
        }
    };
    let fill = match method {
        None => Fill::Value(match definition.object.get("value") {
            None => V::Num(0.0),
            Some(value) => V::from_json(value, meter)?,
        }),
        Some(op) => {
            let name = definition.required_text("impute")?;
            let source: Rc<str> = format!("imputed_{name}_value").into();
            Fill::Computed {
                window: Window::unordered(
                    op,
                    field.clone(),
                    source.clone(),
                    groupby.clone(),
                    frame,
                ),
                source: Field::key(&source),
                target: name.into(),
            }
        }
    };
    let keys = match definition.get("keyvals") {
        None => Vec::new(),
        Some(Value::Array(keys)) => {
            meter.allocate(keys.len().saturating_mul(VALUE_BYTES))?;
            keys.iter()
                .map(|key| V::from_json(key, meter))
                .collect::<Result<_, _>>()?
        }
        Some(Value::Object(range)) => {
            let path = format!("{}.keyvals", definition.path);
            sequence(
                &Definition {
                    object: range,
                    path: &path,
                    strict: definition.strict,
                },
                meter,
            )?
        }
        Some(_) => return definition.error("keyvals", "must be an array or an object"),
    };
    Ok(Box::new(Impute {
        field,
        key: definition.field("key")?,
        keys,
        groupby,
        fill,
    }))
}

/// d3's `range` from `start` to before `stop`.
fn sequence(definition: &Definition<'_>, meter: &Meter) -> Result<Vec<V>, String> {
    definition.allow(&["start", "stop", "step"])?;
    let start = definition.number("start")?.unwrap_or(0.0);
    let Some(stop) = definition.number("stop")? else {
        return definition.error("stop", "must be a number");
    };
    let step = definition.number("step")?.filter(|step| *step != 0.0);
    let step = step.unwrap_or(1.0);
    let count = ((stop - start) / step).ceil().max(0.0) as usize;
    meter.charge(count)?;
    meter.allocate(count.saturating_mul(VALUE_BYTES))?;
    Ok((0..count)
        .map(|index| V::Num(start + index as f64 * step))
        .collect())
}

impl Operation for Impute {
    fn apply(&self, mut records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        let mut domain = Vec::new();
        let mut index: HashMap<Rc<str>, usize> = HashMap::new();
        let mut position = |key: &V, given: bool| -> Result<usize, String> {
            let text = key.to_text(meter)?;
            meter.charge(2 + text.len() / 4)?;
            // Repeated `keyvals` make repeated records; the last one is the key of the data.
            match index.get(&text) {
                Some(&at) if !given => Ok(at),
                _ => {
                    meter.allocate(2 * BLOCK_BYTES + VALUE_BYTES)?;
                    domain.push(key.clone());
                    index.insert(text, domain.len() - 1);
                    Ok(domain.len() - 1)
                }
            }
        };
        for key in &self.keys {
            position(key, true)?;
        }
        let mut positions = Vec::with_capacity(records.len());
        meter.allocate(records.len().saturating_mul(size_of::<usize>()))?;
        for record in &records {
            positions.push(position(&self.key.read(record, meter)?, false)?);
        }

        let new = NewRecords::new();
        let value = match &self.fill {
            Fill::Value(value) => value.clone(),
            Fill::Computed { .. } => V::Null,
        };
        let imputed: Rc<str> = "_impute".into();
        let mut added = Vec::new();
        for rows in group(&records, &self.groupby, Keys::Commas, meter)? {
            meter.charge(domain.len() / 8)?;
            meter.allocate(domain.len())?;
            let mut present = vec![false; domain.len()];
            for &row in &rows {
                present[positions[row]] = true;
            }
            let mut shared = Vec::with_capacity(self.groupby.len());
            for field in &self.groupby {
                shared.push(field.read(&records[rows[0]], meter)?);
            }
            for (key, _) in domain
                .iter()
                .zip(&present)
                .filter(|(_, present)| !**present)
            {
                let mut record = new.make(self.groupby.len() + 3, meter)?;
                record.set(&imputed, V::Bool(true), false, meter)?;
                for (field, value) in self.groupby.iter().zip(&shared) {
                    record.set(&field.name, value.clone(), false, meter)?;
                }
                record.set(&self.key.name, key.clone(), false, meter)?;
                record.set(&self.field.name, value.clone(), false, meter)?;
                added.push(record);
            }
        }
        records.append(&mut added);
        let Fill::Computed {
            window,
            source,
            target,
        } = &self.fill
        else {
            return Ok(records);
        };
        let mut records = window.apply(records, meter)?;
        for record in &mut records {
            let value = match self.field.read(record, meter)? {
                V::Null => source.read(record, meter)?,
                value => value,
            };
            record.set(target, value, false, meter)?;
        }
        Ok(records)
    }
}
