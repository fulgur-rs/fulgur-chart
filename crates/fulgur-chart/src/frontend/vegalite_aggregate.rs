//! Vega-Lite の encoding レベル `aggregate`(`encoding.<channel>.aggregate`)。
//!
//! Vega-Lite は aggregate を持つチャネルがあると、aggregate を持たない field
//! チャネル全部を group-by キーとして集計し、集計済みレコードを描画する。
//! ここではその前処理だけを行い、`data.values` を集計済みレコードへ、
//! 集計チャネルを出力 field(`<op>_<field>`、count は `__count`)へ書き換える。
//! 以降は既存の mark 別パーサがそのまま集計済みデータを扱う。
//!
//! - グループの順序は入力での first-seen 順(決定的)。
//! - 対応 mark とチャネル: bar / line / area / trail の `y`、
//!   point / circle / square の `x` / `y`、arc の `theta`、rect の `color`。
//!   それ以外の mark は書き換えずに既存パーサへ委ねる。
//! - 数値集計は JSON number のみを値として扱い、null / 欠落は missing として除外する。
//!   number 以外(文字列など)は誤った集計を黙って返さないよう Err にする。
//! - group-by キーは後段パーサと同じ同値関係で正規化する(数値は f64 として `2` と `2.0`
//!   を同一視し、temporal x は同一時刻を表す日付を同一視する)。後段で別々の
//!   グループが合算されると mean などの非加法的な集計が壊れるため。

use serde_json::{Map, Number, Value};
use std::collections::{HashMap, HashSet};

/// Vega-Lite の集計演算子のうち対応するもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AggregateOp {
    Count,
    Valid,
    Missing,
    Distinct,
    Sum,
    Mean,
    Average,
    Median,
    Q1,
    Q3,
    Min,
    Max,
    Variance,
    VarianceP,
    Stdev,
    StdevP,
    Stderr,
    Product,
    Ci0,
    Ci1,
    /// `{"argmin": by}`: the channel field of the record with the smallest `by`.
    ArgMin,
    /// `{"argmax": by}`: the channel field of the record with the largest `by`.
    ArgMax,
}

impl AggregateOp {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "count" => Self::Count,
            "valid" => Self::Valid,
            "missing" => Self::Missing,
            "distinct" => Self::Distinct,
            "sum" => Self::Sum,
            "mean" => Self::Mean,
            "average" => Self::Average,
            "median" => Self::Median,
            "q1" => Self::Q1,
            "q3" => Self::Q3,
            "min" => Self::Min,
            "max" => Self::Max,
            "variance" => Self::Variance,
            "variancep" => Self::VarianceP,
            "stdev" => Self::Stdev,
            "stdevp" => Self::StdevP,
            "stderr" => Self::Stderr,
            "product" => Self::Product,
            "ci0" => Self::Ci0,
            "ci1" => Self::Ci1,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Valid => "valid",
            Self::Missing => "missing",
            Self::Distinct => "distinct",
            Self::Sum => "sum",
            Self::Mean => "mean",
            Self::Average => "average",
            Self::Median => "median",
            Self::Q1 => "q1",
            Self::Q3 => "q3",
            Self::Min => "min",
            Self::Max => "max",
            Self::Variance => "variance",
            Self::VarianceP => "variancep",
            Self::Stdev => "stdev",
            Self::StdevP => "stdevp",
            Self::Stderr => "stderr",
            Self::Product => "product",
            Self::Ci0 => "ci0",
            Self::Ci1 => "ci1",
            Self::ArgMin => "argmin",
            Self::ArgMax => "argmax",
        }
    }

    /// 値の型を問わない(数えるだけの)演算子か。
    fn accepts_any_value(self) -> bool {
        matches!(
            self,
            Self::Count | Self::Valid | Self::Missing | Self::Distinct
        )
    }
}

/// 集計対象の 1 チャネル。
struct Measure {
    channel: String,
    op: AggregateOp,
    field: Option<String>,
    /// The ranking field of `argmin` / `argmax`.
    by: Option<String>,
    output: String,
}

/// mark ごとに aggregate を受理するチャネル。`None` はこのモジュールの対象外。
fn aggregate_channels(
    mark: &str,
    encoding: &Map<String, Value>,
) -> Option<&'static [&'static str]> {
    match mark {
        "bar" if is_horizontal_aggregate(encoding) => {
            Some(&["x", "x2", "color", "opacity", "fillOpacity"])
        }
        "line" if super::free_path::is_free(encoding) => Some(&["x"]),
        "trail" if super::free_path::is_free(encoding) => Some(&["x", "size"]),
        "trail" => Some(&["y", "size"]),
        "area" => Some(&["y", "y2"]),
        "bar" => Some(&["y", "y2", "color", "opacity", "fillOpacity"]),
        "line" => Some(&["y"]),
        "point" | "circle" | "square" => Some(&[
            "x",
            "y",
            "color",
            "size",
            "opacity",
            "fillOpacity",
            "strokeOpacity",
            "strokeWidth",
            "angle",
        ]),
        "text" => Some(&["x", "y", "text", "color", "size", "opacity", "detail"]),
        "tick" => Some(&["x", "y", "color", "size", "opacity"]),
        "arc" => Some(&["theta"]),
        "rect" => Some(&["color"]),
        "rule" => Some(&["x", "y", "x2", "y2", "color", "detail"]),
        _ => None,
    }
}

/// A bar aggregating `x` (and not `y`) is horizontal: its categories are on `y`. With aggregates
/// in its looks alone, the numbers are on `x`.
fn is_horizontal_aggregate(encoding: &Map<String, Value>) -> bool {
    let aggregated = |channel: &str| {
        encoding
            .get(channel)
            .and_then(Value::as_object)
            .is_some_and(|channel| channel.contains_key("aggregate"))
    };
    if aggregated("y") || aggregated("y2") {
        return false;
    }
    let measures = |channel: &str| super::channel_type(encoding, channel) == Some("quantitative");
    aggregated("x") || aggregated("x2") || measures("x") && !measures("y")
}

/// Write the default types of x and y where the values alone tell another story: of a bar
/// or a text that aggregates. A field without a type names categories even if they are
/// numbers, and an aggregate is a number.
pub(in crate::frontend) fn write_position_types(value: &mut Value) {
    let Some(top) = value.as_object_mut() else {
        return;
    };
    if super::read_mark_name(top) == Some("text") {
        // Other texts read numbers without a type as numbers, like the points they label.
        if has_aggregate(top) {
            write_text_types(top);
        }
        return;
    }
    if super::read_mark_name(top) != Some("bar") || super::is_ranged_bar_or_rect(top) {
        return;
    }
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return;
    };
    let given = |channel: &str, key: &str| {
        encoding
            .get(channel)
            .and_then(|channel| channel.get(key))
            .is_some_and(|value| !value.is_null())
    };
    let is_measure = |channel: &str| {
        let aggregate = encoding.get(channel).and_then(|c| c.get("aggregate"));
        let kind = super::channel_type(encoding, channel);
        aggregate.is_some_and(Value::is_string) && kind.is_none_or(|kind| kind == "quantitative")
    };
    let names_categories = |channel: &str| {
        given(channel, "field")
            && !["type", "aggregate", "bin", "timeUnit"]
                .iter()
                .any(|key| given(channel, key))
    };
    let Some((measure, category)) = [("x", "y"), ("y", "x")]
        .into_iter()
        .find(|(measure, category)| is_measure(measure) && names_categories(category))
    else {
        return;
    };
    for (channel, kind) in [(measure, "quantitative"), (category, "nominal")] {
        if let Some(Value::Object(definition)) = encoding.get_mut(channel) {
            definition.insert("type".into(), Value::from(kind));
        }
    }
}

fn write_text_types(top: &mut Map<String, Value>) {
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return;
    };
    for channel in ["x", "y"] {
        let Some(Value::Object(definition)) = encoding.get_mut(channel) else {
            continue;
        };
        let given = |key: &str| definition.get(key).filter(|value| !value.is_null());
        // Time units and bins have types of their own.
        if ["type", "timeUnit", "bin"]
            .iter()
            .any(|key| given(key).is_some())
        {
            continue;
        }
        let kind = match given("aggregate") {
            Some(aggregate) if aggregate.is_string() => "quantitative",
            None if given("field").is_some() => "nominal",
            _ => continue,
        };
        definition.insert("type".into(), Value::from(kind));
    }
}

/// Whether a channel of the unit still has an `aggregate` to resolve.
pub(super) fn has_aggregate(top: &Map<String, Value>) -> bool {
    top.get("encoding")
        .and_then(Value::as_object)
        .is_some_and(|encoding| {
            encoding.values().any(|channel| {
                channel
                    .as_object()
                    .is_some_and(|channel| channel.contains_key("aggregate"))
            })
        })
}

