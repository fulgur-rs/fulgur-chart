//! Vega expressions (`datum.year == 2000`, `if(datum.v > 0, 'up', 'down')`, ...).
//!
//! The grammar is that of vega-expression: the operators of JavaScript without
//! assignment, plus calls of a fixed set of functions. Values follow JavaScript
//! semantics. The local time zone is UTC, as everywhere in this crate.
//!
//! What cannot be computed the same way as Vega does is an error rather than a guess:
//! unknown names, regular expressions, `random()` and `now()` (output must be
//! deterministic), and dates that cannot be read.

use super::expr_functions::{self, Builtin};
use crate::d3format::js_to_string;
use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Value};
use std::cell::Cell;
use std::cmp::Ordering;
use std::rc::Rc;

const MAX_EXPRESSION_BYTES: usize = 64 * 1024;
/// Nesting of one expression, which bounds the recursion of parser and evaluator.
const MAX_EXPRESSION_DEPTH: usize = 200;
/// Nesting of a value stored in a record.
const MAX_VALUE_DEPTH: usize = 64;
/// Work units of all transforms of one spec; see [`Meter`].
const MAX_WORK: u64 = 100_000_000;
/// Work to read or write the text of a date, or to split it into its fields.
pub(super) const DATE_WORK: usize = 10;
/// Bytes all transforms of one spec may allocate, freed ones included.
const MAX_MEMORY: u64 = 512 * 1024 * 1024;
/// Nested calls of the parser. An operand in brackets takes two.
const MAX_PARSER_NESTING: usize = 2 * MAX_EXPRESSION_DEPTH;

pub(super) const VALUE_BYTES: usize = size_of::<V>();
pub(super) const FIELD_BYTES: usize = size_of::<(Rc<str>, V)>();
/// A heap block of its own: the header, reference counts and rounding.
pub(super) const BLOCK_BYTES: usize = 32;
pub(super) const JSON_BYTES: usize = size_of::<Value>();
/// An entry of a JSON object without the bytes of its key: key, hash, slot and value.
pub(super) const JSON_FIELD_BYTES: usize = JSON_BYTES + size_of::<String>() + BLOCK_BYTES + 24;

/// What a JSON object takes beside its fields: they get room for four at least.
pub(super) fn empty_object_bytes(fields: usize) -> usize {
    3 * BLOCK_BYTES + 4usize.saturating_sub(fields) * JSON_FIELD_BYTES
}

/// Bounds the work and the memory of the transforms. An operation costs one unit of work
/// and a scan one per few elements; whatever grows with the input also counts its bytes.
#[derive(Debug)]
pub(super) struct Meter {
    work: Cell<u64>,
    memory: Cell<u64>,
}

impl Default for Meter {
    fn default() -> Self {
        Self::new()
    }
}

impl Meter {
    pub(super) fn new() -> Self {
        Self::with(MAX_WORK, MAX_MEMORY)
    }

    pub(super) fn with(work: u64, memory: u64) -> Self {
        Self {
            work: Cell::new(work),
            memory: Cell::new(memory),
        }
    }

    pub(super) fn work_left(&self) -> u64 {
        self.work.get()
    }

    pub(super) fn charge(&self, units: usize) -> Result<(), String> {
        let left = self.work.get().checked_sub(units as u64);
        self.work
            .set(left.ok_or("the transforms need more computation than allowed")?);
        Ok(())
    }

    /// Charge for finding `key` among `count` others, which may all start alike.
    pub(super) fn charge_search(&self, count: usize, key: &str) -> Result<(), String> {
        self.charge(key.len() / 8 + count.saturating_mul(4 + key.len() / 16) / 16)
    }

    /// Charge for writing `number` in decimal, which takes longer far from 1.
    pub(super) fn charge_digits(&self, number: f64) -> Result<(), String> {
        if number == 0.0 || !number.is_finite() {
            return self.charge(10);
        }
        let exponent = (number.to_bits() >> 52 & 0x7ff) as usize;
        self.charge(90 + exponent.abs_diff(1023))
    }

    /// Whether so many bytes could still be allocated.
    pub(super) fn check(&self, bytes: usize) -> Result<(), String> {
        if self.memory.get() < bytes as u64 {
            return Err("the transforms need more memory than allowed".into());
        }
        Ok(())
    }

    pub(super) fn allocate(&self, bytes: usize) -> Result<(), String> {
        let left = self.memory.get().checked_sub(bytes as u64);
        self.memory
            .set(left.ok_or("the transforms need more memory than allowed")?);
        Ok(())
    }
}

/// A JavaScript value.
#[derive(Clone, Debug)]
pub(super) enum V {
    Undefined,
    Null,
    Bool(bool),
    Num(f64),
    Str(Rc<str>),
    /// Milliseconds since the epoch, NaN for an invalid date.
    Date(f64),
    Array(Rc<Vec<V>>),
    Object(Rc<Vec<(Rc<str>, V)>>),
}

impl V {
    pub(super) fn string(text: impl Into<Rc<str>>) -> Self {
        V::Str(text.into())
    }

    pub(super) fn from_json(value: &Value, meter: &Meter) -> Result<Self, String> {
        meter.charge(1)?;
        Ok(match value {
            Value::Null => V::Null,
            Value::Bool(value) => V::Bool(*value),
            Value::Number(number) => V::Num(number.as_f64().unwrap_or(f64::NAN)),
            Value::String(text) => {
                meter.charge(text.len() / 8)?;
                meter.allocate(BLOCK_BYTES + text.len())?;
                V::string(text.as_str())
            }
            Value::Array(items) => {
                meter.allocate(BLOCK_BYTES + items.len() * VALUE_BYTES)?;
                V::Array(Rc::new(
                    items
                        .iter()
                        .map(|item| V::from_json(item, meter))
                        .collect::<Result<_, _>>()?,
                ))
            }
            Value::Object(fields) => {
                meter.allocate(BLOCK_BYTES)?;
                V::Object(Rc::new(
                    fields
                        .iter()
                        .map(|(key, value)| {
                            meter.allocate(FIELD_BYTES + BLOCK_BYTES + key.len())?;
                            Ok((Rc::from(key.as_str()), V::from_json(value, meter)?))
                        })
                        .collect::<Result<_, String>>()?,
                ))
            }
        })
    }

