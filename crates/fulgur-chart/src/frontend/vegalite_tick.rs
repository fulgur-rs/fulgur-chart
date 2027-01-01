//! Parser for Vega-Lite's bounded Cartesian `tick` mark subset.

use super::point_scale::{Bins, bin_ends};
use super::*;
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

const OPACITY_SCALE_RANGE: (f64, f64) = (0.3, 0.8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PositionKind {
    Category,
    Quantitative,
    Temporal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CategoryValueType {
    String,
    Number,
    Boolean,
}

#[derive(Default)]
struct CategoryDomain {
    labels: Vec<String>,
    indexes: HashMap<String, usize>,
    value_types: HashMap<String, CategoryValueType>,
}

impl CategoryDomain {
    fn index(
        &mut self,
        value: &Value,
        label: String,
        row: usize,
        channel: &str,
    ) -> Result<usize, String> {
        let value_type = match value {
            Value::String(_) => CategoryValueType::String,
            Value::Number(_) => CategoryValueType::Number,
            Value::Bool(_) => CategoryValueType::Boolean,
            _ => {
                return Err(format!(
                    "tick data.values[{row}].{channel} must be a string, number, or boolean"
                ));
            }
        };
        if self
            .value_types
            .get(&label)
            .is_some_and(|existing| *existing != value_type)
        {
            return Err(format!(
                "tick data.values[{row}].{channel} category {label:?} has conflicting JSON value types"
            ));
        }
        self.value_types.insert(label.clone(), value_type);
        if let Some(index) = self.indexes.get(&label) {
            return Ok(*index);
        }
        let index = self.labels.len();
        self.labels.push(label.clone());
        self.indexes.insert(label, index);
        Ok(index)
    }
}

#[derive(Clone, Debug)]
enum ChannelSource {
    Field(String),
    Value(Value),
}

struct PositionChannel {
    field: String,
    /// The column with the ends of the time units or the bins of `field`.
    end: Option<String>,
    bins: Option<Bins>,
    /// `bin` cut the bins here, rather than the data itself.
    derived: bool,
    kind: PositionKind,
}

pub(super) fn parse_tick_spec(
    top: &Map<String, Value>,
    limits: &crate::guard::InputLimits,
    scale_overrides: &super::super::vegalite_composition::VegaUnitScaleOverrides,
) -> Result<ChartSpec, String> {
    let mut top = top.clone();
    super::detail::forget_detail(&mut top)?;
    let top = &top;
    check_unknown_keys(top)?;
    preflight_tick_limits(top, limits)?;

    let mark = top.get("mark").and_then(Value::as_object);
    let encoding = top
        .get("encoding")
        .and_then(Value::as_object)
        .ok_or_else(|| "tick mark requires an encoding object".to_string())?;
    let records = super::parse_data_values(top.get("data"))?;
    let place = |channel: &str| match encoding.get(channel) {
        Some(definition) => super::point_scale::constant_place(definition, channel),
        None => Ok(None),
    };
    let (x_place, y_place) = (place("x")?, place("y")?);
    let x_channel = match x_place {
        Some(_) => None,
        None => position_channel(encoding, "x", &records)?,
    };
    let y_channel = match y_place {
        Some(_) => None,
        None => position_channel(encoding, "y", &records)?,
    };
    let places = [x_place, y_place];
    if x_channel.is_none() && y_channel.is_none() && places.iter().all(Option::is_none) {
        return Err("tick mark requires encoding.x or encoding.y".into());
    }

    let theme = make_theme(top)?;
    let explicit_orient = parse_orient(mark)?;
    let default_orient = default_orient(x_channel.as_ref(), y_channel.as_ref());
    let orient = explicit_orient
        .or(default_orient)
        .unwrap_or(VegaTickOrient::Vertical);
    // Only bands, units and bins without a size give a tick a length of its own then.
    let given = |owner: Option<&Map<String, Value>>| {
        let size = owner.and_then(|owner| owner.get("size"));
        size.is_some_and(|size| !size.is_null())
    };
    let is_sized = given(mark) || given(Some(encoding));
    let is_unsized = |channel: &PositionChannel| {
        channel.kind != PositionKind::Category && (channel.end.is_none() || is_sized)
    };
    // Vega-Lite draws these from the middle of the bin to its end, whatever the size.
    for (name, channel, along) in [
        ("x", &x_channel, orient == VegaTickOrient::Horizontal),
        ("y", &y_channel, orient == VegaTickOrient::Vertical),
    ] {
        let Some(channel) = channel.as_ref().filter(|channel| channel.bins.is_some()) else {
            continue;
        };
        if along && is_sized && !channel.derived {
            return Err(format!(
                "a size along encoding.{name} with bin \"binned\" is not supported on tick marks"
            ));
        }
        // The largest size would depend on the drawn bins.
        let size = encoding.get("size");
        if size.is_some_and(|size| size.get("field").is_some()) {
            return Err(format!(
                "encoding.size.field is not supported on tick marks with encoding.{name}.bin"
            ));
        }
    }
    // Vega-Lite looks for the end of a short bin in the column `<field>_end`.
    let along = match orient {
        VegaTickOrient::Horizontal => x_channel.as_ref(),
        VegaTickOrient::Vertical => y_channel.as_ref(),
    };
    let keeps_short_bins = along.is_some_and(|channel| {
        channel.kind == PositionKind::Quantitative
            && !channel.derived
            && channel
                .end
                .as_ref()
                .is_some_and(|end| *end != format!("{}_end", channel.field))
    });
    let spans_view = explicit_orient.is_none()
        && default_orient.is_none()
        && y_channel.as_ref().is_none_or(is_unsized);
    let mark_color = mark
        .and_then(|mark| mark.get("color"))
        .filter(|value| !value.is_null())
        .map(|value| parse_color_value(value, "mark.color"))
        .transpose()?
        .unwrap_or_else(|| palette_color_for(&theme.palette, 0));
    let mark_opacity = mark
        .and_then(|mark| mark.get("opacity"))
        .filter(|value| !value.is_null())
        .map(|value| parse_opacity(value, "mark.opacity"))
        .transpose()?
        .unwrap_or(super::mark::DEFAULT_SYMBOL_OPACITY);
    let mark_size = mark
        .and_then(|mark| mark.get("size"))
        .filter(|value| !value.is_null())
        .map(|value| parse_nonnegative(value, "mark.size", limits))
        .transpose()?;
    let thickness = mark
        .and_then(|mark| mark.get("thickness"))
        .filter(|value| !value.is_null())
        .map(|value| parse_nonnegative(value, "mark.thickness", limits))
        .transpose()?
        .unwrap_or(1.0);

    let color_source = parse_style_source(encoding, "color")?;
    let size_source = parse_style_source(encoding, "size")?;
    let opacity_source = parse_style_source(encoding, "opacity")?;
    validate_style_source_type(encoding, "color", color_source.as_ref())?;
    validate_style_source_type(encoding, "size", size_source.as_ref())?;
    validate_style_source_type(encoding, "opacity", opacity_source.as_ref())?;

    let orders = super::sort::CategoryOrders::from_encoding(encoding, None)?;
    let mut color_categories = category_domain_for_style(&records, color_source.as_ref(), "color")?;
    if let Some(field) = field_source(color_source.as_ref()) {
        color_categories.labels = orders.channel_categories("color", &records, Some(field));
    }
    let color_domain = scale_overrides
        .color_categories
        .as_deref()
        .unwrap_or(&color_categories.labels);
    if color_source
        .as_ref()
        .is_some_and(|source| matches!(source, ChannelSource::Field(_)))
        && color_domain.len() > limits.max_series
    {
        return Err(format!(
            "tick mark series count {} exceeds max_series limit {}",
            color_domain.len(),
            limits.max_series
        ));
    }
    let palette = scale_overrides
        .color_range
        .palette(color_domain, scale_overrides.color_numeric_domain);
    let color_indexes = color_domain
        .iter()
        .enumerate()
        .map(|(index, category)| (category.as_str(), index))
        .collect::<HashMap<_, _>>();

    let size_field = field_source(size_source.as_ref());
    let size_domain = scale_overrides
        .size_numeric_domain
        .or_else(|| size_field.and_then(|field| numeric_domain(&records, field)))
        .map_or((0.0, 1.0), super::size_domain_with_zero);
    let opacity_field = field_source(opacity_source.as_ref());
    let opacity_domain = scale_overrides
        .opacity_numeric_domain
        .or_else(|| opacity_field.and_then(|field| numeric_domain(&records, field)))
        .unwrap_or((0.0, 1.0));

    let color_constant = channel_value(color_source.as_ref())
        .map(|value| parse_color_value(value, "encoding.color.value"))
        .transpose()?;
    let size_constant = channel_value(size_source.as_ref())
        .map(|value| parse_nonnegative(value, "encoding.size.value", limits))
        .transpose()?;
    let opacity_constant = channel_value(opacity_source.as_ref())
        .map(|value| parse_opacity(value, "encoding.opacity.value"))
        .transpose()?;

    let mut x_categories = CategoryDomain::default();
    let mut y_categories = CategoryDomain::default();
    let mut marks = Vec::with_capacity(records.len());
    for (row, record) in records.iter().enumerate() {
        let x = if let Some(channel) = &x_channel {
            position(record, channel, &mut x_categories, row, "x")?
        } else {
            x_place.map_or(VegaTickPosition::Center, VegaTickPosition::Fixed)
        };
        let y = if let Some(channel) = &y_channel {
            position(record, channel, &mut y_categories, row, "y")?
        } else {
            y_place.map_or(VegaTickPosition::Center, VegaTickPosition::Fixed)
        };

        let mut fill = if let Some(color) = color_constant {
            color
        } else if let Some(field) = field_source(color_source.as_ref()) {
            let label = super::field_category(record, Some(field));
            let index = color_indexes.get(label.as_str()).copied().unwrap_or(0);
            palette_color_for(&palette, index)
        } else {
            mark_color
        };
        let opacity = if let Some(opacity) = opacity_constant {
            opacity
        } else if let Some(field) = opacity_field {
            let value = finite_numeric_field(record, field, "opacity", row)?;
            map_domain(value, opacity_domain, OPACITY_SCALE_RANGE)
        } else {
            mark_opacity
        };
        fill.a = (fill.a * opacity as f32).clamp(0.0, 1.0);

        let size = if let Some(value) = size_constant {
            VegaTickSize::Pixels(value)
        } else if let Some(field) = size_field {
            let value = finite_numeric_field(record, field, "size", row)?;
            VegaTickSize::Scaled(map_domain(value, size_domain, (0.0, 1.0)))
        } else if let Some(value) = mark_size {
            VegaTickSize::Pixels(value)
        } else {
            VegaTickSize::Default
        };
        marks.push(VegaTickMark { x, y, size, fill });
    }
    for (name, channel, categories) in [
        ("x", &x_channel, &mut x_categories),
        ("y", &y_channel, &mut y_categories),
    ] {
        let Some(channel) = channel else {
            continue;
        };
        if channel.kind != PositionKind::Category {
            super::sort::check_measure_sort(encoding, name)?;
            continue;
        }
        let order = orders.channel_categories(name, &records, Some(&channel.field));
        let moved = super::sort::reorder_labels(&mut categories.labels, &order);
        for mark in &mut marks {
            let position = if name == "x" {
                &mut mark.x
            } else {
                &mut mark.y
            };
            if let VegaTickPosition::Category(index) = position {
                *index = moved[*index];
            }
        }
    }

    let category_count = x_categories
        .labels
        .len()
        .saturating_add(y_categories.labels.len());
    if category_count > limits.max_categories {
        return Err(format!(
            "tick mark category count {category_count} exceeds max_categories limit {}",
            limits.max_categories
        ));
    }
    for label in x_categories
        .labels
        .iter()
        .chain(&y_categories.labels)
        .chain(&color_categories.labels)
    {
        if label.len() > limits.max_label_bytes {
            return Err(format!(
                "tick mark category label length {} exceeds max_label_bytes limit {}",
                label.len(),
                limits.max_label_bytes
            ));
        }
    }

    let grid = super::temporal_axis_grid(theme.text_color);
    let mut x_axis = make_axis(x_channel.as_ref(), grid.clone());
    let mut y_axis = make_axis(y_channel.as_ref(), grid);
    // A tick is as long as a band of the axis it runs along.
    x_axis.band_padding = crate::ir::BandPadding::TICK;
    y_axis.band_padding = crate::ir::BandPadding::TICK;
    let series = if field_source(color_source.as_ref()).is_some() {
        color_domain
            .iter()
            .enumerate()
            .map(|(index, label)| make_series(label.clone(), palette_color_for(&palette, index)))
            .collect()
    } else {
        Vec::new()
    };
    let legend_title = field_source(color_source.as_ref()).cloned();
    let x_positions = temporal_positions(&marks, true, x_channel.as_ref());
    let y_positions = temporal_positions(&marks, false, y_channel.as_ref());
    let categories = if !x_categories.labels.is_empty() {
        x_categories.labels.clone()
    } else {
        y_categories.labels.clone()
    };
    let title = parse_title(top.get("title"));
    let width = dimension(top.get("width"), "width")?.unwrap_or(800.0);
    let height = dimension(top.get("height"), "height")?.unwrap_or(450.0);
    validate_schema(top)?;

    Ok(ChartSpec {
        kind: ChartKind::VegaTick(Box::new(VegaTickData {
            x_categories: x_categories.labels,
            y_categories: y_categories.labels,
            marks,
            orient,
            spans_view,
            keeps_short_bins,
            view_share: 1.0 - crate::ir::BandPadding::TICK.inner,
            thickness,
        })),
        series,
        categories,
        x_positions,
        y_positions,
        x_axis,
        y_axis,
        legend: if legend_title.is_some() {
            LegendPos::Top
        } else {
            LegendPos::None
        },
        legend_options: LegendOptions {
            vega_size_scale: size_field
                .is_some()
                .then(|| crate::ir::VegaNumberScale::linear(size_domain, TICK_SIZE_RANGE)),
            vega_opacity_scale: opacity_field
                .is_some()
                .then(|| crate::ir::VegaNumberScale::linear(opacity_domain, OPACITY_SCALE_RANGE)),
            ..Default::default()
        },
        legend_title,
        title,
        chartjs_title: None,
        chartjs_subtitle: None,
        width,
        height,
        size_mode: SizeMode::Canvas,
        view_frame: None,
        view_box: None,
        clip_marks: false,
        data_labels: false,
        theme,
        decimation: Decimation::default(),
        radial_axis: None,
        radial_scale: None,
        value_axes: None,
        layout_padding: None,
        chartjs_auto_padding: None,
        vega_bar_rows: Vec::new(),
        chartjs_declaration_indices: Vec::new(),
        chartjs_canvas_fit: None,
        index_axes: None,
        chartjs_annotations: Vec::new(),
    })
}

fn check_unknown_keys(top: &Map<String, Value>) -> Result<(), String> {
    super::check_object(
        top,
        &[
            "mark",
            "data",
            "encoding",
            "$schema",
            "width",
            "height",
            "title",
            "background",
            "config",
        ],
        "",
    )?;
    if super::read_mark_name(top) != Some("tick") {
        return Err("tick mark must be \"tick\" or an object with type \"tick\"".into());
    }
    if let Some(mark) = top.get("mark").and_then(Value::as_object) {
        super::check_object(
            mark,
            &["type", "orient", "color", "opacity", "size", "thickness"],
            "mark",
        )?;
    }
    if let Some(data) = top.get("data").and_then(Value::as_object) {
        if data.contains_key("url") {
            return Err("tick mark does not support URL data; provide inline data.values".into());
        }
        super::check_object(data, &["values"], "data")?;
    }
    if let Some(config) = top.get("config").and_then(Value::as_object) {
        super::check_object(config, &["view", "axis"], "config")?;
        if let Some(view) = config.get("view").and_then(Value::as_object) {
            super::check_object(view, &[], "config.view")?;
        }
        if let Some(axis) = config.get("axis").and_then(Value::as_object) {
            super::check_object(axis, &["grid", "gridOpacity"], "config.axis")?;
        }
    }
    if top.contains_key("transform") {
        return Err("tick mark does not support transform".into());
    }
    let encoding = top
        .get("encoding")
        .and_then(Value::as_object)
        .ok_or_else(|| "tick mark requires an encoding object".to_string())?;
    let units = [("x", "x2"), ("y", "y2")]
        .into_iter()
        .filter(|(channel, _)| {
            super::time_bars::covers_units(encoding, channel)
                || bin_ends(encoding, channel).is_some()
        })
        .map(|(_, end)| end);
    let channels: Vec<&str> = ["x", "y", "color", "size", "opacity"]
        .into_iter()
        .chain(units)
        .collect();
    super::check_object(encoding, &channels, "encoding")?;
    for key in ["x", "y"] {
        if let Some(channel) = encoding.get(key).and_then(Value::as_object) {
            let allowed: &[&str] = if channel.contains_key("field") {
                &["field", "type", "sort", "bin"]
            } else {
                &["field", "type", "sort", "value"]
            };
            super::check_object(channel, allowed, &format!("encoding.{key}"))?;
        }
    }
    for key in ["color", "size", "opacity"] {
        if let Some(channel) = encoding.get(key).and_then(Value::as_object) {
            let allowed: &[&str] = if key == "color" {
                &["field", "type", "value", "sort"]
            } else {
                &["field", "type", "value"]
            };
            super::check_object(channel, allowed, &format!("encoding.{key}"))?;
        }
    }
    Ok(())
}

fn preflight_rows(
    top: &Map<String, Value>,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    let values = top
        .get("data")
        .and_then(Value::as_object)
        .and_then(|data| data.get("values"))
        .and_then(Value::as_array)
        .ok_or_else(|| "tick mark requires inline data.values".to_string())?;
    for (limit, name) in [
        (limits.max_total_data_points, "max_total_data_points"),
        (
            limits.max_categorical_primitives,
            "max_categorical_primitives",
        ),
    ] {
        if values.len() > limit {
            return Err(format!(
                "tick mark count {} exceeds {name} limit {limit} (pre-allocation)",
                values.len()
            ));
        }
    }
    Ok(())
}

fn preflight_category_limits(
    top: &Map<String, Value>,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    let values = top
        .get("data")
        .and_then(Value::as_object)
        .and_then(|data| data.get("values"))
        .and_then(Value::as_array)
        .ok_or_else(|| "tick mark requires inline data.values".to_string())?;
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(());
    };

    let x_field = preflight_category_position_field(values, encoding, "x");
    let y_field = preflight_category_position_field(values, encoding, "y");
    let color_field = encoding
        .get("color")
        .and_then(Value::as_object)
        .filter(|channel| !channel.contains_key("value"))
        .and_then(|channel| channel.get("field"))
        .and_then(Value::as_str);

    let mut x_categories = HashSet::<Cow<'_, str>>::new();
    let mut y_categories = HashSet::<Cow<'_, str>>::new();
    let mut color_categories = HashSet::<Cow<'_, str>>::new();
    for value in values {
        let Some(record) = value.as_object() else {
            continue;
        };
        if let Some(field) = x_field
            && let Some(value) = record.get(field).filter(|value| !value.is_null())
            && let Some(label) = category_label_for_preflight(value)
        {
            check_preflight_label_length(label.as_ref(), limits, "x")?;
            if x_categories.insert(label)
                && x_categories.len().saturating_add(y_categories.len()) > limits.max_categories
            {
                return Err(format!(
                    "tick mark category count exceeds max_categories limit {} (pre-allocation)",
                    limits.max_categories
                ));
            }
        }
        if let Some(field) = y_field
            && let Some(value) = record.get(field).filter(|value| !value.is_null())
            && let Some(label) = category_label_for_preflight(value)
        {
            check_preflight_label_length(label.as_ref(), limits, "y")?;
            if y_categories.insert(label)
                && x_categories.len().saturating_add(y_categories.len()) > limits.max_categories
            {
                return Err(format!(
                    "tick mark category count exceeds max_categories limit {} (pre-allocation)",
                    limits.max_categories
                ));
            }
        }

        if let Some(field) = color_field
            && let Some(value) = record.get(field).filter(|value| !value.is_null())
            && let Some(label) = category_label_for_preflight(value)
        {
            check_preflight_label_length(label.as_ref(), limits, "color")?;
            if color_categories.insert(label) && color_categories.len() > limits.max_series {
                return Err(format!(
                    "tick mark series count exceeds max_series limit {} (pre-allocation)",
                    limits.max_series
                ));
            }
        }
    }
    Ok(())
}

fn preflight_category_position_field<'a>(
    values: &'a [Value],
    encoding: &'a Map<String, Value>,
    channel: &str,
) -> Option<&'a str> {
    let object = encoding.get(channel)?.as_object()?;
    let field = object.get("field")?.as_str()?;
    match object.get("type") {
        Some(Value::String(kind)) => {
            matches!(kind.as_str(), "nominal" | "ordinal").then_some(field)
        }
        Some(Value::Null) | None => values
            .iter()
            .filter_map(Value::as_object)
            .filter_map(|record| record.get(field))
            .filter(|value| !value.is_null())
            .find_map(|value| match value {
                Value::String(_) | Value::Bool(_) => Some(true),
                Value::Number(_) => Some(false),
                _ => None,
            })
            .and_then(|is_category| is_category.then_some(field)),
        Some(_) => None,
    }
}

