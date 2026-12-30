//! The Vega-Lite transforms `lookup`, `density`, `quantile`, `regression`, `loess` and
//! `sample`.

use super::expr::{BLOCK_BYTES, FIELD_BYTES, Meter, Record, V, VALUE_BYTES, compare};
use super::transform::bounded;
use super::transform_aggregate::quantile as quantile_sorted;
use super::transform_table::{Definition, Field, Keys, NewRecords, Operation, group, is_missing};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::rc::Rc;

/// A kernel or a prediction, in units of [`Meter::charge`].
const TERM_WORK: usize = 1;

/// The names `as` gives, or the default ones.
fn given_names(step: &Map<String, Value>, defaults: [&str; 2]) -> [String; 2] {
    let given = |index: usize| step.get("as").and_then(|names| names.get(index)?.as_str());
    [0, 1].map(|index| given(index).unwrap_or(defaults[index]).to_string())
}

/// The names of the fields that a step of `kind` writes.
pub(super) fn names(kind: &str, step: &Map<String, Value>) -> Vec<String> {
    let text = |key: &str| step.get(key).and_then(Value::as_str).unwrap_or_default();
    match kind {
        "density" => given_names(step, ["value", "density"]).into(),
        "quantile" => given_names(step, ["prob", "value"]).into(),
        "regression" | "loess" => given_names(step, [text("on"), text(kind)]).into(),
        "lookup" => {
            let names = match step.get("as") {
                Some(Value::String(name)) => return vec![name.clone()],
                Some(Value::Array(names)) => Some(names),
                _ => step
                    .get("from")
                    .and_then(|from| from.get("fields")?.as_array()),
            };
            let names = names.into_iter().flatten().filter_map(Value::as_str);
            names.map(String::from).collect()
        }
        _ => Vec::new(),
    }
}

fn output(definition: &Definition<'_>, kind: &str) -> Result<[Rc<str>; 2], String> {
    if definition.texts("as")?.len() > 2 {
        return definition.error("as", "must be at most two names");
    }
    let mut names = names(kind, definition.object).into_iter().map(Rc::from);
    let mut name = || names.next().unwrap_or_default();
    Ok([name(), name()])
}

fn flag(definition: &Definition<'_>, key: &str) -> Result<bool, String> {
    match definition.get(key) {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => definition.error(key, "must be a boolean"),
    }
}

/// `extent: [min, max]`.
fn domain(definition: &Definition<'_>) -> Result<Option<[f64; 2]>, String> {
    let ends = match definition.list("extent")? {
        [] if definition.get("extent").is_none() => return Ok(None),
        [min, max] => min.as_f64().zip(max.as_f64()),
        _ => None,
    };
    match ends {
        Some((min, max)) => Ok(Some([min, max])),
        None => definition.error("extent", "must be two numbers"),
    }
}

/// `lookup`: values of the record of other data that has the same key.
struct Lookup {
    key: Field,
    /// For each key the values of `names`.
    index: HashMap<Rc<str>, Vec<V>>,
    names: Vec<Rc<str>>,
    default: V,
}

/// The parts of a `lookup` step but for its data.
pub(super) struct LookupKeys {
    key: Field,
    from: Field,
    /// `None` for the whole record.
    fields: Option<Vec<Field>>,
    names: Vec<Rc<str>>,
    default: V,
}

pub(super) fn lookup(definition: &Definition<'_>, meter: &Meter) -> Result<LookupKeys, String> {
    definition.allow(&["lookup", "from", "as", "default"])?;
    let Some(from) = definition.get("from").and_then(Value::as_object) else {
        return definition.error("from", "must be an object");
    };
    let path = format!("{}.from", definition.path);
    let from = Definition {
        object: from,
        path: &path,
        strict: definition.strict,
    };
    if from.object.contains_key("param") {
        return from.error("param", "is not supported: there are no selections");
    }
    from.allow(&["data", "key", "fields"])?;
    let fields = match from.get("fields") {
        None => None,
        Some(_) => Some(from.fields("fields")?),
    };
    let names: Vec<Rc<str>> = match (definition.get("as"), &fields) {
        (None, Some(fields)) => fields.iter().map(|field| field.name.clone()).collect(),
        (Some(Value::String(name)), _) => vec![name.as_str().into()],
        (Some(Value::Array(_)), Some(_)) => {
            definition.texts("as")?.into_iter().map(Rc::from).collect()
        }
        (_, None) => return definition.error("as", "must be a name when from.fields is missing"),
        _ => return definition.error("as", "must be a name or an array of names"),
    };
    if fields
        .as_ref()
        .is_some_and(|fields| fields.len() != names.len())
    {
        return definition.error("as", "must have a name for each of from.fields");
    }
    // Vega-Lite only passes on a default that is truthy.
    let default = match definition.get("default") {
        None => V::Null,
        Some(value) => Some(V::from_json(value, meter)?)
            .filter(V::truthy)
            .unwrap_or(V::Null),
    };
    Ok(LookupKeys {
        key: definition.field("lookup")?,
        from: from.field("key")?,
        fields,
        names,
        default,
    })
}

