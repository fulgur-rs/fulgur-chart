//! Vega-Lite `encoding.<channel>.sort` for discrete scales.
//!
//! Vega-Lite sorts a discrete domain ascending unless the channel says otherwise:
//! `"ascending"` / `"descending"`, `null` (data order), an explicit array, a sort by
//! another channel (`"-y"`, `{"encoding": "y"}`) or by an aggregated field
//! (`{"field", "op", "order"}`). The order is resolved per field name, so every
//! category list built from that field (axis, series, legend) agrees.

use super::{category_value, field_category};
use serde_json::{Map, Value};
use std::borrow::{Borrow, Cow};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

#[path = "vegalite_shared_sort.rs"]
pub(in crate::frontend) mod shared;

/// Whether categories can rank by the aggregate `op`.
pub(in crate::frontend) fn ranks_by(op: &str) -> bool {
    SortOp::parse(op).is_ok()
}

/// Aggregate used to rank categories in a sort by field or by encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortOp {
    Count,
    Valid,
    Distinct,
    Sum,
    Mean,
    Median,
    Min,
    Max,
}

impl SortOp {
    fn parse(name: &str) -> Result<Self, String> {
        Ok(match name {
            "count" => Self::Count,
            "valid" => Self::Valid,
            "distinct" => Self::Distinct,
            "sum" => Self::Sum,
            "mean" | "average" => Self::Mean,
            "median" => Self::Median,
            "min" => Self::Min,
            "max" => Self::Max,
            other => return Err(format!("sort op {other:?} is not supported")),
        })
    }

    /// Whether Vega can sort a union of several fields or tables by this aggregate.
    fn sorts_unions(self) -> bool {
        matches!(self, Self::Count | Self::Min | Self::Max)
    }

    /// Aggregate the values of one category. `None` when the category has no value
    /// to aggregate: Vega then ranks it below every other category.
    fn apply<'a>(self, stats: &mut CategoryStats<'a>) -> Option<SortKey<'a>> {
        let values = &mut stats.numbers;
        let number = match self {
            Self::Count => Some(stats.rows as f64),
            Self::Valid => Some(stats.valid as f64),
            Self::Distinct => Some(stats.distinct.len() as f64),
            // Vega compares nonnumeric values too: strings rank lexicographically.
            Self::Min | Self::Max if values.is_empty() => {
                let texts = stats.texts.iter();
                let text = if self == Self::Min {
                    texts.min()
                } else {
                    texts.max()
                };
                return text.map(|text| SortKey::Text(text));
            }
            _ if values.is_empty() => None,
            Self::Sum => Some(values.iter().sum()),
            Self::Mean => Some(finite_mean(values)),
            Self::Median => {
                values.sort_by(f64::total_cmp);
                let mid = values.len() / 2;
                Some(if values.len().is_multiple_of(2) {
                    midpoint(values[mid - 1], values[mid])
                } else {
                    values[mid]
                })
            }
            Self::Min => values.iter().copied().reduce(f64::min),
            Self::Max => values.iter().copied().reduce(f64::max),
        };
        number.map(SortKey::Number)
    }
}

/// Mean that stays finite when the sum of large finite values overflows.
fn finite_mean(values: &[f64]) -> f64 {
    let n = values.len() as f64;
    let sum = values.iter().sum::<f64>();
    if sum.is_finite() {
        sum / n
    } else {
        values.iter().map(|value| value / n).sum()
    }
}

/// Midpoint of two finite values without overflowing their sum.
fn midpoint(a: f64, b: f64) -> f64 {
    let sum = a + b;
    if sum.is_finite() {
        sum / 2.0
    } else {
        a / 2.0 + b / 2.0
    }
}

/// The values of one category's sort field.
#[derive(Debug, Default)]
struct CategoryStats<'a> {
    rows: usize,
    /// Values other than null, NaN and the empty string (Vega-Lite's `valid`).
    valid: usize,
    /// Numbers, and booleans as 0 or 1: Vega compares and adds them as numbers.
    numbers: Vec<f64>,
    texts: Vec<&'a str>,
    /// Each value once, with a letter for its type.
    distinct: HashSet<(char, Cow<'a, str>)>,
}

/// An aggregated sort key: numbers rank before strings.
#[derive(Clone, Debug, PartialEq)]
enum SortKey<'a> {
    Number(f64),
    Text(&'a str),
}

impl SortKey<'_> {
    fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            (Self::Number(_), Self::Text(_)) => Ordering::Less,
            (Self::Text(_), Self::Number(_)) => Ordering::Greater,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum CategorySort {
    Ascending,
    Descending,
    /// `sort: null`: data (first-seen) order.
    Unsorted,
    /// Listed labels first, in the given order; the rest follow in data order.
    Explicit(Vec<String>),
    /// The whole domain in its final order, ranked before aggregation dropped the raw
    /// records (see [`resolved_sort`]).
    Resolved(Vec<String>),
    /// Rank by an aggregate of `field` (`None` for `op: "count"` without a field).
    Measure {
        field: Option<String>,
        /// Whether the field holds dates, which Vega has as numbers.
        dates: bool,
        op: SortOp,
        descending: bool,
    },
}

/// Resolved sort of every discrete channel in one unit spec.
#[derive(Clone, Debug, Default)]
pub(in crate::frontend) struct CategoryOrders {
    /// Each channel's own sort: channels are independent scales, so two channels on the
    /// same field may order it differently.
    by_channel: HashMap<String, CategorySort>,
}

