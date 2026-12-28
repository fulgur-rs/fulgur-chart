//! Vega-Lite's default scale properties for continuous position axes.
//!
//! Every quantitative x / y scale is nice, includes zero (`config.scale.zero`), and asks
//! for one tick per 40 px of its view. Binned axes keep the domain of their bins.

use crate::ir::{
    AxisSpec, ChartKind, ChartSpec, ErrorMarkOrient, ErrorPosition, ScaleKind, VegaBoxPlotOrient,
    VegaRulePosition, VegaTickPosition, VegaTicks,
};

/// Give the parsed chart's quantitative axes their default scale. Explicit `scale`
/// properties are applied afterwards.
pub(super) fn apply_axis_defaults(spec: &mut ChartSpec) {
    let (x, y) = quantitative_axes(&spec.kind);
    for (axis, quantitative) in [(&mut spec.x_axis, x), (&mut spec.y_axis, y)] {
        if quantitative {
            apply(axis);
        }
    }
}

fn apply(axis: &mut AxisSpec) {
    if axis.scale_kind != ScaleKind::Linear
        || axis.time.is_some()
        || !axis.ticks.point_labels.is_empty()
    {
        return;
    }
    // A fixed domain (the bins of a binned channel, a boxplot's `scale.domain`) is
    // neither rounded nor extended to zero.
    let automatic = axis.min.is_none() && axis.max.is_none();
    axis.begin_at_zero = automatic;
    axis.ticks.omit_bound_ticks = true;
    axis.ticks.vega = Some(VegaTicks {
        nice: automatic,
        extent: None,
    });
}

/// Whether the x and y channels of a chart are quantitative. Point-like marks may still
/// carry a temporal or discrete axis, which their `AxisSpec` tells apart.
fn quantitative_axes(kind: &ChartKind) -> (bool, bool) {
    match kind {
        ChartKind::Bar { horizontal, .. } => (*horizontal, !*horizontal),
        ChartKind::Line { .. } | ChartKind::Trail => (false, true),
        ChartKind::Scatter
        | ChartKind::Bubble
        | ChartKind::Square
        | ChartKind::VegaText(_)
        | ChartKind::VegaImage(_) => (true, true),
        ChartKind::VegaBoxPlot(data) => match data.orient {
            VegaBoxPlotOrient::Vertical => (false, true),
            VegaBoxPlotOrient::Horizontal => (true, false),
        },
        ChartKind::ErrorMark(data) => {
            let position = data
                .ranges
                .iter()
                .any(|range| matches!(range.position, ErrorPosition::Quantitative(_)));
            match data.orient {
                ErrorMarkOrient::Vertical => (position, true),
                ErrorMarkOrient::Horizontal => (true, position),
            }
        }
        ChartKind::VegaRule(data) => {
            let quantitative =
                |position: VegaRulePosition| matches!(position, VegaRulePosition::Quantitative(_));
            (
                data.segments
                    .iter()
                    .any(|segment| quantitative(segment.x1) || quantitative(segment.x2)),
                data.segments
                    .iter()
                    .any(|segment| quantitative(segment.y1) || quantitative(segment.y2)),
            )
        }
        ChartKind::VegaTick(data) => {
            let quantitative =
                |position: VegaTickPosition| matches!(position, VegaTickPosition::Quantitative(_));
            (
                data.marks.iter().any(|mark| quantitative(mark.x)),
                data.marks.iter().any(|mark| quantitative(mark.y)),
            )
        }
        _ => (false, false),
    }
}
