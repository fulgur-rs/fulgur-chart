//! Vega-Lite spec の最小サブセットを IR(ChartSpec) へ変換する。
//!
//! 対応する上位形:
//! `{ "mark": ..., "data": {"values": [ {..}, .. ]}, "encoding": {..} }`
//!
//! - `mark`: 文字列 `"bar"|"line"|"trail"|"point"|"circle"|"square"|"arc"` または
//!   `{"type": "<同左>"}`。
//! - `data.values`: インラインのレコード配列（JSON オブジェクトの配列）のみ対応。
//!   `data.url` や values 欠落は明確なメッセージで Err。
//!   URL データは、ホストが取得して [`data::resolve_data`] で values に置き換えてから渡す。
//! - `encoding`: `x`/`y`/`color`/`theta`。point/square は面積、trail は幅として `size` を受理する。
//!   各チャネルは `{ "field", "type"? }`。
//!
//! すべて決定的（distinct 値の抽出は first-seen 順、HashMap 不使用）でパニックしない。

use crate::color::parse_color;
use crate::ir::*;
use crate::palette::{VEGALITE_PALETTE, vegalite_theme};
use crate::temporal::{bounded_error_fragment, vega_millis};
use serde_json::{Map, Value};
use std::borrow::Borrow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

#[path = "vegalite_aggregate.rs"]
pub(super) mod aggregate;
#[path = "vegalite_arc.rs"]
mod arc;
#[path = "vegalite_arc_text.rs"]
mod arc_text;
#[path = "vegalite_autosize.rs"]
pub(super) mod autosize;
#[path = "vegalite_axis.rs"]
pub(super) mod axis;
#[path = "vegalite_axis_condition.rs"]
mod axis_condition;
#[path = "vegalite_axis_config.rs"]
pub(super) mod axis_config;
#[path = "vegalite_axis_defaults.rs"]
pub(super) mod axis_defaults;
#[path = "vegalite_axis_titles.rs"]
mod axis_titles;
#[path = "vegalite_bar_look.rs"]
pub(super) mod bar_look;
#[path = "vegalite_bin.rs"]
pub(super) mod bin;
#[path = "vegalite_channels.rs"]
pub(super) mod channels;
#[path = "vegalite_classes.rs"]
pub(super) mod classes;
#[path = "vegalite_color_bins.rs"]
mod color_bins;
#[path = "vegalite_color_dates.rs"]
pub(crate) mod color_dates;
#[path = "vegalite_color_range.rs"]
pub(super) mod color_range;
#[path = "vegalite_color_schemes.rs"]
mod color_schemes;
#[path = "vegalite_columns.rs"]
mod columns;
#[path = "vegalite_composed_legends.rs"]
pub(super) mod composed_legends;
#[path = "vegalite_condition.rs"]
mod condition;
#[path = "vegalite_data.rs"]
pub mod data;
#[path = "vegalite_default_types.rs"]
mod default_types;
#[path = "vegalite_detail.rs"]
pub(super) mod detail;
#[path = "vegalite_error_mark.rs"]
mod error_mark;
#[path = "vegalite_expr.rs"]
mod expr;
#[path = "vegalite_expr_date.rs"]
mod expr_date;
#[path = "vegalite_expr_functions.rs"]
mod expr_functions;
#[path = "vegalite_expr_statistics.rs"]
mod expr_statistics;
#[path = "vegalite_facet.rs"]
pub(super) mod facet;
#[path = "vegalite_field_titles.rs"]
pub(super) mod field_titles;
#[path = "vegalite_fields.rs"]
pub(super) mod fields;
#[path = "vegalite_format_config.rs"]
pub(super) mod format_config;
#[path = "vegalite_free_path.rs"]
pub(in crate::frontend) mod free_path;
#[cfg_attr(not(feature = "geo"), allow(dead_code, unused_imports))]
#[path = "vegalite_geo.rs"]
mod geo;
#[path = "vegalite_grid.rs"]
mod grid;
#[path = "vegalite_guides.rs"]
pub(super) mod guides;
#[path = "vegalite_ignored.rs"]
mod ignored;
#[path = "vegalite_image.rs"]
mod image;
#[path = "vegalite_interpolate.rs"]
mod interpolate;
#[path = "vegalite_label_text.rs"]
pub(crate) mod label_text;
#[path = "vegalite_legend.rs"]
pub(super) mod legend;
#[path = "vegalite_lone_bars.rs"]
mod lone_bars;
#[path = "vegalite_mark.rs"]
pub(super) mod mark;
#[path = "vegalite_mark_config.rs"]
pub(super) mod mark_config;
#[path = "vegalite_mark_expr.rs"]
mod mark_expr;
#[path = "vegalite_missing.rs"]
pub(super) mod missing;
#[path = "vegalite_number_bins.rs"]
mod number_bins;
#[path = "vegalite_numbers.rs"]
mod numbers;
#[path = "vegalite_path.rs"]
pub(in crate::frontend) mod path;
#[path = "vegalite_path_overlay.rs"]
mod path_overlay;
#[path = "vegalite_point_scale.rs"]
pub(super) mod point_scale;
#[path = "vegalite_point_stack.rs"]
pub(in crate::frontend) mod point_stack;
#[path = "vegalite_quantile_sources.rs"]
mod quantile_sources;
#[path = "vegalite_range_config.rs"]
mod range_config;
#[path = "vegalite_repeat.rs"]
mod repeat;
#[path = "vegalite_rule.rs"]
pub(super) mod rule;
#[path = "vegalite_scale.rs"]
pub(super) mod scale;
#[path = "vegalite_scale_binding.rs"]
mod scale_binding;
#[path = "vegalite_scale_config.rs"]
pub(super) mod scale_config;
#[path = "vegalite_selected_json.rs"]
mod selected_json;
#[path = "vegalite_shape.rs"]
pub(super) mod shape;
pub(crate) use shape::named_symbol;
#[path = "vegalite_bar_rows.rs"]
mod bar_rows;
#[path = "vegalite_sort.rs"]
pub(in crate::frontend) mod sort;
#[path = "vegalite_sources.rs"]
mod sources;
#[path = "vegalite_stack_order.rs"]
pub(super) mod stack_order;
#[path = "vegalite_stroke_dash.rs"]
pub(super) mod stroke_dash;
#[path = "vegalite_text.rs"]
mod text;
#[path = "vegalite_tick.rs"]
mod tick;
#[path = "vegalite_time_bars.rs"]
mod time_bars;
#[path = "vegalite_timeunit.rs"]
pub(super) mod timeunit;
#[path = "vegalite_transform.rs"]
mod transform;
#[path = "vegalite_transform_aggregate.rs"]
mod transform_aggregate;
#[path = "vegalite_transform_reshape.rs"]
mod transform_reshape;
#[path = "vegalite_transform_statistics.rs"]
mod transform_statistics;
#[path = "vegalite_transform_table.rs"]
mod transform_table;
#[path = "vegalite_view.rs"]
pub(super) mod view;
#[path = "vegalite_view_box.rs"]
pub(super) mod view_box;
#[path = "vegalite_view_size.rs"]
pub(super) mod view_size;

pub(super) fn preflight_text_label_bytes(
    data: Option<&Value>,
    encoding: Option<&Value>,
    mark: Option<&Value>,
    limits: &crate::guard::InputLimits,
) -> Result<usize, String> {
    text::preflight_label_bytes(data, encoding, mark, limits)
}

pub(super) fn preflight_text_font_attribute_bytes(
    mark: Option<&Value>,
    mark_count: usize,
    limits: &crate::guard::InputLimits,
) -> Result<usize, String> {
    text::preflight_font_family_attribute_bytes(mark, mark_count, limits)
}

pub(crate) fn validate_vega_image_url(url: &str, max_bytes: usize) -> Result<(), String> {
    image::validate_image_url(url, max_bytes)
}

/// Vega-Lite サブセットを [`ChartSpec`] へ変換する。
///
/// `strict` が真のとき、上位/encoding/各チャネルのキーをホワイトリストで検査し、
/// 最初の未知キーをそのパス付きで Err にする。非 strict は未知キーを無視するが、
/// 無視すると別のデータを描いてしまうもの(`transform`・データ由来のチャネルなど)は
/// Err にする(`vegalite_ignored.rs`)。
///
/// pre-allocation guard には `InputLimits::default()` を用いる。
/// caller-supplied limits を渡したい場合は [`parse_with_limits`] を使う。
pub fn parse(json: &str, strict: bool) -> Result<ChartSpec, String> {
    parse_with_limits(json, strict, &crate::guard::InputLimits::default())
}

/// caller-supplied limits を使う variant。rect、カテゴリ bar/line、temporal line、
/// categorical stacked area は allocation-heavy なデータ構造を構築する前に限度値を検査する。
pub fn parse_with_limits(
    json: &str,
    strict: bool,
    limits: &crate::guard::InputLimits,
) -> Result<ChartSpec, String> {
    let value = match selected_json::try_parse(json) {
        Some(value) => value,
        None => serde_json::from_str(json).map_err(|e| e.to_string())?,
    };
    parse_value_with_limits(value, strict, limits)
}

/// Parse an already decoded Vega-Lite spec without serializing and parsing it again.
pub fn parse_value(value: Value, strict: bool) -> Result<ChartSpec, String> {
    parse_value_with_limits(value, strict, &crate::guard::InputLimits::default())
}

/// Parse a decoded Vega-Lite spec with caller-supplied allocation limits.
pub fn parse_value_with_limits(
    mut value: Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
) -> Result<ChartSpec, String> {
    take_foreign_keys(&mut value, strict)?;
    // Named, counted and plain data becomes inline records (vegalite_sources.rs).
    sources::inline_sources(&mut value, strict, limits)?;
    // `repeat` is only a short way to write a composition (vegalite_repeat.rs).
    repeat::expand_repeats(&mut value, limits)?;
    // Selections that move the scales clip the marks (vegalite_scale_binding.rs).
    scale_binding::apply_scale_bindings(&mut value, limits)?;
    // config.concat sets the defaults of the grid of views (vegalite_grid.rs).
    grid::apply_concat_config(&mut value, strict, limits)?;
    // A facet is one view until its data is divided (vegalite_facet.rs).
    let facets = facet::prepare(&mut value, strict)?;
    parse_prepared_value(value, strict, limits, &facets)
        .map_err(|error| fields::name_constants(facets.rename_places(error)))
}

fn parse_prepared_value(
    mut value: Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
    facets: &facet::Prepared,
) -> Result<ChartSpec, String> {
    // Points and lines with looks over a path become layers (vegalite_path_overlay.rs).
    path_overlay::expand_overlays(&mut value);
    let config = value.get("config").cloned();
    // The defaults of marks in `config` become properties of the marks
    // (vegalite_mark_config.rs).
    mark_config::write_mark_defaults(&mut value, strict)?;
    // Parameters in `condition`s are resolved, and conditional fields become the channel
    // (vegalite_condition.rs).
    condition::resolve_conditions(&mut value)?;
    if !strict {
        scale_binding::drop_idle_selections(&mut value);
    }
    let quantile_sources = quantile_sources::quantile_sources(&value, config.as_ref());
    color_bins::mark_layers(&mut value);
    // `filter` and `calculate` are applied to the data first (vegalite_transform.rs).
    transform::apply_transforms(&mut value, strict)?;
    sources::drop_names(&mut value, 0);
    // Places on a map become pixels (vegalite_geo.rs).
    geo::place_marks(&mut value, strict, limits)?;
    // These count aggregates replace valid raw rows with summaries. Pruning a wide table
    // first would rebuild every row only to discard it immediately.
    let summarizes_raw_rows = value.as_object().is_some_and(|top| {
        if ["layer", "hconcat", "vconcat", "concat", "facet", "repeat"]
            .iter()
            .any(|key| top.contains_key(*key))
        {
            return false;
        }
        let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
            return false;
        };
        let Some(rows) = top
            .get("data")
            .and_then(|data| data.get("values"))
            .and_then(Value::as_array)
        else {
            return false;
        };
        if !rows.iter().all(Value::is_object) {
            return false;
        }
        let mark = read_mark_name(top);
        let mut found = false;
        for (name, channel) in encoding {
            if channel.get("sort").is_some() {
                return false;
            }
            let Some(operation) = channel.get("aggregate") else {
                continue;
            };
            let supported = match mark {
                Some("bar") => matches!(name.as_str(), "x" | "y"),
                Some("circle") => name == "size",
                Some("rect") => name == "color",
                _ => false,
            };
            if found || !supported || operation.as_str() != Some("count") {
                return false;
            }
            found = true;
        }
        found
    });
    if !summarizes_raw_rows {
        // Compositions may copy their raw records into multiple views.
        columns::drop_unread_columns(&mut value);
    }
    // A `fill` or `stroke` field that colors the mark is its `color` (vegalite_channels.rs).
    channels::merge_paint_fields(&mut value)?;
    // Bars without a category axis get the band of one (vegalite_lone_bars.rs).
    lone_bars::place_lone_bars(&mut value);
    // Constants (`datum`) and nested fields become columns of the data (vegalite_fields.rs).
    fields::write_columns(&mut value, strict)?;
    // Positions with text name categories (vegalite_default_types.rs).
    default_types::write_position_types(&mut value)?;
    // Text that spells numbers is read as such (vegalite_numbers.rs).
    numbers::read_numbers(&mut value)?;
    if strict {
        // strict mode names the other ones among the unknown keys.
        ignored::reject_undrawn_paths(&value)?;
    } else {
        ignored::reject_ignored_data(&value)?;
    }
    // Before the time units turn its values into labels.
    path::prepare_orders(&mut value, &mut Vec::new(), 0);
    // config.range holds the colors of scales that name none (vegalite_range_config.rs).
    range_config::write_defaults(&mut value, strict, limits)?;
    // config.legend sets the defaults of every legend (vegalite_legend.rs).
    // The colors of dates are a scale of numbers (vegalite_color_dates.rs).
    color_dates::write_color_dates(&mut value)?;
    // Sizes and the like take the middle of their bin (vegalite_number_bins.rs).
    number_bins::write_number_bins(&mut value)?;
    // Those of bins are one of classes (vegalite_color_bins.rs).
    let number_format = facets.formats().number_format();
    color_bins::write_color_bins(&mut value, number_format.as_ref())?;
    let mut legend_config = legend::take_legend_config(&mut value, strict)?;
    legend_config.entries.default_format = number_format;
    legend_config.entries.default_time_format = facets.formats().time_format();
    facets.formats().write_texts(&mut value);
    legend::check_legend_values(&value)?;
    // config.axis, config.axisX, ... likewise of every axis (vegalite_axis_config.rs).
    let axis_config = axis_config::AxisConfig::take(&mut value, strict)?.with(facets.formats());
    // config.scale likewise of the position scales (vegalite_scale_config.rs).
    let scale_config = scale_config::ScaleConfig::take(&mut value, strict)?;
    // config.view sizes are for views without a width or height (vegalite_view_size.rs).
    let view_defaults = view_size::take_view_defaults(&mut value, strict)?;
    // The rest of config.view is the look of the views (vegalite_view_box.rs).
    let view_config = view_box::ViewConfig::take(&mut value, strict)?;
    classes::drop_bar_options(&mut value, 0);
    let mut legends = guides::LegendContext::capture(&value, &legend_config, facets.titles(), None);
    mark_config::drop_legend_defaults(&mut value);
    // encoding.<x|y>.bin becomes a pre-binned channel pair (vegalite_bin.rs).
    bin::apply_bins(&mut value, limits)?;
    // The time-unit rewrite would turn the field into display labels, which the dash and
    // shape domains could only rank lexically.
    stroke_dash::reject_time_unit(&value)?;
    // encoding.<channel>.timeUnit becomes a channel on a derived field (vegalite_timeunit.rs).
    let mut color_time_keys = timeunit::apply_time_units(&mut value, limits)?;
    // Bars over a time unit end with it (vegalite_time_bars.rs).
    time_bars::write_ends(&mut value, &mut color_time_keys, limits)?;
    // Bars that share a category show each of their records (vegalite_bar_rows.rs).
    bar_rows::write_rows(&mut value, &color_time_keys);
    color_time_keys.axes = axis_config;
    color_time_keys.scales = scale_config;
    color_time_keys.quantile_sources = quantile_sources;
    color_time_keys.view_config = view_config;
    color_time_keys.titles = facets.titles().clone();
    color_time_keys.categories = axis::category_values(&value, &color_time_keys);
    color_time_keys.facets = facet::split(&mut value, facets, limits)?;
    legends.reread_color_domain(&value);
    // A layer of one arc and text marks shares the arc's polar frame (vegalite_arc_text.rs).
    if let Some(mut spec) =
        arc_text::parse_polar_layer(&value, strict, limits, &color_time_keys, &legend_config)?
    {
        view_size::apply_view_size(
            &mut spec,
            view_size::polar_view_size(&value, view_defaults, strict)?,
        );
        spec.view_box = color_time_keys.view_config.flat_layer(&value)?;
        autosize::apply(&mut spec, autosize::view_autosize(&value, (false, false))?);
        return Ok(spec);
    }
    if value.as_object().is_some_and(|object| {
        ["layer", "hconcat", "vconcat", "concat", "facet", "repeat"]
            .iter()
            .any(|key| object.contains_key(*key))
    }) {
        return super::vegalite_composition::parse_composition_value(
            value,
            view_defaults,
            strict,
            limits,
            &color_time_keys,
            &legend_config,
        );
    }
    let view_box = color_time_keys.view_config.take_unit(&mut value)?;
    // An explicit fill / stroke value replaces the color encoding (vegalite_mark.rs).
    mark::drop_overridden_color(&mut value);
    mark::write_line_size(&mut value)?;
    fields::drop_empty_positions(&mut value);
    scale::hide_axes_of_pixels(&mut value);
    bar_look::write_range_orientation(&mut value, color_time_keys.scales.leaves_room());
    aggregate::write_position_types(&mut value);
    color_range::ColorRange::take_scale(&mut value, None)?;
    // The view size and the shape and stroke domains read the drawn records
    // (vegalite_missing.rs). Aggregates read the raw ones, so with them the records stay
    // until those are resolved, and only the view size and scales of quantiles look ahead.
    let mut drawn = None;
    if let Some(top) = value.as_object_mut() {
        if !aggregate::has_aggregate(top) {
            channels::evaluate_conditions(top, strict, &color_time_keys)?;
            if color_time_keys.scales.zero() {
                missing::place_invalid_points(top);
            }
            missing::normalize_missing_values(top, limits.max_total_data_points)?;
        } else if missing::has_missing_values(top, top.get("data"))
            || legends.color_range().needs_numbers()
        {
            // A spec this cannot resolve fails below, with the error of its mark.
            let mut resolved = without_records(top);
            view_size::write_aggregate_types(&mut resolved);
            let max_records = limits.max_total_data_points;
            let is_resolved = match top.get("data") {
                Some(data) => {
                    let resolved = &mut resolved;
                    resolve_shared_records(resolved, data, max_records, strict, &color_time_keys)
                }
                None => resolve_drawn_records(&mut resolved, max_records, strict, &color_time_keys),
            };
            if is_resolved.is_ok() {
                drawn = Some(Value::Object(resolved));
            }
        }
    }
    legends.set_numbers_of(drawn.as_ref().unwrap_or(&value));
    let bands = scale::PositionScales::bands_of(&value, &scale_config);
    let drawn_value = drawn.as_ref().unwrap_or(&value);
    let size = view_size::view_size(drawn_value, &bands, view_defaults, strict)?;
    drop(drawn);
    let autosize = autosize::take_unit_autosize(&mut value, view_defaults, strict)?;
    view_size::write_view_size(&mut value, size);
    let mut spec = parse_preprocessed_unit(
        value,
        strict,
        limits,
        &color_time_keys,
        &legends,
        size.steps,
    )?;
    view_size::apply_view_size(&mut spec, size);
    spec.view_box = view_box;
    autosize::apply(&mut spec, autosize);
    Ok(spec)
}

/// The unit-spec half of [`parse_value_with_limits`], after bins and time units.
fn parse_preprocessed_unit(
    mut value: Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
    color_time_keys: &timeunit::ColorTimeKeys,
    legends: &guides::LegendContext,
    steps: (f64, f64),
) -> Result<ChartSpec, String> {
    // An arc under text layers comes here directly.
    mark::drop_overridden_color(&mut value);
    mark::write_line_size(&mut value)?;
    // The legend context holds encoding.color.scale (vegalite_color_range.rs).
    color_range::ColorRange::take_scale(&mut value, None)?;
    // encoding.<x|y>.scale is applied to the parsed axes (vegalite_scale.rs).
    let scales = scale::PositionScales::take(&mut value, None, &color_time_keys.scales)?;
    // encoding.<x|y>.axis likewise (vegalite_axis.rs). Axis titles name the fields before
    // aggregates rename them (vegalite_axis_titles.rs).
    let axes = axis::PositionAxes::take(&mut value, None, color_time_keys, strict)?;
    // encoding.color.legend likewise (vegalite_legend.rs).
    let color_legend = legend::take_color_legend(&mut value)?;
    // title / background / description (vegalite_view.rs).
    let view_properties = view::take_view_properties(&mut value, limits)?;
    // mark color / opacity / stroke ... (vegalite_mark.rs).
    let mark_style = mark::take_mark_style(&mut value)?;
    // strokeDash / strokeWidth fields on lines split series like a color field
    // (vegalite_stroke_dash.rs). Taken before detail, whose synthesized color it would
    // mistake for a color field.
    let (line_stroke, stroke_legend) =
        stroke_dash::take_line_stroke(&mut value, strict, color_time_keys.scales.numbers().width)?;
    // encoding.detail splits series without a color or legend (vegalite_detail.rs).
    let detail = detail::take_detail(&mut value, strict)?;
    let color_range = legends.color_range();
    if color_range.is_unscaled()
        && line_stroke
            .as_ref()
            .is_some_and(stroke_dash::LineStroke::shares_the_color_field)
        && !matches!(&stroke_legend, Some((_, Value::Null)))
    {
        // The strokes would have a legend of their own.
        return Err(
            "encoding.color.scale null with strokeDash or strokeWidth on the same field is not \
             supported yet"
                .into(),
        );
    }
    let mut color_legend = color_legend;
    let mut legends = legends.clone();
    if line_stroke
        .as_ref()
        .is_some_and(stroke_dash::LineStroke::synthesized_color)
    {
        let (path, legend) =
            stroke_legend.map_or((None, None), |(path, legend)| (Some(path), Some(legend)));
        color_legend.adopt_field_legend(legend.as_ref(), path.as_deref().unwrap_or_default())?;
    } else if let Some((path, raw)) = &stroke_legend {
        // A stroke channel on the color field shares its legend.
        color_legend.merge_field_legend(raw, path)?;
    }
    let shapes = Rc::new(shape::Shapes::shared(value.as_object())?);
    let plain = value
        .as_object()
        .map(|top| shape::legend_symbol(top, legends.shows_mark_shape(), &shapes))
        .transpose()?;
    legends.set_shapes(shapes.clone(), plain.flatten());
    // Stack order and encoding.order of stacked bars / areas (vegalite_stack_order.rs).
    let listed = legends.color_range().stack_values();
    let order = stack_order::take_stack_order(
        &mut value,
        strict,
        color_time_keys,
        "",
        listed.as_deref().map(Vec::as_slice),
    )?;
    let overrides = super::vegalite_composition::VegaUnitScaleOverrides {
        color_range: legends.color_range(),
        stack_values: listed,
        steps: Some(steps),
        shapes,
        ..Default::default()
    };
    let (mut spec, records) = parse_unit_value_with_overrides(
        &mut value,
        strict,
        limits,
        &overrides,
        color_time_keys,
        "",
    )?;
    // A hidden color legend clears the series names; the dash and shape domains rank
    // the names as parsed.
    let series_names: Vec<String> = spec
        .series
        .iter()
        .map(|series| series.name.clone())
        .collect();
    scales.apply(&mut spec, false, steps, limits)?;
    axes.apply(&mut spec)?;
    let color_entries = guides::color_entries(&spec);
    let legend_properties = legend::apply_color_legend(&mut spec, color_legend, &legends)?;
    detail::apply_detail(&mut spec, detail);
    stroke_dash::apply_line_stroke(&mut spec, line_stroke.as_ref(), &series_names);
    stack_order::apply_stack_order(&mut spec, order);
    mark::apply_mark_style(&mut spec, mark_style, &records)?;
    // The styles of single records are in the order of the data until here.
    scale::order_categories(&mut spec, limits)?;
    stroke_dash::apply_line_stroke_width(&mut spec, line_stroke.as_ref(), &series_names);
    guides::apply_legends(&mut spec, &legends, color_entries, legend_properties);
    view::apply_view_properties(&mut spec, view_properties);
    Ok(spec)
}

