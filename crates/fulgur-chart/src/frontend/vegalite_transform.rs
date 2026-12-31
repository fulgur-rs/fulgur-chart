//! Vega-Lite `transform`. `filter` and `calculate` are here, the others in
//! `vegalite_transform_*.rs`.
//!
//! The transforms run before everything else and leave a spec without any: a view with
//! a `transform` gets the resulting records as its own `data.values`. The other parsers
//! never see the difference.
//!
//! Vega-Lite converts some fields before the transforms, which expressions can
//! observe: a field encoded as `temporal` is a time inside them, not a string, and a
//! predicate such as `{"field": "year", "gt": 2000}` compares numbers even when the data
//! holds strings. [`collect_parses`] plans these conversions the way Vega-Lite's
//! `ParseNode`s move up its data flow: to the start, or to just after the last transform
//! that writes the field.

use super::expr::{
    BLOCK_BYTES, Change, DATE_WORK, Expression, JSON_BYTES, JSON_FIELD_BYTES, Meter, Record, V,
    compare, empty_object_bytes, strict_equal,
};
use super::expr_functions::{in_range, to_date, vega_boolean, vega_date, vega_number, vega_text};
use super::timeunit::TimeUnit;
use super::transform_aggregate as aggregates;
use super::transform_reshape as reshape;
use super::transform_statistics as statistics;
use super::transform_table::{Definition, InParts, Operation};
use super::{expr_date, read_mark_name};
use crate::d3time::TimeText;
use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// Deeper views are left to the composition guard, which rejects them.
const MAX_DEPTH: usize = 64;
/// In a step within a facet: the fields that divide the records before the step reads them.
pub(super) const PARTS: &str = "\u{0}parts";
/// Nesting of `and` / `or` / `not` in a filter.
const MAX_PREDICATE_DEPTH: usize = 64;

/// Work to look at a channel or at one of its definitions.
const DEFINITION_WORK: usize = 16;
/// Work to read a date in a format of its own.
const DATE_TEXT_WORK: usize = 40;
/// Work to look at a view or at one of its steps, which every enclosing view repeats.
const VIEW_WORK: usize = 8;
/// Work to follow one key of a path.
const KEY_WORK: usize = 8;
/// Work to split a path into its keys, by byte.
const PATH_WORK: usize = 4;
/// Bytes of a path into nested objects; each of its keys takes a string.
const MAX_PATH_BYTES: usize = 4096;
const VIEW_LISTS: [&str; 4] = ["layer", "hconcat", "vconcat", "concat"];

/// Apply every `transform` in `spec` and remove it.
pub(super) fn apply_transforms(spec: &mut Value, strict: bool) -> Result<(), String> {
    apply_within(spec, strict, Meter::new())
}

fn facet_fields(view: &Value, depth: usize, fields: &mut Vec<String>) {
    let Some(view) = view.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    let channels = view.get("facet").and_then(|facet| facet.get("channels"));
    let channels = channels.and_then(Value::as_object);
    for definition in channels.into_iter().flat_map(Map::values) {
        let sort = definition.get("sort").filter(|sort| {
            let operation = sort.get("op").and_then(Value::as_str);
            matches!(operation, None | Some("min" | "max"))
        });
        for source in [Some(definition), sort] {
            let field = source.and_then(|source| source.get("field")?.as_str());
            fields.extend(field.map(str::to_owned));
        }
    }
    for child in child_views(view) {
        facet_fields(child, depth + 1, fields);
    }
}

fn apply_within(spec: &mut Value, strict: bool, meter: Meter) -> Result<(), String> {
    // Charts without transforms have no budget.
    if !has_transform(spec, 0, &Meter::with(u64::MAX, u64::MAX))? {
        remove_empty(spec, 0);
        return Ok(());
    }
    check_self_lookups(spec, &meter)?;
    let mut parts = Vec::new();
    facet_fields(spec, 0, &mut parts);
    let context = Context {
        parts,
        strict,
        meter: Rc::new(meter),
    };
    context.visit(spec, None, &mut Vec::new(), "", 0)
}

/// How Vega-Lite converts a field before the transforms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parse {
    Number,
    Text,
    Boolean,
    /// Only copies a nested field to a key of its own.
    Flatten,
    /// A date for `timeUnit`, unless something is known of the field already.
    TimeUnitInput,
    /// `encoded` when a temporal channel asks for it: the chart parsers then read the
    /// input value themselves.
    Date {
        encoded: bool,
    },
}

impl Parse {
    fn same_type(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    fn convert(self, value: &V, meter: &Meter) -> Result<V, String> {
        match self {
            Parse::Number => vega_number(value, meter),
            Parse::Text => vega_text(value, meter),
            Parse::Boolean => Ok(vega_boolean(value)),
            Parse::Flatten => Ok(value.clone()),
            Parse::Date { .. } | Parse::TimeUnitInput => vega_date(value, meter),
        }
    }

    fn is_date(self) -> bool {
        matches!(self, Parse::Date { .. } | Parse::TimeUnitInput)
    }

    /// Whether anything known of the field is as good.
    fn is_weak(self) -> bool {
        matches!(self, Parse::Flatten | Parse::TimeUnitInput)
    }
}

/// What earlier views and transforms did to a field.
#[derive(Clone, Copy, Debug)]
enum Known {
    Parsed(Parse),
    /// `data.format.parse` or a field that most transforms write: never converted
    /// implicitly.
    Fixed,
}

type Parses = BTreeMap<String, Parse>;

/// The fields a step writes.
#[derive(Default)]
struct Produced {
    fields: Vec<String>,
    /// Any field may be among them.
    all: bool,
}

/// The conversions before each step of a view and, last, after all of them.
struct Plan<'a> {
    parses: Vec<Parses>,
    /// By the first key of a field, how many steps there are up to the last that writes it.
    written: HashMap<String, usize>,
    /// Up to the last step that writes any field.
    all_written: usize,
    meter: &'a Meter,
}

impl<'a> Plan<'a> {
    fn new(meter: &'a Meter) -> Self {
        Self {
            parses: vec![Parses::new()],
            written: HashMap::new(),
            all_written: 0,
            meter,
        }
    }

    /// Ask for a conversion after the steps so far.
    fn request(&mut self, field: &str, parse: Parse) -> Result<(), String> {
        self.meter.charge(VIEW_WORK + field.len() * PATH_WORK)?;
        let written = self.written.get(&root(field)).copied().unwrap_or(0);
        let parses = &mut self.parses[written.max(self.all_written)];
        if parse.is_weak() {
            parses.entry(field.into()).or_insert(parse);
        } else {
            parses.insert(field.into(), parse);
        }
        Ok(())
    }

    fn step(&mut self, produced: Produced) -> Result<(), String> {
        let steps = self.parses.len();
        self.parses.push(Parses::new());
        for field in produced.fields {
            self.meter.charge(VIEW_WORK + field.len() * PATH_WORK)?;
            self.written.insert(root(&field), steps);
        }
        if produced.all {
            self.all_written = steps;
        }
        Ok(())
    }
}

/// The key of the record that `field` is in.
fn root(field: &str) -> String {
    nested_root(field).unwrap_or_else(|| field.into())
}

/// The records a view draws from.
#[derive(Clone)]
struct Table {
    records: Vec<Record>,
    known: BTreeMap<String, Known>,
    /// `data.format.parse` is null: no field is converted implicitly. Vega-Lite forgets this
    /// two views further down, against its documentation; here it holds for all of them.
    parse_nothing: bool,
}

impl Table {
    fn copy(&self, meter: &Meter) -> Result<Self, String> {
        let changes: usize = self.records.iter().map(|r| r.changes.len()).sum();
        meter.charge(self.records.len() + changes)?;
        meter.allocate(
            self.records.len() * (size_of::<Record>() + BLOCK_BYTES)
                + changes * size_of::<Change>(),
        )?;
        for name in self.known.keys() {
            meter.charge(8 + name.len() / 8)?;
            meter.allocate(size_of::<(String, Known)>() + BLOCK_BYTES + name.len())?;
        }
        Ok(self.clone())
    }
}

struct Context {
    /// The fields that divide facets or sort their parts, which compare texts as texts.
    parts: Vec<String>,
    strict: bool,
    meter: Rc<Meter>,
}

/// The tests of `condition`s, which are the predicates of `filter`.
pub(super) struct Tests {
    context: Context,
    compiled: Vec<Predicate>,
    expressions: Vec<Expression>,
}

impl Tests {
    /// `meter` bounds the tests of the whole spec.
    pub(super) fn new(strict: bool, meter: &Rc<Meter>) -> Self {
        Self {
            context: Context {
                parts: Vec::new(),
                strict,
                meter: Rc::clone(meter),
            },
            compiled: Vec::new(),
            expressions: Vec::new(),
        }
    }

    /// Add an expression, whose place in the results of [`Self::values`] is returned.
    pub(super) fn add_expression(&mut self, source: &str) -> Result<usize, String> {
        self.expressions
            .push(Expression::parse(source, &self.context.meter)?);
        Ok(self.expressions.len() - 1)
    }

    /// Add a test, and return the index to run it by.
    pub(super) fn add(&mut self, test: &Value, path: &str) -> Result<usize, String> {
        self.compiled
            .push(self.context.compile_predicate(test, path, 0)?);
        Ok(self.compiled.len() - 1)
    }

    /// Whether the test of this index holds for `datum`.
    pub(super) fn holds(
        &self,
        index: usize,
        datum: &Record,
        meter: &Meter,
    ) -> Result<bool, String> {
        self.compiled[index].test(datum, meter)
    }

    /// The results of every test on `record`, whose `dates` are fields that Vega-Lite reads
    /// as dates.
    pub(super) fn run(
        &self,
        record: &Map<String, Value>,
        dates: &[Rc<str>],
    ) -> Result<Vec<bool>, String> {
        let datum = self.datum(record, dates)?;
        self.compiled
            .iter()
            .map(|test| test.test(&datum, &self.context.meter))
            .collect()
    }

    /// The results of every expression on `record`, likewise.
    pub(super) fn values(
        &self,
        record: &Map<String, Value>,
        dates: &[Rc<str>],
    ) -> Result<Vec<Value>, String> {
        let meter = &self.context.meter;
        let datum = self.datum(record, dates)?;
        self.expressions
            .iter()
            .map(|expression| expression.evaluate(&datum, meter)?.to_json(meter))
            .collect()
    }

    fn datum(&self, record: &Map<String, Value>, dates: &[Rc<str>]) -> Result<Record, String> {
        let meter = &self.context.meter;
        meter.charge(record.len())?;
        meter.allocate(object_bytes(record))?;
        let mut datum = Record {
            base: Rc::new(record.clone()),
            changes: Vec::new(),
        };
        for field in dates {
            let value = datum.get(field, meter)?;
            let date = Parse::Date { encoded: true }.convert(&value, meter)?;
            datum.set(field, date, true, meter)?;
        }
        Ok(datum)
    }
}

type Encodings = Vec<Map<String, Value>>;

/// Whether the view tells how to read fields of its data.
fn has_parse(view: &Map<String, Value>) -> bool {
    let format = view.get("data").and_then(|data| data.get("format"));
    let parse = format.and_then(|format| format.get("parse"));
    parse.is_some_and(Value::is_object)
}

/// Whether `node` or a view in it has a transform step or a conversion to apply.
fn has_transform(node: &Value, depth: usize, meter: &Meter) -> Result<bool, String> {
    meter.charge(VIEW_WORK)?;
    let Some(object) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return Ok(false);
    };
    let own = object.get("transform").is_some_and(|steps| match steps {
        Value::Null => false,
        Value::Array(steps) => !steps.is_empty(),
        _ => true,
    }) || has_parse(object);
    Ok(own || any_has_transform(object, depth + 1, meter)?)
}