fn category_label_for_preflight(value: &Value) -> Option<Cow<'_, str>> {
    match value {
        Value::String(label) => Some(Cow::Borrowed(label)),
        Value::Number(number) => Some(Cow::Owned(number.to_string())),
        Value::Bool(value) => Some(Cow::Borrowed(if *value { "true" } else { "false" })),
        _ => None,
    }
}

fn check_preflight_label_length(
    label: &str,
    limits: &crate::guard::InputLimits,
    channel: &str,
) -> Result<(), String> {
    if label.len() > limits.max_label_bytes {
        return Err(format!(
            "tick mark {channel} category label length {} exceeds max_label_bytes limit {} (pre-allocation)",
            label.len(),
            limits.max_label_bytes
        ));
    }
    Ok(())
}

fn validate_schema(top: &Map<String, Value>) -> Result<(), String> {
    let mut validation_top = top
        .iter()
        .filter(|(key, _)| key.as_str() != "data")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<Map<String, Value>>();
    validation_top.insert("data".into(), serde_json::json!({"values": []}));
    crate::frontend::vegalite::bin::forget_ranges(&mut validation_top);
    serde_json::from_value::<crate::schema::vegalite::VegaLiteSpec>(Value::Object(validation_top))
        .map(|_| ())
        .map_err(|error| format!("invalid tick mark spec: {error}"))
}

