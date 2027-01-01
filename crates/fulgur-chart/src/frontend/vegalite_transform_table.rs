//! What the Vega-Lite transforms share: field access, groups of records and their order.

use super::expr::{BLOCK_BYTES, Change, Meter, Record, V, VALUE_BYTES, compare, join};
use super::transform::{access_path, bounded, check_keys, shown, split_access_path};
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A transform other than `filter` and `calculate`.
pub(super) trait Operation {
    fn apply(&self, records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String>;
}

/// A step that reads the records of each part of a facet on their own.
pub(super) struct InParts {
    pub(super) parts: Vec<Field>,
    pub(super) step: Box<dyn Operation>,
}

impl Operation for InParts {
    fn apply(&self, records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        let mut result = Vec::new();
        for rows in group(&records, &self.parts, Keys::Commas, meter)? {
            meter.allocate(rows.len().saturating_mul(size_of::<Record>()))?;
            let mut part = Vec::with_capacity(rows.len());
            for row in rows {
                meter.allocate(records[row].changes.len().saturating_mul(VALUE_BYTES))?;
                part.push(records[row].clone());
            }
            result.extend(self.step.apply(part, meter)?);
        }
        Ok(result)
    }
}

/// The definition of a step, where it is in the spec, and how strictly to read it.
pub(super) struct Definition<'a> {
    pub(super) object: &'a Map<String, Value>,
    pub(super) path: &'a str,
    pub(super) strict: bool,
}

impl<'a> Definition<'a> {
    /// The value of `key`, null counting as missing.
    pub(super) fn get(&self, key: &str) -> Option<&'a Value> {
        self.object.get(key).filter(|value| !value.is_null())
    }

    pub(super) fn error<T>(&self, key: &str, what: &str) -> Result<T, String> {
        Err(format!("{}.{key} {what}", self.path))
    }

    pub(super) fn allow(&self, keys: &[&str]) -> Result<(), String> {
        check_keys(self.object, keys, self.path, self.strict)
    }

    pub(super) fn text(&self, key: &str) -> Result<Option<&'a str>, String> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => self.error(key, "must be a string"),
        }
    }

    pub(super) fn required_text(&self, key: &str) -> Result<&'a str, String> {
        match self.text(key)? {
            Some(text) => Ok(text),
            None => self.error(key, "must be a string"),
        }
    }

    pub(super) fn number(&self, key: &str) -> Result<Option<f64>, String> {
        match self.get(key) {
            None => Ok(None),
            Some(value) => match value.as_f64() {
                Some(number) => Ok(Some(number)),
                None => self.error(key, "must be a number"),
            },
        }
    }

    pub(super) fn list(&self, key: &str) -> Result<&'a [Value], String> {
        match self.get(key) {
            None => Ok(&[]),
            Some(Value::Array(items)) => Ok(items),
            Some(_) => self.error(key, "must be an array"),
        }
    }

    pub(super) fn texts(&self, key: &str) -> Result<Vec<&'a str>, String> {
        let texts: Option<Vec<_>> = self.list(key)?.iter().map(Value::as_str).collect();
        match texts {
            Some(texts) => Ok(texts),
            None => self.error(key, "must be an array of strings"),
        }
    }

    /// The items of a list of objects, each with a path of its own.
    pub(super) fn items<T>(
        &self,
        key: &str,
        read: impl Fn(Definition<'_>) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        let items = self.list(key)?.iter().enumerate();
        items
            .map(|(index, item)| {
                let path = format!("{}.{key}[{index}]", self.path);
                let object = item
                    .as_object()
                    .ok_or_else(|| format!("{path} must be an object"))?;
                read(Definition {
                    object,
                    path: &path,
                    strict: self.strict,
                })
            })
            .collect()
    }

    pub(super) fn field(&self, key: &str) -> Result<Field, String> {
        Field::nested(self.required_text(key)?)
    }

    pub(super) fn fields(&self, key: &str) -> Result<Vec<Field>, String> {
        self.texts(key)?.into_iter().map(Field::nested).collect()
    }

    /// Vega-Lite's `[{"field": ..., "order": ...}]`.
    pub(super) fn order(&self, key: &str) -> Result<Order, String> {
        let keys = self.items(key, |item| {
            item.allow(&["field", "order"])?;
            let descending = match item.text("order")? {
                None | Some("ascending") => false,
                Some("descending") => true,
                Some(other) => {
                    let what = format!("{:?} is not a sort order", bounded(other));
                    return item.error("order", &what);
                }
            };
            Ok((item.field("field")?, descending))
        })?;
        Ok(Order(keys))
    }
}