/// The `op` of a sort that [`resolved_sort`] wrote. No category can be mistaken for it,
/// since an op is not data.
const RESOLVED_OP: &str = "__fulgur_resolved";

/// A `sort` that lists a whole domain in its final order. Unlike an array, it also orders a
/// ranged channel's secondary labels by themselves instead of by their primary ones. The
/// labels are the JSON text of its `field`, so that the typed schema accepts it.
pub(super) fn resolved_sort(labels: Vec<String>) -> Value {
    serde_json::json!({"op": RESOLVED_OP, "field": Value::from(labels).to_string()})
}

/// Whether a sort can rank by the aggregate `name`.
pub(super) fn is_sort_op(name: &str) -> bool {
    SortOp::parse(name).is_ok()
}

const SORT_CHANNELS: [&str; 6] = ["x", "y", "color", "xOffset", "yOffset", "theta"];

impl CategoryOrders {
    /// Read `sort` from each position and color channel. `stacked` names the measure
    /// channel of a stacked bar or area: Vega-Lite then sums it when sorting by it.
    pub(in crate::frontend) fn from_encoding(
        encoding: &Map<String, Value>,
        stacked: Option<&str>,
    ) -> Result<Self, String> {
        let mut by_channel = HashMap::new();
        for channel in SORT_CHANNELS {
            let Some(binding) = encoding.get(channel).and_then(Value::as_object) else {
                continue;
            };
            if binding.get("field").and_then(Value::as_str).is_none() {
                continue;
            }
            let sort = match binding.get("sort") {
                None => continue,
                Some(sort) => parse_sort(sort, encoding, channel, stacked)?,
            };
            by_channel.insert((*channel).to_owned(), sort);
        }
        // A grouped bar without a color channel keys its series by the offset field, so
        // the series ("color") order is the offset channel's sort.
        let has_color = encoding
            .get("color")
            .and_then(Value::as_object)
            .is_some_and(|color| color.contains_key("field"));
        if !has_color
            && let Some(sort) = ["xOffset", "yOffset"]
                .iter()
                .find_map(|channel| by_channel.get(*channel).cloned())
        {
            by_channel.insert("color".to_owned(), sort);
        }
        Ok(Self { by_channel })
    }

    /// Distinct labels of `field` as encoded by `channel`, in that channel's own sort:
    /// channels are independent scales, so one without a sort uses the default
    /// ascending order even when another channel sorts the same field.
    pub(in crate::frontend) fn channel_categories<R: Borrow<Map<String, Value>>>(
        &self,
        channel: &str,
        records: &[R],
        field: Option<&str>,
    ) -> Vec<String> {
        let labels = super::distinct_categories(records, field);
        let Some(field) = field else {
            return labels;
        };
        order_labels(labels, records, &[field], self.channel_sort(channel))
    }

    /// Like [`Self::channel_categories`] for a ranged channel, whose domain holds the
    /// labels of both endpoint fields (`x` and `x2`). The sort is the primary field's:
    /// a secondary label ranks by the records it appears in. Vega-Lite cannot sort such a
    /// union by an aggregate other than `count`, `min` and `max`, even if both endpoints
    /// read one field, and sorts it ascending instead.
    pub(super) fn ranged_categories(
        &self,
        channel: &str,
        records: &[Map<String, Value>],
        field: &str,
        secondary: Option<&str>,
    ) -> Vec<String> {
        let Some(secondary) = secondary else {
            return self.channel_categories(channel, records, Some(field));
        };
        let sort = self.union_sort(channel);
        if secondary == field {
            let labels = super::distinct_categories(records, Some(field));
            return order_labels(labels, records, &[field], sort);
        }
        let labels = union_labels(records, field, secondary);
        order_labels(labels, records, &[field, secondary], sort)
    }

