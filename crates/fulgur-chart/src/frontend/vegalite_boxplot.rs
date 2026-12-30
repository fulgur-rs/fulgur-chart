use crate::frontend::vegalite::mark::{DEFAULT_SYMBOL_OPACITY, DEFAULT_SYMBOL_STROKE_WIDTH};
use crate::frontend::vegalite_error::type7_quantile;
use crate::ir::*;
use crate::palette::{VEGALITE_PALETTE, vegalite_theme};
use serde_json::{Map, Value};
use std::collections::HashMap;

use super::vegalite::CompositeSummary;
use super::vegalite::sort::{BoxplotLayers, CategoryOrders, check_continuous_sort, reorder_labels};

/// Vega-Lite's default `config.boxplot.size`.
const DEFAULT_BOX_SIZE: f64 = 14.0;
/// Vega-Lite's default point size, used by outliers.
const DEFAULT_OUTLIER_AREA: f64 = 30.0;

#[derive(Clone)]
struct PositionField {
    field: String,
    field_type: Option<String>,
    scale_domain: Option<(f64, f64)>,
}

struct GroupBuilder {
    category_index: Option<usize>,
    /// Index into the color domain, and the label.
    color_label: Option<(usize, String)>,
    detail_label: Option<String>,
    color: Color,
    size: Option<f64>,
    opacity: Option<f64>,
    values: Vec<f64>,
}

pub(super) fn parse_boxplot_spec(
    top: &mut Map<String, Value>,
    limits: &crate::guard::InputLimits,
) -> Result<ChartSpec, String> {
    parse_boxplot(top, limits, None)
}

/// The rows of the tables that the `channel` scale of the boxplot `unit` reads, and the channel
/// of its measure. `None` when the unit does not parse.
pub(super) fn summary_rows(
    unit: &Map<String, Value>,
    channel: &str,
    limits: &crate::guard::InputLimits,
) -> Option<CompositeSummary> {
    let mut rows = Vec::new();
    let spec = parse_boxplot(&mut unit.clone(), limits, Some((channel, &mut rows))).ok()?;
    let ChartKind::VegaBoxPlot(data) = spec.kind else {
        return None;
    };
    let measure = match data.orient {
        VegaBoxPlotOrient::Horizontal => "x",
        VegaBoxPlotOrient::Vertical => "y",
    };
    Some(CompositeSummary {
        rows,
        measure,
        layers: Some(visible_layers(&data.style, data.extent)),
    })
}

fn visible_layers(style: &VegaBoxPlotStyle, extent: VegaBoxPlotExtent) -> BoxplotLayers {
    BoxplotLayers {
        outliers: style.outliers_part.visible,
        whiskers: style.rule_part.visible || style.ticks_part.visible,
        boxes: style.box_part.visible,
        medians: style.median_part.visible,
        min_max: extent == VegaBoxPlotExtent::MinMax,
    }
}

