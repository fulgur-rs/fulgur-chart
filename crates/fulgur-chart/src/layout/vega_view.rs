//! Vega-Lite view sizing (`SizeMode::VegaView`): the spec's `width` / `height` are the
//! size of the view, and the canvas is grown until the plot area has that size.

use super::vega_composition::{self, PlotRect, plot_rect_for_spec};
use super::vega_title_room::{self, Overhang};
use super::{ChartSize, common, pie, vega_legend, vega_outer_axis};
use crate::ir::{
    ChartKind, ChartSpec, SizeMode, VegaCompositionNode, VegaLayerNode, VegaResolutionMode,
};
use crate::text::TextMeasurer;
use std::borrow::Cow;

/// Fitting rounds. Axis decorations rarely depend on the plot size, so the first round
/// usually lands on the view size; later rounds settle tick and label changes.
const FIT_ROUNDS: usize = 12;
/// The share of its plot a view of a given size keeps beside a long axis title.
const MIN_TITLED_SHARE: f64 = 0.5;
/// Canvas room tried first around the view for axes and legends.
const INITIAL_MARGIN: f64 = 100.0;

/// Rounds of settling the tick count of a chart drawn on a canvas of a given size.
const SETTLE_ROUNDS: usize = 4;

/// Resolve a Vega-Lite view size to a canvas size the layouts draw, and the tick counts
/// of its axes to the resulting plot area. Other specs are returned as they are.
pub(crate) fn resolve<'a>(spec: &'a ChartSpec, m: &TextMeasurer) -> Cow<'a, ChartSpec> {
    if let ChartKind::VegaComposition(root) = &spec.kind {
        if !has_view_sizes(root) && !has_unsized_legends(root) {
            if !has_unsettled_ticks(root) {
                return Cow::Borrowed(spec);
            }
            let mut resolved = spec.clone();
            if let ChartKind::VegaComposition(root) = &mut resolved.kind {
                settle_node(root, m);
            }
            return Cow::Owned(resolved);
        }
        let mut resolved = spec.clone();
        if let ChartKind::VegaComposition(root) = &mut resolved.kind {
            fit_node(root, m);
            settle_node(root, m);
            let (width, height) = vega_composition::node_size(root);
            resolved.width = width;
            resolved.height = height;
        }
        return Cow::Owned(resolved);
    }
    if spec.size_mode != SizeMode::VegaView {
        if !unsettled_ticks(spec) {
            return Cow::Borrowed(spec);
        }
        let mut resolved = spec.clone();
        settle_unit(&mut resolved, m, |spec, m| {
            // Legends beside the chart take room from its plot area.
            match vega_legend::frame(spec, m) {
                Some(frame) => plot_rect(&frame.inner, m),
                None => plot_rect(spec, m),
            }
        });
        return Cow::Owned(resolved);
    }
    if let Some(resolved) = vega_legend::fit_view(spec, m, |inner| fit_unit(inner, m, plot_rect)) {
        return Cow::Owned(resolved);
    }
    let mut resolved = spec.clone();
    fit_unit(&mut resolved, m, plot_rect);
    Cow::Owned(resolved)
}

fn set_extents(spec: &mut ChartSpec, extents: Option<(f64, f64)>) {
    spec.x_axis
        .ticks
        .set_vega_extent(extents.map(|(width, _)| width));
    spec.y_axis
        .ticks
        .set_vega_extent(extents.map(|(_, height)| height));
}

/// Forget the plot area the tick counts were settled for, after resizing the canvas.
pub(crate) fn clear_tick_extents(spec: &mut ChartSpec) {
    set_extents(spec, None);
}

/// Whether an axis has Vega ticks whose view side is not known yet.
fn unsettled_ticks(spec: &ChartSpec) -> bool {
    [&spec.x_axis, &spec.y_axis].into_iter().any(|axis| {
        let ticks = &axis.ticks;
        ticks.vega.is_some_and(|vega| vega.extent.is_none())
            || ticks
                .label_overlap
                .is_some_and(|overlap| overlap.extent.is_none())
    })
}

fn has_unsettled_ticks(node: &VegaCompositionNode) -> bool {
    match node {
        VegaCompositionNode::Unit(leaf) => unsettled_ticks(&leaf.spec),
        VegaCompositionNode::Layer(layer) => layer.children.iter().any(has_unsettled_ticks),
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            concat.children.iter().any(has_unsettled_ticks)
        }
    }
}

fn set_node_extents(node: &mut VegaCompositionNode, extents: Option<(f64, f64)>) {
    let children = match node {
        VegaCompositionNode::Unit(leaf) => return set_extents(&mut leaf.spec, extents),
        VegaCompositionNode::Layer(layer) => &mut layer.children,
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            &mut concat.children
        }
    };
    for child in children {
        set_node_extents(child, extents);
    }
}

/// Find the plot area of a chart on a fixed canvas: the tick labels take room from the
/// plot area their count depends on, so repeat until it stops moving. `measure` reports
/// the plot area with the given extents in place.
fn settle(
    canvas: (f64, f64),
    mut measure: impl FnMut((f64, f64)) -> Option<PlotRect>,
) -> (f64, f64) {
    let mut extents = canvas;
    for _ in 0..SETTLE_ROUNDS {
        let Some(rect) = measure(extents) else {
            break;
        };
        let next = (rect.right - rect.left, rect.bottom - rect.top);
        let settled = (next.0 - extents.0).abs() <= 1e-6 && (next.1 - extents.1).abs() <= 1e-6;
        extents = next;
        if settled {
            break;
        }
    }
    extents
}

