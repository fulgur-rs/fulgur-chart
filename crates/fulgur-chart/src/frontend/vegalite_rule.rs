//! Parser for Vega-Lite's Cartesian `rule` mark subset.

use super::channels::{Number, Paint, RecordColor, RecordStyles};
use super::*;
use crate::ir::{
    AxisBorder, AxisGrid, AxisSpec, ChartKind, ChartSpec, Color, Decimation, LegendOptions,
    LegendPos, ScaleKind, Series, SeriesType, SizeMode, VegaRuleData, VegaRulePosition,
    VegaRuleSegment, VegaRuleShape, XPositions,
};
use serde_json::{Map, Value};
use std::borrow::Borrow;
use std::collections::HashMap;

/// `config.rule.color`.
const DEFAULT_RULE_COLOR: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 1.0,
};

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
        index: usize,
        channel: &str,
    ) -> Result<usize, String> {
        let value_type = match value {
            Value::String(_) => CategoryValueType::String,
            Value::Number(_) => CategoryValueType::Number,
            Value::Bool(_) => CategoryValueType::Boolean,
            _ => unreachable!("category values are validated before indexing"),
        };
        if self
            .value_types
            .get(&label)
            .is_some_and(|existing| *existing != value_type)
        {
            return Err(format!(
                "rule data.values[{index}].{channel} category label {label:?} has conflicting JSON value types"
            ));
        }
        self.value_types.insert(label.clone(), value_type);
        if let Some(index) = self.indexes.get(&label) {
            return Ok(*index);
        }
        let category_index = self.labels.len();
        self.labels.push(label.clone());
        self.indexes.insert(label, category_index);
        Ok(category_index)
    }
}

