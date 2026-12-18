//! Scene layout for Vega-Lite Cartesian `rule` marks.

use crate::guard::{InputLimits, validate_vega_rule};
use crate::ir::{
    ChartKind, ChartSpec, ErrorPosition, VegaRuleData, VegaRulePosition, VegaRuleSegment,
    VegaRuleShape,
};
use crate::layout::error_mark::{self, ErrorAxis, ErrorMarkFrame};
use crate::scene::{ClipRect, Prim, Scene};
use crate::text::TextMeasurer;

fn rule_data(spec: &ChartSpec) -> &VegaRuleData {
    let ChartKind::VegaRule(data) = &spec.kind else {
        unreachable!("Vega-Lite rule layout only accepts ChartKind::VegaRule")
    };
    data
}

fn axis_positions(data: &VegaRuleData, x_axis: bool) -> Vec<ErrorPosition> {
    data.segments
        .iter()
        .flat_map(|segment| {
            if x_axis {
                [segment.x1, segment.x2]
            } else {
                [segment.y1, segment.y2]
            }
        })
        .map(|position| match position {
            VegaRulePosition::FullAxisStart
            | VegaRulePosition::FullAxisCenter
            | VegaRulePosition::FullAxisEnd => ErrorPosition::FullAxis,
            VegaRulePosition::Category(index) => ErrorPosition::Category(index),
            VegaRulePosition::Quantitative(value) => ErrorPosition::Quantitative(value),
            VegaRulePosition::Temporal(millis) => ErrorPosition::Temporal(millis),
        })
        .collect()
}

