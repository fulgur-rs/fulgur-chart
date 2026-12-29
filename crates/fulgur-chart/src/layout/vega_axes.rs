//! The axes of Vega-Lite views, drawn around the settled plot rectangle whatever the mark
//! is: the grid lines, and the axis itself (tick marks, labels, axis line, title).
//!
//! The layouts of the marks only decide on the scales. [`put_aside`] takes everything an
//! axis draws out of their sight, so they keep no room for it and the frame around the view
//! measures what is drawn here. Positions and distances follow Vega's axis marks
//! (`vega-parser` `guides/axis-*`) and its axis layout (`vega-view-transforms`).

use super::common;
use super::vega_composition::PlotRect;
use super::vega_frame::Bounds;
#[cfg(feature = "vegalite")]
use crate::frontend::vegalite::label_text::{LabelWriter, TickValue};
use crate::ir::{
    AxisSpec, AxisTitle, AxisTitleAlign, ChartKind, ChartSpec, ScaleKind, TextBaseline,
    VegaAxisLook, VegaAxisParts, VegaAxisValue, VegaCompositionNode, VegaLabelFlush,
    VegaLabelOverlap, VegaLayerNode, VegaResolutionMode, VegaTextAlign, VegaTickChange, XPositions,
};
use crate::scale::{NiceTicks, ValueScale};
use crate::scene::{Anchor, Prim, StyledText};
use crate::temporal::{TemporalScale, TemporalTick};
use crate::text::TextMeasurer;
use std::collections::HashMap;

/// Vega moves its axes by half a pixel, which puts lines of 1 px on whole pixels, and does
/// not count the shift as room of the axis (see `vega_frame`).
pub(super) const PIXEL_SHIFT: f64 = 0.5;
/// `config.axisBand.tickOffset`: undoes that shift on band scales.
const BAND_TICK_OFFSET: f64 = -0.5;
/// Vega's line height is the font size and this much more.
pub(super) const TITLE_LINE_GAP: f64 = 2.0;
/// `labelFlush: true`.
const DEFAULT_FLUSH: f64 = 1.0;

/// Whether the axes of a chart are drawn here.
pub(crate) fn applies(spec: &ChartSpec) -> bool {
    match spec.kind {
        ChartKind::VegaRect { .. }
        | ChartKind::VegaRule(_)
        | ChartKind::VegaTick(_)
        | ChartKind::VegaBoxPlot(_)
        | ChartKind::ErrorMark(_) => true,
        ChartKind::Bar { .. }
        | ChartKind::Line { .. }
        | ChartKind::Trail
        | ChartKind::Scatter
        | ChartKind::Bubble
        | ChartKind::Square
        | ChartKind::VegaText(_)
        | ChartKind::VegaImage(_) => spec.x_axis.ticks.vega_guides || spec.y_axis.ticks.vega_guides,
        _ => false,
    }
}

/// Whether [`put_aside`] has work to do.
pub(crate) fn has_axes_in_sight(spec: &ChartSpec) -> bool {
    applies(spec) && spec.x_axis.ticks.vega_parts.is_none()
}

/// Leave the layouts only the scales of a chart's axes. What the axes draw is kept beside
/// them for this module.
pub(crate) fn put_aside(spec: &mut ChartSpec) {
    if !has_axes_in_sight(spec) {
        return;
    }
    for axis in [&mut spec.x_axis, &mut spec.y_axis] {
        axis.ticks.vega_parts = Some(Box::new(VegaAxisParts {
            title: axis.title.take(),
            grid: axis.grid.clone(),
            border: axis.border.clone(),
            hide_labels: axis.ticks.hide_labels,
        }));
        axis.grid.display = false;
        axis.grid.draw_ticks = false;
        axis.border.display = false;
        axis.ticks.hide_labels = true;
    }
}

/// The title of an axis, whether it has been put aside or not.
pub(crate) fn title(axis: &AxisSpec) -> Option<&AxisTitle> {
    match &axis.ticks.vega_parts {
        Some(parts) => parts.title.as_ref(),
        None => axis.title.as_ref(),
    }
}

/// What an axis needs to know about the scale it stands for.
pub(crate) enum AxisScale {
    Categories {
        labels: Vec<String>,
        /// The middle of each band.
        centers: Vec<f64>,
        /// The size of a band; none on a point scale.
        band: f64,
    },
    Continuous {
        ticks: NiceTicks,
        minor: Vec<f64>,
        temporal: Vec<TemporalTick>,
        scale: ValueScale,
    },
}

/// The scales that the axes of a chart stand for. A channel without a scale has none.
pub(crate) struct ViewScales {
    pub(crate) plot: PlotRect,
    pub(crate) x: Option<AxisScale>,
    pub(crate) y: Option<AxisScale>,
}

impl AxisScale {
    pub(crate) fn temporal(ticks: Vec<TemporalTick>, scale: TemporalScale) -> Self {
        Self::Continuous {
            ticks: NiceTicks {
                min: 0.0,
                max: 0.0,
                step: 0.0,
                ticks: ticks.iter().map(|tick| tick.unix_millis as f64).collect(),
                overflow: Default::default(),
            },
            minor: Vec::new(),
            temporal: ticks,
            scale: ValueScale::Temporal(scale),
        }
    }

    /// A discrete scale whose category positions `position` reports as `(center, step)`.
    pub(crate) fn categories(
        labels: &[String],
        padding: crate::ir::BandPadding,
        position: impl Fn(usize) -> (f64, f64),
    ) -> Self {
        let step = position(0).1;
        Self::Categories {
            labels: labels.to_vec(),
            centers: (0..labels.len()).map(|index| position(index).0).collect(),
            band: step * (1.0 - padding.inner),
        }
    }
}

/// Lay out the scales of a chart on its canvas.
pub(crate) fn scales(spec: &ChartSpec, m: &TextMeasurer) -> Option<ViewScales> {
    let rect = |left, top, right, bottom| PlotRect {
        left,
        top,
        right,
        bottom,
    };
    let view = match &spec.kind {
        ChartKind::Bar {
            horizontal: true, ..
        } => super::bar::horizontal_axis_scales(spec, m),
        ChartKind::Bar { .. } | ChartKind::Line { .. } | ChartKind::Trail => common_scales(spec, m),
        ChartKind::Scatter
        | ChartKind::Bubble
        | ChartKind::Square
        | ChartKind::VegaText(_)
        | ChartKind::VegaImage(_) => {
            let layout = super::scatter::compute_scatter_layout(spec, m);
            let point =
                |axis: &AxisSpec, length: f64, scale: ValueScale, ticks, minor, temporal| {
                    let labels = &axis.ticks.point_labels;
                    if labels.is_empty() {
                        return AxisScale::Continuous {
                            ticks,
                            minor,
                            temporal,
                            scale,
                        };
                    }
                    AxisScale::Categories {
                        labels: labels.clone(),
                        centers: (0..labels.len())
                            .map(|index| scale.map(index as f64))
                            .collect(),
                        band: axis.band_padding.position(0, labels.len(), 0.0, length).1
                            * (1.0 - axis.band_padding.inner),
                    }
                };
            ViewScales {
                plot: rect(
                    layout.plot_left,
                    layout.plot_top,
                    layout.plot_right,
                    layout.plot_bottom,
                ),
                x: Some(point(
                    &spec.x_axis,
                    layout.plot_right - layout.plot_left,
                    layout.xs,
                    layout.x_ticks,
                    layout.x_minor_ticks,
                    layout.x_temporal_ticks,
                )),
                y: Some(point(
                    &spec.y_axis,
                    layout.plot_bottom - layout.plot_top,
                    layout.ys,
                    layout.y_ticks,
                    layout.y_minor_ticks,
                    layout.y_temporal_ticks,
                )),
            }
        }
        ChartKind::VegaRect {
            x_labels, y_labels, ..
        } => {
            let (left, top, right, bottom) = super::vega_rect::plot_rect(spec);
            let (x, y) = (spec.x_axis.band_padding, spec.y_axis.band_padding);
            ViewScales {
                plot: rect(left, top, right, bottom),
                x: Some(AxisScale::categories(x_labels, x, |index| {
                    x.position(index, x_labels.len(), left, right)
                })),
                y: Some(AxisScale::categories(y_labels, y, |index| {
                    y.position(index, y_labels.len(), top, bottom)
                })),
            }
        }
        ChartKind::VegaRule(_) => super::vega_rule::compute_frame(spec, m).axis_scales(spec),
        ChartKind::VegaTick(_) => super::vega_tick::compute_frame(spec, m).axis_scales(spec),
        ChartKind::ErrorMark(_) => super::error_mark::compute_frame(spec, m).axis_scales(spec),
        ChartKind::VegaBoxPlot(data) => super::vega_boxplot::axis_scales(spec, data),
        _ => return None,
    };
    Some(view)
}