pub(super) fn parse_rule_spec(
    top: &Map<String, Value>,
    limits: &crate::guard::InputLimits,
    scale_overrides: &super::super::vegalite_composition::VegaUnitScaleOverrides,
    color_time_key: Option<&super::timeunit::ColorTimeKey>,
    looks: &RecordStyles,
    strict: bool,
) -> Result<ChartSpec, String> {
    let mark_name = super::read_mark_name(top).unwrap_or_default();
    let range_mark = matches!(mark_name, "bar" | "rect");
    check_unknown_keys(top)?;
    preflight_stroke_dash_length(top.get("mark"))?;
    let values = top
        .get("data")
        .and_then(Value::as_object)
        .and_then(|data| data.get("values"))
        .and_then(Value::as_array)
        .ok_or_else(|| "rule mark requires inline data.values".to_string())?;
    if values.len() > limits.max_total_data_points {
        return Err(format!(
            "rule mark point count {} exceeds max_total_data_points limit {} (pre-allocation)",
            values.len(),
            limits.max_total_data_points
        ));
    }
    if values.len() > limits.max_categorical_primitives {
        return Err(format!(
            "rule mark count {} exceeds max_categorical_primitives limit {} (pre-allocation)",
            values.len(),
            limits.max_categorical_primitives
        ));
    }
    // Without strict mode, unknown options of the whole chart are no concern of a bar.
    validate_schema(top, strict || own_rows(top).is_none())?;
    super::temporal_config(top)?;

    let mark = top.get("mark").and_then(Value::as_object);
    let encoding = top
        .get("encoding")
        .and_then(Value::as_object)
        .ok_or_else(|| "rule mark requires an encoding object".to_string())?;
    let mut records = super::parse_data_values(top.get("data"))?;
    if records.is_empty() && own_rows(top).is_none() {
        return Err("rule mark data.values must contain at least one record".into());
    }
    if range_mark {
        retain_binned_records(encoding, &mut records);
    }
    if records.is_empty() && own_rows(top).is_none() {
        return Err("binned bar has no record with a bin".into());
    }

    let x_field = super::channel_field(encoding, "x");
    let y_field = super::channel_field(encoding, "y");
    let x2_field = super::channel_field(encoding, "x2");
    let y2_field = super::channel_field(encoding, "y2");
    let has_x = channel_present(encoding, "x");
    let has_y = channel_present(encoding, "y");
    let has_x2 = channel_present(encoding, "x2");
    let has_y2 = channel_present(encoding, "y2");
    if !has_x && !has_y {
        return Err("rule mark requires encoding.x or encoding.y".into());
    }
    if has_x2 && !has_x {
        return Err("encoding.x2 requires encoding.x".into());
    }
    if has_y2 && !has_y {
        return Err("encoding.y2 requires encoding.y".into());
    }
    let across_time = super::time_bars::across(top);
    let across = own_rows(top);
    if range_mark && !has_x2 && !has_y2 && across.is_none() {
        return Err(format!(
            "ranged {mark_name} mark requires encoding.x2 or encoding.y2"
        ));
    }
    let x_kind = x_field
        .as_deref()
        .map(|field| position_kind(&records, encoding, "x", field))
        .transpose()?;
    let y_kind = y_field
        .as_deref()
        .map(|field| position_kind(&records, encoding, "y", field))
        .transpose()?;
    if let (Some(kind), Some(field)) = (x_kind, x2_field.as_deref()) {
        validate_endpoint_kind(&records, encoding, "x2", field, kind)?;
    }
    if let (Some(kind), Some(field)) = (y_kind, y2_field.as_deref()) {
        validate_endpoint_kind(&records, encoding, "y2", field, kind)?;
    }

    // A bar over bins, or one with an aggregate on its other axis, spans that axis from the
    // zero baseline (histograms: x / x2 bins with a y count). Others mark a place on it.
    // `write_range_orientation` turned the aggregate into an orientation.
    let orient = mark
        .and_then(|mark| mark.get("orient"))
        .and_then(Value::as_str);
    let from_base = |ranged: &str, along: &str| {
        is_binned(encoding, ranged) || across == Some(ranged) || orient == Some(along)
    };
    let x_baseline = mark_name == "bar"
        && (has_y2 || across == Some("y"))
        && !has_x2
        && y_field.is_some()
        && x_kind == Some(PositionKind::Quantitative)
        && from_base("y", "horizontal");
    let y_baseline = mark_name == "bar"
        && (has_x2 || across == Some("x"))
        && !has_y2
        && x_field.is_some()
        && y_kind == Some(PositionKind::Quantitative)
        && from_base("x", "vertical");
    if across.is_none() || x_baseline || y_baseline {
        check_bar_orient(mark, has_x2, has_y2, x_baseline, y_baseline)?;
    }
    // A rule with both positions and no range runs along its orientation, from the baseline
    // of a number or the start of any other axis.
    let base = |baseline: bool| baseline.then_some(VegaRulePosition::Baseline);
    let (mut x_from, mut y_from) = (base(x_baseline), base(y_baseline));
    if mark_name == "rule"
        && !has_x2
        && !has_y2
        && let (Some(x_kind), Some(y_kind)) = (x_kind, y_kind)
    {
        let numeric = |kind| kind == PositionKind::Quantitative;
        let vertical = rule_is_vertical(mark, encoding, x_kind, y_kind)?;
        if vertical != Some(false) {
            y_from = base(numeric(y_kind)).or(Some(VegaRulePosition::DomainStart));
        }
        if vertical != Some(true) {
            x_from = base(numeric(x_kind)).or(Some(VegaRulePosition::DomainStart));
        }
    }

    let mut x_categories = CategoryDomain::default();
    let mut y_categories = CategoryDomain::default();
    let mut raw_segments = Vec::with_capacity(records.len());
    for (index, record) in records.iter().enumerate() {
        let (x1, y1, x2, y2) = match (x_field.as_deref(), y_field.as_deref()) {
            (Some(x_field), None) => {
                let x = position(
                    record,
                    x_field,
                    x_kind.expect("x field has a kind"),
                    &mut x_categories,
                    index,
                    "x",
                )?;
                if let Some(field) = x2_field.as_deref() {
                    let x2 = position(
                        record,
                        field,
                        x_kind.expect("x field has a kind"),
                        &mut x_categories,
                        index,
                        "x2",
                    )?;
                    let center = VegaRulePosition::FullAxisCenter;
                    (x, center, x2, center)
                } else {
                    (
                        x,
                        VegaRulePosition::FullAxisStart,
                        x,
                        VegaRulePosition::FullAxisEnd,
                    )
                }
            }
            (None, Some(y_field)) => {
                let y = position(
                    record,
                    y_field,
                    y_kind.expect("y field has a kind"),
                    &mut y_categories,
                    index,
                    "y",
                )?;
                if let Some(field) = y2_field.as_deref() {
                    let y2 = position(
                        record,
                        field,
                        y_kind.expect("y field has a kind"),
                        &mut y_categories,
                        index,
                        "y2",
                    )?;
                    let center = VegaRulePosition::FullAxisCenter;
                    (center, y, center, y2)
                } else {
                    // Vega draws it from the right, where its dashes begin.
                    (
                        VegaRulePosition::FullAxisEnd,
                        y,
                        VegaRulePosition::FullAxisStart,
                        y,
                    )
                }
            }
            (Some(x_field), Some(y_field)) => {
                let x1 = position(
                    record,
                    x_field,
                    x_kind.expect("x field has a kind"),
                    &mut x_categories,
                    index,
                    "x",
                )?;
                let y1 = position(
                    record,
                    y_field,
                    y_kind.expect("y field has a kind"),
                    &mut y_categories,
                    index,
                    "y",
                )?;
                let x2 = if let Some(field) = x2_field.as_deref() {
                    position(
                        record,
                        field,
                        x_kind.expect("x field has a kind"),
                        &mut x_categories,
                        index,
                        "x2",
                    )?
                } else {
                    x_from.unwrap_or(x1)
                };
                let y2 = if let Some(field) = y2_field.as_deref() {
                    position(
                        record,
                        field,
                        y_kind.expect("y field has a kind"),
                        &mut y_categories,
                        index,
                        "y2",
                    )?
                } else {
                    y_from.unwrap_or(y1)
                };
                (x1, y1, x2, y2)
            }
            (None, None) => unreachable!("the rule position channels were checked"),
        };
        raw_segments.push((x1, y1, x2, y2));
    }
    // A stacked histogram ranks categories by the summed measure, as stacked bars do.
    let value_channel = if y_baseline { "y" } else { "x" };
    let stacked = ((x_baseline || y_baseline)
        && super::measures_numbers(encoding, value_channel)
        && super::value_stack(encoding, value_channel)? != super::StackMode::Overlay)
        .then_some(value_channel);
    let orders = super::sort::CategoryOrders::from_encoding(encoding, stacked)?;
    for (channel, kind, field, field2, categories) in [
        ("x", x_kind, &x_field, &x2_field, &mut x_categories),
        ("y", y_kind, &y_field, &y2_field, &mut y_categories),
    ] {
        let Some(field) = field.as_deref() else {
            continue;
        };
        if kind != Some(PositionKind::Category) {
            super::sort::check_measure_sort(encoding, channel)?;
            continue;
        }
        let order = orders.ranged_categories(channel, &records, field, field2.as_deref());
        let moved = super::sort::reorder_labels(&mut categories.labels, &order);
        let reindex = |position: &mut VegaRulePosition| {
            if let VegaRulePosition::Category(index) = position {
                *index = moved[*index];
            }
        };
        for (x1, y1, x2, y2) in &mut raw_segments {
            if channel == "x" {
                reindex(x1);
                reindex(x2);
            } else {
                reindex(y1);
                reindex(y2);
            }
        }
    }

    let continuous_color = has_continuous_color(mark_name, encoding);
    // Numbers split bars into series like names, in the colors of their scale.
    let is_bar = mark_name == "bar";
    let number_series = is_bar && super::channel_type(encoding, "color") == Some("quantitative");
    let (color_field, color_value) = parse_color_channel(encoding, continuous_color || is_bar)?;
    if color_field.is_some() && color_value.is_some() {
        return Err("encoding.color must specify field or value, not both".into());
    }
    let legend_title = color_field.clone();
    let number_field = color_field.as_deref().filter(|_| continuous_color);
    let (number_colors, mut color_ramp) = match number_field {
        Some(field) => {
            // The color range knows a descending scale.
            if encoding["color"].get("sort").and_then(Value::as_str) != Some("descending") {
                super::sort::check_continuous_sort(encoding, "color")?;
            }
            let domain = scale_overrides.color_extent();
            continuous_colors(&records, field, &scale_overrides.color_range, domain)?
        }
        None => (Vec::new(), None),
    };
    // From here on, the colors of a discrete scale.
    let color_field = color_field.filter(|_| !continuous_color);
    if let Some(field) = color_field.as_deref() {
        super::validate_category(&records, field)?;
    }
    let mut local_color_domain = CategoryDomain::default();
    if let Some(field) = color_field.as_deref() {
        for (index, record) in records.iter().enumerate() {
            let value = record
                .get(field)
                .expect("color fields are validated before building their domain");
            local_color_domain.index(
                value,
                super::field_category(record, Some(field)),
                index,
                "color",
            )?;
        }
    }
    // Ascending unless `color.sort` says otherwise, for the legend and the stack alike.
    let color_categories = match color_field.as_deref() {
        Some(field) => orders.channel_categories("color", &records, Some(field)),
        None => Vec::new(),
    };
    let color_domain = scale_overrides
        .color_categories
        .as_deref()
        .unwrap_or(&color_categories);
    if color_field.is_some() && color_domain.len() > limits.max_series {
        return Err(format!(
            "rule mark series count {} exceeds max_series limit {}",
            color_domain.len(),
            limits.max_series
        ));
    }
    let mut color_indexes = HashMap::new();
    if color_field.is_some() {
        color_indexes.reserve(color_domain.len());
        for (index, category) in color_domain.iter().enumerate() {
            color_indexes.entry(category.as_str()).or_insert(index);
        }
    }
    let palette = scale_overrides
        .color_range
        .palette(color_domain, scale_overrides.color_numeric_domain);
    let palette_color = |index: usize| palette[index % palette.len()];
    if number_series {
        let domain = scale_overrides.color_numeric_domain;
        color_ramp = scale_overrides.color_range.ramp(color_domain, domain);
    }
    let mark_color = mark
        .and_then(|mark| mark.get("color"))
        .filter(|value| !value.is_null())
        .map(|value| parse_color_value(value, "mark.color"))
        .transpose()?
        .unwrap_or(if range_mark {
            VEGALITE_PALETTE[0]
        } else {
            DEFAULT_RULE_COLOR
        });
    let color_constant = color_value
        .map(|value| {
            super::parse_color(&value)
                .ok_or_else(|| String::from("rule mark encoding.color.value must be a valid color"))
        })
        .transpose()?;
    let opacity = mark
        .and_then(|mark| mark.get("opacity"))
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_f64()
                .ok_or_else(|| String::from("mark.opacity must be a number"))
        })
        .transpose()?
        .unwrap_or(1.0);
    if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
        return Err("mark.opacity must be between 0 and 1".into());
    }
    let stroke_width = mark
        .and_then(|mark| mark.get("strokeWidth"))
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_f64()
                .filter(|width| width.is_finite() && *width >= 0.0)
                .ok_or_else(|| {
                    String::from("mark.strokeWidth must be a finite non-negative number")
                })
        })
        .transpose()?
        .unwrap_or(1.0);
    let stroke_dash = parse_stroke_dash(mark)?;
    let clip = mark
        .and_then(|mark| mark.get("clip"))
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_bool()
                .ok_or_else(|| String::from("mark.clip must be a boolean"))
        })
        .transpose()?
        .unwrap_or(false);

    let mut segments = Vec::with_capacity(raw_segments.len());
    let mut series: Vec<usize> = Vec::with_capacity(raw_segments.len());
    for (index, (x1, y1, x2, y2)) in raw_segments.into_iter().enumerate() {
        let mut color = if let Some(constant) = color_constant {
            constant
        } else if let Some(field) = color_field.as_deref() {
            let label = super::field_category(&records[index], Some(field));
            let color_index = color_indexes.get(label.as_str()).copied().unwrap_or(0);
            series.push(color_index);
            palette_color(color_index)
        } else if let Some(color) = number_colors.get(index) {
            *color
        } else {
            mark_color
        };
        let look = looks.row(index);
        let own_side = if range_mark {
            Paint::Fill
        } else {
            Paint::Stroke
        };
        for paint in [Paint::Color, own_side] {
            match look.and_then(|look| look.paint(paint)) {
                Some(RecordColor::Set(set)) => color = set,
                Some(RecordColor::Default) => color = mark_color,
                Some(RecordColor::Nothing) => color.a = 0.0,
                None => {}
            }
        }
        // The outline around a whole stack is not faded (vegalite_bar_look.rs).
        let stroke = color;
        let opacity = look
            .and_then(|look| look.number(Number::Opacity))
            .unwrap_or(opacity);
        color.a = (color.a * opacity as f32).clamp(0.0, 1.0);
        segments.push(VegaRuleSegment {
            x1,
            y1,
            x2,
            y2,
            color,
            stroke,
        });
    }

    // Parts of a facet and layers share the places.
    let whole_rows = scale_overrides.whole_rows.as_deref().map(Vec::as_slice);
    let slots = unit_slots(encoding, across_time, &records, whole_rows, &orders);
    if let Some(slots) = &slots
        && slots.count > limits.max_series
    {
        return Err(format!(
            "bar offset count {} exceeds max_series limit {}",
            slots.count, limits.max_series
        ));
    }
    let color = encoding.get("color").or_else(|| encoding.get("fill"));
    let stack_color = color_field
        .as_deref()
        .filter(|_| color.is_none_or(|color| color.get(super::bar_rows::MEASURE_KEY).is_none()));
    let mut stacks = false;
    let mut paint_order = Vec::new();
    if x_baseline || y_baseline {
        let value_channel = if y_baseline { "y" } else { "x" };
        // Vega-Lite stacks by default only when a non-position channel splits the
        // bars (color or detail here); an explicit `stack` also piles uncolored bars.
        let explicit = encoding
            .get(value_channel)
            .and_then(Value::as_object)
            .is_some_and(|channel| channel.contains_key("stack"))
            // The records of a date or a category stand on each other.
            || across.is_some()
            || !super::bar_rows::stacked_by(encoding).is_empty();
        if series.is_empty() && explicit {
            series = vec![0; segments.len()];
        }
        let is_split = stack_color.is_some_and(|field| !super::fields::is_constant(field));
        stacks = explicit || is_split;
    }
    if series.len() == segments.len() && stacks {
        let stack = super::value_stack(encoding, if y_baseline { "y" } else { "x" })?;
        let overlaid = stack == super::StackMode::Overlay;
        let (descending, order_field) =
            stack_direction(encoding, stack_color, color_time_key)?.unzip();
        let order_field = order_field.flatten();
        let stacked_by = super::bar_rows::stacked_by(encoding);
        let values = stacked_by.len().saturating_mul(records.len());
        if values > limits.max_categorical_primitives {
            return Err(format!(
                "encoding.detail has {values} values, which exceeds max_categorical_primitives \
                 limit {}",
                limits.max_categorical_primitives
            ));
        }
        // An order of its own takes the place of all others.
        let further: Vec<&str> = match (order_field, descending) {
            (Some(field), _) => vec![field],
            (None, Some(_)) => Vec::new(),
            (None, None) => stacked_by.iter().map(String::as_str).collect(),
        };
        let dates = date_channels(encoding);
        let further: Vec<(&str, bool)> = further
            .into_iter()
            .map(|field| (field, dates.contains(field)))
            .collect();
        let ranks = |listed: Option<&[String]>| -> Result<Vec<usize>, String> {
            if order_field.is_some() || stack_color.is_none() {
                return ranks_by_fields(vec![0; records.len()], &records, &further);
            }
            let ranks = stack_ranks(
                &records,
                encoding,
                color_field.as_deref(),
                &color_categories,
                color_time_key,
                listed,
            );
            let rank = |index: &usize| {
                let label = color_domain.get(*index)?;
                ranks.get(label.as_str()).copied()
            };
            let ranks: Vec<usize> = series
                .iter()
                .map(|index| rank(index).unwrap_or(0))
                .collect();
            if listed.is_some() {
                // The place in the listed domain of the colors decides alone.
                return Ok(ranks);
            }
            ranks_by_fields(ranks, &records, &further)
        };
        if overlaid && let Some(descending) = descending {
            let ranks = ranks(None)?;
            paint_order = (0..segments.len()).collect();
            paint_order.sort_by(|a, b| {
                let order = ranks[*a].cmp(&ranks[*b]);
                if descending { order.reverse() } else { order }
            });
        }
        if !overlaid {
            let whole_total = scale_overrides.stack_total;
            // The listed colors order the stacks unless `order` does, or an offset without a
            // sort of its own takes them.
            let is_taken = slots.is_some() && super::color_range::orders_offset(encoding);
            let listed = scale_overrides.stack_values.as_deref().map(Vec::as_slice);
            let ranks = ranks(listed.filter(|_| descending.is_none() && !is_taken))?;
            let direction = PileOrder {
                vertical: y_baseline,
                descending: descending.unwrap_or(y_baseline),
            };
            let places = slots.as_ref().map(|slots| slots.places.as_slice());
            stack_baseline_bars(
                &mut segments,
                (&ranks, places),
                direction,
                stack,
                whole_total,
            )?;
        }
    }

    let category_count = x_categories
        .labels
        .len()
        .saturating_add(y_categories.labels.len());
    if category_count > limits.max_categories {
        return Err(format!(
            "rule mark category count {category_count} exceeds max_categories limit {}",
            limits.max_categories
        ));
    }
    for label in x_categories
        .labels
        .iter()
        .chain(&y_categories.labels)
        .chain(&color_categories)
    {
        if label.len() > limits.max_label_bytes {
            return Err(format!(
                "rule mark category label length {} exceeds max_label_bytes limit {}",
                label.len(),
                limits.max_label_bytes
            ));
        }
    }
    let theme = make_theme(top)?;
    let grid = super::temporal_axis_grid(theme.text_color);
    let mut x_axis = make_axis(x_kind, grid.clone());
    let mut y_axis = make_axis(y_kind, grid);
    let width = dimension(top.get("width"), "width")?.unwrap_or(800.0);
    let height = dimension(top.get("height"), "height")?.unwrap_or(450.0);
    let shape = if range_mark {
        for (axis, kind) in [(&mut x_axis, x_kind), (&mut y_axis, y_kind)] {
            // Vega-Lite の既定 scale.zero: true。量的な位置スケールは 0 を含む。
            axis.begin_at_zero = kind == Some(PositionKind::Quantitative);
            // band 軸には grid を描かない。
            if kind == Some(PositionKind::Category) {
                axis.grid.display = false;
                if mark_name == "bar" {
                    axis.band_padding = if slots.is_some() {
                        crate::ir::BandPadding::OFFSET
                    } else {
                        crate::ir::BandPadding::BAR
                    };
                }
            }
        }
        // 既定の band padding: bar は barBandPaddingInner 0.1、rect は 0。
        // 片側だけの連続軸は config.bar.continuousBandSize (5px) の太さで描く。
        // カテゴリ x は band の中心に描くので、layer で x を共有する line なども
        // band 位置に揃うよう offset を立てる。
        if x_kind == Some(PositionKind::Category) {
            x_axis.offset = true;
        }
        let x_binned = is_binned(encoding, "x") && has_x2;
        let y_binned = is_binned(encoding, "y") && has_y2;
        if x_binned {
            apply_bin_axis(&mut x_axis, &segments, |segment| [segment.x1, segment.x2]);
        }
        if y_binned {
            apply_bin_axis(&mut y_axis, &segments, |segment| [segment.y1, segment.y2]);
        }
        // Bins that came with the data have no known step: their axis ticks like any other.
        for (axis, channel) in [(&mut x_axis, "x"), (&mut y_axis, "y")] {
            let definition = |channel: &str| encoding.get(channel).and_then(Value::as_object);
            let derived = definition(channel)
                .zip(definition(&format!("{channel}2")))
                .is_some_and(|(start, end)| super::bin::is_derived_end(start, end));
            if !derived {
                axis.ticks.step_size = None;
            }
        }
        // config.bar.binSpacing: 1px between adjacent bins (rect has none).
        let units = ["x", "y"].map(|channel| super::time_bars::covers_units(encoding, channel));
        let bin_spacing =
            |binned: bool| binned.then_some(if mark_name == "bar" { 1.0 } else { 0.0 });
        VegaRuleShape::Rect {
            continuous_size: 5.0,
            whole_share: if mark_name == "bar" && across.is_none() {
                0.9
            } else {
                1.0
            },
            x_ranged: has_x2 || x_baseline,
            y_ranged: has_y2 || y_baseline,
            x_spacing: bin_spacing(x_binned || units[0]),
            y_spacing: bin_spacing(y_binned || units[1]),
        }
    } else {
        VegaRuleShape::Line
    };
    let series = if color_field.is_some() {
        color_domain
            .iter()
            .enumerate()
            .map(|(index, label)| make_series(label.clone(), palette_color(index)))
            .collect()
    } else {
        Vec::new()
    };
    let title = parse_title(top.get("title"));

    let rule_x_positions = x_positions(x_kind, &segments, true);
    let rule_y_positions = x_positions(y_kind, &segments, false);
    let data = VegaRuleData {
        x_categories: x_categories.labels,
        y_categories: y_categories.labels,
        segments,
        stroke_width,
        stroke_dash,
        clip,
        shape,
        look: crate::ir::VegaBarLook::default(),
        slots,
        paint_order,
    };

    Ok(ChartSpec {
        kind: ChartKind::VegaRule(Box::new(data)),
        series,
        categories: Vec::new(),
        x_positions: rule_x_positions,
        y_positions: rule_y_positions,
        x_axis,
        y_axis,
        legend: if legend_title.is_some() {
            LegendPos::Top
        } else {
            LegendPos::None
        },
        legend_options: LegendOptions {
            vega_color_ramp: color_ramp,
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

/// The channel along which a bar with one range across it stands.
pub(super) fn channel_along(
    top: &Map<String, Value>,
    encoding: &Map<String, Value>,
) -> Option<&'static str> {
    let across = own_rows(top);
    match (
        channel_present(encoding, "x2") || across == Some("x"),
        channel_present(encoding, "y2") || across == Some("y"),
    ) {
        (true, false) => Some("y"),
        (false, true) => Some("x"),
        _ => None,
    }
}

/// The value channel a ranged bar stacks along, as `parse_rule_spec` decides it:
/// a bar ranged on one axis whose other axis is quantitative stands on the zero
/// baseline and stacks there unless `stack` overlays it. Composition uses this to
/// rank colors by the summed measure the same way.
pub(super) fn ranged_stacked_channel<R: Borrow<Map<String, Value>>>(
    top: &Map<String, Value>,
    records: &[R],
) -> Result<Option<&'static str>, String> {
    if super::read_mark_name(top) != Some("bar") {
        return Ok(None);
    }
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(None);
    };
    let Some(value_channel) = channel_along(top, encoding) else {
        return Ok(None);
    };
    let Some(field) = super::channel_field(encoding, value_channel) else {
        return Ok(None);
    };
    let quantitative = matches!(
        position_kind(records, encoding, value_channel, &field),
        Ok(PositionKind::Quantitative)
    );
    if quantitative && super::value_stack(encoding, value_channel)? != super::StackMode::Overlay {
        Ok(Some(value_channel))
    } else {
        Ok(None)
    }
}