    /// The labels of a ranged channel whose mark is drawn from an aggregated table: a sort
    /// by a measure ranks the primary labels by `records` and the secondary ones by
    /// `secondary_rows`, the aggregated table.
    pub(super) fn union_categories<'a, R: Borrow<Map<String, Value>>>(
        &self,
        channel: &str,
        records: &[R],
        field: &str,
        secondary: &str,
        secondary_rows: impl Iterator<Item = &'a Map<String, Value>>,
    ) -> Vec<String> {
        let labels = union_labels(records, field, secondary);
        match self.union_sort(channel) {
            CategorySort::Measure {
                field: measure,
                dates,
                op,
                descending,
            } => {
                let primary = records
                    .iter()
                    .map(|record| LabeledRow::new(record.borrow(), field));
                let secondary = secondary_rows.map(|record| LabeledRow::new(record, secondary));
                rank_labels(
                    labels,
                    primary.chain(secondary),
                    measure.as_deref(),
                    *dates,
                    *op,
                    *descending,
                )
            }
            sort => order_labels(labels, records, &[field, secondary], sort),
        }
    }

    /// Order `labels` by the measure that `channel` sorts by, over `rows` paired with their
    /// labels, the categories of `field`. The labels keep their order if the channel does not sort by a measure.
    pub(super) fn rank_by_measure<'a>(
        &self,
        channel: &str,
        labels: Vec<String>,
        field: &'a str,
        rows: impl Iterator<Item = (&'a Map<String, Value>, Cow<'a, str>)>,
    ) -> Vec<String> {
        match self.channel_sort(channel) {
            CategorySort::Measure {
                field: measure,
                dates,
                op,
                descending,
            } => rank_labels(
                labels,
                rows.map(|(record, label)| LabeledRow {
                    record,
                    label,
                    field,
                }),
                measure.as_deref(),
                *dates,
                *op,
                *descending,
            ),
            _ => labels,
        }
    }

    /// The sort of a channel whose domain joins several fields or tables.
    fn union_sort(&self, channel: &str) -> &CategorySort {
        match self.channel_sort(channel) {
            CategorySort::Measure { op, .. } if !op.sorts_unions() => &CategorySort::Ascending,
            sort => sort,
        }
    }

    /// The field whose values rank the labels of `channel`, if its sort names one.
    pub(super) fn measure_field(&self, channel: &str) -> Option<&str> {
        match self.channel_sort(channel) {
            CategorySort::Measure { field, .. } => field.as_deref(),
            _ => None,
        }
    }

    /// Whether `channel` ranks its labels by a field's values instead of by the labels.
    pub(in crate::frontend) fn ranks_by_measure(&self, channel: &str) -> bool {
        matches!(self.channel_sort(channel), CategorySort::Measure { .. })
    }

    /// The orders of a boxplot of `measure`, which Vega-Lite draws as `layers` that share
    /// each scale. A sort by the measure's encoding holds only if one layer reads the scale,
    /// since each layer encodes a different field there. A sort by another encoding holds
    /// only if all of those layers have it. A sort by an aggregate other than `count`,
    /// `min` and `max` holds only if the layers read one table. Others fall back to
    /// ascending.
    pub(in crate::frontend) fn for_boxplot(
        encoding: &Map<String, Value>,
        measure: &str,
        layers: BoxplotLayers,
    ) -> Result<Self, String> {
        let mut orders = Self::from_encoding(encoding, None)?;
        for (channel, sort) in &mut orders.by_channel {
            let CategorySort::Measure { field, op, .. } = sort else {
                continue;
            };
            let by_encoding = match encoding
                .get(channel)
                .and_then(|binding| binding.get("sort"))
            {
                Some(Value::String(by)) => Some(by.strip_prefix('-').unwrap_or(by)),
                Some(Value::Object(sort)) => sort.get("encoding").and_then(Value::as_str),
                _ => None,
            };
            let holds = match by_encoding {
                None => op.sorts_unions() || !layers.read_several_tables(channel),
                Some("x" | "y") if field.as_deref() == Some(measure) => {
                    let prefix = layers.lone_measure_prefix(channel);
                    if let Some(prefix) = prefix {
                        *field = Some(format!("{prefix}{measure}"));
                    }
                    prefix.is_some()
                }
                Some(by) => layers.all_encode(by, channel),
            };
            if !holds {
                *sort = CategorySort::Ascending;
            }
        }
        Ok(orders)
    }

    fn channel_sort(&self, channel: &str) -> &CategorySort {
        self.by_channel
            .get(channel)
            .unwrap_or(&CategorySort::Ascending)
    }
}

/// The layers that Vega-Lite draws a boxplot with, without the hidden ones.
#[derive(Clone, Copy)]
pub(in crate::frontend) struct BoxplotLayers {
    pub(in crate::frontend) outliers: bool,
    /// The whiskers or their ticks. They have no color.
    pub(in crate::frontend) whiskers: bool,
    pub(in crate::frontend) boxes: bool,
    pub(in crate::frontend) medians: bool,
    /// Whether the whiskers span all the data: they then read the same table as the
    /// boxes, and there are no outliers.
    pub(in crate::frontend) min_max: bool,
}

impl BoxplotLayers {
    /// Whether the scales read the records beyond the whiskers.
    pub(in crate::frontend) fn read_outliers(self) -> bool {
        self.outliers && !self.min_max
    }

    /// Whether the scale of `channel` reads the table of whisker ends.
    pub(in crate::frontend) fn read_whiskers(self, channel: &str) -> bool {
        self.whiskers && !self.min_max && channel != "color"
    }

    /// Whether the scale of `channel` reads the table of group summaries. A scale that no
    /// layer reads still orders its labels by it.
    pub(in crate::frontend) fn read_summaries(self, channel: &str) -> bool {
        self.boxes || self.medians || !(self.read_outliers() || self.read_whiskers(channel))
    }

    /// Which tables the scale of `channel` reads: outliers, whisker ends and summaries.
    fn tables(self, channel: &str) -> [bool; 3] {
        [
            self.read_outliers(),
            self.read_whiskers(channel),
            self.read_summaries(channel),
        ]
    }

    fn read_several_tables(self, channel: &str) -> bool {
        self.tables(channel)
            .into_iter()
            .filter(|&read| read)
            .count()
            > 1
    }

    /// Whether every layer that reads the scale of `channel` encodes `by`: only the boxes
    /// and medians have a size, and the whiskers have no color.
    fn all_encode(self, by: &str, channel: &str) -> bool {
        let whiskers = self.whiskers && channel != "color";
        match by {
            "size" => !whiskers && !self.read_outliers(),
            "color" => !whiskers,
            _ => true,
        }
    }

    /// The prefix of the derived field that encodes the measure, if only one layer reads
    /// the scale of `channel`. The whiskers are several layers.
    fn lone_measure_prefix(self, channel: &str) -> Option<&'static str> {
        if self.whiskers && channel != "color" {
            return None;
        }
        match (self.read_outliers(), self.boxes, self.medians) {
            (true, false, false) => Some(""),
            (false, true, false) => Some("lower_box_"),
            (false, false, true) => Some("mid_box_"),
            _ => None,
        }
    }
}