fn settle_unit(
    spec: &mut ChartSpec,
    m: &TextMeasurer,
    rect: impl Fn(&ChartSpec, &TextMeasurer) -> Option<PlotRect>,
) {
    if spec.size_mode == SizeMode::PlotArea {
        set_extents(spec, Some((spec.width, spec.height)));
        return;
    }
    let mut probe = spec.clone();
    let extents = settle((spec.width, spec.height), |extents| {
        set_extents(&mut probe, Some(extents));
        rect(&probe, m)
    });
    set_extents(spec, Some(extents));
}

fn settle_node(node: &mut VegaCompositionNode, m: &TextMeasurer) {
    if !has_unsettled_ticks(node) {
        return;
    }
    match node {
        VegaCompositionNode::Unit(leaf) => {
            let scales = leaf.scales.clone();
            settle_unit(&mut leaf.spec, m, |spec, m| {
                leaf_plot_rect(spec, &scales, m)
            });
        }
        VegaCompositionNode::Layer(layer) => {
            let mut probe = VegaCompositionNode::Layer(layer.clone());
            let extents = settle((layer.view_width, layer.view_height), |extents| {
                set_node_extents(&mut probe, Some(extents));
                match &probe {
                    VegaCompositionNode::Layer(layer) => layer_plot_rect(layer, m),
                    _ => None,
                }
            });
            set_node_extents(node, Some(extents));
        }
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            concat
                .children
                .iter_mut()
                .for_each(|child| settle_node(child, m));
        }
    }
}

/// The plot rectangle of a composition leaf with its shared scales in place.
fn leaf_plot_rect(
    spec: &ChartSpec,
    scales: &crate::ir::VegaLeafScaleDomains,
    m: &TextMeasurer,
) -> Option<PlotRect> {
    let mut spec = spec.clone();
    vega_composition::apply_leaf_domains(&mut spec, scales);
    plot_rect(&spec, m)
}

/// Grow a canvas from the view size until `plot_size` reports the view size.
fn fit_canvas(
    (view_width, view_height): (f64, f64),
    mut plot_size: impl FnMut(f64, f64) -> Option<(f64, f64)>,
) -> (f64, f64) {
    let mut width = view_width + INITIAL_MARGIN;
    let mut height = view_height + INITIAL_MARGIN;
    if plot_size(width, height).is_none() {
        // No plot area to fit: the view is the canvas.
        return (view_width, view_height);
    }
    for _ in 0..FIT_ROUNDS {
        let Some((plot_width, plot_height)) = plot_size(width, height) else {
            break;
        };
        let grow_x = view_width - plot_width;
        let grow_y = view_height - plot_height;
        if !grow_x.is_finite() || !grow_y.is_finite() {
            break;
        }
        if grow_x.abs() <= 1e-6 && grow_y.abs() <= 1e-6 {
            break;
        }
        // A plot clamped to its minimum (nothing, or the 1 px layouts keep) says nothing
        // about the room the rest takes: grow the canvas geometrically until the plot
        // shows, then correct it exactly.
        width = if clamped(plot_width, view_width) {
            width * 2.0
        } else {
            (width + grow_x).max(view_width)
        };
        height = if clamped(plot_height, view_height) {
            height * 2.0
        } else {
            (height + grow_y).max(view_height)
        };
    }
    (width, height)
}

/// Whether a probe plot side sits at the minimum layouts clamp it to while the view asks
/// for more.
fn clamped(plot: f64, view: f64) -> bool {
    const MIN_PLOT_SIDE: f64 = 1.0;
    plot <= MIN_PLOT_SIDE + 1e-9 && view > MIN_PLOT_SIDE + 1e-9
}

/// Fit one chart whose `width` / `height` are a view size and switch it to `Canvas`.
fn fit_unit(
    spec: &mut ChartSpec,
    m: &TextMeasurer,
    rect: impl Fn(&ChartSpec, &TextMeasurer) -> Option<PlotRect>,
) {
    spec.size_mode = SizeMode::Canvas;
    let view = (spec.width, spec.height);
    set_extents(spec, Some(view));
    let mut probe = spec.clone();
    let (width, height) = fit_canvas(view, |width, height| {
        probe.width = width;
        probe.height = height;
        rect(&probe, m).map(|rect| (rect.right - rect.left, rect.bottom - rect.top))
    });
    spec.width = width;
    spec.height = height;
}

pub(crate) fn has_view_sizes(node: &VegaCompositionNode) -> bool {
    match node {
        VegaCompositionNode::Unit(leaf) => leaf.spec.size_mode == SizeMode::VegaView,
        VegaCompositionNode::Layer(layer) => layer.children.iter().any(has_view_sizes),
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            concat.children.iter().any(has_view_sizes)
        }
    }
}

/// Whether the room of some legends is not part of the sizes yet, as in compositions
/// built in code from charts of a fixed size.
fn has_unsized_legends(node: &VegaCompositionNode) -> bool {
    let legends = node.legends();
    if !legends.legends.is_empty() && legends.size.is_none() {
        return true;
    }
    match node {
        VegaCompositionNode::Unit(_) => false,
        VegaCompositionNode::Layer(layer) => layer.children.iter().any(has_unsized_legends),
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            concat.children.iter().any(has_unsized_legends)
        }
    }
}