/// The scales of vertical bars, lines and areas.
fn common_scales(spec: &ChartSpec, m: &TextMeasurer) -> ViewScales {
    let frame = common::compute(spec, m);
    let count = spec.categories.len().max(1);
    let x = match (&spec.x_positions, &frame.xs, frame.x_linear.clone()) {
        (_, _, Some((ticks, scale))) => AxisScale::Continuous {
            ticks,
            minor: Vec::new(),
            temporal: Vec::new(),
            scale: ValueScale::Linear(scale),
        },
        (XPositions::Temporal { .. }, Some(scale), _) => {
            AxisScale::temporal(frame.temporal_ticks.clone(), scale.clone())
        }
        _ if spec.x_axis.offset => {
            let padding = spec.x_axis.band_padding;
            AxisScale::categories(&spec.categories, padding, |index| {
                padding.position(index, count, frame.plot_left, frame.plot_right)
            })
        }
        _ => AxisScale::Categories {
            labels: spec.categories.clone(),
            centers: (0..spec.categories.len())
                .map(|index| common::category_x(spec, &frame, index, count))
                .collect(),
            band: 0.0,
        },
    };
    ViewScales {
        plot: PlotRect {
            left: frame.plot_left,
            top: frame.plot_top,
            right: frame.plot_right,
            bottom: frame.plot_bottom,
        },
        x: Some(x),
        y: Some(AxisScale::Continuous {
            ticks: frame.ticks,
            minor: frame.minor_ticks,
            temporal: frame.y_temporal_ticks,
            scale: frame.ys,
        }),
    }
}

/// One of the axes of a view.
pub(crate) struct ViewAxis<'a> {
    /// The chart whose axis it is: its theme and its axis properties.
    pub(crate) spec: &'a ChartSpec,
    pub(crate) scale: AxisScale,
    /// Along the x or the y channel.
    pub(crate) horizontal: bool,
    /// On the top or right side of the view.
    pub(crate) opposite: bool,
    /// A layer moved the axis to this side. Vega-Lite still aligns turned labels for the
    /// side it was meant for.
    moved: bool,
    pub(crate) grid: bool,
    /// Distance from the view, beyond the `offset` of the axis.
    pub(crate) outwards: f64,
    /// The `range` of the scale across this axis, which its grid covers.
    across: Option<crate::ir::VegaRange>,
}

/// Everything the axes of a view draw, under and over its marks.
#[derive(Default)]
pub(crate) struct DrawnAxes {
    pub(crate) reach: AxisReach,
    /// How many pieces the dash patterns cut the lines into.
    pub(crate) dashes: f64,
    pub(crate) below: Vec<Prim>,
    pub(crate) above: Vec<Prim>,
}

impl DrawnAxes {
    /// Put the marks of the view between its axes.
    pub(crate) fn around(mut self, marks: Vec<Prim>) -> Vec<Prim> {
        self.below.extend(marks);
        self.below.extend(self.above);
        self.below
    }
}

/// The axes of a unit view on the canvas of its chart.
pub(crate) fn unit_axes(spec: &ChartSpec, m: &TextMeasurer) -> DrawnAxes {
    view_axes(spec, m).map_or_else(DrawnAxes::default, |(axes, plot)| draw(&axes, plot, m))
}

/// How far axes reach from each side of their view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct AxisReach {
    pub(crate) left: f64,
    pub(crate) top: f64,
    pub(crate) right: f64,
    pub(crate) bottom: f64,
    /// How far axes with a `range` of their own count as wider and higher than the view.
    pub(crate) beyond: (f64, f64),
}

impl AxisReach {
    /// Vega measures the length of a range, but not where it starts.
    fn add_range(&mut self, axis: &ViewAxis<'_>, plot: PlotRect) {
        if axis.axis().range().is_some() {
            let (start, end) = axis.range(plot);
            if axis.horizontal {
                self.beyond.0 = self.beyond.0.max(end - start - (plot.right - plot.left));
            } else {
                self.beyond.1 = self.beyond.1.max(end - start - (plot.bottom - plot.top));
            }
        }
    }

    fn add(&mut self, axis: &ViewAxis<'_>, reach: f64) {
        let side = match (axis.horizontal, axis.opposite) {
            (true, false) => &mut self.bottom,
            (true, true) => &mut self.top,
            (false, false) => &mut self.left,
            (false, true) => &mut self.right,
        };
        *side = side.max(reach);
    }
}

/// The room that the axes of a unit view take around it.
pub(crate) fn unit_reach(spec: &ChartSpec, m: &TextMeasurer) -> AxisReach {
    let mut reach = AxisReach::default();
    let Some((axes, plot)) = view_axes(spec, m) else {
        return reach;
    };
    for axis in &axes {
        reach.add(axis, axis.reach(plot, m));
        if axis.is_drawn() {
            reach.add_range(axis, plot);
        }
    }
    reach
}

fn view_axes<'a>(spec: &'a ChartSpec, m: &TextMeasurer) -> Option<(Vec<ViewAxis<'a>>, PlotRect)> {
    if !applies(spec) {
        return None;
    }
    let scales = scales(spec, m)?;
    let plot = scales.plot;
    let axes = [(true, scales.x), (false, scales.y)]
        .into_iter()
        .filter_map(|(horizontal, scale)| {
            let axis = ViewAxis {
                spec,
                scale: scale?,
                horizontal,
                opposite: false,
                moved: false,
                grid: true,
                outwards: 0.0,
                across: across(spec, horizontal),
            };
            (!axis.look().absent && !axis.look().disabled).then_some(axis)
        })
        .map(|mut axis| {
            axis.opposite = axis.look().starts_opposite();
            axis
        })
        .collect::<Vec<_>>();
    Some((axes, plot))
}

/// The axes of a layer on its `plot`. `spec_of` prepares the chart of a leaf for its canvas.
pub(crate) fn layer_axes(
    layer: &VegaLayerNode,
    plot: PlotRect,
    m: &TextMeasurer,
    canvas: &impl Fn(&crate::ir::VegaCompositionLeaf) -> ChartSpec,
) -> DrawnAxes {
    let mut drawn = DrawnAxes::default();
    with_layer_axes(layer, plot, m, canvas, |axes| drawn = draw(axes, plot, m));
    drawn
}