/// Rearrange first-seen `labels` into `order` and return each old index's new index, for
/// data that already refers to its categories by position.
pub(in crate::frontend) fn reorder_labels(
    labels: &mut Vec<String>,
    order: &[String],
) -> Vec<usize> {
    let rank: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(index, label)| (label.as_str(), index))
        .collect();
    let mut by_rank: Vec<usize> = (0..labels.len()).collect();
    by_rank.sort_by_key(|&index| {
        rank.get(labels[index].as_str())
            .copied()
            .unwrap_or(usize::MAX)
    });
    let mut moved = vec![0; labels.len()];
    for (new, &old) in by_rank.iter().enumerate() {
        moved[old] = new;
    }
    *labels = by_rank
        .iter()
        .map(|&old| std::mem::take(&mut labels[old]))
        .collect();
    moved
}

/// Vega-Lite's `"descending"` on a continuous channel reverses its scale, see
/// `PositionScales`. No other `sort` means anything there.
pub(in crate::frontend) fn check_measure_sort(
    encoding: &Map<String, Value>,
    channel: &str,
) -> Result<(), String> {
    let sort = encoding
        .get(channel)
        .and_then(|binding| binding.get("sort"));
    if sort.and_then(Value::as_str) == Some("descending") {
        return Ok(());
    }
    check_continuous_sort(encoding, channel)
}

/// The same for a composite mark, whose parts do not get the `sort`: accept only the values
/// that keep the default direction.
pub(in crate::frontend) fn check_continuous_sort(
    encoding: &Map<String, Value>,
    channel: &str,
) -> Result<(), String> {
    match encoding
        .get(channel)
        .and_then(Value::as_object)
        .and_then(|binding| binding.get("sort"))
    {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(sort)) if sort == "ascending" => Ok(()),
        Some(_) => Err(format!(
            "encoding.{channel}.sort is only supported on nominal and ordinal channels"
        )),
    }
}

/// Whether two channels' `sort` specs give the same order (an absent sort is
/// ascending), comparing parsed sorts so equivalent spellings such as `"-y"` and
/// `{"encoding": "y", "order": "descending"}` match. `stacked` is the same measure channel
/// that the renderer passes to [`CategoryOrders::from_encoding`].
pub(super) fn same_sort(
    encoding: &Map<String, Value>,
    a: &str,
    b: &str,
    stacked: Option<&str>,
) -> Result<bool, String> {
    let parsed = |channel: &str| match encoding
        .get(channel)
        .and_then(Value::as_object)
        .and_then(|binding| binding.get("sort"))
    {
        None => Ok(CategorySort::Ascending),
        Some(sort) => parse_sort(sort, encoding, channel, stacked),
    };
    Ok(parsed(a)? == parsed(b)?)
}

fn parse_sort(
    sort: &Value,
    encoding: &Map<String, Value>,
    channel: &str,
    stacked: Option<&str>,
) -> Result<CategorySort, String> {
    let at = format!("encoding.{channel}.sort");
    match sort {
        Value::Null => Ok(CategorySort::Unsorted),
        Value::String(text) => match text.as_str() {
            "ascending" => Ok(CategorySort::Ascending),
            "descending" => Ok(CategorySort::Descending),
            other => {
                let (by, descending) = match other.strip_prefix('-') {
                    Some(by) => (by, true),
                    None => (other, false),
                };
                sort_by_encoding(encoding, channel, by, descending, stacked, &at)
            }
        },
        Value::Array(values) => {
            let mut labels = Vec::with_capacity(values.len());
            for value in values {
                if !matches!(value, Value::String(_) | Value::Number(_) | Value::Bool(_)) {
                    return Err(format!(
                        "{at} array entries must be strings, numbers or booleans"
                    ));
                }
                labels.push(category_value(value));
            }
            Ok(CategorySort::Explicit(labels))
        }
        Value::Object(object) => {
            let descending = match object.get("order") {
                // Vega ranks by the value even if the order is null.
                None | Some(Value::Null) => false,
                Some(Value::String(order)) if order == "ascending" => false,
                Some(Value::String(order)) if order == "descending" => true,
                Some(_) => {
                    return Err(format!(
                        "{at}.order must be \"ascending\", \"descending\" or null"
                    ));
                }
            };
            if let Some(by) = object.get("encoding") {
                super::check_object(object, &["encoding", "order"], &at)?;
                let by = by
                    .as_str()
                    .ok_or_else(|| format!("{at}.encoding must be a channel name"))?;
                return sort_by_encoding(encoding, channel, by, descending, stacked, &at);
            }
            super::check_object(object, &["field", "op", "order"], &at)?;
            let field = match object.get("field") {
                None => None,
                Some(Value::String(field)) => Some(field.clone()),
                Some(_) => return Err(format!("{at}.field must be a string")),
            };
            if object.get("op").and_then(Value::as_str) == Some(RESOLVED_OP) {
                return serde_json::from_str(field.as_deref().unwrap_or_default())
                    .map(CategorySort::Resolved)
                    .map_err(|_| format!("{at}.op is not supported"));
            }
            let op = match object.get("op") {
                None => default_op(field.as_deref(), encoding, channel, stacked),
                Some(Value::String(op)) => SortOp::parse(op).map_err(|e| format!("{at}: {e}"))?,
                Some(_) => return Err(format!("{at}.op must be a string")),
            };
            if field.is_none() && op != SortOp::Count {
                // Without a field, Vega has no value to rank by and keeps the data order.
                return Ok(CategorySort::Unsorted);
            }
            Ok(CategorySort::Measure {
                dates: object.contains_key(DATES_KEY)
                    || field
                        .as_deref()
                        .is_some_and(|field| holds_dates(encoding, field)),
                // `count` counts rows whatever the field, so drop it: two count sorts
                // then compare equal.
                field: if op == SortOp::Count { None } else { field },
                op,
                descending,
            })
        }
        _ => Err(format!(
            "{at} must be a string, an array, an object or null"
        )),
    }
}

