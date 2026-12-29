//! Scene layout for Vega-Lite Cartesian `rule` marks.

use crate::guard::{InputLimits, validate_vega_rule};
use crate::ir::{
    ChartKind, ChartSpec, ErrorPosition, VegaBarLook, VegaBarSize, VegaRuleData, VegaRulePosition,
    VegaRuleSegment, VegaRuleShape,
};
use crate::layout::bar::{BarBounds, BarSide};
use crate::layout::error_mark::{self, ErrorAxis, ErrorMarkFrame};
use crate::layout::vega_bar::StackShape;
use crate::scene::{ClipRect, Prim, Scene};
use crate::text::TextMeasurer;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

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
        .filter_map(|position| match position {
            VegaRulePosition::FullAxisStart
            | VegaRulePosition::FullAxisCenter
            | VegaRulePosition::FullAxisEnd => Some(ErrorPosition::FullAxis),
            VegaRulePosition::Baseline | VegaRulePosition::DomainStart => None,
            VegaRulePosition::Category(index) => Some(ErrorPosition::Category(index)),
            VegaRulePosition::Quantitative(value) => Some(ErrorPosition::Quantitative(value)),
            VegaRulePosition::Temporal(millis) => Some(ErrorPosition::Temporal(millis)),
        })
        .collect()
}

/// The start of a domain that does not come from the bars.
fn domain_start(
    axis: &crate::ir::AxisSpec,
    positions: &crate::ir::XPositions,
) -> Option<ErrorPosition> {
    let start = axis.min.filter(|_| axis.max.is_some())?;
    Some(match positions {
        crate::ir::XPositions::Temporal { .. } => ErrorPosition::Temporal(start as i64),
        _ => ErrorPosition::Quantitative(start),
    })
}