impl LookupKeys {
    /// Index the records to look up in. The last one of a key counts.
    pub(super) fn with(
        self,
        records: &[Record],
        meter: &Meter,
    ) -> Result<Box<dyn Operation>, String> {
        let mut index = HashMap::new();
        for record in records {
            let key = self.from.read(record, meter)?.to_text(meter)?;
            let values = match &self.fields {
                Some(fields) => {
                    meter.allocate(BLOCK_BYTES + fields.len() * VALUE_BYTES)?;
                    let values = fields.iter().map(|field| field.read(record, meter));
                    values.collect::<Result<_, _>>()?
                }
                None => {
                    let value = record.to_object(meter)?;
                    value.check_depth(meter)?;
                    vec![value]
                }
            };
            meter.charge(2 + key.len() / 4)?;
            meter.allocate(2 * BLOCK_BYTES + FIELD_BYTES + key.len())?;
            index.insert(key, values);
        }
        Ok(Box::new(Lookup {
            key: self.key,
            index,
            names: self.names,
            default: self.default,
        }))
    }
}

impl Operation for Lookup {
    fn apply(&self, mut records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        for record in &mut records {
            let key = self.key.read(record, meter)?.to_text(meter)?;
            meter.charge(2 + key.len() / 4)?;
            let found = self.index.get(&key);
            for (index, name) in self.names.iter().enumerate() {
                let value = found.map_or(&self.default, |values| &values[index]);
                record.set(name, value.clone(), false, meter)?;
            }
        }
        Ok(records)
    }
}

/// Writes the results for the groups of a transform that makes new records.
struct Groups {
    fields: Vec<Field>,
    /// Whether there is a `groupby`, even an empty one.
    given: bool,
    names: [Rc<str>; 2],
}

impl Groups {
    fn parse(definition: &Definition<'_>, kind: &str) -> Result<Self, String> {
        Ok(Self {
            fields: definition.fields("groupby")?,
            given: definition.get("groupby").is_some(),
            names: output(definition, kind)?,
        })
    }

    /// The records of each group. Those without a record have nothing to draw.
    fn of(&self, records: &[Record], meter: &Meter) -> Result<Vec<Vec<usize>>, String> {
        group(records, &self.fields, Keys::Commas, meter)
    }

    fn dimensions(&self, record: &Record, meter: &Meter) -> Result<Vec<V>, String> {
        let values = self.fields.iter().map(|field| field.read(record, meter));
        values.collect()
    }

    fn push(
        &self,
        result: &mut Vec<Record>,
        new: &NewRecords,
        dimensions: &[V],
        point: [V; 2],
        meter: &Meter,
    ) -> Result<(), String> {
        let mut record = new.make(dimensions.len() + 2, meter)?;
        for (field, value) in self.fields.iter().zip(dimensions) {
            record.set(&field.name, value.clone(), false, meter)?;
        }
        for (name, value) in self.names.iter().zip(point) {
            record.set(name, value, false, meter)?;
        }
        result.push(record);
        Ok(())
    }
}

/// The values as numbers the way arithmetic reads them.
fn numbers(values: &[V], meter: &Meter) -> Result<Vec<f64>, String> {
    meter.charge(values.len())?;
    meter.allocate(values.len().saturating_mul(size_of::<f64>()))?;
    values.iter().map(|value| value.to_number(meter)).collect()
}

/// The numbers that Vega's statistics use, in ascending order.
fn sorted_numbers(values: &[V], numbers: &[f64], meter: &Meter) -> Result<Vec<f64>, String> {
    meter.allocate(values.len().saturating_mul(size_of::<f64>()))?;
    let mut sorted: Vec<f64> = values
        .iter()
        .zip(numbers)
        .filter(|(value, number)| !is_missing(value) && !number.is_nan())
        .map(|(_, number)| *number)
        .collect();
    let levels = sorted.len().checked_ilog2().unwrap_or(0) as usize + 1;
    meter.charge(sorted.len().saturating_mul(levels))?;
    sorted.sort_by(f64::total_cmp);
    Ok(sorted)
}