fn position_channel(
    encoding: &Map<String, Value>,
    channel: &str,
    records: &[Map<String, Value>],
) -> Result<Option<PositionChannel>, String> {
    let Some(value) = encoding.get(channel).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let object = value
        .as_object()
        .ok_or_else(|| format!("encoding.{channel} must be an object"))?;
    let field = object
        .get("field")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("encoding.{channel}.field must be a string"))?;
    let kind = position_kind(records, object.get("type"), field, channel)?;
    let second = encoding.get(&format!("{channel}2"));
    let mut derived = false;
    let mut end = None;
    let mut bins = None;
    if super::time_bars::covers_units(encoding, channel) {
        end = second
            .and_then(|second| second.get("field"))
            .and_then(Value::as_str);
    } else if let Some((start, stop)) = bin_ends(encoding, channel) {
        if kind != PositionKind::Quantitative {
            return Err(format!(
                "encoding.{channel}.bin is only supported on numbers"
            ));
        }
        if super::fields::is_constant(stop) {
            return Err(format!(
                "encoding.{channel}2.datum is not supported at the end of bins"
            ));
        }
        end = Some(stop);
        let second = second.and_then(Value::as_object);
        derived = second.is_some_and(|second| super::bin::is_derived_end(object, second));
        bins = second
            .and_then(Bins::derived)
            .or_else(|| Bins::of(records.iter(), start, stop));
    } else if object
        .get("bin")
        .is_some_and(|bin| !matches!(bin, Value::Null | Value::Bool(false)))
    {
        return Err(format!(
            "encoding.{channel}.bin \"binned\" needs the ends of the bins in encoding.{channel}2"
        ));
    }
    Ok(Some(PositionChannel {
        field: field.to_owned(),
        end: end.map(str::to_owned),
        bins,
        derived,
        kind,
    }))
}

