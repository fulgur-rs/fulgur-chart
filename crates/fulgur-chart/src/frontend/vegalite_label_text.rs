//! What the labels of a Vega axis say: `format` on dates and categories, and `labelExpr`.
//!
//! The ticks are only known once the axis is laid out, so its layout writes the labels. The
//! expression runs here on values of the data first, to report what it cannot do.

use super::expr::{Change, Expression, Meter, Record, V};
use super::transform::Tests;
use crate::ir::{VegaLabelExpr, VegaLabelText, VegaLabelValue, VegaTickChange, VegaTickRule};
use serde_json::{Map, Value};
use std::rc::Rc;

/// The most work and memory of one label.
const MAX_LABEL_WORK: u64 = 100_000;
const MAX_LABEL_BYTES: u64 = 1 << 16;
/// How often an axis is laid out while a composed view finds its place, at most.
const LAYOUTS: usize = 32;
/// The length of a text whose branches cost next to nothing.
const USUAL_LENGTH: usize = 4_000;
/// Expressions are tried at the first tick, in the middle, at the last one and at an only one.
const INDICES: [f64; 4] = [0.0, 0.5, 1.0, -1.0];
/// The ticks that a continuous axis is expected to have at most.
const EXPECTED_TICKS: usize = 100;

/// What a tick stands for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum TickValue<'a> {
    Number(f64),
    /// Unix milliseconds.
    Date(i64),
    Category(&'a str),
    /// The end of the last band, which is no value.
    Extra,
}

impl TickValue<'_> {
    fn to_value(self, text: &VegaLabelText) -> V {
        match self {
            Self::Extra => V::Undefined,
            Self::Number(number) => V::Num(number),
            Self::Date(millis) => V::Date(millis as f64),
            Self::Category(name) => {
                let shared = || text.values.iter().find_map(|values| values.get(name));
                match text.own_values.get(name).or_else(shared) {
                    Some(value) => from_label_value(*value),
                    None => V::string(name),
                }
            }
        }
    }
}

fn from_label_value(value: VegaLabelValue) -> V {
    match value {
        VegaLabelValue::Number(number) => V::Num(number),
        VegaLabelValue::Date(millis) => V::Date(millis as f64),
        VegaLabelValue::Bool(value) => V::Bool(value),
        VegaLabelValue::Null => V::Null,
        VegaLabelValue::Undefined => V::Undefined,
    }
}

/// Writes the labels of one axis.
pub(crate) struct LabelWriter<'a> {
    text: &'a VegaLabelText,
    expression: Option<(Expression, u64)>,
    tests: Tests,
}

impl<'a> LabelWriter<'a> {
    pub(crate) fn new(text: &'a VegaLabelText) -> Self {
        let expression = text.expr.as_ref().and_then(|expr| {
            let expression = Expression::parse(&expr.source, &Meter::new()).ok()?;
            Some((expression, expr.work))
        });
        let mut tests = Tests::new(false, &Rc::new(Meter::new()));
        // They have been read before.
        let readable = text
            .rules
            .iter()
            .flat_map(|rule| &rule.tests)
            .all(|test| tests.add(test, "test").is_ok());
        debug_assert!(readable);
        Self {
            text,
            expression,
            tests,
        }
    }

    /// The label that is `label` without a format, before the expression applies.
    pub(crate) fn formatted(&self, value: TickValue<'_>, label: String) -> String {
        self.format(value).unwrap_or(label)
    }

    /// What the properties that depend on the tick say about it.
    pub(crate) fn changes(
        &self,
        value: TickValue<'_>,
        label: &str,
        index: f64,
    ) -> Vec<VegaTickChange> {
        let rules = &self.text.rules;
        if rules.is_empty() {
            return Vec::new();
        }
        let meter = Meter::with(self.text.rule_work, MAX_LABEL_BYTES);
        let datum = tick_record(value.to_value(self.text), label, index);
        let mut first = 0;
        rules
            .iter()
            .filter_map(|rule: &VegaTickRule| {
                let count = rule.tests.len();
                let met = (0..count).find(|test| {
                    let test = self.tests.holds(first + test, &datum, &meter);
                    test.unwrap_or(false)
                });
                first += count;
                rule.changes.get(met.unwrap_or(count)).cloned()
            })
            .collect()
    }

    /// The lines of a formatted label. `index` runs from 0 to 1 along the ticks.
    pub(crate) fn write(&self, value: TickValue<'_>, label: String, index: f64) -> Vec<String> {
        let Some((expression, work)) = &self.expression else {
            return vec![label];
        };
        let meter = Meter::with(*work, MAX_LABEL_BYTES);
        let value = value.to_value(self.text);
        evaluate(expression, value, &label, index, &meter).unwrap_or_else(|_| vec![label])
    }