/// Vega's `extent`, which compares text as text. `None` without any value.
fn extent<'a>(
    values: impl Iterator<Item = &'a V>,
    meter: &Meter,
) -> Result<Option<[f64; 2]>, String> {
    let mut ends: Option<(&V, &V)> = None;
    for value in values {
        meter.charge(1)?;
        if value.is_nullish() || matches!(value, V::Num(n) | V::Date(n) if n.is_nan()) {
            continue;
        }
        let (min, max) = ends.unwrap_or((value, value));
        let below = compare(value, min, meter)?.is_some_and(|order| order.is_lt());
        let above = compare(value, max, meter)?.is_some_and(|order| order.is_gt());
        ends = Some((
            if below { value } else { min },
            if above { value } else { max },
        ));
    }
    match ends {
        Some((min, max)) => Ok(Some([min.to_number(meter)?, max.to_number(meter)?])),
        None => Ok(None),
    }
}

/// Vega's `sampleCurve`: points of `curve`, more of them where it bends.
fn sample_curve(
    curve: &dyn Fn(f64) -> Result<f64, String>,
    [min, max]: [f64; 2],
    [fewest, most]: [f64; 2],
    meter: &Meter,
) -> Result<Vec<[f64; 2]>, String> {
    let most = most.max(fewest);
    let point = |x: f64| -> Result<[f64; 2], String> {
        meter.charge(4)?;
        meter.allocate(2 * size_of::<[f64; 2]>())?;
        Ok([x, curve(x)?])
    };
    let span = max - min;
    let mut points = vec![point(min)?];
    let mut step = 1.0;
    if fewest == most {
        while step < most {
            points.push(point(min + step / fewest * span)?);
            step += 1.0;
        }
        points.push(point(max)?);
        return Ok(points);
    }
    let mut next = vec![point(max)?];
    let mut index = fewest - 1.0;
    while index > 0.0 {
        next.push(point(min + index / fewest * span)?);
        index -= 1.0;
    }
    let (mut low, mut high) = (points[0][1], points[0][1]);
    for [_, y] in &next {
        if *y < low {
            low = *y;
        }
        if *y > high {
            high = *y;
        }
    }
    let shortest = span / most;
    let (sx, sy) = (1.0 / span, 1.0 / (high - low));
    let angle =
        |from: [f64; 2], to: [f64; 2]| (sy * (to[1] - from[1])).atan2(sx * (to[0] - from[0]));
    let mut from = points[0];
    while let Some(&to) = next.last() {
        let middle = point((from[0] + to[0]) / 2.0)?;
        let bends = (angle(from, to) - angle(from, middle)).abs() > 0.5 * PI / 180.0;
        if middle[0] - from[0] >= shortest && bends {
            next.push(middle);
        } else {
            from = to;
            points.push(to);
            next.pop();
        }
    }
    Ok(points)
}

/// `density`: a kernel density estimate for each group.
struct Density {
    field: Field,
    groups: Groups,
    bandwidth: f64,
    counts: bool,
    cumulative: bool,
    extent: Option<[f64; 2]>,
    shared: bool,
    steps: [f64; 2],
}

pub(super) fn density(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&[
        "density",
        "groupby",
        "cumulative",
        "counts",
        "bandwidth",
        "extent",
        "minsteps",
        "maxsteps",
        "steps",
        "resolve",
        "as",
    ])?;
    let shared = match definition.text("resolve")? {
        None | Some("shared") => true,
        Some("independent") => false,
        Some(other) => {
            let what = format!("{:?} is not shared or independent", bounded(other));
            return definition.error("resolve", &what);
        }
    };
    // Zero is the same as nothing.
    let number = |key: &str| Ok::<_, String>(definition.number(key)?.filter(|n| *n != 0.0));
    let steps = number("steps")?;
    let fewest = steps.or(number("minsteps")?).unwrap_or(25.0);
    let most = steps.or(number("maxsteps")?).unwrap_or(200.0);
    Ok(Box::new(Density {
        field: definition.field("density")?,
        groups: Groups::parse(definition, "density")?,
        bandwidth: number("bandwidth")?.unwrap_or(0.0),
        counts: flag(definition, "counts")?,
        cumulative: flag(definition, "cumulative")?,
        extent: domain(definition)?,
        shared,
        steps: [if shared { most } else { fewest }, most],
    }))
}

/// Scott's rule the way Vega has it.
fn bandwidth(values: &[V], numbers: &[f64], meter: &Meter) -> Result<f64, String> {
    let sorted = sorted_numbers(values, numbers, meter)?;
    let (mut count, mut mean, mut sum) = (0.0, 0.0, 0.0);
    for (value, number) in values.iter().zip(numbers) {
        if !value.is_nullish() && !number.is_nan() {
            count += 1.0;
            let delta = number - mean;
            mean += delta / count;
            sum += delta * (number - mean);
        }
    }
    let deviation = if count > 1.0 {
        (sum / (count - 1.0)).sqrt()
    } else {
        f64::NAN
    };
    let first = quantile_sorted(&sorted, 0.25).unwrap_or(f64::NAN);
    let third = quantile_sorted(&sorted, 0.75).unwrap_or(f64::NAN);
    let spread = (third - first) / 1.34;
    // Unlike `f64::min`, JavaScript's keeps NaN.
    let least = if deviation.is_nan() || spread.is_nan() {
        f64::NAN
    } else {
        deviation.min(spread)
    };
    let truthy = |number: &f64| *number != 0.0 && !number.is_nan();
    let spread = [least, deviation, first.abs()].into_iter().find(truthy);
    Ok(1.06 * spread.unwrap_or(1.0) * (values.len() as f64).powf(-0.2))
}