pub(crate) fn compute_frame(spec: &ChartSpec, measurer: &TextMeasurer<'_>) -> ErrorMarkFrame {
    let data = rule_data(spec);
    let x_positions = axis_positions(data, true);
    let y_positions = axis_positions(data, false);
    error_mark::compute_frame_for_positions(
        spec,
        measurer,
        &x_positions,
        &data.x_categories,
        &y_positions,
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

fn build_with_frame(
    spec: &ChartSpec,
    measurer: &TextMeasurer<'_>,
    frame: &ErrorMarkFrame,
) -> Result<(Scene, usize), String> {
    let data = rule_data(spec);
    let mut scene = error_mark::build_axes_scene(spec, measurer, frame);
    let mut lines = Vec::with_capacity(data.segments.len());
    for (index, segment) in data.segments.iter().enumerate() {
        if let VegaRuleShape::Rect {
            band,
            continuous_size,
            x_ranged,
            y_ranged,
            x_spacing,
            y_spacing,
        } = data.shape
        {
            let rect_axis = |axis, ranged| RectAxis {
                axis,
                band,
                continuous_size,
                ranged,
            };
            let (mut x0, x1) = rect_axis(ErrorAxis::X, x_ranged).extent(frame, segment, index)?;
            let (y0, mut y1) = rect_axis(ErrorAxis::Y, y_ranged).extent(frame, segment, index)?;
            // Bin spacing trims the bin's start side (left on x, bottom on y), as in
            // Vega-Lite, but never more than the bar's own size.
            x0 += x_spacing.min((x1 - x0).max(0.0));
            y1 -= y_spacing.min((y1 - y0).max(0.0));
            lines.push(Prim::Rect {
                x: x0,
                y: y0,
                w: x1 - x0,
                h: y1 - y0,
                fill: segment.color,
            });
            continue;
        }
        let x1 = frame
            .map_rule_position(ErrorAxis::X, segment.x1)
            .map_err(|error| format!("rule segment {index} start x: {error}"))?;
        let y1 = frame
            .map_rule_position(ErrorAxis::Y, segment.y1)
            .map_err(|error| format!("rule segment {index} start y: {error}"))?;
        let x2 = frame
            .map_rule_position(ErrorAxis::X, segment.x2)
            .map_err(|error| format!("rule segment {index} end x: {error}"))?;
        let y2 = frame
            .map_rule_position(ErrorAxis::Y, segment.y2)
            .map_err(|error| format!("rule segment {index} end y: {error}"))?;
        lines.push(Prim::Line {
            x1,
            y1,
            x2,
            y2,
            stroke: segment.color,
            stroke_width: data.stroke_width,
            dash: data.stroke_dash.clone(),
        });
    }
    let mark_count = if data.clip { 1 } else { lines.len() };
    if data.clip {
        scene.items.push(Prim::Group {
            translate_x: 0.0,
            translate_y: 0.0,
            clip: Some(Box::new(ClipRect {
                x: frame.plot_left,
                y: frame.plot_top,
                w: (frame.plot_right - frame.plot_left).max(0.0),
                h: (frame.plot_bottom - frame.plot_top).max(0.0),
            })),
            children: lines,
        });
    } else {
        scene.items.extend(lines);
    }
    Ok((scene, mark_count))
}

/// One axis of a [`VegaRuleShape::Rect`] segment.
struct RectAxis {
    axis: ErrorAxis,
    band: f64,
    continuous_size: f64,
    ranged: bool,
}

impl RectAxis {
    /// Pixel interval `(low, high)` that the rectangle covers on this axis.
    fn extent(
        &self,
        frame: &ErrorMarkFrame,
        segment: &VegaRuleSegment,
        index: usize,
    ) -> Result<(f64, f64), String> {
        let (start, end) = match self.axis {
            ErrorAxis::X => (segment.x1, segment.x2),
            ErrorAxis::Y => (segment.y1, segment.y2),
        };
        let (a0, a1) = self.position_extent(frame, start, index)?;
        let (b0, b1) = self.position_extent(frame, end, index)?;
        let (mut low, mut high) = (a0.min(b0), a1.max(b1));
        let continuous = matches!(
            start,
            VegaRulePosition::Quantitative(_) | VegaRulePosition::Temporal(_)
        );
        if continuous && !self.ranged {
            let center = (low + high) / 2.0;
            low = center - self.continuous_size / 2.0;
            high = center + self.continuous_size / 2.0;
        }
        Ok((low, high))
    }

    fn position_extent(
        &self,
        frame: &ErrorMarkFrame,
        position: VegaRulePosition,
        index: usize,
    ) -> Result<(f64, f64), String> {
        let (plot_start, plot_end) = match self.axis {
            ErrorAxis::X => (frame.plot_left, frame.plot_right),
            ErrorAxis::Y => (frame.plot_top, frame.plot_bottom),
        };
        Ok(match position {
            VegaRulePosition::FullAxisStart
            | VegaRulePosition::FullAxisCenter
            | VegaRulePosition::FullAxisEnd => (plot_start, plot_end),
            VegaRulePosition::Category(_) => {
                let center = frame
                    .map_rule_position(self.axis, position)
                    .map_err(|error| format!("rect {index} {:?}: {error}", self.axis))?;
                let half = frame.category_step(self.axis).unwrap_or(0.0) * self.band / 2.0;
                (center - half, center + half)
            }
            VegaRulePosition::Quantitative(_) | VegaRulePosition::Temporal(_) => {
                let pixel = frame
                    .map_rule_position(self.axis, position)
                    .map_err(|error| format!("rect {index} {:?}: {error}", self.axis))?;
                (pixel, pixel)
            }
        })
    }
}

pub(crate) fn build_checked_with_layer_parts(
    spec: &ChartSpec,
    measurer: &TextMeasurer<'_>,
    limits: &InputLimits,
) -> Result<(Scene, usize), String> {
    validate_vega_rule(spec, limits)?;
    let frame = compute_frame(spec, measurer);
    build_with_frame(spec, measurer, &frame)
}

pub(crate) fn build_checked(
    spec: &ChartSpec,
    measurer: &TextMeasurer<'_>,
    limits: &InputLimits,
) -> Result<Scene, String> {
    build_checked_with_layer_parts(spec, measurer, limits).map(|(scene, _)| scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranged_rule_without_orthogonal_channel_uses_the_plot_center() {
        let measurer = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        for (json, axis) in [
            (
                r##"{"mark":"rule","data":{"values":[{"x":10,"x2":30}]},"encoding":{"x":{"field":"x","type":"quantitative"},"x2":{"field":"x2"}}}"##,
                ErrorAxis::Y,
            ),
            (
                r##"{"mark":"rule","data":{"values":[{"y":10,"y2":30}]},"encoding":{"y":{"field":"y","type":"quantitative"},"y2":{"field":"y2"}}}"##,
                ErrorAxis::X,
            ),
        ] {
            let spec = crate::frontend::vegalite::parse(json, true)
                .expect("one-axis ranged rules should parse");
            let frame = compute_frame(&spec, &measurer);
            let data = rule_data(&spec);
            let segment = &data.segments[0];
            let position = if axis == ErrorAxis::X {
                segment.x1
            } else {
                segment.y1
            };
            let mapped = frame
                .map_rule_position(axis, position)
                .expect("default orthogonal position should map");
            let expected = match axis {
                ErrorAxis::X => (frame.plot_left + frame.plot_right) / 2.0,
                ErrorAxis::Y => (frame.plot_top + frame.plot_bottom) / 2.0,
            };

            assert!((mapped - expected).abs() < 1e-8);
        }
    }
}