/// Size a concatenation around its views; other nodes keep their size.
fn size_concat(node: &mut VegaCompositionNode) {
    match node {
        VegaCompositionNode::Unit(_) | VegaCompositionNode::Layer(_) => {}
        VegaCompositionNode::HConcat(concat) => {
            let sizes = concat.children.iter().map(vega_composition::node_size);
            let (width, height) =
                sizes.fold((0.0, 0.0_f64), |(w, h), (cw, ch)| (w + cw, h.max(ch)));
            concat.width = width + concat.spacing * concat.children.len().saturating_sub(1) as f64;
            concat.height = height + title_band(concat.title.as_deref());
        }
        VegaCompositionNode::VConcat(concat) => {
            let sizes = concat.children.iter().map(vega_composition::node_size);
            let (width, height) =
                sizes.fold((0.0_f64, 0.0), |(w, h), (cw, ch)| (w.max(cw), h + ch));
            concat.width = width;
            concat.height = height
                + concat.spacing * concat.children.len().saturating_sub(1) as f64
                + title_band(concat.title.as_deref());
        }
    }
}

/// Fit every view of a composition to its canvas cell, then size the containers around
/// them again.
fn fit_node(node: &mut VegaCompositionNode, m: &TextMeasurer) {
    fit_node_without_legends(node, m);
    let size = with_titles(node, node_plot_rect(node, m), m)
        .map(|placement| (placement.size.width, placement.size.height));
    node.legends_mut().size = size;
}

/// Place the legends of a laid-out node around it, and keep the room for its long axis
/// titles that is part of its size; `None` when there is neither.
pub(crate) fn node_legend_placement<'a>(
    node: &'a VegaCompositionNode,
    m: &TextMeasurer,
) -> Option<vega_legend::Placement<'a>> {
    if node.legends().legends.is_empty() && node.legends().size.is_none() {
        return None;
    }
    placement_beside(node, node_plot_rect(node, m), m)
}

/// [`node_legend_placement`] of a node whose [`node_plot_rect`] is `plot`.
fn placement_beside<'a>(
    node: &'a VegaCompositionNode,
    plot: Option<PlotRect>,
    m: &TextMeasurer,
) -> Option<vega_legend::Placement<'a>> {
    let legends = legends_beside(node, plot, m);
    // Without a size of its own, the node is a layer that shares its cell with others.
    let Some((width, height)) = node.legends().size else {
        return legends;
    };
    let Some((room, inner)) = title_room(node, plot, m) else {
        return legends;
    };
    let base = legends.as_ref().map_or(inner, |placement| placement.chart);
    let whole = with_titles(node, plot, m)?.chart;
    // A node of a given size may have less room than its titles need.
    let share = |given: f64, base: f64, whole: f64| {
        if whole - base > 1e-9 {
            ((given - base) / (whole - base)).clamp(0.0, 1.0)
        } else {
            1.0
        }
    };
    let room = room.scaled(
        share(width, base.width, whole.width),
        share(height, base.height, whole.height),
    );
    if room.is_empty() {
        return legends;
    }
    let placement = legends.unwrap_or_else(|| vega_legend::Placement::bare(inner));
    Some(placement.with_room(inner, room))
}

/// Place the legends of a node around it with all the room its axis titles need; `None`
/// when there is neither.
fn with_titles<'a>(
    node: &'a VegaCompositionNode,
    plot: Option<PlotRect>,
    m: &TextMeasurer,
) -> Option<vega_legend::Placement<'a>> {
    let legends = legends_beside(node, plot, m);
    let Some((room, inner)) = title_room(node, plot, m) else {
        return legends;
    };
    let placement = legends.unwrap_or_else(|| vega_legend::Placement::bare(inner));
    Some(placement.with_room(inner, room))
}

/// The room the axis titles of a node need past its own size, and that size; `None` when
/// they need none.
fn title_room(
    node: &VegaCompositionNode,
    plot: Option<PlotRect>,
    m: &TextMeasurer,
) -> Option<(Overhang, ChartSize)> {
    let (width, height) = vega_composition::size_without_legends(node);
    let plot = match node {
        // The legends stand beside the axes on the right, the titles beside the plot.
        VegaCompositionNode::Layer(layer) => layer_content_rect(layer, m),
        _ => plot,
    }?;
    let room = vega_title_room::overhang(node, plot, (width, height), m);
    (!room.is_empty()).then_some((room, ChartSize { width, height }))
}

/// Place the legends of a node whose [`node_plot_rect`] is `plot`.
fn legends_beside<'a>(
    node: &'a VegaCompositionNode,
    plot: Option<PlotRect>,
    m: &TextMeasurer,
) -> Option<vega_legend::Placement<'a>> {
    let legends = &node.legends().legends;
    if legends.is_empty() {
        return None;
    }
    let (width, height) = vega_composition::size_without_legends(node);
    let size = ChartSize { width, height };
    let first = first_view_rect(node, m);
    Some(vega_legend::arrange(legends, plot, first, size, m))
}

/// The plot area of the first view of a node.
fn first_view_rect(node: &VegaCompositionNode, m: &TextMeasurer) -> Option<PlotRect> {
    match node {
        VegaCompositionNode::Unit(_) => node_plot_rect(node, m),
        VegaCompositionNode::Layer(layer) => layer_plot_rect(layer, m),
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            first_view_rect(concat.children.first()?, m)
        }
    }
}