/// Pass the axes of a unit view on the canvas of its chart to `each`, with its plot.
pub(super) fn with_unit_axes(
    spec: &ChartSpec,
    m: &TextMeasurer,
    each: impl FnOnce(&[ViewAxis<'_>], PlotRect),
) {
    if let Some((axes, plot)) = view_axes(spec, m) {
        each(&axes, plot);
    }
}

/// Pass the axes of a layer on its `plot` to `each`.
pub(super) fn with_layer_axes(
    layer: &VegaLayerNode,
    plot: PlotRect,
    m: &TextMeasurer,
    canvas: &impl Fn(&crate::ir::VegaCompositionLeaf) -> ChartSpec,
    each: impl FnOnce(&[ViewAxis<'_>]),
) {
    let mut leaves = Vec::new();
    collect_leaves(layer, &mut leaves);
    let owners = [true, false].map(|horizontal| axis_owners(layer, horizontal));
    // Every chart is laid out once, on the plot that all of them share.
    let used: Vec<usize> = (0..leaves.len())
        .filter(|&index| {
            owners.iter().any(|owners| {
                owners
                    .iter()
                    .any(|owner| std::ptr::eq(*owner, leaves[index]))
            })
        })
        .collect();
    let moved = [moved_axes(&owners[0], true), moved_axes(&owners[1], false)];
    let is_moved = |axis: usize, index: usize| {
        let place = owners[axis]
            .iter()
            .position(|owner| std::ptr::eq(*owner, leaves[index]));
        place.is_some_and(|place| moved[axis][place])
    };
    let specs: Vec<(usize, ChartSpec)> = used
        .into_iter()
        .map(|index| {
            let mut spec = canvas(leaves[index]);
            if is_moved(0, index) {
                spec.x_axis.change_sides();
            }
            if is_moved(1, index) {
                spec.y_axis.change_sides();
            }
            (index, spec)
        })
        .collect();
    // The range of the grid lines. A view may have no scale across its axis: then the axis takes
    // that of another view it merges with, even of one without an axis.
    let range_across = |owner, spec: &ChartSpec, horizontal: bool| {
        if has_channel(spec, !horizontal) {
            return across(spec, horizontal);
        }
        let first = view_across(layer, owner, horizontal)?;
        match specs
            .iter()
            .find(|(index, _)| std::ptr::eq(leaves[*index], first))
        {
            Some((_, spec)) => across(spec, horizontal),
            None => across(&canvas(first), horizontal),
        }
    };
    let mut axes: Vec<ViewAxis<'_>> = Vec::new();
    for ((owners, moved), horizontal) in owners.iter().zip(&moved).zip([true, false]) {
        // How far the axes on the default side and on the other one reach.
        let mut reach = [0.0_f64; 2];
        for (order, owner) in owners.iter().enumerate() {
            let Some((_, spec)) = specs
                .iter()
                .find(|(index, _)| std::ptr::eq(leaves[*index], *owner))
            else {
                continue;
            };
            let Some(scales) = scales(spec, m) else {
                continue;
            };
            let from = scales.plot;
            let Some(scale) = (if horizontal { scales.x } else { scales.y }) else {
                continue;
            };
            let mut axis = ViewAxis {
                spec,
                scale: scale.moved(from, plot, horizontal),
                horizontal,
                opposite: false,
                moved: false,
                grid: true,
                outwards: 0.0,
                across: range_across(owner, spec, horizontal),
            };
            if axis.look().disabled {
                // The next ones still are not the first, whose grid shows.
                continue;
            }
            axis.moved = moved[order];
            axis.opposite = axis.look().starts_opposite() != axis.moved;
            axis.grid = order == 0 || axis.look().grid_set;
            if axis.look().offset == 0.0 {
                // Vega-Lite draws the axes of one side over each other. Here each further
                // one moves outwards instead.
                axis.outwards = reach[usize::from(axis.opposite)];
            }
            if owners.len() > 1 {
                let reach = &mut reach[usize::from(axis.opposite)];
                *reach = reach.max(axis_body(&axis, plot, m).reach);
            }
            axes.push(axis);
        }
    }
    each(&axes);
}

fn collect_leaves<'a>(
    layer: &'a VegaLayerNode,
    leaves: &mut Vec<&'a crate::ir::VegaCompositionLeaf>,
) {
    for child in &layer.children {
        match child {
            VegaCompositionNode::Unit(leaf) => leaves.push(leaf),
            VegaCompositionNode::Layer(layer) => collect_leaves(layer, leaves),
            VegaCompositionNode::Concat(_) => {}
        }
    }
}

fn axis_of(spec: &ChartSpec, horizontal: bool) -> &AxisSpec {
    if horizontal {
        &spec.x_axis
    } else {
        &spec.y_axis
    }
}

/// Whether a view has the channel of its `horizontal` or of its vertical axis.
fn has_channel(spec: &ChartSpec, horizontal: bool) -> bool {
    let look = axis_of(spec, horizontal).ticks.vega_look.as_deref();
    applies(spec) && look.is_none_or(|look| !look.absent)
}

/// The views of each child of a layer whose `horizontal` axes are drawn, and whether the
/// children share one axis.
fn axis_groups(
    layer: &VegaLayerNode,
    horizontal: bool,
) -> (Vec<Vec<&crate::ir::VegaCompositionLeaf>>, bool) {
    let groups: Vec<Vec<_>> = layer
        .children
        .iter()
        .map(|child| match child {
            VegaCompositionNode::Unit(leaf) => {
                if has_channel(&leaf.spec, horizontal) {
                    vec![&**leaf]
                } else {
                    Vec::new()
                }
            }
            VegaCompositionNode::Layer(nested) => axis_owners(nested, horizontal),
            VegaCompositionNode::Concat(_) => Vec::new(),
        })
        .collect();
    let mode = if horizontal {
        layer.resolve.x_axis
    } else {
        layer.resolve.y_axis
    };
    let shared = mode == VegaResolutionMode::Shared && groups.iter().all(|group| group.len() <= 1);
    (groups, shared)
}

/// The views of a layer whose `horizontal` axes are drawn: the first one that has the
/// channel when they share the axis, all of them otherwise.
fn axis_owners(layer: &VegaLayerNode, horizontal: bool) -> Vec<&crate::ir::VegaCompositionLeaf> {
    let (groups, shared) = axis_groups(layer, horizontal);
    let disabled = |leaf: &crate::ir::VegaCompositionLeaf| {
        let look = axis_of(&leaf.spec, horizontal).ticks.vega_look.as_deref();
        look.is_some_and(|look| look.disabled)
    };
    let owners = groups.into_iter().flatten();
    if shared {
        owners.take(1).filter(|leaf| !disabled(leaf)).collect()
    } else {
        owners.collect()
    }
}

/// The `horizontal` axes of a layer, each with all views that Vega-Lite merges into it: the
/// axis of a scale of its own still merges with one that the layers around it share.
fn merged_axes(
    layer: &VegaLayerNode,
    horizontal: bool,
) -> Vec<Vec<&crate::ir::VegaCompositionLeaf>> {
    let axes: Vec<Vec<Vec<_>>> = layer
        .children
        .iter()
        .map(|child| match child {
            VegaCompositionNode::Unit(leaf) if has_channel(&leaf.spec, horizontal) => {
                vec![vec![&**leaf]]
            }
            VegaCompositionNode::Layer(nested) => merged_axes(nested, horizontal),
            VegaCompositionNode::Unit(_) | VegaCompositionNode::Concat(_) => Vec::new(),
        })
        .collect();
    if axis_groups(layer, horizontal).1 && axes.iter().all(|axes| axes.len() <= 1) {
        let views: Vec<_> = axes.into_iter().flatten().flatten().collect();
        if views.is_empty() {
            Vec::new()
        } else {
            vec![views]
        }
    } else {
        axes.into_iter().flatten().collect()
    }
}

/// The first view with a scale across the `horizontal` axis of `owner`, among those with the
/// same axis.
fn view_across<'a>(
    layer: &'a VegaLayerNode,
    owner: &crate::ir::VegaCompositionLeaf,
    horizontal: bool,
) -> Option<&'a crate::ir::VegaCompositionLeaf> {
    merged_axes(layer, horizontal)
        .into_iter()
        .find(|views| views.iter().any(|view| std::ptr::eq(*view, owner)))?
        .into_iter()
        .find(|view| has_channel(&view.spec, !horizontal))
}

/// Which of the axes of a layer move to their other side, as Vega-Lite does while there are
/// more on the side they start on.
fn moved_axes(owners: &[&crate::ir::VegaCompositionLeaf], horizontal: bool) -> Vec<bool> {
    let default = VegaAxisLook::default();
    let mut counts = [0usize; 2];
    owners
        .iter()
        .map(|leaf| {
            let look = axis_of(&leaf.spec, horizontal).ticks.vega_look.as_deref();
            let look = look.unwrap_or(&default);
            if look.disabled {
                return false;
            }
            let side = usize::from(look.starts_opposite());
            let moved = look.opposite.is_none() && counts[side] > counts[1 - side];
            counts[side] += 1;
            moved
        })
        .collect()
}

impl AxisScale {
    /// The same scale on another plot rectangle.
    fn moved(self, from: PlotRect, to: PlotRect, horizontal: bool) -> Self {
        let ((a0, a1), (b0, b1)) = if horizontal {
            ((from.left, from.right), (to.left, to.right))
        } else {
            ((from.top, from.bottom), (to.top, to.bottom))
        };
        let factor = if a1 > a0 { (b1 - b0) / (a1 - a0) } else { 1.0 };
        let place = |at: f64| b0 + (at - a0) * factor;
        match self {
            Self::Categories {
                labels,
                centers,
                band,
            } => Self::Categories {
                labels,
                centers: centers.into_iter().map(place).collect(),
                band: band * factor,
            },
            Self::Continuous {
                ticks,
                minor,
                temporal,
                scale,
            } => Self::Continuous {
                ticks,
                minor,
                temporal,
                scale: scale.with_moved_range(place),
            },
        }
    }
}

/// Draw axes in Vega-Lite's order: all grid lines, then the axes themselves.
fn draw(axes: &[ViewAxis<'_>], plot: PlotRect, m: &TextMeasurer) -> DrawnAxes {
    let mut drawn = DrawnAxes::default();
    let mut parts: Vec<(bool, Vec<Prim>)> = axes
        .iter()
        .filter(|axis| axis.grid)
        .map(|axis| (axis.look().above_marks, grid_lines(axis, plot)))
        .collect();
    for axis in axes {
        if !axis.is_drawn() {
            drawn.reach.add(axis, axis.reach(plot, m));
            continue;
        }
        let body = axis_body(axis, plot, m);
        drawn.reach.add(axis, body.reach);
        drawn.reach.add_range(axis, plot);
        parts.push((axis.look().above_marks, body.items));
    }
    for (above, items) in parts {
        drawn.dashes += dash_pieces(&items);
        if above {
            drawn.above.extend(items);
        } else {
            drawn.below.extend(items);
        }
    }
    drawn
}

pub(super) fn dash_pieces(items: &[Prim]) -> f64 {
    let mut pieces = 0.0;
    crate::scene::visit_prims(items, 0.0, 0.0, &mut |prim, _, _| {
        if let Prim::Line {
            x1,
            y1,
            x2,
            y2,
            dash,
            ..
        } = prim
        {
            let period: f64 = dash.iter().sum();
            if period > 0.0 {
                pieces += (x2 - x1).hypot(y2 - y1) / period * dash.len() as f64;
            }
        }
    });
    pieces
}

/// How many of its `values` an axis draws at most.
fn value_count(axis: &AxisSpec, look: &VegaAxisLook, domain: Option<&NiceTicks>) -> f64 {
    let given = look.values.as_ref().map_or(0, Vec::len);
    let count = look.tick_count.unwrap_or(given as f64);
    match (domain, axis.ticks.vega) {
        (Some(ticks), Some(vega)) => {
            let vega = crate::ir::VegaTicks {
                count: Some(count),
                ..vega
            };
            crate::scale::vega_axis_tick_count(ticks, axis.ticks.step_size, vega, false)
        }
        _ => count,
    }
}

/// The ticks that the `values` of a continuous axis leave on it, in ascending order.
pub(crate) fn ticks_of_values(axis: &AxisSpec, domain: &NiceTicks) -> Option<Vec<f64>> {
    let look = axis.ticks.vega_look.as_deref()?;
    let mut ticks: Vec<f64> = look
        .values
        .as_ref()?
        .iter()
        .filter_map(|value| match value {
            VegaAxisValue::Number(value) => Some(*value),
            VegaAxisValue::Category(_) => None,
        })
        .filter(|value| (domain.min..=domain.max).contains(value))
        .collect();
    ticks.sort_by(f64::total_cmp);
    ticks = crate::scale::vega_thinned_ticks(ticks, value_count(axis, look, Some(domain)));
    ticks.dedup();
    Some(ticks)
}

/// A tick of an axis with its position on the canvas.
#[derive(Clone)]
struct Tick {
    at: f64,
    /// The number or the date in milliseconds; a category is its label.
    #[cfg_attr(not(feature = "vegalite"), allow(dead_code))]
    value: f64,
    label: String,
    /// The lines of the label after the first one.
    more: Vec<String>,
    /// How it differs from the other ticks.
    changes: Vec<VegaTickChange>,
}

impl Tick {
    fn new(at: f64, value: f64, label: String) -> Self {
        Self {
            at,
            value,
            label,
            more: Vec::new(),
            changes: Vec::new(),
        }
    }
}

/// Where a tick mark and its grid line stand.
struct Mark {
    at: f64,
    changes: Vec<VegaTickChange>,
}

impl Mark {
    /// The grid line, or the tick mark, which is `line` unless this tick differs.
    fn line(&self, line: &LineLook, is_grid: bool) -> LineLook {
        let mut line = line.clone();
        // A line that is not there takes no room, but one of a transparent color does.
        let mut hidden = false;
        for change in &self.changes {
            match change {
                VegaTickChange::GridColor(color) if is_grid => match color {
                    Some(color) => line.color = *color,
                    None => hidden = true,
                },
                VegaTickChange::GridOpacity(opacity) if is_grid => {
                    line.color = line.color.faded(*opacity);
                    hidden |= *opacity == 0.0;
                }
                VegaTickChange::GridDash(dash) if is_grid => line.dash.clone_from(dash),
                VegaTickChange::GridWidth(width) if is_grid => line.width = *width,
                VegaTickChange::TickColor(color) if !is_grid => match color {
                    Some(color) => line.color = *color,
                    None => hidden = true,
                },
                VegaTickChange::TickOpacity(opacity) if !is_grid => {
                    line.color = line.color.faded(*opacity);
                    hidden |= *opacity == 0.0;
                }
                VegaTickChange::TickDash(dash) if !is_grid => line.dash.clone_from(dash),
                VegaTickChange::TickWidth(width) if !is_grid => line.width = *width,
                _ => {}
            }
        }
        if hidden {
            line.color = line.color.faded(0.0);
            line.width = 0.0;
        }
        line
    }
}

/// The length of the mark of a tick that differs from others by `changes`.
fn tick_length(length: f64, changes: &[VegaTickChange]) -> f64 {
    let own = changes.iter().find_map(|change| match change {
        VegaTickChange::TickSize(size) => Some(*size),
        _ => None,
    });
    own.unwrap_or(length)
}

#[derive(Clone)]
struct LineLook {
    color: crate::ir::Color,
    width: f64,
    dash: Vec<f64>,
}

/// How a tick label looks.
#[derive(Clone)]
struct LabelLook {
    size: f64,
    fill: crate::ir::Color,
    /// The opacity of `fill` without the one of the tick.
    opaque: f32,
    family: Option<String>,
    weight: Option<String>,
    style: Option<String>,
    /// `None` is the default of its place.
    align: Option<VegaTextAlign>,
    baseline: Option<TextBaseline>,
    /// The distance from the tick mark, and along the axis from the tick.
    padding: f64,
    offset: f64,
}

impl LabelLook {
    fn change(&mut self, changes: &[VegaTickChange]) {
        for change in changes {
            match change {
                VegaTickChange::LabelColor(color) => {
                    self.fill = *color;
                    self.opaque = color.a;
                }
                VegaTickChange::LabelOpacity(opacity) => self.fill = self.fill.faded(*opacity),
                VegaTickChange::LabelAlign(align) => self.align = Some(*align),
                VegaTickChange::LabelBaseline(baseline) => self.baseline = Some(*baseline),
                VegaTickChange::LabelFont(family) => self.family = Some(family.clone()),
                VegaTickChange::LabelFontSize(size) => {
                    self.size = size.min(common::MAX_LABEL_FONT_SIZE);
                }
                VegaTickChange::LabelFontStyle(style) => self.style = Some(style.clone()),
                VegaTickChange::LabelFontWeight(weight) => self.weight = Some(weight.clone()),
                VegaTickChange::LabelOffset(offset) => self.offset = *offset,
                VegaTickChange::LabelPadding(padding) => self.padding = *padding,
                _ => {}
            }
        }
    }
}

/// Where the parts of a tick stand.
struct Ticks {
    /// Tick marks and grid lines.
    marks: Vec<Mark>,
    labels: Vec<Tick>,
    /// How far the labels stand from their ticks, besides their offset. The flush of the
    /// outer ones ignores it.
    label_shift: f64,
}

impl ViewAxis<'_> {
    /// How far it reaches from the view. Grid lines alone take its offset along.
    fn reach(&self, plot: PlotRect, m: &TextMeasurer) -> f64 {
        if self.is_drawn() {
            axis_body(self, plot, m).reach
        } else if self.parts().grid.display {
            self.look().offset
        } else {
            0.0
        }
    }

    /// Whether it has more than its grid lines.
    pub(super) fn is_drawn(&self) -> bool {
        !self.look().grid_only
    }

    fn axis(&self) -> &AxisSpec {
        axis_of(self.spec, self.horizontal)
    }

    fn look(&self) -> std::borrow::Cow<'_, VegaAxisLook> {
        match self.axis().ticks.vega_look.as_deref() {
            Some(look) => std::borrow::Cow::Borrowed(look),
            None => std::borrow::Cow::Owned(VegaAxisLook::default()),
        }
    }

    fn parts(&self) -> std::borrow::Cow<'_, VegaAxisParts> {
        let axis = self.axis();
        match axis.ticks.vega_parts.as_deref() {
            Some(parts) => std::borrow::Cow::Borrowed(parts),
            None => std::borrow::Cow::Owned(VegaAxisParts {
                title: axis.title.clone(),
                grid: axis.grid.clone(),
                border: axis.border.clone(),
                hide_labels: axis.ticks.hide_labels,
            }),
        }
    }

    /// The two ends of the axis on the canvas: left and right, or top and bottom.
    fn range(&self, plot: PlotRect) -> (f64, f64) {
        let (start, end) = if self.horizontal {
            (plot.left, plot.right)
        } else {
            (plot.top, plot.bottom)
        };
        match self.axis().range() {
            Some(range) => {
                let (first, last) = range.ends(end - start);
                (start + first.min(last), start + first.max(last))
            }
            None => (start, end),
        }
    }

    fn ticks(&self, plot: PlotRect) -> Ticks {
        let look = self.look();
        let (start, end) = self.range(plot);
        let domain = match &self.scale {
            AxisScale::Continuous { ticks, .. } => Some(ticks),
            AxisScale::Categories { .. } => None,
        };
        let mut ticks = match &self.scale {
            AxisScale::Categories {
                labels, centers, ..
            } => match &look.values {
                None => labels
                    .iter()
                    .zip(centers)
                    .map(|(label, &at)| Tick::new(at, f64::NAN, label.clone()))
                    .collect(),
                Some(values) => {
                    let positions: HashMap<&str, f64> = labels
                        .iter()
                        .map(String::as_str)
                        .zip(centers.iter().copied())
                        .collect();
                    values
                        .iter()
                        .filter_map(|value| {
                            let VegaAxisValue::Category(name) = value else {
                                return None;
                            };
                            let at = *positions.get(name.as_str())?;
                            Some(Tick::new(at, f64::NAN, name.clone()))
                        })
                        .collect()
                }
            },
            AxisScale::Continuous {
                ticks,
                minor,
                temporal,
                scale,
            } => {
                let axis = self.axis();
                let mut placed: Vec<Tick> = match &look.values {
                    None => ticks
                        .ticks
                        .iter()
                        .enumerate()
                        .map(|(index, &tick)| {
                            let label = temporal.get(index).map_or_else(
                                || {
                                    common::axis_temporal_tick_label(
                                        axis, ticks, temporal, index, tick,
                                    )
                                },
                                |tick| tick.label.clone(),
                            );
                            Tick::new(scale.map(tick), tick, label)
                        })
                        .collect(),
                    Some(values) => values
                        .iter()
                        .filter_map(|value| match value {
                            VegaAxisValue::Number(value) => Some(*value),
                            VegaAxisValue::Category(_) => None,
                        })
                        .map(|value| {
                            let label = if matches!(scale, ValueScale::Temporal(_)) {
                                crate::temporal::tick_label(value as i64)
                            } else {
                                crate::scale::vega_log_label(ticks, &axis.ticks, value, true)
                                    .unwrap_or_else(|| common::format_axis_tick(axis, ticks, value))
                            };
                            Tick::new(scale.map_unfloored(value), value, label)
                        })
                        // Vega leaves out values beyond the scale.
                        .filter(|tick| tick.at >= start - 1.0 && tick.at <= end + 1.0)
                        .collect(),
                };
                if look.values.is_none() {
                    let minor = minor.iter();
                    placed
                        .extend(minor.map(|&tick| Tick::new(scale.map(tick), tick, String::new())));
                }
                placed
            }
        };
        ticks.retain(|tick| tick.at.is_finite());
        if domain.is_none() {
            // Charts with points number their rows upwards, Vega counts them from the top.
            ticks.sort_by(|a, b| a.at.total_cmp(&b.at));
        }
        if look.values.is_some() {
            if !self.horizontal && matches!(self.scale, AxisScale::Continuous { .. }) {
                ticks.sort_by(|a, b| b.at.total_cmp(&a.at));
            } else {
                ticks.sort_by(|a, b| a.at.total_cmp(&b.at));
            }
            let count = match &self.scale {
                AxisScale::Continuous {
                    scale: ValueScale::Temporal(scale),
                    ..
                } => {
                    let count = value_count(self.axis(), &look, None);
                    let vega = self.axis().ticks.vega.unwrap_or_default();
                    match vega.every {
                        Some(_) => f64::INFINITY,
                        None => crate::scale::vega_time_tick_count(count, scale.domain(), vega),
                    }
                }
                _ => value_count(self.axis(), &look, domain),
            };
            ticks = crate::scale::vega_thinned_ticks(ticks, count);
            // Vega joins the ticks by their value, so that equal ones are drawn once.
            ticks.dedup_by(|a, b| a.at == b.at && a.label == b.label);
        }
        // Tick marks stand on whole pixels, which the shift then puts lines of 1 px on.
        let round = |at: f64| start + (at - start + 0.5).floor();
        if domain.is_some()
            && look.values.is_none()
            && self
                .axis()
                .ticks
                .vega_scale
                .as_ref()
                .is_some_and(|scale| scale.descending)
        {
            // Vega starts at the first value of the domain, also when it drops labels.
            ticks.reverse();
        }
        #[cfg_attr(not(feature = "vegalite"), allow(unused_mut))]
        let mut extra = Vec::new();
        // Only the Vega-Lite frontend sets the text, and its expressions run there.
        #[cfg(feature = "vegalite")]
        if let Some(text) = &look.labels.text {
            let writer = LabelWriter::new(text);
            let temporal = matches!(
                &self.scale,
                AxisScale::Continuous {
                    scale: ValueScale::Temporal(_),
                    ..
                }
            );
            let last = ticks.len().saturating_sub(1).max(1) as f64;
            for (index, tick) in ticks.iter_mut().enumerate() {
                let label = std::mem::take(&mut tick.label);
                let name = label.clone();
                let value = match domain {
                    None => TickValue::Category(&name),
                    Some(_) if temporal => TickValue::Date(tick.value as i64),
                    Some(_) => TickValue::Number(tick.value),
                };
                let index = index as f64 / last;
                let label = writer.formatted(value, label);
                tick.changes = writer.changes(value, &label, index);
                let mut lines = writer.write(value, label, index).into_iter();
                tick.label = lines.next().unwrap_or_default();
                tick.more = lines.collect();
            }
            extra = writer.changes(TickValue::Extra, "", -1.0);
        }
        let band = match &self.scale {
            // Vega-Lite turns a point scale with a `tickBand` into bands without gaps.
            AxisScale::Categories { band, labels, .. }
                if *band == 0.0 && look.tick_extent.is_some() =>
            {
                (end - start) / labels.len().max(1) as f64
            }
            AxisScale::Categories { band, .. } => *band,
            AxisScale::Continuous { .. } => 0.0,
        };
        let extent = look.tick_extent == Some(true);
        let default_offset = if band > 0.0 { BAND_TICK_OFFSET } else { 0.0 };
        let offset = if extent {
            0.0
        } else {
            look.tick_offset.unwrap_or(default_offset)
        };
        let marks = if extent {
            // At the end of every band, and at the start of the first one.
            let first = ticks.first().map(|tick| Mark {
                at: round(tick.at - band / 2.0),
                changes: extra,
            });
            let others = ticks.iter().map(|tick| Mark {
                at: round(tick.at + band / 2.0),
                changes: tick.changes.clone(),
            });
            first.into_iter().chain(others).collect()
        } else {
            let position = if look.tick_extent.is_some() {
                0.5
            } else {
                look.band_position
            };
            let shift = band * (position - 0.5) + offset;
            ticks
                .iter()
                .map(|tick| Mark {
                    at: round(tick.at + shift),
                    changes: tick.changes.clone(),
                })
                .collect()
        };
        Ticks {
            marks,
            labels: ticks,
            label_shift: offset,
        }
    }
}

