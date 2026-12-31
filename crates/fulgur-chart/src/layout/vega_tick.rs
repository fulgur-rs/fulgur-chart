//! Shared Scene layout for Vega-Lite `tick` marks.

use crate::guard::{InputLimits, validate_vega_tick};
use crate::ir::{
    ChartKind, ChartSpec, ErrorPosition, VegaTickData, VegaTickMark, VegaTickOrient,
    VegaTickPosition, VegaTickSize,
};
use crate::layout::error_mark::{self, ErrorAxis, ErrorMarkFrame};
use crate::scene::{Prim, Scene};
use crate::text::TextMeasurer;

const DEFAULT_DISCRETE_STEP: f64 = 20.0;
/// `config.tick.minBandSize`.
const MIN_BAND_LENGTH: f64 = 0.25;
/// The share of a view that a tick without a position takes.
pub(super) const VIEW_SHARE: f64 = 0.75;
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

fn error_position(position: VegaTickPosition) -> ErrorPosition {
    match position {
        VegaTickPosition::Center => ErrorPosition::FullAxis,
        VegaTickPosition::Category(index) => ErrorPosition::Category(index),
        VegaTickPosition::Quantitative(value) => ErrorPosition::Quantitative(value),
        VegaTickPosition::Temporal(value) => ErrorPosition::Temporal(value),
    }
}

fn frame_positions(data: &VegaTickData, x_axis: bool) -> Vec<ErrorPosition> {
    data.marks
        .iter()
        .map(|mark| error_position(if x_axis { mark.x } else { mark.y }))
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
/// view without a channel on that axis, and 5px on a continuous axis.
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
    match position {
        VegaTickPosition::Center => data.view_share * span,
        VegaTickPosition::Category(_) => band_tick_length(spec, axis, frame),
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
        let x = frame
            .map_position(ErrorAxis::X, error_position(mark.x))
            .map_err(|error| format!("tick mark {index} x: {error}"))?;
        let y = frame
            .map_position(ErrorAxis::Y, error_position(mark.y))
            .map_err(|error| format!("tick mark {index} y: {error}"))?;
        let length = if data.spans_view {
            frame.plot_bottom - frame.plot_top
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