    /// The JSON the chart parsers read. Dates become ISO 8601 strings; what JSON cannot
    /// hold (undefined, NaN, infinities, invalid dates) is as invalid to them as null.
    pub(super) fn to_json(&self, meter: &Meter) -> Result<Value, String> {
        meter.charge(1)?;
        Ok(match self {
            V::Undefined | V::Null => Value::Null,
            V::Bool(value) => Value::Bool(*value),
            V::Num(number) => number_to_json(*number),
            V::Str(text) => {
                meter.allocate(BLOCK_BYTES + text.len())?;
                Value::String(text.to_string())
            }
            V::Date(millis) => {
                meter.charge(DATE_WORK)?;
                meter.allocate(2 * BLOCK_BYTES)?;
                super::expr_date::to_iso(*millis).map_or(Value::Null, Value::String)
            }
            V::Array(items) => {
                meter.allocate(BLOCK_BYTES + items.len() * JSON_BYTES)?;
                Value::Array(
                    items
                        .iter()
                        .map(|item| item.to_json(meter))
                        .collect::<Result<_, _>>()?,
                )
            }
            V::Object(fields) => {
                meter.allocate(empty_object_bytes(fields.len()))?;
                let mut object = Map::new();
                for (key, value) in fields.iter() {
                    meter.allocate(JSON_FIELD_BYTES + key.len())?;
                    object.insert(key.to_string(), value.to_json(meter)?);
                }
                Value::Object(object)
            }
        })
    }

    /// Refuse values too deeply nested to store: a later step could nest them further.
    pub(super) fn check_depth(&self, meter: &Meter) -> Result<(), String> {
        fn visit(value: &V, depth: usize, meter: &Meter) -> Result<(), String> {
            if depth > MAX_VALUE_DEPTH {
                return Err("the value is nested too deeply".into());
            }
            match value {
                V::Array(items) => {
                    meter.charge(items.len())?;
                    items.iter().try_for_each(|v| visit(v, depth + 1, meter))
                }
                V::Object(fields) => {
                    meter.charge(fields.len())?;
                    fields
                        .iter()
                        .try_for_each(|(_, v)| visit(v, depth + 1, meter))
                }
                _ => Ok(()),
            }
        }
        visit(self, 0, meter)
    }

    pub(super) fn is_nullish(&self) -> bool {
        matches!(self, V::Undefined | V::Null)
    }

    pub(super) fn truthy(&self) -> bool {
        match self {
            V::Undefined | V::Null => false,
            V::Bool(value) => *value,
            V::Num(number) => *number != 0.0 && !number.is_nan(),
            V::Str(text) => !text.is_empty(),
            V::Date(_) | V::Array(_) | V::Object(_) => true,
        }
    }

    pub(super) fn to_number(&self, meter: &Meter) -> Result<f64, String> {
        Ok(match self {
            V::Undefined => f64::NAN,
            V::Null => 0.0,
            V::Bool(value) => f64::from(u8::from(*value)),
            V::Num(number) | V::Date(number) => *number,
            V::Str(text) => {
                meter.charge(text.len() / 2)?;
                string_to_number(text)
            }
            V::Array(_) | V::Object(_) => string_to_number(&self.to_text(meter)?),
        })
    }

    /// JavaScript `String(value)`.
    pub(super) fn to_text(&self, meter: &Meter) -> Result<Rc<str>, String> {
        let text: Rc<str> = match self {
            V::Undefined => "undefined".into(),
            V::Null => "null".into(),
            V::Bool(value) => if *value { "true" } else { "false" }.into(),
            V::Num(number) => {
                meter.charge_digits(*number)?;
                js_to_string(*number).into()
            }
            V::Str(text) => {
                // Whoever asks for the text reads it.
                meter.charge(text.len() / 4)?;
                return Ok(text.clone());
            }
            V::Date(millis) => {
                meter.charge(DATE_WORK)?;
                super::expr_date::to_js_string(*millis).into()
            }
            V::Array(items) => join(items, ",", meter)?.into(),
            V::Object(_) => "[object Object]".into(),
        };
        meter.charge(text.len())?;
        meter.allocate(BLOCK_BYTES + text.len())?;
        Ok(text)
    }

    /// The bytes of the value itself, without those of the values in it.
    pub(super) fn shallow_bytes(&self) -> usize {
        match self {
            V::Str(text) => BLOCK_BYTES + text.len(),
            V::Array(items) => BLOCK_BYTES + items.len() * VALUE_BYTES,
            V::Object(fields) => BLOCK_BYTES + fields.len() * FIELD_BYTES,
            _ => 0,
        }
    }

    /// The primitive an operator that has no preference between number and string uses.
    fn to_primitive(&self, meter: &Meter) -> Result<V, String> {
        Ok(match self {
            V::Date(_) | V::Array(_) | V::Object(_) => V::Str(self.to_text(meter)?),
            _ => self.clone(),
        })
    }

    fn is_object(&self) -> bool {
        matches!(self, V::Date(_) | V::Array(_) | V::Object(_))
    }