fn parse_boxplot(
    top: &mut Map<String, Value>,
    limits: &crate::guard::InputLimits,
    summary: Option<(&str, &mut Vec<Map<String, Value>>)>,
) -> Result<ChartSpec, String> {
    crate::frontend::preflight_vegalite_stroke_dash_lengths(
        top.get("mark"),
        &["box", "median", "outliers", "rule", "ticks"],
        "boxplot",
    )?;
    if top.contains_key("transform") {
        return Err("boxplot transform is not supported".into());
    }
    if top.contains_key("layer") {
        return Err("boxplot layer is not supported".into());
    }

    let encoding = top
        .get("encoding")
        .and_then(Value::as_object)
        .ok_or_else(|| "boxplot encoding must be an object".to_string())?;
    if encoding.contains_key("x2") || encoding.contains_key("y2") {
        return Err("pre-aggregated boxplot summaries are not supported".into());
    }
    let data = top
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| "boxplot data must be an inline object".to_string())?;
    if data.contains_key("url") {
        return Err("boxplot data.url is not supported; use data.values".into());
    }
    if let Some(key) = data.keys().find(|key| key.as_str() != "values") {
        return Err(format!("boxplot data.{key} is not supported"));
    }
    validate_boxplot_schema(top)?;
    let values = data
        .get("values")
        .and_then(Value::as_array)
        .ok_or_else(|| "boxplot data.values must be an inline record array".to_string())?;
    if values.is_empty() {
        return Err("boxplot data.values must not be empty".into());
    }
    if values.len() > limits.max_total_data_points {
        return Err(format!(
            "boxplot point count {} exceeds max_total_data_points limit {} (pre-aggregation)",
            values.len(),
            limits.max_total_data_points
        ));
    }
    let records = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            value
                .as_object()
                .ok_or_else(|| format!("boxplot data.values[{index}] must be a record object"))
        })
        .collect::<Result<Vec<_>, _>>()?;

    let x_position = parse_position(encoding, "x")?;
    let y_position = parse_position(encoding, "y")?;
    if x_position.is_none() && y_position.is_none() {
        return Err("boxplot requires one quantitative field in encoding.x or encoding.y".into());
    }
    let x_quantitative = x_position
        .as_ref()
        .is_some_and(|field| is_quantitative(field, &records));
    let y_quantitative = y_position
        .as_ref()
        .is_some_and(|field| is_quantitative(field, &records));
    if x_quantitative == y_quantitative {
        return Err("boxplot requires exactly one quantitative position field".into());
    }
    let (measurement, orient, category) = if x_quantitative {
        (
            x_position.as_ref().expect("quantitative x field"),
            VegaBoxPlotOrient::Horizontal,
            y_position.as_ref(),
        )
    } else {
        (
            y_position.as_ref().expect("quantitative y field"),
            VegaBoxPlotOrient::Vertical,
            x_position.as_ref(),
        )
    };
    if category.is_some_and(|field| is_quantitative(field, &records)) {
        return Err("boxplot categorical position field must not be quantitative".into());
    }
    validate_measurement_field(measurement, &records)?;
    if let Some(field) = category {
        validate_categorical_field(&field.field, &records)?;
        if field.scale_domain.is_some() {
            return Err("boxplot categorical position does not support scale.domain".into());
        }
    }
    let expected_orient = match orient {
        VegaBoxPlotOrient::Horizontal => "horizontal",
        VegaBoxPlotOrient::Vertical => "vertical",
    };
    if let Some(explicit) = mark_value(top, "orient") {
        let explicit = explicit
            .as_str()
            .ok_or_else(|| "boxplot mark.orient must be a string".to_string())?;
        if explicit != expected_orient {
            return Err(format!(
                "boxplot mark.orient {explicit:?} conflicts with the quantitative measurement axis ({expected_orient})"
            ));
        }
    }
    let hard_domain = measurement.scale_domain;

    let color = parse_color_channel(encoding)?;
    if let Some(field) = color.field.as_deref() {
        validate_categorical_field(field, &records)?;
    }
    let detail_field = parse_categorical_channel(encoding, "detail")?;
    if let Some(field) = detail_field.as_deref() {
        validate_categorical_field(field, &records)?;
    }
    let size = parse_numeric_channel(encoding, "size", false)?;
    let opacity = parse_numeric_channel(encoding, "opacity", true)?;
    let mark_color = parse_mark_color(top)?;
    let extent = parse_extent(top)?;
    let color_is_encoded = color.field.is_some() || color.value.is_some();
    let style = parse_style(top, mark_color, color_is_encoded)?;

    let mut categories = Vec::<String>::new();
    let mut category_indices = HashMap::<String, usize>::new();
    let mut color_indices = HashMap::<String, usize>::new();
    let mut group_indices =
        HashMap::<(Option<usize>, Option<String>, Option<String>), usize>::new();
    let mut groups = Vec::<GroupBuilder>::new();
    let mut color_categories = Vec::<String>::new();
    let mut record_groups = Vec::with_capacity(records.len());
    for record in &records {
        let category_index = if let Some(field) = category {
            let (key, label) = category_key(required_value(record, &field.field)?, &field.field)?;
            let index = *category_indices.entry(key).or_insert_with(|| {
                let index = categories.len();
                categories.push(label);
                index
            });
            if categories.len() > limits.max_categories {
                return Err(format!(
                    "boxplot category count {} exceeds max_categories limit {} (pre-grouping)",
                    categories.len(),
                    limits.max_categories
                ));
            }
            Some(index)
        } else {
            None
        };

        let (color_key, color_label, group_color) = match (&color.field, color.value) {
            (Some(field), _) => {
                let (key, label) = category_key(required_value(record, field)?, field)?;
                let index = *color_indices.entry(key.clone()).or_insert_with(|| {
                    color_categories.push(label.clone());
                    color_categories.len() - 1
                });
                if color_indices.len() > limits.max_categories {
                    return Err(format!(
                        "boxplot color category count {} exceeds max_categories limit {}",
                        color_indices.len(),
                        limits.max_categories
                    ));
                }
                // Replaced below, once the color order is known.
                (Some(key), Some((index, label)), VEGALITE_PALETTE[0])
            }
            (None, Some(value_color)) => (Some("value".to_string()), None, value_color),
            (None, None) => (None, None, mark_color.unwrap_or(VEGALITE_PALETTE[0])),
        };
        let (detail_key, detail_label) = if let Some(field) = detail_field.as_deref() {
            let (key, label) = category_key(required_value(record, field)?, field)?;
            (Some(key), Some(label))
        } else {
            (None, None)
        };
        let group_key = (category_index, color_key.clone(), detail_key);
        let size_value = numeric_channel_value(&size, record, "size")?;
        let opacity_value = numeric_channel_value(&opacity, record, "opacity")?;
        let measurement_value = numeric_value(
            required_value(record, &measurement.field)?,
            &measurement.field,
        )?;

        let group_index = if let Some(index) = group_indices.get(&group_key) {
            *index
        } else {
            if groups.len() >= limits.max_series {
                return Err(format!(
                    "boxplot group count exceeds max_series limit {} (pre-allocation)",
                    limits.max_series
                ));
            }
            let index = groups.len();
            group_indices.insert(group_key, index);
            groups.push(GroupBuilder {
                category_index,
                color_label,
                detail_label,
                color: group_color,
                size: size_value,
                opacity: opacity_value,
                values: Vec::new(),
            });
            index
        };
        let group = &mut groups[group_index];
        if group.size != size_value {
            return Err(
                "boxplot size must be constant within each position/color/detail group".into(),
            );
        }
        if group.opacity != opacity_value {
            return Err(
                "boxplot opacity must be constant within each position/color/detail group".into(),
            );
        }
        group.values.push(measurement_value);
        record_groups.push(group_index);
    }
    if groups.is_empty() {
        return Err("boxplot data has no groups".into());
    }
    let group_colors = groups
        .iter()
        .map(|group| group.color_label.as_ref().map(|(index, _)| *index))
        .collect::<Vec<_>>();

    let mut groups = groups
        .into_iter()
        .map(|group| {
            let point_count = group.values.len();
            let summary = summarize_boxplot(&group.values, extent)?;
            Ok(VegaBoxPlotGroup {
                category_index: group.category_index,
                color_label: group.color_label.as_ref().map(|(_, label)| label.clone()),
                detail_label: group.detail_label,
                // Recolored below, once the color domain is in order.
                color: group.color,
                size: group.size,
                opacity: group.opacity,
                point_count,
                summary,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    let layers = visible_layers(&style, extent);
    let orders = CategoryOrders::for_boxplot(encoding, &measurement.field, layers)?;
    let numeric_field = |channel: &Option<NumericChannel>| match channel {
        Some(NumericChannel::Field(field)) => Some(field.clone()),
        _ => None,
    };
    let (size_field, opacity_field) = (numeric_field(&size), numeric_field(&opacity));
    let (measure_channel, category_channel) = match orient {
        VegaBoxPlotOrient::Horizontal => ("x", "y"),
        VegaBoxPlotOrient::Vertical => ("y", "x"),
    };
    check_continuous_sort(encoding, measure_channel)?;
    let rows = SortRows {
        records: &records,
        record_groups: &record_groups,
        groups: &groups,
        measure: &measurement.field,
        fields: [
            category.map(|field| field.field.as_str()),
            color.field.as_deref(),
            detail_field.as_deref(),
            size_field.as_deref(),
            opacity_field.as_deref(),
        ],
        layers,
    };
    if let Some((channel, summary)) = summary {
        *summary = rows.tables(channel);
    }
    let category_moves = category
        .map(|field| rows.reorder(&orders, category_channel, &field.field, &mut categories));
    let color_moves = color
        .field
        .as_deref()
        .map(|field| rows.reorder(&orders, "color", field, &mut color_categories));
    for (group, color_index) in groups.iter_mut().zip(group_colors) {
        if let (Some(moves), Some(index)) = (&category_moves, &mut group.category_index) {
            *index = moves[*index];
        }
        if let (Some(moves), Some(index)) = (&color_moves, color_index) {
            group.color = VEGALITE_PALETTE[moves[index] % VEGALITE_PALETTE.len()];
        }
    }
    let data = VegaBoxPlotData {
        orient,
        categories: categories.clone(),
        color_categories,
        category_colors: Vec::new(),
        groups,
        has_category: category.is_some(),
        extent,
        style,
    };
    let estimated_primitives = crate::guard::vega_boxplot_primitive_count(&data);
    if estimated_primitives > limits.max_categorical_primitives {
        return Err(format!(
            "boxplot requires up to {estimated_primitives} primitives, exceeding max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }

    let mut theme = vegalite_theme();
    if let Some(background) = optional_value(top, "background") {
        theme.background = Some(
            background
                .as_str()
                .and_then(crate::color::parse_color)
                .ok_or_else(|| "boxplot background must be a valid color".to_string())?,
        );
    }
    let (width, height) = parse_dimensions(top);
    let title = parse_title(top);
    let value_axis_grid = parse_value_axis_grid(top, theme.grid_color)?;
    let category_axis_grid = AxisGrid {
        display: false,
        ..AxisGrid::default()
    };
    let value_axis = make_axis(hard_domain, value_axis_grid);
    let category_axis = make_axis(None, category_axis_grid);
    let (x_axis, y_axis) = if orient == VegaBoxPlotOrient::Vertical {
        (category_axis, value_axis)
    } else {
        (value_axis, category_axis)
    };
    Ok(ChartSpec {
        kind: ChartKind::VegaBoxPlot(Box::new(data)),
        series: Vec::new(),
        categories,
        x_positions: XPositions::Category,
        y_positions: XPositions::Category,
        x_axis,
        y_axis,
        legend: if color.field.is_some() {
            LegendPos::Top
        } else {
            LegendPos::None
        },
        legend_options: LegendOptions::default(),
        legend_title: color.field,
        title,
        chartjs_title: None,
        chartjs_subtitle: None,
        width,
        height,
        size_mode: SizeMode::Canvas,
        view_frame: None,
        data_labels: false,
        theme,
        decimation: Decimation::default(),
        radial_axis: None,
        radial_scale: None,
        value_axes: None,
        layout_padding: None,
        chartjs_auto_padding: None,
        chartjs_declaration_indices: Vec::new(),
        chartjs_canvas_fit: None,
        index_axes: None,
        chartjs_annotations: Vec::new(),
    })
}

/// What Vega-Lite sorts a boxplot's discrete domains by. It draws the boxplot from an
/// outlier table (the records beyond the whiskers) followed by summary tables with one
/// row per group, in which the measure is replaced by derived fields.
struct SortRows<'a> {
    records: &'a [&'a Map<String, Value>],
    record_groups: &'a [usize],
    groups: &'a [VegaBoxPlotGroup],
    measure: &'a str,
    /// The grouping fields kept by the summary tables.
    fields: [Option<&'a str>; 5],
    layers: BoxplotLayers,
}

impl SortRows<'_> {
    /// Sort the first-seen `labels` of `field` and return each old index's new index.
    fn reorder(
        &self,
        orders: &CategoryOrders,
        channel: &str,
        field: &str,
        labels: &mut Vec<String>,
    ) -> Vec<usize> {
        let order = orders.channel_categories(channel, &self.tables(channel), Some(field));
        reorder_labels(labels, &order)
    }

    /// The rows of every table that the `channel` scale reads.
    fn tables(&self, channel: &str) -> Vec<Map<String, Value>> {
        let is_outlier = |(record, group): &(&&Map<String, Value>, &usize)| {
            let summary = &self.groups[**group].summary;
            let value = record.get(self.measure).and_then(Value::as_f64);
            value.is_some_and(|value| {
                summary.whisker_low.is_none_or(|low| value < low)
                    || summary.whisker_high.is_none_or(|high| value > high)
            })
        };
        let mut rows: Vec<Map<String, Value>> = self
            .records
            .iter()
            .zip(self.record_groups)
            .filter(|row| self.layers.read_outliers() && is_outlier(row))
            .map(|(record, &group)| {
                let mut row = (*record).clone();
                self.derive(&mut row, &self.box_fields(group));
                row
            })
            .collect();
        if self.layers.read_whiskers(channel) {
            self.summaries(&mut rows, |group| {
                let summary = &self.groups[group].summary;
                // A group without a value within the whiskers' reach has no whiskers.
                let (low, high) = summary.whisker_low.zip(summary.whisker_high)?;
                let mut fields = self.box_fields(group);
                fields.push(("lower_whisker_", low));
                fields.push(("upper_whisker_", high));
                Some(fields)
            });
        }
        if self.layers.read_summaries(channel) {
            let (low, high) = if self.layers.min_max {
                ("lower_whisker_", "upper_whisker_")
            } else {
                ("min_", "max_")
            };
            self.summaries(&mut rows, |group| {
                let summary = &self.groups[group].summary;
                let mut fields = self.box_fields(group);
                fields.push(("mid_box_", summary.median));
                fields.push((low, summary.data_min));
                fields.push((high, summary.data_max));
                Some(fields)
            });
        }
        rows
    }

    /// Append one summary table: a row with the grouping fields and the `derived` ones for
    /// each group that has them.
    fn summaries(
        &self,
        rows: &mut Vec<Map<String, Value>>,
        derived: impl Fn(usize) -> Option<Vec<DerivedField>>,
    ) {
        let mut seen = vec![false; self.groups.len()];
        for (record, &group) in self.records.iter().zip(self.record_groups) {
            if std::mem::replace(&mut seen[group], true) {
                continue;
            }
            let Some(derived) = derived(group) else {
                continue;
            };
            let mut row = self
                .fields
                .iter()
                .flatten()
                .filter_map(|field| Some(((*field).to_owned(), record.get(*field)?.clone())))
                .collect();
            self.derive(&mut row, &derived);
            rows.push(row);
        }
    }

    /// The quartile fields that every table carries.
    fn box_fields(&self, group: usize) -> Vec<DerivedField> {
        let summary = &self.groups[group].summary;
        vec![("lower_box_", summary.q1), ("upper_box_", summary.q3)]
    }

    /// Add the fields that Vega-Lite derives from the measure and names after it.
    fn derive(&self, row: &mut Map<String, Value>, fields: &[DerivedField]) {
        for (prefix, value) in fields {
            row.insert(format!("{prefix}{}", self.measure), Value::from(*value));
        }
    }
}

/// The prefix of a derived field and its value in one row.
type DerivedField = (&'static str, f64);

fn validate_boxplot_schema(top: &Map<String, Value>) -> Result<(), String> {
    let mut validation = top
        .iter()
        .filter(|(key, _)| key.as_str() != "data")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<Map<String, Value>>();
    validation.insert("data".into(), serde_json::json!({"values": []}));
    crate::frontend::vegalite::bin::forget_ranges(&mut validation);
    serde_json::from_value::<crate::schema::vegalite::VegaLiteSpec>(Value::Object(validation))
        .map(|_| ())
        .map_err(|error| format!("invalid boxplot spec: {error}"))
}

fn parse_position(
    encoding: &Map<String, Value>,
    channel: &str,
) -> Result<Option<PositionField>, String> {
    let Some(value) = optional_value(encoding, channel) else {
        return Ok(None);
    };
    let object = value
        .as_object()
        .ok_or_else(|| format!("boxplot encoding.{channel} must be an object"))?;
    let field = object
        .get("field")
        .and_then(Value::as_str)
        .filter(|field| !field.is_empty())
        .ok_or_else(|| format!("boxplot encoding.{channel}.field must be a nonempty string"))?
        .to_string();
    let field_type = object
        .get("type")
        .and_then(Value::as_str)
        .map(str::to_string);
    let scale_domain = match optional_value(object, "scale") {
        None => None,
        Some(Value::Object(scale)) => match optional_value(scale, "domain") {
            None => None,
            Some(domain) => {
                let pair = domain
                    .as_array()
                    .filter(|pair| pair.len() == 2)
                    .ok_or_else(|| {
                        "boxplot scale.domain must contain exactly two numbers".to_string()
                    })?;
                let low = pair[0]
                    .as_f64()
                    .filter(|number| number.is_finite())
                    .ok_or_else(|| {
                        "boxplot scale.domain endpoints must be finite numbers".to_string()
                    })?;
                let high = pair[1]
                    .as_f64()
                    .filter(|number| number.is_finite())
                    .ok_or_else(|| {
                        "boxplot scale.domain endpoints must be finite numbers".to_string()
                    })?;
                if low >= high {
                    return Err("boxplot scale.domain must be in ascending order".into());
                }
                if !(high - low).is_finite() {
                    return Err("boxplot scale.domain span must be finite".into());
                }
                Some((low, high))
            }
        },
        Some(_) => {
            return Err(format!(
                "boxplot encoding.{channel}.scale must be an object"
            ));
        }
    };
    Ok(Some(PositionField {
        field,
        field_type,
        scale_domain,
    }))
}

fn is_quantitative(field: &PositionField, records: &[&Map<String, Value>]) -> bool {
    match field.field_type.as_deref() {
        Some("quantitative") => true,
        Some("nominal" | "ordinal") => false,
        _ => records
            .iter()
            .all(|record| record.get(&field.field).is_some_and(Value::is_number)),
    }
}

fn validate_measurement_field(
    field: &PositionField,
    records: &[&Map<String, Value>],
) -> Result<(), String> {
    if field
        .field_type
        .as_deref()
        .is_some_and(|ty| ty != "quantitative")
    {
        return Err(format!(
            "boxplot measurement field {:?} must be quantitative",
            field.field
        ));
    }
    for record in records {
        numeric_value(required_value(record, &field.field)?, &field.field)?;
    }
    Ok(())
}

fn validate_categorical_field(field: &str, records: &[&Map<String, Value>]) -> Result<(), String> {
    for record in records {
        category_key(required_value(record, field)?, field)?;
    }
    Ok(())
}

fn required_value<'a>(record: &'a Map<String, Value>, field: &str) -> Result<&'a Value, String> {
    let value = record
        .get(field)
        .ok_or_else(|| format!("boxplot data field {field:?} is missing"))?;
    if value.is_null() {
        return Err(format!("boxplot data field {field:?} must not be null"));
    }
    Ok(value)
}

fn numeric_value(value: &Value, field: &str) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("boxplot field {field:?} must contain finite numbers"))
}

fn category_key(value: &Value, field: &str) -> Result<(String, String), String> {
    match value {
        Value::String(label) => Ok((format!("s:{}:{label}", label.len()), label.clone())),
        Value::Number(number) => {
            // The same spelling as every other category list, which the sort looks up.
            let label = super::vegalite::number_category(number);
            let number = number
                .as_f64()
                .filter(|number| number.is_finite())
                .ok_or_else(|| format!("boxplot category field {field:?} must be finite"))?;
            let canonical = if number == 0.0 { 0.0 } else { number };
            Ok((format!("n:{:016x}", canonical.to_bits()), label))
        }
        Value::Bool(value) => Ok((format!("b:{value}"), value.to_string())),
        _ => Err(format!(
            "boxplot category field {field:?} must contain string, number, or boolean values"
        )),
    }
}

struct ColorChannel {
    field: Option<String>,
    value: Option<Color>,
}

fn parse_color_channel(encoding: &Map<String, Value>) -> Result<ColorChannel, String> {
    match optional_value(encoding, "color") {
        None => Ok(ColorChannel {
            field: None,
            value: None,
        }),
        Some(Value::Object(object)) if object.contains_key("field") => {
            let field = object
                .get("field")
                .and_then(Value::as_str)
                .filter(|field| !field.is_empty())
                .ok_or_else(|| "boxplot encoding.color.field must be nonempty".to_string())?;
            if object
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|kind| kind == "quantitative")
            {
                return Err("boxplot encoding.color.type must be nominal or ordinal".into());
            }
            Ok(ColorChannel {
                field: Some(field.to_string()),
                value: None,
            })
        }
        Some(Value::Object(object)) if object.contains_key("value") => {
            let color = object
                .get("value")
                .and_then(Value::as_str)
                .and_then(crate::color::parse_color)
                .ok_or_else(|| "boxplot encoding.color.value must be a valid color".to_string())?;
            Ok(ColorChannel {
                field: None,
                value: Some(color),
            })
        }
        Some(_) => Err("boxplot encoding.color must specify field or value".into()),
    }
}