pub(super) fn preflight_tick_limits(
    top: &Map<String, Value>,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    preflight_rows(top, limits)?;
    preflight_category_limits(top, limits)
}

fn position_kind(
    records: &[Map<String, Value>],
    field_type: Option<&Value>,
    field: &str,
    channel: &str,
) -> Result<PositionKind, String> {
    match field_type {
        Some(Value::String(value)) => match value.as_str() {
            "nominal" | "ordinal" => Ok(PositionKind::Category),
            "quantitative" => Ok(PositionKind::Quantitative),
            "temporal" => Ok(PositionKind::Temporal),
            _ => Err(format!(
                "encoding.{channel}.type must be quantitative, temporal, nominal, or ordinal"
            )),
        },
        Some(Value::Null) | None => records
            .iter()
            .filter_map(|record| record.get(field).filter(|value| !value.is_null()))
            .find_map(|value| match value {
                Value::Number(_) => Some(PositionKind::Quantitative),
                Value::String(_) | Value::Bool(_) => Some(PositionKind::Category),
                _ => None,
            })
            .ok_or_else(|| format!("encoding.{channel} position type cannot be inferred")),
        Some(_) => Err(format!("encoding.{channel}.type must be a string")),
    }
}

fn position(
    record: &Map<String, Value>,
    channel: &PositionChannel,
    domain: &mut CategoryDomain,
    row: usize,
    name: &str,
) -> Result<VegaTickPosition, String> {
    let value = record
        .get(&channel.field)
        .filter(|value| !value.is_null())
        .ok_or_else(|| {
            format!(
                "tick data.values[{row}].{} is missing or null",
                channel.field
            )
        })?;
    match channel.kind {
        PositionKind::Category => Ok(VegaTickPosition::Category(domain.index(
            value,
            super::field_category(record, Some(&channel.field)),
            row,
            name,
        )?)),
        PositionKind::Quantitative => {
            let number = |field: &str, value: Option<&Value>| {
                value
                    .and_then(Value::as_f64)
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| {
                        format!("tick data.values[{row}].{field} must be a finite number")
                    })
            };
            let start = number(&channel.field, Some(value))?;
            Ok(match &channel.end {
                Some(end) => VegaTickPosition::Bin(start, number(end, record.get(end))?),
                None => VegaTickPosition::Quantitative(start),
            })
        }
        PositionKind::Temporal => {
            let start = crate::temporal::vega_millis(&channel.field, value)
                .map_err(|error| format!("tick data.values[{row}].{}: {error}", channel.field))?;
            let end = channel.end.as_ref().and_then(|end| record.get(end));
            match end.filter(|end| !end.is_null()) {
                Some(end) => crate::temporal::vega_millis(&channel.field, end)
                    .map(|end| VegaTickPosition::Unit(start, end))
                    .map_err(|error| format!("tick data.values[{row}].{}: {error}", channel.field)),
                None => Ok(VegaTickPosition::Temporal(start)),
            }
        }
    }
}