fn any_has_transform(
    object: &Map<String, Value>,
    depth: usize,
    meter: &Meter,
) -> Result<bool, String> {
    for child in child_views(object) {
        if has_transform(child, depth, meter)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Remove the `transform`s without a step, which leave everything as it is.
fn remove_empty(node: &mut Value, depth: usize) {
    let Some(object) = node.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    object.remove("transform");
    for key in VIEW_LISTS {
        for child in object
            .get_mut(key)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            remove_empty(child, depth + 1);
        }
    }
}

fn child_views(object: &Map<String, Value>) -> impl Iterator<Item = &Value> {
    VIEW_LISTS
        .iter()
        .filter_map(|key| object.get(*key).and_then(Value::as_array))
        .flatten()
}

/// Whether the view has data of its own, readable or not.
fn has_own_data(object: &Map<String, Value>) -> bool {
    object.get("data").is_some_and(|data| !data.is_null())
}

fn join_path(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

impl Context {
    fn visit(
        &self,
        node: &mut Value,
        inherited: Option<&Table>,
        encodings: &mut Encodings,
        path: &str,
        depth: usize,
    ) -> Result<(), String> {
        if !has_transform(node, depth, &self.meter)? {
            remove_empty(node, depth);
            return Ok(());
        }
        let plan = {
            let shared: Vec<&Map<String, Value>> = encodings.iter().collect();
            collect_parses(node, &shared, depth, &self.meter)?
        };
        let mut uses = Uses::default();
        uses.collect(
            node,
            &encodings.iter().collect::<Vec<_>>(),
            depth,
            &self.meter,
        )?;
        for field in &self.parts {
            let field = uses.flat_name(field);
            uses.compared.insert(field);
        }
        let Some(object) = node.as_object_mut() else {
            return Ok(());
        };
        let steps = match object.remove("transform") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(steps)) => steps,
            Some(_) => {
                return Err(format!("{} must be an array", join_path(path, "transform")));
            }
        };
        let children_need_table = any_has_transform(object, depth + 1, &self.meter)?;
        let steps_path = join_path(path, "transform");
        let mut compiled = Vec::with_capacity(steps.len());
        for (index, step) in steps.iter().enumerate() {
            let place = format!("{steps_path}[{index}]");
            compiled.push(self.compile_step(step, &place)?);
        }

        let own_data = has_own_data(object);
        let mut table = if own_data {
            self.take_table(object, path, compiled.is_empty())?
        } else if compiled.is_empty() && !children_need_table {
            None
        } else {
            inherited.map(|table| table.copy(&self.meter)).transpose()?
        };
        // Data given by URL or name is an error of its own later.
        let has_values = object
            .get("data")
            .filter(|data| !data.is_null())
            .is_none_or(|data| data.get("values").is_some());
        if table.is_none() && !compiled.is_empty() && has_values {
            return Err(format!(
                "{steps_path} needs data.values to be an array of records"
            ));
        }
        // `data.format.parse` applies to the views without steps too.
        let mut converted = own_data
            && table
                .as_ref()
                .is_some_and(|table| table.parse_nothing || !table.known.is_empty());
        if let Some(table) = &mut table {
            if !compiled.is_empty() {
                super::color_bins::keep_numbers(object, &mut table.records, &self.meter)?;
            }
            for (index, step) in compiled.iter().enumerate() {
                converted |= self.apply_parses(table, &plan[index])?;
                self.apply_step(table, step)
                    .map_err(|error| format!("{steps_path}[{index}]: {error}"))?;
                let (produced, known) = produced(&steps[index]);
                for field in produced.fields {
                    self.meter.charge(1 + field.len() / 8)?;
                    table.known.insert(field, known);
                }
            }
            converted |= self.apply_parses(table, &plan[compiled.len()])?;
        }

        if children_need_table {
            // Encodings are shared with layers only.
            let mark = encodings.len();
            if let Some(own) = object.get("encoding").and_then(Value::as_object) {
                encodings.push(own.clone());
            }
            for key in VIEW_LISTS {
                let mut none = Vec::new();
                let shared = if key == "layer" {
                    &mut *encodings
                } else {
                    &mut none
                };
                let Some(children) = object.get_mut(key).and_then(Value::as_array_mut) else {
                    continue;
                };
                for (index, child) in children.iter_mut().enumerate() {
                    let child_path = format!("{}[{index}]", join_path(path, key));
                    self.visit(child, table.as_ref(), shared, &child_path, depth + 1)?;
                }
            }
            encodings.truncate(mark);
        } else {
            // What the children have left are lists without a step.
            remove_empty(node, depth);
        }
        let Some(object) = node.as_object_mut() else {
            return Ok(());
        };
        // Without steps or conversions the view keeps the data it has or inherits. The
        // conversions for a child with steps also reach the children without.
        if let Some(table) = table.filter(|_| converted || !compiled.is_empty()) {
            let values = self.into_values(table, &uses)?;
            match object.get_mut("data").and_then(Value::as_object_mut) {
                Some(data) => {
                    data.insert("values".into(), values);
                    remove_parse(data);
                }
                None => {
                    object.insert("data".into(), serde_json::json!({ "values": values }));
                }
            }
        }
        Ok(())
    }

    /// The records of the view's own `data.values`. `None` for other data, which the
    /// parsers report. The values stay in place when `keep`.
    fn take_table(
        &self,
        object: &mut Map<String, Value>,
        path: &str,
        keep: bool,
    ) -> Result<Option<Table>, String> {
        let Some(data) = object.get_mut("data").and_then(Value::as_object_mut) else {
            return Ok(None);
        };
        let explicit = explicit_parses(data, path)?;
        let parse_nothing = explicit.is_none();
        let explicit = explicit.unwrap_or_default();
        let is_parsed = parse_nothing || !explicit.is_empty();
        let Some(values) = data.get_mut("values").filter(|values| values.is_array()) else {
            if data.contains_key("values") && is_parsed {
                return Err(format!(
                    "{}.format.parse is only supported for an array of records",
                    join_path(path, "data")
                ));
            }
            return Ok(None);
        };
        // The parts of a map read the nested members, which a conversion does not change.
        let is_feature = |record: &Value| {
            record
                .get("geometry")
                .is_some_and(|geometry| geometry.is_object() || record["type"] == "Feature")
        };
        if !explicit.is_empty()
            && values
                .as_array()
                .is_some_and(|all| all.iter().any(is_feature))
        {
            return Err(format!(
                "{}.format.parse is not supported for GeoJSON features yet",
                join_path(path, "data")
            ));
        }
        let values = if keep {
            self.meter.allocate(json_bytes(values))?;
            values.clone()
        } else {
            values.take()
        };
        let Value::Array(values) = values else {
            return Ok(None);
        };
        self.meter.charge(values.len())?;
        self.meter.allocate(
            values
                .len()
                .saturating_mul(size_of::<Record>() + BLOCK_BYTES + JSON_BYTES),
        )?;
        let records = values
            .into_iter()
            .enumerate()
            .map(|(index, value)| match value {
                Value::Object(base) => Ok(Record {
                    base: Rc::new(base),
                    changes: Vec::new(),
                }),
                _ => Err(format!(
                    "{}.values[{index}] must be an object",
                    join_path(path, "data")
                )),
            })
            .collect::<Result<_, _>>()?;
        let mut table = Table {
            records,
            known: BTreeMap::new(),
            parse_nothing: false,
        };
        for (field, parse) in explicit {
            match parse {
                Explicit::Keep => {}
                Explicit::Convert(parse) => {
                    self.apply_parses(&mut table, &Parses::from([(field.clone(), parse)]))?;
                }
                Explicit::Dates(format) => self.parse_dates(&mut table, &field, &format)?,
            }
            table.known.insert(field, Known::Fixed);
        }
        table.parse_nothing = parse_nothing;
        Ok(Some(table))
    }

    /// Read a field of dates in a format of their own.
    fn parse_dates(&self, table: &mut Table, field: &str, format: &TimeText) -> Result<(), String> {
        let access = split_access_path(field)?;
        let flat: Rc<str> = access.join(".").into();
        for record in &mut table.records {
            self.meter.charge(DATE_TEXT_WORK + flat.len() / 8)?;
            let value = access_path(record, &access, &self.meter)?;
            let text = match &value {
                V::Undefined | V::Null => None,
                value => Some(value.to_text(&self.meter)?),
            };
            let millis = text.as_deref().and_then(|text| format.read(text));
            // Texts in another format are no dates.
            let date = millis.map_or(V::Null, |millis| V::Date(millis as f64));
            record.set(&flat, date, false, &self.meter)?;
        }
        Ok(())
    }

    /// Convert the fields that need it, and tell whether any did.
    fn apply_parses(&self, table: &mut Table, parses: &Parses) -> Result<bool, String> {
        if table.parse_nothing {
            return Ok(false);
        }
        let mut converted = false;
        for (field, parse) in parses {
            match table.known.get(field) {
                Some(Known::Fixed) => continue,
                Some(Known::Parsed(known)) if known.same_type(*parse) || parse.is_weak() => {
                    continue;
                }
                _ => {}
            }
            let access = split_access_path(field)?;
            let flat: Rc<str> = access.join(".").into();
            self.meter
                .charge(table.records.len().saturating_mul(1 + flat.len() / 8))?;
            for record in &mut table.records {
                let value = access_path(record, &access, &self.meter)?;
                let converted = parse
                    .convert(&value, &self.meter)
                    .map_err(|error| format!("field {}: {error}", shown(field)))?;
                // The chart parsers do not look into nested objects.
                let keep_input = matches!(parse, Parse::Date { encoded: true })
                    && access.len() == 1
                    && !record.changes.iter().any(|change| change.field == flat);
                record.set(&flat, converted, keep_input, &self.meter)?;
            }
            let known = match parse {
                Parse::TimeUnitInput => Parse::Date { encoded: false },
                parse => *parse,
            };
            table.known.insert(field.clone(), Known::Parsed(known));
            converted = true;
        }
        Ok(converted)
    }

    fn compile_step(&self, step: &Value, path: &str) -> Result<Step, String> {
        let object = step
            .as_object()
            .ok_or_else(|| format!("{path} must be an object"))?;
        let kind = step_kind(object).ok_or_else(|| format!("{path} is not a known transform"))?;
        let size = json_bytes(step);
        self.meter.charge(size / 16)?;
        self.meter.allocate(size_of::<Step>() + size)?;
        let definition = Definition {
            object,
            path,
            strict: self.strict,
        };
        if object[kind].is_null() && kind != "filter" {
            return definition.error(kind, "must not be null");
        }
        match kind {
            "filter" => {
                definition.allow(&["filter"])?;
                let path = format!("{path}.filter");
                let predicate = self.compile_predicate(&object["filter"], &path, 0)?;
                return Ok(Step::Filter(predicate));
            }
            "calculate" => definition.allow(&["calculate", "as"])?,
            _ => {
                if object.contains_key(PARTS) {
                    let parts = definition.fields(PARTS)?;
                    let mut inner = object.clone();
                    inner.remove(PARTS);
                    return match self.compile_step(&Value::Object(inner), path)? {
                        Step::Other(step) => Ok(Step::Other(Box::new(InParts { parts, step }))),
                        step => Ok(step),
                    };
                }
                let operation = match kind {
                    "aggregate" => aggregates::aggregate(&definition),
                    "joinaggregate" => aggregates::joinaggregate(&definition),
                    "window" => aggregates::window(&definition),
                    "pivot" => aggregates::pivot(&definition),
                    "bin" => reshape::bin(&definition),
                    "timeUnit" => reshape::time_unit(&definition),
                    "stack" => reshape::stack(&definition),
                    "fold" => reshape::fold(&definition),
                    "flatten" => reshape::flatten(&definition),
                    "impute" => reshape::impute(&definition, &self.meter),
                    "lookup" => self.compile_lookup(&definition),
                    "density" => statistics::density(&definition),
                    "quantile" => statistics::quantile(&definition, &self.meter),
                    "regression" => statistics::regression(&definition),
                    "loess" => statistics::loess(&definition),
                    "sample" => statistics::sample(&definition),
                    _ => return Err(format!("{path}.{kind} is not supported yet")),
                };
                return operation.map(Step::Other);
            }
        }
        let source = object
            .get("calculate")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{path}.calculate must be a string"))?;
        let field = object
            .get("as")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{path}.as must be a string"))?;
        let expression = Expression::parse(source, &self.meter)
            .map_err(|error| format!("{path}.calculate: {error}"))?;
        Ok(Step::Calculate(expression, field.into()))
    }

    fn compile_lookup(&self, definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
        let keys = statistics::lookup(definition, &self.meter)?;
        let path = format!("{}.from", definition.path);
        let from = definition.object["from"].as_object();
        let Some(data) = from.and_then(|from| from.get("data")) else {
            return Err(format!("{path}.data must be an object"));
        };
        self.meter.allocate(json_bytes(data))?;
        let mut from = Map::from_iter([("data".to_string(), data.clone())]);
        // Vega-Lite converts nothing here, not even what `format.parse` asks for, unless a
        // view has the same values: see `check_self_lookups`.
        if let Some(data) = from.get_mut("data").and_then(Value::as_object_mut) {
            remove_parse(data);
        }
        match self.take_table(&mut from, &path, false)? {
            Some(table) => {
                if let Some(data) = data.as_object() {
                    let path = format!("{path}.data");
                    check_keys(data, &["values", "name", "format"], &path, self.strict)?;
                }
                keys.with(&table.records, &self.meter)
            }
            None => Err(format!(
                "{path} needs data.values to be an array of records"
            )),
        }
    }

    fn compile_predicate(
        &self,
        value: &Value,
        path: &str,
        depth: usize,
    ) -> Result<Predicate, String> {
        if depth > MAX_PREDICATE_DEPTH {
            return Err(format!("{path} is nested too deeply"));
        }
        let object = match value {
            Value::String(source) => {
                return Expression::parse(source, &self.meter)
                    .map(Predicate::Expression)
                    .map_err(|error| format!("{path}: {error}"));
            }
            Value::Object(object) => object,
            _ => return Err(format!("{path} must be an expression or a predicate")),
        };
        if let Some(operator) = ["not", "and", "or"]
            .iter()
            .find(|key| object.contains_key(**key))
        {
            check_keys(object, &[*operator], path, self.strict)?;
        }
        if let Some(inner) = object.get("not") {
            let inner = self.compile_predicate(inner, &format!("{path}.not"), depth + 1)?;
            return Ok(Predicate::Not(Box::new(inner)));
        }
        for (key, build) in [
            ("and", Predicate::And as fn(Vec<Predicate>) -> Predicate),
            ("or", Predicate::Or),
        ] {
            if let Some(items) = object.get(key) {
                let items = items
                    .as_array()
                    .filter(|items| !items.is_empty())
                    .ok_or_else(|| format!("{path}.{key} must be a non-empty array"))?;
                return items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        let path = format!("{path}.{key}[{index}]");
                        self.compile_predicate(item, &path, depth + 1)
                    })
                    .collect::<Result<_, _>>()
                    .map(build);
            }
        }
        if object.contains_key("param") || object.contains_key("selection") {
            return Err(format!("{path}: parameters are not supported"));
        }
        if let Some(test) = FIELD_TESTS.iter().find(|key| object.contains_key(**key)) {
            check_keys(object, &["field", "timeUnit", *test], path, self.strict)?;
        }
        Predicate::compile_field(object, path, &self.meter)
    }

    fn apply_step(&self, table: &mut Table, step: &Step) -> Result<(), String> {
        let meter = &self.meter;
        match step {
            Step::Filter(predicate) => {
                let mut result = Ok(());
                table.records.retain(|record| {
                    result.is_ok()
                        && predicate.test(record, meter).unwrap_or_else(|error| {
                            result = Err(error);
                            false
                        })
                });
                result?;
            }
            Step::Calculate(expression, field) => {
                for record in &mut table.records {
                    meter.charge(1 + field.len() / 8)?;
                    let value = expression.evaluate(record, meter)?;
                    value.check_depth(meter)?;
                    record.set(field, value, false, meter)?;
                }
            }
            Step::Other(operation) => {
                let records = std::mem::take(&mut table.records);
                table.records = operation.apply(records, meter)?;
            }
        }
        Ok(())
    }

    /// The records as `data.values`.
    #[allow(clippy::wrong_self_convention)]
    fn into_values(&self, table: Table, uses: &Uses) -> Result<Value, String> {
        let mut values = Vec::with_capacity(table.records.len());
        for Record { base, changes } in table.records {
            // Tables without transforms in the views below own their records.
            let mut object = match Rc::try_unwrap(base) {
                Ok(object) => object,
                Err(shared) => {
                    self.meter.allocate(object_bytes(&shared))?;
                    (*shared).clone()
                }
            };
            for Change {
                field,
                value,
                keep_input,
            } in changes
            {
                // A date parse gives milliseconds, but keeps its input.
                let is_date = keep_input || matches!(value, V::Date(_));
                let is_number = is_date && uses.is_number(&field);
                if !keep_input || is_number || uses.is_category(&field) {
                    self.meter.charge(1 + field.len() / 8)?;
                    self.meter.allocate(JSON_FIELD_BYTES + field.len())?;
                    // JSON has no undefined, NaN or infinity. The first is like a missing
                    // field; the others are as invalid as null, but another category.
                    if matches!(value, V::Undefined) {
                        object.remove(&*field);
                        continue;
                    }
                    if let V::Num(number) | V::Date(number) = value
                        && !number.is_finite()
                        && (uses.exact.contains(&*field)
                            // Aggregates skip NaN, but not an invalid date.
                            || (number.is_infinite() || matches!(value, V::Date(_)))
                                && uses.bounded.contains(&*field))
                    {
                        return Err(format!(
                            "field {} is NaN, infinite or an invalid date in a record, which \
                             categories, texts and aggregates do not support yet",
                            shown(&field)
                        ));
                    }
                    // The parsers read times from strings and numbers from numbers.
                    let value = match value {
                        V::Num(millis) if uses.is_time(&field) => V::Date(expr_date::clip(millis)),
                        V::Date(millis) if is_number => V::Num(millis),
                        // Scales of numbers read these as JavaScript does.
                        V::Bool(value) if uses.is_only_scaled(&field) => {
                            V::Num(f64::from(u8::from(value)))
                        }
                        V::Str(ref text)
                            if uses.is_only_scaled(&field)
                                && !uses.paths.contains(&*field)
                                && !text.trim().is_empty() =>
                        {
                            let number = value.to_number(&self.meter)?;
                            if number.is_finite() {
                                V::Num(number)
                            } else {
                                value
                            }
                        }
                        value => value,
                    };
                    let value = value.to_json(&self.meter)?;
                    for spelling in uses.spellings.get(&*field).into_iter().flatten() {
                        self.meter
                            .allocate(JSON_FIELD_BYTES + spelling.len() + json_bytes(&value))?;
                        object.insert(spelling.clone(), value.clone());
                    }
                    object.insert(field.to_string(), value);
                }
            }
            values.push(Value::Object(object));
        }
        Ok(Value::Array(values))
    }
}