/// `encoding.<channel>.aggregate` を解決し、`data.values` と `encoding` を
/// 集計済みの形へ書き換える。aggregate が無い spec は何も変更しない。
///
/// `max_records` は集計前のレコード数の上限(`InputLimits::max_total_data_points`)。
/// 集計後は行数が減るため、後段の上限検査より前にここで元の件数を検査する。
pub(super) fn apply_encoding_aggregate(
    top: &mut Map<String, Value>,
    max_records: usize,
) -> Result<(), String> {
    if !has_aggregate(top) {
        return Ok(());
    }
    // Out of the way, for the encoding to be rewritten while the rows are borrowed.
    let mut data = top.get_mut("data").map(Value::take);
    let values = data
        .as_ref()
        .and_then(Value::as_object)
        .and_then(|data| data.get("values"))
        .and_then(Value::as_array);
    let aggregated = match values {
        Some(values) => aggregate_rows(top, &values.iter().collect::<Vec<_>>(), max_records),
        // data.values の形式違反(配列でない)は既存パーサのエラーメッセージに任せる。
        None => check_aggregates(top, &[]).map(|_| None),
    };
    if let (Ok(Some(_)), Some(Value::Object(data))) = (&aggregated, &mut data) {
        data.insert("values".into(), Value::Null);
    }
    if let (Some(slot), Some(data)) = (top.get_mut("data"), data) {
        *slot = data;
    }
    if let Some(rows) = aggregated?
        && let Some(data) = top.get_mut("data").and_then(Value::as_object_mut)
    {
        data.insert("values".into(), Value::Array(rows));
    }
    Ok(())
}

/// What the aggregates of an encoding compute, and by what they group.
struct Aggregates {
    mark: String,
    /// Whether the bars lie. The aggregated axis fixes that (`check_bar_orientation` rejects a
    /// renderer that disagrees), for the raw values may still hold nulls that hide it.
    horizontal: bool,
    /// Whether the bars aggregate a position, not only their looks.
    aggregates_length: bool,
    measures: Vec<Measure>,
    group_keys: Vec<GroupKey>,
}

/// Read the aggregates in the encoding of `top`. `None` if the mark's parser has to report it.
fn check_aggregates(
    top: &Map<String, Value>,
    rows: &[&Value],
) -> Result<Option<Aggregates>, String> {
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(None);
    };
    if !has_aggregate(top) {
        return Ok(None);
    }
    let Some(mark) = super::read_mark_name(top) else {
        return Ok(None);
    };
    let Some(allowed) = aggregate_channels(mark, encoding) else {
        return Ok(None);
    };

    let measures = parse_measures(encoding, mark, allowed)?;
    let path_scale = matches!(mark, "line" | "area" | "trail")
        .then(|| super::path::PathScale::of(encoding))
        .flatten();
    // 後段の描画が区別しないチャネルで group-by すると、集計済みの値がそこで再び
    // 合算されて誤った値になる。そうしたチャネルの field は黙って描かずに拒否する。
    let aggregates_length = ["x", "y", "x2", "y2"]
        .iter()
        .any(|channel| measures.iter().any(|measure| measure.channel == *channel));
    let horizontal = mark == "bar"
        && if aggregates_length {
            is_horizontal_aggregate(encoding)
        } else {
            // With aggregates in the looks alone, the values tell. Without any, the offset does.
            let records = rows.iter().filter_map(|row| row.as_object());
            let given = |name: &str| encoding.get(name).is_some_and(|value| !value.is_null());
            super::bar_is_horizontal(top.get("mark"), encoding, records)?
                || rows.is_empty() && given("yOffset") && !given("xOffset")
        };
    let group_channels = renderer_group_channels(mark, encoding, horizontal);
    // Only the bins on x have an end that a path reads.
    let is_path = matches!(mark, "line" | "area" | "trail");
    let x_is_binned = encoding
        .get("x")
        .and_then(|x| x.get("bin"))
        .is_some_and(|bin| bin == "binned");
    for (name, channel) in encoding {
        if measures.iter().any(|measure| &measure.channel == name)
            || group_channels.contains(&name.as_str()) && !(name == "x2" && is_path && !x_is_binned)
        {
            continue;
        }
        let has_field = match channel {
            Value::Object(definition) => definition.contains_key("field"),
            Value::Array(items) => items.iter().any(|item| {
                item.as_object()
                    .is_some_and(|item| item.contains_key("field"))
            }),
            _ => false,
        };
        if is_path && name == "order" && is_along_group(encoding, mark, channel) {
            continue;
        }
        // The colors that split the bars tell them apart too.
        let is_series = || {
            let color = encoding.get("color").and_then(|color| color.get("field"));
            color.is_some() && channel.get("field") == color
        };
        if mark == "bar" && name == "order" && is_series() {
            continue;
        }
        if has_field {
            return Err(format!(
                "encoding.{name}.field cannot be combined with aggregate on {mark} marks"
            ));
        }
    }
    let group_keys = group_by_keys(encoding, &measures, mark, path_scale);
    for measure in &measures {
        if group_keys.iter().any(|key| key.field == measure.output) {
            return Err(format!(
                "encoding.{}.aggregate output field {} collides with a group-by field",
                measure.channel, measure.output
            ));
        }
    }
    Ok(Some(Aggregates {
        mark: mark.to_owned(),
        horizontal,
        aggregates_length,
        measures,
        group_keys,
    }))
}

/// Resolve the aggregates in the encoding of `top`, whose data has the `rows`, and return the
/// aggregated rows. `None` leaves everything as it is.
pub(super) fn aggregate_rows(
    top: &mut Map<String, Value>,
    rows: &[&Value],
    max_records: usize,
) -> Result<Option<Vec<Value>>, String> {
    let Some(aggregates) = check_aggregates(top, rows)? else {
        return Ok(None);
    };
    let Aggregates {
        mark,
        horizontal,
        aggregates_length,
        measures,
        group_keys,
    } = aggregates;
    let mark = mark.as_str();
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(None);
    };
    // object でない要素も既存パーサのエラーメッセージに任せるため、ここでは書き換えずに戻る。
    let Some(records) = rows
        .iter()
        .map(|row| row.as_object())
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(None);
    };
    if records.len() > max_records {
        return Err(format!(
            "aggregate record count {} exceeds max_total_data_points limit {max_records} (pre-aggregation)",
            records.len()
        ));
    }

    reject_unknown_fields(&records, &measures)?;
    let aggregated = aggregate_records(&records, &group_keys, &measures)?;
    let field_sorts = resolve_field_sorts(encoding, mark, horizontal, &records, &aggregated)?;
    let is_rect = mark == "rect";
    let is_bar_or_rule = matches!(mark, "bar" | "rule");
    // Single values have nothing to stack on.
    let unstacked: Vec<&str> = ["x", "y"]
        .into_iter()
        .filter(|channel| {
            matches!(mark, "bar" | "area") && super::draws_one_row_per_group(encoding, channel)
        })
        .collect();
    let bar_aggregated_x = (mark == "bar" && aggregates_length).then_some(horizontal);

    if let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) {
        for (channel, order) in field_sorts {
            if let Some(channel) = encoding.get_mut(&channel).and_then(Value::as_object_mut) {
                channel.insert("sort".into(), order);
            }
        }
        for name in unstacked {
            let Some(channel) = encoding.get_mut(name).and_then(Value::as_object_mut) else {
                continue;
            };
            let given = |key: &str| channel.get(key).filter(|value| !value.is_null());
            let is_stacked = matches!(
                given("stack").and_then(Value::as_str),
                Some("normalize" | "center")
            );
            // Bars of several values of a place stand over each other then.
            let has_values = mark == "bar"
                && name == if horizontal { "x" } else { "y" }
                && given("aggregate").is_none()
                && given("bin").is_none()
                && given("type").is_none_or(|kind| kind == "quantitative");
            if is_stacked || has_values {
                channel.insert("stack".into(), Value::Null);
            }
        }
        for measure in &measures {
            if let Some(channel) = encoding
                .get_mut(&measure.channel)
                .and_then(Value::as_object_mut)
            {
                channel.remove("aggregate");
                if mark == "bar" && !matches!(measure.channel.as_str(), "x" | "y" | "x2" | "y2") {
                    channel.insert(super::bar_rows::MEASURE_KEY.to_owned(), Value::from(true));
                }
                if channel.get("type").is_none_or(Value::is_null) {
                    let picks_record =
                        matches!(measure.op, AggregateOp::ArgMin | AggregateOp::ArgMax);
                    if picks_record
                        && matches!(measure.channel.as_str(), "color" | "fill" | "stroke")
                    {
                        // Vega-Lite's default type of a field from the picked record.
                        channel.insert("type".into(), "nominal".into());
                    } else if measure.channel == "text" && picks_record {
                        channel.insert("type".into(), "nominal".into());
                    } else if is_rect
                        || measure.channel == "text"
                        || is_bar_or_rule && !picks_record && !measure.channel.ends_with('2')
                    {
                        // The parsers of cells tell a number from a category by the type.
                        channel.insert("type".into(), "quantitative".into());
                    }
                }
                channel.insert("field".into(), Value::String(measure.output.clone()));
            }
        }
    }
    if let Some(aggregated_x) = bar_aggregated_x {
        check_bar_orientation(top, &aggregated, aggregated_x)?;
    }
    Ok(Some(aggregated))
}