/// Take an arc mark's geometry properties out of `value` (see `vegalite_arc.rs`), so
/// composed leaves pass the strict key check as standalone units do.
pub(super) fn take_arc_geometry(value: &mut Value) -> Result<(), String> {
    arc::take_arc_geometry(value, true).map(drop)
}

/// Take a line or area mark's `interpolate` / `tension` out of `value` (see
/// `vegalite_interpolate.rs`), for the same strict check of composed leaves.
pub(super) fn take_interpolation(value: &mut Value) -> Result<(), String> {
    interpolate::take_interpolation(value).map(drop)
}

/// Resolve encoding-level `aggregate` in place (see `vegalite_aggregate.rs`).
///
/// Composition leaves call this during expansion, after `preflight_composition` has
/// already bounded the raw rows of every view by `max_total_data_points`.
/// See [`rule::ranged_stacked_channel`].
pub(super) fn ranged_stacked_channel<R: Borrow<Map<String, Value>>>(
    top: &Map<String, Value>,
    records: &[R],
) -> Result<Option<&'static str>, String> {
    rule::ranged_stacked_channel(top, records)
}

/// Ranged bars and rects first drop records without a bin, as standalone units do.
///
/// With `data`, that of `top` is only a placeholder and `data` is read in its place.
pub(super) fn apply_encoding_aggregate(
    top: &mut Map<String, Value>,
    data: Option<&Value>,
    strict: bool,
    color_time_keys: &timeunit::ColorTimeKeys,
) -> Result<(), String> {
    match data {
        Some(data) => resolve_shared_records(top, data, usize::MAX, strict, color_time_keys),
        None => resolve_drawn_records(top, usize::MAX, strict, color_time_keys),
    }
}

/// A copy of `top` with a placeholder for its data, for [`resolve_shared_records`].
fn without_records(top: &Map<String, Value>) -> Map<String, Value> {
    top.iter()
        .map(|(key, value)| {
            let is_data = key == "data";
            (
                key.clone(),
                if is_data { Value::Null } else { value.clone() },
            )
        })
        .collect()
}

/// [`resolve_drawn_records`] for a `top` whose data is only a placeholder of `data`. The
/// records are often many and their aggregates few, so they are only copied for a view that
/// draws them one by one.
fn resolve_shared_records(
    top: &mut Map<String, Value>,
    data: &Value,
    max_records: usize,
    strict: bool,
    color_time_keys: &timeunit::ColorTimeKeys,
) -> Result<(), String> {
    let table = data
        .as_object()
        .and_then(|data| Some((data, data.get("values")?.as_array()?)));
    let Some((members, values)) = table.filter(|_| aggregate::has_aggregate(top)) else {
        top.insert("data".into(), data.clone());
        return resolve_drawn_records(top, max_records, strict, color_time_keys);
    };
    let mut rows: Vec<&Value> = values.iter().collect();
    if is_ranged_bar_or_rect(top) {
        rule::check_record_count(rows.len(), max_records)?;
        if let Some(encoding) = top.get("encoding").and_then(Value::as_object) {
            rule::retain_binned_rows(encoding, &mut rows);
        }
    }
    text::reject_ends(top)?;
    let stack = point_stack::take_stack(top)?;
    let drawn = aggregate::aggregate_rows(top, &rows, max_records)?
        .unwrap_or_else(|| rows.into_iter().cloned().collect());
    let mut drawn = Some(Value::Array(drawn));
    let members = members.iter().map(|(key, value)| {
        let rows = (key == "values").then(|| drawn.take()).flatten();
        (key.clone(), rows.unwrap_or_else(|| value.clone()))
    });
    let data = Value::Object(members.collect());
    top.insert("data".into(), data);
    finish_drawn_records(top, stack, max_records, strict, color_time_keys)
}

/// Replace the records with the ones the mark draws: aggregated, and without those that
/// miss a value it needs. Tables over `max_records` are rejected before rows are dropped.
/// The tests of `condition`s run in between: they see the aggregates, and the missing values
/// before those become the names of categories.
fn resolve_drawn_records(
    top: &mut Map<String, Value>,
    max_records: usize,
    strict: bool,
    color_time_keys: &timeunit::ColorTimeKeys,
) -> Result<(), String> {
    if is_ranged_bar_or_rect(top) {
        rule::drop_unbinned_records(top, max_records)?;
    }
    text::reject_ends(top)?;
    let stack = point_stack::take_stack(top)?;
    aggregate::apply_encoding_aggregate(top, max_records)?;
    finish_drawn_records(top, stack, max_records, strict, color_time_keys)
}

/// What [`resolve_drawn_records`] does after the aggregates.
fn finish_drawn_records(
    top: &mut Map<String, Value>,
    stack: Option<point_stack::PointStack>,
    max_records: usize,
    strict: bool,
    color_time_keys: &timeunit::ColorTimeKeys,
) -> Result<(), String> {
    channels::evaluate_conditions(top, strict, color_time_keys)?;
    missing::normalize_missing_values(top, max_records)?;
    if let Some(stack) = stack {
        stack.apply(top, color_time_keys)?;
    }
    Ok(())
}

pub(super) fn preflight_composition_unit(
    value: &Value,
    limits: &crate::guard::InputLimits,
) -> Result<usize, String> {
    let Some(object) = value.as_object() else {
        return Ok(0);
    };
    if read_mark_name(object) == Some("tick") {
        tick::preflight_tick_limits(object, limits)?;
    }
    preflight_categorical_bar_value(value, limits)
}

/// `bar` / `rect` with `x2` or `y2` is a ranged mark (gantt, floating bars, arbitrary
/// rectangles), and so is a bar at a date, which has a width of its own, and one that shows
/// each record of a category. It shares the rule mark's typed endpoint parsing and is drawn
/// as filled rectangles.
pub(crate) fn is_ranged_bar_or_rect(object: &Map<String, Value>) -> bool {
    time_bars::date_channel(object).is_some()
        || bar_rows::channel_of(object).is_some()
        || matches!(read_mark_name(object), Some("bar" | "rect"))
            && object
                .get("encoding")
                .and_then(Value::as_object)
                .is_some_and(|encoding| {
                    ["x2", "y2"]
                        .iter()
                        .any(|channel| encoding.get(*channel).is_some_and(|value| !value.is_null()))
                })
}

/// Whether `object` is a range area (`area` with a non-null `y2`).
pub(crate) fn is_ranged_area(object: &Map<String, Value>) -> bool {
    read_mark_name(object) == Some("area")
        && object
            .get("encoding")
            .and_then(Value::as_object)
            .and_then(|encoding| encoding.get("y2"))
            .is_some_and(|value| !value.is_null())
}

/// `area` with `y2` is a range area: the band between `y` and `y2`. It is the same
/// geometry as a pre-aggregated `errorband` (`y` + `y2`), so it is rewritten into one
/// with a fully opaque band and no borders. Returns `None` for other marks.
fn ranged_area_as_errorband(object: &Map<String, Value>) -> Result<Option<Value>, String> {
    if read_mark_name(object) != Some("area") {
        return Ok(None);
    }
    let Some(encoding) = object.get("encoding").and_then(Value::as_object) else {
        return Ok(None);
    };
    let present = |channel: &str| encoding.get(channel).is_some_and(|value| !value.is_null());
    if !present("y2") {
        if present("x2") {
            return Err("area encoding.x2 is not supported: range areas use y and y2".into());
        }
        return Ok(None);
    }
    if present("x2") {
        return Err("area encoding.x2 is not supported: range areas use y and y2".into());
    }
    check_object(encoding, &["x", "y", "y2", "color"], "encoding")?;
    // A range area needs its independent position: errorband alone would accept no x.
    if channel_field(encoding, "x").is_none() {
        return Err("area encoding.x.field is required for range areas".into());
    }
    let mut mark = Map::new();
    mark.insert("type".into(), Value::from("errorband"));
    let mut band = Map::new();
    band.insert("opacity".into(), Value::from(1));
    if let Some(area) = object.get("mark").and_then(Value::as_object) {
        check_object(
            area,
            &["type", "color", "opacity", "interpolate", "tension", "clip"],
            "mark",
        )?;
        for key in ["color", "interpolate", "tension", "clip"] {
            if let Some(value) = area.get(key) {
                mark.insert(key.into(), value.clone());
            }
        }
        // An area's opacity is the fill opacity of the band itself.
        if let Some(opacity) = area.get("opacity").filter(|value| !value.is_null()) {
            band.insert("opacity".into(), opacity.clone());
        }
    }
    mark.insert("band".into(), Value::Object(band));
    let mut errorband = object.clone();
    errorband.insert("mark".into(), Value::Object(mark));
    Ok(Some(Value::Object(errorband)))
}

pub(super) fn parse_unit_value_with_overrides(
    value: &mut Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
    scale_overrides: &super::vegalite_composition::VegaUnitScaleOverrides,
    color_time_keys: &timeunit::ColorTimeKeys,
    leaf: &str,
) -> Result<(ChartSpec, channels::RecordStyles), String> {
    // innerRadius / outerRadius / padAngle / cornerRadius on arc marks (vegalite_arc.rs).
    let mut arc_geometry = arc::take_arc_geometry(value, strict)?;
    if let Some(geometry) = &mut arc_geometry {
        // A time-unit color stacks by the dates behind its labels.
        geometry.use_color_time_keys(color_time_keys, leaf);
        geometry.use_stack_values(scale_overrides.stack_values.as_ref());
    }
    // interpolate / tension on line and area marks (vegalite_interpolate.rs).
    let curve = interpolate::take_interpolation(value)?;
    // Bars keep a temporal or quantitative x as categories, but its axis is continuous.
    let x_time_unit = color_time_keys.has_x_time_unit(value);
    let x_type = value
        .get("encoding")
        .and_then(Value::as_object)
        .and_then(|encoding| channel_type(encoding, "x"));
    let temporal_x = x_type == Some("temporal");
    let discrete_x = !temporal_x && x_type != Some("quantitative");
    let (mut spec, records) = parse_unit_value_without_arc_geometry(
        value,
        strict,
        limits,
        scale_overrides,
        color_time_keys,
        leaf,
    )?;
    scale_overrides.color_range.recolor(
        &mut spec,
        scale_overrides.color_categories.as_deref(),
        scale_overrides.color_numeric_domain,
    );
    if temporal_x || discrete_x && x_time_unit {
        // Vega-Lite thins the labels of every date.
        spec.x_axis.ticks.vega_look_mut().labels.overlap =
            Some(crate::ir::VegaLabelOverlap::Parity);
    } else if discrete_x {
        axis_defaults::turn_discrete_x_labels(&mut spec);
    }
    arc::apply_arc_geometry(&mut spec, arc_geometry)?;
    interpolate::apply_interpolation(&mut spec, curve);
    Ok((spec, records))
}

fn parse_unit_value_without_arc_geometry(
    value: &mut Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
    scale_overrides: &super::vegalite_composition::VegaUnitScaleOverrides,
    color_time_keys: &timeunit::ColorTimeKeys,
    leaf: &str,
) -> Result<(ChartSpec, channels::RecordStyles), String> {
    let mut records = channels::RecordStyles::default();
    let mut shares = axis_defaults::share_axes(value);
    for (share, before_aggregates) in shares.iter_mut().zip(scale_overrides.share_axes) {
        *share |= before_aggregates;
    }
    // The dates behind the labels of a time-unit color.
    let color_field = value
        .pointer("/encoding/color/field")
        .and_then(Value::as_str);
    let color_time_key = color_field
        .and_then(|field| timeunit::color_time_key(color_time_keys, field, leaf))
        .filter(|key| key.has_dates());
    if let Some(top) = value.as_object_mut() {
        resolve_drawn_records(top, limits.max_total_data_points, strict, color_time_keys)?;
        color_time_keys.scales.numbers().write_mark_ranges(top)?;
        // Some marks accept only what they draw.
        if !strict && read_mark_name(top) == Some("trail") {
            ignored::drop_undrawn_channels(top)?;
        }
    }
    // Trails on such a y, or with looks of points, are drawn as points. So are lines, below,
    // whose channels are not those of points.
    let mut free_path = match value.as_object().and_then(read_mark_name) {
        Some("trail") => free_path::take_free_path(value, strict, limits)?,
        _ => None,
    };
    // Its keys have been checked as those of a trail.
    let strict = strict && free_path.is_none();
    if let Some(top) = value.as_object_mut() {
        // Looks that differ from record to record (vegalite_channels.rs).
        let context = channels::ScaleContext {
            shapes: scale_overrides.shapes.clone(),
            size_domain: scale_overrides.size_numeric_domain,
            opacity_domain: scale_overrides.opacity_numeric_domain,
            steps: scale_overrides.steps.unwrap_or((20.0, 20.0)),
            composed: !leaf.is_empty(),
            clamp: color_time_keys.scales.clamp(),
            ranges: color_time_keys.scales.numbers(),
            sizes_are_widths: free_path.is_some(),
        };
        records = channels::take_channels(top, strict, &context)?;
        bar_rows::reject_unread_looks(top)?;
        // The aggregates have read them by now, and some marks accept only what they draw.
        if !strict {
            ignored::drop_undrawn_channels(top)?;
        }
    }
    // Lines on a y that is not a measure are drawn as points (vegalite_free_path.rs).
    if free_path.is_none() {
        free_path = free_path::take_free_path(value, strict, limits)?;
    }
    // Its keys have been checked as those of a line.
    let strict = strict && free_path.is_none();
    // Discrete / temporal positions on point marks (vegalite_point_scale.rs).
    let mut point_axes = match value.as_object_mut() {
        Some(top) => point_scale::take_point_axes(top, limits)?,
        None => point_scale::PointAxes::default(),
    };
    let mut spec = parse_unit_after_aggregate(
        value,
        strict,
        limits,
        scale_overrides,
        &records,
        point_axes.x_bins.as_ref(),
        color_time_key,
    )?;
    records.place(&mut spec)?;
    if let Some(path) = &mut free_path {
        path.apply(&mut spec, &records)?;
    }
    point_axes.apply(&mut spec);
    axis_defaults::apply_axis_defaults(&mut spec);
    if let Some(path) = &free_path {
        path.finish(&mut spec);
    }
    axis_defaults::apply_axis_look(&mut spec, value, shares);
    point_axes.finish(&mut spec);
    Ok((spec, records))
}