/// The transforms of Vega-Lite 6 by the key that names them, in the order it looks for them.
const TRANSFORMS: [&str; 19] = [
    "calculate",
    "filter",
    "bin",
    "timeUnit",
    "aggregate",
    "lookup",
    "window",
    "joinaggregate",
    "stack",
    "fold",
    "extent",
    "flatten",
    "pivot",
    "sample",
    "impute",
    "density",
    "quantile",
    "regression",
    "loess",
];

fn step_kind(step: &Map<String, Value>) -> Option<&'static str> {
    // `density` and `regression` have an `extent` of their own.
    let is_extent = !step.contains_key("density") && !step.contains_key("regression");
    TRANSFORMS
        .into_iter()
        .find(|kind| step.contains_key(*kind) && (is_extent || *kind != "extent"))
}

/// The fields a step writes and what is then known of them.
fn produced(step: &Value) -> (Produced, Known) {
    let mut known = Known::Fixed;
    let Some((step, kind)) = step
        .as_object()
        .and_then(|step| Some((step, step_kind(step)?)))
    else {
        return (Produced::default(), known);
    };
    let name = |step: &Value| step.get("as").and_then(Value::as_str).map(String::from);
    // `as` is required where a list of operations has it.
    let measures = || {
        let measures = step.get(kind).and_then(Value::as_array);
        measures.into_iter().flatten().filter_map(name).collect()
    };
    let fields = match kind {
        "calculate" => step
            .get("as")
            .and_then(Value::as_str)
            .map(String::from)
            .into_iter()
            .collect(),
        "bin" => {
            known = Known::Parsed(Parse::Number);
            reshape::pair(step.get("as"))
                .into_iter()
                .flatten()
                .collect()
        }
        "timeUnit" => {
            known = Known::Parsed(Parse::Date { encoded: false });
            reshape::pair(step.get("as"))
                .into_iter()
                .flatten()
                .collect()
        }
        "aggregate" | "joinaggregate" | "window" => {
            known = Known::Parsed(Parse::Number);
            measures()
        }
        "stack" => reshape::stack_names(step).into(),
        "fold" => reshape::fold_names(step).into(),
        "flatten" => reshape::flatten_names(step),
        "impute" => step
            .get("impute")
            .and_then(Value::as_str)
            .map(String::from)
            .into_iter()
            .collect(),
        _ => statistics::names(kind, step),
    };
    let all = kind == "pivot";
    (Produced { fields, all }, known)
}

/// The memory of a copy of `value` below its root.
pub(super) fn json_bytes(value: &Value) -> usize {
    match value {
        Value::String(text) => BLOCK_BYTES + text.len(),
        Value::Array(items) => {
            BLOCK_BYTES
                + items
                    .iter()
                    .map(|item| JSON_BYTES + json_bytes(item))
                    .sum::<usize>()
        }
        Value::Object(fields) => object_bytes(fields),
        _ => 0,
    }
}

fn object_bytes(fields: &Map<String, Value>) -> usize {
    fields
        .iter()
        .map(|(key, value)| JSON_FIELD_BYTES + key.len() + json_bytes(value))
        .sum::<usize>()
        + empty_object_bytes(fields.len())
}

pub(super) fn bounded(text: &str) -> String {
    bounded_error_fragment(text)
}

pub(super) fn shown(field: &str) -> String {
    format!("{:?}", bounded(field))
}

/// The fields of `data.format.parse`, `None` for a field to leave as it is.
type ExplicitParses = BTreeMap<String, Explicit>;

/// What `data.format.parse` does to a field.
enum Explicit {
    Keep,
    Convert(Parse),
    /// Dates written in this d3 time format.
    Dates(TimeText),
}

/// `data.format.parse`. It is `None` when null, which leaves all fields as they are.
fn explicit_parses(
    data: &Map<String, Value>,
    path: &str,
) -> Result<Option<ExplicitParses>, String> {
    let mut parses = ExplicitParses::new();
    let Some(parse) = data.get("format").and_then(|format| format.get("parse")) else {
        return Ok(Some(parses));
    };
    if parse.is_null() {
        return Ok(None);
    }
    let path = format!("{}.format.parse", join_path(path, "data"));
    let fields = parse
        .as_object()
        .ok_or_else(|| format!("{path} must be an object"))?;
    for (field, kind) in fields {
        let place = || format!("{path}.{}", bounded(field));
        let parse = match kind.as_str() {
            None if kind.is_null() => Explicit::Keep,
            Some("number") => Explicit::Convert(Parse::Number),
            Some("string") => Explicit::Convert(Parse::Text),
            Some("boolean") => Explicit::Convert(Parse::Boolean),
            Some("date") => Explicit::Convert(Parse::Date { encoded: true }),
            // `date` is local time, which is UTC here.
            kind => match kind.and_then(|kind| {
                kind.strip_prefix("date:")
                    .or_else(|| kind.strip_prefix("utc:"))
            }) {
                Some(format) => Explicit::Dates(
                    TimeText::new(unquoted(format))
                        .map_err(|error| format!("{}: {error}", place()))?,
                ),
                None => {
                    return Err(format!(
                        "{} must be \"number\", \"string\", \"boolean\", \"date\", \
                         \"date:'<format>'\", \"utc:'<format>'\" or null",
                        place()
                    ));
                }
            },
        };
        parses.insert(field.clone(), parse);
    }
    Ok(Some(parses))
}