/// The bar renderer picks its orientation from `mark.orient` and the rewritten
/// channels. A bar aggregated along the other axis would swap categories and values,
/// so reject it instead of drawing the wrong chart.
/// `rows` are the aggregated ones.
fn check_bar_orientation(
    top: &Map<String, Value>,
    rows: &[Value],
    aggregated_x: bool,
) -> Result<(), String> {
    // A ranged bar (x2 / y2, e.g. a binned histogram) draws one rectangle per record
    // from its endpoints, so it has no category axis to disagree with.
    if super::is_ranged_bar_or_rect(top) {
        return Ok(());
    }
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(());
    };
    let horizontal = super::bar_is_horizontal(
        top.get("mark"),
        encoding,
        rows.iter().filter_map(Value::as_object),
    )?;
    if horizontal == aggregated_x {
        return Ok(());
    }
    let (aggregated, category) = if aggregated_x { ("x", "y") } else { ("y", "x") };
    Err(format!(
        "a bar aggregating encoding.{aggregated} must draw its categories on {category}; \
         set mark.orient or the channel types to match"
    ))
}

/// A sort by a field (`{"field", "op"}`) ranks categories by the raw records, which
/// aggregation replaces: resolve each such sort into its explicit category order first.
/// The secondary labels of a ranged channel (`x2`) rank by the `aggregated` records.
fn resolve_field_sorts(
    encoding: &Map<String, Value>,
    mark: &str,
    horizontal: bool,
    records: &[&Map<String, Value>],
    aggregated: &[Value],
) -> Result<Vec<(String, Value)>, String> {
    let ranked = rank_by_whole_categories(encoding)?;
    let encoding = ranked.as_ref().unwrap_or(encoding);
    let unbinned = super::sort::sorts_by_source_field(encoding);
    let encoding = unbinned.as_ref().unwrap_or(encoding);
    let by_field = |channel: &Value| {
        channel
            .as_object()
            .and_then(|channel| channel.get("sort"))
            .and_then(Value::as_object)
            .is_some_and(|sort| sort.contains_key("field") || sort.contains_key("op"))
    };
    if !encoding.values().any(by_field) {
        return Ok(Vec::new());
    }
    // Only field sorts are resolved here: an encoding sort (`"-y"`) may name an aggregate
    // whose output field does not exist yet, so it is left for the unit parser.
    let mut field_only = encoding.clone();
    for channel in field_only.values_mut() {
        if !by_field(channel)
            && let Some(channel) = channel.as_object_mut()
        {
            channel.remove("sort");
        }
    }
    let orders = super::sort::CategoryOrders::from_encoding(
        &field_only,
        super::stacked_measure(encoding, mark, horizontal),
    )?;
    let mut resolved = Vec::new();
    for (name, channel) in encoding {
        if !by_field(channel) {
            continue;
        }
        let Some(field) = channel.get("field").and_then(Value::as_str) else {
            continue;
        };
        let secondary = encoding
            .get(&format!("{name}2"))
            .and_then(|secondary| secondary.get("field"))
            .and_then(Value::as_str);
        let order = match secondary {
            None => orders.channel_categories(name, records, Some(field)).into(),
            Some(secondary) => {
                let rows = aggregated.iter().filter_map(Value::as_object);
                super::sort::resolved_sort(
                    orders.union_categories(name, records, field, secondary, rows),
                )
            }
        };
        resolved.push((name.clone(), order));
    }
    Ok(resolved)
}

/// Vega ranks a category by the aggregate over all of its records, also where other channels
/// split them into several values. Such a sort by an aggregated channel becomes the
/// sort by its field that says so. `None` if there is none.
fn rank_by_whole_categories(
    encoding: &Map<String, Value>,
) -> Result<Option<Map<String, Value>>, String> {
    fn definitions(channel: &Value) -> &[Value] {
        match channel {
            Value::Array(items) => items,
            channel => std::slice::from_ref(channel),
        }
    }
    let is_measure = |definition: &Value| {
        definition
            .get("aggregate")
            .is_some_and(|value| !value.is_null())
    };
    let groups: Vec<&Value> = [
        "x", "y", "x2", "y2", "color", "size", "detail", "xOffset", "yOffset",
    ]
    .into_iter()
    .filter_map(|channel| encoding.get(channel))
    .flat_map(definitions)
    .filter(|definition| !is_measure(definition))
    .filter_map(|definition| definition.get("field"))
    .collect();
    let mut ranked = None;
    for name in ["x", "y", "color"] {
        let own = encoding.get(name).and_then(|channel| channel.get("field"));
        if groups.iter().all(|field| Some(*field) == own) {
            // Each category has one value.
            continue;
        }
        let (by, order) = match encoding.get(name).and_then(|channel| channel.get("sort")) {
            Some(Value::String(sort)) => match sort.strip_prefix('-') {
                Some(by) => (by, Value::from("descending")),
                None => (sort.as_str(), Value::from("ascending")),
            },
            Some(Value::Object(sort)) => match sort.get("encoding").and_then(Value::as_str) {
                Some(by) => (by, sort.get("order").cloned().unwrap_or_default()),
                None => continue,
            },
            _ => continue,
        };
        let Some(measure) = encoding.get(by) else {
            continue;
        };
        let Some(aggregate) = measure.get("aggregate").filter(|value| !value.is_null()) else {
            continue;
        };
        if !aggregate.as_str().is_some_and(super::sort::is_sort_op) {
            return Err(format!(
                "encoding.{name}.sort by this aggregate of {by} is not supported yet when \
                 other channels split its categories"
            ));
        }
        let mut sort = Map::new();
        sort.insert("op".into(), aggregate.clone());
        if let Some(field) = measure.get("field").filter(|field| field.is_string()) {
            sort.insert("field".into(), field.clone());
        }
        sort.insert("order".into(), order);
        let ranked = ranked.get_or_insert_with(|| encoding.clone());
        if let Some(channel) = ranked.get_mut(name).and_then(Value::as_object_mut) {
            channel.insert("sort".into(), sort.into());
        }
    }
    Ok(ranked)
}

fn parse_measures(
    encoding: &Map<String, Value>,
    mark: &str,
    allowed: &[&str],
) -> Result<Vec<Measure>, String> {
    let mut measures = Vec::new();
    for (name, channel) in encoding {
        let Some(channel) = channel.as_object() else {
            continue;
        };
        let Some(aggregate) = channel.get("aggregate") else {
            continue;
        };
        if !allowed.contains(&name.as_str()) {
            return Err(format!(
                "encoding.{name}.aggregate is not supported for {mark} marks (supported channels: {})",
                allowed.join(", ")
            ));
        }
        let (op, by) = match aggregate {
            Value::String(op_name) => {
                let op = AggregateOp::parse(op_name).ok_or_else(|| {
                    format!("encoding.{name}.aggregate \"{op_name}\" is not supported")
                })?;
                (op, None)
            }
            Value::Object(arg) if arg.len() == 1 => {
                let (key, by) = arg.iter().next().expect("one entry");
                let op = match key.as_str() {
                    "argmin" => AggregateOp::ArgMin,
                    "argmax" => AggregateOp::ArgMax,
                    _ => {
                        return Err(format!(
                            "encoding.{name}.aggregate object must be {{\"argmin\": field}} or {{\"argmax\": field}}"
                        ));
                    }
                };
                let by = by.as_str().ok_or_else(|| {
                    format!("encoding.{name}.aggregate.{key} must be a field name")
                })?;
                (op, Some(by.to_owned()))
            }
            _ => {
                return Err(format!(
                    "encoding.{name}.aggregate must be an operator name or {{\"argmin\" | \"argmax\": field}}"
                ));
            }
        };
        let picks_record = matches!(op, AggregateOp::ArgMin | AggregateOp::ArgMax);
        if mark == "text" && name == "color" && !picks_record {
            return Err(format!(
                "encoding.color.aggregate \"{}\" is not supported on text marks yet",
                op.name()
            ));
        }
        // A label is text whatever its type.
        let is_label = mark == "text" && (name == "text" || picks_record);
        if let Some(field_type) = channel.get("type")
            && !is_label
            && field_type.as_str() != Some("quantitative")
        {
            return Err(format!(
                "encoding.{name}.type must be \"quantitative\" when aggregate is set"
            ));
        }
        let field = match channel.get("field") {
            None | Some(Value::Null) => None,
            Some(Value::String(field)) => Some(field.clone()),
            Some(_) => return Err(format!("encoding.{name}.field must be a string")),
        };
        let mut output = match (&field, op, &by) {
            (_, AggregateOp::Count, _) => "__count".to_string(),
            (Some(field), op, Some(by)) => format!("{}_{by}_{field}", op.name()),
            (Some(field), op, _) => format!("{}_{field}", op.name()),
            (None, op, _) => {
                return Err(format!(
                    "encoding.{name}.field is required for aggregate \"{}\"",
                    op.name()
                ));
            }
        };
        // Names join their parts with `_`, so two different measures can spell the same
        // name (`argmax` by `a_b` of `c` and by `a` of `b_c`). Keep each measure its own
        // column; the same measure on two channels still shares one.
        let mut suffix = 1;
        let base = output.clone();
        while measures.iter().any(|other: &Measure| {
            other.output == output && (other.op, &other.field, &other.by) != (op, &field, &by)
        }) {
            suffix += 1;
            output = format!("{base}_{suffix}");
        }
        measures.push(Measure {
            channel: name.clone(),
            op,
            field,
            by,
            output,
        });
    }
    Ok(measures)
}