fn normal_density(z: f64) -> f64 {
    (-0.5 * z * z).exp() / (2.0 * PI).sqrt()
}

/// The approximation of West (2009) that Vega uses.
fn normal_cumulative(z: f64) -> f64 {
    let distance = z.abs();
    let polynomial = |coefficients: &[f64]| {
        let terms = coefficients.iter();
        terms.fold(0.0, |sum, term| sum * distance + term)
    };
    let below = if distance > 37.0 {
        0.0
    } else {
        let exp = (-distance * distance / 2.0).exp();
        if distance < 7.071_067_811_865_47 {
            let above = polynomial(&[
                3.526_249_659_989_11e-2,
                0.700_383_064_443_688,
                6.373_962_203_531_65,
                33.912_866_078_383,
                112.079_291_497_871,
                221.213_596_169_931,
                220.206_867_912_376,
            ]);
            let under = polynomial(&[
                8.838_834_764_831_84e-2,
                1.755_667_163_182_64,
                16.064_177_579_207,
                86.780_732_202_946_1,
                296.564_248_779_674,
                637.333_633_378_831,
                793.826_512_519_948,
                440.413_735_824_752,
            ]);
            exp * above / under
        } else {
            let tail = [4.0, 3.0, 2.0, 1.0];
            let sum = tail
                .into_iter()
                .fold(distance + 0.65, |sum, term| distance + term / sum);
            exp / sum / 2.506_628_274_631
        }
    };
    if z > 0.0 { 1.0 - below } else { below }
}

impl Operation for Density {
    fn apply(&self, records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        let mut groups = Vec::new();
        for rows in self.groups.of(&records, meter)? {
            groups.push((rows[0], self.field.column(&records, &rows, meter)?));
        }
        let domain = match self.extent {
            None if self.shared => extent(groups.iter().flat_map(|(_, values)| values), meter)?,
            given => given,
        };
        let new = NewRecords::new();
        let mut result = Vec::new();
        for (first, values) in &groups {
            let own = match domain {
                Some(domain) => Some(domain),
                None => extent(values.iter(), meter)?,
            };
            let Some(own) = own else {
                continue;
            };
            let numbers = numbers(values, meter)?;
            let count = numbers.len() as f64;
            let width = if self.bandwidth == 0.0 {
                bandwidth(values, &numbers, meter)?
            } else {
                self.bandwidth
            };
            let curve = |x: f64| {
                meter.charge(numbers.len().saturating_mul(TERM_WORK))?;
                let scaled = numbers.iter().map(|number| (x - number) / width);
                Ok(if self.cumulative {
                    scaled.fold(0.0, |sum, z| sum + normal_cumulative(z)) / count
                } else {
                    scaled.fold(0.0, |sum, z| sum + normal_density(z)) / width / count
                })
            };
            let scale = if self.counts { count } else { 1.0 };
            let dimensions = self.groups.dimensions(&records[*first], meter)?;
            for [x, y] in sample_curve(&curve, own, self.steps, meter)? {
                let point = [V::Num(x), V::Num(y * scale)];
                self.groups
                    .push(&mut result, &new, &dimensions, point, meter)?;
            }
        }
        Ok(result)
    }
}

/// `quantile`: the values below which certain shares of each group are.
struct Quantiles {
    field: Field,
    groups: Groups,
    probabilities: Vec<f64>,
}

pub(super) fn quantile(
    definition: &Definition<'_>,
    meter: &Meter,
) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["quantile", "groupby", "probs", "step", "as"])?;
    let step = definition.number("step")?.filter(|step| *step != 0.0);
    let probabilities = if definition.get("probs").is_some() {
        let given = definition.list("probs")?;
        meter.charge(given.len())?;
        match given.iter().map(Value::as_f64).collect() {
            Some(given) => given,
            None => return definition.error("probs", "must be an array of numbers"),
        }
    } else {
        let step = step.unwrap_or(0.01);
        let start = step / 2.0;
        let count = ((1.0 - 1e-14 - start) / step).ceil().max(0.0) as usize;
        meter.charge(count)?;
        meter.allocate(count.saturating_mul(size_of::<f64>()))?;
        (0..count)
            .map(|index| start + index as f64 * step)
            .collect()
    };
    Ok(Box::new(Quantiles {
        field: definition.field("quantile")?,
        groups: Groups::parse(definition, "quantile")?,
        probabilities,
    }))
}