/// The text within quotes, or all of it if there are none.
fn unquoted(text: &str) -> &str {
    ['"', '\'']
        .into_iter()
        .find_map(|quote| text.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(text)
}

/// Remove the applied `data.format.parse`; some marks refuse a `format`.
fn remove_parse(data: &mut Map<String, Value>) {
    if let Some(format) = data.get_mut("format").and_then(Value::as_object_mut)
        && format.remove("parse").is_some()
        && format.is_empty()
    {
        data.remove("format");
    }
}

fn check_path(path: &str) -> Result<(), String> {
    if path.len() > MAX_PATH_BYTES && path.contains(['.', '[', '\\']) {
        return Err(format!(
            "field {}: the path is longer than {MAX_PATH_BYTES} bytes",
            shown(path)
        ));
    }
    Ok(())
}

/// Vega's `splitAccessPath`: `a.b`, `a[0]`, `a['b.c']`, with `\` as escape.
pub(super) fn split_access_path(path: &str) -> Result<Vec<String>, String> {
    #[derive(PartialEq)]
    enum Bracket {
        None,
        /// Just opened: a quote may follow.
        Open,
        Plain,
        /// After the closing quote.
        Quoted,
    }
    check_path(path)?;
    let error = |what: &str| format!("field {}: {what}", shown(path));
    let mut parts = Vec::new();
    let mut part = String::new();
    let mut bracket = Bracket::None;
    let mut quote: Option<char> = None;
    let mut at_start = true;
    let mut characters = path.chars();
    while let Some(character) = characters.next() {
        let first = std::mem::replace(&mut at_start, false);
        if character == '\\' {
            part.extend(characters.next());
            if bracket == Bracket::Open {
                bracket = Bracket::Plain;
            }
        } else if quote == Some(character) {
            parts.push(std::mem::take(&mut part));
            quote = None;
            bracket = Bracket::Quoted;
        } else if quote.is_some() {
            part.push(character);
        } else if (first || bracket == Bracket::Open) && matches!(character, '"' | '\'') {
            quote = Some(character);
        } else if character == '.' && bracket == Bracket::None {
            if !part.is_empty() {
                parts.push(std::mem::take(&mut part));
            }
        } else if character == '[' {
            if !part.is_empty() {
                parts.push(std::mem::take(&mut part));
            }
            bracket = Bracket::Open;
        } else if character == ']' {
            match bracket {
                Bracket::None => return Err(error("missing opening bracket")),
                Bracket::Quoted => {}
                Bracket::Open | Bracket::Plain => parts.push(std::mem::take(&mut part)),
            }
            bracket = Bracket::None;
        } else {
            part.push(character);
            if bracket == Bracket::Open {
                bracket = Bracket::Plain;
            }
        }
    }
    if quote.is_some() {
        return Err(error("missing closing quote"));
    }
    if bracket != Bracket::None {
        return Err(error("missing closing bracket"));
    }
    if !part.is_empty() {
        parts.push(part);
    }
    Ok(parts)
}

/// The first key of a path into a nested object, `None` for a plain field.
fn nested_root(field: &str) -> Option<String> {
    if !field.contains(['.', '[']) {
        return None;
    }
    let mut access = split_access_path(field).ok()?;
    (access.len() > 1).then(|| access.swap_remove(0))
}

/// `datum["a"] && datum["a"]["b"]`.
pub(super) fn access_path(record: &Record, access: &[String], meter: &Meter) -> Result<V, String> {
    let Some((first, rest)) = access.split_first() else {
        return Ok(V::Undefined);
    };
    let mut value = record.get(first, meter)?;
    for key in rest {
        if !value.truthy() {
            break;
        }
        meter.charge(KEY_WORK)?;
        value = value.member(&V::string(key.as_str()), meter)?;
    }
    Ok(value)
}

/// The conversions the transforms of `node` and the encodings below it ask for. The
/// first ones Vega-Lite moves up to the view `node` is in.
fn collect_parses(
    node: &Value,
    encodings: &[&Map<String, Value>],
    depth: usize,
    meter: &Meter,
) -> Result<Vec<Parses>, String> {
    meter.charge(VIEW_WORK)?;
    let mut plan = Plan::new(meter);
    let Some(object) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return Ok(plan.parses);
    };
    for step in object
        .get("transform")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        meter.charge(VIEW_WORK)?;
        match step.as_object().and_then(step_kind) {
            Some("filter") => predicate_parses(&step["filter"], &mut plan, 0, meter)?,
            Some("timeUnit") => {
                if let Some(field) = step.get("field").and_then(Value::as_str) {
                    plan.request(field, Parse::TimeUnitInput)?;
                }
            }
            _ => {}
        }
        plan.step(produced(step).0)?;
    }

    let mut encodings = encodings.to_vec();
    encodings.extend(object.get("encoding").and_then(Value::as_object));
    let below = if child_views(object).next().is_some() {
        children_parses(object, &encodings, depth, meter)?
    } else {
        encoding_parses(object, &encodings, meter)?
    };
    for (field, parse) in below {
        plan.request(&field, parse)?;
    }
    Ok(plan.parses)
}

/// The data a `lookup` reads and the keys of its records that it uses, or all of them.
struct LookupSource<'a> {
    path: String,
    name: Option<&'a str>,
    /// Which of the different values.
    values: usize,
    keys: Option<Vec<String>>,
}

#[derive(Default)]
struct LookupSources<'a> {
    values: Vec<&'a [Value]>,
    lookups: Vec<LookupSource<'a>>,
}

/// Whether the records are the same, at the cost of those up to the first difference.
fn same_records(left: &[Value], right: &[Value], meter: &Meter) -> Result<bool, String> {
    meter.charge(1)?;
    if left.len() != right.len() {
        return Ok(false);
    }
    for (left, right) in left.iter().zip(right) {
        meter.charge(1 + json_bytes(left) / 8)?;
        if left != right {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The key of a field that is not in a nested object.
fn own_key(field: &str) -> Result<Option<String>, String> {
    let mut access = split_access_path(field)?;
    Ok(access.pop().filter(|_| access.is_empty()))
}

/// Vega-Lite makes one table of data with the same values. A `lookup` in the values of a
/// view then finds them as that view converts them, which is an error here.
fn check_self_lookups(spec: &Value, meter: &Meter) -> Result<(), String> {
    let mut sources = LookupSources::default();
    lookup_sources(spec, "", 0, &mut sources, meter)?;
    if sources.lookups.is_empty() {
        return Ok(());
    }
    check_lookup_views(spec, &sources, &mut Vec::new(), "", 0, meter)
}

fn lookup_sources<'a>(
    node: &'a Value,
    path: &str,
    depth: usize,
    found: &mut LookupSources<'a>,
    meter: &Meter,
) -> Result<(), String> {
    meter.charge(VIEW_WORK)?;
    let Some(object) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return Ok(());
    };
    let steps = object.get("transform").and_then(Value::as_array);
    for (index, step) in steps.into_iter().flatten().enumerate() {
        meter.charge(1)?;
        let Some(from) = step.get("lookup").and_then(|_| step.get("from")) else {
            continue;
        };
        let Some(data) = from.get("data").and_then(Value::as_object) else {
            continue;
        };
        let Some(values) = data.get("values").and_then(Value::as_array) else {
            continue;
        };
        let keys = match from.get("fields").and_then(Value::as_array) {
            None => None,
            Some(fields) => {
                let mut keys = Vec::new();
                for field in fields.iter().chain(from.get("key")) {
                    let field = field.as_str().unwrap_or_default();
                    meter.charge(VIEW_WORK + field.len() * PATH_WORK)?;
                    meter.allocate(BLOCK_BYTES + field.len())?;
                    // A path that cannot be read is an error of its own later.
                    keys.extend(own_key(field).ok().flatten());
                }
                Some(keys)
            }
        };
        let mut known = None;
        for (index, other) in found.values.iter().enumerate() {
            if same_records(other, values, meter)? {
                known = Some(index);
                break;
            }
        }
        let values = known.unwrap_or_else(|| {
            found.values.push(values);
            found.values.len() - 1
        });
        found.lookups.push(LookupSource {
            path: format!("{}[{index}]", join_path(path, "transform")),
            name: data.get("name").and_then(Value::as_str),
            values,
            keys,
        });
    }
    for key in VIEW_LISTS {
        let children = object.get(key).and_then(Value::as_array);
        for (index, child) in children.into_iter().flatten().enumerate() {
            let path = format!("{}[{index}]", join_path(path, key));
            lookup_sources(child, &path, depth + 1, found, meter)?;
        }
    }
    Ok(())
}

fn check_lookup_views<'a>(
    node: &'a Value,
    sources: &LookupSources<'_>,
    encodings: &mut Vec<&'a Map<String, Value>>,
    path: &str,
    depth: usize,
    meter: &Meter,
) -> Result<(), String> {
    meter.charge(VIEW_WORK)?;
    let Some(object) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return Ok(());
    };
    let data = object.get("data").and_then(Value::as_object);
    let values = data.and_then(|data| Some((data, data.get("values")?.as_array()?)));
    if let Some((data, values)) = values {
        let name = data.get("name").and_then(Value::as_str);
        let mut same = None;
        for (index, other) in sources.values.iter().enumerate() {
            if same_records(other, values, meter)? {
                same = Some(index);
                break;
            }
        }
        let converted = match same {
            Some(_) => {
                let parses = source_parses(node, data, encodings, path, depth, meter)?;
                converted_keys(values, &parses, meter)?
            }
            None => Vec::new(),
        };
        for lookup in &sources.lookups {
            meter.charge(1)?;
            let apart = name
                .zip(lookup.name)
                .is_some_and(|(view, from)| view != from);
            if Some(lookup.values) != same || apart {
                continue;
            }
            for key in &converted {
                let keys = lookup.keys.as_ref();
                meter.charge(1 + keys.map_or(0, Vec::len))?;
                if keys.is_none_or(|keys| keys.contains(key)) {
                    return Err(format!(
                        "{}: lookup in the values of {} finds field {} converted in Vega-Lite, \
                         which is not supported; leave a field out of from.data.values to look up \
                         in them as they are",
                        lookup.path,
                        join_path(path, "data"),
                        shown(key)
                    ));
                }
            }
        }
    }
    let mark = encodings.len();
    encodings.extend(object.get("encoding").and_then(Value::as_object));
    for key in VIEW_LISTS {
        let children = object.get(key).and_then(Value::as_array);
        for (index, child) in children.into_iter().flatten().enumerate() {
            let path = format!("{}[{index}]", join_path(path, key));
            // Encodings are shared with layers only.
            if key == "layer" {
                check_lookup_views(child, sources, encodings, &path, depth + 1, meter)?;
            } else {
                check_lookup_views(child, sources, &mut Vec::new(), &path, depth + 1, meter)?;
            }
        }
    }
    encodings.truncate(mark);
    Ok(())
}

/// The conversions of the view's own records before all of its transforms.
/// `None` stands for dates in a format of their own.
fn source_parses(
    node: &Value,
    data: &Map<String, Value>,
    encodings: &[&Map<String, Value>],
    path: &str,
    depth: usize,
    meter: &Meter,
) -> Result<BTreeMap<String, Option<Parse>>, String> {
    let some = |parses: Parses| -> BTreeMap<_, _> {
        let parses = parses.into_iter();
        parses.map(|(field, parse)| (field, Some(parse))).collect()
    };
    let Some(explicit) = explicit_parses(data, path)? else {
        // Only `timeUnit` still converts its input.
        let mut plan = Plan::new(meter);
        let steps = node.get("transform").and_then(Value::as_array);
        for step in steps.into_iter().flatten() {
            let field = step
                .get("timeUnit")
                .and_then(|_| step.get("field")?.as_str());
            if let Some(field) = field {
                plan.request(field, Parse::TimeUnitInput)?;
            }
            plan.step(produced(step).0)?;
        }
        return Ok(some(plan.parses.swap_remove(0)));
    };
    let mut parses = some(collect_parses(node, encodings, depth, meter)?.swap_remove(0));
    for (field, parse) in explicit {
        match parse {
            Explicit::Convert(parse) => parses.insert(field, Some(parse)),
            Explicit::Dates(_) => parses.insert(field, None),
            Explicit::Keep => parses.remove(&field),
        };
    }
    Ok(parses)
}

/// The keys whose values `parses` change. Nested fields are copied, not changed.
fn converted_keys(
    values: &[Value],
    parses: &BTreeMap<String, Option<Parse>>,
    meter: &Meter,
) -> Result<Vec<String>, String> {
    let mut keys = Vec::new();
    for (field, parse) in parses {
        meter.charge(VIEW_WORK + field.len() * PATH_WORK)?;
        meter.allocate(BLOCK_BYTES + field.len())?;
        let Some(key) = own_key(field)? else {
            continue;
        };
        meter.charge(values.len().saturating_mul(1 + key.len() / 8))?;
        let mut values = values.iter().filter_map(|record| record.get(&key));
        let changes = values.any(|value| match parse {
            _ if value.is_null() => false,
            None => true,
            Some(Parse::Number | Parse::Date { .. } | Parse::TimeUnitInput) => !value.is_number(),
            Some(Parse::Text) => !value.is_string(),
            Some(Parse::Boolean) => !value.is_boolean(),
            Some(Parse::Flatten) => false,
        });
        if changes {
            keys.push(key);
        }
    }
    Ok(keys)
}