/// 後段パーサがそのチャネルの値をまとめるときの同値関係。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyRole {
    /// `category_value` による文字列カテゴリ(bar / categorical line の x・color など)。
    Category,
    /// 数値座標(point 系の x / y)。`2` と `2.0` は同じ位置。
    Number,
    /// temporal な x / y。同じ時刻を表す日付文字列・エポックミリ秒は同じ点。
    Timestamp,
    /// temporal line の color(`temporal_group`)。型を区別し、数値は f64 で比較。
    TemporalGroup,
    /// その他(detail・size など)。JSON 値そのもので比較する(数値は f64)。
    Raw,
}

/// group-by に使うチャネル定義 1 つ。同じ field を複数チャネルが参照する場合は
/// チャネルごとに別のキーを持つ(各チャネルの同値関係をすべて保つため)。
struct GroupKey {
    field: String,
    role: KeyRole,
}

fn key_role(mark: &str, path_scale: Option<super::path::PathScale>, channel: &str) -> KeyRole {
    match (mark, channel, path_scale) {
        ("line" | "area" | "trail", "x", Some(super::path::PathScale::Temporal)) => {
            return KeyRole::Timestamp;
        }
        ("line" | "area" | "trail", "x", Some(super::path::PathScale::Linear)) => {
            return KeyRole::Number;
        }
        ("line" | "area" | "trail", "color", Some(_)) => return KeyRole::TemporalGroup,
        _ => {}
    }
    match (mark, channel) {
        ("bar", "y" | "x2" | "y2" | "xOffset" | "yOffset") => KeyRole::Category,
        ("bar" | "line" | "area" | "trail", "x" | "color") => KeyRole::Category,
        // The paths of a line are told apart by the same text (`path::PathPlan`).
        ("line" | "trail", "detail") => KeyRole::Category,
        ("line" | "trail", "y") => KeyRole::Category,
        ("point" | "circle" | "square", "x" | "y") => KeyRole::Number,
        ("point" | "circle" | "square", "color" | "shape") => KeyRole::Category,
        ("text" | "tick", "x" | "y") => KeyRole::Number,
        ("arc" | "text" | "tick", "color") | ("arc", "x") => KeyRole::Category,
        ("rect", "x" | "y" | "x2" | "y2") => KeyRole::Category,
        _ => KeyRole::Raw,
    }
}

/// 後段の描画がグループを区別するチャネル。aggregate の group-by はこれらに限る。
/// bar / line / area / trail は x・color ごとに値を合算し、arc は color(無ければ x)の
/// カテゴリごとに合算する。point 系は各レコードを別の点として描くので x / y / color / size。
fn renderer_group_channels(
    mark: &str,
    encoding: &Map<String, Value>,
    horizontal: bool,
) -> &'static [&'static str] {
    match mark {
        // A ranged (binned) bar keeps both endpoints of each bar, and an end without an aggregate
        // tells the bars apart.
        "bar" if horizontal => &["x", "x2", "y", "y2", "color", "yOffset", "detail"],
        "bar" => &["x", "x2", "y", "y2", "color", "xOffset", "detail"],
        // The end of the bins on x.
        "tick" => &["x", "y", "x2", "y2", "color", "size", "opacity", "detail"],
        "line" if super::free_path::is_free(encoding) => &["x", "x2", "y", "color", "detail"],
        "line" => &["x", "x2", "color", "detail"],
        "trail" => &["x", "x2", "y", "color", "size", "detail"],
        "area" => &["x", "x2", "color"],
        "point" | "circle" | "square" => &[
            "x",
            "y",
            // The ends of the bins on x and y.
            "x2",
            "y2",
            "color",
            "size",
            "opacity",
            "fillOpacity",
            "strokeOpacity",
            "strokeWidth",
            "angle",
            "shape",
            "detail",
        ],
        "text" => &[
            "x", "y", "x2", "y2", "text", "color", "size", "opacity", "detail",
        ],
        "arc" if super::channel_field(encoding, "color").is_some() => &["color"],
        "arc" => &["x"],
        // Cells that `detail` splits are drawn over each other.
        "rect" => &["x", "y", "x2", "y2", "detail"],
        "rule" => &["x", "y", "x2", "y2", "color", "detail"],
        _ => &[],
    }
}

/// Whether `encoding.order` sorts by the field of the axis whose places are the groups.
fn is_along_group(encoding: &Map<String, Value>, mark: &str, order: &Value) -> bool {
    let is_free = matches!(mark, "line" | "trail") && super::free_path::is_free(encoding);
    let axis = encoding.get(if is_free { "y" } else { "x" });
    let field = axis.and_then(|axis| axis.get("field"));
    field.is_some() && order.get("field") == field
}

/// aggregate を持たない field チャネルを encoding 順に返す。
fn group_by_keys(
    encoding: &Map<String, Value>,
    measures: &[Measure],
    mark: &str,
    path_scale: Option<super::path::PathScale>,
) -> Vec<GroupKey> {
    let mut keys: Vec<GroupKey> = Vec::new();
    for (name, channel) in encoding {
        if measures.iter().any(|measure| &measure.channel == name) {
            continue;
        }
        // An order along the axis reads its groups, whose key knows equal dates.
        if name == "order" && is_along_group(encoding, mark, channel) {
            continue;
        }
        let definitions: Vec<&Value> = match channel {
            Value::Array(items) => items.iter().collect(),
            other => vec![other],
        };
        // The far end of a range takes its type from the near one.
        let axis = match name.as_str() {
            "x" | "x2" => "x",
            "y" | "y2" => "y",
            _ => "",
        };
        let is_ranged = match axis {
            "x" => encoding.contains_key("x2"),
            _ => encoding.contains_key("y2"),
        };
        let has_dates = match mark {
            "point" | "circle" | "square" | "rect" | "text" | "tick" => true,
            "bar" => is_ranged || super::time_bars::has_date(encoding),
            _ => false,
        };
        let position_is_temporal = has_dates
            && !axis.is_empty()
            && super::channel_type(encoding, axis) == Some("temporal");
        let is_date_on_path = matches!(mark, "line" | "trail")
            && name == "y"
            && super::channel_type(encoding, name) == Some("temporal");
        let role = if position_is_temporal || is_date_on_path {
            KeyRole::Timestamp
        } else if super::point_stack::is_placed_mark(mark)
            && matches!(
                super::channel_type(encoding, name),
                Some("nominal" | "ordinal")
            )
            && matches!(name.as_str(), "x" | "y")
        {
            // `1` and `"1"` are one category.
            KeyRole::Category
        } else {
            key_role(mark, path_scale, name)
        };
        for definition in definitions {
            if let Some(field) = definition
                .as_object()
                .and_then(|definition| definition.get("field"))
                .and_then(Value::as_str)
                && !keys
                    .iter()
                    .any(|key| key.field == field && key.role == role)
            {
                keys.push(GroupKey {
                    field: field.to_string(),
                    role,
                });
            }
        }
    }
    keys
}

/// group-by 値の同値キー。後段パーサがまとめる値どうしを同じキーにする。
#[derive(Clone, PartialEq, Eq, Hash)]
enum KeyPart {
    Undefined,
    Null,
    Number(u64),
    Timestamp(i64),
    Text(String),
    Bool(bool),
    Json(String),
}

fn key_part(value: Option<&Value>, role: KeyRole, field: &str) -> KeyPart {
    let Some(value) = value else {
        return KeyPart::Undefined;
    };
    match (role, value) {
        (_, Value::Null) => KeyPart::Null,
        (KeyRole::Category, Value::String(_) | Value::Number(_) | Value::Bool(_)) => {
            KeyPart::Text(super::category_value(value))
        }
        (KeyRole::Timestamp, Value::String(_) | Value::Number(_)) => {
            match crate::temporal::vega_millis(field, value) {
                Ok(millis) => KeyPart::Timestamp(millis),
                // The chart's own parser reports the bad date.
                Err(_) => KeyPart::Text(super::category_value(value)),
            }
        }
        (_, Value::Number(number)) if role != KeyRole::Category => match number.as_f64() {
            Some(number) => KeyPart::Number(super::canonical_number_bits(number)),
            None => KeyPart::Json(number.to_string()),
        },
        (_, Value::String(text)) => KeyPart::Text(text.clone()),
        (_, Value::Bool(flag)) => KeyPart::Bool(*flag),
        // 配列・object は JSON 表現で区別する(後段でエラーになる)。
        (_, other) => KeyPart::Json(other.to_string()),
    }
}

/// A field that no record has is a likely typo, not a missing value.
fn reject_unknown_fields(
    records: &[&Map<String, Value>],
    measures: &[Measure],
) -> Result<(), String> {
    for measure in measures.iter().filter(|m| !m.op.accepts_any_value()) {
        for field in [&measure.field, &measure.by].into_iter().flatten() {
            if !records.is_empty() && records.iter().all(|record| !record.contains_key(field)) {
                return Err(format!(
                    "encoding.{}.aggregate: フィールド {} が見つかりません(typo?)",
                    measure.channel,
                    crate::temporal::bounded_error_fragment(field)
                ));
            }
        }
    }
    Ok(())
}