fn parse_style_source(
    encoding: &Map<String, Value>,
    channel: &str,
) -> Result<Option<ChannelSource>, String> {
    let Some(value) = encoding.get(channel).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let object = value
        .as_object()
        .ok_or_else(|| format!("encoding.{channel} must be an object"))?;
    let field = object.get("field");
    let field = match field {
        Some(Value::String(field)) => Some(field.clone()),
        Some(_) => return Err(format!("encoding.{channel}.field must be a string")),
        None => None,
    };
    let has_value = object.contains_key("value");
    if field.is_some() == has_value {
        return Err(format!(
            "encoding.{channel} must specify exactly one of field or value"
        ));
    }
    if let Some(field_type) = object.get("type").filter(|value| !value.is_null())
        && !field_type.is_string()
    {
        return Err(format!("encoding.{channel}.type must be a string"));
    }
    Ok(field.map_or_else(
        || Some(ChannelSource::Value(object["value"].clone())),
        |field| Some(ChannelSource::Field(field)),
    ))
}

fn validate_style_source_type(
    encoding: &Map<String, Value>,
    channel: &str,
    source: Option<&ChannelSource>,
) -> Result<(), String> {
    let Some(ChannelSource::Field(_)) = source else {
        return Ok(());
    };
    let field_type = super::channel_type(encoding, channel);
    let valid = match channel {
        "color" => {
            field_type.is_none_or(|kind| matches!(kind, "nominal" | "ordinal" | "quantitative"))
        }
        "size" | "opacity" => field_type.is_none_or(|kind| kind == "quantitative"),
        _ => false,
    };
    if !valid {
        let expected = if channel == "color" {
            "nominal, ordinal or quantitative"
        } else {
            "quantitative"
        };
        return Err(format!("encoding.{channel}.type must be {expected}"));
    }
    Ok(())
}