/// How the views drawing from one table use its fields, by their flat names.
#[derive(Default)]
struct Uses {
    temporal: BTreeSet<String>,
    other: BTreeSet<String>,
    quantitative: BTreeSet<String>,
    /// Where NaN, an infinity or an invalid date draws something else than null does.
    exact: BTreeSet<String>,
    /// Where only an infinity or an invalid date does.
    bounded: BTreeSet<String>,
    /// What compares texts as texts, such as the largest of them.
    compared: BTreeSet<String>,
    /// The colors of lines and areas, which are split and stacked by their texts
    /// (vegalite_numbers.rs).
    paths: BTreeSet<String>,
    /// The tests of conditions, which tell a text from a number.
    tests: String,
    /// The other ways to write a field, such as `n['x']` for `n.x`. The chart parsers look
    /// a field up as it is written.
    spellings: BTreeMap<String, BTreeSet<String>>,
}

impl Uses {
    fn is_time(&self, field: &str) -> bool {
        self.temporal.contains(field) && !self.other.contains(field)
    }

    /// Whether a date parsed from text is drawn as its milliseconds, not as a time.
    fn is_category(&self, field: &str) -> bool {
        self.other.contains(field) && !self.temporal.contains(field)
    }

    fn flat_name(&mut self, field: &str) -> String {
        match split_access_path(field) {
            Ok(access) if field.contains(['[', '\\']) => {
                let flat = access.join(".");
                if flat != field {
                    let spellings = self.spellings.entry(flat.clone()).or_default();
                    spellings.insert(field.into());
                }
                flat
            }
            _ => field.into(),
        }
    }

    /// Whether a date is read as its milliseconds, by a scale or only by an aggregate or sort.
    fn is_number(&self, field: &str) -> bool {
        self.quantitative.contains(field)
            || self.bounded.contains(field)
                && !self.temporal.contains(field)
                && !self.exact.contains(field)
    }

    /// Whether the test of a condition may read the field.
    fn is_tested(&self, field: &str) -> bool {
        // An escape or a computed name may stand for any field.
        if self.tests.contains('\\') || self.tests.contains("datum[") {
            return true;
        }
        let key = field.rsplit('.').next().unwrap_or(field);
        let key: String = key.split_whitespace().collect();
        let is_part = |next: Option<char>| {
            next.is_some_and(|next| next.is_alphanumeric() || matches!(next, '_' | '$'))
        };
        let mut found = self.tests.match_indices(&key);
        found.any(|(start, _)| {
            !is_part(self.tests[..start].chars().next_back())
                && !is_part(self.tests[start + key.len()..].chars().next())
        })
    }

    fn collect_tests(&mut self, definition: &Value, meter: &Meter) -> Result<(), String> {
        let conditions = definition.get("condition").map_or(&[][..], definitions);
        for test in conditions.iter().filter_map(|branch| branch.get("test")) {
            let bytes = json_bytes(test);
            meter.charge(bytes)?;
            meter.allocate(bytes)?;
            self.tests.extend(test.to_string().split_whitespace());
        }
        Ok(())
    }

    /// Whether only scales and sums of numbers read the field.
    fn is_only_scaled(&self, field: &str) -> bool {
        self.quantitative.contains(field)
            && !self.exact.contains(field)
            && !self.compared.contains(field)
            && !self.is_tested(field)
            && !self.temporal.contains(field)
    }

    fn collect(
        &mut self,
        node: &Value,
        encodings: &[&Map<String, Value>],
        depth: usize,
        meter: &Meter,
    ) -> Result<(), String> {
        meter.charge(VIEW_WORK)?;
        let Some(object) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
            return Ok(());
        };
        let mut encodings = encodings.to_vec();
        encodings.extend(object.get("encoding").and_then(Value::as_object));
        for key in VIEW_LISTS {
            let shared: &[_] = if key == "layer" { &encodings } else { &[] };
            for child in object
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                // Such a child gets a table of its own.
                let transforms = child.get("transform").and_then(Value::as_array);
                if !child.as_object().is_some_and(has_own_data)
                    && transforms.is_none_or(Vec::is_empty)
                {
                    self.collect(child, shared, depth + 1, meter)?;
                }
            }
        }
        if child_views(object).next().is_some() {
            return Ok(());
        }
        let effective = effective_encoding(&encodings, meter)?;
        let summarizes = matches!(
            read_mark_name(object),
            Some("boxplot" | "errorbar" | "errorband")
        );
        // Stacks sort their categories by the sum of what they stack, and by the smallest
        // value of any other field, as other marks do.
        let is_stacked = |axis: &&str| {
            let axis = effective.get(*axis).copied().unwrap_or(&Value::Null);
            let is_given = |key: &str| {
                axis.get(key)
                    .is_some_and(|value| !value.is_null() && value != false)
            };
            axis["type"] == "quantitative"
                && !is_given("bin")
                && axis.get("stack").is_none_or(|_| is_given("stack"))
        };
        let field_of = |definition: &Value| -> Option<String> {
            let field = definition.get("field").and_then(Value::as_str);
            field.map(str::to_owned)
        };
        let is_position = |channel: &str| {
            matches!(
                channel,
                "x" | "y" | "xOffset" | "yOffset" | "tooltip" | "order"
            )
        };
        // With an aggregate, only parts within a category stack.
        let is_aggregated = effective.iter().any(|(_, definition)| {
            let mut definitions = definitions(definition).iter();
            definitions.any(|definition| definition.get("aggregate").is_some())
        });
        let has_parts = effective.iter().any(|(channel, definition)| {
            !is_position(channel)
                && definitions(definition).iter().any(|part| {
                    let field = field_of(part);
                    let is_place = |place: &str| {
                        effective
                            .get(place)
                            .is_some_and(|place| field_of(place) == field)
                    };
                    field.is_some()
                        && part.get("aggregate").is_none()
                        && !["x", "y", "xOffset", "yOffset"].into_iter().any(is_place)
                })
        });
        let stacks = matches!(read_mark_name(object), Some("bar" | "area"))
            && !effective.contains_key("x2")
            && !effective.contains_key("y2")
            && (has_parts || !is_aggregated)
            // Of two measures, it is not known here which one is stacked.
            && !["x", "y"].iter().all(&is_stacked);
        let axes = ["x", "y"]
            .into_iter()
            .filter(|axis| stacks && is_stacked(axis));
        let measures = axes.filter_map(|axis| effective.get(axis)?.get("field")?.as_str());
        // A field that also groups the stack is not summed.
        let measures: Vec<_> = measures
            .filter(|field| {
                let all = effective.values().flat_map(|channel| definitions(channel));
                all.filter(|channel| channel.get("field").and_then(Value::as_str) == Some(field))
                    .count()
                    == 1
            })
            .map(|field| self.flat_name(field))
            .collect();
        for (channel, definition) in &effective {
            if matches!(*channel, "tooltip" | "href" | "url" | "description" | "key") {
                continue;
            }
            for definition in definitions(definition) {
                self.collect_aggregates(definition);
                self.collect_tests(definition, meter)?;
                self.collect_smallest(definition, &effective, &measures);
                let Some(field) = definition.get("field").and_then(Value::as_str) else {
                    continue;
                };
                let field = self.flat_name(field);
                let field = field.as_str();
                let has = |key: &str| {
                    definition
                        .get(key)
                        .is_some_and(|value| !value.is_null() && value != false)
                };
                let kind = channel_type(&effective, channel, definition);
                let is_category = !matches!(kind, Some("quantitative" | "temporal"))
                    && *channel != "order"
                    && !has("aggregate")
                    && !has("bin");
                if is_category || *channel == "text" && !has("aggregate") {
                    self.exact.insert(field.into());
                }
                let counts = matches!(
                    definition.get("aggregate").and_then(Value::as_str),
                    Some("count" | "valid")
                );
                if !counts && (kind == Some("quantitative") || has("bin")) {
                    self.quantitative.insert(field.into());
                }
                if *channel == "order" {
                    self.compared.insert(field.into());
                }
                if matches!(*channel, "color" | "fill" | "stroke")
                    && matches!(read_mark_name(object), Some("line" | "area"))
                {
                    self.paths.insert(field.into());
                }
                if summarizes {
                    self.bounded.insert(field.into());
                    self.compared.insert(field.into());
                }
                match kind {
                    Some("temporal") => self.temporal.insert(field.into()),
                    // Time units read both forms.
                    _ if has("timeUnit") => false,
                    _ => self.other.insert(field.into()),
                };
            }
        }
        Ok(())
    }

    /// The field whose smallest value sorts the categories of a channel.
    fn collect_smallest(
        &mut self,
        definition: &Value,
        encoding: &Channels<'_>,
        measures: &[String],
    ) {
        let Some(sort) = definition.get("sort") else {
            return;
        };
        if sort.get("op").is_some_and(|operation| !operation.is_null()) {
            return;
        }
        let channel = sort.as_str().or_else(|| sort.get("encoding")?.as_str());
        let channel = channel.map(|channel| channel.strip_prefix('-').unwrap_or(channel));
        let sorted = channel.and_then(|channel| encoding.get(channel)).copied();
        if sorted.is_some_and(|sorted| sorted.get("aggregate").is_some()) {
            return; // It sorts by the aggregate.
        }
        let field = sorted.unwrap_or(sort).get("field").and_then(Value::as_str);
        if let Some(field) = field {
            let field = self.flat_name(field);
            if !measures.contains(&field) {
                self.compared.insert(field);
            }
        }
    }

    /// The fields that aggregates of a channel and of its sort read.
    fn collect_aggregates(&mut self, definition: &Value) {
        let sort = definition.get("sort").filter(|sort| sort.is_object());
        for (source, operation) in [(Some(definition), "aggregate"), (sort, "op")] {
            let Some(source) = source else { continue };
            let field = source.get("field").and_then(Value::as_str);
            let field = field.map(|field| self.flat_name(field));
            let field = field.as_deref();
            match (source.get(operation), field) {
                (Some(Value::String(name)), Some(field)) => {
                    match name.as_str() {
                        "count" => false,
                        "missing" | "distinct" => self.exact.insert(field.into()),
                        _ => self.bounded.insert(field.into()),
                    };
                    if matches!(name.as_str(), "min" | "max") {
                        self.compared.insert(field.into());
                    }
                }
                // {"argmax": "field"}
                (Some(Value::Object(argument)), field) => {
                    let by = argument.values().filter_map(Value::as_str);
                    let by: Vec<_> = by.map(|field| self.flat_name(field)).collect();
                    let all = by.into_iter().chain(field.map(String::from));
                    for field in all {
                        self.compared.insert(field.clone());
                        self.bounded.insert(field);
                    }
                }
                // A sort without an operation still summarizes each category.
                (None, Some(field)) if operation == "op" => {
                    self.bounded.insert(field.into());
                }
                _ => {}
            }
        }
    }
}

/// The conversions the child views share; those they disagree on stay with them.
fn children_parses(
    object: &Map<String, Value>,
    encodings: &[&Map<String, Value>],
    depth: usize,
    meter: &Meter,
) -> Result<Parses, String> {
    let mut common = Parses::new();
    let mut conflicts = BTreeSet::new();
    let mut flattened = BTreeSet::new();
    for key in VIEW_LISTS {
        let shared = if key == "layer" { encodings } else { &[] };
        for child in object
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if child.as_object().is_some_and(has_own_data) {
                continue;
            }
            for (field, parse) in collect_parses(child, shared, depth + 1, meter)?.swap_remove(0) {
                meter.charge(DEFINITION_WORK + field.len() / 8)?;
                if parse == Parse::Flatten {
                    flattened.insert(field);
                    continue;
                }
                match common.get_mut(&field) {
                    None => {
                        common.insert(field, parse);
                    }
                    Some(Parse::Date { encoded }) if parse.is_date() => {
                        *encoded |= parse == Parse::Date { encoded: true };
                    }
                    Some(known @ Parse::TimeUnitInput) if parse.is_date() => *known = parse,
                    Some(known) if *known == parse => {}
                    Some(_) => {
                        conflicts.insert(field);
                    }
                }
            }
        }
    }
    common.retain(|field, _| !conflicts.contains(field));
    // A copy suits every view; those that need another type still convert it.
    for field in flattened {
        common.insert(field, Parse::Flatten);
    }
    Ok(common)
}

type Channels<'a> = BTreeMap<&'a str, &'a Value>;