fn parse_categorical_channel(
    encoding: &Map<String, Value>,
    channel: &str,
) -> Result<Option<String>, String> {
    let Some(value) = optional_value(encoding, channel) else {
        return Ok(None);
    };
    let object = value
        .as_object()
        .ok_or_else(|| format!("boxplot encoding.{channel} must be an object"))?;
    let field = object
        .get("field")
        .and_then(Value::as_str)
        .filter(|field| !field.is_empty())
        .ok_or_else(|| format!("boxplot encoding.{channel}.field must be nonempty"))?;
    Ok(Some(field.to_string()))
}

enum NumericChannel {
    Field(String),
    Value(f64),
}

fn parse_numeric_channel(
    encoding: &Map<String, Value>,
    channel: &str,
    unit_interval: bool,
) -> Result<Option<NumericChannel>, String> {
    let Some(value) = optional_value(encoding, channel) else {
        return Ok(None);
    };
    let object = value
        .as_object()
        .ok_or_else(|| format!("boxplot encoding.{channel} must be an object"))?;
    let valid = |number: f64| {
        number.is_finite()
            && if unit_interval {
                (0.0..=1.0).contains(&number)
            } else {
                number >= 0.0
            }
    };
    if let Some(field) = object.get("field").and_then(Value::as_str) {
        if object
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind != "quantitative")
        {
            return Err(format!(
                "boxplot encoding.{channel}.type must be quantitative"
            ));
        }
        Ok(Some(NumericChannel::Field(field.to_string())))
    } else if let Some(number) = object
        .get("value")
        .and_then(Value::as_f64)
        .filter(|number| valid(*number))
    {
        Ok(Some(NumericChannel::Value(number)))
    } else {
        Err(format!(
            "boxplot encoding.{channel} must have a valid field or value"
        ))
    }
}

