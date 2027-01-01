//! Shared Scene layout for Vega-Lite `tick` marks.

use crate::guard::{InputLimits, validate_vega_tick};
use crate::ir::{
    ChartKind, ChartSpec, ErrorPosition, VegaRulePosition, VegaTickData, VegaTickMark,
    VegaTickOrient, VegaTickPosition, VegaTickSize,
};
use crate::layout::error_mark::{self, ErrorAxis, ErrorAxisKind, ErrorMarkFrame};
use crate::scene::{Prim, Scene};
use crate::text::TextMeasurer;

const DEFAULT_DISCRETE_STEP: f64 = 20.0;
/// `config.tick.minBandSize`.
const MIN_BAND_LENGTH: f64 = 0.25;
/// The share of a view that a tick without a position takes.
pub(super) const VIEW_SHARE: f64 = 0.75;
const FILLED_SHIFT: f64 = 0.5;
/// `config.tick.continuousBandSize`.
pub(super) const CONTINUOUS_LENGTH: f64 = 5.0;
const MIN_SIZE_SCALE: f64 = 2.0;
const MAX_SIZE_SCALE: f64 = DEFAULT_DISCRETE_STEP - 1.0;

fn tick_data(spec: &ChartSpec) -> &VegaTickData {
    let ChartKind::VegaTick(data) = &spec.kind else {
        unreachable!("Vega-Lite tick layout only accepts ChartKind::VegaTick")
    };
    data
}

fn frame_positions(data: &VegaTickData, x_axis: bool) -> Vec<ErrorPosition> {
    data.marks
        .iter()
        .flat_map(|mark| if x_axis { mark.x } else { mark.y }.on_scale())
        .collect()
}

pub(crate) fn compute_frame(spec: &ChartSpec, measurer: &TextMeasurer<'_>) -> ErrorMarkFrame {
    let data = tick_data(spec);
    error_mark::compute_frame_for_positions(
        spec,
        measurer,
        &frame_positions(data, true),
        &data.x_categories,
        &frame_positions(data, false),
        &data.y_categories,
    )
}

pub(crate) fn plot_rect(spec: &ChartSpec, measurer: &TextMeasurer<'_>) -> (f64, f64, f64, f64) {
    let frame = compute_frame(spec, measurer);
    (
        frame.plot_left,
        frame.plot_top,
        frame.plot_right,
        frame.plot_bottom,
    )
}

/// Length of a tick without a size: 3/4 of the band step on a discrete axis, 3/4 of the
/// view without a channel on that axis, a whole bin or time unit, 5px on a continuous axis, and 2px less than a step
/// of 20px at a constant place without a scale.
fn default_length(
    spec: &ChartSpec,
    data: &VegaTickData,
    mark: &VegaTickMark,
    frame: &ErrorMarkFrame,
) -> f64 {
    let (position, axis, span) = match data.orient {
        VegaTickOrient::Horizontal => (mark.x, ErrorAxis::X, frame.plot_right - frame.plot_left),
        VegaTickOrient::Vertical => (mark.y, ErrorAxis::Y, frame.plot_bottom - frame.plot_top),
    };
    let axis_spec = match axis {
        ErrorAxis::X => &spec.x_axis,
        ErrorAxis::Y => &spec.y_axis,
    };
    match position {
        VegaTickPosition::Center | VegaTickPosition::Fixed(_) => match frame.band_width(axis) {
            // Another layer may have a scale on this axis.
            Some(band) => band.max(MIN_BAND_LENGTH),
            None if axis_spec.min.is_some() => CONTINUOUS_LENGTH,
            None if position == VegaTickPosition::Center => data.view_share * span,
            None => DEFAULT_DISCRETE_STEP - 2.0,
        },
        VegaTickPosition::Category(_) => band_tick_length(spec, axis, frame),
        // Pixels have no scale.
        VegaTickPosition::Quantitative(_) if axis_spec.holds_pixels() => {
            DEFAULT_DISCRETE_STEP - 2.0
        }
        VegaTickPosition::Unit(..) | VegaTickPosition::Bin(..) => {
            let mut ends = position
                .on_scale()
                .filter_map(|end| frame.map_position(axis, end).ok());
            let length = ends.next().zip(ends.next());
            let length = length.map_or(0.0, |(start, end)| (end - start).abs());
            if data.keeps_short_bins {
                length
            } else {
                length.max(MIN_BAND_LENGTH)
            }
        }
        VegaTickPosition::Quantitative(_) | VegaTickPosition::Temporal(_) => CONTINUOUS_LENGTH,
    }
}

/// Length of a tick on the discrete `axis`.
pub(super) fn band_tick_length(spec: &ChartSpec, axis: ErrorAxis, frame: &ErrorMarkFrame) -> f64 {
    let axis_spec = match axis {
        ErrorAxis::X => &spec.x_axis,
        ErrorAxis::Y => &spec.y_axis,
    };
    let band = axis_spec.ticks.vega_band.as_deref();
    band.filter(|band| band.options.is_point())
        .and_then(|band| band.point_bar_size)
        .or_else(|| frame.band_width(axis))
        .unwrap_or_default()
        .max(MIN_BAND_LENGTH)
}