/// Vega-Lite's `orient` of a rule with both positions and no range. `None` where neither
/// direction fits: Vega-Lite then runs it along both.
fn rule_is_vertical(
    mark: Option<&Map<String, Value>>,
    encoding: &Map<String, Value>,
    x: PositionKind,
    y: PositionKind,
) -> Result<Option<bool>, String> {
    let measure =
        |channel, kind| kind == PositionKind::Quantitative && !is_binned(encoding, channel);
    let (x_measure, y_measure) = (measure("x", x), measure("y", y));
    let specified = match mark
        .and_then(|mark| mark.get("orient"))
        .filter(|orient| !orient.is_null())
        .map(Value::as_str)
    {
        None => None,
        Some(Some("vertical")) => Some(true),
        Some(Some("horizontal")) => Some(false),
        Some(_) => return Err("mark.orient must be \"horizontal\" or \"vertical\"".into()),
    };
    let temporal = |kind| kind == PositionKind::Temporal;
    Ok(specified.or(match (x_measure, y_measure) {
        (_, true) => Some(true),
        (true, false) => Some(false),
        (false, false) if temporal(x) == temporal(y) => None,
        (false, false) => Some(temporal(x)),
    }))
}

/// A ranged bar's `mark.orient` must match the orientation its channels imply:
/// baseline bars (histograms) stand on the axis they count along, other bars run
/// along their ranged axis. Bars ranged on both axes have no orientation.
fn check_bar_orient(
    mark: Option<&Map<String, Value>>,
    has_x2: bool,
    has_y2: bool,
    x_baseline: bool,
    y_baseline: bool,
) -> Result<(), String> {
    let Some(orient) = mark
        .and_then(|mark| mark.get("orient"))
        .filter(|orient| !orient.is_null())
    else {
        return Ok(());
    };
    let implied = if y_baseline || (has_y2 && !has_x2 && !x_baseline) {
        "vertical"
    } else if x_baseline || (has_x2 && !has_y2) {
        "horizontal"
    } else {
        return Ok(());
    };
    if orient.as_str() == Some(implied) {
        Ok(())
    } else {
        Err(format!(
            "mark.orient {orient} conflicts with this ranged bar, which is {implied}"
        ))
    }
}