/// The channels of a view, its own over those of the enclosing layers.
/// Every leaf repeats this, so it charges for all that is then read of them.
fn effective_encoding<'a>(
    encodings: &[&'a Map<String, Value>],
    meter: &Meter,
) -> Result<Channels<'a>, String> {
    let mut effective = Channels::new();
    for encoding in encodings {
        for (channel, definition) in *encoding {
            meter.charge(DEFINITION_WORK + channel.len() / 8)?;
            for definition in definitions(definition) {
                let field = definition.get("field");
                let sort = definition.get("sort").filter(|sort| sort.is_object());
                for field in [field, sort.and_then(|sort| sort.get("field"))] {
                    check_path(field.and_then(Value::as_str).unwrap_or_default())?;
                }
                let read = [field, sort, definition.get("aggregate")];
                let read = read.into_iter().flatten().map(reading_work).sum::<usize>();
                meter.charge(DEFINITION_WORK + read)?;
            }
            effective.insert(channel, definition);
        }
    }
    Ok(effective)
}

fn reading_work(value: &Value) -> usize {
    match value {
        Value::String(text) => 1 + text.len() * PATH_WORK,
        Value::Array(items) => 1 + items.iter().map(reading_work).sum::<usize>(),
        Value::Object(fields) => {
            let values = fields.values().map(|value| 4 + reading_work(value));
            1 + values.sum::<usize>()
        }
        _ => 1,
    }
}

/// The definitions of a channel; `detail`, `order` and `tooltip` may have several.
fn definitions(definition: &Value) -> &[Value] {
    match definition {
        Value::Array(definitions) => definitions,
        definition => std::slice::from_ref(definition),
    }
}

fn channel_type<'a>(
    encoding: &Channels<'a>,
    channel: &str,
    definition: &'a Value,
) -> Option<&'a str> {
    // x2, y2, ... take the type of their main channel.
    let main = channel
        .strip_suffix('2')
        .and_then(|main| encoding.get(main));
    definition
        .get("type")
        .or_else(|| main.and_then(|main| main.get("type")))
        .and_then(Value::as_str)
}

/// Vega-Lite's `getImplicitFromEncoding`.
fn encoding_parses(
    object: &Map<String, Value>,
    encodings: &[&Map<String, Value>],
    meter: &Meter,
) -> Result<Parses, String> {
    let effective = effective_encoding(encodings, meter)?;
    let mut parses = Parses::new();
    for (channel, definition) in &effective {
        for definition in definitions(definition) {
            let Some(field) = definition.get("field").and_then(Value::as_str) else {
                continue;
            };
            let kind = channel_type(&effective, channel, definition);
            let has = |key: &str| definition.get(key).is_some_and(|value| !value.is_null());
            if kind == Some("temporal") || has("timeUnit") {
                parses.insert(field.into(), Parse::Date { encoded: true });
            } else if matches!(
                definition.get("aggregate").and_then(Value::as_str),
                Some("min" | "max")
            ) && matches!(kind, None | Some("quantitative"))
            {
                parses.insert(field.into(), Parse::Number);
            } else if nested_root(field).is_some() {
                parses.entry(field.into()).or_insert(Parse::Flatten);
            } else if let Some(sorted) = definition
                .get("sort")
                .and_then(|sort| sort.get("field"))
                .and_then(Value::as_str)
                .filter(|sorted| nested_root(sorted).is_some())
            {
                parses.entry(sorted.into()).or_insert(Parse::Flatten);
            }
        }
    }
    // Path marks connect their points in the order of the dimension.
    if matches!(read_mark_name(object), Some("line" | "area" | "trail"))
        && !effective.contains_key("order")
        && let Some(dimension) = effective.get(path_dimension(object, &effective))
        && dimension.get("type").and_then(Value::as_str) == Some("quantitative")
        && let Some(field) = dimension.get("field").and_then(Value::as_str)
    {
        parses.entry(field.into()).or_insert(Parse::Number);
    }
    Ok(parses)
}

/// The channel along which a line or an area runs (Vega-Lite's `orient`).
fn path_dimension(object: &Map<String, Value>, encoding: &BTreeMap<&str, &Value>) -> &'static str {
    let given = |channel: &str| encoding.get(channel).is_some_and(|value| !value.is_null());
    let is_measure = |channel: &str| {
        encoding.get(channel).is_some_and(|definition| {
            definition.get("type").and_then(Value::as_str) == Some("quantitative")
                && definition
                    .get("bin")
                    .is_none_or(|bin| bin.is_null() || bin == &Value::Bool(false))
        })
    };
    let ranged = read_mark_name(object) == Some("area");
    if ranged && given("y2") {
        return "x";
    }
    if ranged && given("x2") {
        return "y";
    }
    let orient = object.get("mark").and_then(|mark| mark.get("orient"));
    match orient.and_then(Value::as_str) {
        Some("horizontal") => "y",
        Some(_) => "x",
        None if is_measure("x") && !is_measure("y") => "y",
        None => "x",
    }
}

/// Vega-Lite's `getImplicitFromFilterTransform`: a field is converted to the type of the
/// value it is compared with, unless that value is falsy.
fn predicate_parses(
    filter: &Value,
    plan: &mut Plan<'_>,
    depth: usize,
    meter: &Meter,
) -> Result<(), String> {
    meter.charge(1)?;
    if depth > MAX_PREDICATE_DEPTH {
        return Ok(());
    }
    let Some(object) = filter.as_object() else {
        return Ok(());
    };
    if let Some(inner) = object.get("not") {
        return predicate_parses(inner, plan, depth + 1, meter);
    }
    for key in ["and", "or"] {
        if let Some(items) = object.get(key).and_then(Value::as_array) {
            for item in items {
                predicate_parses(item, plan, depth + 1, meter)?;
            }
            return Ok(());
        }
    }
    let Some(field) = object.get("field").and_then(Value::as_str) else {
        return Ok(());
    };
    let has_unit = object.get("timeUnit").is_some_and(|unit| !unit.is_null());
    let scalars = ["equal", "lte", "lt", "gt", "gte"];
    let lists = ["range", "oneOf", "in"];
    let first = |keys: &[&str]| keys.iter().find_map(|key| object.get(*key));
    let compared = match (first(&scalars), first(&lists)) {
        (Some(value), _) => Some(value),
        (None, Some(values)) => values.get(0),
        // `valid` looks at the field as it is.
        (None, None) => return Ok(()),
    };
    let parse = if has_unit {
        Some(Parse::Date { encoded: false })
    } else {
        match compared {
            Some(value) if is_date_time(value) => Some(Parse::Date { encoded: false }),
            Some(Value::Number(number)) if number.as_f64() != Some(0.0) => Some(Parse::Number),
            Some(Value::String(text)) if !text.is_empty() => Some(Parse::Text),
            _ => None,
        }
    };
    if let Some(parse) = parse {
        plan.request(field, parse)?;
    }
    Ok(())
}

enum Step {
    Filter(Predicate),
    Calculate(Expression, Rc<str>),
    Other(Box<dyn Operation>),
}

enum Predicate {
    Expression(Expression),
    Not(Box<Predicate>),
    And(Vec<Predicate>),
    Or(Vec<Predicate>),
    Field(Operand, Test),
}

/// The field a predicate reads.
struct Operand {
    /// The key of the record; nested fields are only there once converted.
    field: String,
    access: Vec<String>,
    unit: Unit,
}

enum Unit {
    None,
    /// A `binned` unit: the data is truncated already.
    Binned,
    Truncate(TimeUnit),
}

enum Test {
    Equal(V),
    Ordered(V, fn(Ordering) -> bool),
    OneOf(Vec<V>),
    Valid(bool),
    /// Both ends given, in either order.
    Between(V, V),
    HalfOpen(Option<V>, Option<V>),
}

/// The keys that say what a field predicate tests, in the order Vega-Lite looks at them.
const FIELD_TESTS: [&str; 9] = [
    "equal", "lt", "gt", "lte", "gte", "oneOf", "in", "valid", "range",
];

pub(super) fn check_keys(
    object: &Map<String, Value>,
    allowed: &[&str],
    path: &str,
    strict: bool,
) -> Result<(), String> {
    match object
        .keys()
        .find(|key| strict && !allowed.contains(&key.as_str()))
    {
        Some(key) => Err(format!("{path}.{} is not supported", bounded(key))),
        None => Ok(()),
    }
}

impl Predicate {
    fn compile_field(
        object: &Map<String, Value>,
        path: &str,
        meter: &Meter,
    ) -> Result<Self, String> {
        let field = object
            .get("field")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{path}.field must be a string"))?;
        let access = split_access_path(field).map_err(|error| format!("{path}: {error}"))?;
        meter.allocate(field.len() + access.len() * (size_of::<String>() + BLOCK_BYTES))?;
        let (unit, unit_name) = read_unit(object.get("timeUnit"), path)?;
        let operand = Operand {
            field: access.join("."),
            access,
            unit,
        };
        let unit_name = unit_name.as_deref();
        let read = |value: &Value, key: &str| {
            predicate_value(value, unit_name).map_err(|error| format!("{path}.{key}: {error}"))
        };
        if let Some(value) = object.get("equal") {
            return Ok(Predicate::Field(
                operand,
                Test::Equal(read(value, "equal")?),
            ));
        }
        for (key, accept) in [
            ("lt", Ordering::is_lt as fn(Ordering) -> bool),
            ("gt", Ordering::is_gt),
            ("lte", Ordering::is_le),
            ("gte", Ordering::is_ge),
        ] {
            if let Some(value) = object.get(key) {
                let test = Test::Ordered(read(value, key)?, accept);
                return Ok(Predicate::Field(operand, test));
            }
        }
        for key in ["oneOf", "in"] {
            if let Some(values) = object.get(key) {
                let values = values
                    .as_array()
                    .ok_or_else(|| format!("{path}.{key} must be an array"))?
                    .iter()
                    .map(|value| read(value, key))
                    .collect::<Result<_, _>>()?;
                return Ok(Predicate::Field(operand, Test::OneOf(values)));
            }
        }
        if let Some(valid) = object.get("valid") {
            let valid = valid
                .as_bool()
                .ok_or_else(|| format!("{path}.valid must be a boolean"))?;
            return Ok(Predicate::Field(operand, Test::Valid(valid)));
        }
        if let Some(range) = object.get("range") {
            let Some([low, high]) = range.as_array().map(Vec::as_slice) else {
                return Err(format!("{path}.range must be an array of two values"));
            };
            let end = |value: &Value| (!value.is_null()).then(|| read(value, "range")).transpose();
            let test = match (end(low)?, end(high)?) {
                (Some(low), Some(high)) => Test::Between(low, high),
                (low, high) => Test::HalfOpen(low, high),
            };
            return Ok(Predicate::Field(operand, test));
        }
        Err(format!(
            "{path} needs one of equal, lt, lte, gt, gte, range, oneOf and valid"
        ))
    }

