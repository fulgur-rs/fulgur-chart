//! Room for axis titles that are longer than the plot they stand beside. Vega sizes a view
//! of a composition by everything drawn around it, long axis titles included.

use super::common;
use super::vega_composition::PlotRect;
use super::vega_frame::{BOLD_WIDTH_RATIO, is_bold};
use crate::ir::{AxisSpec, AxisTitleAlign, ChartSpec, VegaCompositionNode};
use crate::text::TextMeasurer;

/// How far the axis titles of a view reach past the edges of a rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Overhang {
    pub(crate) left: f64,
    pub(crate) top: f64,
    pub(crate) right: f64,
    pub(crate) bottom: f64,
}

impl Overhang {
    pub(crate) fn is_empty(self) -> bool {
        self == Self::default()
    }

    /// The horizontal sides times `x`, and the vertical ones times `y`.
    pub(crate) fn scaled(self, x: f64, y: f64) -> Self {
        Self {
            left: self.left * x,
            top: self.top * y,
            right: self.right * x,
            bottom: self.bottom * y,
        }
    }

    fn merge(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// How far the axis titles in `node` beside the plot area `plot` reach past a cell of
/// `width` × `height`, with the canvas padding around them. Concatenated views have axes
/// of their own, so a concatenation itself has none.
pub(crate) fn overhang(
    node: &VegaCompositionNode,
    plot: PlotRect,
    (width, height): (f64, f64),
    m: &TextMeasurer,
) -> Overhang {
    match node {
        VegaCompositionNode::Unit(leaf) => {
            let spec = &leaf.spec;
            // A rotated title reads bottom to top.
            let (left, right) = beyond(spec, &spec.x_axis, plot.left, plot.right, width, m);
            let (bottom, top) = beyond(
                spec,
                &spec.y_axis,
                height - plot.bottom,
                height - plot.top,
                height,
                m,
            );
            Overhang {
                left,
                top,
                right,
                bottom,
            }
        }
        VegaCompositionNode::Layer(layer) => layer
            .children
            .iter()
            .map(|child| overhang(child, plot, (width, height), m))
            .fold(Overhang::default(), Overhang::merge),
        VegaCompositionNode::HConcat(_) | VegaCompositionNode::VConcat(_) => Overhang::default(),
    }
}

/// How far the title of `axis`, beside a plot from `start` to `end`, reaches past the two
/// ends of a side that is `length` long.
fn beyond(
    spec: &ChartSpec,
    axis: &AxisSpec,
    start: f64,
    end: f64,
    length: f64,
    m: &TextMeasurer,
) -> (f64, f64) {
    let Some(title) = &axis.title else {
        return (0.0, 0.0);
    };
    let bold = if is_bold(title.font_weight.as_deref()) {
        BOLD_WIDTH_RATIO
    } else {
        1.0
    };
    let font = common::axis_title_font(spec, title);
    let text = f64::from(m.width(&title.text, font as f32)) * bold;
    let from = match title.align {
        AxisTitleAlign::Start => start,
        AxisTitleAlign::Center => (start + end - text) / 2.0,
        AxisTitleAlign::End => end - text,
    };
    // A title inside the plot's extent has the room the axes leave it.
    let past = |inside: bool, distance: f64| {
        if inside || !distance.is_finite() {
            0.0
        } else {
            (distance + common::OUTER_PAD).max(0.0)
        }
    };
    (
        past(from >= start, -from),
        past(from + text <= end, from + text - length),
    )
}