impl Operation for Quantiles {
    fn apply(&self, records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        let new = NewRecords::new();
        let mut result = Vec::new();
        for rows in self.groups.of(&records, meter)? {
            let values = self.field.column(&records, &rows, meter)?;
            let sorted = sorted_numbers(&values, &numbers(&values, meter)?, meter)?;
            let dimensions = self.groups.dimensions(&records[rows[0]], meter)?;
            for &share in &self.probabilities {
                let value = quantile_sorted(&sorted, share).map_or(V::Undefined, V::Num);
                let point = [V::Num(share), value];
                self.groups
                    .push(&mut result, &new, &dimensions, point, meter)?;
            }
        }
        Ok(result)
    }
}

/// The points of a group that have the numbers to fit, in their order.
fn points(
    xs: &[V],
    ys: &[V],
    method: Option<Method>,
    meter: &Meter,
) -> Result<Vec<[f64; 2]>, String> {
    meter.charge(xs.len())?;
    meter.allocate(xs.len().saturating_mul(size_of::<[f64; 2]>()))?;
    let mut points = Vec::with_capacity(xs.len());
    for (x, y) in xs.iter().zip(ys) {
        if x.is_nullish() || y.is_nullish() {
            continue;
        }
        let mut point = [x.to_number(meter)?, y.to_number(meter)?];
        // The mean does not depend on x.
        if method == Some(Method::Poly(0)) {
            point[0] = 0.0;
        }
        if !point[0].is_nan() && !point[1].is_nan() {
            points.push(point);
        }
    }
    Ok(points)
}

/// The mean of what `of` makes of each point, updated point by point like in Vega.
fn mean(points: &[[f64; 2]], of: impl Fn(f64, f64) -> f64) -> f64 {
    let steps = points.iter().zip(1_u32..);
    steps.fold(0.0, |mean, (&[x, y], count)| {
        mean + (of(x, y) - mean) / f64::from(count)
    })
}

/// Ordinary least squares: the intercept and the slope.
fn least_squares(x: f64, y: f64, xy: f64, x2: f64) -> [f64; 2] {
    let delta = x2 - x * x;
    let slope = if delta.abs() < 1e-24 {
        0.0
    } else {
        (xy - x * y) / delta
    };
    [y - slope * x, slope]
}