fn parse_unit_after_aggregate(
    value: &mut Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
    scale_overrides: &super::vegalite_composition::VegaUnitScaleOverrides,
    records: &channels::RecordStyles,
    x_bins: Option<&point_scale::BinFields>,
    color_time_key: Option<&timeunit::ColorTimeKey>,
) -> Result<ChartSpec, String> {
    if !strict && let Some(top) = value.as_object_mut() {
        rule::drop_unknown_keys(top);
    }
    let object = value
        .as_object()
        .ok_or_else(|| "トップレベルは object でなければなりません".to_string())?;

    if read_mark_name(object) == Some("tick") {
        return tick::parse_tick_spec(object, limits, scale_overrides);
    }
    if read_mark_name(object) == Some("rule") || is_ranged_bar_or_rect(object) {
        return rule::parse_rule_spec(
            object,
            limits,
            scale_overrides,
            color_time_key,
            records,
            strict,
        );
    }
    if read_mark_name(object) == Some("boxplot") {
        let top = value.as_object_mut().expect("object checked above");
        let mut spec = super::vegalite_boxplot::parse_boxplot_spec(top, limits)?;
        if has_color_field(top) {
            apply_special_color_domain(&mut spec, scale_overrides.color_categories.as_deref());
        }
        return Ok(spec);
    }
    if read_mark_name(object) == Some("image") {
        let top = value.as_object_mut().expect("object checked above");
        return image::parse_image_spec(top, strict, limits);
    }
    if read_mark_name(object) == Some("text") {
        let top = value.as_object().expect("object checked above");
        return text::parse_text_spec(top, strict, limits, scale_overrides, records);
    }
    if object
        .get("layer")
        .and_then(Value::as_array)
        .is_some_and(|layers| {
            layers.iter().any(|layer| {
                layer.as_object().and_then(|layer| read_mark_name(layer)) == Some("boxplot")
            })
        })
    {
        return Err("boxplot layer is not supported".into());
    }
    let ranged_area = ranged_area_as_errorband(object)?;
    let is_ranged_area = ranged_area.is_some();
    if let Some(errorband) = ranged_area {
        *value = errorband;
    }
    if strict {
        check_unknown_value(value)?;
    }

    let top = value.as_object_mut().expect("object checked above");

    if matches!(read_mark_name(top), Some("errorbar" | "errorband")) {
        let endpoints = if is_ranged_area {
            error_mark::EndpointOrder::Unordered
        } else {
            error_mark::EndpointOrder::Ordered
        };
        let mut spec = error_mark::parse_error_mark_spec(top, limits, endpoints)?;
        if is_ranged_area {
            // The zero is on the axis that the area measures, not on the one it runs along.
            let axis = &mut spec.y_axis;
            axis.begin_at_zero = axis.scale_kind == ScaleKind::Linear && axis.time.is_none();
            // カテゴリ x は band の中心に描くので、layer で x を共有する line なども揃える。
            if let ChartKind::ErrorMark(data) = &spec.kind
                && data
                    .ranges
                    .iter()
                    .any(|range| matches!(range.position, crate::ir::ErrorPosition::Category(_)))
            {
                spec.x_axis.offset = true;
            }
        }
        if has_color_field(top) {
            apply_special_color_domain(&mut spec, scale_overrides.color_categories.as_deref());
        }
        return Ok(spec);
    }

    let mut kind = parse_mark(top.get("mark"))?;
    if matches!(&kind, ChartKind::GeoShape { .. }) {
        return parse_geoshape_spec(top, limits, scale_overrides);
    }
    let is_area = read_mark_name(top) == Some("area");
    let records = parse_data_values(top.get("data"))?;
    let encoding = top
        .get("encoding")
        .and_then(Value::as_object)
        .ok_or_else(|| "encoding がありません".to_string())?;
    if matches!(kind, ChartKind::Line { .. } | ChartKind::Trail) {
        validate_line_channel_types(encoding, LineTypes::default())?;
    }
    if matches!(kind, ChartKind::Trail) {
        validate_trail_options(top, encoding)?;
    }

    // Vega-Lite の bar は x が連続 (quantitative)・y が離散 (nominal/ordinal) のとき、
    // または `mark.orient: "horizontal"` のとき横棒になる。横棒では値チャネルが x、
    // カテゴリチャネルが y なので、以降の処理 (カテゴリ=x_field / 値=y_field) に
    // 合わせて field を入れ替え、積み上げ設定も値チャネル (x) から読む。
    let bar_horizontal = matches!(kind, ChartKind::Bar { .. })
        && bar_is_horizontal(top.get("mark"), encoding, records.iter())?;
    let (x_field, y_field) = if bar_horizontal {
        (channel_field(encoding, "y"), channel_field(encoding, "x"))
    } else {
        (channel_field(encoding, "x"), channel_field(encoding, "y"))
    };
    // Grouped bars: `xOffset` (vertical) / `yOffset` (horizontal) splits each band into
    // sub-bands per offset value. Series are keyed by the offset field; with no color
    // channel every sub-band keeps the default color and no legend is drawn.
    let bar_offset_field = if matches!(kind, ChartKind::Bar { .. }) {
        bar_offset_field(encoding, bar_horizontal, strict)?
    } else {
        None
    };
    let explicit_color_field = channel_field(encoding, "color");
    if let (Some(offset), Some(color)) = (&bar_offset_field, &explicit_color_field)
        && offset != color
    {
        return Err(format!(
            "bar {}.field ({offset}) must match color.field ({color}); offsets independent of color are not supported yet",
            if bar_horizontal { "yOffset" } else { "xOffset" }
        ));
    }
    // Sub-band placement follows the series order, which is the color order: an offset
    // sorted differently from color would need independent scales, which are not
    // supported yet.
    if bar_offset_field.is_some() && explicit_color_field.is_some() {
        let offset_channel = if bar_horizontal { "yOffset" } else { "xOffset" };
        let stacked = stacked_measure(encoding, "bar", bar_horizontal);
        if !sort::same_sort(encoding, offset_channel, "color", stacked)? {
            return Err(format!(
                "bar {offset_channel}.sort must match color.sort; offsets ordered independently of color are not supported yet"
            ));
        }
    }
    let offset_without_color = bar_offset_field.is_some() && explicit_color_field.is_none();
    let color_field = explicit_color_field.or_else(|| bar_offset_field.clone());
    let mark_name = read_mark_name(top);
    let trail_size_field = if mark_name == Some("trail") {
        point_size_field(encoding)?
    } else {
        None
    };
    if trail_size_field.is_some() {
        validate_trail_size_type(encoding)?;
    }
    // Vega-Lite の実際のデフォルト: mark:"area" は color channel があり、かつ
    // encoding.y.stack が明示的に null でない限り積み上げになる。
    // 下の temporal_line 計算より前に置く必要はない(parse_mark が area も
    // ChartKind::Line{..} を返すため matches! は既に真)が、以降の全ロジックが
    // kind.stacked の最終値に依存するので、encoding が読める最初の地点で確定させる。
    let mut value_stack_mode = None;
    if is_area {
        value_stack_mode = Some(value_stack(encoding, "y")?);
        let stacked = color_field.is_some() && !y_stack_disabled(encoding);
        kind = ChartKind::Line {
            stacked,
            stacked_missing_values_are_gaps: true,
            layered_overlays: true,
            implicit_stacks: false,
        };
    }
    // Vega-Lite の bar は color などで系列が分かれると既定で `stack: "zero"`
    // (積み上げ)になる。`stack: null`/`false` は同じ帯への重ね描き、`"normalize"` は
    // 帯ごとの合計を 1 とした割合で積み上げる。
    let bar_stack = if matches!(kind, ChartKind::Bar { .. }) {
        let (value_channel, band_channel) = if bar_horizontal {
            ("x", "y")
        } else {
            ("y", "x")
        };
        // `stack` only applies to the value channel. strict mode rejects it on the band
        // channel instead of silently ignoring it.
        if strict
            && encoding
                .get(band_channel)
                .and_then(Value::as_object)
                .is_some_and(|channel| channel.contains_key("stack"))
        {
            return Err(format!(
                "encoding.{band_channel}.stack is not supported: {} bars stack along encoding.{value_channel}",
                if bar_horizontal {
                    "horizontal"
                } else {
                    "vertical"
                }
            ));
        }
        let mode = value_stack(encoding, value_channel)?;
        value_stack_mode = Some(mode);
        if bar_offset_field.is_some() {
            // Each sub-band holds a single offset value, so there is nothing to stack:
            // place the series side by side within the band.
            kind = ChartKind::Bar {
                horizontal: bar_horizontal,
                placement_stacked: false,
                value_stacked: false,
                group_explicit_stacks: false,
                implicit_value_stacks: false,
            };
            Some(StackMode::Grouped)
        } else {
            kind = ChartKind::Bar {
                horizontal: bar_horizontal,
                placement_stacked: true,
                value_stacked: mode != StackMode::Overlay,
                group_explicit_stacks: false,
                implicit_value_stacks: false,
            };
            Some(mode)
        }
    } else {
        None
    };
    let theta_field = channel_field(encoding, "theta");
    let path_scale = matches!(kind, ChartKind::Line { .. } | ChartKind::Trail)
        .then(|| path::PathScale::of(encoding))
        .flatten();
    let continuous_line = path_scale.is_some();
    let is_trail = matches!(kind, ChartKind::Trail);

    // 必須 encoding field の指定・存在・型を検証する。これを通せば field_f64/
    // field_category が 0/空へ黙って丸めることはなくなる(typo・欠損・型違いを明示エラーに)。
    match &kind {
        ChartKind::Bar { .. } | ChartKind::Line { .. } | ChartKind::Trail => {
            let xf = require_field(&x_field, "x")?;
            let yf = require_field(&y_field, "y")?;
            if !continuous_line {
                validate_category(&records, xf)?;
                validate_measure(&records, yf)?;
                if let Some(cf) = color_field.as_deref() {
                    validate_category(&records, cf)?;
                }
            }
            if let Some(sf) = trail_size_field.as_deref() {
                validate_trail_size_values(&records, sf)?;
            }
        }
        ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square => {
            let xf = require_field(&x_field, "x")?;
            let yf = require_field(&y_field, "y")?;
            validate_numeric(&records, xf)?;
            validate_numeric(&records, yf)?;
            if let Some(cf) = color_field.as_deref() {
                validate_category(&records, cf)?;
            }
        }
        ChartKind::Pie { .. } => {
            // 値は theta(無ければ y)、カテゴリは color(無ければ x)。
            let vf = theta_field
                .as_deref()
                .or(y_field.as_deref())
                .ok_or_else(|| {
                    "arc には encoding.theta.field または y.field が必要です".to_string()
                })?;
            validate_numeric(&records, vf)?;
            let cf = color_field
                .as_deref()
                .or(x_field.as_deref())
                .ok_or_else(|| {
                    "arc には encoding.color.field または x.field が必要です".to_string()
                })?;
            validate_category(&records, cf)?;
        }
        ChartKind::VegaRect { .. } => {
            let xf = require_field(&x_field, "x")?;
            let yf = require_field(&y_field, "y")?;
            let cf = require_field(&color_field, "color")?;
            validate_category(&records, xf)?;
            validate_category(&records, yf)?;
            // color は数値または文字列のカテゴリ(quantitative/nominal を後段で判定)。
            // 存在だけ確認、型は build_rect で扱う。
            for r in &records {
                match r.get(cf) {
                    Some(Value::Number(_) | Value::String(_) | Value::Bool(_)) => {}
                    Some(Value::Null) | None => {
                        return Err(format!(
                            "フィールド {cf} が見つかりません(typo? または null)"
                        ));
                    }
                    Some(_) => {
                        return Err(format!(
                            "フィールド {cf} は数値/文字列/真偽である必要があります"
                        ));
                    }
                }
            }
        }
        // Radar/Mixed は Vega-Lite mark から生成されない。
        _ => {}
    }

    // Bound the dense series before building them.
    if matches!(kind, ChartKind::Line { .. } | ChartKind::Trail)
        && color_field.is_some()
        && !continuous_line
    {
        let cats = distinct_categories(&records, x_field.as_deref());
        let groups = distinct_categories(&records, color_field.as_deref());
        if is_area && matches!(kind, ChartKind::Line { stacked: true, .. }) {
            preflight_stacked_area_shape(cats.len(), groups.len(), limits)?;
        }
        if is_trail {
            preflight_trail_shape(cats.len(), groups.len(), limits)?;
        } else if !is_area {
            preflight_categorical_line_shape(cats.len(), groups.len(), limits)?;
        }
    }

    let mut theme = vegalite_theme();
    if continuous_line
        && let Some(background) = top.get("background").filter(|value| !value.is_null())
    {
        let Some(background) = background.as_str().and_then(parse_color) else {
            return Err("background must be a valid color".to_string());
        };
        theme.background = Some(background);
    }

    // rect ヒートマップの場合、kind に cells を差し替え、series/categories は空。
    // encoding.<channel>.sort。積み上げ bar/area の値で並べるときは合計で比較する。
    let orders = sort::CategoryOrders::from_encoding(
        encoding,
        match kind {
            ChartKind::Bar { horizontal, .. } => stacked_measure(encoding, "bar", horizontal),
            ChartKind::Line { .. } if is_area => stacked_measure(encoding, "area", false),
            _ => None,
        },
    )?;
    let mut vega_color_ramp = None;
    if matches!(kind, ChartKind::VegaRect { .. }) {
        let color_type_hint = encoding
            .get("color")
            .and_then(Value::as_object)
            .and_then(|o| o.get("type"))
            .and_then(Value::as_str);
        // color.field は上流 validation で確認済みだが、"パニックしない" invariant を
        // 守るため require_field で Result 伝播する(実質 unreachable)。
        let cf = require_field(&color_field, "color")?;
        let color_type = infer_color_type(&records, cf, color_type_hint);
        // encoding.color.type: "quantitative" が指定されたのに、どのレコードも
        // 有限数値を持たないと build_rect 内で全セル None になり黙って空チャートを
        // 返す。build_rect の push 条件 (`Value::as_f64` && `is_finite()`) を裏返し、
        // 「全 bucket 空になる」ケースだけを明示 Err にする。
        // (validate_numeric ではなく any-finite ガードなのは、混在データへの耐性が意図的
        // (既存テストで pin 済み)なため。grid が実際にブランクになる場合のみ拒否する。)
        if color_type == ColorType::Quantitative
            && !records.is_empty()
            && !records.iter().any(|r| {
                r.get(cf)
                    .and_then(Value::as_f64)
                    .is_some_and(f64::is_finite)
            })
        {
            return Err(format!("フィールド {cf} は数値である必要があります"));
        }
        let color_ramp;
        (kind, color_ramp) = parse_rect_kind(
            &records,
            &orders,
            &x_field,
            &y_field,
            &color_field,
            color_type,
            &scale_overrides.color_range,
            limits,
            scale_overrides.color_numeric_domain,
            scale_overrides.color_categories.as_deref(),
        )?;
        vega_color_ramp = color_ramp;
    }

    let path_plan = match kind {
        ChartKind::Line { .. } | ChartKind::Trail => {
            path::PathPlan::of(encoding, &records, strict, limits)?
        }
        _ => path::PathPlan::default(),
    };
    // A stacked area in one part of a facet drops to zero where only other parts have records,
    // and bars side by side leave room for the groups of the other parts.
    let whole_rows = scale_overrides.whole_rows.as_deref().map(Vec::as_slice);
    let path_data = if let Some(path_scale) = path_scale {
        validate_temporal_color_channel(encoding)?;
        temporal_config(top)?;
        Some(build_temporal_line_with_overrides(
            path_scale,
            &records,
            &x_field,
            &y_field,
            &color_field,
            &theme,
            if is_trail {
                false
            } else {
                line_point_enabled(top)?
            },
            if is_trail {
                LineInterpolation::Linear
            } else {
                line_interpolation(top)?
            },
            trail_size_field.as_deref(),
            is_trail,
            matches!(kind, ChartKind::Line { stacked: true, .. }) || whole_rows.is_some(),
            whole_rows,
            x_bins,
            limits,
            &orders,
            scale_overrides.color_categories.as_deref(),
            scale_overrides.size_numeric_domain,
            &path_plan,
        )?)
    } else {
        None
    };
    // The size scale of a trail, whose sizes are summed for each point.
    let mut trail_size_domain = None;
    let (mut series, categories, x_domain) = if let Some(data) = path_data {
        trail_size_domain = data.trail_size_domain;
        let keys = data.domain.iter().map(|(key, _)| *key);
        let positions = match path_scale {
            Some(path::PathScale::Linear) => XPositions::Linear {
                values: keys.map(path::number_of_key).collect(),
            },
            _ => XPositions::Temporal {
                unix_millis: keys.collect(),
            },
        };
        let categories = data.domain.into_iter().map(|(_, label)| label).collect();
        (data.series, categories, Some(positions))
    } else {
        match &kind {
            ChartKind::Pie { .. } => {
                // pie のカテゴリは color.field 優先、なければ x.field。
                let cat_field = color_field.as_deref().or(x_field.as_deref());
                (
                    build_pie(
                        &orders,
                        &records,
                        &x_field,
                        &y_field,
                        &color_field,
                        &theta_field,
                        &theme,
                        scale_overrides.color_categories.as_deref(),
                    ),
                    orders.channel_categories(
                        if color_field.is_some() { "color" } else { "x" },
                        &records,
                        cat_field,
                    ),
                    None,
                )
            }
            ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square => (
                build_scatter(
                    &orders,
                    &records,
                    &x_field,
                    &y_field,
                    &color_field,
                    &theme,
                    scale_overrides.color_categories.as_deref(),
                    limits,
                )?,
                vec![],
                None,
            ),
            ChartKind::VegaRect { .. } => (vec![], vec![], None),
            _ => {
                let (series, size_domain) = build_categorical(
                    &orders,
                    &kind,
                    &records,
                    &x_field,
                    &y_field,
                    &color_field,
                    trail_size_field.as_deref(),
                    &theme,
                    limits,
                    scale_overrides.color_categories.as_deref(),
                    scale_overrides.size_numeric_domain,
                    &path_plan,
                    whole_rows,
                    value_stack_mode,
                )?;
                trail_size_domain = size_domain;
                (
                    series,
                    orders.channel_categories(
                        category_channel(&kind),
                        category_rows(&kind, &records, whole_rows),
                        x_field.as_deref(),
                    ),
                    None,
                )
            }
        }
    };
    if is_area {
        for s in &mut series {
            s.area = true;
        }
        // Without a color field only records that share an x have anything to stack on.
        if let ChartKind::Line { stacked, .. } = &mut kind
            && !y_stack_disabled(encoding)
            && series.iter().any(|s| s.row_categories().is_some())
        {
            *stacked = true;
        }
    }
    if matches!(kind, ChartKind::Line { .. }) {
        apply_line_overlays(top, &mut series, is_area, x_domain.is_none())?;
    }
    let mut vega_stack = None;
    if let Some(mode) = value_stack_mode {
        let grouped = bar_offset_field.is_some();
        vega_stack = restack_values(&mut series, mode, grouped, scale_overrides.stack_total)?;
        if grouped && mode == StackMode::Center {
            return Err(format!(
                "encoding.{}.stack \"center\" is not supported with bars side by side yet",
                if bar_horizontal { "x" } else { "y" }
            ));
        }
        // Even a lone series starts in the middle.
        if let ChartKind::Line { stacked, .. } = &mut kind
            && vega_stack.is_some()
        {
            *stacked = true;
        }
    }
    let vega_bar_rows = if value_stack_mode == Some(StackMode::Overlay)
        && matches!(kind, ChartKind::Bar { .. })
        && bar_offset_field.is_none()
        && series.len() > 1
    {
        bar_rows(
            &records,
            (x_field.as_deref(), &categories),
            (color_field.as_deref(), &series),
        )
    } else {
        Vec::new()
    };
    let categorical_line =
        matches!(kind, ChartKind::Line { .. } | ChartKind::Trail) && !continuous_line;
    // Bars fill their band, or an equal part of it when an offset channel splits it.
    let mut band_padding = crate::ir::BandPadding::default();
    if bar_stack.is_some() {
        band_padding = if bar_offset_field.is_some() {
            crate::ir::BandPadding::OFFSET
        } else {
            crate::ir::BandPadding::BAR
        };
        for s in &mut series {
            s.bar_geometry = Some(crate::ir::BarGeometryOptions {
                category_percentage: Some(1.0 - band_padding.inner),
                bar_percentage: Some(1.0),
                ..Default::default()
            });
        }
    }
    if offset_without_color && let Some(&color) = theme.palette.first() {
        for s in &mut series {
            s.fill = vec![color];
            s.stroke = vec![color];
        }
    }

    // scatter/bubble/square/rect は両軸ゼロ起点を強制しない。bar/line/pie は y のみ。
    let y_begin_at_zero = !matches!(
        kind,
        ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square | ChartKind::VegaRect { .. }
    );
    let scatter = matches!(
        &kind,
        ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square
    );
    let grid = if continuous_line {
        Some(temporal_axis_grid(theme.text_color))
    } else {
        None
    };
    let legend_title = if continuous_line {
        color_field
            .as_deref()
            .map(|field| channel_title(encoding, "color", field))
            .transpose()?
    } else {
        None
    };
    // A heatmap has no series to name its colors.
    let vega_color_domain = match (&kind, color_field.as_deref()) {
        (ChartKind::VegaRect { .. }, Some(field))
            if infer_color_type(
                &records,
                field,
                encoding
                    .get("color")
                    .and_then(|color| color.get("type"))
                    .and_then(Value::as_str),
            ) == ColorType::Nominal =>
        {
            let categories = orders.channel_categories("color", &records, Some(field));
            let shared = scale_overrides.color_categories.as_deref();
            let palette = scale_overrides
                .color_range
                .palette(shared.unwrap_or(&categories), None);
            categories
                .into_iter()
                .enumerate()
                .map(|(index, category)| {
                    let slot = category_palette_index(&category, index, shared);
                    (category, palette_pick(&palette, slot))
                })
                .collect()
        }
        _ => Vec::new(),
    };
    let vega_size_scale = trail_size_domain.map(|domain| {
        crate::ir::VegaNumberScale::linear(
            size_domain_with_zero(domain),
            (TRAIL_WIDTH_MIN_PX, TRAIL_WIDTH_MAX_PX),
        )
    });

    // VL トップレベルの width/height/title を反映する(無ければ既定 800x450・無題)。
    // title は文字列、または `{"text": "..."}` オブジェクトを受ける。
    let width = top
        .get("width")
        .and_then(Value::as_f64)
        .filter(|w| w.is_finite() && *w > 0.0)
        .unwrap_or(800.0);
    let height = top
        .get("height")
        .and_then(Value::as_f64)
        .filter(|h| h.is_finite() && *h > 0.0)
        .unwrap_or(450.0);
    let title = match top.get("title") {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Object(o)) => o
            .get("text")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(str::to_string),
        _ => None,
    };

    Ok(ChartSpec {
        kind,
        series,
        categories,
        x_positions: x_domain.unwrap_or_default(),
        y_positions: XPositions::Category,
        x_axis: AxisSpec {
            title: None,
            min: None,
            max: None,
            suggested_min: None, // Vega-Lite の scale.domainMin は未実装
            suggested_max: None, // Vega-Lite の scale.domainMax は未実装
            // 横棒では x が値軸になるため、縦棒の y 軸と同じくゼロ起点・グリッドあり。
            begin_at_zero: bar_horizontal,
            // bar は帯スケール: カテゴリを帯の中心に置き、端の棒が切れないようにする。
            // line / area / trail は point scale (padding 0.5) で、位置は帯の中心と同じ。
            offset: categorical_line || (bar_stack.is_some() && !bar_horizontal),
            band_padding: if bar_horizontal {
                crate::ir::BandPadding::default()
            } else {
                band_padding
            },
            grid: if continuous_line || scatter || bar_horizontal {
                grid.clone().unwrap_or_default()
            } else {
                AxisGrid {
                    display: false,
                    ..AxisGrid::default()
                }
            },
            border: AxisBorder::default(),
            scale_kind: ScaleKind::Linear,
            time: None,
            ticks: AxisTickOptions {
                vega_stack: vega_stack.filter(|_| bar_horizontal),
                ..Default::default()
            },
            top: false,
        },
        y_axis: AxisSpec {
            title: None,
            min: None,
            max: None,
            suggested_min: None, // Vega-Lite の scale.domainMin は未実装
            suggested_max: None, // Vega-Lite の scale.domainMax は未実装
            begin_at_zero: y_begin_at_zero && !bar_horizontal,
            offset: bar_horizontal,
            band_padding: if bar_horizontal {
                band_padding
            } else {
                crate::ir::BandPadding::default()
            },
            grid: if bar_horizontal {
                AxisGrid {
                    display: false,
                    ..AxisGrid::default()
                }
            } else {
                grid.unwrap_or_default()
            },
            border: AxisBorder::default(),
            scale_kind: ScaleKind::Linear,
            time: None,
            ticks: AxisTickOptions {
                vega_stack: vega_stack.filter(|_| !bar_horizontal),
                ..Default::default()
            },
            top: false,
        },
        legend: if continuous_line && color_field.is_some() {
            LegendPos::Right
        } else if continuous_line || offset_without_color {
            LegendPos::None
        } else {
            LegendPos::Top
        },
        legend_options: crate::ir::LegendOptions {
            vega_color_domain,
            vega_color_ramp,
            vega_size_scale,
            ..Default::default()
        },
        legend_title,
        title,
        chartjs_title: None,
        chartjs_subtitle: None,
        width,
        height,
        size_mode: if continuous_line {
            SizeMode::PlotArea
        } else {
            SizeMode::Canvas
        },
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
        vega_bar_rows,
        chartjs_declaration_indices: Vec::new(),
        chartjs_canvas_fit: None,
        index_axes: None,
        chartjs_annotations: Vec::new(),
    })
}

fn apply_special_color_domain(spec: &mut ChartSpec, shared_categories: Option<&[String]>) {
    let Some(shared_categories) = shared_categories else {
        return;
    };
    if let ChartKind::VegaBoxPlot(data) = &mut spec.kind {
        data.color_categories = shared_categories.to_vec();
        for group in &mut data.groups {
            if let Some(label) = group.color_label.as_deref()
                && let Some(index) = shared_categories.iter().position(|value| value == label)
            {
                group.color = palette_pick(&spec.theme.palette, index);
            }
        }
    }
    for (index, series) in spec.series.iter_mut().enumerate() {
        let palette_index = category_palette_index(&series.name, index, Some(shared_categories));
        let color = palette_pick(&spec.theme.palette, palette_index);
        series.fill = vec![color];
        series.stroke = vec![color];
    }
}

fn has_color_field(top: &Map<String, Value>) -> bool {
    top.get("encoding")
        .and_then(Value::as_object)
        .and_then(|encoding| encoding.get("color"))
        .and_then(Value::as_object)
        .and_then(|color| color.get("field"))
        .and_then(Value::as_str)
        .is_some()
}

fn parse_geoshape_spec(
    top: &Map<String, Value>,
    limits: &crate::guard::InputLimits,
    scale_overrides: &super::vegalite_composition::VegaUnitScaleOverrides,
) -> Result<ChartSpec, String> {
    let data = top
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| "geoshape requires an inline data object".to_string())?;
    if data.contains_key("url") {
        return Err(
            "data.url is unsupported for geoshape; provide inline GeoJSON in data.values"
                .to_string(),
        );
    }
    let values = data
        .get("values")
        .ok_or_else(|| "geoshape requires inline data.values GeoJSON".to_string())?;
    let values = geoshape_format_values(data.get("format"), values)?;

    let encoding = match top.get("encoding") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_object()
                .ok_or_else(|| "encoding must be an object for geoshape".to_string())?,
        ),
    };
    let shape_field = encoding
        .and_then(|encoding| encoding.get("shape"))
        .map(parse_geoshape_field_channel)
        .transpose()?;
    let color_encoding = encoding
        .and_then(|encoding| encoding.get("color"))
        .filter(|value| !value.is_null())
        .map(parse_geoshape_color_encoding)
        .transpose()?;

    let features = crate::geoshape::parse_geojson(values, shape_field.as_deref(), limits)?;
    let projection = parse_geoshape_projection(top.get("projection"))?;
    let mut style = parse_geoshape_mark_style(top.get("mark"))?;
    let clip_marks = match top.get("mark").and_then(|mark| mark.get("clip")) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(clip)) => *clip,
        Some(_) => return Err("mark.clip must be a boolean".to_string()),
    };
    let mark_fill_is_explicit = top
        .get("mark")
        .and_then(Value::as_object)
        .is_some_and(|mark| mark.contains_key("fill") || mark.contains_key("color"));
    let mut colors = GeoshapeColors {
        fills: vec![None; features.len()],
        ..GeoshapeColors::default()
    };
    if let Some(GeoshapeColorEncoding::Field(field, type_hint)) = &color_encoding {
        let orders = sort::CategoryOrders::from_encoding(encoding.unwrap_or(&Map::new()), None)?;
        colors = resolve_geoshape_colors(
            &features,
            field,
            type_hint.clone(),
            &orders,
            &scale_overrides.color_range,
            scale_overrides.color_categories.as_deref(),
            scale_overrides.color_numeric_domain,
        )?;
        // A missing choropleth value remains unfilled; mark.fill/color is only a default when
        // there is no field encoding.
        *style.painted() = None;
    } else if let Some(GeoshapeColorEncoding::Value(color)) = color_encoding {
        *style.painted() = Some(color);
    } else if style.fill.is_none() && !mark_fill_is_explicit && !style.outlined {
        // Vega-Lite's default geoshape color is the first Tableau10 color.
        style.fill = Some(GEOSHAPE_DEFAULT_COLOR);
    }

    let mut theme = vegalite_theme();
    if let Some(background) = top.get("background").filter(|value| !value.is_null()) {
        let color = background
            .as_str()
            .and_then(parse_color)
            .ok_or_else(|| "background must be a valid color".to_string())?;
        theme.background = Some(color);
    }
    let width = top
        .get("width")
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(800.0);
    let height = top
        .get("height")
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(450.0);
    let title = match top.get("title") {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(Value::Object(object)) => object
            .get("text")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string),
        _ => None,
    };

    Ok(ChartSpec {
        kind: ChartKind::GeoShape {
            data: Box::new(GeoShape {
                features: features
                    .into_iter()
                    .zip(colors.fills)
                    .map(|(feature, fill)| GeoFeature {
                        geometry: feature.geometry,
                        fill,
                    })
                    .collect(),
                projection,
                style,
            }),
        },
        series: Vec::new(),
        categories: Vec::new(),
        x_positions: XPositions::Category,
        y_positions: XPositions::Category,
        x_axis: plain_axis_spec(),
        y_axis: plain_axis_spec(),
        legend: LegendPos::None,
        legend_options: crate::ir::LegendOptions {
            vega_color_domain: colors.domain,
            vega_color_ramp: colors.ramp,
            ..Default::default()
        },
        legend_title: None,
        title,
        chartjs_title: None,
        chartjs_subtitle: None,
        width,
        height,
        size_mode: SizeMode::Canvas,
        view_frame: None,
        view_box: None,
        clip_marks,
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

/// The part of the inline `values` that `data.format` picks: all of them, or what the
/// path `format.property` names (`"features"` of a FeatureCollection).
fn geoshape_format_values<'a>(
    format: Option<&Value>,
    values: &'a Value,
) -> Result<&'a Value, String> {
    let Some(format) = format.filter(|value| !value.is_null()) else {
        return Ok(values);
    };
    let format = format
        .as_object()
        .ok_or_else(|| "data.format must be an object for geoshape".to_string())?;
    match format.get("type").filter(|value| !value.is_null()) {
        None => {}
        Some(Value::String(kind)) if kind == "json" => {}
        Some(Value::String(kind)) if kind.eq_ignore_ascii_case("topojson") => {
            return Err(
                "TopoJSON is unsupported for geoshape; convert it to inline GeoJSON first"
                    .to_string(),
            );
        }
        Some(Value::String(kind)) => {
            return Err(format!(
                "data.format.type {kind:?} is unsupported for geoshape; provide inline GeoJSON"
            ));
        }
        Some(_) => return Err("data.format.type must be a string for geoshape".to_string()),
    }
    let property = match format.get("property").filter(|value| !value.is_null()) {
        None => return Ok(values),
        Some(Value::String(property)) => property,
        Some(_) => return Err("data.format.property must be a string for geoshape".to_string()),
    };
    if property.is_empty() {
        return Ok(values);
    }
    let path = transform::split_access_path(property)?;
    bin::value_at_path(values, &path)
        .ok_or_else(|| format!("data.format.property {property:?} was not found in data.values"))
}

/// The value of `field` in one feature. A key of the source record or of the feature's
/// properties named exactly `field` comes first; otherwise a path such as
/// `properties.density` is followed into the record, as Vega reads a nested field.
fn geoshape_field_value<'a>(
    feature: &'a crate::geoshape::RawGeoFeature,
    field: &str,
    path: &[String],
) -> Option<&'a Value> {
    feature
        .record
        .get(field)
        .or_else(|| feature.properties.get(field))
        .or_else(|| {
            let (first, rest) = path.split_first().filter(|(_, rest)| !rest.is_empty())?;
            // Features of a collection share the collection as their record, so their own
            // `properties` are kept beside it.
            let root = match feature.record.get(first) {
                Some(root) => root,
                None if first == "properties" => {
                    let (key, rest) = rest.split_first()?;
                    return bin::value_at_path(feature.properties.get(key)?, rest);
                }
                None => return None,
            };
            bin::value_at_path(root, rest)
        })
}

/// An axis without any settings.
fn plain_axis_spec() -> AxisSpec {
    AxisSpec {
        title: None,
        min: None,
        max: None,
        suggested_min: None,
        suggested_max: None,
        begin_at_zero: false,
        offset: false,
        band_padding: crate::ir::BandPadding::default(),
        grid: AxisGrid::default(),
        border: AxisBorder::default(),
        scale_kind: ScaleKind::Linear,
        time: None,
        ticks: AxisTickOptions::default(),
        top: false,
    }
}

fn parse_geoshape_field_channel(value: &Value) -> Result<String, String> {
    let channel = value
        .as_object()
        .ok_or_else(|| "encoding.shape must be an object".to_string())?;
    let field = channel
        .get("field")
        .and_then(Value::as_str)
        .ok_or_else(|| "encoding.shape.field must be a string".to_string())?;
    if field.is_empty() {
        return Err("encoding.shape.field must not be empty".to_string());
    }
    if let Some(field_type) = channel.get("type").filter(|value| !value.is_null())
        && field_type.as_str() != Some("geojson")
    {
        return Err("encoding.shape.type must be \"geojson\"".to_string());
    }
    Ok(field.to_string())
}

