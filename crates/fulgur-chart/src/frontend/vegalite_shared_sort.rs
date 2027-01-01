//! Order of a discrete scale shared by several views of a composition.
//!
//! Vega-Lite unions the domains of every view that shares the scale and sorts the union
//! once. Views that agree on `sort` keep it; views that disagree get the default ascending
//! order. Over several domains only the `count`, `min` and `max` ops survive the union.

use super::{
    BoxplotLayers, CategoryOrders, CategorySort, SortOp, field_category, holds_dates, index_labels,
    natural_sort, order_labels, parse_sort,
};
use crate::frontend::vegalite::fields::{hash_data, is_constant, is_same_data};
use crate::frontend::vegalite::missing::is_missing_label;
use crate::frontend::vegalite::{distinct_categories, is_aggregate, stack_by_fields};
use crate::frontend::vegalite_boxplot::DEFAULT_EXTENT;
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hasher};
use std::rc::Rc;

/// One view's contribution to a shared discrete scale.
pub(in crate::frontend) struct SharedDomain<'a> {
    /// The unit spec before its encoding aggregates replaced the records. `records` are its
    /// data, or the summaries an error mark or boxplot draws.
    pub(in crate::frontend) unit: &'a Map<String, Value>,
    /// The data of `unit`, which may only have a placeholder.
    pub(in crate::frontend) data: Option<&'a Value>,
    pub(in crate::frontend) mark: &'a str,
    pub(in crate::frontend) records: Vec<Cow<'a, Map<String, Value>>>,
    /// The rows the view draws, when they are not the records: those of its aggregates
    /// or the ones that miss no value.
    pub(in crate::frontend) drawn_records: Option<Vec<Cow<'a, Map<String, Value>>>>,
    pub(in crate::frontend) channel: &'a str,
    pub(in crate::frontend) field: &'a str,
    /// The `x2` / `y2` field of a ranged mark, whose labels join the domain.
    pub(in crate::frontend) secondary: Option<&'a str>,
    /// The channel of the measure, when the mark stacks it or summarizes it.
    pub(in crate::frontend) measure: Option<&'a str>,
    /// The visible layers of a boxplot.
    pub(in crate::frontend) layers: Option<BoxplotLayers>,
    /// The channels with a continuous scale.
    pub(in crate::frontend) continuous: Vec<&'a str>,
    /// The channels whose listed sort only spells out the dates of a time unit.
    pub(in crate::frontend) dated_channels: Vec<&'a str>,
    /// Whether any channel has a time unit.
    pub(in crate::frontend) has_time_unit: bool,
    /// The dates behind the labels of a time-unit field.
    pub(in crate::frontend) chronology: Option<&'a HashMap<String, i64>>,
    /// `Some(descending)` when a time-unit field sorts by its dates. The unit then lists its
    /// own labels as an explicit sort.
    pub(in crate::frontend) dated: Option<bool>,
    /// The order the view uses on its own, when its parser sorts this channel.
    pub(in crate::frontend) own_order: Option<&'a [String]>,
    /// The same for an aggregated view, whose own order ranks the aggregated rows.
    pub(in crate::frontend) aggregated_order: Option<&'a [String]>,
}

/// A view's sort as the union compares it.
#[derive(Clone, Debug, PartialEq)]
enum UnionSort {
    /// The default: by the labels themselves.
    Ascending,
    /// By the listed order. The rank is stored in a column named after the view's field.
    Explicit(String),
    Measure {
        field: Option<String>,
        dates: bool,
        op: SortOp,
        descending: bool,
    },
    /// By the measure of a boxplot whose layers each encode another field for it. The
    /// layers' sorts conflict, so without another view's sort the order is ascending.
    BoxplotLayers,
    /// By an aggregate that `SortOp` lacks. A union of several domains drops it anyway.
    Unsupported(String),
}