/// Vega-Lite filters records without a bin (null values) out of a binned channel.
fn retain_binned_records(encoding: &Map<String, Value>, records: &mut Vec<Map<String, Value>>) {
    for (channel, secondary) in [("x", "x2"), ("y", "y2")] {
        if is_binned(encoding, channel) || super::time_bars::covers_units(encoding, channel) {
            let fields = [channel, secondary].map(|name| super::channel_field(encoding, name));
            records.retain(|record| {
                fields
                    .iter()
                    .flatten()
                    .all(|field| record.get(field).is_some_and(|value| !value.is_null()))
            });
        }
    }
}

/// Drops records without a bin from a ranged bar / rect's inline data before encoding
/// aggregation, so an excluded observation cannot form a group of its own. The row
/// limit is checked on the original table first, so filtered rows still count.
pub(super) fn drop_unbinned_records(
    top: &mut Map<String, Value>,
    max_total_data_points: usize,
) -> Result<(), String> {
    let Some(encoding) = top.get("encoding").and_then(Value::as_object).cloned() else {
        return Ok(());
    };
    let Some(Value::Array(values)) = top
        .get_mut("data")
        .and_then(Value::as_object_mut)
        .and_then(|data| data.get_mut("values"))
    else {
        return Ok(());
    };
    check_record_count(values.len(), max_total_data_points)?;
    retain_binned_rows(&encoding, values);
    Ok(())
}