/// The fills of the features, and the color scale they come from.
#[derive(Default)]
struct GeoshapeColors {
    fills: Vec<Option<Color>>,
    /// The values of a discrete scale with their colors.
    domain: Vec<(String, Color)>,
    /// A continuous scale.
    ramp: Option<crate::ir::VegaColorRamp>,
}

enum GeoshapeColorEncoding {
    Field(String, Option<String>),
    Value(Color),
}

fn parse_geoshape_color_encoding(value: &Value) -> Result<GeoshapeColorEncoding, String> {
    let channel = value
        .as_object()
        .ok_or_else(|| "encoding.color must be an object".to_string())?;
    // A scale of a field is in the legend context by now.
    if channel.contains_key("scale") {
        return Err("encoding.color.scale is unsupported for geoshape".to_string());
    }
    match (channel.get("field"), channel.get("value")) {
        (Some(Value::String(field)), None) if !field.is_empty() => {
            let type_hint = match channel.get("type").filter(|value| !value.is_null()) {
                None => None,
                Some(Value::String(value))
                    if matches!(value.as_str(), "quantitative" | "nominal" | "ordinal") =>
                {
                    Some(value.clone())
                }
                Some(Value::String(value)) => {
                    return Err(format!(
                        "encoding.color.type {value:?} is unsupported for geoshape"
                    ));
                }
                Some(other) => {
                    return Err(format!(
                        "encoding.color.type must be a string, got {}",
                        json_value_type(other)
                    ));
                }
            };
            Ok(GeoshapeColorEncoding::Field(field.clone(), type_hint))
        }
        (Some(_), Some(_)) => {
            Err("encoding.color cannot combine field and value for geoshape".to_string())
        }
        (Some(_), None) => Err("encoding.color.field must be a non-empty string".to_string()),
        (None, Some(_)) if channel.contains_key("type") => {
            Err("encoding.color.value cannot be combined with type for geoshape".to_string())
        }
        (None, Some(value)) => {
            let color = value
                .as_str()
                .and_then(parse_color)
                .ok_or_else(|| "encoding.color.value must be a valid color string".to_string())?;
            Ok(GeoshapeColorEncoding::Value(color))
        }
        (None, None) => Err("encoding.color requires field or value".to_string()),
    }
}

fn parse_geoshape_mark_style(mark: Option<&Value>) -> Result<GeoShapeStyle, String> {
    let Some(mark) = mark else {
        return Err("mark is required for geoshape".to_string());
    };
    let Some(object) = mark.as_object() else {
        return Ok(GeoShapeStyle {
            outlined: false,
            fill: Some(GEOSHAPE_DEFAULT_COLOR),
            stroke: None,
            stroke_width: 1.0,
        });
    };
    let outlined = match object.get("filled").filter(|value| !value.is_null()) {
        None => false,
        Some(Value::Bool(filled)) => !filled,
        Some(_) => return Err("mark.filled must be a boolean".to_string()),
    };
    let color = parse_mark_color(object, "color")?;
    let mut fill = parse_mark_color(object, "fill")?;
    let mut stroke = parse_mark_color(object, "stroke")?;
    if outlined {
        stroke = stroke.or(color).or(Some(Some(GEOSHAPE_DEFAULT_COLOR)));
    } else {
        fill = fill.or(color);
    }
    let stroke_width = match object.get("strokeWidth") {
        None | Some(Value::Null) => 1.0,
        Some(Value::Number(value)) => value
            .as_f64()
            .filter(|value| value.is_finite() && *value >= 0.0)
            .ok_or_else(|| "mark.strokeWidth must be finite and non-negative".to_string())?,
        Some(other) => {
            return Err(format!(
                "mark.strokeWidth must be a number, got {}",
                json_value_type(other)
            ));
        }
    };
    Ok(GeoShapeStyle {
        outlined,
        fill: fill.flatten(),
        stroke: stroke.flatten(),
        stroke_width,
    })
}

const GEOSHAPE_DEFAULT_COLOR: Color = Color {
    r: 76,
    g: 120,
    b: 168,
    a: 1.0,
};

/// Outer `None` means the property was absent; `Some(None)` means an explicit JSON null.
fn parse_mark_color(mark: &Map<String, Value>, key: &str) -> Result<Option<Option<Color>>, String> {
    let Some(value) = mark.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(Some(None));
    }
    let color = value
        .as_str()
        .and_then(parse_color)
        .ok_or_else(|| format!("mark.{key} must be a valid color string or null"))?;
    Ok(Some(Some(color)))
}

fn resolve_geoshape_colors(
    features: &[crate::geoshape::RawGeoFeature],
    field: &str,
    type_hint: Option<String>,
    orders: &sort::CategoryOrders,
    color_range: &color_range::ColorRange,
    shared_categories: Option<&[String]>,
    shared_numeric_domain: Option<(f64, f64)>,
) -> Result<GeoshapeColors, String> {
    let path = if field.contains(['.', '[']) {
        // A property may be named exactly like this even when it is no valid path.
        transform::split_access_path(field).unwrap_or_default()
    } else {
        Vec::new()
    };
    let values = features
        .iter()
        .map(|feature| geoshape_field_value(feature, field, &path))
        .collect::<Vec<_>>();
    if !features.is_empty() && values.iter().all(Option::is_none) {
        return Err(format!(
            "encoding.color.field {field:?} was not found in records or Feature properties"
        ));
    }
    let non_null = values
        .iter()
        .flatten()
        .copied()
        .filter(|value| !value.is_null())
        .collect::<Vec<_>>();
    let color_type = match type_hint.as_deref() {
        Some("quantitative") => ColorType::Quantitative,
        Some("nominal" | "ordinal") => ColorType::Nominal,
        Some(other) => {
            return Err(format!("unsupported geoshape color type {other:?}"));
        }
        None if !non_null.is_empty()
            && non_null
                .iter()
                .all(|value| value.as_f64().is_some_and(f64::is_finite)) =>
        {
            ColorType::Quantitative
        }
        None => ColorType::Nominal,
    };
    match color_type {
        ColorType::Quantitative => {
            let mut numbers = Vec::with_capacity(values.len());
            for (index, value) in values.iter().enumerate() {
                match value {
                    None | Some(Value::Null) => numbers.push(None),
                    Some(value) => {
                        let number = value.as_f64().filter(|number| number.is_finite()).ok_or_else(
                            || {
                                format!(
                                    "encoding.color.field {field:?} must be numeric at feature {index}"
                                )
                            },
                        )?;
                        numbers.push(Some(number));
                    }
                }
            }
            let min = shared_numeric_domain
                .map(|domain| domain.0)
                .or_else(|| numbers.iter().flatten().copied().reduce(f64::min));
            let max = shared_numeric_domain
                .map(|domain| domain.1)
                .or_else(|| numbers.iter().flatten().copied().reduce(f64::max));
            let Some((min, max)) = min.zip(max) else {
                return Ok(GeoshapeColors {
                    fills: vec![None; values.len()],
                    ..GeoshapeColors::default()
                });
            };
            let scale = color_range.for_numbers()?.scale((min, max));
            Ok(GeoshapeColors {
                fills: numbers
                    .into_iter()
                    .map(|value| Some(scale.as_ref()?.color(value?)))
                    .collect(),
                domain: Vec::new(),
                ramp: scale.map(|scale| scale.ramp()),
            })
        }
        ColorType::Nominal => {
            let distinct = geoshape_categories(features, &values, field, orders);
            let palette = color_range.palette(shared_categories.unwrap_or(&distinct), None);
            let domain: Vec<(String, Color)> = distinct
                .into_iter()
                .enumerate()
                .map(|(index, category)| {
                    let slot = category_palette_index(&category, index, shared_categories);
                    (category, palette_pick(&palette, slot))
                })
                .collect();
            let colors: HashMap<&str, Color> = domain
                .iter()
                .map(|(category, color)| (category.as_str(), *color))
                .collect();
            let fills = values
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    let Some(value) = value.filter(|value| !value.is_null()) else {
                        return Ok(None);
                    };
                    let category = geoshape_category(value).ok_or_else(|| {
                        format!("encoding.color.field {field:?} must be scalar at feature {index}")
                    })?;
                    Ok(colors.get(category.as_str()).copied())
                })
                .collect::<Result<_, String>>()?;
            Ok(GeoshapeColors {
                fills,
                domain,
                ramp: None,
            })
        }
    }
}

/// The distinct categories among `values`, the color `field` of each of `features`, in the
/// order of the color scale, as on other marks.
///
/// The features of one collection share their source record, which may be large: records
/// and labels are borrowed here, never copied for each feature.
fn geoshape_categories(
    features: &[crate::geoshape::RawGeoFeature],
    values: &[Option<&Value>],
    field: &str,
    orders: &sort::CategoryOrders,
) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut records: Vec<Map<String, Value>> = Vec::new();
    let mut rows = Vec::new();
    for (feature, value) in features.iter().zip(values) {
        let Some((value, category)) =
            value.and_then(|value| Some((value, geoshape_category(value)?)))
        else {
            continue;
        };
        let next = records.len();
        let index = *seen.entry(category).or_insert(next);
        if index == next {
            records.push(Map::from_iter([(field.to_owned(), value.clone())]));
        }
        rows.push((feature, index));
    }
    if !orders.ranks_by_measure("color") {
        return orders.channel_categories("color", &records, Some(field));
    }
    let labels = distinct_categories(&records, Some(field));
    let measure = orders.measure_field("color");
    let no_measure = Map::new();
    let rows = rows.into_iter().map(|(feature, index)| {
        // A key of the record wins over the same property.
        let record = match measure {
            Some(measure) if !feature.record.contains_key(measure) => &feature.properties,
            _ => &*feature.record,
        };
        // A geometry or another nested value ranks nothing.
        let nested = measure
            .and_then(|measure| record.get(measure))
            .is_some_and(|value| value.is_object() || value.is_array());
        let record = if nested { &no_measure } else { record };
        (record, labels[index].as_str().into())
    });
    orders.rank_by_measure("color", labels.clone(), field, rows)
}

fn normalize_quantitative_value(value: f64, min: f64, max: f64, range: f64) -> f64 {
    if range.is_finite() {
        return (value - min) / range;
    }

    // Finite endpoints can still produce an infinite difference (for example -1e308..1e308).
    // Scale the domain first so interpolation keeps the same relative positions without overflow.
    let scale = min.abs().max(max.abs());
    ((value / scale) - (min / scale)) / ((max / scale) - (min / scale))
}

fn geoshape_category(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(number_category(value)),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

fn parse_geoshape_projection(value: Option<&Value>) -> Result<GeoProjection, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(GeoProjection::default());
    };
    let object = value
        .as_object()
        .ok_or_else(|| "projection must be an object".to_string())?;
    let mut projection = GeoProjection::default();
    if let Some(projection_type) = object.get("type").filter(|value| !value.is_null()) {
        let name = projection_type
            .as_str()
            .ok_or_else(|| "projection.type must be a string".to_string())?;
        projection.projection_type = parse_geoshape_projection_type(name)
            .ok_or_else(|| format!("unsupported projection.type {name:?}"))?;
    }
    projection.center = parse_geo_pair(object.get("center"), "projection.center")?;
    if let Some(value) = object.get("rotate").filter(|value| !value.is_null()) {
        let values = value
            .as_array()
            .ok_or_else(|| "projection.rotate must be a 2- or 3-number array".to_string())?;
        if values.len() != 2 && values.len() != 3 {
            return Err("projection.rotate must contain 2 or 3 numbers".to_string());
        }
        let mut rotate = [0.0; 3];
        for (index, value) in values.iter().enumerate() {
            rotate[index] = value
                .as_f64()
                .filter(|number| number.is_finite())
                .ok_or_else(|| format!("projection.rotate[{index}] must be finite"))?;
        }
        projection.rotate = Some(rotate);
    }
    projection.clip_angle = geo_optional_f64(object, "clipAngle", "projection.clipAngle")?;
    if projection
        .clip_angle
        .is_some_and(|angle| angle <= 0.0 || angle > 180.0)
    {
        return Err("projection.clipAngle must be in (0, 180]".to_string());
    }
    if let Some(value) = object.get("clipExtent").filter(|value| !value.is_null()) {
        let extent = value
            .as_array()
            .filter(|extent| extent.len() == 2)
            .ok_or_else(|| "projection.clipExtent must contain two coordinate pairs".to_string())?;
        let first = parse_geo_pair(Some(&extent[0]), "projection.clipExtent[0]")?
            .ok_or_else(|| "projection.clipExtent[0] must be a coordinate pair".to_string())?;
        let second = parse_geo_pair(Some(&extent[1]), "projection.clipExtent[1]")?
            .ok_or_else(|| "projection.clipExtent[1] must be a coordinate pair".to_string())?;
        let [[x0, y0], [x1, y1]] = [first, second];
        if x1 < x0 || y1 < y0 {
            return Err("projection.clipExtent corners must be ordered".to_string());
        }
        projection.clip_extent = Some([first, second]);
    }
    projection.parallels = parse_geo_pair(object.get("parallels"), "projection.parallels")?;
    projection.point_radius =
        geo_optional_f64(object, "pointRadius", "projection.pointRadius")?.unwrap_or(4.5);
    if projection.point_radius < 0.0 || projection.point_radius > crate::guard::MAX_MARKER_RADIUS_PX
    {
        return Err("projection.pointRadius must be in [0, 32768]".to_string());
    }
    projection.precision = geo_optional_f64(object, "precision", "projection.precision")?;
    if projection
        .precision
        .is_some_and(|precision| precision < 0.0)
    {
        return Err("projection.precision must be non-negative".to_string());
    }
    projection.scale = geo_optional_f64(object, "scale", "projection.scale")?;
    if projection.scale.is_some_and(|scale| scale <= 0.0) {
        return Err("projection.scale must be positive".to_string());
    }
    projection.translate = parse_geo_pair(object.get("translate"), "projection.translate")?;
    projection.reflect_x =
        geo_optional_bool(object, "reflectX", "projection.reflectX")?.unwrap_or(false);
    projection.reflect_y =
        geo_optional_bool(object, "reflectY", "projection.reflectY")?.unwrap_or(false);
    projection.view = geo::map_view(Some(value));
    if projection.projection_type != GeoProjectionType::Identity
        && (projection.reflect_x || projection.reflect_y)
    {
        return Err("projection.reflectX and reflectY are only supported for identity".to_string());
    }
    if projection.projection_type == GeoProjectionType::Identity
        && (projection.center.is_some()
            || projection.rotate.is_some()
            || projection.clip_angle.is_some()
            || projection.parallels.is_some())
    {
        return Err(
            "identity supports scale, translate, reflectX, reflectY, and clipExtent only"
                .to_string(),
        );
    }
    if projection.projection_type == GeoProjectionType::AlbersUsa
        && (projection.center.is_some()
            || projection.rotate.is_some()
            || projection.clip_angle.is_some()
            || projection.parallels.is_some())
    {
        return Err(
            "albersUsa supports scale, translate, pointRadius, and clipExtent only".to_string(),
        );
    }
    if projection.parallels.is_some()
        && !matches!(
            projection.projection_type,
            GeoProjectionType::Albers
                | GeoProjectionType::ConicConformal
                | GeoProjectionType::ConicEqualArea
                | GeoProjectionType::ConicEquidistant
        )
    {
        return Err("projection.parallels is supported only by conic projections".to_string());
    }
    Ok(projection)
}

fn parse_geoshape_projection_type(name: &str) -> Option<GeoProjectionType> {
    use GeoProjectionType as P;
    match name.to_ascii_lowercase().as_str() {
        "albers" => Some(P::Albers),
        "albersusa" => Some(P::AlbersUsa),
        "azimuthalequalarea" => Some(P::AzimuthalEqualArea),
        "azimuthalequidistant" => Some(P::AzimuthalEquidistant),
        "conicconformal" => Some(P::ConicConformal),
        "conicequalarea" => Some(P::ConicEqualArea),
        "conicequidistant" => Some(P::ConicEquidistant),
        "equalearth" => Some(P::EqualEarth),
        "equirectangular" => Some(P::Equirectangular),
        "gnomonic" => Some(P::Gnomonic),
        "identity" => Some(P::Identity),
        "mercator" => Some(P::Mercator),
        "naturalearth1" => Some(P::NaturalEarth1),
        "orthographic" => Some(P::Orthographic),
        "stereographic" => Some(P::Stereographic),
        "transversemercator" => Some(P::TransverseMercator),
        _ => None,
    }
}

fn geo_optional_f64(
    object: &Map<String, Value>,
    key: &str,
    path: &str,
) -> Result<Option<f64>, String> {
    let Some(value) = object.get(key).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    value
        .as_f64()
        .filter(|value| value.is_finite())
        .map(Some)
        .ok_or_else(|| format!("{path} must be finite number"))
}

fn geo_optional_bool(
    object: &Map<String, Value>,
    key: &str,
    path: &str,
) -> Result<Option<bool>, String> {
    let Some(value) = object.get(key).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    value
        .as_bool()
        .map(Some)
        .ok_or_else(|| format!("{path} must be boolean"))
}

fn parse_geo_pair(value: Option<&Value>, path: &str) -> Result<Option<[f64; 2]>, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let values = value
        .as_array()
        .filter(|values| values.len() == 2)
        .ok_or_else(|| format!("{path} must contain exactly two numbers"))?;
    let first = values[0]
        .as_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(|| format!("{path}[0] must be finite"))?;
    let second = values[1]
        .as_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(|| format!("{path}[1] must be finite"))?;
    Ok(Some([first, second]))
}