impl UnionSort {
    /// Whether the sort uses Vega-Lite's default `min` op.
    fn is_min(&self) -> bool {
        matches!(
            self,
            Self::Explicit(_)
                | Self::BoxplotLayers
                | Self::Measure {
                    op: SortOp::Min,
                    ..
                }
        )
    }

    /// The sort as it applies to a union of several domains.
    fn across_domains(self) -> Self {
        match self {
            Self::Measure {
                op: SortOp::Count | SortOp::Min | SortOp::Max,
                ..
            }
            | Self::Ascending
            | Self::Explicit(_) => self,
            Self::Measure { .. } | Self::BoxplotLayers | Self::Unsupported(_) => Self::Ascending,
        }
    }
}

/// The table that a view's scale reads. Vega-Lite derives it from the view's data and gives
/// views that derive the same table one copy.
#[derive(Clone, PartialEq)]
struct Table<'a> {
    /// Which of the distinct data the view has.
    data: usize,
    /// Whether the dates of time units are added to the records.
    time_units: bool,
    /// The field and labels of each listed sort, which add a rank column to the records.
    listed: BTreeMap<&'a str, (Option<&'a Value>, &'a Value)>,
    summary: Option<Summary<'a>>,
    drawn: Drawn<'a>,
}

/// How an error mark or boxplot summarizes its records.
#[derive(Clone, PartialEq)]
struct Summary<'a> {
    boxplot: bool,
    /// The tables a boxplot reads for the scale.
    tables: Option<[bool; 3]>,
    /// The fields of the measure and its range, by channel.
    measures: BTreeMap<&'a str, Option<&'a Value>>,
    groups: BTreeSet<&'a str>,
    /// The whisker extent of a boxplot whose scale reads its whiskers or outliers. The table
    /// of the boxes does not depend on it. `None` for `"min-max"`.
    extent: Option<f64>,
    /// Whether an error mark spans a deviation around its center. Vega-Lite names both the
    /// same for every such extent, and keeps the quantiles of the others in one table too.
    deviation: bool,
}

/// What a mark does to its table before it draws the rows. Nothing for a scale that ranks
/// by the records, which reads the table before these steps.
#[derive(Clone, Default, PartialEq)]
struct Drawn<'a> {
    /// The fields that an encoding aggregate groups by.
    groups: Option<BTreeSet<&'a str>>,
    stack: Option<Stack<'a>>,
    /// The fields whose invalid values are dropped, with their aggregate and the definition
    /// that Vega-Lite names the filter by. Lines and areas break there instead.
    valid: BTreeMap<(Option<&'a str>, Option<&'a str>), &'a Value>,
}

#[derive(Clone, PartialEq)]
struct Stack<'a> {
    /// Whether missing rows are filled in, as an area does.
    impute: bool,
    measure: (Option<&'a Value>, Option<&'a Value>),
    dimensions: Vec<&'a Value>,
    by: BTreeSet<&'a str>,
}

/// Numbers the distinct `data` of the views, so that comparing two tables stays cheap.
#[derive(Default)]
struct DataIds<'a> {
    /// The ids by address, which spares large tables that views share the comparison.
    places: HashMap<*const Value, usize>,
    seen: HashMap<u64, Vec<(usize, Option<&'a Value>)>>,
    count: usize,
}

impl<'a> DataIds<'a> {
    fn id(&mut self, data: Option<&'a Value>) -> usize {
        let place = data.map_or(std::ptr::null(), std::ptr::from_ref);
        if let Some(id) = self.places.get(&place) {
            return *id;
        }
        let id = self.compared_id(data);
        self.places.insert(place, id);
        id
    }

    fn compared_id(&mut self, data: Option<&'a Value>) -> usize {
        let mut hasher = DefaultHasher::new();
        hash_data(data, &mut hasher);
        let same_hash = self.seen.entry(hasher.finish()).or_default();
        if let Some((id, _)) = same_hash
            .iter()
            .find(|(_, other)| is_same_data(*other, data))
        {
            return *id;
        }
        let id = self.count;
        self.count += 1;
        same_hash.push((id, data));
        id
    }
}