    /// `self[key]`; own properties only, as Vega hides the inherited functions.
    pub(super) fn member(&self, key: &V, meter: &Meter) -> Result<V, String> {
        if self.is_nullish() {
            return Err(format!(
                "cannot read property {:?} of {}",
                bounded_error_fragment(&key.to_text(meter)?),
                self.to_text(meter)?
            ));
        }
        Ok(match self {
            V::Str(text) => {
                meter.charge(text.len() / 8)?;
                match array_index(key) {
                    Some(index) => text
                        .encode_utf16()
                        .nth(index)
                        .map_or(Ok(V::Undefined), |unit| expr_functions::from_units(&[unit]))?,
                    None if is_length(key) => V::Num(text.encode_utf16().count() as f64),
                    None => V::Undefined,
                }
            }
            V::Array(items) => match array_index(key) {
                Some(index) => items.get(index).cloned().unwrap_or(V::Undefined),
                None if is_length(key) => V::Num(items.len() as f64),
                None => V::Undefined,
            },
            V::Object(fields) => {
                let key = key.to_text(meter)?;
                meter.charge_search(fields.len(), &key)?;
                fields
                    .iter()
                    .find(|(name, _)| *name == key)
                    .map_or(V::Undefined, |(_, value)| value.clone())
            }
            _ => V::Undefined,
        })
    }
}

fn is_length(key: &V) -> bool {
    matches!(key, V::Str(text) if &**text == "length")
}

fn array_index(key: &V) -> Option<usize> {
    match key {
        V::Num(number) if *number >= 0.0 && number.fract() == 0.0 && *number < 4e9 => {
            Some(*number as usize)
        }
        // No index has more digits. Reading longer texts would be work.
        V::Str(text) if text.len() <= 10 => {
            let index: u32 = text.parse().ok()?;
            (index.to_string() == **text).then_some(index as usize)
        }
        _ => None,
    }
}

fn number_to_json(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 9_007_199_254_740_992.0 {
        return Value::from(number as i64);
    }
    serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number)
}

/// `Array.prototype.join`.
pub(super) fn join(items: &[V], separator: &str, meter: &Meter) -> Result<String, String> {
    let mut text = String::new();
    for (index, item) in items.iter().enumerate() {
        meter.charge(1 + separator.len())?;
        if index > 0 {
            text.push_str(separator);
        }
        if !item.is_nullish() {
            let item = item.to_text(meter)?;
            meter.charge(item.len())?;
            text.push_str(&item);
        }
    }
    Ok(text)
}

pub(super) fn is_js_space(character: char) -> bool {
    character == '\u{feff}' || (character.is_whitespace() && character != '\u{85}')
}