fn centered(points: &[[f64; 2]], [ux, uy]: [f64; 2]) -> Vec<[f64; 2]> {
    points.iter().map(|[x, y]| [x - ux, y - uy]).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Method {
    Linear,
    Log,
    Exp,
    Pow,
    Quad,
    Poly(usize),
}

/// A fitted curve.
struct Model {
    coefficients: Vec<f64>,
    predict: Box<dyn Fn(f64) -> f64>,
    /// The mean the error is compared with.
    middle: f64,
}

impl Method {
    fn fit(self, points: &[[f64; 2]], meter: &Meter) -> Result<Model, String> {
        let order = match self {
            Method::Poly(order) => order,
            _ => 1,
        };
        // Sums over the points for each entry of the matrix, which is then solved.
        let size = order.saturating_add(1);
        meter.charge(
            size.saturating_mul(size)
                .saturating_mul(points.len().saturating_add(size)),
        )?;
        meter.charge(points.len().saturating_mul(8))?;
        meter.allocate(points.len().saturating_mul(size_of::<[f64; 2]>()))?;
        meter.allocate(size.saturating_mul(size).saturating_mul(size_of::<f64>()))?;
        let middle = mean(points, |_, y| y);
        let line = |predict: fn([f64; 2], f64) -> f64, coefficients: [f64; 2]| Model {
            coefficients: coefficients.into(),
            predict: Box::new(move |x| predict(coefficients, x)),
            middle,
        };
        Ok(match self {
            Method::Poly(0) => Model {
                coefficients: vec![middle],
                predict: Box::new(move |_| middle),
                middle,
            },
            Method::Linear | Method::Poly(1) => {
                let [x, xy] = [mean(points, |x, _| x), mean(points, |x, y| x * y)];
                let x2 = mean(points, |x, _| x * x);
                line(|[a, b], x| a + b * x, least_squares(x, middle, xy, x2))
            }
            Method::Log => {
                let x = mean(points, |x, _| x.ln());
                let xy = mean(points, |x, y| x.ln() * y);
                let x2 = mean(points, |x, _| x.ln() * x.ln());
                line(|[a, b], x| a + b * x.ln(), least_squares(x, middle, xy, x2))
            }
            Method::Pow => {
                let x = mean(points, |x, _| x.ln());
                let y = mean(points, |_, y| y.ln());
                let xy = mean(points, |x, y| x.ln() * y.ln());
                let x2 = mean(points, |x, _| x.ln() * x.ln());
                let [a, b] = least_squares(x, y, xy, x2);
                line(|[a, b], x| a * x.powf(b), [a.exp(), b])
            }
            Method::Exp => {
                let ux = mean(points, |x, _| x);
                let yl = mean(points, |_, y| y * y.ln());
                let xy = mean(points, |x, y| (x - ux) * y);
                let xyl = mean(points, |x, y| (x - ux) * y * y.ln());
                let x2y = mean(points, |x, y| (x - ux) * ((x - ux) * y));
                let [a, b] = least_squares(xy / middle, yl / middle, xyl / middle, x2y / middle);
                Model {
                    coefficients: vec![(a - b * ux).exp(), b],
                    predict: Box::new(move |x| (a + b * (x - ux)).exp()),
                    middle,
                }
            }
            Method::Quad | Method::Poly(2) => {
                let ux = mean(points, |x, _| x);
                let points = centered(points, [ux, middle]);
                let x2 = mean(&points, |x, _| x * x);
                let x3 = mean(&points, |x, _| x * x * x);
                let x4 = mean(&points, |x, _| x * x * (x * x));
                let xy = mean(&points, |x, y| x * y);
                let x2y = mean(&points, |x, y| x * x * y);
                let x2x2 = x4 - x2 * x2;
                let d = x2 * x2x2 - x3 * x3;
                let a = (x2y * x2 - xy * x3) / d;
                let b = (xy * x2x2 - x2y * x3) / d;
                let c = -a * x2;
                Model {
                    coefficients: vec![c - b * ux + a * ux * ux + middle, b - 2.0 * a * ux, a],
                    predict: Box::new(move |x| {
                        let x = x - ux;
                        a * x * x + b * x + c + middle
                    }),
                    middle,
                }
            }
            Method::Poly(_) => {
                let ux = mean(points, |x, _| x);
                let coefficients = polynomial(&centered(points, [ux, middle]), size);
                Model {
                    coefficients: uncenter(&coefficients, -ux, middle),
                    predict: Box::new(move |x| {
                        let x = x - ux;
                        let [a, b, c, rest @ ..] = coefficients.as_slice() else {
                            return f64::NAN;
                        };
                        let start = middle + a + b * x + c * x * x;
                        rest.iter()
                            .zip(3_u32..)
                            .fold(start, |y, (term, power)| y + term * x.powf(power.into()))
                    }),
                    middle,
                }
            }
        })
    }
}

/// The coefficients of a polynomial with `size` terms, by Gaussian elimination.
fn polynomial(points: &[[f64; 2]], size: usize) -> Vec<f64> {
    let power = |x: f64, exponent: usize| x.powf(exponent as f64);
    let sum = |of: &dyn Fn(f64, f64) -> f64| points.iter().fold(0.0, |sum, &[x, y]| sum + of(x, y));
    // Column by column, the right side last.
    let mut matrix: Vec<Vec<f64>> = (0..size)
        .map(|i| (0..size).map(|j| sum(&|x, _| power(x, i + j))).collect())
        .collect();
    matrix.push((0..size).map(|i| sum(&|x, y| power(x, i) * y)).collect());
    for i in 0..size {
        let mut largest = i;
        for j in i + 1..size {
            if matrix[i][j].abs() > matrix[i][largest].abs() {
                largest = j;
            }
        }
        for column in &mut matrix[i..] {
            column.swap(i, largest);
        }
        for j in i + 1..size {
            for k in (i..=size).rev() {
                matrix[k][j] -= matrix[k][i] * matrix[i][j] / matrix[i][i];
            }
        }
    }
    let mut coefficients = vec![0.0; size];
    for j in (0..size).rev() {
        let known = (j + 1..size).fold(0.0, |sum, k| sum + matrix[k][j] * coefficients[k]);
        coefficients[j] = (matrix[size][j] - known) / matrix[j][j];
    }
    coefficients
}

/// The coefficients of a polynomial moved by `x` and `y`.
fn uncenter(coefficients: &[f64], x: f64, y: f64) -> Vec<f64> {
    let mut moved = vec![0.0; coefficients.len()];
    for (i, &value) in coefficients.iter().enumerate().rev() {
        let mut binomial = 1.0;
        moved[i] += value;
        for j in 1..=i {
            binomial *= (i + 1 - j) as f64 / j as f64;
            moved[i - j] += value * x.powf(j as f64) * binomial;
        }
    }
    moved[0] += y;
    moved
}

/// `regression`: points of the curve that fits each group.
struct Regression {
    x: Field,
    y: Field,
    groups: Groups,
    method: Method,
    extent: Option<[f64; 2]>,
    /// The coefficients instead of points.
    params: bool,
}

pub(super) fn regression(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&[
        "regression",
        "on",
        "groupby",
        "method",
        "order",
        "extent",
        "params",
        "as",
    ])?;
    let order = definition.number("order")?.unwrap_or(3.0);
    if order < 0.0 || order.fract() != 0.0 {
        return definition.error("order", "must be a whole number that is not negative");
    }
    let method = match definition.text("method")? {
        None | Some("linear") => Method::Linear,
        Some("log") => Method::Log,
        Some("exp") => Method::Exp,
        Some("pow") => Method::Pow,
        Some("quad") => Method::Quad,
        Some("poly") => Method::Poly(order as usize),
        Some(other) => {
            let what = format!(
                "{:?} is not linear, log, exp, pow, quad or poly",
                bounded(other)
            );
            return definition.error("method", &what);
        }
    };
    // A logarithm has nothing to show from zero down.
    let extent = domain(definition)?.filter(|[min, _]| method != Method::Log || *min > 0.0);
    Ok(Box::new(Regression {
        x: definition.field("on")?,
        y: definition.field("regression")?,
        groups: Groups::parse(definition, "regression")?,
        method,
        extent,
        params: flag(definition, "params")?,
    }))
}