/// A field of a table that joins the domain. A ranged mark has one for each end.
struct End<'a> {
    field: &'a str,
    table: Table<'a>,
    records: Rc<Vec<Cow<'a, Map<String, Value>>>>,
    /// The view's field, by whose labels an explicit sort ranks the rows.
    ranked: &'a str,
    /// The listed labels of an explicit sort.
    listed: Vec<String>,
    chronology: Option<&'a HashMap<String, i64>>,
}

impl End<'_> {
    /// Whether both read the same field of the same table, which joins the domain once.
    fn is_same(&self, other: &Self) -> bool {
        self.field == other.field && self.table == other.table
    }

    /// Adds what the same end of another view knows: its listed order, and the measures of
    /// its aggregate. Vega-Lite computes aggregates with the same groups in one table.
    fn merge(&mut self, other: Self) {
        if self.listed.is_empty() {
            self.listed = other.listed;
        }
        if self.table.drawn.groups.is_none() || self.records.len() != other.records.len() {
            return;
        }
        let rows = Rc::make_mut(&mut self.records);
        for (row, other) in rows.iter_mut().zip(other.records.iter()) {
            for (field, value) in other.iter() {
                if row.contains_key(field) {
                    continue;
                }
                row.to_mut()
                    .entry(field.clone())
                    .or_insert_with(|| value.clone());
            }
        }
    }
}

/// A view with its parsed sort.
struct Source<'a> {
    ends: Vec<End<'a>>,
    /// `None` for `sort: null`, which leaves the order to the other views.
    sort: Option<UnionSort>,
    own_order: Option<&'a [String]>,
}

/// The labels of a scale shared by `domains`, in Vega-Lite's order.
pub(in crate::frontend) fn shared_order(domains: Vec<SharedDomain<'_>>) -> Vec<String> {
    let sources: Vec<Source<'_>> = {
        let mut data = DataIds::default();
        let source = |domain| Source::new(domain, &mut data);
        domains.into_iter().map(source).collect()
    };
    let mut sorts: Vec<UnionSort> = Vec::new();
    for sort in sources.iter().filter_map(|source| source.sort.as_ref()) {
        if !sorts.contains(sort) {
            sorts.push(sort.clone());
        }
    }
    let single_domain = {
        let mut ends = sources.iter().flat_map(|source| &source.ends);
        let first = ends.next();
        first.is_none_or(|first| ends.all(|end| end.is_same(first)))
            && !sources.iter().any(Source::reads_several_tables)
            // A constant is a domain besides the ones that read a table.
            && !sources
                .iter()
                .flat_map(|source| &source.ends)
                .any(|end| is_constant(end.field))
    };
    let sort = if single_domain {
        let mut other_ops = sorts.iter().filter(|sort| !sort.is_min());
        match (sorts.as_slice(), other_ops.next(), other_ops.next()) {
            ([] | [_], ..) => sorts.pop().map(|sort| match sort {
                UnionSort::BoxplotLayers => UnionSort::Ascending,
                sort => sort,
            }),
            (_, Some(sort), None) if !sorts.contains(&UnionSort::Ascending) => Some(sort.clone()),
            _ => Some(UnionSort::Ascending),
        }
    } else {
        let mut kept: Vec<UnionSort> = Vec::new();
        for sort in sorts.into_iter().map(UnionSort::across_domains) {
            if !kept.contains(&sort) {
                kept.push(sort);
            }
        }
        match kept.len() {
            0 | 1 => kept.pop(),
            _ => Some(UnionSort::Ascending),
        }
    };
    if single_domain
        && let Some(order) = sources
            .iter()
            .filter(|source| source.sort == sort)
            .find_map(|source| source.own_order)
    {
        return order.to_vec();
    }
    let mut distinct: Vec<End<'_>> = Vec::new();
    for end in sources.into_iter().flat_map(|source| source.ends) {
        match distinct.iter_mut().find(|other| other.is_same(&end)) {
            Some(other) => other.merge(end),
            None => distinct.push(end),
        }
    }
    order_union(&distinct, sort.as_ref())
}