fn category_domain_for_style(
    records: &[Map<String, Value>],
    source: Option<&ChannelSource>,
    channel: &str,
) -> Result<CategoryDomain, String> {
    let Some(ChannelSource::Field(field)) = source else {
        return Ok(CategoryDomain::default());
    };
    let mut domain = CategoryDomain::default();
    for (row, record) in records.iter().enumerate() {
        let value = record
            .get(field)
            .filter(|value| !value.is_null())
            .ok_or_else(|| format!("tick data.values[{row}].{field} for {channel} is missing"))?;
        domain.index(
            value,
            super::field_category(record, Some(field)),
            row,
            channel,
        )?;
    }
    Ok(domain)
}

fn field_source(source: Option<&ChannelSource>) -> Option<&String> {
    match source {
        Some(ChannelSource::Field(field)) => Some(field),
        _ => None,
    }
}

fn channel_value(source: Option<&ChannelSource>) -> Option<&Value> {
    match source {
        Some(ChannelSource::Value(value)) => Some(value),
        _ => None,
    }
}

fn finite_numeric_field(
    record: &Map<String, Value>,
    field: &str,
    channel: &str,
    row: usize,
) -> Result<f64, String> {
    record
        .get(field)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
        .ok_or_else(|| {
            format!("tick data.values[{row}].{field} for encoding.{channel} must be finite numeric")
        })
}