/// Marks a sort that reads its field as dates, as Vega does where a channel is temporal.
pub(super) const DATES_KEY: &str = "\u{0}dates";

/// What a channel reads: a field of the data and what the channel makes of it. Vega-Lite sorts
/// by the former, and names its columns by both.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Column<'a> {
    pub(super) field: &'a str,
    made: Cow<'a, str>,
}

impl<'a> Column<'a> {
    /// The column of a channel definition with a field.
    pub(super) fn of(channel: &'a Value) -> Option<Self> {
        let name = channel.get("field")?.as_str()?;
        let (field, made) = if let Some(field) = super::color_bins::source(name) {
            (field, "color bin".into())
        } else if let Some((field, unit)) = super::color_dates::source(name) {
            (field, unit.unwrap_or_default().into())
        } else if let Some((field, unit)) = super::timeunit::source(channel) {
            (field, unit.into())
        } else if let Some(field) = super::bin::source(channel) {
            (field, "bin".into())
        } else if is_binned(channel) {
            (name, "bin".into())
        } else {
            (name, "".into())
        };
        Some(Self { field, made })
    }
}

/// Whether a channel divides its field into bins.
pub(super) fn is_binned(channel: &Value) -> bool {
    matches!(
        channel.get("bin"),
        Some(Value::Bool(true) | Value::Object(_))
    )
}

/// Whether a channel reads its field as dates.
pub(super) fn is_date(channel: &Value) -> bool {
    channel.get("type").and_then(Value::as_str) == Some("temporal")
        || super::timeunit::source(channel).is_some()
        || channel
            .get("field")
            .and_then(Value::as_str)
            .is_some_and(|name| super::color_dates::source(name).is_some())
}

/// Whether any channel reads `field` as dates, which Vega then parses for all.
fn holds_dates(encoding: &Map<String, Value>, field: &str) -> bool {
    encoding
        .values()
        .flat_map(|channel| match channel {
            Value::Array(channels) => channels.as_slice(),
            channel => std::slice::from_ref(channel),
        })
        .any(|channel| {
            is_date(channel) && Column::of(channel).is_some_and(|column| column.field == field)
        })
}

/// `encoding` with the sorts by a channel of bins or time units as those by their source.
/// Aggregated records have only the former. `None` without such a sort.
pub(super) fn sorts_by_source_field(encoding: &Map<String, Value>) -> Option<Map<String, Value>> {
    let sorts = sorts_by_channel(encoding, |by| {
        Column::of(encoding.get(by)?)
            .filter(|column| !column.made.is_empty())
            .map(|column| column.field)
    });
    if sorts.is_empty() {
        return None;
    }
    let mut encoding = encoding.clone();
    set_sorts(&mut encoding, sorts);
    Some(encoding)
}

/// Turn the sorts by `channel`, which holds `field` until now, into those by this field.
pub(super) fn keep_sorts_by(encoding: &mut Map<String, Value>, channel: &str, field: &str) {
    let column = encoding.get(channel).and_then(Column::of);
    let field = column.map_or(field, |column| column.field).to_owned();
    let sorts = sorts_by_channel(encoding, |by| (by == channel).then_some(field.as_str()));
    set_sorts(encoding, sorts);
    if !encoding.get(channel).is_some_and(is_date) {
        return;
    }
    for channel in encoding.values_mut() {
        if let Some(Value::Object(sort)) = channel.get_mut("sort")
            && sort.get("field").and_then(Value::as_str) == Some(&field)
        {
            sort.insert(DATES_KEY.to_owned(), Value::from(true));
        }
    }
}

/// The sorts by the encoding of another channel as sorts by the field that `field_of` names
/// for it, each with the channel that it sorts.
fn sorts_by_channel<'a>(
    encoding: &Map<String, Value>,
    field_of: impl Fn(&str) -> Option<&'a str>,
) -> Vec<(String, Value)> {
    let sort_of = |channel: &Value| {
        let (by, order) = match channel.get("sort")? {
            Value::String(sort) => match sort.strip_prefix('-') {
                Some(by) => (by, Value::from("descending")),
                None => (sort.as_str(), Value::from("ascending")),
            },
            Value::Object(sort) => {
                let by = sort.get("encoding")?.as_str()?;
                (by, sort.get("order").cloned().unwrap_or_default())
            }
            _ => return None,
        };
        let field = field_of(by)?;
        let mut sort = serde_json::json!({"field": field, "order": order});
        if holds_dates(encoding, field) {
            sort[DATES_KEY] = Value::from(true);
        }
        Some(sort)
    };
    encoding
        .iter()
        .filter_map(|(name, channel)| Some((name.clone(), sort_of(channel)?)))
        .collect()
}

fn set_sorts(encoding: &mut Map<String, Value>, sorts: Vec<(String, Value)>) {
    for (name, sort) in sorts {
        if let Some(channel) = encoding.get_mut(&name).and_then(Value::as_object_mut) {
            channel.insert("sort".to_owned(), sort);
        }
    }
}

