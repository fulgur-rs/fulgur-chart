//! Vega-Lite's defaults for position axes: the scale of continuous ones and the look
//! (Vega's axis config) of all of them.
//!
//! Every quantitative x / y scale is nice, includes zero (`config.scale.zero`), and asks
//! for one tick per 40 px of its view. Binned axes keep the domain of their bins.

use crate::ir::{
    AxisSpec, AxisTickFormat, AxisTitle, AxisTitleAlign, BandPadding, ChartKind, ChartSpec, Color,
    ErrorMarkKind, ErrorMarkOrient, ErrorPosition, ScaleKind, VegaBoxPlotOrient, VegaRulePosition,
    VegaTickPosition, VegaTicks, XPositions,
};
use serde_json::Value;

/// Vega's axis config: `labelFontSize`, `labelPadding`, `tickSize`, `titleFontSize`,
/// and the `gray` of `domainColor` / `tickColor`. Labels and titles are
/// black, titles bold.
const LABEL_FONT_SIZE: f64 = 10.0;
const LABEL_PADDING: f64 = 2.0;
const TICK_SIZE: f64 = 5.0;
const TITLE_FONT_SIZE: f64 = 11.0;
pub(super) const LINE_COLOR: Color = Color {
    r: 0x88,
    g: 0x88,
    b: 0x88,
    a: 1.0,
};
pub(super) const BLACK: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 1.0,
};

/// Give the parsed chart's quantitative axes their default scale, and its continuous axes
/// Vega's tick count. Explicit `scale` properties are applied afterwards.
pub(super) fn apply_axis_defaults(spec: &mut ChartSpec) {
    let (x, y) = quantitative_axes(spec);
    for (axis, quantitative) in [(&mut spec.x_axis, x), (&mut spec.y_axis, y)] {
        if quantitative {
            apply(axis);
        }
    }
    if matches!(spec.x_positions, XPositions::Linear { .. }) {
        // Vega-Lite leaves zero out along the x of a vertical path.
        spec.x_axis.begin_at_zero = false;
    }
    if let ChartKind::ErrorMark(data) = &spec.kind
        && data.kind == ErrorMarkKind::ErrorBand
    {
        // A band is a path along the axis it does not measure.
        match data.orient {
            ErrorMarkOrient::Vertical => spec.x_axis.begin_at_zero = false,
            ErrorMarkOrient::Horizontal => spec.y_axis.begin_at_zero = false,
        }
    }
    let positions = [
        (&mut spec.x_axis, &spec.x_positions),
        (&mut spec.y_axis, &spec.y_positions),
    ];
    for (axis, positions) in positions {
        if axis.time.is_some() || matches!(positions, XPositions::Temporal { .. }) {
            // A time scale is not nice.
            axis.ticks.vega = Some(VegaTicks::default());
        }
    }
}

/// Whether x and y ask for shares. Their axes have percent labels even where an aggregate
/// leaves nothing to stack, so this reads the spec before its aggregates are resolved.
pub(in crate::frontend) fn share_axes(value: &Value) -> [bool; 2] {
    let mark = value.as_object().and_then(super::read_mark_name);
    let stacks = matches!(
        mark,
        Some("bar" | "area" | "point" | "circle" | "square" | "text")
    );
    ["x", "y"].map(|channel| {
        let stack = value.pointer(&format!("/encoding/{channel}/stack"));
        stacks && stack.and_then(Value::as_str) == Some("normalize")
    })
}

/// Give the axes of a Cartesian chart Vega's look. `value` is the unit spec: its bins
/// decide on the grid lines. `axis` properties are applied afterwards.
/// `shares` tells which of x and y show percents ([`share_axes`]).
pub(super) fn apply_axis_look(spec: &mut ChartSpec, value: &Value, shares: [bool; 2]) {
    if !is_cartesian(&spec.kind) {
        return;
    }
    let mark = value.as_object().and_then(super::read_mark_name);
    let rect = mark == Some("rect");
    // These marks stand at points, the other ones fill bands.
    let points = matches!(
        mark,
        Some("area" | "circle" | "errorband" | "line" | "point" | "square" | "text" | "trail")
    );
    let (x, y) = quantitative_axes(spec);
    let temporal_x = matches!(spec.x_positions, XPositions::Temporal { .. });
    let temporal_y = matches!(spec.y_positions, XPositions::Temporal { .. });
    for (channel, axis, continuous, is_share) in [
        ("x", &mut spec.x_axis, x || temporal_x, shares[0]),
        ("y", &mut spec.y_axis, y || temporal_y, shares[1]),
    ] {
        let definition = |channel: &str| {
            value
                .pointer(&format!("/encoding/{channel}"))
                .and_then(Value::as_object)
        };
        let main = definition(channel);
        let property = |key| main.and_then(|main| main.get(key));
        let binned =
            property("bin").is_some_and(|bin| !matches!(bin, Value::Null | Value::Bool(false)));
        if let Some(vega) = axis.ticks.vega.as_mut() {
            vega.binned = main
                .zip(definition(&format!("{channel}2")))
                .is_some_and(|(main, end)| super::bin::is_derived_end(main, end));
        }
        // `config.normalizedNumberFormat`.
        if is_share && axis.ticks.vega.is_some() {
            axis.ticks.format = crate::d3format::NumberFormat::parse(".0%")
                .ok()
                .map(|format| AxisTickFormat {
                    d3: Some(format),
                    ..AxisTickFormat::default()
                });
        }
        let continuous =
            (continuous || axis.time.is_some()) && axis.ticks.point_labels.is_empty() && !binned;
        // By default only continuous, unbinned scales have grid lines.
        if !continuous {
            axis.grid.display = false;
        }
        if points && !continuous && axis.band_padding == BandPadding::default() {
            axis.band_padding = BandPadding::POINT;
        }
        axis.grid.draw_ticks = true;
        // Vega-Lite draws the axes of a heat map over its cells.
        axis.ticks.vega_look_mut().above_marks = rect && !continuous;
        axis.grid.tick_color = Some(LINE_COLOR);
        axis.grid.tick_length = TICK_SIZE;
        axis.border.color = Some(LINE_COLOR);
        axis.ticks.label_font_size = Some(LABEL_FONT_SIZE);
        axis.ticks.label_color = Some(BLACK);
        axis.ticks.label_padding = Some(LABEL_PADDING);
        axis.ticks.vega_guides = true;
        if let Some(title) = axis.title.take() {
            axis.title = Some(AxisTitle {
                color: title.color.or(Some(BLACK)),
                ..axis_title(title.text)
            });
        }
    }
}