fn numeric_domain(records: &[Map<String, Value>], field: &str) -> Option<(f64, f64)> {
    let mut values = records
        .iter()
        .filter_map(|record| record.get(field).and_then(Value::as_f64))
        .filter(|value| value.is_finite());
    let first = values.next()?;
    Some(values.fold((first, first), |(min, max), value| {
        (min.min(value), max.max(value))
    }))
}

fn map_domain(value: f64, domain: (f64, f64), range: (f64, f64)) -> f64 {
    let (min, max) = domain;
    let fraction = if min == max {
        0.5
    } else {
        let scale = min.abs().max(max.abs()).max(1.0);
        ((value / scale - min / scale) / (max / scale - min / scale)).clamp(0.0, 1.0)
    };
    range.0 + fraction * (range.1 - range.0)
}

/// Vega-Lite's default tick orientation: across the axis of the measure (`x` when both
/// are), or of time when neither is. `None` when neither channel is continuous.
fn default_orient(
    x: Option<&PositionChannel>,
    y: Option<&PositionChannel>,
) -> Option<VegaTickOrient> {
    let is = |channel: Option<&PositionChannel>, kind: PositionKind| {
        // Bins count as dates without one.
        channel.is_some_and(|channel| channel.kind == kind && channel.bins.is_none())
    };
    for kind in [PositionKind::Quantitative, PositionKind::Temporal] {
        match (is(x, kind), is(y, kind)) {
            (true, false) => return Some(VegaTickOrient::Vertical),
            (false, true) => return Some(VegaTickOrient::Horizontal),
            (true, true) if kind == PositionKind::Quantitative => {
                return Some(VegaTickOrient::Vertical);
            }
            _ => {}
        }
    }
    None
}

fn parse_orient(mark: Option<&Map<String, Value>>) -> Result<Option<VegaTickOrient>, String> {
    match mark
        .and_then(|mark| mark.get("orient"))
        .filter(|value| !value.is_null())
    {
        None => Ok(None),
        Some(Value::String(value)) if value == "horizontal" => Ok(Some(VegaTickOrient::Horizontal)),
        Some(Value::String(value)) if value == "vertical" => Ok(Some(VegaTickOrient::Vertical)),
        Some(_) => Err("mark.orient must be \"horizontal\" or \"vertical\"".into()),
    }
}