fn sort_by_encoding(
    encoding: &Map<String, Value>,
    channel: &str,
    by: &str,
    descending: bool,
    stacked: Option<&str>,
    at: &str,
) -> Result<CategorySort, String> {
    if !matches!(
        by,
        "x" | "y"
            | "color"
            | "fill"
            | "stroke"
            | "size"
            | "opacity"
            | "shape"
            | "text"
            | "theta"
            | "radius"
    ) {
        return Err(format!("{at} {by:?} is not a sort order or channel"));
    }
    let field = encoding
        .get(by)
        .and_then(Column::of)
        .ok_or_else(|| format!("{at} sorts by encoding.{by}, which has no field"))?
        .field;
    Ok(CategorySort::Measure {
        dates: holds_dates(encoding, field),
        field: Some(field.to_owned()),
        op: default_op(Some(field), encoding, channel, stacked),
        descending,
    })
}

/// The name of [`default_op`].
pub(super) fn default_op_name(
    field: &str,
    encoding: &Map<String, Value>,
    sorted: &str,
    stacked: Option<&str>,
) -> &'static str {
    match default_op(Some(field), encoding, sorted, stacked) {
        SortOp::Sum => "sum",
        _ => "min",
    }
}

/// Vega-Lite's default sort op: `sum` on a stacked mark, unless `field` is one that the
/// stacks are split or grouped by, otherwise `min`. `stacked` is the stacked measure
/// channel, if any; `sorted` is the channel whose categories are being sorted, which is
/// discrete and so never the measure.
fn default_op(
    field: Option<&str>,
    encoding: &Map<String, Value>,
    sorted: &str,
    stacked: Option<&str>,
) -> SortOp {
    let (Some(field), Some(stacked)) = (field, stacked.filter(|channel| *channel != sorted)) else {
        return SortOp::Min;
    };
    let places = |column: &Column| column.field == field && column.made.is_empty();
    let splits_stacks = super::stack_places(encoding, stacked)
        .iter()
        .flatten()
        .any(places)
        || super::stack_by(encoding, stacked)
            .filter_map(Column::of)
            .any(|column| column.field == field);
    if splits_stacks {
        SortOp::Min
    } else {
        SortOp::Sum
    }
}

/// Order the distinct `labels` of `fields`: one field, or a ranged channel's primary and
/// secondary fields, where the sort is keyed by the primary one.
fn order_labels<R: Borrow<Map<String, Value>>>(
    labels: Vec<String>,
    records: &[R],
    fields: &[&str],
    sort: &CategorySort,
) -> Vec<String> {
    match sort {
        CategorySort::Unsorted => labels,
        CategorySort::Ascending => natural_sort(labels, records, fields),
        CategorySort::Descending if fields.len() == 1 => {
            // Reversed twice, so that equal labels (`null` and `undefined`) keep their data
            // order.
            let mut labels = labels;
            labels.reverse();
            let mut labels = natural_sort(labels, records, fields);
            labels.reverse();
            labels
        }
        CategorySort::Descending => {
            // Vega ranks each label by the smallest primary value of its records.
            let primary = super::distinct_categories(records, Some(fields[0]));
            let primary = natural_sort(primary, records, &fields[..1]);
            let rank = primary_rank(records, fields, &index_labels(&primary));
            let mut labels = labels;
            labels.sort_by_key(|label| std::cmp::Reverse(rank.get(label).copied()));
            labels
        }
        CategorySort::Explicit(order) if fields.len() > 1 => {
            let rank = primary_rank(records, fields, &index_labels(order));
            let mut labels = labels;
            labels.sort_by_key(|label| rank.get(label).copied().unwrap_or(usize::MAX));
            labels
        }
        CategorySort::Explicit(order) | CategorySort::Resolved(order) => {
            let rank = index_labels(order);
            let mut labels = labels;
            // Stable: unlisted labels keep their data order after the listed ones.
            labels.sort_by_key(|label| rank.get(label.as_str()).copied().unwrap_or(usize::MAX));
            labels
        }
        CategorySort::Measure {
            field: measure,
            dates,
            op,
            descending,
        } => {
            let rows = fields.iter().flat_map(|field| {
                records
                    .iter()
                    .map(|record| LabeledRow::new(record.borrow(), field))
            });
            rank_labels(labels, rows, measure.as_deref(), *dates, *op, *descending)
        }
    }
}

/// The labels of `field`, then those of only `secondary`, in data order.
fn union_labels<R: Borrow<Map<String, Value>>>(
    records: &[R],
    field: &str,
    secondary: &str,
) -> Vec<String> {
    let mut labels = super::distinct_categories(records, Some(field));
    let mut seen: HashSet<String> = labels.iter().cloned().collect();
    labels.extend(
        super::distinct_categories(records, Some(secondary))
            .into_iter()
            .filter(|label| seen.insert(label.clone())),
    );
    labels
}

/// A record with its category, read from `field`.
struct LabeledRow<'a> {
    record: &'a Map<String, Value>,
    label: Cow<'a, str>,
    field: &'a str,
}

impl<'a> LabeledRow<'a> {
    fn new(record: &'a Map<String, Value>, field: &'a str) -> Self {
        Self {
            record,
            label: field_category(record, Some(field)).into(),
            field,
        }
    }
}