/// Where ticks without a length of their own end: at zero, or where the scale of y starts.
/// Vega does not look for zero in a domain that is listed downwards.
fn scale_base(spec: &ChartSpec, frame: &ErrorMarkFrame) -> Result<f64, String> {
    let ticks = &frame.y.nice_ticks;
    let scale = spec.y_axis.ticks.vega_scale.as_deref();
    let is_numeric =
        frame.y.kind == ErrorAxisKind::Linear && !scale.is_some_and(|scale| scale.descending);
    frame.map_rule_position(
        ErrorAxis::Y,
        if is_numeric && ticks.min <= 0.0 && ticks.max >= 0.0 {
            VegaRulePosition::Quantitative(0.0)
        } else {
            VegaRulePosition::DomainStart
        },
    )
}

fn tick_length(size: VegaTickSize, default: f64) -> f64 {
    match size {
        VegaTickSize::Default => default,
        VegaTickSize::Pixels(value) => value,
        VegaTickSize::Scaled(value) => {
            MIN_SIZE_SCALE + value.clamp(0.0, 1.0) * (MAX_SIZE_SCALE - MIN_SIZE_SCALE)
        }
    }
}

fn build_with_frame(
    spec: &ChartSpec,
    measurer: &TextMeasurer<'_>,
    frame: &ErrorMarkFrame,
) -> Result<Scene, String> {
    let data = tick_data(spec);
    let mut scene = error_mark::build_frame_scene(spec, measurer, frame);
    let mut marks = Vec::with_capacity(data.marks.len());
    for (index, mark) in data.marks.iter().enumerate() {
        // Vega-Lite moves the marks that fill a bin or unit, like the bars.
        let fills = |position| {
            mark.size == VegaTickSize::Default
                && matches!(
                    position,
                    VegaTickPosition::Unit(..) | VegaTickPosition::Bin(..)
                )
        };
        let along = match data.orient {
            VegaTickOrient::Horizontal => ErrorAxis::X,
            VegaTickOrient::Vertical => ErrorAxis::Y,
        };
        let place = |axis, position| -> Result<f64, String> {
            match position {
                VegaTickPosition::Fixed(place) => {
                    let (start, end) = match axis {
                        ErrorAxis::X => (frame.plot_left, frame.plot_right),
                        ErrorAxis::Y => (frame.plot_top, frame.plot_bottom),
                    };
                    Ok(place.between(start, end))
                }
                // A bin that no tick fills has one place, its middle.
                VegaTickPosition::Bin(start, end) if axis != along || !fills(position) => {
                    let middle = ErrorPosition::Quantitative(start / 2.0 + end / 2.0);
                    frame.map_position(axis, middle)
                }
                position => {
                    let mut sum = 0.0;
                    let mut count = 0.0;
                    for end in position.on_scale() {
                        sum += frame.map_position(axis, end)?;
                        count += 1.0;
                    }
                    Ok(sum / count)
                }
            }
        };
        let mut x =
            place(ErrorAxis::X, mark.x).map_err(|error| format!("tick mark {index} x: {error}"))?;
        let mut y =
            place(ErrorAxis::Y, mark.y).map_err(|error| format!("tick mark {index} y: {error}"))?;
        match data.orient {
            VegaTickOrient::Horizontal if fills(mark.x) => x += FILLED_SHIFT,
            VegaTickOrient::Vertical if fills(mark.y) => y += FILLED_SHIFT,
            _ => {}
        }
        let length = if data.spans_view {
            // From the tick to where its scale starts, else over the whole height.
            let top = match mark.y {
                VegaTickPosition::Center | VegaTickPosition::Category(_) => frame.plot_top,
                _ => y,
            };
            let base = match mark.y {
                VegaTickPosition::Center
                | VegaTickPosition::Category(_)
                | VegaTickPosition::Fixed(_) => frame.plot_bottom,
                _ => scale_base(spec, frame)?,
            };
            y = top / 2.0 + base / 2.0;
            (base - top).abs()
        } else {
            tick_length(mark.size, default_length(spec, data, mark, frame))
        };
        let rect = match data.orient {
            VegaTickOrient::Horizontal => Prim::Rect {
                x: x - length / 2.0,
                y: y - data.thickness / 2.0,
                w: length,
                h: data.thickness,
                fill: mark.fill,
            },
            VegaTickOrient::Vertical => Prim::Rect {
                x: x - data.thickness / 2.0,
                y: y - length / 2.0,
                w: data.thickness,
                h: length,
                fill: mark.fill,
            },
        };
        marks.push(rect);
    }
    scene.items.extend(marks);
    Ok(scene)
}

pub(crate) fn build_checked(
    spec: &ChartSpec,
    measurer: &TextMeasurer<'_>,
    limits: &InputLimits,
) -> Result<Scene, String> {
    validate_vega_tick(spec, limits)?;
    let frame = compute_frame(spec, measurer);
    build_with_frame(spec, measurer, &frame)
}