/// The plot area the charts of a layer share, on the canvas of the layer.
fn layer_content_rect(layer: &VegaLayerNode, m: &TextMeasurer) -> Option<PlotRect> {
    let rect = layer_plot_rect(layer, m)?;
    let content_y = layer.height - layer.view_height;
    Some(PlotRect {
        top: rect.top + content_y,
        bottom: rect.bottom + content_y,
        ..rect
    })
}

/// What the legends of a node stand beside: its plot area, together with the axes right
/// of it. A concatenation starts at the plot area of its first view and ends with its
/// last view.
fn node_plot_rect(node: &VegaCompositionNode, m: &TextMeasurer) -> Option<PlotRect> {
    let (width, _) = vega_composition::size_without_legends(node);
    let right_edge = width - common::OUTER_PAD;
    match node {
        VegaCompositionNode::Unit(leaf) => {
            let mut spec = (*leaf.spec).clone();
            vega_composition::apply_leaf_domains(&mut spec, &leaf.scales);
            plot_rect(&spec, m)
        }
        VegaCompositionNode::Layer(layer) => {
            let rect = layer_content_rect(layer, m)?;
            let right = if layer.resolve.y_axis == VegaResolutionMode::Independent {
                right_edge
            } else {
                rect.right
            };
            Some(PlotRect { right, ..rect })
        }
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            let first = concat.children.first()?;
            let rect = node_plot_rect(first, m)?;
            let (dx, dy) = placement_beside(first, Some(rect), m)
                .map_or((0.0, 0.0), |placement| (placement.dx, placement.dy));
            let title = title_band(concat.title.as_deref());
            Some(PlotRect {
                left: rect.left + dx,
                top: rect.top + dy + title,
                right: right_edge,
                bottom: rect.bottom + dy + title,
            })
        }
    }
}

fn fit_node_without_legends(node: &mut VegaCompositionNode, m: &TextMeasurer) {
    match node {
        VegaCompositionNode::Unit(leaf) => {
            if leaf.spec.size_mode != SizeMode::VegaView {
                return;
            }
            let scales = leaf.scales.clone();
            fit_unit(&mut leaf.spec, m, |spec, m| {
                leaf_plot_rect(spec, &scales, m)
            });
        }
        VegaCompositionNode::Layer(layer) => {
            if !layer.children.iter().any(has_view_sizes) {
                return;
            }
            // Every layer shares one view: grow one canvas cell for all of them until
            // the common plot rectangle is the view.
            let view = (layer.view_width, layer.view_height);
            for child in &mut layer.children {
                set_node_extents(child, Some(view));
            }
            let mut probe = (**layer).clone();
            let (width, height) = fit_canvas(view, |width, height| {
                set_layer_cell(&mut probe, width, height);
                layer_plot_rect(&probe, m)
                    .map(|rect| (rect.right - rect.left, rect.bottom - rect.top))
            });
            set_layer_cell(layer, width, height);
            // The decorations around the common plot are settled, so the axes outside it
            // can be measured.
            let gutters = vega_outer_axis::gutters(layer, |child| match child {
                VegaCompositionNode::Unit(leaf) => leaf_plot_rect(&leaf.spec, &leaf.scales, m),
                _ => None,
            });
            (layer.x_axis_gutters, layer.y_axis_gutters) = gutters;
            set_layer_cell(layer, width, height);
        }
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            concat
                .children
                .iter_mut()
                .for_each(|child| fit_node(child, m));
            size_concat(node);
        }
    }
}

/// Resize a resolved composition node to the outer size `width` × `height`: views grow
/// or shrink by the difference, concatenated children sharing it by their sizes.
pub(crate) fn set_outer_size(
    node: &mut VegaCompositionNode,
    width: f64,
    height: f64,
    m: &TextMeasurer,
) {
    // Room for long axis titles is optional: a composition that gets too small with it is
    // sized without.
    let natural = node.clone();
    for titles in [TitleRoom::Shared, TitleRoom::Own, TitleRoom::None] {
        if titles != TitleRoom::Shared {
            *node = natural.clone();
            leave_out_titles(node, m);
        }
        set_size(node, width, height, titles, m);
        let size = vega_composition::node_size(node);
        let differs =
            |fitted: f64, given: f64| (fitted - given).abs() > 1e-6 * given.abs().max(1.0);
        if !differs(size.0, width) && !differs(size.1, height) && layers_overlap(node, m) {
            break;
        }
    }
}

/// Where the views of a composition of a given size take the room for long axis titles.
#[derive(Clone, Copy, PartialEq)]
enum TitleRoom {
    /// From all views: each gets its share of the size it has with its titles.
    Shared,
    /// From their own plot.
    Own,
    /// Nowhere: the titles are cut off.
    None,
}

/// Size a fitted composition as if no axis title were longer than its plot.
fn leave_out_titles(node: &mut VegaCompositionNode, m: &TextMeasurer) {
    if let VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) = node {
        for child in &mut concat.children {
            leave_out_titles(child, m);
        }
    }
    size_concat(node);
    node.legends_mut().size = None;
    let size = legends_beside(node, node_plot_rect(node, m), m)
        .map(|placement| (placement.size.width, placement.size.height));
    node.legends_mut().size = size;
}

/// Whether the charts of every layer have a plot area in common, which drawing them needs.
fn layers_overlap(node: &VegaCompositionNode, m: &TextMeasurer) -> bool {
    match node {
        VegaCompositionNode::Unit(_) => true,
        VegaCompositionNode::Layer(layer) => {
            layer_plot_rect(layer, m)
                .is_some_and(|plot| plot.right > plot.left && plot.bottom > plot.top)
                && layer.children.iter().all(|child| layers_overlap(child, m))
        }
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            concat.children.iter().all(|child| layers_overlap(child, m))
        }
    }
}