fn shifted(children: Vec<Prim>) -> Option<Prim> {
    (!children.is_empty()).then_some(Prim::Group {
        translate_x: PIXEL_SHIFT,
        translate_y: PIXEL_SHIFT,
        clip: None,
        children,
    })
}

fn line(
    (x1, y1): (f64, f64),
    (x2, y2): (f64, f64),
    stroke: crate::ir::Color,
    stroke_width: f64,
    dash: &[f64],
) -> Prim {
    Prim::Line {
        x1,
        y1,
        x2,
        y2,
        stroke,
        stroke_width,
        dash: dash.to_vec(),
    }
}

/// The `range` of the scale across the `horizontal` or the vertical axis of a view.
fn across(spec: &ChartSpec, horizontal: bool) -> Option<crate::ir::VegaRange> {
    let axis = if horizontal {
        &spec.y_axis
    } else {
        &spec.x_axis
    };
    axis.range().filter(|range| !range.pixels)
}

/// The grid lines of an axis across the view.
pub(crate) fn grid_lines(axis: &ViewAxis<'_>, plot: PlotRect) -> Vec<Prim> {
    let parts = axis.parts();
    let grid = &parts.grid;
    if !grid.display {
        return Vec::new();
    }
    let look = axis.look();
    let plain = LineLook {
        color: grid.color.unwrap_or(axis.spec.theme.grid_color),
        width: grid.line_width,
        dash: look.grid_dash.clone(),
    };
    let away = if axis.horizontal == axis.opposite {
        -look.grid_offset
    } else {
        look.grid_offset
    };
    // Vega measures the range of the other scale from the side of the axis.
    let (near, extent) = if axis.horizontal {
        (plot.top, plot.bottom - plot.top)
    } else {
        (plot.left, plot.right - plot.left)
    };
    let (from, to) = match axis.across {
        Some(range) => {
            let (first, last) = range.ends(extent);
            if axis.horizontal == axis.opposite {
                (near + first, near + last)
            } else {
                (near + extent - first, near + extent - last)
            }
        }
        None => (near, near + extent),
    };
    let lines = axis
        .ticks(plot)
        .marks
        .into_iter()
        .map(|mark| {
            let at = mark.at;
            let own = mark.line(&plain, true);
            let (start, end) = if axis.horizontal {
                ((at, from + away), (at, to + away))
            } else {
                ((from + away, at), (to + away, at))
            };
            line(start, end, own.color, own.width, &own.dash)
        })
        .collect();
    let shifted = shifted(lines);
    if from == near && to == near + extent {
        return shifted.into_iter().collect();
    }
    // These lines may leave the view: say that they are a grid, see `vega_frame::is_grid`.
    shifted
        .map(|lines| match lines {
            Prim::Group {
                translate_x,
                translate_y,
                clip,
                children,
            } => Prim::Group {
                translate_x,
                translate_y,
                clip,
                children: vec![Prim::Group {
                    translate_x: 0.0,
                    translate_y: 0.0,
                    clip: None,
                    children,
                }],
            },
            lines => lines,
        })
        .into_iter()
        .collect()
}