fn numeric_channel_value(
    channel: &Option<NumericChannel>,
    record: &Map<String, Value>,
    name: &str,
) -> Result<Option<f64>, String> {
    match channel {
        None => Ok(None),
        Some(NumericChannel::Value(value)) => Ok(Some(*value)),
        Some(NumericChannel::Field(field)) => {
            let value = numeric_value(required_value(record, field)?, field)?;
            let valid = if name == "opacity" {
                (0.0..=1.0).contains(&value)
            } else {
                value >= 0.0
            };
            if !valid {
                return Err(format!(
                    "boxplot encoding.{name} values are outside the supported range"
                ));
            }
            Ok(Some(value))
        }
    }
}

fn mark_value<'a>(top: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    top.get("mark")?
        .as_object()
        .and_then(|mark| optional_value(mark, key))
}

fn optional_value<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object.get(key).filter(|value| !value.is_null())
}

fn parse_mark_number(
    top: &Map<String, Value>,
    key: &str,
    unit_interval: bool,
) -> Result<Option<Option<f64>>, String> {
    let Some(value) = mark_value(top, key) else {
        return Ok(None);
    };
    let number = value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("boxplot mark.{key} must be finite"))?;
    if (unit_interval && !(0.0..=1.0).contains(&number)) || (!unit_interval && number < 0.0) {
        return Err(format!("boxplot mark.{key} is outside the supported range"));
    }
    Ok(Some(Some(number)))
}