/// One attempt of [`set_outer_size`].
fn set_size(
    node: &mut VegaCompositionNode,
    width: f64,
    height: f64,
    titles: TitleRoom,
    m: &TextMeasurer,
) {
    set_node_extents(node, None);
    node.legends_mut().size = None;
    set_size_around_legends(node, width, height, titles, m);
    if titles != TitleRoom::None
        && matches!(
            node,
            VegaCompositionNode::Unit(_) | VegaCompositionNode::Layer(_)
        )
    {
        make_title_room(node, width, height, m);
    }
}

/// Shrink the plot of a view of the size `width` × `height` until its long axis titles fit
/// too. A title that would take most of the plot is cut off instead.
fn make_title_room(node: &mut VegaCompositionNode, width: f64, height: f64, m: &TextMeasurer) {
    let plot_sides = |node: &VegaCompositionNode| {
        let plot = match node {
            VegaCompositionNode::Layer(layer) => layer_plot_rect(layer, m),
            _ => node_plot_rect(node, m),
        };
        plot.map_or((0.0, 0.0), |plot| {
            (plot.right - plot.left, plot.bottom - plot.top)
        })
    };
    if title_room(node, node_plot_rect(node, m), m).is_none() {
        return;
    }
    let cut = node.clone();
    let (cut_width, cut_height) = plot_sides(&cut);
    // Gutters and titles may keep the node larger than asked, legends or not.
    let canvas = vega_composition::node_size(node);
    let inner = vega_legend::fit_beside(ChartSize { width, height }, (None, None), |size| {
        set_inner_size(node, size.width, size.height, TitleRoom::Own, m);
        with_titles(node, node_plot_rect(node, m), m).map_or(size, |placement| placement.chart)
    });
    set_inner_size(node, inner.width, inner.height, TitleRoom::Own, m);
    let (plot_width, plot_height) = plot_sides(node);
    let fits = with_titles(node, node_plot_rect(node, m), m).is_none_or(|placement| {
        placement.chart.width <= canvas.0 + 0.5 && placement.chart.height <= canvas.1 + 0.5
    });
    if !fits
        || plot_width < cut_width * MIN_TITLED_SHARE
        || plot_height < cut_height * MIN_TITLED_SHARE
    {
        *node = cut;
    }
    node.legends_mut().size = Some(canvas);
}

/// [`set_size`] of a node whose long axis titles get no room.
fn set_size_around_legends(
    node: &mut VegaCompositionNode,
    width: f64,
    height: f64,
    titles: TitleRoom,
    m: &TextMeasurer,
) {
    if node.legends().legends.is_empty() {
        set_inner_size(node, width, height, titles, m);
        return;
    }
    let canvas = ChartSize { width, height };
    let inner = vega_legend::fit_beside(canvas, (None, None), |size| {
        let placement = match node {
            // Everything a side legend stands beside ends with the last view: no need to
            // lay out the views, which may hold concatenations with legends themselves.
            VegaCompositionNode::HConcat(_) | VegaCompositionNode::VConcat(_) => {
                let pad = common::OUTER_PAD;
                let plot = PlotRect {
                    left: pad,
                    top: pad,
                    right: size.width - pad,
                    bottom: size.height - pad,
                };
                vega_legend::arrange(&node.legends().legends, Some(plot), Some(plot), size, m)
            }
            VegaCompositionNode::Unit(_) | VegaCompositionNode::Layer(_) => {
                set_inner_size(node, size.width, size.height, titles, m);
                match node_legend_placement(node, m) {
                    Some(placement) => placement,
                    None => return size,
                }
            }
        };
        placement.chart
    });
    set_inner_size(node, inner.width, inner.height, titles, m);
    // Spacing, gutters and titles may keep the node larger than asked.
    let (fitted_width, fitted_height) = vega_composition::size_without_legends(node);
    node.legends_mut().size = Some((
        width + (fitted_width - inner.width).max(0.0),
        height + (fitted_height - inner.height).max(0.0),
    ));
}

/// Keep the legends of a view that got less `(width, height)` than they take from running
/// into the next view of the concatenation.
fn keep_legend_room(node: &mut VegaCompositionNode, sides: (bool, bool), m: &TextMeasurer) {
    let Some(needed) =
        legends_beside(node, node_plot_rect(node, m), m).map(|placement| placement.size)
    else {
        return;
    };
    let (width, height) = vega_composition::node_size(node);
    // Legends start on whole pixels, so a view that fits may miss its size by less than one;
    // the padding takes that.
    let room = |keep: bool, given: f64, needed: f64| {
        if keep && needed - given >= 1.0 {
            needed
        } else {
            given
        }
    };
    node.legends_mut().size = Some((
        room(sides.0, width, needed.width),
        room(sides.1, height, needed.height),
    ));
}

/// Settle a resized view as it is drawn, so that what is measured beside it stays there.
fn settle_again(node: &mut VegaCompositionNode, m: &TextMeasurer) {
    set_node_extents(node, None);
    settle_node(node, m);
}