/// The order of `count` groups of records by the aggregate `op` of a field. `group_of` is the
/// group of each record. Groups of the same rank stay in place.
pub(in crate::frontend) fn rank_groups(
    records: &[&Map<String, Value>],
    group_of: &[usize],
    count: usize,
    measure: Option<&str>,
    op: &str,
    descending: bool,
) -> Result<Vec<usize>, String> {
    let op = SortOp::parse(op)?;
    let rows = records
        .iter()
        .zip(group_of)
        .map(|(record, group)| LabeledRow {
            record,
            label: group.to_string().into(),
            field: "",
        });
    let labels = (0..count).map(|group| group.to_string()).collect();
    let ranked = rank_labels(labels, rows, measure, false, op, descending);
    Ok(ranked
        .iter()
        .filter_map(|group| group.parse().ok())
        .collect())
}

/// Order `labels` by the aggregate of `measure` over the `rows` that each one labels.
fn rank_labels<'a>(
    labels: Vec<String>,
    rows: impl Iterator<Item = LabeledRow<'a>>,
    measure: Option<&str>,
    dates: bool,
    op: SortOp,
    descending: bool,
) -> Vec<String> {
    let label_of: Vec<_> = rows.collect();
    let mut rows: HashMap<&str, CategoryStats> = HashMap::new();
    for LabeledRow {
        record,
        label,
        field,
    } in &label_of
    {
        let stats = rows.entry(label.as_ref()).or_default();
        stats.rows += 1;
        let Some(measure) = measure else {
            continue;
        };
        let value = match record.get(measure) {
            // A category sorted by itself: its label stands for a missing value.
            Some(Value::String(text))
                if *field == measure && super::missing::is_missing_label(text) =>
            {
                &Value::Null
            }
            value => value.unwrap_or(&Value::Null),
        };
        // `distinct` counts null / missing as one more value, like the encoding
        // aggregate does; every other op skips them.
        // Keyed by type too, so `1` and `"1"` (or `true` and `"true"`) differ.
        if op == SortOp::Distinct {
            stats.distinct.insert(match value {
                Value::Null => ('0', "".into()),
                // Canonical bits, so `1` and `1.0` count as one value.
                Value::Number(number) => match number.as_f64() {
                    Some(number) => ('n', super::canonical_number_bits(number).to_string().into()),
                    None => ('n', number.to_string().into()),
                },
                Value::Bool(flag) => ('b', flag.to_string().into()),
                Value::String(text) => ('s', text.into()),
                value => ('j', value.to_string().into()),
            });
        }
        match value {
            Value::Null => continue,
            Value::Number(number) => {
                // NaN / non-finite numbers are not valid values.
                let Some(number) = number.as_f64().filter(|number| number.is_finite()) else {
                    continue;
                };
                stats.numbers.push(number);
            }
            Value::Bool(flag) => stats.numbers.push(f64::from(u8::from(*flag))),
            Value::String(text) if text.is_empty() => continue,
            Value::String(_) if dates => {
                if let Ok(millis) = crate::temporal::vega_millis(measure, value) {
                    stats.numbers.push(millis as f64);
                }
            }
            Value::String(text) => stats.texts.push(text),
            _ => {}
        }
        stats.valid += 1;
    }
    let mut keys: HashMap<&str, Option<SortKey>> = HashMap::new();
    for (label, stats) in &mut rows {
        keys.insert(*label, op.apply(stats));
    }
    let mut labels = labels;
    labels.sort_by(|a, b| {
        let (a, b) = (
            keys.get(a.as_str()).and_then(Option::as_ref),
            keys.get(b.as_str()).and_then(Option::as_ref),
        );
        match (a, b) {
            (Some(a), Some(b)) if descending => b.compare(a),
            (Some(a), Some(b)) => a.compare(b),
            // Vega ranks a category without a value below all others.
            (Some(_), None) if descending => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (None, Some(_)) if descending => Ordering::Greater,
            (None, Some(_)) => Ordering::Less,
            (None, None) => Ordering::Equal,
        }
    });
    labels
}

/// The first index of each label in `order`.
fn index_labels(order: &[String]) -> HashMap<&str, usize> {
    order
        .iter()
        .enumerate()
        .rev()
        .map(|(index, label)| (label.as_str(), index))
        .collect()
}

/// For each label of any of `fields`, the smallest rank of the primary field's label
/// among the records it appears in.
fn primary_rank<R: Borrow<Map<String, Value>>>(
    records: &[R],
    fields: &[&str],
    order: &HashMap<&str, usize>,
) -> HashMap<String, usize> {
    let mut ranks: HashMap<String, usize> = HashMap::new();
    for record in records.iter().map(Borrow::borrow) {
        let primary = field_category(record, Some(fields[0]));
        let Some(&rank) = order.get(primary.as_str()) else {
            continue;
        };
        for field in fields {
            ranks
                .entry(field_category(record, Some(field)))
                .and_modify(|best| *best = rank.min(*best))
                .or_insert(rank);
        }
    }
    ranks
}