fn parse_mark_color(top: &Map<String, Value>) -> Result<Option<Color>, String> {
    let Some(value) = mark_value(top, "color") else {
        return Ok(None);
    };
    value
        .as_str()
        .and_then(crate::color::parse_color)
        .map(Some)
        .ok_or_else(|| "boxplot mark.color must be a valid color".to_string())
}

fn parse_mark_bool(top: &Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    let Some(value) = mark_value(top, key) else {
        return Ok(None);
    };
    value
        .as_bool()
        .map(Some)
        .ok_or_else(|| format!("boxplot mark.{key} must be a boolean"))
}

/// The whiskers reach this many interquartile ranges unless `mark.extent` says otherwise.
pub(in crate::frontend) const DEFAULT_EXTENT: f64 = 1.5;

fn parse_extent(top: &Map<String, Value>) -> Result<VegaBoxPlotExtent, String> {
    match mark_value(top, "extent") {
        None => Ok(VegaBoxPlotExtent::Tukey {
            coefficient: DEFAULT_EXTENT,
        }),
        Some(Value::String(value)) if value == "min-max" => Ok(VegaBoxPlotExtent::MinMax),
        Some(Value::Number(value)) => {
            let coefficient = value
                .as_f64()
                .filter(|number| number.is_finite() && *number >= 0.0)
                .ok_or_else(|| "boxplot extent must be finite and nonnegative".to_string())?;
            Ok(VegaBoxPlotExtent::Tukey { coefficient })
        }
        Some(_) => Err("boxplot extent must be a nonnegative number or \"min-max\"".into()),
    }
}