/// Vega-Lite writes the x labels of a nominal or ordinal field without a time unit
/// bottom to top (`labelAngle: 270`), and hides none of them. The caller checks the type
/// that the channel declares.
pub(super) fn turn_discrete_x_labels(spec: &mut ChartSpec) {
    let continuous = quantitative_axes(spec).0
        || spec.x_axis.time.is_some()
        || matches!(spec.x_positions, XPositions::Temporal { .. });
    if !is_cartesian(&spec.kind) || (continuous && spec.x_axis.ticks.point_labels.is_empty()) {
        return;
    }
    spec.x_axis.ticks.vega_look_mut().labels.angle = Some(270.0);
}

/// An axis title with Vega's font and spacing.
pub(super) fn axis_title(text: String) -> AxisTitle {
    AxisTitle {
        text,
        color: Some(BLACK),
        font_size: Some(TITLE_FONT_SIZE),
        align: AxisTitleAlign::Center,
        font_family: None,
        font_weight: Some("bold".to_string()),
        font_style: None,
        chartjs: None,
    }
}

/// Whether the categories of a discrete axis stand at points instead of filling bands.
pub(super) fn is_point_scale(axis: &AxisSpec) -> bool {
    axis.ticks
        .vega_band
        .as_deref()
        .map_or(axis.band_padding == BandPadding::POINT, |band| {
            band.options.is_point()
        })
}

pub(super) fn is_cartesian(kind: &ChartKind) -> bool {
    matches!(
        kind,
        ChartKind::Bar { .. }
            | ChartKind::Line { .. }
            | ChartKind::Trail
            | ChartKind::Scatter
            | ChartKind::Bubble
            | ChartKind::Square
            | ChartKind::VegaText(_)
            | ChartKind::VegaImage(_)
            | ChartKind::VegaBoxPlot(_)
            | ChartKind::ErrorMark(_)
            | ChartKind::VegaRule(_)
            | ChartKind::VegaTick(_)
            | ChartKind::VegaRect { .. }
    )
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
        ..VegaTicks::default()
    });
}

/// Whether the x and y channels of a chart are quantitative. Point-like marks may still
/// carry a temporal or discrete axis, which their `AxisSpec` tells apart.
/// Whether the x and y axes of a chart stand for a continuous scale.
pub(super) fn continuous_axes(spec: &ChartSpec) -> (bool, bool) {
    let (x, y) = quantitative_axes(spec);
    let continuous = |axis: &AxisSpec, positions: &XPositions, quantitative: bool| {
        axis.ticks.point_labels.is_empty()
            && (quantitative
                || axis.time.is_some()
                || matches!(positions, XPositions::Temporal { .. }))
    };
    (
        continuous(&spec.x_axis, &spec.x_positions, x),
        continuous(&spec.y_axis, &spec.y_positions, y),
    )
}

/// Whether the x and y axes of a chart stand for a linear scale.
pub(super) fn numeric_axes(spec: &ChartSpec) -> (bool, bool) {
    let (x, y) = quantitative_axes(spec);
    let linear = |axis: &AxisSpec| axis.time.is_none() && axis.ticks.point_labels.is_empty();
    (x && linear(&spec.x_axis), y && linear(&spec.y_axis))
}

fn quantitative_axes(spec: &ChartSpec) -> (bool, bool) {
    match &spec.kind {
        ChartKind::Bar { horizontal, .. } => (*horizontal, !*horizontal),
        ChartKind::Line { .. } | ChartKind::Trail => {
            (matches!(spec.x_positions, XPositions::Linear { .. }), true)
        }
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
        // Bars over time without a record: their other axis is that of their values.
        ChartKind::VegaRule(data) if data.segments.is_empty() => {
            let timed = |positions: &XPositions| matches!(positions, XPositions::Temporal { .. });
            (timed(&spec.y_positions), timed(&spec.x_positions))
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
            let quantitative = |position: VegaTickPosition| {
                matches!(
                    position,
                    VegaTickPosition::Quantitative(_) | VegaTickPosition::Bin(..)
                )
            };
            (
                data.marks.iter().any(|mark| quantitative(mark.x)),
                data.marks.iter().any(|mark| quantitative(mark.y)),
            )
        }
        _ => (false, false),
    }
}