/// A field a transform reads.
#[derive(Clone)]
pub(super) struct Field {
    /// The key it has in the records a transform makes.
    pub(super) name: Rc<str>,
    access: Vec<String>,
}

impl Field {
    /// A path into nested objects.
    pub(super) fn nested(path: &str) -> Result<Self, String> {
        let access = split_access_path(path)?;
        let name = match access.as_slice() {
            [key] => key.as_str().into(),
            _ => path.into(),
        };
        Ok(Self { name, access })
    }

    /// A key of the record, whatever characters it has.
    pub(super) fn key(name: &str) -> Self {
        Self {
            name: name.into(),
            access: vec![name.into()],
        }
    }

    /// The key a nested field was converted to.
    pub(super) fn flat(path: &str) -> Result<Self, String> {
        Ok(Self::key(&split_access_path(path)?.join(".")))
    }

    pub(super) fn read(&self, record: &Record, meter: &Meter) -> Result<V, String> {
        access_path(record, &self.access, meter)
    }

    /// Whether writing `name` changes what this reads.
    pub(super) fn is_key(&self, name: &str) -> bool {
        self.as_key() == Some(name)
    }

    /// The key this reads, if it does not go into an object.
    pub(super) fn as_key(&self) -> Option<&str> {
        match self.access.as_slice() {
            [key] => Some(key),
            _ => None,
        }
    }

    /// The values of the records at `rows`.
    pub(super) fn column(
        &self,
        records: &[Record],
        rows: &[usize],
        meter: &Meter,
    ) -> Result<Vec<V>, String> {
        meter.allocate(rows.len().saturating_mul(VALUE_BYTES))?;
        rows.iter()
            .map(|&row| self.read(&records[row], meter))
            .collect()
    }
}

/// How a transform tells groups apart.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Keys {
    /// `String(a) + '|' + String(b)`
    Bars,
    /// `[a, b].toString()`
    Commas,
    /// `JSON.stringify([a, b])`
    Json,
}

impl Keys {
    fn key(
        self,
        values: &[V],
        meter: &Meter,
        numeric_keys: &mut NumericKeyCache,
    ) -> Result<Rc<str>, String> {
        let key: Rc<str> = match (self, values) {
            (Keys::Bars, [value]) => return numeric_keys.text(value, meter),
            (Keys::Bars, _) => {
                let mut key = String::new();
                for (index, value) in values.iter().enumerate() {
                    if index > 0 {
                        key.push('|');
                    }
                    let text = numeric_keys.text(value, meter)?;
                    meter.charge(1 + text.len() / 8)?;
                    key.push_str(&text);
                }
                key.into()
            }
            (Keys::Commas, _) => join(values, ",", meter)?.into(),
            (Keys::Json, _) => {
                let mut key = String::new();
                for value in values {
                    let value = value.to_json(meter)?.to_string();
                    meter.charge(1 + value.len() / 4)?;
                    key.push_str(&value);
                    key.push(',');
                }
                key.into()
            }
        };
        meter.charge(key.len() / 8)?;
        meter.allocate(BLOCK_BYTES + key.len())?;
        Ok(key)
    }
}

/// Reuse JavaScript's decimal text for repeated numeric group keys. Keep the cache bounded:
/// a column of unique numbers should not retain a second copy of every key.
#[derive(Default)]
struct NumericKeyCache(HashMap<u64, Rc<str>>);

impl NumericKeyCache {
    fn text(&mut self, value: &V, meter: &Meter) -> Result<Rc<str>, String> {
        match value {
            V::Num(number) => self.key(*number, meter),
            _ => value.to_text(meter),
        }
    }

    fn key(&mut self, number: f64, meter: &Meter) -> Result<Rc<str>, String> {
        if let Some(text) = self.0.get(&number.to_bits()) {
            // Preserve the transform budget that `V::to_text` charges per row.
            meter.charge_digits(number)?;
            meter.charge(text.len())?;
            meter.allocate(BLOCK_BYTES + text.len())?;
            return Ok(text.clone());
        }
        let text = V::Num(number).to_text(meter)?;
        if self.0.len() < 256 {
            self.0.insert(number.to_bits(), text.clone());
        }
        Ok(text)
    }
}