/// Resolve the component styles in Vega-Lite's order: a component's own `fill`/`stroke`, the
/// encoded color (left to the group), its `color`, `mark.color`, then the default.
fn parse_style(
    top: &Map<String, Value>,
    mark_color: Option<Color>,
    color_is_encoded: bool,
) -> Result<VegaBoxPlotStyle, String> {
    let black = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 1.0,
    };
    let white = Color {
        r: 255,
        g: 255,
        b: 255,
        a: 1.0,
    };
    let mark_size = parse_mark_number(top, "size", false)?
        .flatten()
        .unwrap_or(DEFAULT_BOX_SIZE);
    let mark_opacity = parse_mark_number(top, "opacity", true)?.flatten();
    let resolve = |part: &PartOverrides, fill, stroke, stroke_width: f64, opacity, size| {
        VegaBoxPlotPartStyle {
            visible: part.visible,
            fill,
            stroke,
            stroke_width: part.stroke_width.unwrap_or(stroke_width),
            stroke_dash: part.stroke_dash.clone(),
            opacity: part.opacity.unwrap_or(opacity),
            size: part.size.or(size),
        }
    };
    let own_color = |part: &PartOverrides| part.color.filter(|_| !color_is_encoded);

    let bar = parse_part(top, "box")?;
    let median = parse_part(top, "median")?;
    let outliers = parse_part(top, "outliers")?;
    let rule = parse_part(top, "rule")?;
    let ticks = parse_part(top, "ticks")?;
    Ok(VegaBoxPlotStyle {
        clip: parse_mark_bool(top, "clip")?.unwrap_or(false),
        // Vega-Lite does not read `mark.color` for the median of a box without height.
        flat_median_fill: median
            .fill
            .or((!color_is_encoded).then_some(VEGALITE_PALETTE[0])),
        box_part: resolve(
            &bar,
            bar.fill.or(own_color(&bar)),
            bar.stroke,
            1.0,
            mark_opacity.unwrap_or(1.0),
            Some(mark_size),
        ),
        median_part: resolve(
            &median,
            median.fill.or(median.color).or(Some(white)),
            median.stroke,
            1.0,
            mark_opacity.unwrap_or(DEFAULT_SYMBOL_OPACITY),
            Some(mark_size),
        ),
        outliers_part: resolve(
            &outliers,
            outliers.fill,
            outliers.stroke.or(own_color(&outliers)),
            DEFAULT_SYMBOL_STROKE_WIDTH,
            mark_opacity.unwrap_or(DEFAULT_SYMBOL_OPACITY),
            Some(DEFAULT_OUTLIER_AREA),
        ),
        rule_part: resolve(
            &rule,
            None,
            rule.stroke.or(rule.color).or(mark_color).or(Some(black)),
            // A rule's size is its width.
            rule.size.unwrap_or(1.0),
            mark_opacity.unwrap_or(1.0),
            None,
        ),
        // Vega-Lite gives end ticks their own color and opacity, so mark-level ones do not apply.
        ticks_part: resolve(
            &ticks,
            ticks.fill.or(ticks.color).or(Some(black)),
            ticks.stroke,
            1.0,
            1.0,
            None,
        ),
    })
}

/// Visibility and style overrides written on one boxplot component.
struct PartOverrides {
    visible: bool,
    color: Option<Color>,
    fill: Option<Color>,
    stroke: Option<Color>,
    stroke_width: Option<f64>,
    stroke_dash: Vec<f64>,
    opacity: Option<f64>,
    size: Option<f64>,
}