fn preflight_categorical_line_shape(
    category_count: usize,
    series_count: usize,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    if category_count > limits.max_categories {
        return Err(format!(
            "categorical line category count {category_count} exceeds max_categories limit {}",
            limits.max_categories
        ));
    }
    if series_count > limits.max_series {
        return Err(format!(
            "categorical line series count {series_count} exceeds max_series limit {}",
            limits.max_series
        ));
    }
    let product = category_count.saturating_mul(series_count);
    if product > limits.max_categorical_primitives {
        return Err(format!(
            "categorical line series × categories product {product} exceeds max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }
    if product > limits.max_total_data_points {
        return Err(format!(
            "categorical line series × categories product {product} exceeds max_total_data_points limit {}",
            limits.max_total_data_points
        ));
    }
    Ok(())
}

fn preflight_categorical_bar_shape(
    category_count: usize,
    series_count: usize,
    limits: &crate::guard::InputLimits,
) -> Result<usize, String> {
    if category_count > limits.max_categories {
        return Err(format!(
            "categorical bar category count {category_count} exceeds max_categories limit {}",
            limits.max_categories
        ));
    }
    if series_count > limits.max_series {
        return Err(format!(
            "categorical bar series count {series_count} exceeds max_series limit {}",
            limits.max_series
        ));
    }
    let product = category_count.saturating_mul(series_count);
    if product > limits.max_categorical_primitives {
        return Err(format!(
            "categorical bar series × categories product {product} exceeds max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }
    if product > limits.max_total_data_points {
        return Err(format!(
            "categorical bar series × categories product {product} exceeds max_total_data_points limit {}",
            limits.max_total_data_points
        ));
    }
    Ok(product)
}

fn preflight_categorical_bar_value(
    value: &Value,
    limits: &crate::guard::InputLimits,
) -> Result<usize, String> {
    let Some(object) = value.as_object() else {
        return Ok(0);
    };
    // A ranged bar draws one rectangle per record, so it has no dense category × series grid.
    if read_mark_name(object) != Some("bar") || is_ranged_bar_or_rect(object) {
        return Ok(0);
    }
    let Some(encoding) = object.get("encoding").and_then(Value::as_object) else {
        return Ok(0);
    };
    let Some(data) = object.get("data").and_then(Value::as_object) else {
        return Ok(0);
    };
    if data.contains_key("url") {
        return Ok(0);
    }
    let Some(values) = data.get("values").and_then(Value::as_array) else {
        return Ok(0);
    };
    // 横棒ではカテゴリが y・値が x。向きの判定は本体 (bar_is_horizontal) と同じ規則。
    let horizontal = bar_is_horizontal(
        object.get("mark"),
        encoding,
        values.iter().filter_map(Value::as_object),
    )
    .unwrap_or(false);
    let (category_channel, value_channel) = if horizontal { ("y", "x") } else { ("x", "y") };
    let Some(x_field) = channel_field(encoding, category_channel) else {
        return Ok(0);
    };
    let Some(y_field) = channel_field(encoding, value_channel) else {
        return Ok(0);
    };
    // Grouped bars split series by the offset field when no color channel is set.
    let color_field = channel_field(encoding, "color")
        .or_else(|| channel_field(encoding, if horizontal { "yOffset" } else { "xOffset" }));
    let mut categories = HashSet::new();
    let mut groups = HashSet::new();
    for value in values {
        let Some(record) = value.as_object() else {
            return Ok(0);
        };
        let Some(category) = record
            .get(&x_field)
            .filter(|value| matches!(value, Value::String(_) | Value::Number(_) | Value::Bool(_)))
        else {
            return Ok(0);
        };
        if !record.get(&y_field).is_some_and(Value::is_number) {
            return Ok(0);
        }
        categories.insert(category_value(category));
        if let Some(color_field) = color_field.as_deref() {
            let Some(group) = record.get(color_field).filter(|value| {
                matches!(value, Value::String(_) | Value::Number(_) | Value::Bool(_))
            }) else {
                return Ok(0);
            };
            groups.insert(category_value(group));
        }
    }
    let series_count = if color_field.is_some() {
        groups.len()
    } else {
        1
    };
    preflight_categorical_bar_shape(categories.len(), series_count, limits)
}

fn preflight_stacked_area_shape(
    category_count: usize,
    series_count: usize,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    if category_count > limits.max_categories {
        return Err(format!(
            "categorical stacked area category count {category_count} exceeds max_categories limit {}",
            limits.max_categories
        ));
    }
    if series_count > limits.max_series {
        return Err(format!(
            "categorical stacked area series count {series_count} exceeds max_series limit {}",
            limits.max_series
        ));
    }
    let product = category_count.saturating_mul(series_count);
    if product > limits.max_categorical_primitives {
        return Err(format!(
            "categorical stacked area series × categories product {product} exceeds max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }
    Ok(())
}

/// `mark` を [`ChartKind`] へ。文字列または `{"type": "<同左>"}` を受理する。
fn parse_mark(mark: Option<&Value>) -> Result<ChartKind, String> {
    let mark = mark.ok_or_else(|| "mark がありません".to_string())?;
    let name = match mark {
        Value::String(s) => s.as_str(),
        Value::Object(o) => o
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| "mark.type がありません".to_string())?,
        _ => return Err("mark は文字列または object でなければなりません".to_string()),
    };
    match name {
        "bar" => Ok(ChartKind::Bar {
            horizontal: false,
            placement_stacked: false,
            value_stacked: false,
            group_explicit_stacks: false,
            implicit_value_stacks: false,
        }),
        "trail" => Ok(ChartKind::Trail),
        "line" => Ok(ChartKind::Line {
            stacked: false,
            stacked_missing_values_are_gaps: false,
            layered_overlays: true,
            implicit_stacks: false,
        }),
        "area" => Ok(ChartKind::Line {
            stacked: false,
            stacked_missing_values_are_gaps: false,
            layered_overlays: true,
            implicit_stacks: false,
        }),
        "point" => Ok(ChartKind::Scatter),
        "circle" => Ok(ChartKind::Scatter),
        "square" => Ok(ChartKind::Square),
        "rect" => Ok(ChartKind::VegaRect {
            x_labels: Vec::new(),
            y_labels: Vec::new(),
            cells: Vec::new(),
        }),
        "geoshape" => Ok(ChartKind::GeoShape {
            data: Box::new(GeoShape {
                features: Vec::new(),
                projection: GeoProjection::default(),
                style: GeoShapeStyle::default(),
            }),
        }),
        "arc" => Ok(ChartKind::Pie {
            cutout: crate::ir::PieCutout::Percent(0.0),
            dataset_options: vec![],
            rotation_rad: 0.0,
            circumference_rad: std::f64::consts::TAU,
            vega: Some(VegaArcGeometry::default()),
        }),
        other => Err(format!("未対応の mark: {other}")),
    }
}

/// The first record of each bar, by series and category.
fn bar_rows(
    records: &[Map<String, Value>],
    (category_field, categories): (Option<&str>, &[String]),
    (series_field, series): (Option<&str>, &[Series]),
) -> Vec<Vec<usize>> {
    let columns: HashMap<&str, usize> = categories
        .iter()
        .enumerate()
        .map(|(index, name)| (name.as_str(), index))
        .collect();
    let lines: HashMap<&str, usize> = series
        .iter()
        .enumerate()
        .map(|(index, series)| (series.name.as_str(), index))
        .collect();
    let mut rows = vec![vec![usize::MAX; categories.len()]; series.len()];
    for (index, record) in records.iter().enumerate() {
        let column = columns.get(field_category(record, category_field).as_str());
        let line = lines.get(field_category(record, series_field).as_str());
        if let (Some(&column), Some(&line)) = (column, line) {
            let row = &mut rows[line][column];
            *row = index.min(*row);
        }
    }
    rows
}

/// `data.values` をレコード配列として取り出す。URL データや values 欠落は Err。
fn parse_data_values(data: Option<&Value>) -> Result<Vec<Map<String, Value>>, String> {
    let data = data
        .and_then(Value::as_object)
        .ok_or_else(|| "data がありません".to_string())?;
    if data.contains_key("url") {
        return Err("data.url(URL データ)は未対応です。data.values を使ってください".to_string());
    }
    let values = data
        .get("values")
        .and_then(Value::as_array)
        .ok_or_else(|| "data.values(インライン配列)がありません".to_string())?;
    let mut records = Vec::with_capacity(values.len());
    for v in values {
        let obj = v
            .as_object()
            .ok_or_else(|| "data.values の各要素は object でなければなりません".to_string())?;
        records.push(obj.clone());
    }
    Ok(records)
}

/// encoding チャネルの `field` 文字列を取り出す（なければ None）。
fn channel_field(encoding: &Map<String, Value>, channel: &str) -> Option<String> {
    encoding
        .get(channel)
        .and_then(Value::as_object)
        .and_then(|o| o.get("field"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn validate_trail_mark(top: &Map<String, Value>) -> Result<(), String> {
    let mark = top.get("mark").and_then(Value::as_object);
    match mark.and_then(|mark| mark.keys().find(|key| *key != "type")) {
        Some(key) => Err(format!("mark.{key} is not supported for trail charts")),
        None => Ok(()),
    }
}

fn validate_trail_options(
    top: &Map<String, Value>,
    encoding: &Map<String, Value>,
) -> Result<(), String> {
    validate_trail_mark(top)?;
    if encoding
        .get("y")
        .and_then(Value::as_object)
        .is_some_and(|channel| channel.contains_key("stack"))
    {
        return Err("encoding.y.stack is not supported for trail charts".to_string());
    }
    if let Some(size) = encoding.get("size").filter(|value| !value.is_null()) {
        let Some(channel) = size.as_object() else {
            return Err(format!(
                "encoding.size must be an object, got {}",
                json_value_type(size)
            ));
        };
        for key in channel.keys() {
            if key != "field" && key != "type" && !is_internal_key(key) {
                return Err(format!(
                    "encoding.size.{key} is not supported for trail charts"
                ));
            }
        }
    }
    Ok(())
}

fn validate_trail_size_type(encoding: &Map<String, Value>) -> Result<(), String> {
    let Some(channel) = encoding.get("size").and_then(Value::as_object) else {
        return Ok(());
    };
    match channel.get("type") {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(value)) if value == "quantitative" => Ok(()),
        Some(Value::String(_)) => Err("encoding.size.type must be \"quantitative\"".to_string()),
        Some(other) => Err(format!(
            "encoding.size.type must be a string, got {}",
            json_value_type(other)
        )),
    }
}

fn point_size_field(encoding: &Map<String, Value>) -> Result<Option<String>, String> {
    match encoding.get("size") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(channel)) => match channel.get("field") {
            Some(Value::String(field)) => Ok(Some(field.clone())),
            None => Err("encoding.size.field is required".to_string()),
            Some(other) => Err(format!(
                "encoding.size.field must be a string, got {}",
                json_value_type(other)
            )),
        },
        Some(other) => Err(format!(
            "encoding.size must be an object, got {}",
            json_value_type(other)
        )),
    }
}

/// A trail breaks where its size is missing.
fn validate_trail_size_values(records: &[Map<String, Value>], field: &str) -> Result<(), String> {
    if missing::is_unknown_field(records, field)
        || records.iter().any(|record| {
            record
                .get(field)
                .is_some_and(|value| !value.is_null() && !value.is_number())
        })
    {
        return Err(format!("size field {field} must contain numbers"));
    }
    Ok(())
}

fn channel_type<'a>(encoding: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    encoding
        .get(name)
        .and_then(Value::as_object)
        .and_then(|channel| channel.get("type"))
        .and_then(Value::as_str)
}

/// Vega-Lite の bar / area の値チャネルの `stack` の解釈結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StackMode {
    /// `"zero"` / `true` / 省略: 0 起点の積み上げ。
    Zero,
    /// `"normalize"`: 帯ごとに合計 1 へ正規化した積み上げ。
    Normalize,
    /// `"center"`: 帯の合計の中央を揃えた積み上げ。
    Center,
    /// `null` / `false`: 積み上げず同じ帯へ重ね描き。
    Overlay,
    /// `xOffset` / `yOffset`: 帯を offset 値ごとの小帯に分けて横並び。
    Grouped,
}

/// bar の offset チャネル (縦棒は `xOffset`、横棒は `yOffset`) の field を返す。
/// 反対側の offset は帯軸にならないため、strict では拒否し、非 strict では無視する。
fn bar_offset_field(
    encoding: &Map<String, Value>,
    horizontal: bool,
    strict: bool,
) -> Result<Option<String>, String> {
    let (offset_channel, other_channel) = if horizontal {
        ("yOffset", "xOffset")
    } else {
        ("xOffset", "yOffset")
    };
    // null は省略と同じ(color と同様)。
    if strict
        && encoding
            .get(other_channel)
            .is_some_and(|channel| !channel.is_null())
    {
        return Err(format!(
            "encoding.{other_channel} is not supported for {} bars; use encoding.{offset_channel}",
            if horizontal { "horizontal" } else { "vertical" }
        ));
    }
    match encoding
        .get(offset_channel)
        .filter(|channel| !channel.is_null())
    {
        None => Ok(None),
        Some(channel) => match channel.as_object().and_then(|c| c.get("field")) {
            Some(Value::String(field)) => Ok(Some(field.clone())),
            None if channel.get("datum").is_some() => Err(format!(
                "encoding.{offset_channel}.datum is supported only for text and booleans of type \"nominal\""
            )),
            _ => Err(format!("encoding.{offset_channel}.field must be a string")),
        },
    }
}

fn value_stack(encoding: &Map<String, Value>, channel: &str) -> Result<StackMode, String> {
    let stack = encoding
        .get(channel)
        .and_then(Value::as_object)
        .and_then(|value| value.get("stack"));
    match stack {
        None => Ok(StackMode::Zero),
        Some(Value::Null | Value::Bool(false)) => Ok(StackMode::Overlay),
        Some(Value::Bool(true)) => Ok(StackMode::Zero),
        Some(Value::String(s)) if s == "zero" => Ok(StackMode::Zero),
        Some(Value::String(s)) if s == "normalize" => Ok(StackMode::Normalize),
        Some(Value::String(s)) if s == "center" => Ok(StackMode::Center),
        Some(Value::String(s)) => Err(format!(
            "encoding.{channel}.stack must be \"zero\", \"normalize\", \"center\", a boolean, or null, got {s:?}"
        )),
        Some(other) => Err(format!(
            "encoding.{channel}.stack must be a string, boolean, or null, got {}",
            json_value_type(other)
        )),
    }
}

/// bar の向きを決める。`mark.orient` があればそれに従い、無ければ Vega-Lite と
/// 同じく「x が連続・y が離散」のときだけ横棒にする。type 省略時は実データから
/// 判定する (全値が数値なら連続、全値が文字列なら離散)。
pub(crate) fn bar_is_horizontal<'a>(
    mark: Option<&Value>,
    encoding: &Map<String, Value>,
    records: impl Iterator<Item = &'a Map<String, Value>> + Clone,
) -> Result<bool, String> {
    if let Some(orient) = mark
        .and_then(Value::as_object)
        .and_then(|mark| mark.get("orient"))
    {
        return match orient.as_str() {
            Some("horizontal") => Ok(true),
            Some("vertical") => Ok(false),
            _ => Err(format!(
                "mark.orient must be \"horizontal\" or \"vertical\", got {}",
                bounded_error_fragment(&orient.to_string())
            )),
        };
    }
    // type 省略時: null 以外の値が 1 件以上あり、その全値が `predicate` を満たすか。
    let all_values = |channel: &str, predicate: fn(&Value) -> bool| {
        channel_field(encoding, channel).is_some_and(|field| {
            let mut values = records
                .clone()
                .filter_map(|record| record.get(&field))
                .filter(|value| !value.is_null());
            values.next().is_some_and(predicate) && values.all(predicate)
        })
    };
    let continuous = |channel: &str| match channel_type(encoding, channel) {
        Some(kind) => kind == "quantitative",
        // Vega-Lite's default type of an aggregate, which the records do not hold yet.
        None if aggregates_to_numbers(encoding, channel) => true,
        None => all_values(channel, Value::is_number),
    };
    let discrete = |channel: &str| match channel_type(encoding, channel) {
        Some(kind) => matches!(kind, "nominal" | "ordinal"),
        None => all_values(channel, Value::is_string),
    };
    Ok(continuous("x") && discrete("y"))
}

/// Whether `channel` aggregates to numbers, and does not pick a record (`argmax`).
fn aggregates_to_numbers(encoding: &Map<String, Value>, channel: &str) -> bool {
    let aggregate = encoding
        .get(channel)
        .and_then(|channel| channel.get("aggregate"));
    aggregate.is_some_and(Value::is_string)
}

/// Vega's stack transform for `"normalize"` and `"center"`: the values pile up by their
/// magnitudes, which `"normalize"` divides by the sum of their stack. Records of one category
/// share a stack, also with the other series unless `grouped` puts those side by side.
/// Missing values (NaN) stay missing. `whole_total` is the largest total of a view of which
/// this chart draws a part.
fn restack_values(
    series: &mut [Series],
    mode: StackMode,
    grouped: bool,
    whole_total: Option<f64>,
) -> Result<Option<crate::ir::VegaStack>, String> {
    if !matches!(mode, StackMode::Normalize | StackMode::Center) {
        return Ok(None);
    }
    let mut stacks: HashMap<(usize, usize), Stack> = HashMap::new();
    let key = |index: usize, series: &Series, value: usize| {
        (if grouped { index } else { 0 }, series.category_of(value))
    };
    for (index, one) in series.iter().enumerate() {
        for (place, value) in one.values.iter().enumerate() {
            // The records of one bar are summed already.
            if value.is_infinite() {
                return Err(STACK_OVERFLOW.into());
            }
            let stack = stacks.entry(key(index, one, place)).or_default();
            stack.add(*value);
        }
    }
    for (index, one) in series.iter_mut().enumerate() {
        for place in 0..one.values.len() {
            let stack = stacks[&key(index, one, place)];
            let value = one.values[place].abs();
            one.values[place] = if mode == StackMode::Normalize {
                stack.share(value)
            } else {
                value
            };
        }
    }
    Ok(Some(if mode == StackMode::Normalize {
        crate::ir::VegaStack::Shares
    } else {
        let total = largest_total(stacks.values(), whole_total)?;
        crate::ir::VegaStack::Center { total }
    }))
}

const STACK_OVERFLOW: &str = "the values are too large to stack";

/// The largest total of centered stacks, `whole_total` being the one of the whole view.
fn largest_total<'a>(
    stacks: impl Iterator<Item = &'a Stack>,
    whole_total: Option<f64>,
) -> Result<f64, String> {
    let total = stacks
        .map(|stack| stack.total())
        .fold(whole_total.unwrap_or(0.0), f64::max);
    if total.is_finite() {
        Ok(total)
    } else {
        Err(STACK_OVERFLOW.into())
    }
}

/// The magnitudes of one stack. Their sum is kept in units of the largest so far, so that
/// values whose plain sum would overflow (two 1e308) still have shares.
#[derive(Clone, Copy, Debug, Default)]
struct Stack {
    largest: f64,
    scaled_sum: f64,
}

impl Stack {
    fn add(&mut self, value: f64) {
        let value = value.abs();
        if !value.is_finite() || value == 0.0 {
            return;
        }
        if value > self.largest {
            self.scaled_sum *= self.largest / value;
            self.largest = value;
        }
        self.scaled_sum += value / self.largest;
    }

    fn total(self) -> f64 {
        self.largest * self.scaled_sum
    }

    fn share(self, value: f64) -> f64 {
        if self.largest > 0.0 {
            value / self.largest / self.scaled_sum
        } else {
            value
        }
    }
}

/// The largest total of the centered stacks of a view, from its drawn records.
pub(super) fn centered_total(top: &Map<String, Value>) -> Option<f64> {
    let encoding = top.get("encoding")?.as_object()?;
    if !["x", "y"].iter().any(|channel| {
        let stack = encoding.get(*channel).and_then(|c| c.get("stack"));
        stack.is_some_and(|stack| stack == "center")
    }) {
        return None;
    }
    let records = &parse_data_values(top.get("data")).ok()?;
    let ranged = is_ranged_bar_or_rect(top);
    let measure = if ranged {
        rule::ranged_stacked_channel(top, records).ok()??
    } else {
        let mark = read_mark_name(top)?;
        let horizontal =
            mark == "bar" && bar_is_horizontal(top.get("mark"), encoding, records.iter()).ok()?;
        stacked_measure(encoding, mark, horizontal)?
    };
    if value_stack(encoding, measure).ok()? != StackMode::Center {
        return None;
    }
    let placed_by = if measure == "x" {
        ["y", "y2", "yOffset"]
    } else {
        ["x", "x2", "xOffset"]
    };
    let fields = placed_by.map(|channel| {
        // The far end of a range takes its type from the near one.
        let temporal = channel_type(encoding, channel.trim_end_matches('2')) == Some("temporal");
        channel_field(encoding, channel).map(|field| (field, temporal))
    });
    let measure = channel_field(encoding, measure)?;
    let mut stacks: HashMap<Vec<String>, Stack> = HashMap::new();
    for record in records {
        let place = fields.iter().flatten().map(|(field, temporal)| {
            let date = record
                .get(field)
                .filter(|_| *temporal)
                .and_then(|value| vega_millis(field, value).ok());
            date.map_or_else(
                || field_category(record, Some(field)),
                |date| date.to_string(),
            )
        });
        let stack = stacks.entry(place.collect()).or_default();
        stack.add(record.get(&measure).and_then(Value::as_f64).unwrap_or(0.0));
    }
    stacks.values().map(|stack| stack.total()).reduce(f64::max)
}

/// Whether Vega-Lite draws a view and orders its scales from one table, which it then keeps
/// outside of the parts of a facet: it has no line or points above it, and no discrete scale
/// is sorted by anything but its ascending values.
pub(super) fn is_drawn_from_one_table(mark: Option<&Value>, encoding: &Map<String, Value>) -> bool {
    let has_overlay = ["line", "point"].iter().any(|key| {
        let overlay = mark.and_then(|mark| mark.get(key));
        overlay.is_some_and(|overlay| !matches!(overlay, Value::Null | Value::Bool(false)))
    });
    let is_sorted = ["x", "y", "xOffset", "yOffset", "color"]
        .iter()
        .any(|name| {
            let Some(channel) = encoding.get(*name) else {
                return false;
            };
            let kind = channel.get("type").and_then(Value::as_str);
            let sort = channel.get("sort");
            !matches!(kind, Some("temporal" | "quantitative"))
                && sort.is_some_and(|sort| !sort.is_null() && sort != "ascending")
        });
    !has_overlay && !is_sorted
}

/// Whether Vega-Lite stacks the areas of a view.
pub(super) fn stacks_areas(encoding: &Map<String, Value>) -> bool {
    let given =
        |definition: &Value, key: &str| definition.get(key).is_some_and(|value| !value.is_null());
    // Aggregates have one record for each x, unless something else divides them.
    let is_aggregated = encoding.values().any(|channel| given(channel, "aggregate"));
    let divides = |name: &str| {
        encoding
            .get(name)
            .is_some_and(|channel| given(channel, "field") && !given(channel, "aggregate"))
    };
    let is_divided = ["color", "fill", "stroke", "detail", "opacity"]
        .into_iter()
        .any(divides);
    !y_stack_disabled(encoding) && (is_divided || !is_aggregated)
}

fn y_stack_disabled(encoding: &Map<String, Value>) -> bool {
    encoding
        .get("y")
        .and_then(Value::as_object)
        .and_then(|y| y.get("stack"))
        .is_some_and(|stack| matches!(stack, Value::Null | Value::Bool(false)))
}

/// encoding チャネルの `title`、または field 名を返す。
fn channel_title(
    encoding: &Map<String, Value>,
    name: &str,
    fallback_field: &str,
) -> Result<String, String> {
    let title = encoding
        .get(name)
        .and_then(Value::as_object)
        .and_then(|channel| channel.get("title"));
    match title {
        None | Some(Value::Null) => Ok(fallback_field.replace('\n', " ")),
        Some(value) => axis_titles::title_text(value).ok_or_else(|| {
            format!(
                "encoding.{name}.title must be a string, got {}",
                json_value_type(value)
            )
        }),
    }
}

/// 必須チャネルの field 指定を取り出す。未指定なら Err。
fn require_field<'a>(field: &'a Option<String>, channel: &str) -> Result<&'a str, String> {
    field
        .as_deref()
        .ok_or_else(|| format!("encoding.{channel}.field is required"))
}

/// 参照フィールドが全レコードに存在し、かつカテゴリ値(文字列/数値/真偽)であることを
/// 検証する。null/object/array は field_category が "" に丸めて別カテゴリを空へ統合する
/// 誤りを生むため、欠落・非カテゴリ型は明示エラーにする。
fn validate_category(records: &[Map<String, Value>], field: &str) -> Result<(), String> {
    for r in records {
        match r.get(field) {
            Some(Value::String(_) | Value::Number(_) | Value::Bool(_)) => {}
            Some(_) => {
                return Err(format!(
                    "フィールド {field} はカテゴリ値(文字列/数値/真偽)である必要があります"
                ));
            }
            None => return Err(format!("フィールド {field} が見つかりません(typo?)")),
        }
    }
    Ok(())
}

/// 参照フィールドが全レコードに存在し、かつ数値であることを検証する。
/// 欠落・非数値は 0.0 へ黙って丸めず明示エラーにする。
fn validate_numeric(records: &[Map<String, Value>], field: &str) -> Result<(), String> {
    for r in records {
        match r.get(field) {
            Some(Value::Number(_)) => {}
            Some(_) => return Err(format!("フィールド {field} は数値である必要があります")),
            None => return Err(format!("フィールド {field} が見つかりません(typo?)")),
        }
    }
    Ok(())
}

/// Like [`validate_numeric`], but `null` and records without the field pass as missing
/// values. A field that no record has is still reported as a likely typo.
fn validate_measure(records: &[Map<String, Value>], field: &str) -> Result<(), String> {
    if missing::is_unknown_field(records, field) {
        return Err(format!("フィールド {field} が見つかりません(typo?)"));
    }
    if records.iter().any(|record| {
        record
            .get(field)
            .is_some_and(|value| !value.is_null() && !value.is_number())
    }) {
        return Err(format!("フィールド {field} は数値である必要があります"));
    }
    Ok(())
}

/// レコードの指定フィールドを f64 として読む。数値でない/欠落は 0.0。
fn field_f64(record: &Map<String, Value>, field: Option<&str>) -> f64 {
    field
        .and_then(|f| record.get(f))
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
}

/// レコードの指定フィールドをカテゴリ文字列として読む。
/// 文字列はそのまま、数値はその文字列表現、null は "null"、欠落は "undefined"
/// (Vega と同じ)。それ以外、または field の指定なしは ""。
fn field_category(record: &Map<String, Value>, field: Option<&str>) -> String {
    let Some(field) = field else {
        return String::new();
    };
    match record.get(field) {
        Some(value) => category_value(value),
        None => missing::UNDEFINED_LABEL.to_owned(),
    }
}

/// Whether the channel of a value holds numbers. Vega-Lite stacks nothing else.
fn measures_numbers(encoding: &Map<String, Value>, channel: &str) -> bool {
    encoding.get(channel).is_none_or(|channel| {
        !(sort::is_date(channel)
            || sort::is_binned(channel)
            || matches!(
                channel.get("type").and_then(Value::as_str),
                Some("nominal" | "ordinal")
            ))
    })
}

/// The measure channel a sort sums (Vega-Lite's stacked default), if any: a bar or an area
/// stacks by default, with or without a color field, and bars that an offset field groups
/// side by side still count as stacks. `stack: null` / `false` on the bar's value channel,
/// or `y.stack: null` or a `y2` on an area, turns stacking off, and so does an aggregate
/// without a field to stack by: each group is then a single row.
pub(super) fn stacked_measure(
    encoding: &Map<String, Value>,
    mark: &str,
    horizontal: bool,
) -> Option<&'static str> {
    // Mirrors the unit parser, which reads only the value channel's `stack`.
    let value_channel = if horizontal { "x" } else { "y" };
    let stacked = match mark {
        "bar" | "area" if !measures_numbers(encoding, value_channel) => false,
        "bar" => value_stack(encoding, value_channel).is_ok_and(|mode| mode != StackMode::Overlay),
        "area" => channel_field(encoding, "y2").is_none() && !y_stack_disabled(encoding),
        "arc" => return arc::stacked_channel(encoding),
        _ => false,
    };
    (stacked && !draws_one_row_per_group(encoding, value_channel)).then_some(value_channel)
}

/// Whether an encoding aggregates its records and has no field to stack by.
pub(super) fn draws_one_row_per_group(encoding: &Map<String, Value>, measure: &str) -> bool {
    encoding.values().any(is_aggregate) && stack_by_fields(encoding, measure).next().is_none()
}

/// Whether a channel definition (or one of a list) has an `aggregate`.
fn is_aggregate(binding: &Value) -> bool {
    match binding {
        Value::Array(bindings) => bindings.iter().any(is_aggregate),
        binding => binding
            .get("aggregate")
            .is_some_and(|aggregate| !aggregate.is_null()),
    }
}

/// The fields that split the stacks of the `measure` channel: those of the channels that
/// are not positions, other than the fields the stacks are placed by.
fn stack_by_fields<'a>(
    encoding: &'a Map<String, Value>,
    measure: &str,
) -> impl Iterator<Item = &'a str> {
    stack_by(encoding, measure).filter_map(|binding| binding.get("field")?.as_str())
}

/// The columns that the stacks of the `measure` channel are placed by.
fn stack_places<'a>(
    encoding: &'a Map<String, Value>,
    measure: &str,
) -> [Option<sort::Column<'a>>; 2] {
    let column_of = |channel: &str| {
        let channel = encoding.get(channel)?;
        // The result of an aggregate is another field.
        sort::Column::of(channel).filter(|_| !is_aggregate(channel))
    };
    let placed_by = match measure {
        "x" => ["y", "yOffset"],
        "theta" => ["radius", ""],
        "radius" => ["theta", ""],
        _ => ["x", "xOffset"],
    };
    // The stacked field itself places no stack.
    let measured = column_of(measure);
    placed_by.map(|channel| column_of(channel).filter(|column| Some(column) != measured.as_ref()))
}

/// The definitions whose fields split the stacks, see [`stack_by_fields`].
fn stack_by<'a>(
    encoding: &'a Map<String, Value>,
    measure: &str,
) -> impl Iterator<Item = &'a Value> {
    let placed_by = stack_places(encoding, measure);
    // In the order of Vega-Lite, which sorts the stack by them.
    const CHANNELS: [&str; 18] = [
        "color",
        "fill",
        "stroke",
        "time",
        "opacity",
        "fillOpacity",
        "strokeOpacity",
        "strokeWidth",
        "strokeDash",
        "size",
        "angle",
        "shape",
        "order",
        "text",
        "detail",
        "key",
        "href",
        "url",
    ];
    CHANNELS
        .iter()
        .filter_map(|channel| encoding.get(*channel))
        .flat_map(|binding| match binding {
            Value::Array(bindings) => bindings.as_slice(),
            binding => std::slice::from_ref(binding),
        })
        .filter(|binding| !is_aggregate(binding))
        .filter(move |binding| {
            sort::Column::of(binding).is_some_and(|column| !placed_by.contains(&Some(column)))
        })
}

