//! Order of a discrete scale shared by several views of a composition.
//!
//! Vega-Lite unions the domains of every view that shares the scale and sorts the union
//! once. Views that agree on `sort` keep it; views that disagree get the default ascending
//! order. Over several domains only the `count`, `min` and `max` ops survive the union.

use super::{
    BoxplotLayers, CategoryOrders, CategorySort, SortOp, field_category, index_labels,
    natural_sort, order_labels, parse_sort,
};
use crate::frontend::vegalite::distinct_categories;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// One view's contribution to a shared discrete scale.
pub(in crate::frontend) struct SharedDomain<'a> {
    /// The unit spec before its encoding aggregates replaced the records. `records` are its
    /// data, or the summaries an error mark or boxplot draws.
    pub(in crate::frontend) unit: &'a Map<String, Value>,
    pub(in crate::frontend) mark: &'a str,
    pub(in crate::frontend) records: Vec<Map<String, Value>>,
    pub(in crate::frontend) channel: &'a str,
    pub(in crate::frontend) field: &'a str,
    /// The `x2` / `y2` field of a ranged mark, whose labels join the domain.
    pub(in crate::frontend) secondary: Option<&'a str>,
    /// The channel of the measure, when the mark stacks it or summarizes it.
    pub(in crate::frontend) measure: Option<&'a str>,
    /// The visible layers of a boxplot.
    pub(in crate::frontend) layers: Option<BoxplotLayers>,
    /// The labels of a time-unit field in the order of their dates.
    pub(in crate::frontend) chronology: Option<&'a [String]>,
    /// `Some(descending)` when a time-unit field sorts by its dates. The unit then lists its
    /// own labels as an explicit sort.
    pub(in crate::frontend) dated: Option<bool>,
    /// The order the view uses on its own, when its parser sorts this channel.
    pub(in crate::frontend) own_order: Option<&'a [String]>,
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
        op: SortOp,
        descending: bool,
    },
    /// By an aggregate this library cannot compute, which a union drops anyway.
    Unsupported(String),
}

impl UnionSort {
    /// Whether the sort uses Vega-Lite's default `min` op.
    fn is_min(&self) -> bool {
        matches!(
            self,
            Self::Explicit(_)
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
            Self::Measure { .. } | Self::Unsupported(_) => Self::Ascending,
        }
    }
}

/// A view with its parsed sort.
struct Source<'a> {
    domain: SharedDomain<'a>,
    /// `None` for `sort: null`, which leaves the order to the other views.
    sort: Option<UnionSort>,
    /// The listed labels of an explicit sort.
    listed: Vec<String>,
}

/// The labels of a scale shared by `domains`, in Vega-Lite's order.
pub(in crate::frontend) fn shared_order(domains: Vec<SharedDomain<'_>>) -> Vec<String> {
    let mut sources: Vec<Source<'_>> = domains.into_iter().map(Source::new).collect();
    let mut sorts: Vec<UnionSort> = Vec::new();
    for sort in sources.iter().filter_map(|source| source.sort.as_ref()) {
        if !sorts.contains(sort) {
            sorts.push(sort.clone());
        }
    }
    let single_domain = sources.iter().all(|source| source.same_domain(&sources[0]))
        && (sources.len() == 1 || sources[0].domain.secondary.is_none());
    let sort = if single_domain {
        let mut other_ops = sorts.iter().filter(|sort| !sort.is_min());
        match (sorts.as_slice(), other_ops.next(), other_ops.next()) {
            ([] | [_], ..) => sorts.pop(),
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
            .find_map(|source| source.domain.own_order)
    {
        return order.to_vec();
    }
    // Views that read the same field of the same table add its rows only once.
    let mut distinct: Vec<Source<'_>> = Vec::new();
    for source in sources.drain(..) {
        match distinct.iter_mut().find(|other| other.same_domain(&source)) {
            Some(other) if other.listed.is_empty() => other.listed = source.listed,
            Some(_) => {}
            None => distinct.push(source),
        }
    }
    order_union(&distinct, sort.as_ref())
}

impl<'a> Source<'a> {
    fn new(domain: SharedDomain<'a>) -> Self {
        let (sort, listed) = domain.parse_sort();
        Self {
            domain,
            sort,
            listed,
        }
    }

    /// Whether the scale ranks by a column of the source records. The other sorts read the
    /// table the mark draws, which differs from view to view.
    fn ranks_records(&self) -> bool {
        !matches!(self.sort, None | Some(UnionSort::Ascending))
    }

    /// Whether both views read the same field(s) of the same table.
    fn same_domain(&self, other: &Self) -> bool {
        let (a, b) = (&self.domain, &other.domain);
        a.field == b.field
            && self.ranks_records() == other.ranks_records()
            // Every explicit sort adds a rank column to its view's records.
            && a.explicit_sorts() == b.explicit_sorts()
            && a.secondary == b.secondary
            && a.is_summary() == b.is_summary()
            // A summary mark draws a table of its own.
            && (!a.is_summary()
                || (a.mark == b.mark
                    && a.measure == b.measure
                    && a.tables() == b.tables()
                    && a.unit.get("encoding") == b.unit.get("encoding")))
            && a.unit.get("data") == b.unit.get("data")
    }
}

impl SharedDomain<'_> {
    fn is_summary(&self) -> bool {
        matches!(self.mark, "errorbar" | "errorband" | "boxplot")
    }

    /// The tables a boxplot reads for the scale.
    fn tables(&self) -> Option<[bool; 3]> {
        self.layers.map(|layers| layers.tables(self.channel))
    }

    /// The listed sorts by channel, whatever order the spec writes the channels in.
    fn explicit_sorts(&self) -> BTreeMap<&str, &Value> {
        self.encoding()
            .into_iter()
            .flatten()
            .filter_map(|(channel, binding)| {
                let sort = binding.get("sort").filter(|sort| sort.is_array())?;
                Some((channel.as_str(), sort))
            })
            .collect()
    }

    fn encoding(&self) -> Option<&Map<String, Value>> {
        self.unit.get("encoding").and_then(Value::as_object)
    }

    /// The view's sort, and the labels it lists when it is an explicit one. An invalid
    /// sort counts as the default: the view's own parser reports it.
    fn parse_sort(&self) -> (Option<UnionSort>, Vec<String>) {
        let default = (Some(UnionSort::Ascending), Vec::new());
        let descending = || UnionSort::Measure {
            field: Some(self.field.to_owned()),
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
            CategoryOrders::for_boxplot(encoding, measure, layers)
                .map(|orders| orders.channel_sort(self.channel).clone())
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
                op,
                descending,
            }) => (
                Some(UnionSort::Measure {
                    field,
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
                field: field.filter(|_| op != SortOp::Count).map(str::to_owned),
                op,
                descending,
            },
            _ => UnionSort::Unsupported(format!("{aggregate} {field:?} {descending}")),
        })
    }
}