pub(super) fn check_record_count(count: usize, max_total_data_points: usize) -> Result<(), String> {
    if count > max_total_data_points {
        return Err(format!(
            "rule mark point count {count} exceeds max_total_data_points limit {max_total_data_points} (pre-allocation)"
        ));
    }
    Ok(())
}

/// Drop the `rows` without a bin on a binned channel of `encoding`.
pub(super) fn retain_binned_rows<R: Borrow<Value>>(
    encoding: &Map<String, Value>,
    rows: &mut Vec<R>,
) {
    for (channel, secondary) in [("x", "x2"), ("y", "y2")] {
        if is_binned(encoding, channel) || super::time_bars::covers_units(encoding, channel) {
            let fields = [channel, secondary].map(|name| super::channel_field(encoding, name));
            rows.retain(|record| {
                let Some(record) = record.borrow().as_object() else {
                    return true;
                };
                fields
                    .iter()
                    .flatten()
                    .all(|field| record.get(field).is_some_and(|value| !value.is_null()))
            });
        }
    }
}

const TOP_KEYS: [&str; 9] = [
    "mark",
    "data",
    "encoding",
    "$schema",
    "width",
    "height",
    "title",
    "background",
    "config",
];
const BAR_KEYS: [&str; 5] = ["type", "color", "opacity", "clip", "orient"];
/// Those of the times that a bar stands across, and of the values it runs along.
const ACROSS_KEYS: [&str; 4] = ["field", "type", "sort", "bandPosition"];
const VALUE_KEYS: [&str; 5] = ["field", "type", "sort", "bin", "stack"];
const COLOR_KEYS: [&str; 4] = ["field", "type", "value", "sort"];

/// The channel across which a bar without ends of its own stands here: a time, or a category
/// that shows each of its records.
fn own_rows(top: &Map<String, Value>) -> Option<&'static str> {
    super::time_bars::across(top).or_else(|| super::bar_rows::channel_of(top))
}

/// Drop what a bar on a time axis or with rows of its own does not know, as other bars over
/// categories do without strict mode. What changes the data or a scale stays, and is an error.
pub(super) fn drop_unknown_keys(top: &mut Map<String, Value>) {
    const TELLING: [&str; 8] = [
        "aggregate",
        "bin",
        "timeUnit",
        "condition",
        "scale",
        "legend",
        "datum",
        "value",
    ];
    fn retain(object: Option<&mut Value>, known: &[&str], telling: &[&str]) {
        if let Some(object) = object.and_then(Value::as_object_mut) {
            object.retain(|key, value| {
                known.contains(&key.as_str())
                    || super::is_internal_key(key)
                    || telling.contains(&key.as_str()) && !value.is_null()
            });
        }
    }
    let Some(across) = own_rows(top) else {
        return;
    };
    top.retain(|key, _| TOP_KEYS.contains(&key.as_str()));
    retain(top.get_mut("mark"), &BAR_KEYS, &[]);
    let (along, offset) = match across {
        "x" => ("y", "xOffset"),
        _ => ("x", "yOffset"),
    };
    let channels = ["x", "y", "x2", "y2", "color", "order", "detail", offset];
    retain(top.get_mut("encoding"), &channels, &[]);
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return;
    };
    retain(encoding.get_mut(across), &ACROSS_KEYS, &TELLING);
    retain(encoding.get_mut(along), &VALUE_KEYS, &TELLING);
    retain(encoding.get_mut("color"), &COLOR_KEYS, &TELLING);
    for channel in [offset, "order"] {
        retain(
            encoding.get_mut(channel),
            &["field", "type", "sort"],
            &TELLING,
        );
    }
    // One field, or a list of them.
    let details = match encoding.get_mut("detail") {
        Some(Value::Array(details)) => details.as_mut_slice(),
        Some(detail) => std::slice::from_mut(detail),
        None => &mut [],
    };
    for detail in details {
        retain(Some(detail), &["field", "type"], &TELLING);
    }
    // Continuous scales have no other order than up and down.
    let is_category = super::bar_rows::across(encoding).is_some();
    for channel in [across, along] {
        if (channel == along || !is_category)
            && let Some(channel) = encoding.get_mut(channel).and_then(Value::as_object_mut)
            && !matches!(
                channel.get("type").and_then(Value::as_str),
                Some("nominal" | "ordinal")
            )
            && channel
                .get("sort")
                .is_some_and(|sort| sort != "ascending" && sort != "descending")
        {
            channel.remove("sort");
        }
    }
}

fn check_unknown_keys(top: &Map<String, Value>) -> Result<(), String> {
    super::check_object(top, &TOP_KEYS, "")?;
    let mark_name = super::read_mark_name(top);
    let allowed_mark_keys: &[&str] = match mark_name {
        Some("rule") => &[
            "type",
            "color",
            "opacity",
            "strokeWidth",
            "strokeDash",
            "clip",
            "orient",
        ],
        Some("bar") => &BAR_KEYS,
        Some("rect") => &["type", "color", "opacity", "clip"],
        _ => {
            return Err("rule mark must be \"rule\" or an object with type \"rule\"".into());
        }
    };
    if let Some(mark) = top.get("mark").and_then(Value::as_object) {
        super::check_object(mark, allowed_mark_keys, "mark")?;
    }
    if let Some(data) = top.get("data").and_then(Value::as_object) {
        super::check_object(data, &["values"], "data")?;
    }
    let encoding = top
        .get("encoding")
        .and_then(Value::as_object)
        .ok_or_else(|| "rule mark requires an encoding object".to_string())?;
    // `detail` splits the groups of an aggregate, which is resolved by now, and orders stacks.
    // Every record has a rule or a rectangle of its own.
    let mut channels = vec!["x", "y", "x2", "y2", "color", "detail"];
    if mark_name == Some("bar") {
        channels.push("order");
        if let Some(across) = own_rows(top) {
            let name = if across == "x" { "xOffset" } else { "yOffset" };
            channels.push(name);
            if let Some(offset) = encoding.get(name).and_then(Value::as_object) {
                let path = format!("encoding.{name}");
                super::check_object(offset, &["field", "type", "sort"], &path)?;
            }
        }
        if let Some(order) = encoding.get("order").and_then(Value::as_object) {
            super::check_object(order, &["field", "type", "sort"], "encoding.order")?;
        }
    }
    super::check_object(encoding, &channels, "encoding")?;
    for key in ["x", "y", "x2", "y2"] {
        if let Some(channel) = encoding.get(key).and_then(Value::as_object) {
            // A ranged bar / rect may be pre-binned (`bin: "binned"`).
            let allowed: &[&str] = match key {
                "x" | "y" if mark_name == Some("rule") => &["field", "type", "sort"],
                // Read by `time_bars::write_ends`.
                "x" | "y" if own_rows(top) == Some(key) => &ACROSS_KEYS,
                "x" | "y" => &VALUE_KEYS,
                _ => &["field", "type"],
            };
            super::check_object(channel, allowed, &format!("encoding.{key}"))?;
            if let Some(bin) = channel.get("bin")
                && bin.as_str() != Some("binned")
            {
                return Err(format!(
                    "encoding.{key}.bin must be \"binned\" on ranged marks"
                ));
            }
        }
    }
    if let Some(color) = encoding.get("color").and_then(Value::as_object) {
        super::check_object(color, &COLOR_KEYS, "encoding.color")?;
    }
    Ok(())
}