impl Operation for Regression {
    fn apply(&self, records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        let new = NewRecords::new();
        let mut result = Vec::new();
        let freedom = match self.method {
            Method::Poly(order) => order,
            Method::Quad => 2,
            _ => 1,
        };
        for rows in self.groups.of(&records, meter)? {
            // Too few records to fit are left out.
            if rows.len() <= freedom {
                continue;
            }
            let xs = self.x.column(&records, &rows, meter)?;
            let ys = self.y.column(&records, &rows, meter)?;
            let points = points(&xs, &ys, Some(self.method), meter)?;
            let model = self.method.fit(&points, meter)?;
            let dimensions = self.groups.dimensions(&records[rows[0]], meter)?;
            let work = 2 + model.coefficients.len();
            if self.params {
                let mut record = new.make(3, meter)?;
                if self.groups.given {
                    record.set(&"keys".into(), V::Array(Rc::new(dimensions)), false, meter)?;
                }
                meter.charge(points.len().saturating_mul(work))?;
                let (mut error, mut total) = (0.0, 0.0);
                for &[x, y] in &points {
                    error += (y - (model.predict)(x)).powi(2);
                    total += (y - model.middle).powi(2);
                }
                let share = if self.method == Method::Poly(0) {
                    0.0
                } else {
                    1.0 - error / total
                };
                meter.allocate(model.coefficients.len() * VALUE_BYTES)?;
                let coefficients = model.coefficients.into_iter().map(V::Num).collect();
                record.set(
                    &"coef".into(),
                    V::Array(Rc::new(coefficients)),
                    false,
                    meter,
                )?;
                record.set(&"rSquared".into(), V::Num(share), false, meter)?;
                result.push(record);
                continue;
            }
            let domain = match self.extent {
                Some(domain) => Some(domain),
                None => extent(xs.iter(), meter)?,
            };
            let Some(domain) = domain else {
                continue;
            };
            let curve = |x: f64| {
                meter.charge(work)?;
                Ok((model.predict)(x))
            };
            let line = if self.method == Method::Linear {
                vec![
                    [domain[0], curve(domain[0])?],
                    [domain[1], curve(domain[1])?],
                ]
            } else {
                sample_curve(&curve, domain, [25.0, 200.0], meter)?
            };
            for point in line {
                self.groups
                    .push(&mut result, &new, &dimensions, point.map(V::Num), meter)?;
            }
        }
        Ok(result)
    }
}

/// `loess`: a smoothed value for each `x` of a group, from lines through its neighbors.
struct Loess {
    x: Field,
    y: Field,
    groups: Groups,
    bandwidth: f64,
}

pub(super) fn loess(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["loess", "on", "groupby", "bandwidth", "as"])?;
    let bandwidth = definition.number("bandwidth")?.filter(|b| *b != 0.0);
    Ok(Box::new(Loess {
        x: definition.field("on")?,
        y: definition.field("loess")?,
        groups: Groups::parse(definition, "loess")?,
        bandwidth: bandwidth.unwrap_or(0.3),
    }))
}