impl<'a> Source<'a> {
    fn new(mut domain: SharedDomain<'a>, data: &mut DataIds<'a>) -> Self {
        let (mut sort, listed) = domain.parse_sort();
        // A constant joins the domain and leaves the order to the fields.
        if is_constant(domain.field) {
            sort = None;
        }
        let drawn_table = Table {
            data: data.id(domain.data),
            time_units: domain.has_time_unit,
            listed: domain.listed_sorts(),
            summary: domain.summary(),
            drawn: domain.drawn(),
        };
        let records = Rc::new(std::mem::take(&mut domain.records));
        let drawn_records = match (domain.drawn_records.take(), &drawn_table.drawn.groups) {
            (Some(rows), _) => Rc::new(rows),
            (None, Some(groups)) => Rc::new(grouped_rows(&records, groups)),
            (None, None) => Rc::clone(&records),
        };
        let end = |field, table, records: Rc<Vec<Cow<'a, Map<String, Value>>>>| {
            // The constant itself has no measures that a sort could rank it by.
            let constant = is_constant(field).then(|| {
                let row = records.first().and_then(|row| row.get_key_value(field));
                let row = row.map(|(name, value)| (name.clone(), value.clone()));
                Rc::new(Vec::from_iter(
                    row.map(|cell| Cow::Owned(Map::from_iter([cell]))),
                ))
            });
            End {
                field,
                table,
                listed: listed
                    .iter()
                    .filter(|_| constant.is_none())
                    .cloned()
                    .collect(),
                records: constant.unwrap_or(records),
                ranked: domain.field,
                chronology: domain.chronology,
            }
        };
        // The default order and `null` read the rows that the mark draws, the other sorts
        // rank by the records. The second end always reads the drawn rows.
        let mut ends = Vec::new();
        if let Some(secondary) = domain.secondary {
            let mut second = end(secondary, drawn_table.clone(), Rc::clone(&drawn_records));
            // The groups of an aggregate leave out the rank column of a listed sort.
            if drawn_table.drawn.groups.is_some() {
                second.listed.clear();
            }
            ends.push(second);
        }
        let first = match sort {
            None | Some(UnionSort::Ascending) => end(domain.field, drawn_table, drawn_records),
            Some(_) => {
                let table = Table {
                    drawn: Drawn::default(),
                    ..drawn_table
                };
                end(domain.field, table, records)
            }
        };
        ends.insert(0, first);
        Self {
            ends,
            own_order: match sort {
                Some(UnionSort::Unsupported(_)) => domain.own_order.or(domain.aggregated_order),
                _ => domain.own_order,
            },
            sort,
        }
    }

    /// Whether the view alone already joins several tables, as most boxplots do.
    fn reads_several_tables(&self) -> bool {
        self.ends.iter().any(|end| {
            let tables = end
                .table
                .summary
                .as_ref()
                .and_then(|summary| summary.tables);
            tables.is_some_and(|tables| tables.into_iter().filter(|&read| read).count() > 1)
        })
    }
}

/// The channel that a sort by encoding (`"-y"`, `{"encoding": "y"}`) names.
fn sorted_channel(sort: &Value) -> Option<&str> {
    match sort {
        Value::String(by) => Some(by.strip_prefix('-').unwrap_or(by)),
        sort => sort.get("encoding")?.as_str(),
    }
}

/// One row per group of an encoding aggregate, without its measures.
fn grouped_rows<'a>(
    records: &[Cow<'a, Map<String, Value>>],
    groups: &BTreeSet<&str>,
) -> Vec<Cow<'a, Map<String, Value>>> {
    let mut seen = HashSet::new();
    let is_new = |record: &&Cow<'a, Map<String, Value>>| {
        let key = groups
            .iter()
            .map(|field| field_category(record, Some(field)));
        seen.insert(key.collect::<Vec<_>>())
    };
    let group = |record: &Cow<'a, Map<String, Value>>| {
        let values = groups.iter().filter_map(|field| {
            let value = record.get(*field)?.clone();
            Some(((*field).to_owned(), value))
        });
        Cow::Owned(values.collect())
    };
    records.iter().filter(is_new).map(group).collect()
}