/// An axis without its grid lines.
pub(crate) struct AxisBody {
    pub(crate) items: Vec<Prim>,
    /// How far it reaches from the view.
    pub(crate) reach: f64,
}

/// The tick marks, labels, axis line and title of an axis beside a view of the size of
/// `plot`, whether anything is drawn in the view or not.
pub(crate) fn axis_body(axis: &ViewAxis<'_>, plot: PlotRect, m: &TextMeasurer) -> AxisBody {
    let look = axis.look();
    let parts = axis.parts();
    let options = axis.axis();
    let theme = &axis.spec.theme;
    let horizontal = axis.horizontal;
    // The axis line, and the direction away from the view.
    let (edge, out) = match (horizontal, axis.opposite) {
        (true, false) => (plot.bottom, 1.0),
        (true, true) => (plot.top, -1.0),
        (false, false) => (plot.left, -1.0),
        (false, true) => (plot.right, 1.0),
    };
    let distance = look.offset + axis.outwards;
    let base = edge + out * distance;
    let point = |along: f64, across: f64| {
        let along = along + look.position;
        if horizontal {
            (along, base + out * across)
        } else {
            (base + out * across, along)
        }
    };
    // How far a box reaches away from the axis line.
    let reach = |bounds: Bounds| match (horizontal, axis.opposite) {
        (true, false) => bounds.bottom - base,
        (true, true) => base - bounds.top,
        (false, false) => base - bounds.left,
        (false, true) => bounds.right - base,
    };
    let ticks = axis.ticks(plot);
    let range = axis.range(plot);

    let mut extent = 0.0_f64;
    let mut marks = Vec::new();
    let grid = &parts.grid;
    let tick_size = if grid.draws_tick_marks() {
        grid.tick_length
    } else {
        0.0
    };
    if grid.draws_tick_marks() {
        let plain = LineLook {
            color: grid.resolved_tick_color(theme.grid_color),
            width: grid.resolved_tick_width(),
            dash: look.tick_dash.clone(),
        };
        for mark in &ticks.marks {
            let own = mark.line(&plain, false);
            let size = tick_length(tick_size, &mark.changes);
            marks.push(line(
                point(mark.at, 0.0),
                point(mark.at, size),
                own.color,
                own.width,
                &own.dash,
            ));
            extent = extent.max(size + own.width / 2.0);
        }
    }
    if !parts.hide_labels {
        let fill = common::tick_label_ink(axis.spec, options);
        let plain = LabelLook {
            size: common::tick_label_font(axis.spec, options),
            fill,
            opaque: fill.a,
            family: options.ticks.label_font_family.clone(),
            weight: options.ticks.label_font_weight.clone(),
            style: options.ticks.label_font_style.clone(),
            align: None,
            baseline: None,
            padding: options.ticks.label_padding.unwrap_or(0.0),
            offset: look.labels.offset,
        };
        let labels = place_labels(axis, plain, ticks.labels, range, m, |tick, label| {
            let size = if grid.draws_tick_marks() {
                tick_length(tick_size, &tick.changes)
            } else {
                0.0
            };
            let along = tick.at + (ticks.label_shift + label.offset);
            point(along, size + label.padding)
        });
        for label in labels {
            extent = extent.max(reach(label.bounds));
            for text in label.texts.iter().filter(|text| !text.content.is_empty()) {
                let own = &label.look;
                marks.push(common::styled_text(
                    placed_text(text, own.size, own.fill),
                    own.family.as_ref(),
                    own.weight.as_ref(),
                    own.style.as_ref(),
                ));
            }
        }
    }
    let mut items: Vec<Prim> = shifted(marks).into_iter().collect();
    let border = &parts.border;
    if border.display {
        let shift = |(x, y): (f64, f64)| (x + PIXEL_SHIFT, y + PIXEL_SHIFT);
        let (start, end) = if horizontal {
            range
        } else {
            (range.1, range.0)
        };
        items.push(line(
            shift(point(start, 0.0)),
            shift(point(end, 0.0)),
            border.color.unwrap_or(theme.text_color),
            border.width,
            &border.dash,
        ));
        extent = extent.max(border.width / 2.0 + out * PIXEL_SHIFT);
    }
    // `minExtent` and `maxExtent` place the title, not the labels.
    let extent = extent.min(look.max_extent).max(look.min_extent);
    let mut farthest = extent;
    if let Some(title) = &parts.title {
        let size = common::axis_title_font(axis.spec, title);
        let fill = title.color.unwrap_or(theme.text_color);
        let mut lines = Vec::new();
        let (texts, bounds) = place_title(axis, title, extent, range, m, &point);
        farthest = farthest.max(reach(bounds));
        let several = texts.len() > 1;
        let mut block = Vec::with_capacity(texts.len());
        for text in texts {
            let (x, y) = text.baseline_point(size);
            block.push(Prim::StyledText(Box::new(StyledText {
                x,
                y,
                size,
                anchor: text.anchor,
                fill,
                content: text.content,
                rotate_deg: rotation(text.angle),
                baseline: TextBaseline::Alphabetic,
                font_family: title.font_family.clone(),
                font_weight: title.font_weight.clone(),
                font_style: title.font_style.clone(),
                stroke: None,
                shadow: None,
            })));
        }
        // The lines of a title take the room of one box.
        if several {
            lines.push(Prim::Group {
                translate_x: 0.0,
                translate_y: 0.0,
                clip: None,
                children: block,
            });
        } else {
            lines.extend(block);
        }
        items.extend(shifted(lines));
    }
    AxisBody {
        items,
        reach: distance + farthest,
    }
}