fn aggregate_records(
    records: &[&Map<String, Value>],
    group_keys: &[GroupKey],
    measures: &[Measure],
) -> Result<Vec<Value>, String> {
    // Each record falls in one group, and every ci0 / ci1 measure bootstraps its group's
    // values, so this bounds the whole bootstrap work before any of it runs.
    let ci_measures = measures
        .iter()
        .filter(|measure| matches!(measure.op, AggregateOp::Ci0 | AggregateOp::Ci1))
        .count();
    if ci_measures > 0 {
        super::super::vegalite_error::validate_bootstrap_budget(
            records.len().saturating_mul(ci_measures),
        )?;
    }
    let mut group_index: HashMap<Vec<KeyPart>, usize> = HashMap::new();
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for (record_index, record) in records.iter().enumerate() {
        let key = group_keys
            .iter()
            .map(|key| key_part(record.get(&key.field), key.role, &key.field))
            .collect::<Vec<_>>();
        let index = *group_index.entry(key).or_insert_with(|| {
            // 代表値は first-seen レコードの元の値(後段の表示ラベルは従来どおり)。
            groups.push((record_index, Vec::new()));
            groups.len() - 1
        });
        groups[index].1.push(record_index);
    }

    let mut output = Vec::with_capacity(groups.len());
    for (first, members) in groups {
        let mut row = Map::new();
        for key in group_keys {
            // A group of records without the field has no such value either.
            if let Some(value) = records[first].get(&key.field) {
                row.insert(key.field.clone(), value.clone());
            }
        }
        for measure in measures {
            let value = evaluate(measure, records, &members)?;
            row.insert(measure.output.clone(), value);
        }
        output.push(Value::Object(row));
    }
    Ok(output)
}

fn evaluate(
    measure: &Measure,
    records: &[&Map<String, Value>],
    members: &[usize],
) -> Result<Value, String> {
    let channel = &measure.channel;
    let op = measure.op;
    if op == AggregateOp::Count {
        return Ok(Value::from(members.len() as u64));
    }
    let field = measure
        .field
        .as_deref()
        .expect("non-count measures require a field");
    if let Some(by) = measure.by.as_deref() {
        return arg_extreme(measure, records, members, field, by);
    }
    let raw = members
        .iter()
        .map(|&index| records[index].get(field).unwrap_or(&Value::Null));

    if op.accepts_any_value() {
        let count = match op {
            AggregateOp::Valid => raw.filter(|value| !value.is_null()).count(),
            AggregateOp::Missing => raw.filter(|value| value.is_null()).count(),
            AggregateOp::Distinct => raw
                .map(|value| key_part(Some(value), KeyRole::Raw, field))
                .collect::<HashSet<_>>()
                .len(),
            _ => unreachable!("only counting operators accept any value"),
        };
        return Ok(Value::from(count as u64));
    }

    let mut numbers = Vec::with_capacity(members.len());
    for value in raw {
        match value {
            Value::Null => {}
            Value::Number(number) => match number.as_f64() {
                Some(number) if number.is_finite() => numbers.push(number),
                _ => {
                    return Err(format!(
                        "encoding.{channel}.aggregate \"{}\" requires finite numbers in field {field}",
                        op.name()
                    ));
                }
            },
            _ => {
                return Err(format!(
                    "encoding.{channel}.aggregate \"{}\" requires numeric values in field {field}",
                    op.name()
                ));
            }
        }
    }

    // A group without enough valid values has no result, which is one more missing value.
    let Some(result) = numeric_aggregate(op, &mut numbers) else {
        return Ok(if channel == "text" {
            // A label shows what the missing number is in Vega.
            Value::from("NaN")
        } else {
            Value::Null
        });
    };
    let number = Number::from_f64(result)
        .filter(|_| result.is_finite())
        .ok_or_else(|| {
            format!(
                "encoding.{channel}.aggregate \"{}\" result must be finite",
                op.name()
            )
        })?;
    Ok(Value::Number(number))
}

/// `argmin` / `argmax`: the channel field of the first record whose `by` value is
/// the smallest / largest number in the group (Vega keeps the first extreme).
fn arg_extreme(
    measure: &Measure,
    records: &[&Map<String, Value>],
    members: &[usize],
    field: &str,
    by: &str,
) -> Result<Value, String> {
    let channel = &measure.channel;
    let op = measure.op.name();
    let mut best: Option<(f64, usize)> = None;
    for &index in members {
        let rank = match records[index].get(by) {
            None | Some(Value::Null) => continue,
            Some(Value::Number(number)) => number.as_f64().filter(|number| number.is_finite()),
            Some(_) => None,
        }
        .ok_or_else(|| {
            format!("encoding.{channel}.aggregate \"{op}\" requires finite numbers in field {by}")
        })?;
        let better = best.is_none_or(|(current, _)| match measure.op {
            AggregateOp::ArgMin => rank < current,
            _ => rank > current,
        });
        if better {
            best = Some((rank, index));
        }
    }
    let Some((_, index)) = best else {
        return Ok(Value::Null);
    };
    Ok(records[index].get(field).cloned().unwrap_or(Value::Null))
}

/// 数値集計。値が足りず結果が未定義(Vega の undefined)なら `None`。
fn numeric_aggregate(op: AggregateOp, values: &mut [f64]) -> Option<f64> {
    match op {
        // Vega: a sum or product without a valid value is undefined.
        AggregateOp::Sum | AggregateOp::Product if values.is_empty() => None,
        AggregateOp::Sum => Some(values.iter().sum()),
        AggregateOp::Mean | AggregateOp::Average => mean(values),
        AggregateOp::Min => values.iter().copied().reduce(f64::min),
        AggregateOp::Max => values.iter().copied().reduce(f64::max),
        AggregateOp::Median => quantile(values, 0.5),
        AggregateOp::Q1 => quantile(values, 0.25),
        AggregateOp::Q3 => quantile(values, 0.75),
        AggregateOp::Variance => variance(values, true),
        AggregateOp::VarianceP => variance(values, false),
        AggregateOp::Stdev => stdev(values, true),
        AggregateOp::StdevP => stdev(values, false),
        // Vega: sqrt(sample variance / n), undefined below two values.
        AggregateOp::Stderr => stderr(values),
        AggregateOp::Product => Some(values.iter().product()),
        AggregateOp::Ci0 => bootstrap_ci(values).map(|(lower, _)| lower),
        AggregateOp::Ci1 => bootstrap_ci(values).map(|(_, upper)| upper),
        AggregateOp::Count
        | AggregateOp::Valid
        | AggregateOp::Missing
        | AggregateOp::Distinct
        | AggregateOp::ArgMin
        | AggregateOp::ArgMax => None,
    }
}

/// Vega's 95% bootstrap confidence interval of the mean: 1000 resamples with
/// replacement, then the 2.5% and 97.5% quantiles of the resampled means. Vega draws
/// from `Math.random`; this uses a fixed-seed generator so renders are reproducible.
pub(super) fn bootstrap_ci(values: &[f64]) -> Option<(f64, f64)> {
    const SAMPLES: usize = 1000;
    const ALPHA: f64 = 0.05;
    let n = values.len();
    if n == 0 {
        return None;
    }
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut means = Vec::with_capacity(SAMPLES);
    let mut sample = vec![0.0; n];
    for _ in 0..SAMPLES {
        for slot in &mut sample {
            // splitmix64
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            *slot = values[(z % n as u64) as usize];
        }
        means.push(mean(&sample)?);
    }
    Some((
        quantile(&mut means, ALPHA / 2.0)?,
        quantile(&mut means, 1.0 - ALPHA / 2.0)?,
    ))
}

/// d3 / Vega と同じ R-7 補間の分位点。
fn quantile(values: &mut [f64], p: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let h = (values.len() - 1) as f64 * p;
    let lo = h.floor() as usize;
    let hi = (lo + 1).min(values.len() - 1);
    let t = h - lo as f64;
    let (a, b) = (values[lo], values[hi]);
    let delta = b - a;
    if delta.is_finite() {
        Some(a + t * delta)
    } else {
        // 両端が有限でも差が overflow する(例: -MAX と MAX)ときは重み付き和で補間する。
        Some(a * (1.0 - t) + b * t)
    }
}

/// 平均。和が overflow する大きな有限値でも、先に n で割って有限な平均を得る。
fn mean(values: &[f64]) -> Option<f64> {
    let n = values.len();
    if n == 0 {
        return None;
    }
    let sum = values.iter().sum::<f64>();
    if sum.is_finite() {
        return Some(sum / n as f64);
    }
    // 和が overflow したら最大絶対値で正規化して平均し、最後に戻す(各 v/n の丸め上げでも溢れない)。
    let scale = values.iter().fold(0.0_f64, |acc, v| acc.max(v.abs()));
    if scale == 0.0 || !scale.is_finite() {
        return Some(sum / n as f64);
    }
    let normalized = values.iter().map(|value| value / scale).sum::<f64>() / n as f64;
    Some(normalized * scale)
}

/// 分散のもとになる値。二乗和が正規の有限値なら `Direct(分散)` を返す。
/// overflow / underflow するなら、入力を最大絶対値 `value_scale` で割った空間で偏差を作り、
/// その最大偏差 `deviation_scale` でさらに正規化した `Scaled` を返す
/// (分散 = normalized * deviation_scale² * value_scale²)。
/// `sample` は不偏分散(n-1)で n < 2 は未定義、母分散は n < 1 で未定義。
enum Spread {
    Direct(f64),
    Scaled {
        value_scale: f64,
        deviation_scale: f64,
        normalized: f64,
    },
}