/// [`set_size`] of a node without the legends around it.
fn set_inner_size(
    node: &mut VegaCompositionNode,
    width: f64,
    height: f64,
    titles: TitleRoom,
    m: &TextMeasurer,
) {
    match node {
        VegaCompositionNode::Unit(leaf) => {
            leaf.spec.size_mode = SizeMode::Canvas;
            leaf.spec.width = width.max(1.0);
            leaf.spec.height = height.max(1.0);
            settle_again(node, m);
        }
        VegaCompositionNode::Layer(layer) => {
            let cell_width = (layer.view_width + width - layer.width).max(1.0);
            let cell_height = (layer.view_height + height - layer.height).max(1.0);
            set_layer_cell(layer, cell_width, cell_height);
            settle_again(node, m);
        }
        VegaCompositionNode::HConcat(concat) => {
            let gaps = concat.spacing * concat.children.len().saturating_sub(1) as f64;
            let child_height = height - title_band(concat.title.as_deref());
            let widths: Vec<_> = concat
                .children
                .iter()
                .map(|child| vega_composition::node_size(child).0)
                .collect();
            let shares = distribute(&widths, width - gaps);
            for (child, child_width) in concat.children.iter_mut().zip(shares) {
                set_size(child, child_width, child_height, titles, m);
                keep_legend_room(child, (true, false), m);
            }
            let sizes = concat.children.iter().map(vega_composition::node_size);
            let (w, h) = sizes.fold((0.0, 0.0_f64), |(w, h), (cw, ch)| (w + cw, h.max(ch)));
            concat.width = w + gaps;
            concat.height = h + title_band(concat.title.as_deref());
        }
        VegaCompositionNode::VConcat(concat) => {
            let gaps = concat.spacing * concat.children.len().saturating_sub(1) as f64;
            let title = title_band(concat.title.as_deref());
            let heights: Vec<_> = concat
                .children
                .iter()
                .map(|child| vega_composition::node_size(child).1)
                .collect();
            let shares = distribute(&heights, height - gaps - title);
            for (child, child_height) in concat.children.iter_mut().zip(shares) {
                set_size(child, width, child_height, titles, m);
                keep_legend_room(child, (false, true), m);
            }
            let sizes = concat.children.iter().map(vega_composition::node_size);
            let (w, h) = sizes.fold((0.0_f64, 0.0), |(w, h), (cw, ch)| (w.max(cw), h + ch));
            concat.width = w;
            concat.height = h + gaps + title;
        }
    }
}

/// Split `available` between children in proportion to their `sizes`. A child whose part
/// would fall below the 1 px minimum keeps the minimum, and the rest is split again
/// between the others.
fn distribute(sizes: &[f64], available: f64) -> Vec<f64> {
    const MIN_SIDE: f64 = 1.0;
    let mut fixed = vec![false; sizes.len()];
    loop {
        let fixed_count = fixed.iter().filter(|&&f| f).count();
        let free_count = sizes.len() - fixed_count;
        let free_total: f64 = sizes
            .iter()
            .zip(&fixed)
            .filter(|&(_, &f)| !f)
            .map(|(size, _)| size.max(0.0))
            .sum();
        let rest = available - fixed_count as f64 * MIN_SIDE;
        let part = |size: f64| {
            if free_total > 0.0 {
                rest * size.max(0.0) / free_total
            } else {
                rest / free_count.max(1) as f64
            }
        };
        let mut changed = false;
        for (index, &size) in sizes.iter().enumerate() {
            if !fixed[index] && part(size) < MIN_SIDE {
                fixed[index] = true;
                changed = true;
            }
        }
        if !changed || free_count == 0 {
            return sizes
                .iter()
                .zip(&fixed)
                .map(|(&size, &f)| if f { MIN_SIDE } else { part(size) })
                .collect();
        }
    }
}

fn title_band(title: Option<&str>) -> f64 {
    if title.is_some() {
        common::TITLE_BAND
    } else {
        0.0
    }
}

/// Give every chart of a layer the canvas cell `width` × `height`, and size the layer
/// around it as the frontend does.
fn set_layer_cell(layer: &mut VegaLayerNode, width: f64, height: f64) {
    for child in &mut layer.children {
        match child {
            VegaCompositionNode::Unit(leaf) => {
                leaf.spec.size_mode = SizeMode::Canvas;
                leaf.spec.width = width;
                leaf.spec.height = height;
            }
            // A nested layer keeps its title band and axis gutters inside the shared cell.
            VegaCompositionNode::Layer(nested) => {
                let extra_width = nested.width - nested.view_width;
                let extra_height = nested.height - nested.view_height;
                set_layer_cell(
                    nested,
                    (width - extra_width).max(1.0),
                    (height - extra_height).max(1.0),
                );
            }
            VegaCompositionNode::HConcat(_) | VegaCompositionNode::VConcat(_) => {}
        }
    }
    layer.view_width = width;
    layer.view_height = height;
    layer.width = width + layer.y_axis_gutters.iter().sum::<f64>();
    layer.height =
        height + layer.x_axis_gutters.iter().sum::<f64>() + title_band(layer.title.as_deref());
}