fn parse_part(top: &Map<String, Value>, key: &str) -> Result<PartOverrides, String> {
    let mut style = PartOverrides {
        visible: key != "ticks",
        color: None,
        fill: None,
        stroke: None,
        stroke_width: None,
        stroke_dash: Vec::new(),
        opacity: None,
        size: None,
    };
    let Some(value) = mark_value(top, key) else {
        return Ok(style);
    };
    match value {
        Value::Bool(visible) => style.visible = *visible,
        Value::Object(object) => {
            style.visible = true;
            style.color = optional_value(object, "color")
                .map(|value| parse_style_color(value, key, "color"))
                .transpose()?;
            if let Some(value) = optional_value(object, "fill") {
                style.fill = Some(parse_style_color(value, key, "fill")?);
            }
            if let Some(value) = optional_value(object, "stroke") {
                style.stroke = Some(parse_style_color(value, key, "stroke")?);
            }
            style.stroke_width = parse_optional_nonnegative(object, "strokeWidth", key)?;
            style.size = parse_optional_nonnegative(object, "size", key)?;
            if let Some(value) = optional_value(object, "strokeDash") {
                let dash = value
                    .as_array()
                    .ok_or_else(|| format!("boxplot {key}.strokeDash must be an array"))?;
                style.stroke_dash = dash
                    .iter()
                    .map(|value| {
                        value
                            .as_f64()
                            .filter(|number| number.is_finite() && *number >= 0.0)
                            .ok_or_else(|| {
                                format!(
                                    "boxplot {key}.strokeDash values must be finite and nonnegative"
                                )
                            })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
            }
            if let Some(value) = optional_value(object, "opacity") {
                let opacity = value
                    .as_f64()
                    .filter(|number| number.is_finite() && (0.0..=1.0).contains(number))
                    .ok_or_else(|| format!("boxplot {key}.opacity must be within 0..=1"))?;
                style.opacity = Some(opacity);
            }
        }
        _ => {
            return Err(format!(
                "boxplot mark.{key} must be a boolean or style object"
            ));
        }
    }
    Ok(style)
}

fn parse_style_color(value: &Value, part: &str, name: &str) -> Result<Color, String> {
    value
        .as_str()
        .and_then(crate::color::parse_color)
        .ok_or_else(|| format!("boxplot {part}.{name} must be a valid color"))
}

fn parse_optional_nonnegative(
    object: &Map<String, Value>,
    key: &str,
    part: &str,
) -> Result<Option<f64>, String> {
    optional_value(object, key)
        .map(|value| {
            value
                .as_f64()
                .filter(|number| number.is_finite() && *number >= 0.0)
                .ok_or_else(|| format!("boxplot {part}.{key} must be finite and nonnegative"))
        })
        .transpose()
}

fn make_axis(domain: Option<(f64, f64)>, grid: AxisGrid) -> AxisSpec {
    AxisSpec {
        title: None,
        min: domain.map(|(low, _)| low),
        max: domain.map(|(_, high)| high),
        suggested_min: None,
        suggested_max: None,
        begin_at_zero: false,
        offset: true,
        band_padding: crate::ir::BandPadding::default(),
        grid,
        border: AxisBorder::default(),
        scale_kind: ScaleKind::Linear,
        time: None,
        ticks: AxisTickOptions::default(),
        top: false,
    }
}

fn parse_value_axis_grid(
    top: &Map<String, Value>,
    theme_grid_color: Color,
) -> Result<AxisGrid, String> {
    let axis = top
        .get("config")
        .and_then(Value::as_object)
        .and_then(|config| config.get("axis"))
        .and_then(Value::as_object);
    let display = match axis.and_then(|axis| optional_value(axis, "grid")) {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| "config.axis.grid must be a boolean".to_string())?,
        None => true,
    };
    let opacity = match axis.and_then(|axis| optional_value(axis, "gridOpacity")) {
        Some(value) => Some(
            value
                .as_f64()
                .filter(|opacity| opacity.is_finite() && (0.0..=1.0).contains(opacity))
                .ok_or_else(|| "config.axis.gridOpacity must be between 0.0 and 1.0".to_string())?,
        ),
        None => None,
    };
    let mut color = theme_grid_color;
    if let Some(opacity) = opacity {
        color.a *= opacity as f32;
    }
    Ok(AxisGrid {
        display,
        color: Some(color),
        ..AxisGrid::default()
    })
}

fn parse_dimensions(top: &Map<String, Value>) -> (f64, f64) {
    let width = top
        .get("width")
        .and_then(Value::as_f64)
        .filter(|width| width.is_finite() && *width > 0.0)
        .unwrap_or(800.0);
    let height = top
        .get("height")
        .and_then(Value::as_f64)
        .filter(|height| height.is_finite() && *height > 0.0)
        .unwrap_or(450.0);
    (width, height)
}

fn parse_title(top: &Map<String, Value>) -> Option<String> {
    match top.get("title") {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(Value::Object(object)) => object
            .get("text")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned),
        _ => None,
    }
}