/// Ascending in the fields' natural order: numbers numerically, booleans false first,
/// and everything else by label. A mixed domain keeps each kind's own order, with numbers
/// first, then booleans, then the remaining labels. Missing values come before them all.
fn natural_sort<R: Borrow<Map<String, Value>>>(
    mut labels: Vec<String>,
    records: &[R],
    fields: &[&str],
) -> Vec<String> {
    let mut first_value: HashMap<String, &Value> = HashMap::new();
    for field in fields {
        for value in records
            .iter()
            .filter_map(|record| record.borrow().get(*field))
        {
            first_value.entry(category_value(value)).or_insert(value);
        }
    }
    let rank = |label: &String| match first_value.get(label) {
        Some(Value::Number(_)) => 1,
        Some(Value::Bool(_)) => 2,
        _ if super::missing::is_missing_label(label) => 0,
        _ => 3,
    };
    labels.sort_by(|a, b| {
        let by_value = match (first_value.get(a), first_value.get(b)) {
            (Some(Value::Number(a)), Some(Value::Number(b))) => compare_numbers(a, b),
            (Some(Value::Bool(a)), Some(Value::Bool(b))) => a.cmp(b),
            _ => Ordering::Equal,
        };
        rank(a)
            .cmp(&rank(b))
            .then(by_value)
            .then_with(|| match rank(a) {
                // Vega finds `null` and `undefined` equal, which keeps the data order.
                0 => Ordering::Equal,
                _ => a.cmp(b),
            })
    });
    labels
}

/// Numeric order of two JSON numbers, exact for integers beyond `f64` precision.
///
/// A float with an integral value is compared as that integer, so mixing integers and
/// floats stays a total order: integers and integral floats compare exactly, and a
/// fractional float is below 2^53 in magnitude, where every integer is exact in `f64`.
fn compare_numbers(a: &serde_json::Number, b: &serde_json::Number) -> Ordering {
    enum Key {
        Integer(i128),
        Float(f64),
    }
    let key = |number: &serde_json::Number| {
        if let Some(value) = number.as_i64() {
            return Key::Integer(i128::from(value));
        }
        if let Some(value) = number.as_u64() {
            return Key::Integer(i128::from(value));
        }
        let value = number.as_f64().unwrap_or(f64::NAN);
        // 2^126 keeps the cast exact and in range; larger floats never meet a JSON integer.
        if value.is_finite() && value.fract() == 0.0 && value.abs() < 2f64.powi(126) {
            Key::Integer(value as i128)
        } else {
            Key::Float(value)
        }
    };
    match (key(a), key(b)) {
        (Key::Integer(a), Key::Integer(b)) => a.cmp(&b),
        (Key::Integer(a), Key::Float(b)) => (a as f64).total_cmp(&b),
        (Key::Float(a), Key::Integer(b)) => a.total_cmp(&(b as f64)),
        (Key::Float(a), Key::Float(b)) => a.total_cmp(&b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn records(values: Value) -> Vec<Map<String, Value>> {
        values
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_object().unwrap().clone())
            .collect()
    }

    fn order(encoding: Value, stacked: Option<&str>, data: Value, field: &str) -> Vec<String> {
        let encoding = encoding.as_object().unwrap();
        let channel = SORT_CHANNELS
            .into_iter()
            .find(|channel| {
                encoding.get(*channel).and_then(|c| c.get("field")) == Some(&json!(field))
            })
            .unwrap_or("x");
        CategoryOrders::from_encoding(encoding, stacked)
            .unwrap()
            .channel_categories(channel, &records(data), Some(field))
    }

    #[test]
    fn default_and_named_orders() {
        let data = json!([{"c":"b","v":1},{"c":"c","v":3},{"c":"a","v":2}]);
        assert_eq!(
            order(json!({"x":{"field":"c"}}), None, data.clone(), "c"),
            ["a", "b", "c"]
        );
        assert_eq!(
            order(
                json!({"x":{"field":"c","sort":"descending"}}),
                None,
                data.clone(),
                "c"
            ),
            ["c", "b", "a"]
        );
        assert_eq!(
            order(
                json!({"x":{"field":"c","sort":null}}),
                None,
                data.clone(),
                "c"
            ),
            ["b", "c", "a"]
        );
        assert_eq!(
            order(
                json!({"x":{"field":"c","sort":["c"]}}),
                None,
                data.clone(),
                "c"
            ),
            ["c", "b", "a"]
        );
        assert_eq!(
            order(
                json!({"x":{"field":"c","sort":"-y"},"y":{"field":"v","type":"quantitative"}}),
                None,
                data.clone(),
                "c"
            ),
            ["c", "a", "b"]
        );
        assert_eq!(
            order(
                json!({"x":{"field":"c","sort":{"field":"v","op":"max","order":"descending"}}}),
                None,
                data,
                "c"
            ),
            ["c", "a", "b"]
        );
    }

    #[test]
    fn numbers_sort_numerically_and_stacked_measures_sum() {
        let data = json!([{"n":10},{"n":9},{"n":100}]);
        assert_eq!(
            order(json!({"x":{"field":"n"}}), None, data, "n"),
            ["9", "10", "100"]
        );
        let data = json!([
            {"c":"a","v":5},{"c":"a","v":5},{"c":"b","v":8}
        ]);
        let encoding =
            json!({"x":{"field":"c","sort":"y"},"y":{"field":"v","type":"quantitative"}});
        // min: a=5 < b=8; sum: b=8 < a=10.
        assert_eq!(order(encoding.clone(), None, data.clone(), "c"), ["a", "b"]);
        assert_eq!(order(encoding, Some("y"), data, "c"), ["b", "a"]);
    }

    #[test]
    fn rejects_unknown_sort_values() {
        for sort in [
            json!("sideways"),
            json!({"op":"mode","field":"v"}),
            json!(3),
            json!([{}]),
        ] {
            let encoding = json!({"x":{"field":"c","sort":sort}});
            assert!(CategoryOrders::from_encoding(encoding.as_object().unwrap(), None).is_err());
        }
    }
}