/// Reorder a composition leaf's raw category domain (`raw_label` gives each value's
/// label there) into the leaf's `encoding.<channel>.sort` order, so a composition
/// wrapper does not change the category order or the category-to-color mapping. Returns
/// that order.
pub(super) fn sort_composition_categories<R: Borrow<Map<String, Value>>>(
    unit: &Map<String, Value>,
    stacked: Option<&str>,
    records: &[R],
    channel: &str,
    values: &mut [String],
    raw_label: impl Fn(&Value) -> Option<String>,
    limits: &crate::guard::InputLimits,
) -> Result<Vec<String>, String> {
    let empty = Map::new();
    let encoding = unit
        .get("encoding")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let Some(field) = channel_field(encoding, channel) else {
        return Ok(Vec::new());
    };
    let orders = sort::CategoryOrders::from_encoding(encoding, stacked)?;
    // A boxplot reads its colors from its summary tables whatever the sort.
    let summarized = orders.ranks_by_measure(channel) || read_mark_name(unit) == Some("boxplot");
    let derived = (channel == "color" && summarized)
        .then(|| composite_color_domain(unit, limits))
        .flatten();
    let order =
        derived.unwrap_or_else(|| orders.channel_categories(channel, records, Some(&field)));
    let rank: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(index, label)| (label.as_str(), index))
        .collect();
    let mut raw_rank: HashMap<String, usize> = HashMap::new();
    for value in records
        .iter()
        .filter_map(|record| record.borrow().get(&field))
    {
        if let Some(raw) = raw_label(value)
            && let Some(index) = rank.get(category_value(value).as_str())
        {
            raw_rank.entry(raw).or_insert(*index);
        }
    }
    values.sort_by_key(|value| raw_rank.get(value).copied().unwrap_or(usize::MAX));
    Ok(order)
}

/// The color domain of an error mark or boxplot, whose value sorts rank by the summaries
/// it draws instead of by its records. `None` for other marks, and for a unit that does
/// not parse: the leaf parser then reports the error.
fn composite_color_domain(
    unit: &Map<String, Value>,
    limits: &crate::guard::InputLimits,
) -> Option<Vec<String>> {
    if !summarizes_records(unit) {
        return None;
    }
    let mut unit = unit.clone();
    match read_mark_name(&unit)? {
        "errorbar" | "errorband" => {
            let endpoints = error_mark::EndpointOrder::Ordered;
            let spec = error_mark::parse_error_mark_spec(&mut unit, limits, endpoints).ok()?;
            Some(spec.series.into_iter().map(|series| series.name).collect())
        }
        "boxplot" => {
            let spec = super::vegalite_boxplot::parse_boxplot_spec(&mut unit, limits).ok()?;
            match spec.kind {
                ChartKind::VegaBoxPlot(data) => Some(data.color_categories),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether the mark is an error mark or a boxplot, which draw summaries of their records.
fn summarizes_records(unit: &Map<String, Value>) -> bool {
    matches!(
        read_mark_name(unit),
        Some("errorbar" | "errorband" | "boxplot")
    )
}

/// What an error mark or boxplot draws in place of its records.
pub(super) struct CompositeSummary {
    pub(super) rows: Vec<Map<String, Value>>,
    /// The channel of the summarized measure.
    pub(super) measure: &'static str,
    /// The visible layers of a boxplot.
    pub(super) layers: Option<sort::BoxplotLayers>,
}

/// The rows that the `channel` scale of an error mark or boxplot ranks: summaries, not its
/// records. `None` for other marks, and for a unit that does not parse. `data` is that of
/// `unit`, which may only have a placeholder.
pub(super) fn composite_summary(
    unit: &Map<String, Value>,
    data: Option<&Value>,
    channel: &str,
    limits: &crate::guard::InputLimits,
) -> Option<CompositeSummary> {
    // The other marks may have a large table, which is not to be copied for nothing.
    if !summarizes_records(unit) {
        return None;
    }
    // Mark styles are taken out before a composed leaf is parsed.
    let mut unit = without_records(unit);
    if let Some(data) = data {
        unit.insert("data".into(), data.clone());
    }
    let mut value = Value::Object(unit);
    mark::take_mark_style(&mut value).ok()?;
    let unit = value.as_object()?;
    match read_mark_name(unit)? {
        "errorbar" | "errorband" => error_mark::summary_rows(unit, limits),
        "boxplot" => super::vegalite_boxplot::summary_rows(unit, channel, limits),
        _ => None,
    }
}

pub(super) fn category_value(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        Value::Number(value) => number_category(value),
        Value::Bool(value) => value.to_string(),
        Value::Null => missing::NULL_LABEL.to_owned(),
        _ => String::new(),
    }
}

/// 整数値の浮動小数点カテゴリを、同じ値の整数と同じ表記（小数点なし）にする。
/// `1` と `1.0`、`9007199254740992` と `9007199254740992.0` は同じカテゴリになる。
/// JSON の整数はそのまま（2^53 を超えても丸めない）。
pub(super) fn number_category(value: &serde_json::Number) -> String {
    match value.as_f64() {
        Some(number) if value.is_f64() && number.fract() == 0.0 && number.abs() < 1e21 => {
            if number.abs() < 9_007_199_254_740_992.0 {
                // i64 の表記の方がずっと速い。-0.0 も "0"。
                (number as i64).to_string()
            } else {
                // 整数値の f64 は `{:.0}` で正確な十進表記になる。
                format!("{number:.0}")
            }
        }
        _ => value.to_string(),
    }
}

/// 指定フィールドの distinct 値を first-seen 順で返す（決定的）。
///
/// first-seen 順を保ちつつ HashSet で dedup。従来の `out.iter().any(...)` は
/// O(records × distinct) で 100k+ records / distinct labels で quadratic 化し、
/// 100k 件級の parse が billions of string compare を走る CPU DoS になっていた。
fn distinct_categories<R: Borrow<Map<String, Value>>>(
    records: &[R],
    field: Option<&str>,
) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for r in records {
        let v = field_category(r.borrow(), field);
        if seen.insert(v.clone()) {
            out.push(v);
        }
    }
    out
}

/// パレットから i 番目の色を巡回で取り出す。
fn palette_pick(palette: &[Color], i: usize) -> Color {
    palette[i % palette.len()]
}

/// The position of each label in `categories`; the first one of a repeated label.
fn category_indexes(categories: &[String]) -> HashMap<&str, usize> {
    let mut indexes = HashMap::with_capacity(categories.len());
    for (index, category) in categories.iter().enumerate() {
        indexes.entry(category.as_str()).or_insert(index);
    }
    indexes
}

fn category_palette_index(
    category: &str,
    local_index: usize,
    shared_domain: Option<&[String]>,
) -> usize {
    shared_domain
        .and_then(|domain| domain.iter().position(|value| value == category))
        .unwrap_or(local_index)
}

/// The channel that encodes the category axis: `y` for horizontal bars (whose `x_field`
/// already holds the swapped categorical field), `x` otherwise.
fn category_channel(kind: &ChartKind) -> &'static str {
    match kind {
        ChartKind::Bar {
            horizontal: true, ..
        } => "y",
        _ => "x",
    }
}

/// The records whose categories the marks cover, out of the drawn ones and those of all parts
/// of a facet.
fn category_rows<'a>(
    kind: &ChartKind,
    records: &'a [Map<String, Value>],
    whole_rows: Option<&'a [Map<String, Value>]>,
) -> &'a [Map<String, Value>] {
    match kind {
        ChartKind::Line { .. } => whole_rows.unwrap_or(records),
        _ => records,
    }
}

/// Categorical series, and the domain of the summed sizes of a trail.
type CategoricalData = (Vec<Series>, Option<(f64, f64)>);

/// bar/line（カテゴリ系）の系列を組む。
/// color.field があれば色値ごとに 1 系列、なければ単一系列。
/// bar の `series.values[k]` は x==categories[k] かつ color が一致するレコードの y 合計。
/// 該当レコードが無ければ NaN(棒なし)。
/// line/area/trail は集約せず、レコードごとに 1 頂点とする(`vegalite_path.rs`)。
#[allow(clippy::too_many_arguments)]
fn build_categorical(
    orders: &sort::CategoryOrders,
    kind: &ChartKind,
    records: &[Map<String, Value>],
    x_field: &Option<String>,
    y_field: &Option<String>,
    color_field: &Option<String>,
    trail_size_field: Option<&str>,
    theme: &Theme,
    limits: &crate::guard::InputLimits,
    color_palette_domain: Option<&[String]>,
    size_domain_override: Option<(f64, f64)>,
    path_plan: &path::PathPlan,
    whole_rows: Option<&[Map<String, Value>]>,
    stack_mode: Option<StackMode>,
) -> Result<CategoricalData, String> {
    let stacks_magnitudes = matches!(stack_mode, Some(StackMode::Normalize | StackMode::Center));
    let categories = orders.channel_categories(
        category_channel(kind),
        category_rows(kind, records, whole_rows),
        x_field.as_deref(),
    );
    let is_trail = matches!(kind, ChartKind::Trail);
    let series_type = match kind {
        ChartKind::Line { .. } | ChartKind::Trail => SeriesType::Line,
        _ => SeriesType::Bar,
    };
    let stroke_width = match series_type {
        SeriesType::Line => 3.0,
        SeriesType::Bar | SeriesType::Scatter | SeriesType::Bubble => 1.0,
    };

    let group_names: Vec<String> = match color_field {
        Some(_) => {
            let rows = match kind {
                ChartKind::Bar { .. } => whole_rows.unwrap_or(records),
                _ => records,
            };
            orders.channel_categories("color", rows, color_field.as_deref())
        }
        None => vec![y_field.clone().unwrap_or_default()],
    };
    if matches!(kind, ChartKind::Bar { .. }) {
        preflight_categorical_bar_shape(categories.len(), group_names.len(), limits)?;
    }
    if is_trail {
        preflight_trail_shape(categories.len(), group_names.len(), limits)?;
    }
    if whole_rows.is_some() && matches!(kind, ChartKind::Line { .. }) {
        // The areas of one part have a value for each x of all parts.
        preflight_stacked_area_shape(categories.len(), group_names.len(), limits)?;
    }
    // Bars add up the records of one category and color. Paths keep a vertex per record.
    let is_bar = !matches!(kind, ChartKind::Line { .. } | ChartKind::Trail);
    let mut categorical_sums = HashMap::<(usize, usize), f64>::new();
    let mut paths = vec![Vec::<path::PathRow>::new(); if is_bar { 0 } else { group_names.len() }];
    let category_indexes = categories
        .iter()
        .enumerate()
        .map(|(index, category)| (category.as_str(), index))
        .collect::<HashMap<_, _>>();
    let group_indexes = group_names
        .iter()
        .enumerate()
        .map(|(index, group)| (group.as_str(), index))
        .collect::<HashMap<_, _>>();
    for (index, record) in records.iter().enumerate() {
        let category = field_category(record, x_field.as_deref());
        let Some(&category_index) = category_indexes.get(category.as_str()) else {
            return Err("categorical category index is inconsistent with input data".to_string());
        };
        let series_index = if color_field.is_some() {
            let group = field_category(record, color_field.as_deref());
            let Some(&series_index) = group_indexes.get(group.as_str()) else {
                return Err(
                    "categorical color group index is inconsistent with input data".to_string(),
                );
            };
            series_index
        } else {
            0
        };
        if !is_bar {
            let (group, rank) = path_plan.place(index);
            paths[series_index].push(path::PathRow {
                category: category_index,
                group,
                rank,
                value: measure_value(record, y_field.as_deref()).unwrap_or(f64::NAN),
                size: measure_value(record, trail_size_field).unwrap_or(f64::NAN),
            });
            continue;
        }
        let sum = categorical_sums
            .entry((series_index, category_index))
            .or_insert(f64::NAN);
        if let Some(value) = measure_value(record, y_field.as_deref()) {
            let magnitude = if stacks_magnitudes {
                value.abs()
            } else {
                value
            };
            add_value(sum, magnitude);
        }
    }

    let mut series = Vec::with_capacity(group_names.len());
    let mut size_values = Vec::new();
    // Vega-Lite imputes a zero where a stacked area has no record.
    let fill_absent = match kind {
        ChartKind::Line { stacked, .. } => *stacked || whole_rows.is_some(),
        _ => false,
    };

    for (series_index, group) in group_names.iter().enumerate() {
        let vertices = if is_bar {
            path::PathVertices {
                values: (0..categories.len())
                    .map(|category_index| {
                        categorical_sums
                            .get(&(series_index, category_index))
                            .copied()
                            .unwrap_or(f64::NAN)
                    })
                    .collect(),
                ..Default::default()
            }
        } else {
            path::path_vertices(
                std::mem::take(&mut paths[series_index]),
                categories.len(),
                fill_absent,
                path_plan,
            )
        };
        let color = palette_pick(
            &theme.palette,
            category_palette_index(group, series_index, color_palette_domain),
        );
        series.push(Series {
            legend_stroke: None,
            name: group.clone(),
            values: vertices.values,
            points: vec![],
            fill: vec![color],
            stroke: vec![color],
            stroke_width,
            area: false,
            area_fill: None,
            interpolation: LineInterpolation::Linear,
            span_gaps: false,
            step_mode: None,
            line_style: None,
            series_type,
            stack: None,
            bar_geometry: None,
            point_radius: None,
            point_fill: None,
            trail_widths: None,
            violin_samples: vec![],
            box_points: vec![],
            tree: vec![],
            links: vec![],
            value_axis: 0,
            index_scale: 0,
            color_index_offset: 0,
            past_label_values: Vec::new(),
            flex_spans: None,
            arc_border_widths: None,
            data_label: None,
            bar_starts: None,
            financial: None,
        });
        if let Some(series) = series.last_mut() {
            crate::layout::common::set_absent_categories(series, vertices.absent);
            path::set_row_categories(
                series,
                vertices.row_categories,
                vertices.ordered,
                vertices.groups,
            );
        }
        size_values.push(vertices.sizes);
    }

    let mut trail_size_domain = None;
    if is_trail {
        if trail_size_field.is_some() {
            let mut min = f64::INFINITY;
            let mut max = f64::NEG_INFINITY;
            for values in &size_values {
                for &value in values {
                    min = min.min(value);
                    max = max.max(value);
                }
            }
            let (min, max) = size_domain_override.unwrap_or((min, max));
            trail_size_domain = Some((min, max));
            for (series, values) in series.iter_mut().zip(size_values) {
                series.trail_widths = Some(Box::new(
                    values
                        .into_iter()
                        .map(|value| trail_width(value, min, max))
                        .collect(),
                ));
            }
        } else {
            for series in &mut series {
                series.trail_widths = Some(Box::new(vec![TRAIL_WIDTH_PX; series.values.len()]));
            }
        }
    }

    Ok((series, trail_size_domain))
}

/// A record's value of `field`, or `None` where it is missing.
fn measure_value(record: &Map<String, Value>, field: Option<&str>) -> Option<f64> {
    record.get(field?)?.as_f64()
}

/// Add to a sum that is NaN until its first value.
fn add_value(sum: &mut f64, value: f64) {
    *sum = if sum.is_nan() { value } else { *sum + value };
}

fn preflight_trail_shape(
    category_count: usize,
    series_count: usize,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    if category_count > limits.max_categories {
        return Err(format!(
            "trail category count {category_count} exceeds max_categories limit {} (pre-allocation)",
            limits.max_categories
        ));
    }
    if series_count > limits.max_series {
        return Err(format!(
            "trail series count {series_count} exceeds max_series limit {} (pre-allocation)",
            limits.max_series
        ));
    }
    let product = category_count.saturating_mul(series_count);
    if product > limits.max_categorical_primitives {
        return Err(format!(
            "trail dense product {product} exceeds max_categorical_primitives limit {} (pre-allocation)",
            limits.max_categorical_primitives
        ));
    }
    if product > limits.max_total_data_points {
        return Err(format!(
            "trail dense product {product} exceeds max_total_data_points limit {} (pre-allocation)",
            limits.max_total_data_points
        ));
    }
    Ok(())
}

const TRAIL_WIDTH_MIN_PX: f64 = 1.0;
const TRAIL_WIDTH_MAX_PX: f64 = 4.0;
/// The width of a trail without a size.
const TRAIL_WIDTH_PX: f64 = 2.0;

/// Map an aggregated quantitative size to the shared trail-width scale.
fn trail_width(value: f64, domain_min: f64, domain_max: f64) -> f64 {
    if value.is_nan() {
        return value;
    }
    let (domain_min, domain_max) = size_domain_with_zero((domain_min, domain_max));
    if domain_min == domain_max {
        return (TRAIL_WIDTH_MIN_PX + TRAIL_WIDTH_MAX_PX) / 2.0;
    }
    let scale = domain_min.abs().max(domain_max.abs()).max(1.0);
    let fraction = ((value / scale - domain_min / scale)
        / (domain_max / scale - domain_min / scale))
        .clamp(0.0, 1.0);
    TRAIL_WIDTH_MIN_PX + fraction * (TRAIL_WIDTH_MAX_PX - TRAIL_WIDTH_MIN_PX)
}

#[derive(Debug)]
struct TemporalLineData {
    domain: Vec<(i64, String)>,
    series: Vec<Series>,
    trail_size_domain: Option<(f64, f64)>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum TemporalGroupKey {
    Number(u64),
    String(String),
    Bool(bool),
}

/// The x key of a record, its path and place there, its y and its trail size.
type KeyedRow = (i64, (usize, usize), f64, f64);

struct TemporalGroup {
    key: TemporalGroupKey,
    name: String,
}

pub(super) fn canonical_number_bits(value: f64) -> u64 {
    if value == 0.0 {
        0.0f64.to_bits()
    } else {
        value.to_bits()
    }
}

pub(super) fn canonical_number_name(bits: u64) -> String {
    ryu_js::Buffer::new()
        .format(f64::from_bits(bits))
        .to_string()
}

/// temporal line を単一 record pass で正規化する。
///
/// timestamp/y/group は各 record につき一度だけ読み、集約はせずに record ごとの頂点を
/// group 別に持つ。出力 series は record 数の並べ替えと `O(groups * domain)` で構築する。
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
fn build_temporal_line(
    records: &[Map<String, Value>],
    x_field: &Option<String>,
    y_field: &Option<String>,
    color_field: &Option<String>,
    theme: &Theme,
    point: bool,
    interpolation: LineInterpolation,
    trail_size_field: Option<&str>,
    is_trail: bool,
    limits: &crate::guard::InputLimits,
) -> Result<TemporalLineData, String> {
    build_temporal_line_with_overrides(
        path::PathScale::Temporal,
        records,
        x_field,
        y_field,
        color_field,
        theme,
        point,
        interpolation,
        trail_size_field,
        is_trail,
        false,
        None,
        None,
        limits,
        &sort::CategoryOrders::default(),
        None,
        None,
        &path::PathPlan::default(),
    )
}

#[allow(clippy::too_many_arguments)]
fn build_temporal_line_with_overrides(
    scale: path::PathScale,
    records: &[Map<String, Value>],
    x_field: &Option<String>,
    y_field: &Option<String>,
    color_field: &Option<String>,
    theme: &Theme,
    point: bool,
    interpolation: LineInterpolation,
    trail_size_field: Option<&str>,
    is_trail: bool,
    fill_absent: bool,
    whole_rows: Option<&[Map<String, Value>]>,
    x_bins: Option<&point_scale::BinFields>,
    limits: &crate::guard::InputLimits,
    orders: &sort::CategoryOrders,
    color_palette_domain: Option<&[String]>,
    size_domain_override: Option<(f64, f64)>,
    path_plan: &path::PathPlan,
) -> Result<TemporalLineData, String> {
    let x_field = require_field(x_field, "x")?;
    let y_field = require_field(y_field, "y")?;
    if missing::is_unknown_field(records, y_field) {
        return Err(format!(
            "field {} is missing; expected a numeric value",
            bounded_error_fragment(y_field)
        ));
    }
    if records.len() > limits.max_total_data_points {
        return Err(format!(
            "temporal line record count {} exceeds max_total_data_points limit {} (pre-aggregation)",
            records.len(),
            limits.max_total_data_points
        ));
    }

    let mut domain = BTreeMap::<i64, String>::new();
    let mut group_names = if color_field.is_some() {
        Vec::new()
    } else {
        vec![String::new()]
    };
    // The label `color.sort` knows each group by.
    let mut group_labels = Vec::new();
    let mut group_indexes = HashMap::<TemporalGroupKey, usize>::new();
    // The records of each group in data order.
    let mut paths: Vec<Vec<KeyedRow>> = vec![Vec::new(); group_names.len()];
    preflight_temporal_shape(0, group_names.len(), limits)?;

    for row in whole_rows.into_iter().flatten() {
        // The rows of the whole view have the bins, but not yet their middles.
        let middle = x_bins.map(|bins| bins.middle(row).map_or(Value::Null, Value::from));
        let Some(timestamp) = middle
            .as_ref()
            .or_else(|| row.get(x_field))
            .filter(|value| !value.is_null())
        else {
            continue;
        };
        domain
            .entry(scale.key(x_field, timestamp)?)
            .or_insert_with(|| category_value(timestamp));
        preflight_temporal_shape(domain.len(), group_names.len(), limits)?;
    }
    for (index, record) in records.iter().enumerate() {
        let timestamp = record.get(x_field).ok_or_else(|| {
            format!(
                "field {} is missing; expected {}",
                bounded_error_fragment(x_field),
                scale.expected_value()
            )
        })?;
        let millis = scale.key(x_field, timestamp)?;
        if !domain.contains_key(&millis) {
            let next_domain_len = domain.len().saturating_add(1);
            preflight_temporal_shape(next_domain_len, group_names.len(), limits)?;
            let label = category_value(timestamp);
            if label.len() > limits.max_label_bytes {
                return Err(format!(
                    "temporal x label length {} bytes exceeds limit {}",
                    label.len(),
                    limits.max_label_bytes
                ));
            }
            domain.insert(millis, label);
        }

        let value = match record.get(y_field).filter(|value| !value.is_null()) {
            // serde_json's arbitrary_precision feature (possibly enabled by an embedding crate)
            // can yield a Number without a finite f64 form, so report an error instead of
            // panicking (FCHART-21).
            Some(Value::Number(number)) => number
                .as_f64()
                .filter(|value| value.is_finite())
                .map(Some)
                .ok_or_else(|| format!("field {y_field} must be a finite number"))?,
            Some(other) => {
                return Err(format!(
                    "field {} must be numeric, got {}",
                    bounded_error_fragment(y_field),
                    json_value_type(other)
                ));
            }
            None => None,
        };

        let group_index = if let Some(color_field) = color_field.as_deref() {
            let group_value = record.get(color_field);
            let TemporalGroup {
                key: group_key,
                name: group,
            } = temporal_group(group_value, color_field, limits.max_label_bytes)?;
            if let Some(&index) = group_indexes.get(&group_key) {
                index
            } else {
                let index = group_names.len();
                let next_group_len = index.saturating_add(1);
                preflight_temporal_shape(domain.len(), next_group_len, limits)?;
                group_names.push(group);
                paths.push(Vec::new());
                group_labels.push(field_category(record, Some(color_field)));
                group_indexes.insert(group_key, index);
                index
            }
        } else {
            0
        };
        paths[group_index].push((
            millis,
            path_plan.place(index),
            value.unwrap_or(f64::NAN),
            measure_value(record, trail_size_field).unwrap_or(f64::NAN),
        ));
    }

    let domain = domain.into_iter().collect::<Vec<_>>();
    let mut ordered_groups = group_names
        .into_iter()
        .enumerate()
        .map(|(index, name)| (name, index))
        .collect::<Vec<_>>();
    if color_field.is_some() {
        let order = orders.channel_categories("color", records, color_field.as_deref());
        let rank: HashMap<&str, usize> = order
            .iter()
            .enumerate()
            .map(|(index, label)| (label.as_str(), index))
            .collect();
        ordered_groups.sort_by_key(|(_, index)| rank.get(group_labels[*index].as_str()).copied());
    }
    let mut series = Vec::with_capacity(ordered_groups.len());
    let mut trail_size_values = Vec::with_capacity(ordered_groups.len());
    for (palette_index, (name, group_index)) in ordered_groups.into_iter().enumerate() {
        let rows = std::mem::take(&mut paths[group_index])
            .into_iter()
            .map(|(millis, (group, rank), value, size)| path::PathRow {
                category: domain.partition_point(|(instant, _)| *instant < millis),
                group,
                rank,
                value,
                size,
            })
            .collect();
        let vertices = path::path_vertices(rows, domain.len(), fill_absent, path_plan);
        let color = palette_pick(
            &theme.palette,
            category_palette_index(&name, palette_index, color_palette_domain),
        );
        series.push(Series {
            legend_stroke: None,
            name,
            values: vertices.values,
            points: vec![],
            fill: vec![color],
            stroke: vec![color],
            stroke_width: 2.0,
            area: false,
            area_fill: None,
            interpolation,
            span_gaps: false,
            step_mode: None,
            line_style: None,
            stack: None,
            bar_geometry: None,
            series_type: SeriesType::Line,
            point_radius: Some(if point { 3.0 } else { 0.0 }),
            point_fill: None,
            trail_widths: None,
            violin_samples: vec![],
            box_points: vec![],
            tree: vec![],
            links: vec![],
            value_axis: 0,
            index_scale: 0,
            color_index_offset: 0,
            past_label_values: Vec::new(),
            flex_spans: None,
            arc_border_widths: None,
            data_label: None,
            bar_starts: None,
            financial: None,
        });
        if let Some(series) = series.last_mut() {
            crate::layout::common::set_absent_categories(series, vertices.absent);
            path::set_row_categories(
                series,
                vertices.row_categories,
                vertices.ordered,
                vertices.groups,
            );
        }
        trail_size_values.push(vertices.sizes);
    }
    let mut trail_size_domain = None;
    if is_trail {
        if trail_size_field.is_some() {
            let min = trail_size_values
                .iter()
                .flatten()
                .copied()
                .fold(f64::INFINITY, f64::min);
            let max = trail_size_values
                .iter()
                .flatten()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max);
            let (min, max) = size_domain_override.unwrap_or((min, max));
            trail_size_domain = Some((min, max));
            for (series, sizes) in series.iter_mut().zip(trail_size_values) {
                series.trail_widths = Some(Box::new(
                    sizes
                        .into_iter()
                        .map(|size| trail_width(size, min, max))
                        .collect(),
                ));
            }
        } else {
            for series in &mut series {
                series.trail_widths = Some(Box::new(vec![TRAIL_WIDTH_PX; series.values.len()]));
            }
        }
    }
    Ok(TemporalLineData {
        domain,
        series,
        trail_size_domain,
    })
}