    fn test(&self, record: &Record, meter: &Meter) -> Result<bool, String> {
        meter.charge(1)?;
        match self {
            Predicate::Expression(expression) => Ok(expression.evaluate(record, meter)?.truthy()),
            Predicate::Not(inner) => Ok(!inner.test(record, meter)?),
            Predicate::And(items) => {
                for item in items {
                    if !item.test(record, meter)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Predicate::Or(items) => {
                for item in items {
                    if item.test(record, meter)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Predicate::Field(operand, test) => test.accepts(&operand.read(record, meter)?, meter),
        }
    }
}

impl Operand {
    fn read(&self, record: &Record, meter: &Meter) -> Result<V, String> {
        let unit = match &self.unit {
            Unit::None => return record.get(&self.field, meter),
            Unit::Binned => {
                return Ok(V::Num(to_date(&record.get(&self.field, meter)?, meter)?));
            }
            Unit::Truncate(unit) => unit,
        };
        meter.charge(DATE_WORK)?;
        let millis = to_date(&access_path(record, &self.access, meter)?, meter)?;
        if millis.is_nan() {
            // Vega's quarter of an invalid date is the first.
            return Ok(V::Num(if unit.is_quarter() {
                expr_date::from_parts(&[2012.0])
            } else {
                millis
            }));
        }
        let truncated = expr_date::to_offset(millis)
            .and_then(|date| unit.truncate(date))
            .ok_or_else(|| {
                format!(
                    "field {} is outside the supported range of dates",
                    shown(&self.field)
                )
            })?;
        Ok(V::Num(
            (truncated.assume_utc().unix_timestamp_nanos() / 1_000_000) as f64,
        ))
    }
}

impl Test {
    fn accepts(&self, value: &V, meter: &Meter) -> Result<bool, String> {
        let ordered = |bound: &V, accept: fn(Ordering) -> bool| {
            Ok::<_, String>(compare(value, bound, meter)?.is_some_and(accept))
        };
        match self {
            Test::Equal(expected) => strict_equal(value, expected, meter),
            Test::Ordered(bound, accept) => ordered(bound, *accept),
            Test::OneOf(values) => {
                for expected in values {
                    meter.charge(1)?;
                    if strict_equal(value, expected, meter)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Test::Valid(valid) => {
                let finite = !value.is_nullish() && value.to_number(meter)?.is_finite();
                Ok(finite == *valid)
            }
            Test::Between(low, high) => in_range(value, (low, high), (true, true), meter),
            Test::HalfOpen(low, high) => Ok(match low {
                Some(low) => ordered(low, Ordering::is_ge)?,
                None => true,
            } && match high {
                Some(high) => ordered(high, Ordering::is_le)?,
                None => true,
            }),
        }
    }
}

fn is_binned(unit: Option<&Value>) -> bool {
    match unit {
        Some(Value::String(name)) => name.starts_with("binned"),
        Some(Value::Object(params)) => params.get("binned") == Some(&Value::Bool(true)),
        _ => false,
    }
}

/// The unit of a predicate and its name without `binned` and `utc`: every time is UTC.
fn read_unit(raw: Option<&Value>, path: &str) -> Result<(Unit, Option<String>), String> {
    let name = match raw {
        None | Some(Value::Null) => return Ok((Unit::None, None)),
        Some(Value::String(name)) => name.strip_prefix("binned").unwrap_or(name),
        Some(Value::Object(params)) => {
            if let Some(key) = params
                .keys()
                .find(|key| !matches!(key.as_str(), "unit" | "utc" | "binned"))
            {
                return Err(format!("{path}.timeUnit.{} is not supported", bounded(key)));
            }
            params
                .get("unit")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{path}.timeUnit.unit must be a string"))?
        }
        Some(_) => return Err(format!("{path}.timeUnit must be a string or an object")),
    };
    let name = name.strip_prefix("utc").unwrap_or(name);
    if name.contains("dayofyear") {
        // Vega-Lite compares with the first of January whatever the date is.
        return Err(format!("{path}.timeUnit: dayofyear is not supported here"));
    }
    let unit = TimeUnit::parse(name, path)?;
    Ok((
        if is_binned(raw) {
            Unit::Binned
        } else {
            Unit::Truncate(unit)
        },
        Some(name.to_string()),
    ))
}

const DATE_TIME_KEYS: [&str; 9] = [
    "year",
    "quarter",
    "month",
    "date",
    "day",
    "hours",
    "minutes",
    "seconds",
    "milliseconds",
];

fn is_date_time(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|object| DATE_TIME_KEYS.iter().any(|key| object.contains_key(*key)))
}

/// The milliseconds of a date that a definition with this time unit (or `""`) is given.
pub(super) fn temporal_value(value: &Value, unit: &str) -> Result<f64, String> {
    match predicate_value(value, Some(unit))? {
        V::Num(millis) if millis.is_finite() && millis.abs() <= 8.64e15 => Ok(millis),
        _ => Err("must be a date".into()),
    }
}

/// Vega-Lite's `valueExpr` with `wrapTime`: dates are compared as milliseconds.
fn predicate_value(value: &Value, unit: Option<&str>) -> Result<V, String> {
    let single = |name: &str| DATE_TIME_KEYS.contains(&name);
    let meter = Meter::new();
    match value {
        Value::Object(object) if is_date_time(value) => date_time(object).map(V::Num),
        Value::Object(_) => Err("signals and expressions are not supported here".into()),
        Value::Number(number) if unit.is_some() => {
            let number = number.as_f64().unwrap_or(f64::NAN);
            match unit.filter(|_| number < 10_000.0) {
                Some(unit) if single(unit) => {
                    let part = Map::from_iter([(unit.to_string(), value.clone())]);
                    date_time(&part).map(V::Num)
                }
                _ => Ok(V::Num(expr_date::clip(number))),
            }
        }
        Value::String(text) if unit.is_some() => match (expr_date::parse(text), unit) {
            (Ok(millis), _) => Ok(V::Num(millis)),
            // Names of months and days.
            (Err(_), Some(unit @ ("month" | "day"))) if text.parse::<f64>().is_err() => {
                let part = Map::from_iter([(unit.to_string(), value.clone())]);
                date_time(&part).map(V::Num)
            }
            (Err(error), _) => Err(error),
        },
        _ => V::from_json(value, &meter),
    }
}

/// The milliseconds of a `DateTime` object: 2012-01-01 where parts are missing.
pub(super) fn date_time(object: &Map<String, Value>) -> Result<f64, String> {
    let number = |key: &str, default: f64| match object.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_f64()
            .ok_or_else(|| format!("{key} must be a number")),
    };
    // `day` only counts on its own.
    let day = object
        .get("day")
        .filter(|_| object.keys().all(|key| key == "day"));
    let month = match (object.get("month"), object.get("quarter")) {
        (Some(month), _) => name_or_number(month, &MONTHS, "month")?,
        (None, Some(quarter)) => {
            let quarter = quarter.as_f64().ok_or("quarter must be a number")?;
            (quarter - 1.0) * 3.0
        }
        (None, None) => 0.0,
    };
    let date = match (object.get("date"), day) {
        (Some(_), _) => number("date", 1.0)?,
        (None, Some(day)) => {
            1.0 + match day.as_f64() {
                Some(day) => day % 7.0,
                None => name_or_number(day, &DAYS, "day")?,
            }
        }
        (None, None) => 1.0,
    };
    Ok(expr_date::from_parts(&[
        number("year", 2012.0)?,
        month,
        date,
        number("hours", 0.0)?,
        number("minutes", 0.0)?,
        number("seconds", 0.0)?,
        number("milliseconds", 0.0)?,
    ]))
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

const DAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

/// The index of a full or three-letter name; numbers count from 1.
fn name_or_number(value: &Value, names: &[&str], what: &str) -> Result<f64, String> {
    if let Some(number) = value.as_f64() {
        return Ok(number - 1.0);
    }
    value
        .as_str()
        .and_then(|name| {
            let name = name.to_lowercase();
            // Vega-Lite looks at the first three letters.
            let short: String = name.chars().take(3).collect();
            names.iter().position(|full| full[..3] == short)
        })
        .map(|index| index as f64)
        .ok_or_else(|| format!("{} is not a {what}", bounded(&value.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The records Vega 6 draws each view of a spec from, compiled by Vega-Lite 6.
    const VEGA: &str = include_str!("../../tests/fixtures/vegalite_transforms.json");

    /// The data of every view with a mark, in order.
    fn drawn(node: &Value, inherited: &Value, tables: &mut Vec<Value>) {
        let data = node["data"].get("values").unwrap_or(inherited);
        let object = node.as_object().unwrap();
        assert!(!object.contains_key("transform"));
        if object.contains_key("mark") {
            tables.push(data.clone());
        }
        for child in child_views(object) {
            drawn(child, data, tables);
        }
    }

    fn same(actual: Option<&Value>, expected: &Value) -> bool {
        let actual = actual.unwrap_or(&Value::Null);
        match (actual, expected) {
            // Sums and means of windows need not be rounded the same way.
            (Value::Number(a), Value::Number(b)) => {
                let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
                (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0)
            }
            (Value::Array(a), Value::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(Some(a), b))
            }
            (Value::Object(a), Value::Object(b)) => b.iter().all(|(key, b)| same(a.get(key), b)),
            // A temporal field keeps the input string, which Vega has as milliseconds.
            (Value::String(text), Value::Number(millis)) => {
                // Text has no fractions of a millisecond.
                let millis = millis.as_f64().unwrap();
                expr_date::parse(text).is_ok_and(|time| (time - millis).abs() < 1.0)
            }
            // A quantitative field has numbers, where Vega's scales read the text.
            (Value::Number(number), Value::String(text)) => {
                text.parse() == Ok(number.as_f64().unwrap())
            }
            (Value::Number(number), Value::Bool(value)) => {
                number.as_f64() == Some(f64::from(u8::from(*value)))
            }
            _ => actual == expected,
        }
    }

    /// The first value that is not as expected.
    fn difference(tables: &[Value], expected: &[Value]) -> Option<String> {
        if tables.len() != expected.len() {
            return Some(format!("{} tables, not {}", tables.len(), expected.len()));
        }
        for (table, (is, expected)) in tables.iter().zip(expected).enumerate() {
            let (is, expected) = (is.as_array().unwrap(), expected.as_array().unwrap());
            if is.len() != expected.len() {
                return Some(format!("{} records, not {}", is.len(), expected.len()));
            }
            for (row, (is, expected)) in is.iter().zip(expected).enumerate() {
                for (field, value) in expected.as_object().unwrap() {
                    if !same(is.get(field), value) {
                        let is = is.get(field).unwrap_or(&Value::Null);
                        return Some(format!("[{table}][{row}].{field} is {is}, not {value}"));
                    }
                }
            }
        }
        None
    }

    #[test]
    fn agrees_with_vega() {
        let text = std::env::var("VEGALITE_TRANSFORMS").map_or_else(
            |_| VEGA.to_string(),
            |path| std::fs::read_to_string(path).unwrap(),
        );
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let mut wrong = Vec::new();
        for case in fixture["cases"].as_array().unwrap() {
            let mut spec = case["spec"].clone();
            match spec.get("data") {
                None => spec["data"] = fixture["data"].clone(),
                Some(Value::String(name)) => spec["data"] = fixture[name].clone(),
                Some(_) => {}
            }
            let result = apply_transforms(&mut spec, false);
            let Some(expected) = case["tables"].as_array() else {
                if result.is_ok() {
                    wrong.push(format!("{} is accepted", case["spec"]));
                }
                continue;
            };
            if let Err(error) = result {
                wrong.push(format!("{}\n  {error}", case["spec"]));
                continue;
            }
            let mut tables = Vec::new();
            drawn(&spec, &Value::Null, &mut tables);
            if let Some(difference) = difference(&tables, expected) {
                wrong.push(format!("{}\n  {difference}", case["spec"]));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} differ:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    #[test]
    fn untouched_without_transforms() {
        let spec =
            json!({"mark": "bar", "data": {"values": [{"a": "1"}], "format": {"parse": "auto"}}});
        let mut result = spec.clone();
        apply_transforms(&mut result, true).unwrap();
        assert_eq!(result, spec);
    }

    #[test]
    fn invalid_results_do_not_become_null_categories() {
        let apply = |source: &str, kind: &str| {
            let mut spec = json!({
                "data": {"values": [{"c": "a"}, {"c": "", "k": 1}, {"c": null}]},
                "transform": [{"calculate": source, "as": "k"}],
                "mark": "bar",
                "encoding": {"x": {"field": "k", "type": kind}},
            });
            apply_transforms(&mut spec, true).map(|()| spec["data"]["values"].clone())
        };
        let missing = "datum.c === '' ? datum.zzz : datum.c";
        for kind in ["nominal", "quantitative"] {
            assert_eq!(
                apply(missing, kind).unwrap(),
                json!([{"c": "a", "k": "a"}, {"c": ""}, {"c": null, "k": null}])
            );
        }
        for invalid in ["NaN", "1 / 0", "datetime(NaN, 0)", "+datum.c"] {
            for kind in ["nominal", "ordinal"] {
                let error = apply(invalid, kind).unwrap_err();
                assert!(error.contains("do not support yet"), "{invalid}: {error}");
            }
        }
        assert_eq!(apply("NaN", "quantitative").unwrap()[0]["k"], Value::Null);
    }

    #[test]
    fn invalid_results_are_errors_where_null_draws_something_else() {
        let accepts = |source: &str, mark: &str, encoding: Value| {
            let mut spec = json!({
                "data": {"values": [{"c": "a"}]},
                "transform": [{"calculate": source, "as": "k"}],
                "mark": mark,
                "encoding": encoding,
            });
            apply_transforms(&mut spec, true).is_ok()
        };
        let number = |key: &str, value: Value| {
            let mut channel = json!({"field": "k", "type": "quantitative"});
            channel[key] = value;
            json!({"y": channel})
        };
        let sorted = json!({"x": {
            "field": "c", "type": "nominal", "sort": {"field": "k", "op": "mean"}
        }});
        for (mark, encoding, nan, infinite) in [
            ("point", number("title", json!("k")), true, true),
            ("bar", number("aggregate", json!("mean")), true, false),
            ("bar", number("aggregate", json!("count")), true, true),
            ("bar", number("aggregate", json!("missing")), false, false),
            ("bar", number("aggregate", json!("distinct")), false, false),
            (
                "bar",
                number("aggregate", json!({"argmax": "c"})),
                true,
                false,
            ),
            ("boxplot", number("title", json!("k")), true, false),
            ("bar", sorted, true, false),
            (
                "text",
                json!({"text": {"field": "k", "type": "quantitative"}}),
                false,
                false,
            ),
            (
                "bar",
                json!({"x": {"field": "k", "type": "ordinal", "timeUnit": "year"}}),
                false,
                false,
            ),
        ] {
            assert_eq!(
                accepts("NaN", mark, encoding.clone()),
                nan,
                "{mark} {encoding}"
            );
            for invalid in ["1 / 0", "datetime(NaN, 0)"] {
                assert_eq!(
                    accepts(invalid, mark, encoding.clone()),
                    infinite,
                    "{invalid} {mark} {encoding}"
                );
            }
        }
    }

    #[test]
    fn work_is_bounded() {
        let steps: Vec<Value> = (0..40)
            .map(|_| json!({"calculate": "datum.a + datum.a", "as": "a"}))
            .collect();
        let mut doubled =
            json!({"mark": "bar", "data": {"values": [{"a": "x"}]}, "transform": steps});
        let error = apply_within(&mut doubled, false, Meter::with(100_000, u64::MAX)).unwrap_err();
        assert!(error.contains("more computation"), "{error}");

        let steps: Vec<Value> = (0..200)
            .map(|_| json!({"calculate": "[datum.a, datum.a]", "as": "a"}))
            .collect();
        let mut nested = json!({"mark": "bar", "data": {"values": [{"a": 1}]}, "transform": steps});
        let error = apply_within(&mut nested, false, Meter::with(100_000, u64::MAX)).unwrap_err();
        assert!(error.contains("computation"), "{error}");
        let steps: Vec<Value> = (0..200)
            .map(|_| json!({"calculate": "[datum.a]", "as": "a"}))
            .collect();
        nested["data"]["values"] = json!([{"a": 1}]);
        nested["transform"] = steps.into();
        let error = apply_within(&mut nested, false, Meter::with(100_000, u64::MAX)).unwrap_err();
        assert!(error.contains("nested too deeply"), "{error}");
    }

    fn limited(values: Value, steps: Value, work: u64, memory: u64) -> Result<(), String> {
        let mut spec = json!({"mark": "bar", "data": {"values": values}, "transform": steps});
        apply_within(&mut spec, false, Meter::with(work, memory))
    }

    #[test]
    fn scans_of_many_fields_count_as_work() {
        let calculated = (0..2_000).map(|i| json!({"calculate": "1", "as": format!("f{i}")}));
        let compared = (0..2_000).map(|i| json!({"filter": {"field": format!("g{i}"), "gt": 1}}));
        for steps in [
            calculated.collect::<Vec<_>>(),
            compared.collect::<Vec<_>>(),
            vec![json!({"filter": format!("[{}]", vec!["datum.a"; 2_000].join(","))}); 200],
        ] {
            let result = limited(json!([{"a": 1}]), steps.into(), 400_000, u64::MAX);
            assert!(result.unwrap_err().contains("more computation"));
        }
    }

    #[test]
    fn parsed_steps_count_as_memory() {
        let list = format!("[{}]", vec!["0"; 1_000].join(","));
        for step in [
            json!({"calculate": list, "as": "a"}),
            json!({"filter": list}),
            json!({"filter": {"not": {"and": [list]}}}),
            json!({"filter": {"field": "a", "oneOf": vec![0; 1_000]}}),
            json!({"filter": {"field": vec!["a"; 1_000].join("."), "valid": true}}),
        ] {
            let steps = vec![step; 100];
            let error = limited(json!([]), steps.into(), u64::MAX, 2_000_000).unwrap_err();
            assert!(error.contains("more memory"), "{error}");
        }
    }

    #[test]
    fn everything_that_grows_counts_as_memory() {
        let zeros = vec!["0"; 1_000].join(",");
        let fields: Vec<String> = (0..1_000).map(|i| format!("a{i}:0")).collect();
        for calculate in [
            format!("[{zeros}]"),
            format!("[datum.a,{zeros}]"),
            format!("{{{}}}", fields.join(",")),
            format!("slice([{zeros}])"),
            "pad('', 20000)".into(),
            "split(pad('', 1000), '')".into(),
            "datum".into(),
        ] {
            let mut row = Map::from_iter([("a".to_string(), json!(1))]);
            if calculate == "datum" {
                row.extend((0..1_000).map(|i| (format!("b{i}"), json!(0))));
            }
            let run = |rows: usize| {
                let steps = json!([{"calculate": calculate, "as": "q"}]);
                limited(
                    vec![Value::from(row.clone()); rows].into(),
                    steps,
                    u64::MAX,
                    2_000_000,
                )
            };
            assert_eq!(run(1), Ok(()), "{calculate}");
            assert!(run(150).unwrap_err().contains("more memory"), "{calculate}");
        }
    }

    #[test]
    fn a_nested_field_is_not_a_calculated_one_of_its_flat_name() {
        let drawn = |field: &str, in_child: bool| {
            let encoding = json!({"y": {"field": field, "type": "quantitative"}});
            let mut spec = json!({
                "data": {"values": [{"v": 1, "n": {"x": 10}}]},
                "transform": [{"calculate": "datum.v", "as": "n.x"}],
            });
            if in_child {
                spec["layer"] = json!([{"mark": "point", "encoding": encoding}]);
            } else {
                spec["mark"] = json!("point");
                spec["encoding"] = encoding;
            }
            apply_transforms(&mut spec, true).unwrap();
            spec["data"]["values"][0][field].clone()
        };
        for in_child in [false, true] {
            assert_eq!(drawn("n.x", in_child), 1, "{in_child}");
            assert_eq!(drawn("n['x']", in_child), 10, "{in_child}");
        }
    }

    #[test]
    fn long_lookups_and_conversions_count_as_work() {
        let many = |call: &str| format!("[{}]", vec![call; 100].join(","));
        let names: Vec<_> = (0..100).map(|n| format!("{n:0>2000}")).collect();
        let object: Map<_, _> = names.iter().map(|n| (n.clone(), json!(1))).collect();
        let row = json!([{"o": object, "k": names[99]}]);
        for (call, work) in [
            ("datum.p[datum.k]", 100_000),
            ("datum.k in datum.p", 100_000),
            ("''+5e-324", 100_000),
            ("format(1e300, 'd')", 100_000),
            ("''+1.1", 5_000),
        ] {
            let steps = json!([{"calculate": "datum.o", "as": "p"}, {"filter": many(call)}]);
            let error = limited(row.clone(), steps.clone(), work, u64::MAX).unwrap_err();
            assert!(error.contains("more computation"), "{call}: {error}");
            limited(row.clone(), steps, 10_000_000, u64::MAX).unwrap();
        }
    }

    #[test]
    fn common_numbers_are_cheap_to_format() {
        // Zero and NaN have the exponent bits of the most extreme numbers.
        for value in [json!(0), json!(null), json!(12.5), json!("x")] {
            let rows = vec![json!({"n": value}); 1_000];
            let steps = json!([
                {"calculate": "format(datum.n, ',.1f') + ' ' + toNumber(datum.n)", "as": "l"},
            ]);
            limited(json!(rows), steps, 700_000, u64::MAX).unwrap();
        }
    }

    #[test]
    fn long_paths_are_refused_before_they_are_split() {
        let path = "a.".repeat(3_000);
        for (filter, encoding) in [
            (json!({"field": path, "valid": true}), json!({})),
            (
                json!("true"),
                json!({"x": {"field": path, "type": "nominal"}}),
            ),
            (
                json!("true"),
                json!({"x": {"field": "a", "type": "nominal", "sort": {"field": path}}}),
            ),
        ] {
            let mut spec = json!({
                "data": {"values": [{"a": 1}]},
                "transform": [{"filter": filter}],
                "mark": "point",
                "encoding": encoding,
            });
            let error = apply_transforms(&mut spec, false).unwrap_err();
            assert!(error.contains("longer than 4096 bytes"), "{error}");
        }
        // A plain name needs no splitting.
        let name = "a".repeat(6_000);
        let steps = json!([{"filter": {"field": name, "equal": 1}}]);
        limited(json!([{&name: 1}]), steps, 1_000_000, u64::MAX).unwrap();
    }

    #[test]
    fn repeated_walks_and_copies_count_as_work() {
        let refused = |spec: &mut Value, work: u64, memory: u64| {
            let error = apply_within(spec, false, Meter::with(work, memory)).unwrap_err();
            assert!(error.contains("than allowed"), "{error}");
        };
        // One character is indexed 1,000 times for each record.
        let steps =
            json!([{"filter": {"field": format!("s{}", "[0]".repeat(1_000)), "equal": "x"}}]);
        let rows = json!(vec![json!({"s": "x"}); 100]);
        assert!(limited(rows, steps, 500_000, u64::MAX).is_err());

        // Each layer copies what is known of the fields.
        let parse: Map<_, _> = (0..1_000).map(|n| (format!("a{n}"), Value::Null)).collect();
        let layer = json!({"mark": "point", "transform": [{"filter": "true"}]});
        let mut spec = json!({
            "data": {"values": [], "format": {"parse": parse}},
            "layer": vec![layer.clone(); 100],
        });
        refused(&mut spec.clone(), 500_000, u64::MAX);
        refused(&mut spec, u64::MAX, 1_000_000);

        // Each level looks at all the views below it.
        let mut views = vec![json!({}); 1_000];
        views.push(layer);
        let mut spec = json!({"layer": views});
        for _ in 0..30 {
            spec = json!({"layer": [spec]});
        }
        refused(&mut spec, 500_000, u64::MAX);
    }

    #[test]
    fn inherited_encodings_count_as_work() {
        let run = |views: usize| {
            let detail: Vec<_> = (0..100)
                .map(|n| json!({"field": format!("f{n}"), "type": "nominal"}))
                .collect();
            let mut spec = json!({
                "data": {"values": [{"a": 1}]},
                "transform": [{"filter": "true"}],
                "encoding": {"detail": detail},
                "layer": vec![json!({"mark": "point"}); views],
            });
            apply_within(&mut spec, false, Meter::with(1_000_000, u64::MAX))
        };
        assert!(run(10).is_ok());
        assert!(run(1_000).unwrap_err().contains("more computation"));
    }

    #[test]
    fn sorting_long_strings_counts_as_work() {
        let run = |length: usize| {
            let names = vec!["datum.s"; 1_000].join(",");
            let steps = json!([
                {"calculate": format!("pad('', {length}, 'x')"), "as": "s"},
                {"calculate": format!("length(sort([{names}]))"), "as": "n"},
            ]);
            limited(json!([{}]), steps, 10_000_000, 512 << 20)
        };
        assert!(run(100).is_ok());
        let error = run(100_000).unwrap_err();
        assert!(error.contains("more computation"), "{error}");
    }

    #[test]
    fn a_split_is_refused_before_it_is_made() {
        let steps = json!([{"calculate": "length(split(pad('', 20000000, 'x'), ''))", "as": "n"}]);
        let started = std::time::Instant::now();
        let error = limited(json!([{}]), steps, 200_000_000, 512 << 20).unwrap_err();
        assert!(error.contains("more memory"), "{error}");
        assert!(started.elapsed().as_secs() < 20);
    }

    #[test]
    fn reading_long_text_counts_as_work() {
        let many = |call: &str| format!("[{}]", vec![call; 100].join(","));
        let long = "1".repeat(20_000);
        for filter in [
            json!(many("parseInt(datum.a)")),
            json!(many("parseFloat(datum.a)")),
            json!(many("+datum.a")),
            json!(many("datum.a == (datum.a + '')")),
            json!({"or": vec![json!({"field": long, "valid": true}); 100]}),
        ] {
            let steps = json!([{"filter": filter}]);
            let result = limited(json!([{"a": long}]), steps, 100_000, u64::MAX);
            assert!(result.unwrap_err().contains("more computation"));
        }
        // Dates have a limit of their own.
        let comment = format!("2012 ({long})");
        let steps = json!([{"filter": "year(datum.a)"}]);
        let result = limited(json!([{"a": comment}]), steps, u64::MAX, u64::MAX);
        assert!(result.unwrap_err().contains("as a date"));
    }
}
