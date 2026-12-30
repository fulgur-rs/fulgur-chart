//! What the labels of a Vega axis say: `format` on dates and categories, and `labelExpr`.
//!
//! The ticks are only known once the axis is laid out, so its layout writes the labels. The
//! expression runs here on values of the data first, to report what it cannot do.

use super::expr::{Change, Expression, Meter, Record, V};
use crate::ir::{VegaLabelExpr, VegaLabelText, VegaLabelValue};
use serde_json::Map;
use std::rc::Rc;

/// The most work and memory of one label.
const MAX_LABEL_WORK: u64 = 100_000;
const MAX_LABEL_BYTES: u64 = 1 << 16;
/// How often an axis is laid out while a composed view finds its place, at most.
const LAYOUTS: usize = 32;
/// The ticks that a continuous axis is expected to have at most.
const EXPECTED_TICKS: usize = 100;

/// What a tick stands for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum TickValue<'a> {
    Number(f64),
    /// Unix milliseconds.
    Date(i64),
    Category(&'a str),
}

impl TickValue<'_> {
    fn to_value(self, text: &VegaLabelText) -> V {
        match self {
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
    }
}

/// Writes the labels of one axis.
pub(crate) struct LabelWriter<'a> {
    text: &'a VegaLabelText,
    expression: Option<(Expression, u64)>,
}

impl<'a> LabelWriter<'a> {
    pub(crate) fn new(text: &'a VegaLabelText) -> Self {
        let expression = text.expr.as_ref().and_then(|expr| {
            let expression = Expression::parse(&expr.source, &Meter::new()).ok()?;
            Some((expression, expr.work))
        });
        Self { text, expression }
    }

    /// The lines of the label that is `label` by default. `index` runs from 0 to 1 along the
    /// ticks.
    pub(crate) fn write(&self, value: TickValue<'_>, label: String, index: f64) -> Vec<String> {
        let label = self.format(value).unwrap_or(label);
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

fn evaluate(
    expression: &Expression,
    value: V,
    label: &str,
    index: f64,
    meter: &Meter,
) -> Result<Vec<String>, String> {
    let fields = [
        ("index", V::Num(index)),
        ("value", value),
        ("label", V::string(label)),
    ];
    let record = Record {
        base: Rc::new(Map::new()),
        changes: fields
            .map(|(field, value)| Change {
                field: field.into(),
                value,
                keep_input: false,
            })
            .into(),
    };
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
        let meter = Meter::with(MAX_LABEL_WORK, MAX_LABEL_BYTES);
        evaluate(&expression, value, label, 0.0, &meter)?;
        most = most.max(MAX_LABEL_WORK - meter.work_left());
        budget.charge(1)
    };
    for (value, label) in samples {
        try_on(from_label_value(*value), label)?;
    }
    for name in categories {
        try_on(V::string(name.as_str()), name)?;
    }
    let ticks = (samples.len() + categories.len()).max(EXPECTED_TICKS);
    let work = usize::try_from(most).unwrap_or(usize::MAX);
    budget.charge(
        source
            .len()
            .saturating_add(work.saturating_mul(ticks))
            .saturating_mul(LAYOUTS),
    )?;
    Ok(VegaLabelExpr {
        source: source.to_owned(),
        // Another branch can cost more than those that were tried.
        work: (most * 4 + 1_000).min(MAX_LABEL_WORK),
    })
}