fn is_binned(encoding: &Map<String, Value>, channel: &str) -> bool {
    encoding
        .get(channel)
        .and_then(Value::as_object)
        .and_then(|channel| channel.get("bin"))
        .and_then(Value::as_str)
        == Some("binned")
}

/// Axis of a pre-binned channel, as Vega-Lite draws it: the scale spans exactly the
/// bins (no zero, no nice), and ticks fall on bin boundaries.
fn apply_bin_axis(
    axis: &mut AxisSpec,
    segments: &[VegaRuleSegment],
    endpoints: impl Fn(&VegaRuleSegment) -> [VegaRulePosition; 2],
) {
    let mut extent: Option<(f64, f64)> = None;
    let mut step = f64::INFINITY;
    for segment in segments {
        let [
            VegaRulePosition::Quantitative(start),
            VegaRulePosition::Quantitative(end),
        ] = endpoints(segment)
        else {
            continue;
        };
        let (low, high) = (start.min(end), start.max(end));
        extent = Some(match extent {
            Some((min, max)) => (min.min(low), max.max(high)),
            None => (low, high),
        });
        if high > low {
            step = step.min(high - low);
        }
    }
    axis.begin_at_zero = false;
    let Some((min, max)) = extent else {
        return;
    };
    axis.min = Some(min);
    axis.max = Some(max);
    if step.is_finite() {
        // Like Vega-Lite's axis.tickMinStep: the tick count follows the drawn view.
        axis.ticks.step_size = Some(step);
    }
}

fn validate_schema(top: &Map<String, Value>, with_config: bool) -> Result<(), String> {
    let mut validation_top = top
        .iter()
        .filter(|(key, _)| key.as_str() != "data" && (with_config || key.as_str() != "config"))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<Map<String, Value>>();
    validation_top.insert("data".into(), serde_json::json!({"values": []}));
    crate::frontend::vegalite::bin::forget_ranges(&mut validation_top);
    serde_json::from_value::<crate::schema::vegalite::VegaLiteSpec>(Value::Object(validation_top))
        .map(|_| ())
        .map_err(|error| format!("invalid rule mark spec: {error}"))
}

fn channel_present(encoding: &Map<String, Value>, key: &str) -> bool {
    encoding.get(key).is_some_and(|value| !value.is_null())
}

fn position_kind<R: Borrow<Map<String, Value>>>(
    records: &[R],
    encoding: &Map<String, Value>,
    channel: &str,
    field: &str,
) -> Result<PositionKind, String> {
    let explicit = super::channel_type(encoding, channel);
    let kind = match explicit {
        Some("nominal" | "ordinal") => PositionKind::Category,
        Some("quantitative") => PositionKind::Quantitative,
        Some("temporal") => PositionKind::Temporal,
        Some(value) => return Err(format!("encoding.{channel}.type {value:?} is unsupported")),
        None => records
            .iter()
            .filter_map(|record| {
                let value = record.borrow().get(field);
                value.filter(|value| !value.is_null())
            })
            .find_map(|value| match value {
                Value::Number(_) => Some(PositionKind::Quantitative),
                Value::String(_) => Some(PositionKind::Category),
                Value::Bool(_) => Some(PositionKind::Category),
                _ => None,
            })
            // Only aggregates come here without a type.
            .or_else(|| records.is_empty().then_some(PositionKind::Quantitative))
            .ok_or_else(|| format!("field {field} has no inferable values"))?,
    };
    Ok(kind)
}

fn validate_endpoint_kind(
    records: &[Map<String, Value>],
    encoding: &Map<String, Value>,
    channel: &str,
    field: &str,
    expected: PositionKind,
) -> Result<(), String> {
    if super::channel_type(encoding, channel).is_some() {
        let actual = position_kind(records, encoding, channel, field)?;
        if actual != expected {
            return Err(format!(
                "encoding.{channel}.type must match its primary axis"
            ));
        }
    }
    Ok(())
}

fn position(
    record: &Map<String, Value>,
    field: &str,
    kind: PositionKind,
    domain: &mut CategoryDomain,
    index: usize,
    channel: &str,
) -> Result<VegaRulePosition, String> {
    let value = record
        .get(field)
        .filter(|value| !value.is_null())
        .ok_or_else(|| format!("rule data.values[{index}].{field} is missing or null"))?;
    match kind {
        PositionKind::Category => {
            if !matches!(value, Value::String(_) | Value::Number(_) | Value::Bool(_)) {
                return Err(format!(
                    "rule data.values[{index}].{field} must be a category value for {channel}"
                ));
            }
            Ok(VegaRulePosition::Category(domain.index(
                value,
                super::field_category(record, Some(field)),
                index,
                channel,
            )?))
        }
        PositionKind::Quantitative => value
            .as_f64()
            .filter(|number| number.is_finite())
            .map(VegaRulePosition::Quantitative)
            .ok_or_else(|| format!("rule data.values[{index}].{field} must be a finite number")),
        PositionKind::Temporal => super::vega_millis(field, value)
            .map(VegaRulePosition::Temporal)
            .map_err(|error| format!("rule data.values[{index}].{channel}: {error}")),
    }
}

/// Whether a rect or a rule takes its color from a continuous scale.
pub(in crate::frontend) fn has_continuous_color(mark: &str, encoding: &Map<String, Value>) -> bool {
    matches!(mark, "rect" | "rule")
        && super::channel_type(encoding, "color") == Some("quantitative")
}