/// The plot rectangle every chart of a layer shares.
fn layer_plot_rect(layer: &VegaLayerNode, m: &TextMeasurer) -> Option<PlotRect> {
    let mut common: Option<PlotRect> = None;
    for child in &layer.children {
        let rect = match child {
            VegaCompositionNode::Unit(leaf) => {
                let mut spec = (*leaf.spec).clone();
                vega_composition::apply_leaf_domains(&mut spec, &leaf.scales);
                plot_rect_for_spec(&spec, m)?
            }
            VegaCompositionNode::Layer(nested) => {
                // The composition layout draws a nested layer's plot below its title and
                // independent x-axis gutter: offset it the same way before intersecting.
                let rect = layer_plot_rect(nested, m)?;
                let title = title_band(nested.title.as_deref());
                let content_y = title + (nested.height - nested.view_height - title).max(0.0);
                PlotRect {
                    top: rect.top + content_y,
                    bottom: rect.bottom + content_y,
                    ..rect
                }
            }
            VegaCompositionNode::HConcat(_) | VegaCompositionNode::VConcat(_) => return None,
        };
        common = Some(match common {
            Some(parent) => clamped_intersection(parent, rect),
            None => rect,
        });
    }
    common
}

/// The overlap of two plot rectangles, clamped to nothing instead of dropped when a
/// probe canvas leaves the layers no room yet, so fitting can keep growing it.
fn clamped_intersection(a: PlotRect, b: PlotRect) -> PlotRect {
    let left = a.left.max(b.left);
    let top = a.top.max(b.top);
    PlotRect {
        left,
        top,
        right: a.right.min(b.right).max(left),
        bottom: a.bottom.min(b.bottom).max(top),
    }
}