/// The records of each group, by their position, in the order they come first.
pub(super) fn group(
    records: &[Record],
    fields: &[Field],
    keys: Keys,
    meter: &Meter,
) -> Result<Vec<Vec<usize>>, String> {
    meter.charge(records.len())?;
    meter.allocate(records.len().saturating_mul(2 * size_of::<usize>()))?;
    if fields.is_empty() {
        return Ok(if records.is_empty() {
            Vec::new()
        } else {
            vec![(0..records.len()).collect()]
        });
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut index: HashMap<Rc<str>, usize> = HashMap::new();
    let mut values = Vec::with_capacity(fields.len());
    let mut numeric_keys = NumericKeyCache::default();
    for (row, record) in records.iter().enumerate() {
        values.clear();
        for field in fields {
            values.push(field.read(record, meter)?);
        }
        let key = keys.key(&values, meter, &mut numeric_keys)?;
        // Hashing reads the key.
        meter.charge(2 + key.len() / 4)?;
        match index.get(&key) {
            Some(&group) => groups[group].push(row),
            None => {
                meter.allocate(4 * BLOCK_BYTES + size_of::<Vec<usize>>())?;
                index.insert(key, groups.len());
                groups.push(vec![row]);
            }
        }
    }
    Ok(groups)
}

/// The order of records by some fields, `true` for a descending one.
#[derive(Default)]
pub(super) struct Order(Vec<(Field, bool)>);

/// The values an [`Order`] compares, row after row.
pub(super) struct SortKeys<'a> {
    order: &'a Order,
    values: Vec<V>,
}

impl Order {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The keys of the records that the fields are in.
    pub(super) fn roots(&self) -> HashSet<&str> {
        let roots = self.0.iter().filter_map(|(field, _)| field.access.first());
        roots.map(String::as_str).collect()
    }

    pub(super) fn keys(
        &self,
        records: &[Record],
        rows: &[usize],
        meter: &Meter,
    ) -> Result<SortKeys<'_>, String> {
        let count = rows.len().saturating_mul(self.0.len());
        meter.allocate(count.saturating_mul(VALUE_BYTES))?;
        let mut values = Vec::with_capacity(count);
        for &row in rows {
            for (field, _) in &self.0 {
                values.push(field.read(&records[row], meter)?);
            }
        }
        Ok(SortKeys {
            order: self,
            values,
        })
    }

    /// Sort `rows`, records that compare equal keeping their order.
    pub(super) fn sort(
        &self,
        records: &[Record],
        rows: &mut Vec<usize>,
        meter: &Meter,
    ) -> Result<(), String> {
        if self.is_empty() {
            return Ok(());
        }
        let keys = self.keys(records, rows, meter)?;
        let sorted = merge_sort(rows.len(), meter, |a, b| keys.compare(a, b, meter))?;
        *rows = sorted.into_iter().map(|index| rows[index]).collect();
        Ok(())
    }
}

impl SortKeys<'_> {
    pub(super) fn compare(&self, a: usize, b: usize, meter: &Meter) -> Result<Ordering, String> {
        let count = self.order.0.len();
        for (index, (_, descending)) in self.order.0.iter().enumerate() {
            let left = &self.values[a * count + index];
            let right = &self.values[b * count + index];
            let order = ascending(left, right, meter)?;
            if order.is_ne() {
                return Ok(if *descending { order.reverse() } else { order });
            }
        }
        Ok(Ordering::Equal)
    }
}

/// Vega's `ascending`: null comes first, then what is not a number, then the rest.
pub(super) fn ascending(left: &V, right: &V, meter: &Meter) -> Result<Ordering, String> {
    meter.charge(1)?;
    match (left.is_nullish(), right.is_nullish()) {
        (true, true) => return Ok(Ordering::Equal),
        (true, false) => return Ok(Ordering::Less),
        (false, true) => return Ok(Ordering::Greater),
        (false, false) => {}
    }
    if let Some(order) = compare(left, right, meter)?.filter(|order| order.is_ne()) {
        return Ok(order);
    }
    let is_nan = |value: &V| matches!(value, V::Num(number) | V::Date(number) if number.is_nan());
    Ok(is_nan(right).cmp(&is_nan(left)))
}