fn spread(values: &[f64], sample: bool) -> Option<Spread> {
    let n = values.len();
    let denominator = if sample { n.checked_sub(1)? } else { n };
    if denominator == 0 {
        return None;
    }
    // 全値が同じなら散らばりは 0。極値で平均が丸めにより overflow しても 0 を返す。
    if values.iter().all(|v| *v == values[0]) {
        return Some(Spread::Direct(0.0));
    }
    let center = mean(values)?;
    let mut squared = 0.0_f64;
    let mut drift = 0.0_f64;
    let mut all_equal = true;
    for value in values {
        let deviation = value - center;
        squared += deviation * deviation;
        drift += deviation;
        all_equal &= deviation == 0.0;
    }
    // 補正付き二パス法: 丸めた平均のずれ (Σd)²/n を差し引き、大きなオフセットでも散らばりを過大評価しない。
    if squared.is_finite() && drift.is_finite() {
        squared = (squared - drift * (drift / n as f64)).max(0.0);
    }
    if squared.is_normal() || all_equal {
        return Some(Spread::Direct(squared / denominator as f64));
    }
    // 二乗和(や偏差そのもの)が overflow / underflow しても結果は表現できることがあるため、
    // 入力を最大絶対値以下の 2 の冪で割ってから偏差を作り、さらに最大偏差で正規化する。
    // 2 の冪で割るので仮数は丸められず、値どうしの小さな差も失われない。
    let value_scale = power_of_two_floor(values.iter().fold(0.0_f64, |acc, v| acc.max(v.abs())));
    if value_scale == 0.0 || !value_scale.is_finite() {
        return Some(Spread::Direct(squared / denominator as f64));
    }
    let scaled = values.iter().map(|v| v / value_scale).collect::<Vec<_>>();
    let scaled_mean = mean(&scaled)?;
    let deviations = scaled.iter().map(|v| v - scaled_mean).collect::<Vec<_>>();
    let deviation_scale =
        power_of_two_floor(deviations.iter().fold(0.0_f64, |acc, d| acc.max(d.abs())));
    if deviation_scale == 0.0 || !deviation_scale.is_finite() {
        return Some(Spread::Direct(squared / denominator as f64));
    }
    let unit = deviations.iter().map(|d| d / deviation_scale);
    let normalized_drift = unit.clone().sum::<f64>();
    let normalized = (unit.map(|u| u * u).sum::<f64>()
        - normalized_drift * (normalized_drift / n as f64))
        .max(0.0)
        / denominator as f64;
    Some(Spread::Scaled {
        value_scale,
        deviation_scale,
        normalized,
    })
}

/// `x` 以下で最大の 2 の冪(`x` が subnormal なら `f64::MIN_POSITIVE`)。
/// 0・非有限値はそのまま返す。この値で割っても仮数は変わらない。
fn power_of_two_floor(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let exponent_bits = x.abs().to_bits() & 0x7ff0_0000_0000_0000;
    if exponent_bits == 0 {
        f64::MIN_POSITIVE
    } else {
        f64::from_bits(exponent_bits)
    }
}

fn variance(values: &[f64], sample: bool) -> Option<f64> {
    Some(match spread(values, sample)? {
        Spread::Direct(variance) => variance,
        Spread::Scaled {
            value_scale,
            deviation_scale,
            normalized,
        } => normalized * deviation_scale * deviation_scale * value_scale * value_scale,
    })
}

/// 標準偏差。分散や偏差が表現範囲外でも、正規化空間で平方根を取ってから scale を戻す。
fn stdev(values: &[f64], sample: bool) -> Option<f64> {
    Some(match spread(values, sample)? {
        Spread::Direct(variance) => variance.sqrt(),
        Spread::Scaled {
            value_scale,
            deviation_scale,
            normalized,
        } => normalized.sqrt() * deviation_scale * value_scale,
    })
}