fn validate_temporal_group_name(name: &str, max_label_bytes: usize) -> Result<(), String> {
    if name.len() > max_label_bytes {
        return Err(format!(
            "temporal legend label length {} bytes exceeds limit {}",
            name.len(),
            max_label_bytes
        ));
    }
    Ok(())
}

fn temporal_group(
    value: Option<&Value>,
    field: &str,
    max_label_bytes: usize,
) -> Result<TemporalGroup, String> {
    match value {
        Some(Value::String(value)) => {
            validate_temporal_group_name(value, max_label_bytes)?;
            Ok(TemporalGroup {
                key: TemporalGroupKey::String(value.clone()),
                name: value.clone(),
            })
        }
        Some(Value::Number(value)) => {
            // JSON の数値 group は JavaScript と同じ有限 f64 へ正規化する。key/name
            // を同じ値から作るため、2 と 2.0 や丸め同値の整数は同一系列になる。
            let number = value
                .as_f64()
                .expect("JSON number must convert to f64 for temporal group ordering");
            let bits = canonical_number_bits(number);
            let name = canonical_number_name(bits);
            validate_temporal_group_name(&name, max_label_bytes)?;
            Ok(TemporalGroup {
                key: TemporalGroupKey::Number(bits),
                name,
            })
        }
        Some(Value::Bool(value)) => {
            let name = value.to_string();
            validate_temporal_group_name(&name, max_label_bytes)?;
            Ok(TemporalGroup {
                key: TemporalGroupKey::Bool(*value),
                name,
            })
        }
        Some(other) => Err(format!(
            "field {} must be a string, number, or boolean group, got {}",
            bounded_error_fragment(field),
            json_value_type(other)
        )),
        None => Err(format!(
            "field {} is missing; expected a group value",
            bounded_error_fragment(field)
        )),
    }
}

fn preflight_temporal_shape(
    domain_len: usize,
    group_len: usize,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    if domain_len > limits.max_categories {
        return Err(format!(
            "temporal category count {domain_len} exceeds max_categories limit {} (pre-allocation)",
            limits.max_categories
        ));
    }
    if group_len > limits.max_series {
        return Err(format!(
            "temporal series count {group_len} exceeds max_series limit {} (pre-allocation)",
            limits.max_series
        ));
    }
    let product = domain_len.saturating_mul(group_len);
    if product > limits.max_categorical_primitives {
        return Err(format!(
            "temporal dense product {product} exceeds max_categorical_primitives limit {} (pre-allocation)",
            limits.max_categorical_primitives
        ));
    }
    if product > limits.max_total_data_points {
        return Err(format!(
            "temporal dense product {product} exceeds max_total_data_points limit {} (pre-allocation)",
            limits.max_total_data_points
        ));
    }
    Ok(())
}

/// Radius of Vega-Lite's default point: a circle symbol of size 30 is drawn with radius
/// `sqrt(30) / 2`.
const VEGA_POINT_RADIUS: f64 = 2.738_612_787_525_830_6;

/// Vega-Lite line and area overlays. A line draws no points unless `mark.point` is set,
/// and an area draws neither its outline nor points unless `mark.line` / `mark.point` is.
fn apply_line_overlays(
    top: &Map<String, Value>,
    series: &mut [Series],
    is_area: bool,
    categorical: bool,
) -> Result<(), String> {
    let point = line_point_enabled(top)?;
    let line = !is_area || area_line_enabled(top)?;
    for s in series {
        s.point_radius = Some(if point { VEGA_POINT_RADIUS } else { 0.0 });
        if categorical {
            // Vega-Lite's default line strokeWidth.
            s.stroke_width = 2.0;
        }
        if !line {
            crate::layout::common::line_style(s).show_line = false;
        }
    }
    Ok(())
}

fn area_line_enabled(top: &Map<String, Value>) -> Result<bool, String> {
    match top
        .get("mark")
        .and_then(Value::as_object)
        .and_then(|mark| mark.get("line"))
        .filter(|value| !value.is_null())
    {
        Some(Value::Bool(value)) => Ok(*value),
        Some(other) => Err(format!(
            "mark.line must be a boolean, got {}",
            json_value_type(other)
        )),
        None => Ok(false),
    }
}

fn line_point_enabled(top: &Map<String, Value>) -> Result<bool, String> {
    match top
        .get("mark")
        .and_then(Value::as_object)
        .and_then(|mark| mark.get("point"))
        .filter(|value| !value.is_null())
    {
        Some(Value::Bool(value)) => Ok(*value),
        Some(other) => Err(format!(
            "mark.point must be a boolean, got {}",
            json_value_type(other)
        )),
        None => Ok(false),
    }
}

fn line_interpolation(top: &Map<String, Value>) -> Result<LineInterpolation, String> {
    match top
        .get("mark")
        .and_then(Value::as_object)
        .and_then(|mark| mark.get("interpolate"))
        .filter(|value| !value.is_null())
    {
        Some(Value::String(value)) if value == "monotone" => Ok(LineInterpolation::Monotone),
        Some(Value::String(value)) if value == "linear" => Ok(LineInterpolation::Linear),
        Some(Value::String(_)) => {
            Err("mark.interpolate must be \"linear\" or \"monotone\"".to_string())
        }
        Some(other) => Err(format!(
            "mark.interpolate must be a string, got {}",
            json_value_type(other)
        )),
        None => Ok(LineInterpolation::Linear),
    }
}

fn validate_temporal_color_channel(encoding: &Map<String, Value>) -> Result<(), String> {
    let Some(value) = encoding.get("color").filter(|value| !value.is_null()) else {
        return Ok(());
    };
    let color = value
        .as_object()
        .ok_or_else(|| "encoding.color must be an object".to_string())?;
    match color.get("field") {
        Some(Value::String(_)) => Ok(()),
        Some(other) => Err(format!(
            "encoding.color.field must be a string, got {}",
            json_value_type(other)
        )),
        None => Err("encoding.color.field is required".to_string()),
    }
}

fn temporal_config(top: &Map<String, Value>) -> Result<Option<&Map<String, Value>>, String> {
    match top.get("config") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(config)) => Ok(Some(config)),
        Some(_) => Err("config must be an object".to_string()),
    }
}

/// The grid of the axes of marks over time. `config.axis` is applied later.
fn temporal_axis_grid(theme_text_color: Color) -> AxisGrid {
    AxisGrid {
        display: true,
        color: None,
        line_width: 1.0,
        draw_ticks: true,
        tick_marks_hidden: false,
        tick_color: Some(theme_text_color),
        tick_width: None,
        tick_length: 4.0,
        offset: false,
    }
}

/// point（scatter）の系列を組む。
/// color.field があれば色値ごとに 1 系列、なければ全点を単一系列に。
#[allow(clippy::too_many_arguments)]
fn build_scatter(
    orders: &sort::CategoryOrders,
    records: &[Map<String, Value>],
    x_field: &Option<String>,
    y_field: &Option<String>,
    color_field: &Option<String>,
    theme: &Theme,
    color_palette_domain: Option<&[String]>,
    limits: &crate::guard::InputLimits,
) -> Result<Vec<Series>, String> {
    let group_names: Vec<String> = match color_field {
        Some(_) => orders.channel_categories("color", records, color_field.as_deref()),
        None => vec![String::new()],
    };

    if group_names.len() > limits.max_series {
        return Err(format!(
            "point series count {} exceeds max_series limit {}",
            group_names.len(),
            limits.max_series
        ));
    }

    // One pass over the records: scanning them again for every group is O(groups × records).
    let group_indexes = category_indexes(&group_names);
    let mut group_points: Vec<Vec<Point>> = vec![Vec::new(); group_names.len()];
    for r in records {
        let index = match color_field {
            Some(_) => {
                let group = field_category(r, color_field.as_deref());
                let Some(&index) = group_indexes.get(group.as_str()) else {
                    continue;
                };
                index
            }
            None => 0,
        };
        group_points[index].push(Point {
            x: field_f64(r, x_field.as_deref()),
            y: field_f64(r, y_field.as_deref()),
            // vegalite_channels.rs sets the sizes.
            r: None,
        });
    }

    Ok(group_names
        .iter()
        .zip(group_points)
        .enumerate()
        .map(|(si, (group, points))| {
            let color = palette_pick(
                &theme.palette,
                category_palette_index(group, si, color_palette_domain),
            );
            Series {
                legend_stroke: None,
                name: group.clone(),
                values: vec![],
                points,
                fill: vec![color],
                stroke: vec![color],
                stroke_width: 1.0,
                area: false,
                area_fill: None,
                interpolation: LineInterpolation::Linear,
                span_gaps: false,
                step_mode: None,
                line_style: None,
                stack: None,
                bar_geometry: None,
                series_type: SeriesType::Bar,
                point_radius: Some(VEGA_POINT_RADIUS),
                point_fill: None,
                trail_widths: None,
                violin_samples: vec![],
                box_points: vec![],
                tree: vec![],
                links: vec![],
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
        })
        .collect())
}

/// The smallest and the largest of `values`.
fn extent_of(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    values
        .map(|value| (value, value))
        .reduce(|(min, max), (value, _)| (min.min(value), max.max(value)))
}

/// The domain of Vega-Lite's default quantitative size scale, which includes zero.
fn size_domain_with_zero((min, max): (f64, f64)) -> (f64, f64) {
    (min.min(0.0), max.max(0.0))
}

/// arc（pie）の単一系列を組む。カテゴリは color.field 優先（なければ x.field）。
/// 各スライス値 = theta.field の合計（なければ y.field）。色はスライス別パレット。
#[allow(clippy::too_many_arguments)]
fn build_pie(
    orders: &sort::CategoryOrders,
    records: &[Map<String, Value>],
    x_field: &Option<String>,
    y_field: &Option<String>,
    color_field: &Option<String>,
    theta_field: &Option<String>,
    theme: &Theme,
    color_palette_domain: Option<&[String]>,
) -> Vec<Series> {
    let cat_field = color_field.as_deref().or(x_field.as_deref());
    let cat_channel = if color_field.is_some() { "color" } else { "x" };
    let categories = orders.channel_categories(cat_channel, records, cat_field);
    // スライス値のフィールドは theta 優先、なければ y。
    let value_field = theta_field.as_deref().or(y_field.as_deref());

    // One pass over the records: scanning them again for every slice is O(slices × records).
    let indexes = category_indexes(&categories);
    // `-0.0` is where `Iterator::sum` starts, so a slice of only `-0.0` stays `-0.0`.
    let mut values = vec![-0.0_f64; categories.len()];
    for r in records {
        if let Some(&index) = indexes.get(field_category(r, cat_field).as_str()) {
            values[index] += field_f64(r, value_field);
        }
    }
    let palette_indexes = color_palette_domain.map(category_indexes);

    let n = categories.len();
    let colors: Vec<Color> = categories
        .iter()
        .enumerate()
        .take(n)
        .map(|(index, category)| {
            palette_pick(
                &theme.palette,
                palette_indexes
                    .as_ref()
                    .and_then(|indexes| indexes.get(category.as_str()).copied())
                    .unwrap_or(index),
            )
        })
        .collect();

    vec![Series {
        legend_stroke: None,
        name: String::new(),
        values,
        points: vec![],
        fill: colors.clone(),
        stroke: colors,
        stroke_width: 1.0,
        area: false,
        area_fill: None,
        interpolation: LineInterpolation::Linear,
        span_gaps: false,
        step_mode: None,
        line_style: None,
        stack: None,
        bar_geometry: None,
        series_type: SeriesType::Bar,
        point_radius: None,
        point_fill: None,
        trail_widths: None,
        violin_samples: vec![],
        box_points: vec![],
        tree: vec![],
        links: vec![],
        value_axis: 0,
        index_scale: 0,
        color_index_offset: 0,
        past_label_values: Vec::new(),
        flex_spans: None,
        arc_border_widths: None,
        data_label: None,
        bar_starts: None,
        financial: None,
    }]
}

/// strict 用: 既知キーのホワイトリストに照らし、最初の未知キーをパス付き Err で返す。
/// 防御的に走査し、ノードが欠落/想定外の形なら Ok を返す（後段の通常パースに委ねる）。
#[cfg(test)]
fn check_unknown_keys(json: &str) -> Result<(), String> {
    let value: Value = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(_) => return Ok(()), // 不正 JSON は後段パースに委ねる
    };
    check_unknown_value(&value)
}

pub(super) fn check_unknown_value(value: &Value) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(()); // object でなければ後段パースに委ねる
    };
    if read_mark_name(top) == Some("geoshape") {
        return check_geoshape_keys(top);
    }
    if matches!(read_mark_name(top), Some("errorbar" | "errorband")) {
        return error_mark::check_unknown_keys(top);
    }
    // Ranged bar / rect use the rule parser, which always checks its keys.
    if is_ranged_bar_or_rect(top) {
        return Ok(());
    }
    if let Some(errorband) = ranged_area_as_errorband(top)? {
        return check_unknown_value(&errorband);
    }

    let top_allowed: &[&str] = match read_mark_name(top) {
        Some("trail")
            if top
                .get("encoding")
                .and_then(Value::as_object)
                .and_then(path::PathScale::of)
                .is_some() =>
        {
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
            ]
        }
        Some("line") => &[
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
        // temporal area (VlTemporalAreaSpec) has background/config; categorical area
        // (VlCategoricalAreaSpec) does not, so only widen the allowlist when x is temporal.
        Some("area")
            if top
                .get("encoding")
                .and_then(Value::as_object)
                .and_then(path::PathScale::of)
                .is_some() =>
        {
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
            ]
        }
        _ => &[
            "mark", "data", "encoding", "$schema", "width", "height", "title",
        ],
    };
    check_object(top, top_allowed, "")?;

    // Mark definitions the typed schema (Mark*Object) limits; style properties were taken
    // out by vegalite_mark.rs before this check.
    if let Some(mark) = top.get("mark").and_then(Value::as_object) {
        let allowed: Option<&[&str]> = match read_mark_name(top) {
            Some("bar") => Some(&["type", "orient"]),
            Some("point" | "circle" | "arc" | "rect") => Some(&["type"]),
            _ => None,
        };
        if let Some(allowed) = allowed {
            check_object(mark, allowed, "mark")?;
        }
    }

    if matches!(read_mark_name(top), Some("trail"))
        && let Some(mark) = top.get("mark").and_then(Value::as_object)
    {
        check_line_object(mark, &["type"], "mark")?;
        check_line_string(mark, "type", "mark.type")?;
    }

    // Keep the strict parser aligned with VlSquareSpec's mark-definition schema.
    if matches!(read_mark_name(top), Some("square"))
        && let Some(mark) = top.get("mark").and_then(Value::as_object)
    {
        check_line_object(mark, &["type"], "mark")?;
        check_line_string(mark, "type", "mark.type")?;
    }

    if let Some(encoding) = top.get("encoding").and_then(Value::as_object) {
        if matches!(read_mark_name(top), Some("line")) {
            check_line_keys(top, encoding)?;
            return Ok(());
        }

        // mark 別 encoding allow-list を選ぶ。mark 名が読めない/未対応なら
        // 現状挙動(全キー拒否せずスルー)を保つ = 後段パースに委ねる。
        let allowed: &[&str] = match read_mark_name(top) {
            Some("bar") => &["x", "y", "color", "xOffset", "yOffset"],
            Some("line" | "circle" | "point" | "square" | "area") => &["x", "y", "color"],
            Some("trail") => &["x", "y", "color", "size", "order", "detail"],
            Some("arc") => &["theta", "color", "x", "y"],
            Some("rect") => &["x", "y", "color"],
            _ => return Ok(()),
        };
        check_object(encoding, allowed, "encoding")?;
        // temporal area(x.type: "temporal")は typed schema(VlTemporalXChannel /
        // VlTemporalAreaYChannel / VlTemporalColorChannel)が x/y.title と
        // color.{title,scale} を受理する。categorical area の型
        // (VlCategoricalXChannel 等、line と共有)にはこれらのフィールドが無いため、
        // build_categorical もこれらを読まない=黙って捨てる。ここを temporal 判定な
        // しに一律で緩めると categorical 側で「typed schema は拒否・strict は受理して
        // 黙殺」という逆向きの食い違いを生むため、temporal のときだけ広げる
        // (line の check_line_keys が同じ理由で temporal/categorical を分けている
        // のと同じ考え方だが、ここでは channel allow-list の拡張だけに留める)。
        // Quantitative x positions are the same: continuous.
        let continuous = path::PathScale::of(encoding).is_some();
        let temporal_area = matches!(read_mark_name(top), Some("area")) && continuous;
        let temporal_trail = matches!(read_mark_name(top), Some("trail")) && continuous;
        for channel in allowed {
            if let Some(ch) = encoding.get(*channel).and_then(Value::as_object) {
                // `vegalite_aggregate.rs` has taken the `aggregate` of every channel that
                // may have one.
                // area の y チャネルに限り、stack(積み上げ制御)を受理する。
                let channel_allowed: &[&str] = if *channel == "order" {
                    // `vegalite_path.rs` checks it.
                    continue;
                } else if matches!(read_mark_name(top), Some("trail")) && *channel == "size" {
                    &["field", "type"]
                } else if matches!(read_mark_name(top), Some("bar"))
                    && matches!(*channel, "x" | "y")
                {
                    &["field", "type", "stack"]
                } else if matches!(read_mark_name(top), Some("area")) && *channel == "y" {
                    if temporal_area {
                        &["field", "type", "stack", "title"]
                    } else {
                        &["field", "type", "stack"]
                    }
                } else if (temporal_area || temporal_trail)
                    && matches!(*channel, "x" | "y" | "color")
                {
                    &["field", "type", "title"]
                } else {
                    &["field", "type"]
                };
                // encoding.<channel>.sort は離散スケールの並び順(vegalite_sort.rs)。
                // The temporal x of an area / trail is continuous, so only its color sorts,
                // and the names on the y of a trail.
                let mut channel_allowed = channel_allowed.to_vec();
                let is_discrete = !(temporal_area || temporal_trail)
                    || *channel == "color"
                    || *channel == "y" && free_path::is_free(encoding);
                if is_discrete
                    && matches!(
                        *channel,
                        "x" | "y" | "color" | "xOffset" | "yOffset" | "theta"
                    )
                {
                    channel_allowed.push("sort");
                }
                // Points stand at the starts of bins without an end (vegalite_scale.rs).
                if matches!(*channel, "x" | "y")
                    && matches!(read_mark_name(top), Some("point" | "circle" | "square"))
                    && ch.get("bin").is_some_and(|bin| bin == "binned")
                {
                    channel_allowed.push("bin");
                }
                if matches!(*channel, "x" | "y") && turns_stacks_off(ch) {
                    channel_allowed.push("stack");
                }
                check_object(ch, &channel_allowed, &format!("encoding.{channel}"))?;
            }
        }

        // rect 固有の strict チェック:
        // - x/y encoding の type は nominal/ordinal のみ受理(quantitative は binned
        //   ヒートマップ想定で MVP 外、temporal / typo は sequence として意味的に
        //   不定なので strict では明示 Err にする)。
        // - color type は quantitative/nominal/ordinal のみ受理(他 explicit hint は
        //   infer に落ちてユーザー意図と乖離するのを防ぐ)。
        if matches!(read_mark_name(top), Some("rect")) {
            for axis in ["x", "y"] {
                if let Some(ch) = encoding.get(axis).and_then(Value::as_object) {
                    match ch.get("type") {
                        None => {}
                        Some(Value::String(t)) if t == "nominal" || t == "ordinal" => {}
                        Some(Value::String(t)) => {
                            return Err(format!(
                                "rect の encoding.{axis}.type: \"{t}\" は未対応です(nominal / ordinal のみ)"
                            ));
                        }
                        Some(other) => {
                            return Err(format!(
                                "rect の encoding.{axis}.type は文字列 \"nominal\" または \"ordinal\" のみ受理: {other}"
                            ));
                        }
                    }
                }
            }
            if let Some(color) = encoding.get("color").and_then(Value::as_object) {
                // color type は quantitative / nominal / ordinal のみ受理。
                // 他 explicit hint (temporal / typo 等) は infer で silently 落ちて
                // ユーザー意図と乖離するので strict では Err にする。
                match color.get("type") {
                    None => {}
                    Some(Value::String(t))
                        if t == "quantitative" || t == "nominal" || t == "ordinal" => {}
                    Some(Value::String(t)) => {
                        return Err(format!(
                            "rect の encoding.color.type: \"{t}\" は未対応です(quantitative / nominal / ordinal のみ)"
                        ));
                    }
                    Some(other) => {
                        return Err(format!(
                            "rect の encoding.color.type は文字列 \"quantitative\" / \"nominal\" / \"ordinal\" のみ受理: {other}"
                        ));
                    }
                }
            }
        }

        // area 固有の strict チェック:
        // - mark object の内部キーは type/interpolate/point/line のみ(MarkAreaObject の
        //   deny_unknown_fields と揃える)。
        //
        // temporal-only の line オプションを categorical area が黙って受け入れない
        // ようにする。encoding の title/scale は上のチャネル別 allow-list で既に拒否
        // される。mark.interpolate は temporal/categorical 共通の型なので、categorical
        // area の builder が Linear 固定であることに合わせてここで明示的に拒否する。
        if matches!(read_mark_name(top), Some("area"))
            && let Some(mark) = top.get("mark").and_then(Value::as_object)
        {
            check_line_object(mark, &["type", "interpolate", "point", "line"], "mark")?;
            check_line_optional_bool(mark, "point", "mark.point")?;
            check_line_optional_bool(mark, "line", "mark.line")?;
            if !temporal_area && mark.contains_key("interpolate") {
                return Err(
                    "mark.interpolate is only supported for temporal area charts".to_string(),
                );
            }
        }
    }

    Ok(())
}

fn check_geoshape_keys(top: &Map<String, Value>) -> Result<(), String> {
    check_object(
        top,
        &[
            "mark",
            "data",
            "encoding",
            "projection",
            "$schema",
            "width",
            "height",
            "title",
            "background",
        ],
        "",
    )?;
    if let Some(mark) = top.get("mark").and_then(Value::as_object) {
        check_object(
            mark,
            &[
                "type",
                "fill",
                "color",
                "stroke",
                "strokeWidth",
                "filled",
                "clip",
            ],
            "mark",
        )?;
    }
    if let Some(data) = top.get("data").and_then(Value::as_object) {
        check_object(data, &["values", "url", "format"], "data")?;
        if let Some(format) = data.get("format").and_then(Value::as_object) {
            check_object(format, &["type", "feature", "property"], "data.format")?;
        }
    }
    if let Some(encoding) = top.get("encoding").and_then(Value::as_object) {
        check_object(encoding, &["shape", "color"], "encoding")?;
        if let Some(shape) = encoding.get("shape").and_then(Value::as_object) {
            check_object(shape, &["field", "type"], "encoding.shape")?;
        }
        if let Some(color) = encoding.get("color").and_then(Value::as_object) {
            check_object(
                color,
                &["field", "type", "value", "title"],
                "encoding.color",
            )?;
        }
    }
    if let Some(projection) = top.get("projection").and_then(Value::as_object) {
        check_object(
            projection,
            &[
                "type",
                "center",
                "rotate",
                "clipAngle",
                "clipExtent",
                "parallels",
                "pointRadius",
                "precision",
                "scale",
                "translate",
                "reflectX",
                "reflectY",
            ],
            "projection",
        )?;
    }
    Ok(())
}