/// Positions `0..count` in a stable order. JavaScript's comparisons need not be
/// consistent, for which the sorts of the standard library may panic.
pub(super) fn merge_sort(
    count: usize,
    meter: &Meter,
    compare: impl Fn(usize, usize) -> Result<Ordering, String>,
) -> Result<Vec<usize>, String> {
    meter.charge(count)?;
    meter.allocate(count.saturating_mul(2 * size_of::<usize>()))?;
    let mut from: Vec<usize> = (0..count).collect();
    let mut to = Vec::with_capacity(count);
    let mut width = 1;
    while width < count {
        to.clear();
        for pair in from.chunks(2 * width) {
            let (mut left, mut right) = pair.split_at(width.min(pair.len()));
            while let (Some(&a), Some(&b)) = (left.first(), right.first()) {
                if compare(b, a)?.is_lt() {
                    to.push(b);
                    right = &right[1..];
                } else {
                    to.push(a);
                    left = &left[1..];
                }
            }
            to.extend_from_slice(left);
            to.extend_from_slice(right);
        }
        meter.charge(count / 4)?;
        std::mem::swap(&mut from, &mut to);
        width *= 2;
    }
    Ok(from)
}

/// Makes records that share no field with the input.
pub(super) struct NewRecords {
    empty: Rc<Map<String, Value>>,
}

impl NewRecords {
    pub(super) fn new() -> Self {
        Self {
            empty: Rc::new(Map::new()),
        }
    }

    pub(super) fn make(&self, fields: usize, meter: &Meter) -> Result<Record, String> {
        meter.charge(1)?;
        meter.allocate(size_of::<Record>() + BLOCK_BYTES)?;
        Ok(Record {
            base: self.empty.clone(),
            changes: Vec::with_capacity(fields.min(64)),
        })
    }
}

/// Vega's `derive`: a copy of the record that can change on its own.
pub(super) fn derive(record: &Record, meter: &Meter) -> Result<Record, String> {
    meter.charge(1 + record.changes.len())?;
    meter.allocate(
        size_of::<Record>() + BLOCK_BYTES + (record.changes.len() + 2) * size_of::<Change>(),
    )?;
    Ok(record.clone())
}

/// Vega's `toNumber`.
pub(super) fn to_number(value: &V, meter: &Meter) -> Result<Option<f64>, String> {
    if is_missing(value) {
        return Ok(None);
    }
    value.to_number(meter).map(Some)
}

/// What Vega's statistics count as missing.
pub(super) fn is_missing(value: &V) -> bool {
    value.is_nullish() || matches!(value, V::Str(text) if text.is_empty())
}

pub(super) fn not_a(field: &Field, what: &str) -> String {
    format!("field {} is not {what} in a record", shown(&field.name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn repeated_numeric_group_keys_reuse_text_with_the_same_work_charge() {
        let mut keys = NumericKeyCache::default();
        let cold = Meter::new();
        let first = keys.key(7.5, &cold).unwrap();
        let warm = Meter::new();
        let second = keys.key(7.5, &warm).unwrap();
        assert!(Rc::ptr_eq(&first, &second));
        assert_eq!(cold.work_left(), warm.work_left());
        assert_eq!(&*keys.key(-0.0, &Meter::new()).unwrap(), "0");
        assert_eq!(&*keys.key(0.0, &Meter::new()).unwrap(), "0");
        for number in 0..300 {
            keys.key(number as f64, &Meter::new()).unwrap();
        }
        assert_eq!(keys.0.len(), 256);
    }

    #[test]
    fn numeric_and_text_group_keys_keep_javascript_string_equivalence() {
        let values = [
            json!(1),
            json!("1"),
            json!(1.0),
            json!(-0.0),
            json!(0),
            json!(2),
        ];
        let records: Vec<_> = values
            .into_iter()
            .map(|value| Record {
                base: Rc::new(Map::from_iter([("v".into(), value)])),
                changes: Vec::new(),
            })
            .collect();
        let groups = group(&records, &[Field::key("v")], Keys::Bars, &Meter::new()).unwrap();
        assert_eq!(groups, [vec![0, 1, 2], vec![3, 4], vec![5]]);
    }

    #[test]
    fn composite_group_keys_keep_javascript_string_equivalence() {
        let pairs = [
            (json!(1), json!(2)),
            (json!("1"), json!(2.0)),
            (json!(1.0), json!("2")),
            (json!(1), json!(3)),
        ];
        let records: Vec<_> = pairs
            .into_iter()
            .map(|(a, b)| Record {
                base: Rc::new(Map::from_iter([("a".into(), a), ("b".into(), b)])),
                changes: Vec::new(),
            })
            .collect();
        let groups = group(
            &records,
            &[Field::key("a"), Field::key("b")],
            Keys::Bars,
            &Meter::new(),
        )
        .unwrap();
        assert_eq!(groups, [vec![0, 1, 2], vec![3]]);
    }
}