/// A line of text with Vega's alignment around its point.
pub(super) struct PlacedText {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) anchor: Anchor,
    pub(super) baseline: TextBaseline,
    /// Degrees from 0 up to 360.
    pub(super) angle: f64,
    pub(super) content: String,
}

impl PlacedText {
    /// The point of the alphabetic baseline, which every renderer agrees on.
    pub(super) fn baseline_point(&self, size: f64) -> (f64, f64) {
        let shift = super::vega_frame::baseline_shift(self.baseline, size);
        let (sin, cos) = super::vega_frame::sin_cos(self.angle);
        (self.x - shift * sin, self.y + shift * cos)
    }
}

fn placed_text(text: &PlacedText, size: f64, fill: crate::ir::Color) -> Prim {
    let (x, y) = text.baseline_point(size);
    Prim::Text {
        x,
        y,
        size,
        anchor: text.anchor,
        fill,
        content: text.content.clone(),
        rotate_deg: rotation(text.angle),
    }
}

/// The rotation of a text primitive: none for a horizontal line, and -90 for 270 degrees.
pub(super) fn rotation(angle: f64) -> Option<f64> {
    match angle {
        0.0 => None,
        angle if angle > 180.0 => Some(angle - 360.0),
        angle => Some(angle),
    }
}

pub(super) fn anchor_of(align: VegaTextAlign) -> Anchor {
    match align {
        VegaTextAlign::Left => Anchor::Start,
        VegaTextAlign::Center => Anchor::Middle,
        VegaTextAlign::Right => Anchor::End,
    }
}