/// line の追加サブセットを strict に検査する。既存 mark の緩い互換性を変えないため、
/// line 専用のキーと値だけをここで型検査する。
fn check_line_keys(top: &Map<String, Value>, encoding: &Map<String, Value>) -> Result<(), String> {
    let is_free = free_path::is_free(encoding);
    let types = LineTypes { free_y: is_free };
    validate_line_channel_types(encoding, types)?;
    let temporal_line = path::PathScale::of(encoding).is_some();
    let line_shape_known = encoding.get("x").and_then(Value::as_object).is_some();

    if line_shape_known && !temporal_line {
        if top.contains_key("background") {
            return Err("background is only supported for temporal line charts".to_string());
        }
        if top.contains_key("config") {
            return Err("config is only supported for temporal line charts".to_string());
        }
        if top
            .get("mark")
            .and_then(Value::as_object)
            .is_some_and(|mark| mark.contains_key("interpolate"))
        {
            return Err("mark.interpolate is only supported for temporal line charts".to_string());
        }
        for channel_name in ["x", "y"] {
            if encoding
                .get(channel_name)
                .and_then(Value::as_object)
                .is_some_and(|channel| channel.contains_key("title"))
            {
                return Err(format!(
                    "encoding.{channel_name}.title is only supported for temporal line charts"
                ));
            }
        }
        if let Some(color) = encoding.get("color").and_then(Value::as_object) {
            for option in ["title", "scale"] {
                if color.contains_key(option) {
                    return Err(format!(
                        "encoding.color.{option} is only supported for temporal line charts"
                    ));
                }
            }
        }
    }

    if let Some(mark) = top.get("mark").and_then(Value::as_object) {
        // `vegalite_ignored.rs` and `vegalite_free_path.rs` read `orient`.
        check_line_object(mark, &["type", "point", "interpolate", "orient"], "mark")?;
        check_line_string(mark, "type", "mark.type")?;
        check_line_optional_bool(mark, "point", "mark.point")?;
        free_path::mark_orient(top)?;
        if let Some(interpolate) = mark.get("interpolate").filter(|value| !value.is_null()) {
            match interpolate {
                Value::String(value) if value == "linear" || value == "monotone" => {}
                Value::String(_) => {
                    return Err("mark.interpolate must be \"linear\" or \"monotone\"".to_string());
                }
                other => {
                    return Err(format!(
                        "mark.interpolate must be a string, got {}",
                        json_value_type(other)
                    ));
                }
            }
        }
    }

    check_line_object(
        encoding,
        &["x", "y", "color", "order", "detail"],
        "encoding",
    )?;
    for channel in ["x", "y"] {
        if let Some(value) = encoding.get(channel) {
            let channel_object = value
                .as_object()
                .ok_or_else(|| format!("encoding.{channel} must be an object"))?;
            // sort は categorical line の離散軸だけ(temporal x は時刻順)。
            let allowed: &[&str] = if temporal_line && !is_free {
                &["field", "type", "title"]
            } else {
                &["field", "type", "title", "sort"]
            };
            let mut allowed = allowed.to_vec();
            if turns_stacks_off(channel_object) {
                allowed.push("stack");
            }
            check_line_object(channel_object, &allowed, &format!("encoding.{channel}"))?;
            check_line_string(
                channel_object,
                "field",
                &format!("encoding.{channel}.field"),
            )?;
            let type_path = format!("encoding.{channel}.type");
            check_line_optional_string(channel_object, "type", &type_path)?;
            check_line_optional_string(
                channel_object,
                "title",
                &format!("encoding.{channel}.title"),
            )?;
        }
    }
    if let Some(value) = encoding.get("color").filter(|value| !value.is_null()) {
        let color = value
            .as_object()
            .ok_or_else(|| "encoding.color must be an object".to_string())?;
        check_line_object(
            color,
            &["field", "type", "title", "scale", "sort"],
            "encoding.color",
        )?;
        check_line_string(color, "field", "encoding.color.field")?;
        if !color.contains_key("field") {
            return Err("encoding.color.field is required".to_string());
        }
        check_line_optional_string(color, "type", "encoding.color.type")?;
        check_line_optional_string(color, "title", "encoding.color.title")?;
    }

    check_line_optional_string(top, "background", "background")?;
    if let Some(config) = top.get("config").filter(|value| !value.is_null()) {
        let config = config
            .as_object()
            .ok_or_else(|| "config must be an object".to_string())?;
        check_line_object(config, &["view"], "config")?;
        if let Some(view) = config.get("view").filter(|value| !value.is_null()) {
            let view = view
                .as_object()
                .ok_or_else(|| "config.view must be an object".to_string())?;
            check_line_object(view, &[], "config.view")?;
        }
    }

    Ok(())
}

/// What the channels of a line may hold besides the usual types, if the parser of
/// `vegalite_free_path.rs` reads them.
#[derive(Clone, Copy, Default)]
struct LineTypes {
    /// The y is not a measure.
    free_y: bool,
}

fn validate_line_channel_types(
    encoding: &Map<String, Value>,
    types: LineTypes,
) -> Result<(), String> {
    let y: &[&str] = if types.free_y {
        &["nominal", "ordinal", "temporal"]
    } else {
        &["quantitative"]
    };
    for (channel_name, supported) in [
        ("x", &["temporal", "quantitative", "nominal", "ordinal"][..]),
        ("y", y),
        ("color", &["nominal", "ordinal", "quantitative"][..]),
    ] {
        let Some(field_type) = encoding
            .get(channel_name)
            .and_then(Value::as_object)
            .and_then(|channel| channel.get("type"))
            .filter(|value| !value.is_null())
        else {
            continue;
        };
        let Some(field_type) = field_type.as_str() else {
            return Err(format!(
                "encoding.{channel_name}.type must be a string, got {}",
                json_value_type(field_type)
            ));
        };
        if !supported.contains(&field_type) {
            return Err(format!(
                "encoding.{channel_name}.type must be one of: {}",
                supported.join(", ")
            ));
        }
    }
    Ok(())
}

/// Whether a position turns stacks off, which a definition around several layers may say to
/// marks that have none.
fn turns_stacks_off(channel: &Map<String, Value>) -> bool {
    matches!(channel.get("stack"), Some(Value::Null | Value::Bool(false)))
}

fn check_line_object(
    object: &Map<String, Value>,
    allowed: &[&str],
    path: &str,
) -> Result<(), String> {
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) && !is_internal_key(key) {
            return Err(format!(
                "unknown key: {}.{}",
                bounded_error_fragment(path),
                bounded_error_fragment(key)
            ));
        }
    }
    Ok(())
}

fn check_line_string(object: &Map<String, Value>, key: &str, path: &str) -> Result<(), String> {
    if let Some(value) = object.get(key)
        && !value.is_string()
    {
        return Err(format!(
            "{path} must be a string, got {}",
            json_value_type(value)
        ));
    }
    Ok(())
}

fn check_line_optional_string(
    object: &Map<String, Value>,
    key: &str,
    path: &str,
) -> Result<(), String> {
    if object.get(key).is_some_and(Value::is_null) {
        return Ok(());
    }
    check_line_string(object, key, path)
}

fn check_line_optional_bool(
    object: &Map<String, Value>,
    key: &str,
    path: &str,
) -> Result<(), String> {
    if let Some(value) = object.get(key)
        && !value.is_null()
        && !value.is_boolean()
    {
        return Err(format!(
            "{path} must be a boolean, got {}",
            json_value_type(value)
        ));
    }
    Ok(())
}

fn json_value_type(value: &Value) -> &'static str {
    match value {
        Value::Object(_) => "object",
        Value::Array(_) => "array",
        Value::String(_) => "string",
        Value::Number(_) => "number",
        Value::Bool(_) => "boolean",
        Value::Null => "null",
    }
}

/// top.mark の名前を string / object 両形で取り出す。取れなければ None。
pub(super) fn read_mark_name(top: &Map<String, Value>) -> Option<&str> {
    match top.get("mark")? {
        Value::String(s) => Some(s.as_str()),
        Value::Object(o) => o.get("type").and_then(Value::as_str),
        _ => None,
    }
}

/// Whether an earlier step wrote this key, not the spec.
fn is_internal_key(key: &str) -> bool {
    key == bin::RANGE_KEY
        || key == bin::SOURCE_KEY
        || key == geo::VIEW_KEY
        || key == time_bars::UNIT_KEY
        || key == timeunit::SOURCE_KEY
        || key == sort::DATES_KEY
        || key == range_config::DEFAULTS_KEY
        || key == bar_rows::ROWS_KEY
        || key == bar_rows::STACK_KEY
        || key == bar_rows::MEASURE_KEY
        || key == point_stack::LISTED_KEY
        || mark_config::is_own_key(key)
}

/// Drop keys that look like those of [`is_internal_key`] from a spec, or name them. Records
/// may have any keys.
fn take_foreign_keys(node: &mut Value, strict: bool) -> Result<(), String> {
    match node {
        Value::Object(object) => {
            let is_foreign = |key: &str| key.starts_with('\u{0}');
            if let Some(key) = object.keys().find(|key| is_foreign(key)) {
                if strict {
                    return Err(format!("unknown key: {}", bounded_error_fragment(key)));
                }
                object.retain(|key, _| !is_foreign(key));
            }
            object
                .iter_mut()
                .filter(|(key, _)| !matches!(key.as_str(), "values" | "datasets"))
                .try_for_each(|(_, value)| take_foreign_keys(value, strict))
        }
        Value::Array(items) => items
            .iter_mut()
            .try_for_each(|item| take_foreign_keys(item, strict)),
        _ => Ok(()),
    }
}

/// `obj` のキーを `allowed` に照らし、最初の未知キーを `Err(パス)` で返す。
fn check_object(obj: &Map<String, Value>, allowed: &[&str], path: &str) -> Result<(), String> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) && !is_internal_key(key) {
            let full = if path.is_empty() {
                bounded_error_fragment(key)
            } else {
                format!(
                    "{}.{}",
                    bounded_error_fragment(path),
                    bounded_error_fragment(key)
                )
            };
            return Err(format!("unknown key: {full}"));
        }
    }
    Ok(())
}

/// rect の color エンコードの型。quantitative は連続スキームの補間、
/// nominal はパレットのラウンドロビン割当。
#[derive(Clone, Copy, Debug, PartialEq)]
enum ColorType {
    Quantitative,
    Nominal,
}

/// encoding.color.type と実データから color 型を判定する。
/// - "quantitative" → Quantitative
/// - "nominal" / "ordinal" → Nominal
/// - 省略時 → 全レコードの color 値が数値なら Quantitative、それ以外は Nominal
fn infer_color_type(
    records: &[Map<String, Value>],
    color_field: &str,
    explicit: Option<&str>,
) -> ColorType {
    match explicit {
        Some("quantitative") => ColorType::Quantitative,
        Some("nominal" | "ordinal") => ColorType::Nominal,
        _ => {
            // 空データでは all() が vacuously true → Quantitative になるが、
            // x_labels / y_labels も空なので cells も空、選択は観測不能。
            let all_numeric = records
                .iter()
                .all(|r| matches!(r.get(color_field), Some(Value::Number(_))));
            if all_numeric {
                ColorType::Quantitative
            } else {
                ColorType::Nominal
            }
        }
    }
}

/// Vega-Lite rect の encoding とデータから `ChartKind::VegaRect` を構築する。
/// `parse_mark` は sentinel を返し、この関数が実体で置き換える。
/// x/y/color フィールドは `parse` の validation で確認済みだが、"パニックしない"
/// invariant を守るため require_field で Result 伝播する(実質 unreachable の Err)。
// parse (公開 API) からしか呼ばれない private thunk。fields をひとつの struct に
// 束ねると build_rect との対応がぼやけるため、閾値を素直に上げる方が読みやすい。
#[allow(clippy::too_many_arguments)]
fn parse_rect_kind(
    records: &[Map<String, Value>],
    orders: &sort::CategoryOrders,
    x_field: &Option<String>,
    y_field: &Option<String>,
    color_field: &Option<String>,
    color_type: ColorType,
    color_range: &color_range::ColorRange,
    limits: &crate::guard::InputLimits,
    color_numeric_domain: Option<(f64, f64)>,
    color_categories: Option<&[String]>,
) -> Result<(ChartKind, Option<crate::ir::VegaColorRamp>), String> {
    let xf = require_field(x_field, "x")?;
    let yf = require_field(y_field, "y")?;
    let cf = require_field(color_field, "color")?;
    let (x_labels, y_labels, cells, ramp) = build_rect(
        records,
        orders,
        xf,
        yf,
        cf,
        color_type,
        color_range,
        limits,
        color_numeric_domain,
        color_categories,
    )?;
    let kind = ChartKind::VegaRect {
        x_labels,
        y_labels,
        cells,
    };
    Ok((kind, ramp))
}

/// rect 用の cells / labels を構築する。
/// - x/y の distinct カテゴリを first-seen 順で採取
/// - Quantitative: セルの color 値を Vega の連続スキームで補間
/// - Nominal: color カテゴリの first-seen index を既定パレットへラウンドロビン割当
/// - 未出現の (x,y) は None(スキップ)
/// - 同じ (x,y) は「最後の有限数値」を採用(Vega-Lite は重ねて描き、最後が見える)
// Result で return type がタプルを包む形になり type_complexity をトリガするが、
// 単一 caller (`parse_rect_kind`) 専用のプライベート関数のため、
// alias を切るより allow が事情を汲みやすい。
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn build_rect(
    records: &[Map<String, Value>],
    orders: &sort::CategoryOrders,
    x_field: &str,
    y_field: &str,
    color_field: &str,
    color_type: ColorType,
    color_range: &color_range::ColorRange,
    limits: &crate::guard::InputLimits,
    color_numeric_domain: Option<(f64, f64)>,
    color_categories: Option<&[String]>,
) -> Result<
    (
        Vec<String>,
        Vec<String>,
        Vec<Vec<Option<Color>>>,
        Option<crate::ir::VegaColorRamp>,
    ),
    String,
> {
    // guard::validate_spec と同じ上限を parse 時点で先取り。
    // validate_spec は frontend::parse の後段で走るため、ここで dense grid を確保する
    // (下の `vec![vec![...; x_labels.len()]; y_labels.len()]`) 前に checks しないと
    // 病的な入力 (例: 1M distinct x labels) で allocation OOM になる。
    // 直接 IR を組む callers 向けには guard::validate_spec の同一 checks を残してある。
    // caller-supplied limits を尊重するため、`parse_with_limits` から受け取った
    // reference を利用する。default 経路 (`parse`) は `InputLimits::default()` を渡す。

    // records.len() を primitive 上限で押さえる。小さい grid でも同一セルへの
    // 大量重複観測 (数百万件) で bucket に無制限に f64 が積まれ、grid caps を
    // 通過してもメモリ圧を生む。集約後は 1 セルにしか反映されないため、raw
    // records 数を制限する。distinct_categories の O(n) scan の前に検査すること
    // で、病的な入力での余分な走査も避ける。
    if records.len() > limits.max_categorical_primitives {
        return Err(format!(
            "VegaRect の records 数 {} が上限 {} を超えています(parse 時 pre-aggregation 検査)",
            records.len(),
            limits.max_categorical_primitives,
        ));
    }

    let x_labels = orders.channel_categories("x", records, Some(x_field));
    let y_labels = orders.channel_categories("y", records, Some(y_field));

    if x_labels.len() > limits.max_categories {
        return Err(format!(
            "VegaRect の x_labels 数 {} が上限 {} を超えています(parse 時 pre-allocation 検査)",
            x_labels.len(),
            limits.max_categories,
        ));
    }
    if y_labels.len() > limits.max_categories {
        return Err(format!(
            "VegaRect の y_labels 数 {} が上限 {} を超えています(parse 時 pre-allocation 検査)",
            y_labels.len(),
            limits.max_categories,
        ));
    }
    let grid = x_labels.len().saturating_mul(y_labels.len());
    if grid > limits.max_categorical_primitives {
        return Err(format!(
            "VegaRect のグリッドセル数 {} が上限 {} を超えています(parse 時 pre-allocation 検査)",
            grid, limits.max_categorical_primitives,
        ));
    }

    // O(1) label → index lookup。distinct_categories の Vec は first-seen で
    // 決定的であり、HashMap は lookup 専用なので iteration order には依存しない。
    // 素朴な `.iter().position()` は records × distinct-labels の O(n²) になり、
    // 100k 件級の入力で billions of string compare になるため事前計算する。
    let x_idx: HashMap<&str, usize> = x_labels
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let y_idx: HashMap<&str, usize> = y_labels
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();

    match color_type {
        ColorType::Quantitative => {
            let mut cell_values: Vec<Vec<Option<f64>>> =
                vec![vec![None; x_labels.len()]; y_labels.len()];
            for r in records {
                let xk = field_category(r, Some(x_field));
                let yk = field_category(r, Some(y_field));
                let (Some(&col), Some(&row)) = (x_idx.get(xk.as_str()), y_idx.get(yk.as_str()))
                else {
                    continue;
                };
                if let Some(v) = r.get(color_field).and_then(Value::as_f64)
                    && v.is_finite()
                {
                    let cell = &mut cell_values[row][col];
                    // A record without a color does not hide the ones below it.
                    if cell.is_none() || !color_range.is_below_bins(v) {
                        *cell = Some(v);
                    }
                }
            }

            // min/max を有限値のみから算出。
            let (mut min_v, mut max_v) = (f64::INFINITY, f64::NEG_INFINITY);
            for row in &cell_values {
                for v in row.iter().flatten() {
                    if v.is_finite() {
                        if *v < min_v {
                            min_v = *v;
                        }
                        if *v > max_v {
                            max_v = *v;
                        }
                    }
                }
            }
            if let Some((domain_min, domain_max)) = color_numeric_domain {
                min_v = domain_min;
                max_v = domain_max;
            }
            let scale = color_range
                .for_numbers()?
                .scale((min_v, max_v))
                .filter(|_| min_v.is_finite() && max_v.is_finite());
            let cells = cell_values
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|value| {
                            let value = value.filter(|value| value.is_finite())?;
                            Some(scale.as_ref()?.color(value))
                        })
                        .collect()
                })
                .collect();

            let ramp = scale.map(|scale| scale.ramp());
            Ok((x_labels, y_labels, cells, ramp))
        }
        ColorType::Nominal => {
            // 色カテゴリの first-seen 順を採取。cat → palette index (mod len)。
            let local_color_cats = orders.channel_categories("color", records, Some(color_field));
            let color_cats = color_categories.unwrap_or(&local_color_cats);
            let color_idx: HashMap<&str, usize> = color_cats
                .iter()
                .enumerate()
                .map(|(i, s)| (s.as_str(), i))
                .collect();
            let palette = color_range.palette(color_cats, None);
            let mut cells: Vec<Vec<Option<Color>>> =
                vec![vec![None; x_labels.len()]; y_labels.len()];
            for r in records {
                let xk = field_category(r, Some(x_field));
                let yk = field_category(r, Some(y_field));
                let ck = field_category(r, Some(color_field));
                let (Some(&col), Some(&row), Some(&ci)) = (
                    x_idx.get(xk.as_str()),
                    y_idx.get(yk.as_str()),
                    color_idx.get(ck.as_str()),
                ) else {
                    continue;
                };
                cells[row][col] = Some(palette[ci % palette.len()]);
            }
            Ok((x_labels, y_labels, cells, None))
        }
    }
}

#[cfg(test)]
mod temporal_line_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn temporal_line_builder_rejects_missing_validated_timestamp() {
        let records = vec![json!({"value": 1}).as_object().expect("object").clone()];
        let err = build_temporal_line(
            &records,
            &Some("timestamp".to_string()),
            &Some("value".to_string()),
            &None,
            &vegalite_theme(),
            false,
            LineInterpolation::Linear,
            None,
            false,
            &crate::guard::InputLimits::default(),
        )
        .unwrap_err();
        assert_eq!(
            err,
            "field timestamp is missing; expected a date string or epoch milliseconds"
        );
    }

    fn record(timestamp: &str, value: Value, group: Option<Value>) -> Map<String, Value> {
        let mut record = json!({"timestamp": timestamp, "value": value})
            .as_object()
            .expect("object")
            .clone();
        if let Some(group) = group {
            record.insert("group".to_string(), group);
        }
        record
    }

    fn build_with_limits(
        records: &[Map<String, Value>],
        color: bool,
        limits: &crate::guard::InputLimits,
    ) -> Result<TemporalLineData, String> {
        build_temporal_line(
            records,
            &Some("timestamp".to_string()),
            &Some("value".to_string()),
            &color.then(|| "group".to_string()),
            &vegalite_theme(),
            false,
            LineInterpolation::Linear,
            None,
            false,
            limits,
        )
    }

    #[test]
    fn temporal_line_preflight_rejects_records_categories_and_long_labels() {
        let records = [record(
            "2026-01-01T00:00:00Z",
            json!(1),
            Some(json!("group")),
        )];

        let record_limit = crate::guard::InputLimits {
            max_total_data_points: 0,
            ..crate::guard::InputLimits::default()
        };
        assert!(
            build_with_limits(&records, false, &record_limit)
                .unwrap_err()
                .contains("record count")
        );

        let category_limit = crate::guard::InputLimits {
            max_categories: 0,
            ..crate::guard::InputLimits::default()
        };
        assert!(
            build_with_limits(&records, false, &category_limit)
                .unwrap_err()
                .contains("category count")
        );

        let label_limit = crate::guard::InputLimits {
            max_label_bytes: 19,
            ..crate::guard::InputLimits::default()
        };
        assert!(
            build_with_limits(&records, false, &label_limit)
                .unwrap_err()
                .contains("x label length")
        );
    }

    #[test]
    fn temporal_line_groups_normalize_scalars_and_bound_errors() {
        assert_eq!(
            temporal_group(Some(&json!(42)), "group", 2).unwrap().name,
            "42"
        );
        assert_eq!(
            temporal_group(Some(&json!(42)), "group", 1).err().unwrap(),
            "temporal legend label length 2 bytes exceeds limit 1"
        );
        assert_eq!(
            temporal_group(Some(&json!(true)), "group", 4).unwrap().name,
            "true"
        );
        assert_eq!(
            temporal_group(Some(&json!(true)), "group", 3)
                .err()
                .unwrap(),
            "temporal legend label length 4 bytes exceeds limit 3"
        );
        assert!(temporal_group(Some(&json!([])), "group", 4).is_err());
        assert!(temporal_group(None, "group", 4).is_err());

        assert_eq!(
            temporal_group(Some(&json!("group-label-over-limit")), "group", 20)
                .err()
                .unwrap(),
            "temporal legend label length 22 bytes exceeds limit 20"
        );
    }

    #[test]
    fn temporal_shape_preflight_checks_both_dense_product_limits() {
        let primitive_limit = crate::guard::InputLimits {
            max_categories: 10,
            max_series: 10,
            max_categorical_primitives: 3,
            max_total_data_points: 10,
            ..crate::guard::InputLimits::default()
        };
        assert!(
            preflight_temporal_shape(2, 2, &primitive_limit)
                .unwrap_err()
                .contains("max_categorical_primitives")
        );

        let total_limit = crate::guard::InputLimits {
            max_categories: 10,
            max_series: 10,
            max_categorical_primitives: 10,
            max_total_data_points: 3,
            ..crate::guard::InputLimits::default()
        };
        assert!(
            preflight_temporal_shape(2, 2, &total_limit)
                .unwrap_err()
                .contains("max_total_data_points")
        );
    }

    #[test]
    fn strict_preflight_defers_missing_shapes_to_the_parser() {
        for json in [
            "[]",
            r#"{"mark":"rect"}"#,
            r#"{"mark":"rect","encoding":{"x":{"field":"x"}}}"#,
            r#"{"mark":"rect","encoding":{"color":{"field":"c","type":"quantitative"}}}"#,
            r#"{"mark":"line","encoding":{"x":{"field":"x"}}}"#,
            r#"{"mark":"line","encoding":{},"config":{}}"#,
            r#"{"mark":"line","encoding":{},"config":{"view":{}}}"#,
        ] {
            assert!(check_unknown_keys(json).is_ok(), "{json}");
        }
    }
}