/// The union of `sources`, sorted.
fn order_union(sources: &[Source<'_>], sort: Option<&UnionSort>) -> Vec<String> {
    const LABEL: &str = "label";
    const RANK: &str = "rank";
    // Time-unit labels rank by their dates.
    let chronology = sources
        .iter()
        .find_map(|source| source.domain.chronology)
        .filter(|_| {
            sources
                .iter()
                .all(|source| source.domain.chronology.is_some())
        });
    let dates = chronology.map(index_labels);
    let date_of = |record: &Map<String, Value>, field: &str| {
        let date = dates
            .as_ref()?
            .get(field_category(record, Some(field)).as_str())?;
        Some(Value::from(*date))
    };
    let mut rows: Vec<Map<String, Value>> = Vec::new();
    for source in sources {
        let domain = &source.domain;
        let listed = index_labels(&source.listed);
        for field in std::iter::once(domain.field).chain(domain.secondary) {
            for record in &domain.records {
                let rank = match sort {
                    Some(UnionSort::Ascending) => date_of(record, field),
                    Some(UnionSort::Measure {
                        field: Some(by), ..
                    }) if by == domain.field && dates.is_some() => date_of(record, by),
                    Some(UnionSort::Measure {
                        field: Some(by), ..
                    }) => record.get(by).cloned(),
                    // A view that lists nothing has no rank column.
                    Some(UnionSort::Explicit(_)) if !source.listed.is_empty() => {
                        let label = field_category(record, Some(domain.field));
                        let rank = listed.get(label.as_str()).copied();
                        Some(Value::from(rank.unwrap_or(source.listed.len())))
                    }
                    _ => None,
                };
                let mut row = Map::new();
                let label = record.get(field).cloned().unwrap_or(Value::Null);
                row.insert(LABEL.to_owned(), label);
                if let Some(rank) = rank {
                    row.insert(RANK.to_owned(), rank);
                }
                rows.push(row);
            }
        }
    }
    let labels = distinct_categories(&rows, Some(LABEL));
    // Without dates, a sort by the labels compares their values, of whatever type.
    let ranks_labels = |by: &str| {
        dates.is_none()
            && sources
                .iter()
                .all(|source| source.domain.field == by && source.domain.secondary.is_none())
    };
    let by_rank = |op, descending| CategorySort::Measure {
        field: (op != SortOp::Count).then(|| RANK.to_owned()),
        op,
        descending,
    };
    let sort = match sort {
        None => return labels,
        Some(UnionSort::Ascending | UnionSort::Unsupported(_)) if dates.is_none() => {
            return natural_sort(labels, &rows, &[LABEL]);
        }
        Some(UnionSort::Measure {
            field: Some(by),
            op: SortOp::Min,
            descending: true,
        }) if ranks_labels(by) => CategorySort::Descending,
        Some(UnionSort::Measure { op, descending, .. }) => by_rank(*op, *descending),
        Some(_) => by_rank(SortOp::Min, false),
    };
    order_labels(labels, &rows, &[LABEL], &sort)
}