pub(super) fn summarize_boxplot(
    values: &[f64],
    extent: VegaBoxPlotExtent,
) -> Result<VegaBoxPlotSummary, String> {
    if values.is_empty() {
        return Err("boxplot group must contain at least one value".to_string());
    }
    if values.iter().any(|value| !value.is_finite()) {
        return Err("boxplot values must be finite".to_string());
    }

    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let q1 = type7_quantile(&sorted, 0.25);
    let median = type7_quantile(&sorted, 0.5);
    let q3 = type7_quantile(&sorted, 0.75);
    if !q1.is_finite() || !median.is_finite() || !q3.is_finite() {
        return Err("boxplot quantiles must be finite".to_string());
    }

    let data_min = sorted[0];
    let data_max = sorted[sorted.len() - 1];
    let (whisker_low, whisker_high, outliers) = match extent {
        VegaBoxPlotExtent::MinMax => (Some(data_min), Some(data_max), Vec::new()),
        VegaBoxPlotExtent::Tukey { coefficient } => {
            if !coefficient.is_finite() || coefficient < 0.0 {
                return Err("boxplot Tukey coefficient must be finite and nonnegative".to_string());
            }
            let iqr = q3 - q1;
            let scaled_iqr = coefficient * iqr;
            let fence_low = q1 - scaled_iqr;
            let fence_high = q3 + scaled_iqr;
            if !iqr.is_finite()
                || !scaled_iqr.is_finite()
                || !fence_low.is_finite()
                || !fence_high.is_finite()
            {
                return Err("boxplot Tukey fences must be finite".to_string());
            }

            let mut in_fence_min = None;
            let mut in_fence_max = None;
            let mut outliers = Vec::new();
            for &value in values {
                if value < fence_low || value > fence_high {
                    outliers.push(value);
                } else {
                    if in_fence_min.is_none_or(|min: f64| value.total_cmp(&min).is_lt()) {
                        in_fence_min = Some(value);
                    }
                    if in_fence_max.is_none_or(|max: f64| value.total_cmp(&max).is_gt()) {
                        in_fence_max = Some(value);
                    }
                }
            }
            (in_fence_min, in_fence_max, outliers)
        }
    };

    Ok(VegaBoxPlotSummary {
        q1,
        median,
        q3,
        whisker_low,
        whisker_high,
        data_min,
        data_max,
        outliers,
    })
}

#[cfg(test)]
mod tests {
    use super::summarize_boxplot;
    use crate::ir::{VegaBoxPlotExtent, VegaBoxPlotSummary};

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-12,
            "expected {expected}, got {actual}"
        );
    }

    fn assert_optional_close(actual: Option<f64>, expected: f64) {
        assert_close(actual.expect("expected a whisker endpoint"), expected);
    }

    fn tukey(values: &[f64]) -> VegaBoxPlotSummary {
        summarize_boxplot(values, VegaBoxPlotExtent::Tukey { coefficient: 1.5 })
            .expect("valid Tukey samples should summarize")
    }

    #[test]
    fn boxplot_quantiles_use_type7_interpolation() {
        let summary = tukey(&[1.0, 2.0, 3.0, 4.0, 5.0]);

        assert_close(summary.q1, 2.0);
        assert_close(summary.median, 3.0);
        assert_close(summary.q3, 4.0);
    }

    #[test]
    fn boxplot_tukey_uses_observed_whiskers_and_keeps_outliers() {
        let summary = tukey(&[1.0, 2.0, 3.0, 4.0, 5.0, 100.0]);

        assert_optional_close(summary.whisker_low, 1.0);
        assert_optional_close(summary.whisker_high, 5.0);
        assert_eq!(summary.outliers, [100.0]);
        assert_close(summary.data_min, 1.0);
        assert_close(summary.data_max, 100.0);
    }

    #[test]
    fn boxplot_tukey_zero_omits_whiskers_when_fence_has_no_sample() {
        let summary = summarize_boxplot(&[1.0, 2.0], VegaBoxPlotExtent::Tukey { coefficient: 0.0 })
            .expect("valid zero extent should summarize");

        assert_eq!(summary.whisker_low, None);
        assert_eq!(summary.whisker_high, None);
        assert_eq!(summary.outliers, [1.0, 2.0]);
    }

    #[test]
    fn boxplot_min_max_uses_data_extrema_without_outliers() {
        let summary = summarize_boxplot(&[10.0, 20.0, 30.0], VegaBoxPlotExtent::MinMax)
            .expect("valid min-max samples should summarize");

        assert_optional_close(summary.whisker_low, 10.0);
        assert_optional_close(summary.whisker_high, 30.0);
        assert!(summary.outliers.is_empty());
    }

    #[test]
    fn boxplot_summary_handles_singleton_and_constant_samples() {
        for values in [&[4.0][..], &[4.0, 4.0, 4.0][..]] {
            let summary = tukey(values);
            assert_close(summary.q1, 4.0);
            assert_close(summary.median, 4.0);
            assert_close(summary.q3, 4.0);
            assert_optional_close(summary.whisker_low, 4.0);
            assert_optional_close(summary.whisker_high, 4.0);
            assert!(summary.outliers.is_empty());
        }
    }

    #[test]
    fn boxplot_summary_rejects_empty_nonfinite_and_overflowing_fences() {
        let default_extent = VegaBoxPlotExtent::Tukey { coefficient: 1.5 };
        assert!(summarize_boxplot(&[], default_extent).is_err());
        assert!(summarize_boxplot(&[f64::NAN], default_extent).is_err());
        assert!(summarize_boxplot(&[1.0], VegaBoxPlotExtent::Tukey { coefficient: -1.0 }).is_err());
        assert!(
            summarize_boxplot(
                &[1.0],
                VegaBoxPlotExtent::Tukey {
                    coefficient: f64::INFINITY,
                },
            )
            .is_err()
        );
        assert!(
            summarize_boxplot(
                &[1.0, 2.0, 3.0, 4.0, 5.0],
                VegaBoxPlotExtent::Tukey {
                    coefficient: f64::MAX,
                },
            )
            .is_err()
        );
    }
}