fn parse_nonnegative(
    value: &Value,
    path: &str,
    limits: &crate::guard::InputLimits,
) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|value| value.is_finite() && *value >= 0.0 && *value <= limits.max_dimension_px)
        .ok_or_else(|| format!("{path} must be a finite number between 0 and max_dimension_px"))
}

fn parse_opacity(value: &Value, path: &str) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
        .ok_or_else(|| format!("{path} must be between 0 and 1"))
}

fn parse_color_value(value: &Value, path: &str) -> Result<Color, String> {
    value
        .as_str()
        .and_then(parse_color)
        .ok_or_else(|| format!("{path} must be a valid CSS color"))
}

/// The tick lengths of Vega-Lite's default `size` scale at its default step.
const TICK_SIZE_RANGE: (f64, f64) = (2.0, 19.0);

fn palette_color_for(palette: &[Color], index: usize) -> Color {
    palette
        .get(index % palette.len().max(1))
        .copied()
        .unwrap_or(Color {
            r: 76,
            g: 120,
            b: 168,
            a: 1.0,
        })
}

fn make_series(name: String, color: Color) -> Series {
    Series {
        legend_stroke: None,
        name,
        values: Vec::new(),
        points: Vec::new(),
        fill: vec![color],
        stroke: vec![color],
        stroke_width: 1.0,
        area: false,
        area_fill: None,
        interpolation: LineInterpolation::Linear,
        span_gaps: false,
        step_mode: None,
        line_style: None,
        series_type: SeriesType::Line,
        stack: None,
        bar_geometry: None,
        point_radius: None,
        point_fill: None,
        trail_widths: None,
        violin_samples: Vec::new(),
        box_points: Vec::new(),
        tree: Vec::new(),
        links: Vec::new(),
        value_axis: 0,
        index_scale: 0,
        color_index_offset: 0,
        past_label_values: Vec::new(),
        flex_spans: None,
        arc_border_widths: None,
        data_label: None,
        bar_starts: None,
        financial: None,
    }
}

fn make_axis(channel: Option<&PositionChannel>, grid: AxisGrid) -> AxisSpec {
    let temporal = channel.is_some_and(|channel| channel.kind == PositionKind::Temporal);
    let bins = channel.and_then(|channel| channel.bins);
    AxisSpec {
        title: None,
        min: bins.map(|bins| bins.extent.0),
        max: bins.map(|bins| bins.extent.1),
        suggested_min: None,
        suggested_max: None,
        begin_at_zero: false,
        offset: false,
        band_padding: crate::ir::BandPadding::default(),
        grid,
        border: AxisBorder::default(),
        scale_kind: if temporal {
            ScaleKind::Time
        } else {
            ScaleKind::Linear
        },
        time: temporal.then(crate::ir::TimeOptions::default),
        ticks: crate::ir::AxisTickOptions {
            // The size of bins that came with the data is not known for sure.
            step_size: bins
                .filter(|_| channel.is_some_and(|channel| channel.derived))
                .and_then(|bins| bins.step),
            ..Default::default()
        },
        top: false,
    }
}

fn make_theme(top: &Map<String, Value>) -> Result<crate::ir::Theme, String> {
    let mut theme = vegalite_theme();
    if let Some(background) = top.get("background").filter(|value| !value.is_null()) {
        theme.background = Some(parse_color_value(background, "background")?);
    }
    Ok(theme)
}

fn parse_title(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(Value::Object(object)) => object
            .get("text")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned),
        _ => None,
    }
}

fn dimension(value: Option<&Value>, name: &str) -> Result<Option<f64>, String> {
    match value.filter(|value| !value.is_null()) {
        None => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|value| value.is_finite() && *value > 0.0)
            .map(Some)
            .ok_or_else(|| format!("{name} must be a positive finite number")),
    }
}

fn temporal_positions(
    marks: &[VegaTickMark],
    x_axis: bool,
    channel: Option<&PositionChannel>,
) -> XPositions {
    if !channel.is_some_and(|channel| channel.kind == PositionKind::Temporal) {
        return XPositions::Category;
    }
    let mut values = marks
        .iter()
        .flat_map(|mark| if x_axis { mark.x } else { mark.y }.on_scale())
        .filter_map(|position| match position {
            ErrorPosition::Temporal(value) => Some(value),
            _ => None,
        })
        .collect::<Vec<_>>();
    values.sort_unstable();
    values.dedup();
    XPositions::Temporal {
        unix_millis: values,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_scaling_handles_equal_and_extreme_domains() {
        assert_eq!(map_domain(4.0, (4.0, 4.0), (0.0, 1.0)), 0.5);
        assert_eq!(
            map_domain(-f64::MAX, (-f64::MAX, f64::MAX), (0.0, 1.0)),
            0.0
        );
        assert_eq!(map_domain(f64::MAX, (-f64::MAX, f64::MAX), (0.0, 1.0)), 1.0);
    }
}