struct PlacedLabel {
    /// One for each line.
    texts: Vec<PlacedText>,
    bounds: Bounds,
    look: LabelLook,
}

/// The labels of an axis that show, from where `point` puts them on the canvas. They look
/// like `plain` unless their tick differs.
fn place_labels(
    axis: &ViewAxis<'_>,
    plain: LabelLook,
    ticks: Vec<Tick>,
    range: (f64, f64),
    m: &TextMeasurer,
    point: impl Fn(&Tick, &LabelLook) -> (f64, f64),
) -> Vec<PlacedLabel> {
    let axis_look = axis.look();
    let look = &axis_look.labels;
    let horizontal = axis.horizontal;
    let options = &axis.axis().ticks;
    let continuous = matches!(axis.scale, AxisScale::Continuous { .. });
    let flush = match look.flush {
        Some(VegaLabelFlush::Off) => None,
        Some(VegaLabelFlush::Within(distance)) => Some(distance),
        None => (horizontal && continuous).then_some(DEFAULT_FLUSH),
    };
    // Vega-Lite chooses for turned labels before a layer moves the axis, Vega for others.
    let meant = match look.angle {
        Some(_) => look.opposite.unwrap_or(axis.opposite != axis.moved),
        None => axis.opposite,
    };
    let align = look
        .align
        .or_else(|| default_align(look.angle, horizontal, meant));
    let baseline = look
        .baseline
        .or_else(|| default_baseline(look.angle, horizontal, meant));
    // -1 at the start of the axis, 1 at its end.
    let end_of = |at: f64| {
        let Some(distance) = flush else { return 0 };
        let (from_start, from_end) = ((at - range.0).abs(), (range.1 - at).abs());
        if from_start < from_end && from_start <= distance {
            -1
        } else if from_end <= distance {
            1
        } else {
            0
        }
    };
    let mut labels: Vec<PlacedLabel> = ticks
        .into_iter()
        .map(|tick| {
            let end = end_of(tick.at);
            let mut own = plain.clone();
            own.change(&tick.changes);
            let font = own.size;
            let (mut x, mut y) = point(&tick, &own);
            let flushed = f64::from(end) * look.flush_offset;
            if horizontal && look.align.is_none() {
                x += flushed;
            } else if !horizontal && look.baseline.is_none() {
                y += flushed;
            }
            let anchor = own.align.or(align).map_or(
                match end {
                    _ if !horizontal => Anchor::Middle,
                    -1 => Anchor::Start,
                    1 => Anchor::End,
                    _ => Anchor::Middle,
                },
                anchor_of,
            );
            let baseline = own.baseline.or(baseline).unwrap_or(match end {
                -1 => TextBaseline::Top,
                1 => TextBaseline::Bottom,
                _ => TextBaseline::Middle,
            });
            let angle = look.angle.unwrap_or(0.0);
            let (sin, cos) = super::vega_frame::sin_cos(angle);
            let lines = std::iter::once(&tick.label).chain(&tick.more);
            let texts: Vec<PlacedText> = lines
                .enumerate()
                .map(|(index, line)| {
                    let down = index as f64 * (font + TITLE_LINE_GAP);
                    PlacedText {
                        x: x - down * sin,
                        y: y + down * cos,
                        anchor,
                        baseline,
                        angle,
                        content: super::vega_text::truncate_to(line, look.limit, None, font, m),
                    }
                })
                .collect();
            let widths = texts
                .iter()
                .map(|text| f64::from(m.width(&text.content, font as f32)));
            let width = widths.fold(0.0, f64::max);
            let height = font + tick.more.len() as f64 * (font + TITLE_LINE_GAP);
            let bounds = super::vega_frame::text_block_bounds(
                (x, y),
                font,
                anchor,
                baseline,
                (width, height),
                angle,
            );
            PlacedLabel {
                texts,
                bounds,
                look: own,
            }
        })
        .collect();
    let overlap = look.overlap.unwrap_or(match continuous {
        true if options.vega.is_none() && axis.axis().scale_kind != ScaleKind::Logarithmic => {
            VegaLabelOverlap::Off
        }
        true if axis.axis().scale_kind == ScaleKind::Logarithmic
            || options.vega.is_some_and(|vega| {
                use crate::ir::VegaScaleCurve;
                matches!(
                    vega.curve,
                    VegaScaleCurve::Log { .. } | VegaScaleCurve::Symlog(_)
                )
            }) =>
        {
            VegaLabelOverlap::Greedy
        }
        true => VegaLabelOverlap::Parity,
        false => VegaLabelOverlap::Off,
    });
    let bounds: Vec<Bounds> = labels.iter().map(|label| label.bounds).collect();
    if overlap != VegaLabelOverlap::Off {
        // Vega hides labels by the opacity that a condition sets, and resets it first.
        for label in &mut labels {
            label.look.fill.a = label.look.opaque;
        }
    }
    let mut shown = visible(&bounds, overlap, look.separation);
    // Vega drops labels out of bounds only while it looks for overlaps.
    if let Some(bound) = look.bound.filter(|_| overlap != VegaLabelOverlap::Off) {
        let position = axis.look().position;
        for (shown, label) in shown.iter_mut().zip(&bounds) {
            let (start, end) = if horizontal {
                (label.left, label.right)
            } else {
                (label.top, label.bottom)
            };
            // Vega compares them before `position` moves the axis.
            let range = (range.0 + position, range.1 + position);
            *shown &= start >= range.0 - bound && end <= range.1 + bound;
        }
    }
    labels
        .into_iter()
        .zip(shown)
        .filter_map(|(label, shown)| shown.then_some(label))
        .collect()
}

/// Vega-Lite's `defaultLabelAlign`. `None` leaves it to the flush.
pub(super) fn default_align(
    angle: Option<f64>,
    horizontal: bool,
    opposite: bool,
) -> Option<VegaTextAlign> {
    let Some(angle) = angle else {
        return match (horizontal, opposite) {
            (true, _) => None,
            (false, false) => Some(VegaTextAlign::Right),
            (false, true) => Some(VegaTextAlign::Left),
        };
    };
    let start = if horizontal { 0.0 } else { 90.0 };
    if (angle + start) % 180.0 == 0.0 {
        return (!horizontal).then_some(VegaTextAlign::Center);
    }
    if (start < angle && angle < 180.0 + start) != opposite {
        Some(VegaTextAlign::Left)
    } else {
        Some(VegaTextAlign::Right)
    }
}