pub(crate) fn plot_rect(spec: &ChartSpec, m: &TextMeasurer) -> Option<PlotRect> {
    let (left, top, right, bottom) = match &spec.kind {
        ChartKind::Pie { .. } => pie::plot_rect(spec, m),
        ChartKind::GeoShape { .. } => {
            let title_band = if spec.title.is_some() {
                common::TITLE_BAND
            } else {
                0.0
            };
            (
                common::OUTER_PAD,
                common::OUTER_PAD + title_band,
                spec.width - common::OUTER_PAD,
                spec.height - common::OUTER_PAD,
            )
        }
        _ => return plot_rect_for_spec(spec, m),
    };
    [left, top, right, bottom]
        .into_iter()
        .all(f64::is_finite)
        .then_some(PlotRect {
            left,
            top,
            right,
            bottom,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: &str = "A long axis title that is much wider and taller than the plot";

    /// A composition of small bar charts with long titles on both axes.
    fn long_titled(operator: &str) -> ChartSpec {
        let unit = |mark: &str| {
            format!(
                r#"{{"mark":"{mark}","encoding":{{
                  "x":{{"field":"x","type":"nominal","title":"{LONG}"}},
                  "y":{{"field":"y","type":"quantitative","title":"{LONG}"}}}}}}"#
            )
        };
        crate::frontend::vegalite::parse(
            &format!(
                r#"{{"data":{{"values":[{{"x":"A","y":1}},{{"x":"B","y":2}}]}},"{operator}":[{},{}]}}"#,
                unit("bar"),
                unit("line")
            ),
            true,
        )
        .unwrap()
    }

    /// Each view with the room for its titles that is not part of its size.
    fn missing_room(node: &VegaCompositionNode, m: &TextMeasurer) -> Vec<f64> {
        match node {
            VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => concat
                .children
                .iter()
                .flat_map(|child| missing_room(child, m))
                .collect(),
            view => {
                let whole = match with_titles(view, node_plot_rect(view, m), m) {
                    Some(placement) => placement.chart,
                    None => return vec![0.0],
                };
                let (width, height) = vega_composition::node_size(view);
                vec![(whole.width - width).max(whole.height - height)]
            }
        }
    }

    #[test]
    fn composed_views_grow_around_long_axis_titles() {
        let measurer = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let title = f64::from(measurer.width(LONG, 11.0));
        for (operator, columns, rows) in [
            ("layer", 1.0, 1.0),
            ("hconcat", 2.0, 1.0),
            ("vconcat", 1.0, 2.0),
        ] {
            let resolved = resolve(&long_titled(operator), &measurer).into_owned();
            // The plots are 40 wide: the titles make up the width.
            assert!(resolved.width > columns * title, "{operator}");
            assert!(resolved.height > rows * title.max(300.0), "{operator}");
            let ChartKind::VegaComposition(root) = &resolved.kind else {
                unreachable!()
            };
            for missing in missing_room(root, &measurer) {
                assert!(missing.abs() < 1e-6, "{operator}: {missing}");
            }
        }
    }

    #[test]
    fn a_given_size_keeps_long_axis_titles_or_the_plot() {
        let measurer = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        for operator in ["layer", "hconcat", "vconcat"] {
            for (width, height, fits) in [(1200.0, 1200.0, true), (200.0, 200.0, false)] {
                let mut resolved = resolve(&long_titled(operator), &measurer).into_owned();
                let ChartKind::VegaComposition(root) = &mut resolved.kind else {
                    unreachable!()
                };
                set_outer_size(root, width, height, &measurer);
                let size = vega_composition::node_size(root);
                assert!((size.0 - width).abs() < 1e-6, "{operator} {size:?}");
                assert!((size.1 - height).abs() < 1e-6, "{operator} {size:?}");
                for missing in missing_room(root, &measurer) {
                    assert_eq!(missing < 0.5, fits, "{operator}: {missing}");
                }
            }
        }
    }

    #[test]
    fn long_axis_titles_do_not_make_a_size_too_small() {
        let measurer = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let view = |orient: &str, title: &str| {
            format!(
                r#"{{"mark":"point","encoding":{{
                  "x":{{"field":"x","type":"nominal","title":"{title}"}},
                  "y":{{"field":"y","type":"quantitative"}},
                  "color":{{"field":"c","type":"nominal","legend":{{"orient":"{orient}"}}}}}}}}"#
            )
        };
        // The second view takes most of the natural width, but the first one has a legend
        // that needs more than what is left.
        let spec = crate::frontend::vegalite::parse(
            &format!(
                r#"{{"data":{{"values":[{{"x":"A","y":1,"c":"p"}},{{"x":"B","y":2,"c":"q"}}]}},
                  "hconcat":[{},{}]}}"#,
                view("bottom", "x"),
                view("right", &LONG.repeat(2))
            ),
            false,
        )
        .unwrap();
        for (width, height) in [
            (300.0, 200.0),
            (400.0, 300.0),
            (500.0, 300.0),
            (640.0, 480.0),
        ] {
            let mut resolved = resolve(&spec, &measurer).into_owned();
            let ChartKind::VegaComposition(root) = &mut resolved.kind else {
                unreachable!()
            };
            set_outer_size(root, width, height, &measurer);
            let size = vega_composition::node_size(root);
            assert!((size.0 - width).abs() < 1e-6, "{width}: {size:?}");
            assert!((size.1 - height).abs() < 1e-6, "{height}: {size:?}");
        }
    }

    #[test]
    fn a_narrow_view_beside_a_wide_legend_still_gets_its_plot() {
        let label = "LegendLongLabel".repeat(10);
        let spec = crate::frontend::vegalite::parse(
            &format!(
                r#"{{"mark":"bar","data":{{"values":[{{"x":"A","y":1,"c":"{label}"}}]}},
                  "encoding":{{"x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}},
                              "color":{{"field":"c","type":"nominal","legend":{{"orient":"right"}}}}}}}}"#
            ),
            false,
        )
        .unwrap();
        let measurer = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let resolved = resolve(&spec, &measurer);
        let frame = vega_legend::frame(&resolved, &measurer).expect("legend");
        let rect = plot_rect(&frame.inner, &measurer).expect("plot");
        assert!(
            (rect.right - rect.left - 20.0).abs() < 0.5,
            "plot width {}",
            rect.right - rect.left
        );
    }

    #[test]
    fn layers_beside_a_wide_legend_keep_growing_until_they_overlap() {
        let label = "LegendLongLabel".repeat(5);
        let layer = r#"{"mark":"line","encoding":{"x":{"field":"t","type":"temporal"},"y":{"field":"y","type":"quantitative"},
                "color":{"field":"c","type":"nominal"}}}"#;
        let spec = format!(
            r#"{{"data":{{"values":[{{"t":"2024-01-01","y":1,"c":"{label}"}},{{"t":"2024-02-01","y":2,"c":"{label}"}}]}},
              "layer":[{layer},{layer}]}}"#
        );
        let parsed = crate::frontend::vegalite::parse(&spec, false).unwrap();
        let measurer = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let resolved = resolve(&parsed, &measurer);
        assert!(resolved.width > 300.0, "width {}", resolved.width);
        crate::render::render_chart_with_font(&parsed, crate::font::TEST_FONT).expect("renders");
    }

    #[test]
    fn a_view_beside_padded_axis_labels_grows_past_the_minimum_plot() {
        let spec = crate::frontend::vegalite::parse(
            r#"{"mark":"bar","data":{"values":[{"x":"A","y":1}]},
              "encoding":{"x":{"field":"x","type":"nominal"},
                          "y":{"field":"y","type":"quantitative","axis":{"format":"*<200.2f"}}}}"#,
            false,
        )
        .unwrap();
        let measurer = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let resolved = resolve(&spec, &measurer);
        let rect = plot_rect(&resolved, &measurer).expect("plot");
        assert!(
            (rect.right - rect.left - 20.0).abs() < 0.5,
            "plot width {}",
            rect.right - rect.left
        );
    }

    #[test]
    fn parts_below_the_minimum_leave_the_rest_to_the_others() {
        assert_eq!(distribute(&[100.0, 300.0], 2.0), vec![1.0, 1.0]);
        assert_eq!(distribute(&[1.0, 99.0], 50.0), vec![1.0, 49.0]);
        assert_eq!(distribute(&[100.0, 300.0], 400.0), vec![100.0, 300.0]);
    }

    #[test]
    fn titled_nested_layers_share_the_view_with_titled_siblings() {
        let spec = crate::frontend::vegalite::parse(
            r#"{"width":300,"height":200,"data":{"values":[{"x":"A","y":1},{"x":"B","y":2}]},
              "layer":[
                {"title":"Inner","layer":[{"mark":"bar","encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}]},
                {"title":"Sibling","mark":"line","encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}]}"#,
            false,
        )
        .unwrap();
        let measurer = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let resolved = resolve(&spec, &measurer);
        let scene = crate::layout::build_scene_checked(&resolved, &measurer).unwrap();
        let ChartKind::VegaComposition(root) = &resolved.kind else {
            panic!("composition");
        };
        let VegaCompositionNode::Layer(layer) = &**root else {
            panic!("layer root");
        };
        assert!(layer_plot_rect(layer, &measurer).is_some());
        // The plot the composition layout draws, not the one fitting measured.
        let layout =
            vega_composition::build_node(root, &measurer, &crate::guard::InputLimits::default())
                .unwrap();
        let rect = layout.plot_rect.expect("plot");
        assert!(
            (rect.bottom - rect.top - 200.0).abs() < 0.5,
            "plot height {}",
            rect.bottom - rect.top
        );
        assert!(scene.height > 200.0);
    }
}