/// JavaScript `Number(text)`.
pub(super) fn string_to_number(text: &str) -> f64 {
    let text = text.trim_matches(is_js_space);
    if text.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = text
            .get(..2)
            .filter(|head| head.eq_ignore_ascii_case(prefix))
            .map(|_| &text[2..])
        {
            if digits.is_empty() {
                return f64::NAN;
            }
            return digits
                .chars()
                .try_fold(0.0, |number, digit| {
                    Some(number * f64::from(radix) + f64::from(digit.to_digit(radix)?))
                })
                .unwrap_or(f64::NAN);
        }
    }
    match text {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    // Rust also reads "inf" and "nan", which JavaScript does not.
    if text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || b".eE+-".contains(&byte))
    {
        text.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

pub(super) fn strict_equal(left: &V, right: &V, meter: &Meter) -> Result<bool, String> {
    Ok(match (left, right) {
        (V::Undefined, V::Undefined) | (V::Null, V::Null) => true,
        (V::Bool(left), V::Bool(right)) => left == right,
        (V::Num(left), V::Num(right)) => left == right,
        (V::Str(left), V::Str(right)) => {
            if left.len() == right.len() {
                meter.charge(left.len() / 8)?;
            }
            left == right
        }
        _ if left.is_object() && right.is_object() => {
            // JavaScript compares the identity here, which is hardly what is meant.
            return Err("cannot compare dates, arrays or objects for equality; \
                        compare time(...) or a property instead"
                .into());
        }
        _ => false,
    })
}

fn loose_equal(left: &V, right: &V, meter: &Meter) -> Result<bool, String> {
    if left.is_nullish() || right.is_nullish() {
        return Ok(left.is_nullish() && right.is_nullish());
    }
    if left.is_object() != right.is_object() {
        return loose_equal(
            &left.to_primitive(meter)?,
            &right.to_primitive(meter)?,
            meter,
        );
    }
    match (left, right) {
        (V::Bool(_) | V::Num(_), V::Bool(_) | V::Num(_) | V::Str(_))
        | (V::Str(_), V::Bool(_) | V::Num(_)) => {
            Ok(left.to_number(meter)? == right.to_number(meter)?)
        }
        _ => strict_equal(left, right, meter),
    }
}

/// The order `<`, `>`, `<=` and `>=` use; `None` when a side is not a number.
pub(super) fn compare(left: &V, right: &V, meter: &Meter) -> Result<Option<Ordering>, String> {
    // Relational operators prefer the number of a date and the string of the others.
    let primitive = |value: &V| match value {
        V::Date(millis) => Ok(V::Num(*millis)),
        _ => value.to_primitive(meter),
    };
    let (left, right) = (primitive(left)?, primitive(right)?);
    if let (V::Str(left), V::Str(right)) = (&left, &right) {
        meter.charge(left.len().min(right.len()) / 8)?;
        return Ok(Some(left.encode_utf16().cmp(right.encode_utf16())));
    }
    Ok(left.to_number(meter)?.partial_cmp(&right.to_number(meter)?))
}

pub(super) fn to_uint32(number: f64) -> u32 {
    if !number.is_finite() {
        return 0;
    }
    number.trunc().rem_euclid(4_294_967_296.0) as u32
}

/// JavaScript's `+`.
pub(super) fn add(left: &V, right: &V, meter: &Meter) -> Result<V, String> {
    let (left, right) = (left.to_primitive(meter)?, right.to_primitive(meter)?);
    if matches!(left, V::Str(_)) || matches!(right, V::Str(_)) {
        let (left, right) = (left.to_text(meter)?, right.to_text(meter)?);
        meter.charge(left.len() + right.len())?;
        meter.allocate(BLOCK_BYTES + left.len() + right.len())?;
        Ok(V::string(format!("{left}{right}")))
    } else {
        Ok(V::Num(left.to_number(meter)? + right.to_number(meter)?))
    }
}

fn to_int32(number: f64) -> i32 {
    to_uint32(number) as i32
}

/// One record: the input row and what the transforms changed in it.
#[derive(Clone, Debug)]
pub(super) struct Record {
    pub(super) base: Rc<Map<String, Value>>,
    pub(super) changes: Vec<Change>,
}

#[derive(Clone, Debug)]
pub(super) struct Change {
    pub(super) field: Rc<str>,
    pub(super) value: V,
    /// The chart parsers read the input value, of which `value` is only the reading.
    pub(super) keep_input: bool,
}

impl Record {
    pub(super) fn get(&self, field: &str, meter: &Meter) -> Result<V, String> {
        meter.charge_search(self.changes.len(), field)?;
        if let Some(change) = self.changes.iter().find(|change| *change.field == *field) {
            return Ok(change.value.clone());
        }
        self.base
            .get(field)
            .map_or(Ok(V::Undefined), |value| V::from_json(value, meter))
    }

    pub(super) fn set(
        &mut self,
        field: &Rc<str>,
        value: V,
        keep_input: bool,
        meter: &Meter,
    ) -> Result<(), String> {
        meter.charge(1)?;
        meter.charge_search(self.changes.len(), field)?;
        let change = Change {
            field: field.clone(),
            value,
            keep_input,
        };
        match self
            .changes
            .iter_mut()
            .find(|change| change.field == *field)
        {
            Some(slot) => *slot = change,
            None => {
                meter.allocate(size_of::<Change>())?;
                self.changes.push(change);
            }
        }
        Ok(())
    }

    /// The whole `datum` as an object.
    pub(super) fn to_object(&self, meter: &Meter) -> Result<V, String> {
        let count = self.base.len() + self.changes.len();
        meter.charge(count)?;
        meter.allocate(BLOCK_BYTES + count * FIELD_BYTES)?;
        let mut fields = Vec::with_capacity(count);
        for key in self.base.keys() {
            meter.allocate(BLOCK_BYTES + key.len())?;
            fields.push((Rc::from(key.as_str()), self.get(key, meter)?));
        }
        for change in &self.changes {
            if !self.base.contains_key(&*change.field) {
                fields.push((change.field.clone(), change.value.clone()));
            }
        }
        Ok(V::Object(Rc::new(fields)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum BinaryOp {
    BitOr,
    BitXor,
    BitAnd,
    Equal,
    NotEqual,
    StrictEqual,
    StrictNotEqual,
    Less,
    Greater,
    LessEqual,
    GreaterEqual,
    In,
    ShiftLeft,
    ShiftRight,
    ShiftRightUnsigned,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

#[derive(Clone, Copy, Debug)]
enum UnaryOp {
    Plus,
    Minus,
    BitNot,
    Not,
}

#[derive(Debug)]
enum Node {
    Literal(V),
    Datum,
    /// `datum.field` with a constant field.
    Field(Rc<str>),
    Member(Box<Node>, Box<Node>),
    Array(Vec<Node>),
    Object(Vec<(Rc<str>, Node)>),
    Unary(UnaryOp, Box<Node>),
    Binary(BinaryOp, Box<Node>, Box<Node>),
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    Conditional(Box<[Node; 3]>),
    Call(Builtin, Vec<Node>),
}

/// What parsing allocates for a token at most: the token and a node in a growing list or
/// in a box of its own.
const PARSED_TOKEN_BYTES: usize = size_of::<Token>() + 2 * size_of::<Node>() + BLOCK_BYTES;

/// A parsed expression.
#[derive(Debug)]
pub(super) struct Expression(Node);

impl Expression {
    pub(super) fn parse(source: &str, meter: &Meter) -> Result<Self, String> {
        if source.len() > MAX_EXPRESSION_BYTES {
            return Err(format!(
                "the expression is longer than {MAX_EXPRESSION_BYTES} bytes"
            ));
        }
        let tokens = tokenize(source)?;
        meter.charge(tokens.len())?;
        meter.allocate(source.len() + tokens.len() * PARSED_TOKEN_BYTES)?;
        let mut parser = Parser {
            tokens,
            position: 0,
            nesting: 0,
        };
        let (node, _) = parser.conditional()?;
        match parser.peek() {
            Token::End => Ok(Self(node)),
            token => Err(unexpected(token)),
        }
    }

    pub(super) fn evaluate(&self, record: &Record, meter: &Meter) -> Result<V, String> {
        evaluate(&self.0, record, meter)
    }
}

fn evaluate(node: &Node, record: &Record, meter: &Meter) -> Result<V, String> {
    meter.charge(1)?;
    match node {
        Node::Literal(value) => Ok(value.clone()),
        Node::Datum => record.to_object(meter),
        Node::Field(field) => record.get(field, meter),
        Node::Member(object, key) => {
            if matches!(**object, Node::Datum) {
                let key = evaluate(key, record, meter)?.to_text(meter)?;
                return record.get(&key, meter);
            }
            let object = evaluate(object, record, meter)?;
            object.member(&evaluate(key, record, meter)?, meter)
        }
        Node::Array(items) => {
            meter.allocate(BLOCK_BYTES + items.len() * VALUE_BYTES)?;
            Ok(V::Array(Rc::new(
                items
                    .iter()
                    .map(|item| evaluate(item, record, meter))
                    .collect::<Result<_, _>>()?,
            )))
        }
        Node::Object(fields) => {
            meter.allocate(BLOCK_BYTES + fields.len() * FIELD_BYTES)?;
            Ok(V::Object(Rc::new(
                fields
                    .iter()
                    .map(|(key, value)| Ok((key.clone(), evaluate(value, record, meter)?)))
                    .collect::<Result<_, String>>()?,
            )))
        }
        Node::Unary(operator, operand) => {
            let value = evaluate(operand, record, meter)?;
            Ok(match operator {
                UnaryOp::Plus => V::Num(value.to_number(meter)?),
                UnaryOp::Minus => V::Num(-value.to_number(meter)?),
                UnaryOp::BitNot => V::Num(f64::from(!to_int32(value.to_number(meter)?))),
                UnaryOp::Not => V::Bool(!value.truthy()),
            })
        }
        Node::And(left, right) => {
            let left = evaluate(left, record, meter)?;
            if left.truthy() {
                evaluate(right, record, meter)
            } else {
                Ok(left)
            }
        }
        Node::Or(left, right) => {
            let left = evaluate(left, record, meter)?;
            if left.truthy() {
                Ok(left)
            } else {
                evaluate(right, record, meter)
            }
        }
        Node::Conditional(parts) => {
            let [test, yes, no] = &**parts;
            let branch = if evaluate(test, record, meter)?.truthy() {
                yes
            } else {
                no
            };
            evaluate(branch, record, meter)
        }
        Node::Binary(operator, left, right) => {
            let left = evaluate(left, record, meter)?;
            let right = evaluate(right, record, meter)?;
            binary(*operator, &left, &right, meter)
        }
        Node::Call(builtin, arguments) => {
            let arguments = arguments
                .iter()
                .map(|argument| evaluate(argument, record, meter))
                .collect::<Result<Vec<_>, _>>()?;
            builtin.call(&arguments, meter)
        }
    }
}

fn binary(operator: BinaryOp, left: &V, right: &V, meter: &Meter) -> Result<V, String> {
    let ordered = |accept: fn(Ordering) -> bool| {
        Ok(V::Bool(compare(left, right, meter)?.is_some_and(accept)))
    };
    let integers = || -> Result<(i32, i32), String> {
        Ok((
            to_int32(left.to_number(meter)?),
            to_int32(right.to_number(meter)?),
        ))
    };
    Ok(match operator {
        BinaryOp::Equal => V::Bool(loose_equal(left, right, meter)?),
        BinaryOp::NotEqual => V::Bool(!loose_equal(left, right, meter)?),
        BinaryOp::StrictEqual => V::Bool(strict_equal(left, right, meter)?),
        BinaryOp::StrictNotEqual => V::Bool(!strict_equal(left, right, meter)?),
        BinaryOp::Less => return ordered(Ordering::is_lt),
        BinaryOp::Greater => return ordered(Ordering::is_gt),
        BinaryOp::LessEqual => return ordered(Ordering::is_le),
        BinaryOp::GreaterEqual => return ordered(Ordering::is_ge),
        BinaryOp::In => {
            if !right.is_object() {
                return Err("the right side of `in` must be an object".into());
            }
            let found = match right {
                V::Array(items) => {
                    is_length(left) || array_index(left).is_some_and(|index| index < items.len())
                }
                V::Object(fields) => {
                    let key = left.to_text(meter)?;
                    meter.charge_search(fields.len(), &key)?;
                    fields.iter().any(|(name, _)| *name == key)
                }
                _ => false,
            };
            V::Bool(found)
        }
        BinaryOp::BitOr => integers().map(|(a, b)| V::Num(f64::from(a | b)))?,
        BinaryOp::BitXor => integers().map(|(a, b)| V::Num(f64::from(a ^ b)))?,
        BinaryOp::BitAnd => integers().map(|(a, b)| V::Num(f64::from(a & b)))?,
        BinaryOp::ShiftLeft => {
            integers().map(|(a, b)| V::Num(f64::from(a.wrapping_shl(b as u32))))?
        }
        BinaryOp::ShiftRight => {
            integers().map(|(a, b)| V::Num(f64::from(a.wrapping_shr(b as u32))))?
        }
        BinaryOp::ShiftRightUnsigned => {
            integers().map(|(a, b)| V::Num(f64::from((a as u32).wrapping_shr(b as u32))))?
        }
        BinaryOp::Add => add(left, right, meter)?,
        BinaryOp::Subtract => V::Num(left.to_number(meter)? - right.to_number(meter)?),
        BinaryOp::Multiply => V::Num(left.to_number(meter)? * right.to_number(meter)?),
        BinaryOp::Divide => V::Num(left.to_number(meter)? / right.to_number(meter)?),
        // Rust's `%` is C's fmod, like JavaScript's.
        BinaryOp::Remainder => V::Num(left.to_number(meter)? % right.to_number(meter)?),
    })
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Number(f64),
    Text(String),
    Symbol(&'static str),
    End,
}

/// Longest first, so that a prefix never wins.
const SYMBOLS: [&str; 35] = [
    ">>>", "===", "!==", "&&", "||", "==", "!=", "<=", ">=", "<<", ">>", "(", ")", "[", "]", "{",
    "}", ",", ".", ":", "?", "+", "-", "*", "/", "%", "<", ">", "!", "~", "&", "|", "^", ";", "=",
];

const RESERVED: [&str; 45] = [
    "abstract",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "finally",
    "for",
    "function",
    "if",
    "implements",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "eval",
    "arguments",
];

fn unexpected(token: &Token) -> String {
    match token {
        Token::End => "unexpected end of the expression".into(),
        Token::Name(name) => format!("unexpected {:?}", bounded_error_fragment(name)),
        Token::Number(_) => "unexpected number".into(),
        Token::Text(_) => "unexpected string".into(),
        Token::Symbol(symbol) => format!("unexpected {symbol:?}"),
    }
}

fn is_name_start(character: char) -> bool {
    matches!(character, '$' | '_') || character.is_alphabetic()
}

fn is_name_part(character: char) -> bool {
    is_name_start(character) || character.is_numeric()
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut rest = source;
    loop {
        rest = rest.trim_start_matches(is_js_space);
        let Some(first) = rest.chars().next() else {
            tokens.push(Token::End);
            return Ok(tokens);
        };
        if is_name_start(first) {
            let end = rest.find(|c| !is_name_part(c)).unwrap_or(rest.len());
            tokens.push(Token::Name(rest[..end].to_string()));
            rest = &rest[end..];
        } else if first.is_ascii_digit()
            || (first == '.' && rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
        {
            let (number, length) = read_number(rest)?;
            tokens.push(Token::Number(number));
            rest = &rest[length..];
        } else if matches!(first, '"' | '\'') {
            let (text, length) = read_string(rest, first)?;
            tokens.push(Token::Text(text));
            rest = &rest[length..];
        } else {
            let symbol = SYMBOLS
                .iter()
                .find(|symbol| rest.starts_with(**symbol))
                .ok_or_else(|| format!("unexpected character {first:?}"))?;
            tokens.push(Token::Symbol(symbol));
            rest = &rest[symbol.len()..];
        }
    }
}

/// The number at the start of `source` and its length.
fn read_number(source: &str) -> Result<(f64, usize), String> {
    let bytes = source.as_bytes();
    let digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    };
    let (number, end) = if matches!(bytes.get(..2), Some(b"0x" | b"0X")) {
        let end = 2 + bytes[2..]
            .iter()
            .take_while(|byte| byte.is_ascii_hexdigit())
            .count();
        (string_to_number(&source[..end]), end)
    } else {
        if bytes[0] == b'0' && bytes.get(1).is_some_and(u8::is_ascii_digit) {
            return Err("octal literals are not allowed".into());
        }
        let mut end = digits(0);
        if bytes.get(end) == Some(&b'.') {
            end += 1;
            end += digits(end);
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            end += 1;
            if matches!(bytes.get(end), Some(b'+' | b'-')) {
                end += 1;
            }
            end += digits(end);
        }
        (string_to_number(&source[..end]), end)
    };
    if number.is_nan() || source[end..].chars().next().is_some_and(is_name_part) {
        return Err("invalid number".into());
    }
    Ok((number, end))
}

/// The string literal at the start of `source` and its length.
fn read_string(source: &str, quote: char) -> Result<(String, usize), String> {
    let mut units: Vec<u16> = Vec::new();
    let mut characters = source.char_indices().skip(1).peekable();
    let push = |units: &mut Vec<u16>, character: char| {
        units.extend_from_slice(character.encode_utf16(&mut [0; 2]));
    };
    while let Some((index, character)) = characters.next() {
        match character {
            _ if character == quote => {
                let text = String::from_utf16(&units)
                    .map_err(|_| "half of a surrogate pair is not supported")?;
                return Ok((text, index + 1));
            }
            '\n' | '\r' | '\u{2028}' | '\u{2029}' => break,
            '\\' => {
                let Some((_, escaped)) = characters.next() else {
                    break;
                };
                match escaped {
                    'n' => units.push(10),
                    'r' => units.push(13),
                    't' => units.push(9),
                    'b' => units.push(8),
                    'f' => units.push(12),
                    'v' => units.push(11),
                    'u' if characters.next_if(|(_, next)| *next == '{').is_some() => {
                        let mut code = 0;
                        loop {
                            match characters.next() {
                                Some((_, '}')) => break,
                                Some((_, digit)) if code <= 0x10_ffff => {
                                    let digit = digit.to_digit(16);
                                    code = code * 16 + digit.ok_or("invalid escape in a string")?;
                                }
                                _ => return Err("invalid escape in a string".into()),
                            }
                        }
                        let escaped = char::from_u32(code).ok_or("invalid escape in a string")?;
                        push(&mut units, escaped);
                    }
                    'u' | 'x' => {
                        let length = if escaped == 'u' { 4 } else { 2 };
                        let mut code = 0;
                        for _ in 0..length {
                            let digit = characters
                                .next()
                                .and_then(|(_, digit)| digit.to_digit(16))
                                .ok_or("invalid escape in a string")?;
                            code = code * 16 + digit;
                        }
                        units.push(code as u16);
                    }
                    '0'..='9' => return Err("octal escapes are not allowed".into()),
                    '\r' => {
                        // A line continuation, possibly of two characters.
                        characters.next_if(|(_, next)| *next == '\n');
                    }
                    '\n' | '\u{2028}' | '\u{2029}' => {}
                    _ => push(&mut units, escaped),
                }
            }
            _ => push(&mut units, character),
        }
    }
    Err("unterminated string".into())
}

struct Parser {
    tokens: Vec<Token>,
    position: usize,
    nesting: usize,
}

/// A node and how deep the tree under it is.
type Deep = (Node, usize);

fn deeper(depths: impl IntoIterator<Item = usize>) -> Result<usize, String> {
    let depth = depths.into_iter().max().unwrap_or(0) + 1;
    if depth > MAX_EXPRESSION_DEPTH {
        return Err("the expression is nested too deeply".into());
    }
    Ok(depth)
}

impl Parser {
    /// Enter a recursive call; `nesting` goes back down when it returns.
    fn enter(&mut self) -> Result<(), String> {
        self.nesting += 1;
        if self.nesting > MAX_PARSER_NESTING {
            return Err("the expression is nested too deeply".into());
        }
        Ok(())
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.position]
    }

    fn next(&mut self) -> Token {
        let token = self.tokens[self.position].clone();
        // The end token stays.
        self.position = (self.position + 1).min(self.tokens.len() - 1);
        token
    }

    fn eat(&mut self, symbol: &'static str) -> bool {
        let found = *self.peek() == Token::Symbol(symbol);
        if found {
            self.next();
        }
        found
    }

    fn expect(&mut self, symbol: &'static str) -> Result<(), String> {
        if self.eat(symbol) {
            Ok(())
        } else {
            Err(unexpected(self.peek()))
        }
    }

    fn conditional(&mut self) -> Result<Deep, String> {
        self.enter()?;
        let (test, test_depth) = self.binary(1)?;
        let node = if self.eat("?") {
            let (yes, yes_depth) = self.conditional()?;
            self.expect(":")?;
            let (no, no_depth) = self.conditional()?;
            (
                Node::Conditional(Box::new([test, yes, no])),
                deeper([test_depth, yes_depth, no_depth])?,
            )
        } else {
            (test, test_depth)
        };
        self.nesting -= 1;
        Ok(node)
    }

    /// The binary operator at the cursor and how tightly it binds.
    fn binary_operator(&self) -> Option<(&'static str, u8)> {
        let symbol = match self.peek() {
            Token::Symbol(symbol) => *symbol,
            Token::Name(name) if name == "in" => "in",
            Token::Name(name) if name == "instanceof" => "instanceof",
            _ => return None,
        };
        let precedence = match symbol {
            "||" => 1,
            "&&" => 2,
            "|" => 3,
            "^" => 4,
            "&" => 5,
            "==" | "!=" | "===" | "!==" => 6,
            "<" | ">" | "<=" | ">=" | "in" | "instanceof" => 7,
            "<<" | ">>" | ">>>" => 8,
            "+" | "-" => 9,
            "*" | "/" | "%" => 11,
            _ => return None,
        };
        Some((symbol, precedence))
    }

    fn binary(&mut self, minimum: u8) -> Result<Deep, String> {
        self.enter()?;
        let (mut left, mut depth) = self.unary()?;
        while let Some((symbol, precedence)) = self.binary_operator() {
            if precedence < minimum {
                break;
            }
            self.next();
            let (right, right_depth) = self.binary(precedence + 1)?;
            depth = deeper([depth, right_depth])?;
            let (a, b) = (Box::new(left), Box::new(right));
            left = match symbol {
                "||" => Node::Or(a, b),
                "&&" => Node::And(a, b),
                _ => Node::Binary(binary_op(symbol)?, a, b),
            };
        }
        self.nesting -= 1;
        Ok((left, depth))
    }

    fn unary(&mut self) -> Result<Deep, String> {
        let operator = match self.peek() {
            Token::Symbol("+") => UnaryOp::Plus,
            Token::Symbol("-") => UnaryOp::Minus,
            Token::Symbol("~") => UnaryOp::BitNot,
            Token::Symbol("!") => UnaryOp::Not,
            _ => return self.postfix(),
        };
        self.next();
        self.enter()?;
        let (operand, depth) = self.unary()?;
        self.nesting -= 1;
        Ok((Node::Unary(operator, Box::new(operand)), deeper([depth])?))
    }

    fn postfix(&mut self) -> Result<Deep, String> {
        let (mut node, mut depth) = self.primary()?;
        loop {
            let (key, key_depth) = if self.eat(".") {
                match self.next() {
                    Token::Name(name) => (Node::Literal(V::string(name)), 1),
                    token => return Err(unexpected(&token)),
                }
            } else if self.eat("[") {
                let key = self.conditional()?;
                self.expect("]")?;
                key
            } else if *self.peek() == Token::Symbol("(") {
                return Err("only named functions can be called".into());
            } else {
                return Ok((node, depth));
            };
            depth = deeper([depth, key_depth])?;
            node = match (node, key) {
                (Node::Datum, Node::Literal(V::Str(field))) => Node::Field(field),
                (object, key) => Node::Member(Box::new(object), Box::new(key)),
            };
        }
    }

    fn primary(&mut self) -> Result<Deep, String> {
        let token = self.next();
        match token {
            Token::Number(number) => Ok((Node::Literal(V::Num(number)), 1)),
            Token::Text(text) => Ok((Node::Literal(V::string(text)), 1)),
            Token::Name(name) => self.name(&name),
            Token::Symbol("(") => {
                let inner = self.conditional()?;
                self.expect(")")?;
                Ok(inner)
            }
            Token::Symbol("[") => {
                let (items, depth) = self.list("]")?;
                // One shared value instead of a new one per record.
                if items.iter().all(|item| matches!(item, Node::Literal(_))) {
                    let values = items.into_iter().filter_map(|item| match item {
                        Node::Literal(value) => Some(value),
                        _ => None,
                    });
                    return Ok((Node::Literal(V::Array(Rc::new(values.collect()))), depth));
                }
                Ok((Node::Array(items), depth))
            }
            Token::Symbol("{") => self.object(),
            Token::Symbol("/") => Err("regular expressions are not supported yet".into()),
            token => Err(unexpected(&token)),
        }
    }

    /// Comma-separated expressions up to `close`, whose opening symbol was read.
    fn list(&mut self, close: &'static str) -> Result<(Vec<Node>, usize), String> {
        let mut items = Vec::new();
        let mut depth = 0;
        while !self.eat(close) {
            if !items.is_empty() {
                self.expect(",")?;
                if self.eat(close) {
                    break;
                }
            }
            let (item, item_depth) = self.conditional()?;
            items.push(item);
            depth = depth.max(item_depth);
        }
        Ok((items, deeper([depth])?))
    }

    fn object(&mut self) -> Result<Deep, String> {
        let mut fields: Vec<(Rc<str>, Node)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut depth = 0;
        while !self.eat("}") {
            if !fields.is_empty() {
                self.expect(",")?;
                if self.eat("}") {
                    break;
                }
            }
            let key: Rc<str> = match self.next() {
                Token::Name(name) => name.into(),
                Token::Text(text) => text.into(),
                Token::Number(number) => js_to_string(number).into(),
                token => return Err(unexpected(&token)),
            };
            if !seen.insert(key.clone()) {
                return Err(format!(
                    "duplicate key {:?} in an object",
                    bounded_error_fragment(&key)
                ));
            }
            self.expect(":")?;
            let (value, value_depth) = self.conditional()?;
            depth = depth.max(value_depth);
            fields.push((key, value));
        }
        // JavaScript lists integer keys first; nothing here depends on the order.
        Ok((Node::Object(fields), deeper([depth])?))
    }

    fn name(&mut self, name: &str) -> Result<Deep, String> {
        if self.eat("(") {
            let (arguments, depth) = self.list(")")?;
            if name == "if" {
                let parts: [Node; 3] = arguments
                    .try_into()
                    .map_err(|_| "if() takes three arguments".to_string())?;
                return Ok((Node::Conditional(Box::new(parts)), depth));
            }
            let builtin = expr_functions::find(name, arguments.len())?;
            return Ok((Node::Call(builtin, arguments), depth));
        }
        let node = match name {
            "datum" => Node::Datum,
            "true" => Node::Literal(V::Bool(true)),
            "false" => Node::Literal(V::Bool(false)),
            "null" => Node::Literal(V::Null),
            _ if RESERVED.contains(&name) => return Err(unexpected(&Token::Name(name.into()))),
            _ => Node::Literal(V::Num(expr_functions::constant(name).ok_or_else(|| {
                format!(
                    "unknown name {:?}: only `datum` and constants can be used, \
                         parameters are not supported",
                    bounded_error_fragment(name)
                )
            })?)),
        };
        Ok((node, 1))
    }
}

fn binary_op(symbol: &str) -> Result<BinaryOp, String> {
    Ok(match symbol {
        "|" => BinaryOp::BitOr,
        "^" => BinaryOp::BitXor,
        "&" => BinaryOp::BitAnd,
        "==" => BinaryOp::Equal,
        "!=" => BinaryOp::NotEqual,
        "===" => BinaryOp::StrictEqual,
        "!==" => BinaryOp::StrictNotEqual,
        "<" => BinaryOp::Less,
        ">" => BinaryOp::Greater,
        "<=" => BinaryOp::LessEqual,
        ">=" => BinaryOp::GreaterEqual,
        "in" => BinaryOp::In,
        "<<" => BinaryOp::ShiftLeft,
        ">>" => BinaryOp::ShiftRight,
        ">>>" => BinaryOp::ShiftRightUnsigned,
        "+" => BinaryOp::Add,
        "-" => BinaryOp::Subtract,
        "*" => BinaryOp::Multiply,
        "/" => BinaryOp::Divide,
        "%" => BinaryOp::Remainder,
        _ => return Err(format!("the operator {symbol:?} is not supported")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What Vega computes for `cases` on `datum`, written by evaluating the code that
    /// vega-functions 6 generates, with the time zone UTC.
    const VEGA: &str = include_str!("../../tests/fixtures/vega_expressions.json");

    /// Where an error is meant although Vega has a value.
    const REFUSED: [&str; 12] = [
        "cannot read",
        "cannot compare",
        "are not supported",
        "is not supported",
        "outside the supported range",
        "can be sorted",
        "needs more computation",
        "need more computation",
        "the format must be",
        "the length must be",
        "expected an array",
        "octal",
    ];

    fn record(datum: &Value) -> Record {
        Record {
            base: Rc::new(datum.as_object().unwrap().clone()),
            changes: Vec::new(),
        }
    }

    fn eval(source: &str, datum: &Value) -> Result<V, String> {
        let meter = Meter::new();
        Expression::parse(source, &meter)?.evaluate(&record(datum), &meter)
    }

    /// The fixture's notation: `{"$": "NaN"}` and `{"$date": millis}` for non-JSON values.
    fn notation(value: &V) -> Value {
        match value {
            V::Undefined => json!({"$": "undefined"}),
            V::Num(number) if !number.is_finite() => json!({"$": js_to_string(*number)}),
            V::Num(number) => json!(number + 0.0),
            V::Date(millis) => json!({"$date": (!millis.is_nan()).then_some(*millis)}),
            V::Array(items) => items.iter().map(notation).collect(),
            V::Object(fields) => fields
                .iter()
                .map(|(key, value)| (key.to_string(), notation(value)))
                .collect::<Map<_, _>>()
                .into(),
            V::Null | V::Bool(_) | V::Str(_) => value.to_json(&Meter::new()).unwrap(),
        }
    }

    fn same(left: &Value, right: &Value) -> bool {
        match (left, right) {
            (Value::Number(left), Value::Number(right)) => {
                let (left, right) = (left.as_f64().unwrap(), right.as_f64().unwrap());
                left == right || (left - right).abs() <= 1e-15 * 4.0 * left.abs()
            }
            (Value::Array(left), Value::Array(right)) => {
                left.len() == right.len() && left.iter().zip(right).all(|(l, r)| same(l, r))
            }
            (Value::Object(left), Value::Object(right)) => {
                left.len() == right.len()
                    && left
                        .iter()
                        .all(|(key, value)| right.get(key).is_some_and(|r| same(value, r)))
            }
            _ => left == right,
        }
    }

    #[test]
    fn agrees_with_vega() {
        let text = std::env::var("VEGA_EXPRESSIONS").map_or_else(
            |_| VEGA.to_string(),
            |path| std::fs::read_to_string(path).unwrap(),
        );
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let datum = &fixture["datum"];
        let mut wrong = Vec::new();
        let mut refused = 0;
        for case in fixture["cases"].as_array().unwrap() {
            let source = case["expr"].as_str().unwrap();
            let actual = eval(source, datum);
            match (&actual, case.get("value")) {
                (Err(_), None) => {}
                (Err(error), Some(_)) if REFUSED.iter().any(|known| error.contains(known)) => {
                    refused += 1;
                }
                (Ok(actual), Some(expected)) if same(&notation(actual), expected) => {}
                (actual, expected) => {
                    let actual = actual.as_ref().map(notation);
                    wrong.push(format!("{source}\n  is {actual:?}\n  not {expected:?}"));
                }
            }
        }
        println!("{refused} refused");
        assert!(
            wrong.is_empty(),
            "{} differ:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }
}