/// Vega-Lite's `defaultLabelBaseline`. `None` leaves it to the flush.
pub(super) fn default_baseline(
    angle: Option<f64>,
    horizontal: bool,
    opposite: bool,
) -> Option<TextBaseline> {
    let side = |bottom: bool| {
        Some(if bottom {
            TextBaseline::Bottom
        } else {
            TextBaseline::Top
        })
    };
    let Some(angle) = angle else {
        return if horizontal { side(opposite) } else { None };
    };
    let level = angle <= 45.0 || 315.0 <= angle;
    if horizontal {
        let upright = (45.0 < angle && angle < 135.0) || (225.0 < angle && angle < 315.0);
        if upright {
            Some(TextBaseline::Middle)
        } else {
            side(level == opposite)
        }
    } else if level || (135.0..=225.0).contains(&angle) {
        None
    } else {
        let down = (45.0..=135.0).contains(&angle);
        side(down == opposite)
    }
}

/// Vega's label overlap removal (`Overlap`): which of the boxes stay. At least two do.
fn visible(boxes: &[Bounds], method: VegaLabelOverlap, separation: f64) -> Vec<bool> {
    if method == VegaLabelOverlap::Off {
        return vec![true; boxes.len()];
    }
    let near = |a: usize, b: usize| {
        let (a, b) = (boxes[a], boxes[b]);
        separation
            > (b.left - a.right)
                .max(a.left - b.right)
                .max(b.top - a.bottom)
                .max(a.top - b.bottom)
    };
    // Vega skips labels without content.
    let labels: Vec<usize> = (0..boxes.len())
        .filter(|&index| {
            let label = boxes[index];
            label.right - label.left > 1.0 && label.bottom - label.top > 1.0
        })
        .collect();
    if labels.is_empty() {
        return vec![true; boxes.len()];
    }
    let mut kept = labels.clone();
    while kept.len() >= 3 && kept.windows(2).any(|pair| near(pair[0], pair[1])) {
        if method == VegaLabelOverlap::Greedy {
            let mut last: Option<usize> = None;
            kept.retain(|&index| {
                let keep = last.is_none_or(|last| !near(last, index));
                if keep {
                    last = Some(index);
                }
                keep
            });
        } else {
            kept = kept.into_iter().step_by(2).collect();
        }
    }
    if let Some(&last) = labels.last()
        && kept.len() < 3
        && kept.last() != Some(&last)
    {
        if kept.len() > 1 {
            kept.pop();
        }
        kept.push(last);
    }
    let mut shown = vec![false; boxes.len()];
    for index in kept {
        shown[index] = true;
    }
    shown
}

/// Place the lines of the title of an axis whose labels reach `extent` from the axis line.
fn place_title(
    axis: &ViewAxis<'_>,
    title: &AxisTitle,
    extent: f64,
    range: (f64, f64),
    m: &TextMeasurer,
    point: &impl Fn(f64, f64) -> (f64, f64),
) -> (Vec<PlacedText>, Bounds) {
    let look = axis.look();
    let look = &look.title;
    let horizontal = axis.horizontal;
    // A title beside the view reads along the y axis from its start at the bottom.
    // Categories run downwards, though.
    let (start, end) = if horizontal || matches!(axis.scale, AxisScale::Categories { .. }) {
        range
    } else {
        (range.1, range.0)
    };
    let (along, align) = match title.align {
        AxisTitleAlign::Start => (start, VegaTextAlign::Left),
        AxisTitleAlign::Center => ((start + end) / 2.0, VegaTextAlign::Center),
        AxisTitleAlign::End => (end, VegaTextAlign::Right),
    };
    let size = common::axis_title_font(axis.spec, title);
    let line_height = size + TITLE_LINE_GAP;
    let lines: Vec<&str> = title.text.split('\n').collect();
    // The last line is the nearest one, except below the view.
    let lead = if horizontal && !axis.opposite {
        0.0
    } else {
        (lines.len() - 1) as f64 * line_height
    };
    let (mut x, mut y) = point(along, extent + look.padding + lead);
    let origin = point(range.0, 0.0);
    let (origin_x, origin_y) = if horizontal {
        origin
    } else {
        (origin.0, range.0 + axis.look().position)
    };
    if let Some(title_x) = look.x {
        x = origin_x + title_x;
    }
    if let Some(title_y) = look.y {
        y = origin_y + title_y;
    }
    let angle = look.angle.unwrap_or(match (horizontal, axis.opposite) {
        (true, _) => 0.0,
        (false, false) => 270.0,
        (false, true) => 90.0,
    });
    let baseline = look.baseline.unwrap_or(if horizontal && !axis.opposite {
        TextBaseline::Top
    } else {
        TextBaseline::Bottom
    });
    let limit = look.limit.unwrap_or(0.0);
    let (sin, cos) = super::vega_frame::sin_cos(angle);
    let anchor = anchor_of(look.align.unwrap_or(align));
    let place = |(index, line): (usize, &&str)| {
        let down = index as f64 * line_height;
        PlacedText {
            x: x - down * sin,
            y: y + down * cos,
            anchor,
            baseline,
            angle,
            content: super::vega_text::truncate_to(line, limit, None, size, m),
        }
    };
    let texts: Vec<PlacedText> = lines.iter().enumerate().map(place).collect();
    let weight = title.font_weight.as_deref();
    let width = texts
        .iter()
        .map(|text| super::vega_frame::styled_width(&text.content, size, weight, m))
        .fold(0.0, f64::max);
    let height = size + (lines.len() - 1) as f64 * line_height;
    let bounds = super::vega_frame::text_block_bounds(
        (x, y),
        size,
        anchor,
        baseline,
        (width, height),
        angle,
    );
    (texts, bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes(count: usize, spacing: f64, width: f64) -> Vec<Bounds> {
        (0..count)
            .map(|index| {
                let center = index as f64 * spacing;
                Bounds {
                    left: center - width / 2.0,
                    top: 0.0,
                    right: center + width / 2.0,
                    bottom: 10.0,
                }
            })
            .collect()
    }

    fn kept(boxes: &[Bounds], method: VegaLabelOverlap) -> Vec<usize> {
        visible(boxes, method, 0.0)
            .iter()
            .enumerate()
            .filter_map(|(index, shown)| shown.then_some(index))
            .collect()
    }

    #[test]
    fn parity_halves_the_labels_until_they_fit() {
        let parity = |boxes: &[Bounds]| kept(boxes, VegaLabelOverlap::Parity);
        assert_eq!(parity(&boxes(6, 10.0, 10.0)), [0, 1, 2, 3, 4, 5]);
        assert_eq!(parity(&boxes(6, 10.0, 11.0)), [0, 2, 4]);
        assert_eq!(parity(&boxes(12, 10.0, 25.0)), [0, 4, 8]);
    }

    #[test]
    fn greedy_keeps_each_label_that_fits_after_the_last() {
        assert_eq!(
            kept(&boxes(7, 10.0, 25.0), VegaLabelOverlap::Greedy),
            [0, 3, 6]
        );
    }

    #[test]
    fn the_first_and_last_labels_stay_when_nothing_fits() {
        let parity = |boxes: &[Bounds]| kept(boxes, VegaLabelOverlap::Parity);
        assert_eq!(parity(&boxes(12, 10.0, 100.0)), [0, 11]);
        assert_eq!(parity(&boxes(2, 10.0, 100.0)), [0, 1]);
        assert_eq!(parity(&boxes(0, 10.0, 100.0)), [0usize; 0]);
    }

    #[test]
    fn labels_align_as_vega_lite_turns_them() {
        use TextBaseline::{Bottom, Middle, Top};
        use VegaTextAlign::{Center, Left, Right};
        for (angle, horizontal, opposite, align, baseline) in [
            (None, true, false, None, Some(Top)),
            (None, true, true, None, Some(Bottom)),
            (Some(0.0), true, false, None, Some(Top)),
            (Some(270.0), true, false, Some(Right), Some(Middle)),
            (Some(45.0), true, false, Some(Left), Some(Top)),
            (Some(315.0), true, false, Some(Right), Some(Top)),
            (Some(315.0), true, true, Some(Left), Some(Bottom)),
            (None, false, false, Some(Right), None),
            (None, false, true, Some(Left), None),
            (Some(0.0), false, false, Some(Right), None),
            (Some(90.0), false, false, Some(Center), Some(Top)),
            (Some(270.0), false, false, Some(Center), Some(Bottom)),
        ] {
            assert_eq!(
                default_align(angle, horizontal, opposite),
                align,
                "{angle:?}"
            );
            assert_eq!(
                default_baseline(angle, horizontal, opposite),
                baseline,
                "{angle:?}"
            );
        }
    }
}