/// The fields of a channel's definitions that no aggregate summarizes.
fn plain_fields(binding: &Value) -> impl Iterator<Item = &str> {
    let definitions = match binding {
        Value::Array(definitions) => definitions.as_slice(),
        definition => std::slice::from_ref(definition),
    };
    definitions
        .iter()
        .filter(|definition| !is_aggregate(definition))
        .filter_map(|definition| definition.get("field")?.as_str())
}

impl<'a> SharedDomain<'a> {
    fn is_summary(&self) -> bool {
        matches!(self.mark, "errorbar" | "errorband" | "boxplot")
    }

    /// The listed sorts by channel, whatever order the spec writes the channels in.
    fn listed_sorts(&self) -> BTreeMap<&'a str, (Option<&'a Value>, &'a Value)> {
        self.encoding()
            .into_iter()
            .flatten()
            .filter(|(channel, _)| !self.dated_channels.contains(&channel.as_str()))
            .filter_map(|(channel, binding)| {
                let sort = binding.get("sort").filter(|sort| sort.is_array())?;
                Some((channel.as_str(), (binding.get("field"), sort)))
            })
            .collect()
    }

    fn summary(&self) -> Option<Summary<'a>> {
        if !self.is_summary() {
            return None;
        }
        let mut measures = BTreeMap::new();
        let mut groups = BTreeSet::new();
        for (channel, binding) in self.encoding().into_iter().flatten() {
            let range = matches!(
                channel.as_str(),
                "x2" | "y2" | "xError" | "xError2" | "yError" | "yError2"
            );
            if range || self.measure == Some(channel) {
                measures.insert(channel.as_str(), binding.get("field"));
            } else {
                groups.extend(plain_fields(binding));
            }
        }
        let of_mark = |key: &str| self.unit.get("mark")?.get(key);
        let boxplot = self.mark == "boxplot";
        let extent = of_mark("extent");
        let deviation = match extent.and_then(Value::as_str) {
            Some(extent) => matches!(extent, "stderr" | "stdev"),
            None => of_mark("center").and_then(Value::as_str) != Some("median"),
        };
        let tables = self.layers.map(|layers| layers.tables(self.channel));
        let reads_extent = tables.is_some_and(|[outliers, whiskers, _]| outliers || whiskers);
        let extent = extent
            .filter(|extent| !extent.is_null())
            .map_or(Some(DEFAULT_EXTENT), Value::as_f64);
        Some(Summary {
            boxplot,
            tables,
            measures,
            groups,
            extent: extent.filter(|_| reads_extent),
            deviation: !boxplot && deviation,
        })
    }

    fn drawn(&self) -> Drawn<'a> {
        let Some(encoding) = self.encoding() else {
            return Drawn::default();
        };
        let path = matches!(self.mark, "line" | "area" | "trail" | "errorband");
        // The points on a line or area drop the invalid values that the path itself keeps.
        let points = matches!(self.mark, "line" | "area")
            && self
                .unit
                .get("mark")
                .and_then(|mark| mark.get("point"))
                .is_some_and(|point| !matches!(point, Value::Null | Value::Bool(false)));
        let valid = encoding.iter().filter(|(channel, binding)| {
            // A count is never invalid.
            let counts = matches!(
                binding.get("aggregate").and_then(Value::as_str),
                Some("count" | "valid" | "missing" | "distinct")
            );
            (!path || points) && !counts && self.continuous.contains(&channel.as_str())
        });
        let valid = valid
            .map(|(_, binding)| {
                let name = |key: &str| binding.get(key).and_then(Value::as_str);
                ((name("field"), name("aggregate")), binding)
            })
            .collect();
        if self.is_summary() {
            return Drawn {
                valid,
                ..Drawn::default()
            };
        }
        let groups = encoding
            .values()
            .any(is_aggregate)
            .then(|| encoding.values().flat_map(plain_fields).collect());
        let stack = self.measure.map(|measure| {
            let dimensions = if measure == "x" {
                ["y", "yOffset"]
            } else {
                ["x", "xOffset"]
            };
            let value = encoding.get(measure);
            let of_value = |key: &str| value?.get(key);
            Stack {
                impute: path,
                measure: (of_value("field"), of_value("aggregate")),
                dimensions: dimensions
                    .iter()
                    .filter_map(|channel| encoding.get(*channel))
                    .collect(),
                by: stack_by_fields(encoding, measure).collect(),
            }
        });
        Drawn {
            groups,
            stack,
            valid,
        }
    }

    fn encoding(&self) -> Option<&'a Map<String, Value>> {
        self.unit.get("encoding").and_then(Value::as_object)
    }

    /// The view's sort, and the labels it lists when it is an explicit one. An invalid
    /// sort counts as the default: the view's own parser reports it.
    fn parse_sort(&self) -> (Option<UnionSort>, Vec<String>) {
        let default = (Some(UnionSort::Ascending), Vec::new());
        let descending = || UnionSort::Measure {
            field: Some(self.field.to_owned()),
            dates: false,
            op: SortOp::Min,
            descending: true,
        };
        let Some(encoding) = self.encoding() else {
            return default;
        };
        let Some(sort) = encoding
            .get(self.channel)
            .and_then(|binding| binding.get("sort"))
        else {
            return default;
        };
        match self.dated {
            Some(false) => return default,
            Some(true) => return (Some(descending()), Vec::new()),
            None => {}
        }
        if let Some(sort) = self.sort_by_aggregate(encoding, sort) {
            return (Some(sort), Vec::new());
        }
        let parsed = if let Some(layers) = self.layers {
            let measure = self
                .measure
                .and_then(|measure| encoding.get(measure)?.get("field")?.as_str())
                .unwrap_or_default();
            let orders = CategoryOrders::for_boxplot(encoding, measure, layers);
            let parsed = orders.map(|orders| orders.channel_sort(self.channel).clone());
            if matches!(parsed, Ok(CategorySort::Ascending))
                && sorted_channel(sort).is_some_and(|by| self.measure == Some(by))
            {
                return (Some(UnionSort::BoxplotLayers), Vec::new());
            }
            parsed
        } else if self.is_summary() {
            // Vega-Lite replaces the measure by the lower end of the range.
            let mut encoding = encoding.clone();
            if let Some(field) = self
                .measure
                .and_then(|measure| encoding.get_mut(measure))
                .and_then(|binding| binding.get_mut("field"))
                && let Some(name) = field.as_str()
            {
                *field = Value::String(format!("lower_{name}"));
            }
            parse_sort(sort, &encoding, self.channel, None)
        } else {
            parse_sort(sort, encoding, self.channel, self.measure)
        };
        match parsed {
            Err(_) | Ok(CategorySort::Ascending) => default,
            Ok(CategorySort::Unsorted) => (None, Vec::new()),
            // A plain descending sort ranks by the view's own field.
            Ok(CategorySort::Descending) => (Some(descending()), Vec::new()),
            Ok(CategorySort::Explicit(labels) | CategorySort::Resolved(labels)) => {
                (Some(UnionSort::Explicit(self.field.to_owned())), labels)
            }
            Ok(CategorySort::Measure {
                field,
                dates,
                op,
                descending,
            }) => (
                Some(UnionSort::Measure {
                    field,
                    dates,
                    op,
                    descending,
                }),
                Vec::new(),
            ),
        }
    }

    /// A sort by a channel that aggregates its field ranks by that aggregate.
    fn sort_by_aggregate(&self, encoding: &Map<String, Value>, sort: &Value) -> Option<UnionSort> {
        let (by, descending) = match sort {
            Value::String(name) => match name.strip_prefix('-') {
                Some(by) => (by, true),
                None => (name.as_str(), false),
            },
            Value::Object(sort) => (
                sort.get("encoding")?.as_str()?,
                sort.get("order").and_then(Value::as_str) == Some("descending"),
            ),
            _ => return None,
        };
        let binding = encoding.get(by)?;
        let aggregate = binding.get("aggregate").filter(|value| !value.is_null())?;
        let field = binding.get("field").and_then(Value::as_str);
        Some(match aggregate.as_str().map(SortOp::parse) {
            Some(Ok(op)) => UnionSort::Measure {
                dates: field.is_some_and(|field| holds_dates(encoding, field)),
                field: field.filter(|_| op != SortOp::Count).map(str::to_owned),
                op,
                descending,
            },
            _ => UnionSort::Unsupported(format!("{aggregate} {field:?} {descending}")),
        })
    }
}