/// The smoothed `y` of `points`, which are in the order of `x` and around zero.
fn smooth(points: &[[f64; 2]], neighbors: usize, meter: &Meter) -> Result<Vec<f64>, String> {
    let count = points.len();
    // Beyond the last point there is no number, like in JavaScript.
    let at = |index: usize| points.get(index).copied().unwrap_or([f64::NAN; 2]);
    let mut smoothed = vec![0.0; count];
    let mut residuals = vec![0.0; count];
    let mut robust = vec![1.0; count];
    for round in 0..3 {
        let (mut first, mut last) = (0, neighbors - 1);
        for (index, &[x, y]) in points.iter().enumerate() {
            let width = last - first + 1;
            meter.charge(width.saturating_mul(TERM_WORK))?;
            let edge = if x - at(first)[0] > at(last)[0] - x {
                first
            } else {
                last
            };
            // JavaScript's `|| 1` avoids dividing by zero and by NaN.
            let distance = at(edge)[0] - x;
            let distance = if distance == 0.0 || distance.is_nan() {
                1.0
            } else {
                distance
            };
            let scale = 1.0 / distance.abs();
            let [mut w, mut wx, mut wy, mut wxy, mut wx2] = [0.0; 5];
            for neighbor in first..=last {
                let [xk, yk] = at(neighbor);
                let far = (x - xk).abs() * scale;
                let cube = 1.0 - far * far * far;
                let weight = cube * cube * cube * robust.get(neighbor).copied().unwrap_or(f64::NAN);
                w += weight;
                wx += xk * weight;
                wy += yk * weight;
                wxy += yk * (xk * weight);
                wx2 += xk * (xk * weight);
            }
            let [a, b] = least_squares(wx / w, wy / w, wxy / w, wx2 / w);
            smoothed[index] = a + b * x;
            residuals[index] = (y - smoothed[index]).abs();
            // Move on while the next point is as near as the first.
            let next = at(index + 1)[0];
            while last + 1 < count
                && index + 1 > first
                && at(last + 1)[0] - next <= next - at(first)[0]
            {
                first += 1;
                last += 1;
            }
        }
        if round == 2 {
            break;
        }
        let levels = count.checked_ilog2().unwrap_or(0) as usize + 1;
        meter.charge(count.saturating_mul(levels))?;
        let mut sorted: Vec<f64> = residuals.iter().copied().filter(|r| !r.is_nan()).collect();
        sorted.sort_by(f64::total_cmp);
        let median = quantile_sorted(&sorted, 0.5).unwrap_or(f64::NAN);
        if median.abs() < 1e-12 {
            break;
        }
        for (weight, residual) in robust.iter_mut().zip(&residuals) {
            let share = residual / (6.0 * median);
            // Tiny but not zero, for lines that need them.
            *weight = if share >= 1.0 {
                1e-12
            } else {
                (1.0 - share * share).powi(2)
            };
        }
    }
    Ok(smoothed)
}

impl Operation for Loess {
    fn apply(&self, records: Vec<Record>, meter: &Meter) -> Result<Vec<Record>, String> {
        let new = NewRecords::new();
        let mut result = Vec::new();
        for rows in self.groups.of(&records, meter)? {
            let xs = self.x.column(&records, &rows, meter)?;
            let ys = self.y.column(&records, &rows, meter)?;
            let mut points = points(&xs, &ys, None, meter)?;
            let count = points.len();
            if count == 0 {
                continue;
            }
            let levels = count.ilog2() as usize + 1;
            meter.charge(count.saturating_mul(levels + 2))?;
            meter.allocate(count.saturating_mul(8 * size_of::<f64>()))?;
            points.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let center = [mean(&points, |x, _| x), mean(&points, |_, y| y)];
            let points = centered(&points, center);
            let neighbors = ((self.bandwidth * count as f64) as usize).max(2);
            let smoothed = smooth(&points, neighbors, meter)?;
            // Points with the same `x` become one with their mean.
            let mut line: Vec<([f64; 2], f64)> = Vec::with_capacity(count);
            for ([x, _], y) in points.into_iter().zip(smoothed) {
                let x = x + center[0];
                match line.last_mut() {
                    Some(([last, mean], count)) if *last == x => {
                        *count += 1.0;
                        *mean += (y - *mean) / *count;
                    }
                    _ => line.push(([x, y], 1.0)),
                }
            }
            let dimensions = self.groups.dimensions(&records[rows[0]], meter)?;
            for ([x, y], _) in line {
                let point = [V::Num(x), V::Num(y + center[1])];
                self.groups
                    .push(&mut result, &new, &dimensions, point, meter)?;
            }
        }
        Ok(result)
    }
}

/// `sample`: all records, when there are not more than asked for, or none.
struct Sample {
    size: f64,
}

pub(super) fn sample(definition: &Definition<'_>) -> Result<Box<dyn Operation>, String> {
    definition.allow(&["sample"])?;
    match definition.number("sample")? {
        Some(size) => Ok(Box::new(Sample { size })),
        None => definition.error("sample", "must be a number"),
    }
}

impl Operation for Sample {
    fn apply(&self, records: Vec<Record>, _: &Meter) -> Result<Vec<Record>, String> {
        if self.size <= 0.0 {
            return Ok(Vec::new());
        }
        if records.len() as f64 > self.size.ceil() {
            return Err(format!(
                "sample would pick {} of {} records at random, which is not supported: the same \
                 chart must always look the same",
                self.size.ceil(),
                records.len()
            ));
        }
        Ok(records)
    }
}