/// Standard error of the mean, sqrt(sample variance / n). The division happens in the
/// normalized space, so a finite result survives a sample deviation that overflows.
fn stderr(values: &[f64]) -> Option<f64> {
    let n = values.len() as f64;
    Some(match spread(values, true)? {
        Spread::Direct(variance) => (variance / n).sqrt(),
        Spread::Scaled {
            value_scale,
            deviation_scale,
            normalized,
        } => (normalized / n).sqrt() * deviation_scale * value_scale,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stderr_survives_an_overflowing_sample_deviation() {
        let values = [-1.7e308, 1.7e308, 1.7e308];
        assert!(!stdev(&values, true).unwrap().is_finite());
        let error = stderr(&values).unwrap();
        assert!(error.is_finite(), "{error}");
        assert!((error / 1.133e308 - 1.0).abs() < 1e-3, "{error}");
        assert_eq!(stderr(&[1.0, 3.0]), Some(1.0));
    }

    #[test]
    fn a_bar_aggregated_against_its_orientation_is_rejected() {
        let spec = |mark: Value, y_type: &str| {
            json!({
                "mark": mark,
                "data": {"values": [{"a": 1, "b": 2}, {"a": 1, "b": 4}, {"a": 2, "b": 9}]},
                "encoding": {
                    "x": {"field": "b", "type": "quantitative", "aggregate": "sum"},
                    "y": {"field": "a", "type": y_type}
                }
            })
        };
        let vertical = json!({"type": "bar", "orient": "vertical"});
        let error = apply(spec(vertical, "nominal")).unwrap_err();
        assert!(error.contains("aggregating encoding.x"), "{error}");
        assert!(apply(spec(json!("bar"), "quantitative")).is_err());
        assert!(apply(spec(json!("bar"), "nominal")).is_ok());
        let horizontal = json!({"type": "bar", "orient": "horizontal"});
        assert!(apply(spec(horizontal, "quantitative")).is_ok());
    }

    #[test]
    fn a_horizontal_bar_sorts_by_its_aggregated_x_despite_nulls() {
        let spec = json!({
            "mark": "bar",
            "data": {"values": [
                {"c": "A", "v": 1}, {"c": "A", "v": 100}, {"c": "A", "v": null}, {"c": "B", "v": 2}
            ]},
            "encoding": {
                "x": {"field": "v", "aggregate": "sum"},
                "y": {"field": "c", "type": "nominal", "sort": {"field": "v", "order": "descending"}}
            }
        });
        // Nothing splits the bars, so the default `op` is `min`: A=1 < B=2.
        let out = apply(spec).unwrap();
        assert_eq!(out["encoding"]["y"]["sort"], json!(["B", "A"]), "{out}");
    }

    fn apply(spec: Value) -> Result<Value, String> {
        let mut spec = spec;
        apply_encoding_aggregate(spec.as_object_mut().unwrap(), usize::MAX)?;
        Ok(spec)
    }

    #[test]
    fn spec_without_aggregate_is_unchanged() {
        let spec = json!({
            "mark": "bar",
            "data": {"values": [{"a": "x", "b": 1}, {"a": "x", "b": 2}]},
            "encoding": {"x": {"field": "a"}, "y": {"field": "b"}}
        });
        assert_eq!(apply(spec.clone()).unwrap(), spec);
    }

    #[test]
    fn count_groups_by_other_fields_in_first_seen_order() {
        let spec = apply(json!({
            "mark": "bar",
            "data": {"values": [{"a": "q"}, {"a": "p"}, {"a": "q"}, {"a": "q"}]},
            "encoding": {
                "x": {"field": "a", "type": "nominal"},
                "y": {"aggregate": "count", "type": "quantitative"}
            }
        }))
        .unwrap();
        assert_eq!(
            spec["data"]["values"],
            json!([{"a": "q", "__count": 3}, {"a": "p", "__count": 1}])
        );
        assert_eq!(
            spec["encoding"]["y"],
            json!({"field": "__count", "type": "quantitative"})
        );
    }

    #[test]
    fn numeric_operators_follow_vega_semantics() {
        let values = [3.0, 1.0, 4.0, 1.0, 5.0];
        let check = |op: &str, expected: f64| {
            let mut numbers = values.to_vec();
            let actual = numeric_aggregate(AggregateOp::parse(op).unwrap(), &mut numbers).unwrap();
            assert!((actual - expected).abs() < 1e-12, "{op}: {actual}");
        };
        check("sum", 14.0);
        check("mean", 2.8);
        check("average", 2.8);
        check("median", 3.0);
        check("q1", 1.0);
        check("q3", 4.0);
        check("min", 1.0);
        check("max", 5.0);
        check("variance", 3.2);
        check("variancep", 2.56);
        check("stdev", 3.2_f64.sqrt());
        check("stdevp", 2.56_f64.sqrt());
        check("stderr", (3.2_f64 / 5.0).sqrt());
        check("product", 60.0);
    }

    #[test]
    fn product_and_stderr_need_values_like_vega() {
        assert_eq!(numeric_aggregate(AggregateOp::Product, &mut []), None);
        assert_eq!(numeric_aggregate(AggregateOp::Stderr, &mut [2.0]), None);
    }

    #[test]
    fn ci_aggregates_reject_bootstrap_work_over_the_budget() {
        let values = |count: usize| {
            (0..count)
                .map(|index| json!({"a": index % 7, "b": index}))
                .collect::<Vec<_>>()
        };
        let spec = |count: usize, y: Value| {
            json!({
                "mark": "bar",
                "data": {"values": values(count)},
                "encoding": {"x": {"field": "a"}, "y": y}
            })
        };
        let ci0 = json!({"field": "b", "aggregate": "ci0"});
        assert!(apply(spec(10_000, ci0.clone())).is_ok());
        let error = apply(spec(10_001, ci0)).unwrap_err();
        assert!(error.contains("bootstrap draw budget"), "{error}");
        let sum = json!({"field": "b", "aggregate": "sum"});
        assert!(apply(spec(10_001, sum)).is_ok());
    }

    #[test]
    fn bootstrap_ci_brackets_the_mean_and_is_reproducible() {
        let values = [3.0, 1.0, 4.0, 1.0, 5.0, 9.0, 2.0, 6.0];
        let (lower, upper) = bootstrap_ci(&values).unwrap();
        assert!((1.0..3.875).contains(&lower) && upper > 3.875 && upper <= 9.0);
        assert_eq!(bootstrap_ci(&values), Some((lower, upper)));
        assert_eq!(bootstrap_ci(&[7.0]), Some((7.0, 7.0)));
        assert_eq!(bootstrap_ci(&[]), None);
    }

    #[test]
    fn arg_extremes_with_colliding_names_keep_separate_columns() {
        let spec = json!({
            "mark": "point",
            "data": {"values": [
                {"g": "p", "a": 1, "a_b": 5, "b_c": 200, "c": 10},
                {"g": "p", "a": 9, "a_b": 1, "b_c": 300, "c": 20}
            ]},
            "encoding": {
                "color": {"field": "g", "type": "nominal"},
                "x": {"field": "c", "type": "quantitative", "aggregate": {"argmax": "a_b"}},
                "y": {"field": "b_c", "type": "quantitative", "aggregate": {"argmax": "a"}}
            }
        });
        let out = apply(spec).unwrap();
        let x = out["encoding"]["x"]["field"].as_str().unwrap().to_owned();
        let y = out["encoding"]["y"]["field"].as_str().unwrap().to_owned();
        assert_ne!(x, y);
        let row = &out["data"]["values"][0];
        assert_eq!((&row[&x], &row[&y]), (&json!(10), &json!(300)), "{out}");
    }

    #[test]
    fn argmin_and_argmax_pick_the_first_extreme_record() {
        let spec = json!({
            "mark": "bar",
            "data": {"values": [
                {"a": "x", "b": 1, "w": 5}, {"a": "x", "b": 2, "w": 9},
                {"a": "x", "b": 3, "w": 9}, {"a": "x", "b": 4, "w": 1},
                {"a": "x", "b": 5, "w": null}
            ]},
            "encoding": {"x": {"field": "a"}, "y": {"field": "b", "aggregate": {"argmax": "w"}}}
        });
        let out = apply(spec.clone()).unwrap();
        assert_eq!(out["encoding"]["y"]["field"], "argmax_w_b");
        assert_eq!(out["data"]["values"], json!([{"a": "x", "argmax_w_b": 2}]));
        let mut min = spec;
        min["encoding"]["y"]["aggregate"] = json!({"argmin": "w"});
        let out = apply(min).unwrap();
        assert_eq!(out["data"]["values"], json!([{"a": "x", "argmin_w_b": 4}]));
        for aggregate in [
            json!({"argmax": 3}),
            json!({"argmedian": "w"}),
            json!({"argmin": "w", "argmax": "w"}),
        ] {
            let spec = json!({
                "mark": "bar", "data": {"values": [{"a": "x", "b": 1, "w": 1}]},
                "encoding": {"x": {"field": "a"}, "y": {"field": "b", "aggregate": aggregate}}
            });
            assert!(apply(spec).is_err(), "{aggregate}");
        }
    }

    #[test]
    fn horizontal_bars_aggregate_x_by_y_and_offsets() {
        let out = apply(json!({
            "mark": "bar",
            "data": {"values": [
                {"a": "p", "g": "u", "b": 1}, {"a": "p", "g": "v", "b": 2},
                {"a": "p", "g": "u", "b": 3}, {"a": "q", "g": "u", "b": 4}
            ]},
            "encoding": {
                "y": {"field": "a", "type": "nominal"},
                "yOffset": {"field": "g"},
                "x": {"field": "b", "aggregate": "sum"}
            }
        }))
        .unwrap();
        assert_eq!(
            out["data"]["values"],
            json!([
                {"a": "p", "g": "u", "sum_b": 4.0},
                {"a": "p", "g": "v", "sum_b": 2.0},
                {"a": "q", "g": "u", "sum_b": 4.0}
            ])
        );
    }

    #[test]
    fn quantiles_interpolate_between_values() {
        let mut values = vec![1.0, 2.0, 3.0, 4.0];
        assert_eq!(quantile(&mut values, 0.5), Some(2.5));
        assert_eq!(quantile(&mut values, 0.25), Some(1.75));
    }

    #[test]
    fn counting_operators_accept_any_values() {
        let spec = apply(json!({
            "mark": "bar",
            "data": {"values": [
                {"g": "a", "v": "x"}, {"g": "a", "v": null}, {"g": "a", "v": "x"}, {"g": "a"}
            ]},
            "encoding": {"x": {"field": "g"}, "y": {"field": "v", "aggregate": "valid"}}
        }))
        .unwrap();
        assert_eq!(spec["data"]["values"][0]["valid_v"], json!(2));
        for (op, expected) in [("missing", 2), ("distinct", 2)] {
            let spec = apply(json!({
                "mark": "bar",
                "data": {"values": [
                    {"g": "a", "v": "x"}, {"g": "a", "v": null}, {"g": "a", "v": "x"}, {"g": "a"}
                ]},
                "encoding": {"x": {"field": "g"}, "y": {"field": "v", "aggregate": op}}
            }))
            .unwrap();
            assert_eq!(
                spec["data"]["values"][0][format!("{op}_v")],
                json!(expected),
                "{op}"
            );
        }
    }

    #[test]
    fn mean_ignores_nulls_and_groups_by_color() {
        let spec = apply(json!({
            "mark": "line",
            "data": {"values": [
                {"x": "a", "c": "s", "v": 1}, {"x": "a", "c": "s", "v": 3},
                {"x": "a", "c": "t", "v": null}, {"x": "a", "c": "t", "v": 10}
            ]},
            "encoding": {
                "x": {"field": "x"},
                "y": {"field": "v", "aggregate": "mean"},
                "color": {"field": "c"}
            }
        }))
        .unwrap();
        assert_eq!(
            spec["data"]["values"],
            json!([
                {"x": "a", "c": "s", "mean_v": 2.0},
                {"x": "a", "c": "t", "mean_v": 10.0}
            ])
        );
    }

    #[test]
    fn rejects_unsupported_operator_channel_and_values() {
        let base = |encoding: Value, values: Value| json!({"mark": "bar", "data": {"values": values}, "encoding": encoding});
        let rows = json!([{"a": "x", "b": 1}]);
        let cases = [
            (
                base(
                    json!({"x": {"field": "a"}, "y": {"field": "b", "aggregate": "argmax"}}),
                    rows.clone(),
                ),
                "encoding.y.aggregate \"argmax\" is not supported",
            ),
            (
                base(
                    json!({"x": {"field": "a", "aggregate": "count"}, "y": {"field": "b", "aggregate": "sum"}}),
                    rows.clone(),
                ),
                "encoding.x.aggregate is not supported for bar marks (supported channels: y, y2, \
                  color, opacity, fillOpacity)",
            ),
            (
                base(
                    json!({"x": {"field": "a"}, "y": {"aggregate": "sum"}}),
                    rows.clone(),
                ),
                "encoding.y.field is required for aggregate \"sum\"",
            ),
            (
                base(
                    json!({"x": {"field": "a"}, "y": {"field": "b", "aggregate": "sum", "type": "nominal"}}),
                    rows.clone(),
                ),
                "encoding.y.type must be \"quantitative\" when aggregate is set",
            ),
            (
                base(
                    json!({"x": {"field": "a"}, "y": {"field": "b", "aggregate": "sum"}}),
                    json!([{"a": "x", "b": "1"}]),
                ),
                "encoding.y.aggregate \"sum\" requires numeric values in field b",
            ),
            (
                base(
                    json!({"x": {"field": "sum_b"}, "y": {"field": "b", "aggregate": "sum"}}),
                    rows.clone(),
                ),
                "encoding.y.aggregate output field sum_b collides with a group-by field",
            ),
        ];
        for (spec, expected) in cases {
            assert_eq!(apply(spec).unwrap_err(), expected);
        }
    }

    #[test]
    fn a_group_without_valid_values_has_no_result_like_vega() {
        for op in ["sum", "mean", "min", "median", "product", "stdev"] {
            let spec = apply(json!({
                "mark": "bar",
                "data": {"values": [{"a": "x", "b": null}, {"a": "x"}]},
                "encoding": {"x": {"field": "a"}, "y": {"field": "b", "aggregate": op}}
            }))
            .unwrap();
            let row = &spec["data"]["values"][0];
            assert_eq!(row[format!("{op}_b")], json!(null), "{op}");
        }
    }

    #[test]
    fn group_keys_follow_downstream_equivalence() {
        let spec = apply(json!({
            "mark": "line",
            "data": {"values": [
                {"t": "2026-07-01T19:00:00Z", "c": 2, "v": 2},
                {"t": "2026-07-02T04:00:00+09:00", "c": 2.0, "v": 3}
            ]},
            "encoding": {
                "x": {"field": "t", "type": "temporal"},
                "y": {"field": "v", "aggregate": "mean"},
                "color": {"field": "c"}
            }
        }))
        .unwrap();
        assert_eq!(
            spec["data"]["values"],
            json!([{"t": "2026-07-01T19:00:00Z", "c": 2, "mean_v": 2.5}])
        );
    }

    #[test]
    fn ranged_marks_group_equal_dates() {
        let spec = apply(json!({
            "mark": "rect",
            "data": {"values": [
                {"s": "2020-01-01", "e": "2020-01-02", "g": "a"},
                {"s": "2020-01-01T00:00:00Z", "e": "2020-01-02T00:00:00Z", "g": "a"}
            ]},
            "encoding": {
                "x": {"field": "s", "type": "temporal"},
                "x2": {"field": "e"},
                "y": {"field": "g", "type": "nominal"},
                "color": {"aggregate": "count"}
            }
        }))
        .unwrap();
        let rows = spec["data"]["values"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["s"], "2020-01-01");
    }

    #[test]
    fn category_keys_match_downstream_category_labels() {
        // 後段の category_value は true と "true" を同じカテゴリにする。
        let spec = apply(json!({
            "mark": "bar",
            "data": {"values": [
                {"x": "a", "c": true, "v": 2}, {"x": "a", "c": "true", "v": 6}
            ]},
            "encoding": {
                "x": {"field": "x"},
                "y": {"field": "v", "aggregate": "mean"},
                "color": {"field": "c"}
            }
        }))
        .unwrap();
        assert_eq!(
            spec["data"]["values"],
            json!([{"x": "a", "c": true, "mean_v": 4.0}])
        );
    }

    #[test]
    fn field_shared_by_temporal_x_and_color_keeps_color_identity() {
        let spec = apply(json!({
            "mark": "line",
            "data": {"values": [
                {"t": "2026-07-01T19:00:00Z", "v": 2},
                {"t": "2026-07-02T04:00:00+09:00", "v": 3}
            ]},
            "encoding": {
                "x": {"field": "t", "type": "temporal"},
                "y": {"field": "v", "aggregate": "mean"},
                "color": {"field": "t"}
            }
        }))
        .unwrap();
        assert_eq!(spec["data"]["values"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn mean_and_quantiles_stay_finite_for_large_finite_values() {
        let mut values = vec![f64::MAX, f64::MAX];
        assert_eq!(
            numeric_aggregate(AggregateOp::Mean, &mut values),
            Some(f64::MAX)
        );
        let mut values = vec![-f64::MAX, f64::MAX];
        assert_eq!(
            numeric_aggregate(AggregateOp::Median, &mut values),
            Some(0.0)
        );
    }

    #[test]
    fn trail_groups_an_aggregate_by_its_size() {
        let spec = apply(json!({
            "mark": "trail",
            "data": {"values": [
                {"x": "a", "v": 2, "s": 1}, {"x": "a", "v": 4, "s": 1}, {"x": "a", "v": 3, "s": 2}
            ]},
            "encoding": {
                "x": {"field": "x"},
                "y": {"field": "v", "aggregate": "mean"},
                "size": {"field": "s"}
            }
        }))
        .unwrap();
        assert_eq!(spec["data"]["values"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn arc_rejects_fallback_channels_the_pie_ignores() {
        for extra in ["x", "y"] {
            let mut spec = json!({
                "mark": "arc",
                "data": {"values": [{"c": "A", "u": "p", "v": 2}, {"c": "A", "u": "q", "v": 3}]},
                "encoding": {
                    "theta": {"field": "v", "aggregate": "mean"},
                    "color": {"field": "c"}
                }
            });
            spec["encoding"][extra] = json!({"field": "u"});
            assert_eq!(
                apply(spec).unwrap_err(),
                format!("encoding.{extra}.field cannot be combined with aggregate on arc marks")
            );
        }
    }

    #[test]
    fn rejects_record_counts_over_the_limit_before_aggregating() {
        let mut spec = json!({
            "mark": "bar",
            "data": {"values": [{"a": "x"}, {"a": "x"}, {"a": "x"}]},
            "encoding": {"x": {"field": "a"}, "y": {"aggregate": "count"}}
        });
        let error = apply_encoding_aggregate(spec.as_object_mut().unwrap(), 2).unwrap_err();
        assert_eq!(
            error,
            "aggregate record count 3 exceeds max_total_data_points limit 2 (pre-aggregation)"
        );
    }

    #[test]
    fn cells_of_a_heatmap_group_by_both_positions() {
        let spec = json!({
            "mark": "rect",
            "data": {"values": [
                {"a": "x", "b": "y"}, {"a": "x", "b": "z"}, {"a": "x", "b": "y"}
            ]},
            "encoding": {
                "x": {"field": "a"}, "y": {"field": "b"}, "color": {"aggregate": "count"}
            }
        });
        let spec = apply(spec).unwrap();
        assert_eq!(
            spec["data"]["values"],
            json!([{"a": "x", "b": "y", "__count": 2}, {"a": "x", "b": "z", "__count": 1}])
        );
        assert_eq!(
            spec["encoding"]["color"],
            json!({"field": "__count", "type": "quantitative"})
        );
    }

    #[test]
    fn population_variance_survives_intermediate_square_overflow() {
        let values = [1e154, -1e154];
        let variance = variance(&values, false).unwrap();
        assert!(variance.is_finite());
        assert!((variance / 1e308 - 1.0).abs() < 1e-12);
        let stdev = variance.sqrt();
        assert!((stdev / 1e154 - 1.0).abs() < 1e-12);
        assert_eq!(super::variance(&[1.0, 2.0, 3.0, 4.0], false), Some(1.25));
        assert_eq!(super::variance(&[5.0], true), None);
    }

    #[test]
    fn stdev_survives_unrepresentable_variance() {
        let big = stdev(&[1e200, -1e200], false).unwrap();
        assert!((big / 1e200 - 1.0).abs() < 1e-12, "{big}");
        let tiny = stdev(&[1e-200, -1e-200], false).unwrap();
        assert!((tiny / 1e-200 - 1.0).abs() < 1e-12, "{tiny}");
        let sample = stdev(&[1e200, -1e200], true).unwrap();
        assert!(
            (sample / (2.0_f64.sqrt() * 1e200) - 1.0).abs() < 1e-12,
            "{sample}"
        );
        assert_eq!(
            stdev(&[1.0, 2.0, 3.0, 4.0, 5.0], true),
            Some(2.5_f64.sqrt())
        );
        assert_eq!(stdev(&[5.0], true), None);
        assert_eq!(stdev(&[3.0, 3.0, 3.0], false), Some(0.0));
        let extremes = [f64::MAX; 3];
        assert_eq!(mean(&extremes), Some(f64::MAX));
        assert_eq!(stdev(&extremes, false), Some(0.0));
        assert_eq!(stdev(&extremes, true), Some(0.0));
        assert_eq!(variance(&extremes, false), Some(0.0));
        assert_eq!(variance(&extremes, true), Some(0.0));
        assert_eq!(stdev(&[1e200; 7], false), Some(0.0));
        assert_eq!(stdev(&[1e20; 100], false), Some(0.0));
        // 大きなオフセット上の小さな散らばりも、丸めた平均に引きずられず求まる。
        let mut offset = vec![1e20; 50];
        offset.extend([1e20 + 16384.0; 50]);
        let spread = stdev(&offset, false).unwrap();
        assert!((spread / 8192.0 - 1.0).abs() < 1e-9, "{spread}");
        // 偏差そのものが overflow しても、有限な母標準偏差は返す。
        let wide = stdev(&[-1.7e308, 1.7e308, 1.7e308], false).unwrap();
        let expected = 1.7e308 * (8.0_f64 / 9.0).sqrt();
        assert!((wide / expected - 1.0).abs() < 1e-12, "{wide}");
        // 標本標準偏差は f64 の範囲を超えるので非有限になる(evaluate がエラーにする)。
        assert!(
            !stdev(&[-1.7e308, 1.7e308, 1.7e308], true)
                .unwrap()
                .is_finite()
        );
    }

    #[test]
    fn spread_keeps_small_differences_between_large_values() {
        let values = [1e170, 1.0000000000000002e170];
        let stdevp = stdev(&values, false).unwrap();
        let variancep = variance(&values, false).unwrap();
        assert!(
            (stdevp / 6.703903964971299e153 - 1.0).abs() < 1e-12,
            "{stdevp}"
        );
        assert!(
            (variancep / 4.49423283715579e307 - 1.0).abs() < 1e-12,
            "{variancep}"
        );
    }

    #[test]
    fn a_size_field_of_circles_splits_the_groups() {
        let spec = apply(json!({
            "mark": "circle",
            "data": {"values": [{"x": 1, "v": 2, "s": 1}, {"x": 1, "v": 6, "s": 2}]},
            "encoding": {
                "x": {"field": "x", "type": "quantitative"},
                "y": {"field": "v", "type": "quantitative", "aggregate": "mean"},
                "size": {"field": "s", "type": "quantitative"}
            }
        }))
        .unwrap();
        assert_eq!(
            spec["data"]["values"],
            json!([{"x": 1, "s": 1, "mean_v": 2.0}, {"x": 1, "s": 2, "mean_v": 6.0}])
        );
    }
}