/// The union of `ends`, sorted.
fn order_union(ends: &[End<'_>], sort: Option<&UnionSort>) -> Vec<String> {
    const LABEL: &str = "label";
    const RANK: &str = "rank";
    // Time-unit labels rank by their dates, which also compares different units.
    let dated = ends.iter().all(|end| end.chronology.is_some());
    let mut rows: Vec<Map<String, Value>> = Vec::new();
    for end in ends {
        let listed = index_labels(&end.listed);
        let date_of = |record: &Map<String, Value>, field: &str| {
            let dates = end.chronology.filter(|_| dated)?;
            let date = dates.get(field_category(record, Some(field)).as_str())?;
            Some(Value::from(*date))
        };
        for record in end.records.iter() {
            let rank = match sort {
                Some(UnionSort::Ascending) => date_of(record, end.field),
                Some(UnionSort::Measure {
                    field: Some(by), ..
                }) if by == end.ranked && dated => date_of(record, by),
                Some(UnionSort::Measure {
                    field: Some(by), ..
                }) => record
                    .get(by)
                    // The label of a missing category is no value to rank by.
                    .filter(|value| {
                        by != end.ranked || !value.as_str().is_some_and(is_missing_label)
                    })
                    .cloned(),
                // A view that lists nothing has no rank column.
                Some(UnionSort::Explicit(_)) if !end.listed.is_empty() => {
                    let label = field_category(record, Some(end.ranked));
                    let rank = listed.get(label.as_str()).copied();
                    Some(Value::from(rank.unwrap_or(end.listed.len())))
                }
                _ => None,
            };
            let mut row = Map::new();
            let label = record.get(end.field).cloned().unwrap_or(Value::Null);
            row.insert(LABEL.to_owned(), label);
            if let Some(rank) = rank {
                row.insert(RANK.to_owned(), rank);
            }
            rows.push(row);
        }
    }
    let labels = distinct_categories(&rows, Some(LABEL));
    // Without dates, a sort by the labels compares their values, of whatever type.
    let ranks_labels = |by: &str| !dated && ends.iter().all(|end| end.field == by);
    let by_rank = |op, dates, descending| CategorySort::Measure {
        dates,
        field: (op != SortOp::Count).then(|| RANK.to_owned()),
        op,
        descending,
    };
    let sort = match sort {
        None => return labels,
        Some(UnionSort::Ascending | UnionSort::BoxplotLayers | UnionSort::Unsupported(_))
            if !dated =>
        {
            return natural_sort(labels, &rows, &[LABEL]);
        }
        Some(UnionSort::Measure {
            field: Some(by),
            op: SortOp::Min,
            descending: true,
            ..
        }) if ranks_labels(by) => CategorySort::Descending,
        Some(UnionSort::Measure {
            op,
            dates,
            descending,
            ..
        }) => by_rank(*op, *dates, *descending),
        Some(_) => by_rank(SortOp::Min, false, false),
    };
    order_labels(labels, &rows, &[LABEL], &sort)
}