/// The color of each record on a continuous scale over `domain`, or over their own extent.
fn continuous_colors(
    records: &[Map<String, Value>],
    field: &str,
    range: &super::color_range::ColorRange,
    domain: Option<(f64, f64)>,
) -> Result<(Vec<Color>, Option<crate::ir::VegaColorRamp>), String> {
    let values = records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let value = record.get(field).and_then(Value::as_f64);
            value.filter(|value| value.is_finite()).ok_or_else(|| {
                format!("rule data.values[{index}].{field} must be a finite number for color")
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let extent = values.iter().map(|value| (*value, *value));
    let extent = extent.reduce(|(min, max), (value, _)| (min.min(value), max.max(value)));
    let range = range.for_numbers()?;
    let scale = domain.or(extent).and_then(|domain| range.scale(domain));
    let Some(scale) = scale else {
        return Ok((Vec::new(), None));
    };
    let colors = values.iter().map(|value| scale.color(*value)).collect();
    Ok((colors, Some(scale.ramp())))
}

fn parse_color_channel(
    encoding: &Map<String, Value>,
    continuous: bool,
) -> Result<(Option<String>, Option<String>), String> {
    let Some(channel) = encoding
        .get("color")
        .filter(|value| !value.is_null())
        .and_then(Value::as_object)
    else {
        return Ok((None, None));
    };
    let field = channel
        .get("field")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let value = channel
        .get("value")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if field.is_some() == value.is_some() {
        return Err("encoding.color must specify exactly one of field or value".into());
    }
    if field.is_some()
        && !continuous
        && super::channel_type(encoding, "color")
            .is_some_and(|kind| kind != "nominal" && kind != "ordinal")
    {
        return Err("encoding.color.type must be nominal or ordinal".into());
    }
    Ok((field, value))
}

fn parse_color_value(value: &Value, path: &str) -> Result<Color, String> {
    if value.get("gradient").is_some() {
        return Err(format!(
            "a gradient as {path} is not supported on rules and on binned or ranged bars yet"
        ));
    }
    value
        .as_str()
        .and_then(parse_color)
        .ok_or_else(|| format!("rule mark {path} must be a valid color"))
}

fn parse_stroke_dash(mark: Option<&Map<String, Value>>) -> Result<Vec<f64>, String> {
    let Some(value) = mark
        .and_then(|mark| mark.get("strokeDash"))
        .filter(|value| !value.is_null())
    else {
        return Ok(Vec::new());
    };
    let pattern = value
        .as_array()
        .ok_or_else(|| "mark.strokeDash must be an array of non-negative numbers".to_string())?;
    if pattern.len() > crate::guard::MAX_BORDER_DASH_ELEMENTS {
        return Err(format!(
            "mark.strokeDash must contain at most {} entries",
            crate::guard::MAX_BORDER_DASH_ELEMENTS
        ));
    }
    pattern
        .iter()
        .map(|value| {
            value
                .as_f64()
                .filter(|dash| dash.is_finite() && *dash >= 0.0)
                .ok_or_else(|| {
                    String::from("mark.strokeDash entries must be finite non-negative numbers")
                })
        })
        .collect()
}

fn preflight_stroke_dash_length(mark: Option<&Value>) -> Result<(), String> {
    let Some(pattern) = mark
        .and_then(Value::as_object)
        .and_then(|mark| mark.get("strokeDash"))
        .filter(|value| !value.is_null())
        .and_then(Value::as_array)
    else {
        return Ok(());
    };
    if pattern.len() > crate::guard::MAX_BORDER_DASH_ELEMENTS {
        return Err(format!(
            "mark.strokeDash must contain at most {} entries",
            crate::guard::MAX_BORDER_DASH_ELEMENTS
        ));
    }
    Ok(())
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

fn make_axis(kind: Option<PositionKind>, grid: AxisGrid) -> AxisSpec {
    let temporal = kind == Some(PositionKind::Temporal);
    AxisSpec {
        title: None,
        min: None,
        max: None,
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
        ticks: crate::ir::AxisTickOptions::default(),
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

fn x_positions(
    kind: Option<PositionKind>,
    segments: &[VegaRuleSegment],
    x_axis: bool,
) -> XPositions {
    if kind != Some(PositionKind::Temporal) {
        return XPositions::Category;
    }
    let mut unix_millis = segments
        .iter()
        .flat_map(|segment| {
            if x_axis {
                [segment.x1, segment.x2]
            } else {
                [segment.y1, segment.y2]
            }
        })
        .filter_map(|position| match position {
            VegaRulePosition::Temporal(millis) => Some(millis),
            _ => None,
        })
        .collect::<Vec<_>>();
    unix_millis.sort_unstable();
    unix_millis.dedup();
    XPositions::Temporal { unix_millis }
}

/// The place of each color among the ascending values of its field, by which bars stack:
/// `color.sort` only orders the colors and the legend.
fn stack_ranks(
    records: &[Map<String, Value>],
    encoding: &Map<String, Value>,
    field: Option<&str>,
    categories: &[String],
    time_key: Option<&super::timeunit::ColorTimeKey>,
    listed: Option<&[String]>,
) -> HashMap<String, usize> {
    if let Some(listed) = listed {
        // By the domain of the color scale. The colors that it leaves out share a place.
        let places = super::stack_order::listed_places(listed);
        let place = |label: &String| places.get(label).map_or(0, |place| place.0 as usize + 1);
        let ranks = categories.iter().map(|label| (label.clone(), place(label)));
        return ranks.collect();
    }
    let mut ascending = categories.to_vec();
    let sort = encoding.get("color").and_then(|color| color.get("sort"));
    if let Some(key) = time_key {
        // Time units stack by their dates. A missing one has none and comes first.
        ascending.sort_by_key(|label| key.date(label));
    } else if super::channel_type(encoding, "color") == Some("temporal") {
        // By the times, whatever way the data write them. One may be written in several.
        let mut times = HashMap::new();
        for record in records {
            let value = field.and_then(|field| record.get(field));
            let label = super::field_category(record, field);
            if let Some(value) = value
                && !super::missing::is_missing_label(&label)
                && let Ok(millis) = crate::temporal::vega_millis("color", value)
            {
                times.entry(label).or_insert(millis);
            }
        }
        let sorted: std::collections::BTreeSet<i64> = times.values().copied().collect();
        let places: HashMap<i64, usize> = sorted.into_iter().zip(1..).collect();
        let place = |label: &String| times.get(label).map_or(0, |millis| places[millis]);
        let ranks = categories.iter().map(|label| (label.clone(), place(label)));
        return ranks.collect();
    } else if sort.is_some_and(|sort| sort != "ascending")
        || encoding.get("order").is_some_and(|order| !order.is_null())
    {
        let numeric: std::collections::HashSet<String> = records
            .iter()
            .filter(|record| {
                field
                    .and_then(|field| record.get(field)?.as_f64())
                    .is_some()
            })
            .map(|record| super::field_category(record, field))
            .collect();
        ascending.sort_by(|a, b| {
            super::stack_order::compare_values(a, numeric.contains(a), b, numeric.contains(b))
        });
    }
    // Vega does not tell missing values apart. They come first.
    let ranks = ascending.into_iter().enumerate().map(|(index, label)| {
        let is_missing = super::missing::is_missing_label(&label);
        (label, if is_missing { 0 } else { index + 1 })
    });
    ranks.collect()
}

/// The places of bars that `xOffset` or `yOffset` puts side by side over a unit of time or a
/// category.
fn unit_slots(
    encoding: &Map<String, Value>,
    across_time: Option<&str>,
    records: &[Map<String, Value>],
    whole_rows: Option<&[Map<String, Value>]>,
    orders: &super::sort::CategoryOrders,
) -> Option<crate::ir::VegaRuleSlots> {
    let (across, length) = match across_time {
        // Vega-Lite drops the offset of bars at dates without a unit.
        Some(across) => (
            across,
            Some(super::time_bars::unit_length(encoding, across)?),
        ),
        None => (super::bar_rows::across(encoding)?, None),
    };
    let channel = format!("{across}Offset");
    let field = super::channel_field(encoding, &channel)?;
    let labels = orders.channel_categories(&channel, whole_rows.unwrap_or(records), Some(&field));
    let index: HashMap<&str, usize> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| (label.as_str(), index))
        .collect();
    let place = |record| {
        let label = super::field_category(record, Some(&field));
        index.get(label.as_str()).copied().unwrap_or(0)
    };
    Some(crate::ir::VegaRuleSlots {
        places: records.iter().map(place).collect(),
        count: labels.len(),
        length,
    })
}

/// Which end of the ranks a pile starts from.
#[derive(Clone, Copy)]
struct PileOrder {
    vertical: bool,
    descending: bool,
}

/// Whether `encoding.order` piles the bars from the last of its values, and its field unless
/// that is the one of the color, by its own name if that is a time unit.
fn stack_direction<'a>(
    encoding: &'a Map<String, Value>,
    color_field: Option<&str>,
    time_key: Option<&super::timeunit::ColorTimeKey>,
) -> Result<Option<(bool, Option<&'a str>)>, String> {
    let Some(order) = encoding.get("order").filter(|order| !order.is_null()) else {
        return Ok(None);
    };
    let field = order.get("field").and_then(Value::as_str);
    let source = time_key.map(|key| key.source.as_str());
    if field.is_none() {
        return Err("encoding.order.field must be a string".into());
    }
    let field = field.filter(|_| field != color_field && field != source);
    let descending = match order.get("sort").filter(|sort| !sort.is_null()) {
        None => false,
        Some(sort) if sort == "ascending" => false,
        Some(sort) if sort == "descending" => true,
        Some(_) => {
            return Err("encoding.order.sort must be \"ascending\" or \"descending\"".into());
        }
    };
    Ok(Some((descending, field)))
}

/// The fields that some channel reads as dates.
fn date_channels(encoding: &Map<String, Value>) -> std::collections::HashSet<&str> {
    let definitions = encoding.values().flat_map(|channel| match channel {
        Value::Array(definitions) => definitions.as_slice(),
        definition => std::slice::from_ref(definition),
    });
    definitions
        .filter(|definition| {
            definition
                .get("type")
                .is_some_and(|kind| kind == "temporal")
        })
        .filter_map(|definition| definition.get("field")?.as_str())
        .collect()
}

/// The place of each record in the ascending order of `ranks` and then of the `fields`, each
/// with whether it holds dates. Records without a difference share one.
fn ranks_by_fields(
    mut ranks: Vec<usize>,
    records: &[Map<String, Value>],
    fields: &[(&str, bool)],
) -> Result<Vec<usize>, String> {
    // Each field divides the places of those before it.
    for (field, is_date) in fields {
        let keys: Vec<(String, bool)> = records
            .iter()
            .map(|record| {
                // The text of a category may tell that its value is missing.
                let is_missing = |value: &Value| {
                    let label = value.as_str();
                    value.is_null() || label.is_some_and(super::missing::is_missing_label)
                };
                let value = record.get(*field).filter(|value| !is_missing(value));
                if let Some(value) = value.filter(|_| *is_date) {
                    let millis = crate::temporal::vega_millis(field, value)?;
                    return Ok((millis.to_string(), true));
                }
                let is_number = value.is_some_and(Value::is_number);
                Ok((super::field_category(record, Some(field)), is_number))
            })
            .collect::<Result<_, String>>()?;
        let compare = |a: usize, b: usize| {
            let ((a_key, a_number), (b_key, b_number)) = (&keys[a], &keys[b]);
            ranks[a].cmp(&ranks[b]).then_with(|| {
                super::stack_order::compare_values(a_key, *a_number, b_key, *b_number)
            })
        };
        let mut order: Vec<usize> = (0..ranks.len()).collect();
        order.sort_by(|a, b| compare(*a, *b));
        let mut placed = vec![0; order.len()];
        for pair in order.windows(2) {
            let differs = compare(pair[0], pair[1]).is_ne();
            placed[pair[1]] = placed[pair[0]] + usize::from(differs);
        }
        ranks = placed;
    }
    Ok(ranks)
}

/// Vega-Lite stacks a colored bar by default (`stack: "zero"`): bars that share a
/// range (one histogram bin) are piled from the last of their `ranks` on y and from the
/// first on x unless `order` tells, positives up from zero and negatives down, instead of overlapping on the zero baseline. `normalize` and
/// `center` pile magnitudes instead: shares of each range's total, or centered on the
/// middle of the largest total (of the whole view, if this is a part of it).
fn stack_baseline_bars(
    segments: &mut [VegaRuleSegment],
    (ranks, places): (&[usize], Option<&[usize]>),
    PileOrder {
        vertical,
        descending,
    }: PileOrder,
    mode: super::StackMode,
    whole_total: Option<f64>,
) -> Result<(), String> {
    let is_share = mode == super::StackMode::Normalize;
    let by_magnitude = is_share || mode == super::StackMode::Center;
    // Vega-Lite stacks by the first field of a range alone.
    let range_key = |index: usize, segment: &VegaRuleSegment| {
        let start = if vertical { segment.x1 } else { segment.y1 };
        format!("{:?}", (start, places.map(|places| places[index])))
    };
    let value_of = |segment: &VegaRuleSegment| match if vertical { segment.y1 } else { segment.x1 }
    {
        VegaRulePosition::Quantitative(value) => Some(value),
        _ => None,
    };
    let mut totals: HashMap<String, super::Stack> = HashMap::new();
    if by_magnitude {
        for (index, segment) in segments.iter().enumerate() {
            let stack = totals.entry(range_key(index, segment)).or_default();
            stack.add(value_of(segment).unwrap_or(0.0));
        }
    }
    let largest = if mode == super::StackMode::Center {
        super::largest_total(totals.values(), whole_total)?
    } else {
        0.0
    };
    let mut order: Vec<usize> = (0..segments.len()).collect();
    order.sort_by_key(|index| ranks[*index]);
    if descending {
        // Bars of the same rank keep their order.
        order.sort_by_key(|index| std::cmp::Reverse(ranks[*index]));
    }
    let mut sums: HashMap<String, (f64, f64)> = HashMap::new();
    for index in order {
        let segment = &mut segments[index];
        let Some(value) = value_of(segment) else {
            continue;
        };
        let key = range_key(index, segment);
        let stack = totals.get(&key).copied().unwrap_or_default();
        let value = match mode {
            super::StackMode::Normalize => stack.share(value.abs()),
            super::StackMode::Center => value.abs(),
            _ => value,
        };
        let first = if mode == super::StackMode::Center {
            largest / 2.0 - stack.total() / 2.0
        } else if is_share && vertical && stack.total() == 0.0 {
            // Without shares, Vega draws the bars on the first pixel of the view.
            1.0
        } else {
            0.0
        };
        let (positive, negative) = sums.entry(key).or_insert((first, 0.0));
        let base = if value >= 0.0 { positive } else { negative };
        let (start, mut end) = (*base, *base + value);
        if is_share {
            // Rounded shares stay on the scale.
            end = end.min(1.0);
        }
        *base = end;
        if vertical {
            segment.y2 = VegaRulePosition::Quantitative(start);
            segment.y1 = VegaRulePosition::Quantitative(end);
        } else {
            segment.x2 = VegaRulePosition::Quantitative(start);
            segment.x1 = VegaRulePosition::Quantitative(end);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_color_domain_is_limited_before_series_are_built() {
        let mut top = serde_json::json!({
            "mark": "rule",
            "data": {"values": [{"x": 1, "site": "local"}]},
            "encoding": {
                "x": {"field": "x", "type": "quantitative"},
                "color": {"field": "site", "type": "nominal"}
            }
        });
        let limits = crate::guard::InputLimits {
            max_series: 1,
            ..crate::guard::InputLimits::default()
        };
        let overrides = crate::frontend::vegalite_composition::VegaUnitScaleOverrides {
            color_categories: Some(vec!["one".into(), "two".into()]),
            ..Default::default()
        };

        let error = parse_rule_spec(
            top.as_object_mut().expect("spec object"),
            &limits,
            &overrides,
            None,
            &RecordStyles::default(),
            true,
        )
        .expect_err("the full shared color domain must honor max_series");

        assert!(error.contains("series count 2"), "{error}");
    }
}