    fn format(&self, value: TickValue<'_>) -> Option<String> {
        let number = || value.to_value(self.text).to_number(&Meter::new()).ok();
        if let Some(format) = &self.text.time {
            let millis = match value.to_value(self.text) {
                V::Str(date) => {
                    let date = serde_json::Value::from(&*date);
                    crate::temporal::vega_millis("label", &date).ok()? as f64
                }
                _ => super::expr_date::clip(number()?),
            };
            return (!millis.is_nan()).then(|| format.format(millis as i64));
        }
        let format = self.text.number.as_ref()?;
        Some(format.format(number()?))
    }
}

fn tick_record(value: V, label: &str, index: f64) -> Record {
    let fields = [
        ("index", V::Num(index)),
        ("value", value),
        ("label", V::string(label)),
    ];
    Record {
        base: Rc::new(Map::new()),
        changes: fields
            .map(|(field, value)| Change {
                field: field.into(),
                value,
                keep_input: false,
            })
            .into(),
    }
}

fn evaluate(
    expression: &Expression,
    value: V,
    label: &str,
    index: f64,
    meter: &Meter,
) -> Result<Vec<String>, String> {
    let record = tick_record(value, label, index);
    let line = |value: &V| {
        if value.is_nullish() {
            Ok(String::new())
        } else {
            value.to_text(meter).map(|text| text.to_string())
        }
    };
    match expression.evaluate(&record, meter)? {
        V::Array(lines) => lines.iter().map(line).collect(),
        value => Ok(vec![line(&value)?]),
    }
}

/// Read a `labelExpr` and try it on `samples`, the values of the ticks with their labels.
/// Layouts repeat its work, which `budget` has to allow for.
pub(super) fn parse_expression(
    source: &str,
    samples: &[(VegaLabelValue, String)],
    categories: &[String],
    budget: &Meter,
) -> Result<VegaLabelExpr, String> {
    let expression = Expression::parse(source, budget)?;
    let mut most = 0;
    let mut try_on = |value: V, label: &str| {
        for index in INDICES {
            let meter = Meter::with(MAX_LABEL_WORK, MAX_LABEL_BYTES);
            evaluate(&expression, value.clone(), label, index, &meter)?;
            most = most.max(MAX_LABEL_WORK - meter.work_left());
        }
        budget.charge(INDICES.len())
    };
    for (value, label) in samples {
        try_on(from_label_value(*value), label)?;
    }
    for name in categories {
        try_on(V::string(name.as_str()), name)?;
    }
    let most = with_other_branches(most, source.len());
    charge_layouts(most, source.len(), samples.len() + categories.len(), budget)?;
    Ok(VegaLabelExpr {
        source: source.to_owned(),
        work: allowed_work(most),
    })
}

/// Try the `tests` of properties that depend on the tick, given with their paths, on
/// `samples`. Returns how much all of them may cost for one tick.
pub(super) fn try_tests<'a>(
    tests: impl Iterator<Item = (String, &'a Value)>,
    samples: &[(VegaLabelValue, String)],
    categories: &[String],
    strict: bool,
    budget: &Rc<Meter>,
) -> Result<u64, String> {
    let mut compiled = Tests::new(strict, budget);
    let mut paths = Vec::new();
    let mut length = 0;
    for (path, test) in tests {
        compiled.add(test, &path)?;
        paths.push(path);
        length += test.to_string().len();
    }
    if paths.is_empty() {
        return Ok(0);
    }
    let mut most = 0;
    let mut try_on = |value: V, label: &str| {
        for index in INDICES {
            let meter = Meter::with(MAX_LABEL_WORK, MAX_LABEL_BYTES);
            let datum = tick_record(value.clone(), label, index);
            for (test, path) in paths.iter().enumerate() {
                let result = compiled.holds(test, &datum, &meter);
                result.map_err(|error| format!("{path}: {error}"))?;
            }
            most = most.max(MAX_LABEL_WORK - meter.work_left());
        }
        budget.charge(INDICES.len())
    };
    for (value, label) in samples {
        try_on(from_label_value(*value), label)?;
    }
    for name in categories {
        try_on(V::string(name.as_str()), name)?;
    }
    let most = with_other_branches(most, length);
    charge_layouts(most, length, samples.len() + categories.len(), budget)?;
    Ok(allowed_work(most))
}

/// Layouts repeat the work of every tick.
fn charge_layouts(most: u64, length: usize, ticks: usize, budget: &Meter) -> Result<(), String> {
    let work = usize::try_from(most).unwrap_or(usize::MAX);
    budget.charge(
        length
            .saturating_add(work.saturating_mul(ticks.max(EXPECTED_TICKS)))
            .saturating_mul(LAYOUTS),
    )
}

/// What was tried can have left out branches that cost as much as they are long.
fn with_other_branches(most: u64, length: usize) -> u64 {
    most.max(length.saturating_sub(USUAL_LENGTH) as u64 / 8)
}

/// Other values can cost more than those that were tried.
fn allowed_work(most: u64) -> u64 {
    (most * 4 + 3_000).min(MAX_LABEL_WORK)
}