pub(crate) fn compute_frame(spec: &ChartSpec, measurer: &TextMeasurer<'_>) -> ErrorMarkFrame {
    let data = rule_data(spec);
    let mut x_positions = axis_positions(data, true);
    let mut y_positions = axis_positions(data, false);
    if data.segments.is_empty() {
        // The scale of other layers still has its axis.
        x_positions.extend(domain_start(&spec.x_axis, &spec.x_positions));
        y_positions.extend(domain_start(&spec.y_axis, &spec.y_positions));
    }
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
) -> Result<Scene, String> {
    let data = rule_data(spec);
    let mut scene = error_mark::build_frame_scene(spec, measurer, frame);
    let mut lines = Vec::with_capacity(data.segments.len());
    let mut bars = Vec::new();
    let mut stacks: HashMap<String, StackShape> = HashMap::new();
    let mut stack_keys = Vec::new();
    for (index, segment) in data.segments.iter().enumerate() {
        if let VegaRuleShape::Rect {
            continuous_size,
            whole_share,
            x_ranged,
            y_ranged,
            x_spacing,
            y_spacing,
        } = data.shape
        {
            let rect_axis = |axis, ranged, spacing| RectAxis {
                axis,
                continuous_size,
                whole_share,
                ranged,
                spacing,
                look: &data.look,
                // The bars stand across their values.
                slot: (data.look.upright == Some(axis == ErrorAxis::X))
                    .then_some(data.slots.as_ref())
                    .flatten()
                    .map(|slots| slots.sides(index)),
            };
            let x = rect_axis(ErrorAxis::X, x_ranged, x_spacing).extent(frame, segment, index)?;
            let y = rect_axis(ErrorAxis::Y, y_ranged, y_spacing).extent(frame, segment, index)?;
            let shape = bar_shape(x, y, &data.look);
            if data.look.rounds_stacks() {
                // The stack is known once all of its bars are. An offset moves only the bars.
                let shape = shape.without_offset(&data.look);
                match stacks.entry(stack_key(data, index)) {
                    Entry::Occupied(mut stack) => stack.get_mut().join(shape),
                    Entry::Vacant(stack) => {
                        stack_keys.push(stack.key().clone());
                        stack.insert(shape);
                    }
                }
            }
            bars.push(shape);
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
        let [x_offset, y_offset, x2_offset, y2_offset] = data.look.offset;
        let (x1, y1) = (x1 + x_offset, y1 + y_offset);
        let (x2, y2) = (x2 + x2_offset, y2 + y2_offset);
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
    let painted: Vec<usize> = if data.paint_order.len() == bars.len() {
        data.paint_order.clone()
    } else {
        (0..bars.len()).collect()
    };
    for index in painted {
        let (Some(&shape), Some(segment)) = (bars.get(index), data.segments.get(index)) else {
            continue;
        };
        let stack = stacks.get(&stack_key(data, index)).copied();
        lines.push(super::vega_bar::primitive(
            shape.bounds,
            stack.unwrap_or(shape),
            &data.look,
            segment.color,
            segment.stroke,
        ));
    }
    let outlines = stack_keys.iter().filter_map(|key| stacks.get(key));
    lines.extend(outlines.filter_map(|stack| super::vega_bar::outline(stack, &data.look)));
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
    Ok(scene)
}

/// The position that the bars of a stack share: the ends they have across their values.
fn stack_key(data: &VegaRuleData, index: usize) -> String {
    let segment = &data.segments[index];
    let slot = data
        .slots
        .as_ref()
        .and_then(|slots| slots.places.get(index));
    match data.look.upright {
        Some(false) => format!("{:?}", (segment.y1, segment.y2, slot)),
        _ => format!("{:?}", (segment.x1, segment.x2, slot)),
    }
}

/// The rectangle between `x` and `y`, each from its first to its second end.
fn bar_shape(x: (f64, f64), y: (f64, f64), look: &VegaBarLook) -> StackShape {
    let bounds = BarBounds {
        x: x.0.min(x.1),
        y: y.0.min(y.1),
        w: (x.1 - x.0).abs(),
        h: (y.1 - y.0).abs(),
    };
    // The first end shows the value of a bar that starts at zero.
    let base = match look.upright {
        None => return StackShape::without_end(bounds),
        Some(true) if y.0 <= y.1 => BarSide::Bottom,
        Some(true) => BarSide::Top,
        Some(false) if x.0 >= x.1 => BarSide::Left,
        Some(false) => BarSide::Right,
    };
    StackShape::of(bounds, base)
}

/// Vega-Lite's `minBandSize`.
const MIN_BIN_SIZE: f64 = 0.25;

/// One axis of a [`VegaRuleShape::Rect`] segment.
struct RectAxis<'a> {
    axis: ErrorAxis,
    continuous_size: f64,
    whole_share: f64,
    ranged: bool,
    /// The gap between bins, on an axis that has them.
    spacing: Option<f64>,
    look: &'a VegaBarLook,
    /// The way from the first end to both sides of a part of the unit
    /// ([`crate::ir::VegaRuleSlots::sides`]).
    slot: Option<(f64, f64)>,
}

impl RectAxis<'_> {
    /// Pixels where the rectangle starts (`x`, `y`) and ends (`x2`, `y2`) on this axis.
    fn extent(
        &self,
        frame: &ErrorMarkFrame,
        segment: &VegaRuleSegment,
        index: usize,
    ) -> Result<(f64, f64), String> {
        let (start, end, side) = match self.axis {
            ErrorAxis::X => (segment.x1, segment.x2, 0),
            ErrorAxis::Y => (segment.y1, segment.y2, 1),
        };
        let (offset, offset2) = (self.look.offset[side], self.look.offset[side + 2]);
        let start_extent = self.position_extent(frame, start, index)?;
        let end_extent = self.position_extent(frame, end, index)?;
        let continuous = matches!(
            start,
            VegaRulePosition::Quantitative(_) | VegaRulePosition::Temporal(_)
        );
        let centered = |center: f64, size: f64| {
            let center = center + offset;
            (center - size / 2.0, center + size / 2.0)
        };
        if matches!(
            start,
            VegaRulePosition::FullAxisStart
                | VegaRulePosition::FullAxisCenter
                | VegaRulePosition::FullAxisEnd
        ) {
            let (low, high) = start_extent;
            let size = match self.look.thickness {
                Some(VegaBarSize::Pixels(size)) => size,
                Some(VegaBarSize::Band(share)) => share * (high - low),
                None if self.whole_share < 1.0 => self.whole_share * (high - low),
                // An offset moves the right or the top side.
                None if self.axis == ErrorAxis::X => return Ok((low, high + offset)),
                None => return Ok((low + offset, high)),
            };
            return Ok(centered((low + high) / 2.0, size));
        }
        if let (Some((first, second)), VegaRulePosition::Temporal(date)) = (self.slot, start) {
            let side = |after: f64| {
                let date = VegaRulePosition::Temporal(date.saturating_add(after.round() as i64));
                Ok::<_, String>(self.position_extent(frame, date, index)?.0)
            };
            let (first, second) = (side(first)?, side(second)?);
            let size = match self.look.thickness {
                Some(size) => super::vega_bar::thickness(size, Some((second - first).abs())),
                None => (second - first).abs().max(MIN_BIN_SIZE),
            };
            return Ok(centered((first + second) / 2.0, size));
        }
        if let (Some((first, second)), VegaRulePosition::Category(_)) = (self.slot, start) {
            let (low, high) = start_extent;
            let side = |share: f64| low + share * (high - low);
            let (first, second) = (side(first), side(second));
            let band = second - first;
            return Ok(match self.look.thickness {
                // Vega-Lite moves the bars of a group by a share of the whole band.
                Some(VegaBarSize::Band(share)) => {
                    let first = first + (1.0 - share) / 2.0 * (high - low);
                    centered(first + share * band / 2.0, share * band)
                }
                Some(size) => {
                    let size = super::vega_bar::thickness(size, Some(band));
                    centered((first + second) / 2.0, size)
                }
                None => centered((first + second) / 2.0, band),
            });
        }
        if let Some(spacing) = self.spacing {
            let (low, high) = (start_extent.0, end_extent.0);
            return Ok(match self.look.thickness {
                Some(VegaBarSize::Pixels(size)) => centered((low + high) / 2.0, size),
                size => {
                    let share = match size {
                        Some(VegaBarSize::Band(share)) => share,
                        _ => 1.0,
                    };
                    let trim = (high - low) * (1.0 - share) / 2.0;
                    // Vega draws `x2` on the first edge of a bin and `x` on the second. Half
                    // a pixel puts them on the pixels of the ticks. The scale's `reverse`
                    // swaps the sides that face each other. A `range` or a domain that
                    // runs the other way does not, so there the gap makes bars overlap.
                    let direction = frame.direction(self.axis);
                    let gap = direction * spacing / 2.0;
                    let (first, second) = (low + trim + 0.5, high - trim + 0.5);
                    // Spacing larger than a bin turns it around. Bins that are hardly wide
                    // get a width instead.
                    let gap = if (high - low).abs() < MIN_BIN_SIZE {
                        ((high - low).abs() - MIN_BIN_SIZE) / 2.0 * direction
                    } else {
                        gap
                    };
                    (first + gap + offset2, second - gap + offset)
                }
            });
        }
        if self.ranged {
            // A band covers the whole of its categories.
            if start_extent.0 == start_extent.1 && end_extent.0 == end_extent.1 {
                return Ok((start_extent.0 + offset, end_extent.0 + offset2));
            }
            return Ok((
                start_extent.0.min(end_extent.0) + offset,
                start_extent.1.max(end_extent.1) + offset2,
            ));
        }
        let (low, high) = (
            start_extent.0.min(end_extent.0),
            start_extent.1.max(end_extent.1),
        );
        let band = (!continuous).then_some(high - low);
        let size = match self.look.thickness {
            Some(size) => super::vega_bar::thickness(size, band),
            None => band.unwrap_or(self.continuous_size),
        };
        Ok(centered((low + high) / 2.0, size))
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
                let half = frame.band_width(self.axis).unwrap_or(0.0) / 2.0;
                (center - half, center + half)
            }
            VegaRulePosition::Baseline
            | VegaRulePosition::DomainStart
            | VegaRulePosition::Quantitative(_)
            | VegaRulePosition::Temporal(_) => {
                let pixel = frame
                    .map_rule_position(self.axis, position)
                    .map_err(|error| format!("rect {index} {:?}: {error}", self.axis))?;
                (pixel, pixel)
            }
        })
    }
}

pub(crate) fn build_checked(
    spec: &ChartSpec,
    measurer: &TextMeasurer<'_>,
    limits: &InputLimits,
) -> Result<Scene, String> {
    validate_vega_rule(spec, limits)?;
    let frame = compute_frame(spec, measurer);
    build_with_frame(spec, measurer, &frame)
}

#[cfg(all(test, feature = "vegalite"))]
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
