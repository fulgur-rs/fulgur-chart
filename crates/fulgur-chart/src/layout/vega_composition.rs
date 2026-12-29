//! Scene composition for recursive Vega-Lite layer and concat views.

use super::vega_view;
use crate::guard::InputLimits;
use crate::ir::{ChartKind, ChartSpec, Color, VegaCompositionNode};
use crate::scene::{Anchor, ClipRect, Prim, Scene};
use crate::text::TextMeasurer;
use std::collections::HashMap;

const COMPOSITION_TITLE_BAND: f64 = crate::layout::common::TITLE_BAND;
/// Room each extra independent axis of a layer takes beside the shared view.
pub(crate) const INDEPENDENT_AXIS_GUTTER: f64 = 36.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlotRect {
    pub(crate) left: f64,
    pub(crate) top: f64,
    pub(crate) right: f64,
    pub(crate) bottom: f64,
}

impl PlotRect {
    pub(crate) fn intersection(self, other: Self) -> Option<Self> {
        let rect = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
    }

    /// Whether a rectangle, possibly without area, overlaps this one or its edge.
    fn touches(self, x: f64, y: f64, w: f64, h: f64) -> bool {
        const SLACK: f64 = 1e-6;
        x <= self.right + SLACK
            && x + w >= self.left - SLACK
            && y <= self.bottom + SLACK
            && y + h >= self.top - SLACK
    }

    fn is_close_to(self, other: Self) -> bool {
        [
            self.left - other.left,
            self.top - other.top,
            self.right - other.right,
            self.bottom - other.bottom,
        ]
        .into_iter()
        .all(|difference| difference.abs() <= 1e-6)
    }
}

pub(crate) fn plot_rect_for_spec(
    spec: &ChartSpec,
    measurer: &TextMeasurer<'_>,
) -> Option<PlotRect> {
    let (left, top, right, bottom) = match &spec.kind {
        ChartKind::Bar {
            horizontal: true, ..
        } => {
            let frame = crate::layout::bar::horizontal_bar_layout(spec, measurer);
            (
                frame.plot_left,
                frame.plot_top,
                frame.plot_right,
                frame.plot_bottom,
            )
        }
        ChartKind::Bar { .. }
        | ChartKind::Line { .. }
        | ChartKind::Trail
        | ChartKind::Mixed { .. } => {
            let frame = crate::layout::common::compute(spec, measurer);
            (
                frame.plot_left,
                frame.plot_top,
                frame.plot_right,
                frame.plot_bottom,
            )
        }
        ChartKind::Scatter
        | ChartKind::Bubble
        | ChartKind::Square
        | ChartKind::VegaImage(_)
        | ChartKind::VegaText(_) => {
            let frame = crate::layout::scatter::compute_scatter_layout(spec, measurer);
            (
                frame.plot_left,
                frame.plot_top,
                frame.plot_right,
                frame.plot_bottom,
            )
        }
        ChartKind::VegaRect { .. } => crate::layout::vega_rect::plot_rect(spec, measurer),
        ChartKind::VegaRule(_) => crate::layout::vega_rule::plot_rect(spec, measurer),
        ChartKind::VegaTick(_) => crate::layout::vega_tick::plot_rect(spec, measurer),
        ChartKind::ErrorMark(_) => {
            let frame = crate::layout::error_mark::compute_frame(spec, measurer);
            (
                frame.plot_left,
                frame.plot_top,
                frame.plot_right,
                frame.plot_bottom,
            )
        }
        ChartKind::VegaBoxPlot(_) => {
            let frame = crate::layout::vega_boxplot::compute_frame(spec, measurer);
            (
                frame.plot_left,
                frame.plot_top,
                frame.plot_right,
                frame.plot_bottom,
            )
        }
        _ => return None,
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

#[derive(Clone, Debug)]
pub(super) struct VegaNodeLayout {
    width: f64,
    height: f64,
    items: Vec<Prim>,
    pub(super) plot_rect: Option<PlotRect>,
    layer_mark_count: Option<usize>,
}

pub(crate) fn build_checked(
    spec: &ChartSpec,
    measurer: &TextMeasurer<'_>,
    limits: &InputLimits,
) -> Result<Scene, String> {
    let ChartKind::VegaComposition(root) = &spec.kind else {
        return Err("Vega-Lite composition layout requires a composition ChartKind".into());
    };
    crate::guard::validate_vega_composition(spec, limits)?;
    let layout = build_node(root, measurer, limits)?;
    Ok(Scene {
        width: layout.width,
        height: layout.height,
        items: layout.items,
    })
}

/// Outer size of a composition node, matching what [`build_node`] lays out. The enclosing
/// `ChartSpec` dimensions do not affect it.
pub(crate) fn node_size(node: &VegaCompositionNode) -> (f64, f64) {
    node.legends()
        .size
        .unwrap_or_else(|| size_without_legends(node))
}

/// The size of a node without the legends around it.
pub(crate) fn size_without_legends(node: &VegaCompositionNode) -> (f64, f64) {
    match node {
        VegaCompositionNode::Unit(leaf) => (leaf.spec.width, leaf.spec.height),
        VegaCompositionNode::Layer(layer) => (layer.width, layer.height),
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            (concat.width, concat.height)
        }
    }
}

fn background(node: &VegaCompositionNode) -> Option<Color> {
    match node {
        VegaCompositionNode::Unit(_) => None,
        VegaCompositionNode::Layer(layer) => layer.background,
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            concat.background
        }
    }
}

/// Lay out a node with its background and the legends around it.
pub(super) fn build_node(
    node: &VegaCompositionNode,
    measurer: &TextMeasurer<'_>,
    limits: &InputLimits,
) -> Result<VegaNodeLayout, String> {
    let mut layout = build_node_without_legends(node, measurer, limits)?;
    if let Some(placement) = vega_view::node_legend_placement(node, measurer) {
        if let Some(rect) = &mut layout.plot_rect {
            rect.left += placement.dx;
            rect.right += placement.dx;
            rect.top += placement.dy;
            rect.bottom += placement.dy;
        }
        let scene = placement.wrap(Scene {
            width: layout.width,
            height: layout.height,
            items: layout.items,
        });
        (layout.width, layout.height) = node.legends().size.unwrap_or((scene.width, scene.height));
        layout.items = scene.items;
        layout.layer_mark_count = None;
    }
    if let Some(fill) = background(node) {
        let rect = background_rect(layout.width, layout.height, fill);
        layout.items.insert(0, rect);
    }
    Ok(layout)
}

fn build_node_without_legends(
    node: &VegaCompositionNode,
    measurer: &TextMeasurer<'_>,
    limits: &InputLimits,
) -> Result<VegaNodeLayout, String> {
    match node {
        VegaCompositionNode::Unit(leaf) => {
            let mut leaf_spec = (*leaf.spec).clone();
            // Composition dimensions describe the complete view cell. Existing temporal
            // standalone charts use PlotArea sizing, so normalize composition leaves to the
            // same explicit cell dimensions before sharing their plot frame.
            leaf_spec.size_mode = crate::ir::SizeMode::Canvas;
            apply_leaf_domains(&mut leaf_spec, &leaf.scales);
            let plot_rect = plot_rect_for_spec(&leaf_spec, measurer);
            let (scene, layer_mark_count) =
                crate::layout::build_scene_checked_with_layer_marks(&leaf_spec, measurer, limits)
                    .map_err(|error| format!("{}: {error}", leaf.path))?;
            Ok(VegaNodeLayout {
                width: scene.width,
                height: scene.height,
                items: scene.items,
                plot_rect,
                layer_mark_count,
            })
        }
        VegaCompositionNode::Layer(layer) => {
            let mut children = Vec::with_capacity(layer.children.len());
            for child in &layer.children {
                children.push(build_node(child, measurer, limits)?);
            }
            let width = layer.width;
            let height = layer.height;
            let view_width = layer.view_width;
            let view_height = layer.view_height;
            for (index, child) in children.iter().enumerate() {
                if (child.width - view_width).abs() > f64::EPSILON
                    || (child.height - view_height).abs() > f64::EPSILON
                {
                    return Err(format!(
                        "{}layer child {index} has dimensions {}×{}, expected {}×{}",
                        path_prefix(&layer.path),
                        child.width,
                        child.height,
                        view_width,
                        view_height
                    ));
                }
            }
            let mut common_plot_rect: Option<PlotRect> = None;
            for (index, child) in children.iter().enumerate() {
                let child_rect = child.plot_rect.ok_or_else(|| {
                    format!(
                        "{}layer child {index} has no Cartesian plot rectangle",
                        path_prefix(&layer.path)
                    )
                })?;
                common_plot_rect = Some(match common_plot_rect {
                    Some(parent) => parent.intersection(child_rect).ok_or_else(|| {
                        format!(
                            "{}layer child plot rectangles do not overlap at child {index}",
                            path_prefix(&layer.path)
                        )
                    })?,
                    None => child_rect,
                });
            }
            let common_plot_rect = common_plot_rect.expect("layer has at least one child");
            let mut items = Vec::with_capacity(children.len() + 1);
            let title_height = if layer.title.is_some() {
                COMPOSITION_TITLE_BAND
            } else {
                0.0
            };
            let x_axis_gutter = (height - view_height - title_height).max(0.0);
            let content_y = title_height + x_axis_gutter;
            let independent_y = layer.resolve.y_axis == crate::ir::VegaResolutionMode::Independent;
            let independent_x = layer.resolve.x_axis == crate::ir::VegaResolutionMode::Independent;
            let mut independent_y_guides = Vec::new();
            let mut independent_x_guides = Vec::new();
            for (index, (child_node, mut child)) in layer.children.iter().zip(children).enumerate()
            {
                if let VegaCompositionNode::Unit(leaf) = child_node {
                    let mut frame_spec = (*leaf.spec).clone();
                    frame_spec.size_mode = crate::ir::SizeMode::Canvas;
                    apply_leaf_domains(&mut frame_spec, &leaf.scales);
                    let frame = child.plot_rect.expect("layer unit has a plot rectangle");
                    transform_layer_scene_to_rect(
                        &mut child.items,
                        frame,
                        common_plot_rect,
                        leaf.spec.title.as_deref(),
                        child.width,
                        child.height,
                    )
                    .map_err(|error| format!("{}{error}", path_prefix(&layer.path)))?;
                    let (marks, y_guides, x_guides, title_items) = split_layer_scene_items(
                        &child.items,
                        &leaf.spec,
                        child.layer_mark_count,
                        common_plot_rect,
                    );
                    if index == 0 {
                        // Keep the first child's frame and guides, but defer its marks so all
                        // layer marks follow source order after the guides.
                        let guides = layer_guides(
                            child.items,
                            &leaf.spec,
                            child.layer_mark_count,
                            common_plot_rect,
                        );
                        items.push(Prim::Group {
                            translate_x: 0.0,
                            translate_y: content_y,
                            clip: Some(Box::new(ClipRect {
                                x: 0.0,
                                y: 0.0,
                                w: view_width,
                                h: view_height,
                            })),
                            children: guides,
                        });
                    } else {
                        if independent_y {
                            independent_y_guides.push((index, y_guides));
                        }
                        if independent_x {
                            independent_x_guides.push((index, x_guides));
                        }
                        if !title_items.is_empty() {
                            items.push(Prim::Group {
                                translate_x: 0.0,
                                translate_y: content_y,
                                clip: Some(Box::new(ClipRect {
                                    x: 0.0,
                                    y: 0.0,
                                    w: view_width,
                                    h: view_height,
                                })),
                                children: title_items,
                            });
                        }
                    }
                    items.push(Prim::Group {
                        translate_x: 0.0,
                        translate_y: content_y,
                        clip: Some(Box::new(ClipRect {
                            x: 0.0,
                            y: 0.0,
                            w: view_width,
                            h: view_height,
                        })),
                        children: marks,
                    });
                } else {
                    let mut child_items = child.items;
                    if let Some(frame) = child.plot_rect
                        && !frame.is_close_to(common_plot_rect)
                    {
                        transform_layer_scene_to_rect(
                            &mut child_items,
                            frame,
                            common_plot_rect,
                            None,
                            child.width,
                            child.height,
                        )
                        .map_err(|error| format!("{}{error}", path_prefix(&layer.path)))?;
                    }
                    let translate_y = if index == 0 { content_y } else { title_height };
                    items.push(Prim::Group {
                        translate_x: 0.0,
                        translate_y,
                        clip: Some(Box::new(ClipRect {
                            x: 0.0,
                            y: 0.0,
                            w: view_width,
                            h: view_height,
                        })),
                        children: child_items,
                    });
                }
            }
            for (index, mut guides) in independent_y_guides {
                if guides.is_empty() {
                    continue;
                }
                position_y_axis_guides(&mut guides, view_width);
                items.push(Prim::Group {
                    translate_x: index as f64 * INDEPENDENT_AXIS_GUTTER,
                    translate_y: content_y,
                    clip: Some(Box::new(ClipRect {
                        x: 0.0,
                        y: 0.0,
                        w: view_width,
                        h: view_height,
                    })),
                    children: guides,
                });
            }
            for (index, mut guides) in independent_x_guides {
                if !guides.is_empty() {
                    position_x_axis_guides(&mut guides, index, title_height);
                    items.push(Prim::Group {
                        translate_x: 0.0,
                        translate_y: 0.0,
                        clip: Some(Box::new(ClipRect {
                            x: 0.0,
                            y: 0.0,
                            w: view_width,
                            h: (view_height - title_height).max(0.0),
                        })),
                        children: guides,
                    });
                }
            }
            if let Some(title) = &layer.title {
                items.push(title_primitive(title, width));
            }
            Ok(VegaNodeLayout {
                width,
                height,
                items,
                plot_rect: Some(PlotRect {
                    left: common_plot_rect.left,
                    top: common_plot_rect.top + content_y,
                    right: common_plot_rect.right,
                    bottom: common_plot_rect.bottom + content_y,
                }),
                layer_mark_count: None,
            })
        }
        VegaCompositionNode::HConcat(concat) => build_concat_node(
            &concat.children,
            concat.width,
            concat.height,
            concat.spacing,
            concat.title.as_deref(),
            true,
            measurer,
            limits,
        ),
        VegaCompositionNode::VConcat(concat) => build_concat_node(
            &concat.children,
            concat.width,
            concat.height,
            concat.spacing,
            concat.title.as_deref(),
            false,
            measurer,
            limits,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_concat_node(
    nodes: &[VegaCompositionNode],
    width: f64,
    height: f64,
    spacing: f64,
    title: Option<&str>,
    horizontal: bool,
    measurer: &TextMeasurer<'_>,
    limits: &InputLimits,
) -> Result<VegaNodeLayout, String> {
    let mut children = Vec::with_capacity(nodes.len());
    for node in nodes {
        children.push(build_node(node, measurer, limits)?);
    }
    let mut items = Vec::with_capacity(children.len() + 1);
    let title_height = if title.is_some() {
        COMPOSITION_TITLE_BAND
    } else {
        0.0
    };
    let mut x = 0.0;
    let mut y = title_height;
    for child in children {
        let (translate_x, translate_y) = if horizontal {
            (x, title_height)
        } else {
            (0.0, y)
        };
        items.push(Prim::Group {
            translate_x,
            translate_y,
            clip: Some(Box::new(ClipRect {
                x: 0.0,
                y: 0.0,
                w: child.width,
                h: child.height,
            })),
            children: child.items,
        });
        if horizontal {
            x += child.width + spacing;
        } else {
            y += child.height + spacing;
        }
    }
    if let Some(title) = title {
        items.push(title_primitive(title, width));
    }
    Ok(VegaNodeLayout {
        width,
        height,
        items,
        plot_rect: None,
        layer_mark_count: None,
    })
}

fn transform_layer_scene_to_rect(
    items: &mut [Prim],
    from: PlotRect,
    to: PlotRect,
    title: Option<&str>,
    scene_width: f64,
    scene_height: f64,
) -> Result<(), String> {
    let from_width = from.right - from.left;
    let from_height = from.bottom - from.top;
    let to_width = to.right - to.left;
    let to_height = to.bottom - to.top;
    if ![from_width, from_height, to_width, to_height]
        .into_iter()
        .all(|value| value.is_finite() && value > 0.0)
    {
        return Err("layer plot rectangle must have positive finite dimensions".into());
    }
    let scale_x = to_width / from_width;
    let scale_y = to_height / from_height;
    let offset_x = to.left - scale_x * from.left;
    let offset_y = to.top - scale_y * from.top;
    if from.is_close_to(to) {
        return Ok(());
    }
    for item in items {
        if is_title_primitive(item, title) || is_full_background(item, scene_width, scene_height) {
            continue;
        }
        transform_primitive(item, scale_x, scale_y, offset_x, offset_y, true)?;
    }
    Ok(())
}

fn is_full_background(item: &Prim, width: f64, height: f64) -> bool {
    matches!(item,
        Prim::Rect { x, y, w, h, .. }
            if x.abs() <= f64::EPSILON
                && y.abs() <= f64::EPSILON
                && (*w - width).abs() <= f64::EPSILON
                && (*h - height).abs() <= f64::EPSILON
    )
}

fn transform_primitive(
    prim: &mut Prim,
    scale_x: f64,
    scale_y: f64,
    offset_x: f64,
    offset_y: f64,
    apply_offset: bool,
) -> Result<(), String> {
    let x = |value: f64| value * scale_x + if apply_offset { offset_x } else { 0.0 };
    let y = |value: f64| value * scale_y + if apply_offset { offset_y } else { 0.0 };
    let clip = |clip: &mut ClipRect, add_offset: bool| {
        clip.x = clip.x * scale_x + if add_offset { offset_x } else { 0.0 };
        clip.y = clip.y * scale_y + if add_offset { offset_y } else { 0.0 };
        clip.w *= scale_x;
        clip.h *= scale_y;
    };
    match prim {
        Prim::Rect {
            x: left,
            y: top,
            w,
            h,
            ..
        } => {
            *left = x(*left);
            *top = y(*top);
            *w *= scale_x;
            *h *= scale_y;
        }
        Prim::Image {
            x: left,
            y: top,
            width,
            height,
            ..
        } => {
            *left = x(*left);
            *top = y(*top);
            *width *= scale_x;
            *height *= scale_y;
        }
        Prim::Line { x1, y1, x2, y2, .. } => {
            *x1 = x(*x1);
            *y1 = y(*y1);
            *x2 = x(*x2);
            *y2 = y(*y2);
        }
        Prim::Polyline { points, .. } | Prim::StyledPolyline { points, .. } => {
            for (point_x, point_y) in points {
                *point_x = x(*point_x);
                *point_y = y(*point_y);
            }
        }
        Prim::Path { d, .. } | Prim::StyledPath { d, .. } => {
            *d = transform_path_data(d, scale_x, scale_y, offset_x, offset_y, apply_offset)?;
        }
        Prim::ClippedPath {
            d, clip: clip_rect, ..
        } => {
            *d = transform_path_data(d, scale_x, scale_y, offset_x, offset_y, apply_offset)?;
            clip(clip_rect, apply_offset);
        }
        Prim::GradientPath { d, x0, x1, .. } => {
            *d = transform_path_data(d, scale_x, scale_y, offset_x, offset_y, apply_offset)?;
            *x0 = x(*x0);
            *x1 = x(*x1);
        }
        Prim::Circle { cx, cy, .. } => {
            *cx = x(*cx);
            *cy = y(*cy);
        }
        Prim::ClippedCircle {
            cx,
            cy,
            clip: clip_rect,
            ..
        } => {
            *cx = x(*cx);
            *cy = y(*cy);
            clip(clip_rect, apply_offset);
        }
        Prim::Text {
            x: text_x,
            y: text_y,
            ..
        } => {
            *text_x = x(*text_x);
            *text_y = y(*text_y);
        }
        Prim::StyledText(text) => {
            text.x = x(text.x);
            text.y = y(text.y);
        }
        Prim::Group {
            translate_x,
            translate_y,
            clip: clip_rect,
            children,
        } => {
            *translate_x = x(*translate_x);
            *translate_y = y(*translate_y);
            if let Some(clip_rect) = clip_rect {
                clip(clip_rect, false);
            }
            for child in children {
                transform_primitive(child, scale_x, scale_y, 0.0, 0.0, false)?;
            }
        }
        Prim::StrokeStyle { children, .. } => {
            for child in children {
                transform_primitive(child, scale_x, scale_y, offset_x, offset_y, apply_offset)?;
            }
        }
    }
    Ok(())
}

fn transform_path_data(
    data: &str,
    scale_x: f64,
    scale_y: f64,
    offset_x: f64,
    offset_y: f64,
    apply_offset: bool,
) -> Result<String, String> {
    let tokens = data.split_ascii_whitespace().collect::<Vec<_>>();
    let mut output = Vec::with_capacity(tokens.len());
    let mut command = None;
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].len() == 1
            && tokens[index]
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
        {
            let next = tokens[index].as_bytes()[0] as char;
            if !matches!(
                next,
                'M' | 'L' | 'H' | 'V' | 'C' | 'S' | 'Q' | 'T' | 'A' | 'Z'
            ) {
                return Err(format!(
                    "layer cannot align unsupported path command {next}"
                ));
            }
            output.push(next.to_string());
            command = Some(next);
            index += 1;
            if next == 'Z' {
                command = None;
            }
            continue;
        }
        let Some(active) = command else {
            return Err("layer cannot align malformed path data".into());
        };
        let count = match active {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'A' => 7,
            _ => return Err("layer cannot align malformed path data".into()),
        };
        let mut values = Vec::with_capacity(count);
        for token in tokens.iter().skip(index).take(count) {
            let value = token
                .parse::<f64>()
                .map_err(|_| "layer cannot align malformed path coordinates".to_string())?;
            values.push(value);
        }
        if values.len() != count {
            return Err("layer cannot align malformed path data".into());
        }
        match active {
            'M' | 'L' | 'T' => {
                values[0] = values[0] * scale_x + if apply_offset { offset_x } else { 0.0 };
                values[1] = values[1] * scale_y + if apply_offset { offset_y } else { 0.0 };
            }
            'H' => values[0] = values[0] * scale_x + if apply_offset { offset_x } else { 0.0 },
            'V' => values[0] = values[0] * scale_y + if apply_offset { offset_y } else { 0.0 },
            'C' => {
                for pair in values.as_chunks_mut::<2>().0 {
                    pair[0] = pair[0] * scale_x + if apply_offset { offset_x } else { 0.0 };
                    pair[1] = pair[1] * scale_y + if apply_offset { offset_y } else { 0.0 };
                }
            }
            'S' | 'Q' => {
                for pair in values.as_chunks_mut::<2>().0 {
                    pair[0] = pair[0] * scale_x + if apply_offset { offset_x } else { 0.0 };
                    pair[1] = pair[1] * scale_y + if apply_offset { offset_y } else { 0.0 };
                }
            }
            'A' => {
                values[0] *= scale_x.abs();
                values[1] *= scale_y.abs();
                values[5] = values[5] * scale_x + if apply_offset { offset_x } else { 0.0 };
                values[6] = values[6] * scale_y + if apply_offset { offset_y } else { 0.0 };
            }
            _ => unreachable!(),
        }
        output.extend(values.into_iter().map(crate::num::fmt_num));
        index += count;
        if active == 'M' {
            command = Some('L');
        }
    }
    Ok(output.join(" "))
}

fn split_layer_scene_items(
    items: &[Prim],
    spec: &ChartSpec,
    explicit_mark_count: Option<usize>,
    plot: PlotRect,
) -> (Vec<Prim>, Vec<Prim>, Vec<Prim>, Vec<Prim>) {
    let mut marks = Vec::new();
    let mut y_guides = Vec::new();
    let mut x_guides = Vec::new();
    let mut titles = Vec::new();
    let explicit_mark_start = explicit_mark_count.map(|count| items.len().saturating_sub(count));
    for (index, item) in items.iter().enumerate() {
        let is_mark = explicit_mark_start.map_or_else(
            || is_mark_primitive(item, &spec.kind, plot),
            |mark_start| index >= mark_start,
        );
        if is_mark {
            marks.push(item.clone());
        } else if is_title_primitive(item, spec.title.as_deref()) {
            titles.push(item.clone());
        } else if let Some((x, y, rotate_deg)) = guide_text(item) {
            if x < plot.left - 1.0 || rotate_deg.is_some_and(|degree| degree.abs() > 45.0) {
                y_guides.push(item.clone());
            } else if y >= plot.bottom {
                x_guides.push(item.clone());
            }
        }
    }
    (marks, y_guides, x_guides, titles)
}

fn layer_guides(
    items: Vec<Prim>,
    spec: &ChartSpec,
    explicit_mark_count: Option<usize>,
    plot: PlotRect,
) -> Vec<Prim> {
    let explicit_mark_start = explicit_mark_count.map(|count| items.len().saturating_sub(count));
    items
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let is_mark = explicit_mark_start.map_or_else(
                || is_mark_primitive(&item, &spec.kind, plot),
                |mark_start| index >= mark_start,
            );
            (!is_mark).then_some(item)
        })
        .collect()
}

fn is_title_primitive(prim: &Prim, title: Option<&str>) -> bool {
    let Some(title) = title else { return false };
    match prim {
        Prim::Text { content, .. } => content == title,
        Prim::StyledText(text) => text.content == title,
        _ => false,
    }
}

/// Position and rotation of a text primitive (tick labels, and axis titles with a font of
/// their own).
fn guide_text(prim: &Prim) -> Option<(f64, f64, Option<f64>)> {
    match prim {
        Prim::Text {
            x, y, rotate_deg, ..
        } => Some((*x, *y, *rotate_deg)),
        Prim::StyledText(text) => Some((text.x, text.y, text.rotate_deg)),
        _ => None,
    }
}

/// The mutable x, y, anchor and rotation of a text primitive.
fn guide_text_mut(prim: &mut Prim) -> Option<(&mut f64, &mut f64, &mut Anchor, &mut Option<f64>)> {
    match prim {
        Prim::Text {
            x,
            y,
            anchor,
            rotate_deg,
            ..
        } => Some((x, y, anchor, rotate_deg)),
        Prim::StyledText(text) => {
            let text = text.as_mut();
            Some((
                &mut text.x,
                &mut text.y,
                &mut text.anchor,
                &mut text.rotate_deg,
            ))
        }
        _ => None,
    }
}

fn is_mark_primitive(prim: &Prim, kind: &ChartKind, plot: PlotRect) -> bool {
    match kind {
        ChartKind::Bar { .. } => match prim {
            Prim::ClippedPath { fill: Some(_), .. } => true,
            // Square bars are plain rectangles, like the background and legend swatches
            // around the plot.
            Prim::Rect { x, y, w, h, .. } => {
                plot.touches(*x, *y, *w, *h) && !(*x < plot.left && *y < plot.top)
            }
            _ => false,
        },
        ChartKind::Line { .. } | ChartKind::Trail => matches!(
            prim,
            Prim::Path { fill: Some(_), .. }
                // Lines with a Vega `interpolate` curve; frames never emit styled paths.
                | Prim::StyledPath { .. }
                | Prim::ClippedPath { fill: Some(_), .. }
                | Prim::Polyline { .. }
                | Prim::StyledPolyline { .. }
                | Prim::Circle { .. }
                | Prim::ClippedCircle { .. }
        ),
        ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square => {
            matches!(
                prim,
                Prim::Circle { .. }
                    | Prim::ClippedCircle { .. }
                    | Prim::Path { fill: Some(_), .. }
                    | Prim::ClippedPath { fill: Some(_), .. }
            )
        }
        ChartKind::VegaImage(_) => matches!(prim, Prim::Image { .. }),
        ChartKind::VegaTick(_) => matches!(prim, Prim::Rect { .. }),
        ChartKind::VegaRect { .. } => matches!(prim, Prim::Rect { .. }),
        // These report their own mark count.
        ChartKind::ErrorMark(_) | ChartKind::VegaBoxPlot(_) | ChartKind::VegaText(_) => false,
        _ => false,
    }
}

fn position_y_axis_guides(guides: &mut [Prim], width: f64) {
    for guide in guides {
        if let Some((x, _, anchor, rotate_deg)) = guide_text_mut(guide) {
            *x = if rotate_deg.is_some() {
                width - 14.0
            } else {
                width - 34.0
            };
            *anchor = match (rotate_deg.is_some(), *anchor) {
                (false, _) => Anchor::Start,
                // A title that turns to read downwards keeps its span on the axis.
                (true, Anchor::Start) => Anchor::End,
                (true, Anchor::Middle) => Anchor::Middle,
                (true, Anchor::End) => Anchor::Start,
            };
            if rotate_deg.is_some() {
                *rotate_deg = Some(90.0);
            }
        }
    }
}

fn position_x_axis_guides(guides: &mut [Prim], index: usize, title_height: f64) {
    let y = crate::layout::common::OUTER_PAD
        + crate::layout::common::LABEL_FONT
        + title_height
        + (index.saturating_sub(1) as f64) * 18.0;
    for guide in guides {
        if let Some((_, label_y, _, rotate_deg)) = guide_text_mut(guide)
            && rotate_deg.is_none()
        {
            *label_y = y;
        }
    }
}

/// Moves point, circle, square and text marks on a point-scale axis (their axis carries
/// `point_labels`) onto the layer's shared category domain. Returns false for other axes.
///
/// A point scale with padding 0.5 puts index `i` of `n` at `(i + 0.5) / n`, the center of
/// Vega-Lite's default band, so the marks line up with bars on the same domain. The y
/// labels run bottom-up (the layout's y grows upwards) while `domain` runs top-down.
fn remap_point_scale(spec: &mut ChartSpec, channel: &str, domain: &[String]) -> bool {
    if !matches!(
        spec.kind,
        ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square | ChartKind::VegaText(_)
    ) {
        return false;
    }
    let is_x = channel == "x";
    let axis = if is_x { &spec.x_axis } else { &spec.y_axis };
    if axis.ticks.point_labels.is_empty() {
        return false;
    }
    let mut labels = domain.to_vec();
    if !is_x {
        labels.reverse();
    }
    let mut positions = HashMap::with_capacity(labels.len());
    for (index, label) in labels.iter().enumerate() {
        positions.entry(label.as_str()).or_insert(index as f64);
    }
    let old_labels = axis.ticks.point_labels.clone();
    let remap = |value: &mut f64| {
        let label = (value.is_finite() && *value >= 0.0)
            .then(|| old_labels.get(value.round() as usize))
            .flatten();
        *value = label
            .and_then(|label| positions.get(label.as_str()).copied())
            .unwrap_or(f64::NAN);
    };
    match &mut spec.kind {
        ChartKind::VegaText(data) => {
            for mark in &mut data.marks {
                remap(if is_x {
                    &mut mark.point.x
                } else {
                    &mut mark.point.y
                });
            }
        }
        _ => {
            for point in spec.series.iter_mut().flat_map(|series| &mut series.points) {
                remap(if is_x { &mut point.x } else { &mut point.y });
            }
        }
    }
    let axis = if is_x {
        &mut spec.x_axis
    } else {
        &mut spec.y_axis
    };
    axis.ticks.point_labels = labels;
    true
}

pub(crate) fn apply_leaf_domains(spec: &mut ChartSpec, domains: &crate::ir::VegaLeafScaleDomains) {
    apply_axis_domain(spec, "x", domains.x.as_ref());
    apply_axis_domain(spec, "y", domains.y.as_ref());
}

fn apply_axis_domain(
    spec: &mut ChartSpec,
    channel: &str,
    domain: Option<&crate::ir::VegaScaleDomain>,
) {
    let Some(domain) = domain else { return };
    match domain {
        crate::ir::VegaScaleDomain::Numeric { min, max } => {
            let axis = if channel == "x" {
                &mut spec.x_axis
            } else {
                &mut spec.y_axis
            };
            // The union of the views' data domains gets the scale's zero and nice, as
            // Vega applies them after merging domains.
            let (mut min, mut max) = (*min, *max);
            if axis.begin_at_zero {
                min = min.min(0.0);
                max = max.max(0.0);
            }
            if axis.ticks.vega.is_some_and(|vega| vega.nice) {
                if max <= min {
                    max = min + 1.0;
                }
                (min, max) = crate::scale::vega_nice_domain(min, max);
            }
            axis.min = Some(min);
            axis.max = Some(max);
        }
        crate::ir::VegaScaleDomain::Temporal {
            min_millis,
            max_millis,
        } => {
            let axis = if channel == "x" {
                &mut spec.x_axis
            } else {
                &mut spec.y_axis
            };
            axis.min = Some(*min_millis as f64);
            axis.max = Some(*max_millis as f64);
        }
        crate::ir::VegaScaleDomain::Categories(categories) => {
            remap_categories(spec, channel, categories);
        }
    }
}

/// Move the vertices of a path with several values per category to the categories of a
/// shared domain (`positions[old] = new`), in the order of that domain.
fn remap_path_rows(series: &mut crate::ir::Series, positions: &[Option<usize>]) {
    let mut rows: Vec<(usize, usize)> = (0..series.values.len())
        .filter_map(|index| {
            let category = positions
                .get(series.category_of(index))
                .copied()
                .flatten()?;
            Some((category, index))
        })
        .collect();
    rows.sort_by_key(|&(category, _)| category);
    series.values = rows
        .iter()
        .map(|&(_, index)| series.values[index])
        .collect();
    if let Some(widths) = series.trail_widths.as_deref_mut() {
        *widths = rows
            .iter()
            .map(|&(_, index)| widths.get(index).copied().unwrap_or(1.0))
            .collect();
    }
    if let Some(style) = series.line_style.as_deref_mut() {
        if !style.absent_categories.is_empty() {
            style.absent_categories = rows
                .iter()
                .map(|&(_, index)| style.absent_categories.get(index) == Some(&true))
                .collect();
        }
        style.row_categories = rows.into_iter().map(|(category, _)| category).collect();
    }
}

fn remap_categories(spec: &mut ChartSpec, channel: &str, domain: &[String]) {
    if remap_point_scale(spec, channel, domain) {
        return;
    }
    let category_axis = match &spec.kind {
        ChartKind::Bar {
            horizontal: true, ..
        } => channel == "y",
        ChartKind::Bar {
            horizontal: false, ..
        }
        | ChartKind::Line { .. }
        | ChartKind::Trail
        | ChartKind::Mixed { .. } => channel == "x",
        ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square => false,
        ChartKind::VegaRect { .. } => true,
        ChartKind::VegaRule(data) => {
            if channel == "x" {
                !data.x_categories.is_empty()
            } else {
                !data.y_categories.is_empty()
            }
        }
        ChartKind::VegaTick(data) => {
            if channel == "x" {
                !data.x_categories.is_empty()
            } else {
                !data.y_categories.is_empty()
            }
        }
        ChartKind::ErrorMark(data) => {
            if data.orient == crate::ir::ErrorMarkOrient::Vertical {
                channel == "x"
            } else {
                channel == "y"
            }
        }
        ChartKind::VegaBoxPlot(data) => {
            if data.orient == crate::ir::VegaBoxPlotOrient::Vertical {
                channel == "x"
            } else {
                channel == "y"
            }
        }
        _ => false,
    };
    if !category_axis {
        return;
    }
    let previous = match (&spec.kind, channel) {
        (ChartKind::VegaRect { x_labels, .. }, "x") => x_labels.clone(),
        (ChartKind::VegaRect { y_labels, .. }, "y") => y_labels.clone(),
        (ChartKind::VegaBoxPlot(data), "x" | "y") => data.categories.clone(),
        (ChartKind::VegaRule(data), "x") => data.x_categories.clone(),
        (ChartKind::VegaRule(data), "y") => data.y_categories.clone(),
        (ChartKind::VegaTick(data), "x") => data.x_categories.clone(),
        (ChartKind::VegaTick(data), "y") => data.y_categories.clone(),
        _ => spec.categories.clone(),
    };
    if previous == domain {
        spec.categories = domain.to_vec();
        return;
    }
    let mut domain_positions = HashMap::with_capacity(domain.len());
    for (index, category) in domain.iter().enumerate() {
        // Like slice::position, keep the first index if a domain contains duplicates.
        domain_positions.entry(category.as_str()).or_insert(index);
    }
    let positions = previous
        .iter()
        .map(|category| domain_positions.get(category.as_str()).copied())
        .collect::<Vec<_>>();
    let per_category_values = !matches!(
        &spec.kind,
        ChartKind::ErrorMark(_)
            | ChartKind::VegaBoxPlot(_)
            | ChartKind::VegaRect { .. }
            | ChartKind::VegaRule(_)
            | ChartKind::VegaTick(_)
    );
    let is_path = matches!(spec.kind, ChartKind::Line { .. } | ChartKind::Trail);
    if per_category_values {
        for series in &mut spec.series {
            if series.row_categories().is_some() {
                remap_path_rows(series, &positions);
                continue;
            }
            if is_path {
                // The path passes over the categories that only other views have.
                let old = crate::layout::common::absent_categories(series);
                let mut absent = vec![true; domain.len()];
                for (old_index, new_index) in positions.iter().enumerate() {
                    if let Some(new_index) = new_index {
                        absent[*new_index] = old.get(old_index) == Some(&true);
                    }
                }
                crate::layout::common::set_absent_categories(series, absent);
            }
            let mut values = vec![f64::NAN; domain.len()];
            let mut trail_widths = series
                .trail_widths
                .as_ref()
                .map(|_| vec![1.0; domain.len()]);
            for (old_index, new_index) in positions.iter().enumerate() {
                let Some(new_index) = new_index else {
                    continue;
                };
                if let Some(value) = series.values.get(old_index) {
                    values[*new_index] = *value;
                }
                if let (Some(widths), Some(width)) = (
                    trail_widths.as_mut(),
                    series
                        .trail_widths
                        .as_ref()
                        .and_then(|widths| widths.get(old_index)),
                ) {
                    widths[*new_index] = *width;
                }
            }
            series.values = values;
            if let Some(widths) = trail_widths {
                series.trail_widths = Some(Box::new(widths));
            }
        }
    }
    match &mut spec.kind {
        ChartKind::VegaRect {
            x_labels,
            y_labels,
            cells,
        } => {
            if channel == "x" {
                let old_cells = cells.clone();
                for (row_index, row_cells) in cells.iter_mut().enumerate() {
                    let mut expanded = vec![None; domain.len()];
                    if let Some(old_row) = old_cells.get(row_index) {
                        for (old_column, new_column) in positions.iter().enumerate() {
                            if let (Some(new_column), Some(cell)) =
                                (new_column, old_row.get(old_column))
                            {
                                expanded[*new_column] = *cell;
                            }
                        }
                    }
                    *row_cells = expanded;
                }
                *x_labels = domain.to_vec();
            } else {
                let old_cells = cells.clone();
                let columns = x_labels.len();
                let mut expanded = vec![vec![None; columns]; domain.len()];
                for (old_row, new_row) in positions.iter().enumerate() {
                    if let (Some(new_row), Some(row)) = (new_row, old_cells.get(old_row)) {
                        expanded[*new_row] = row.clone();
                    }
                }
                *cells = expanded;
                *y_labels = domain.to_vec();
            }
        }
        ChartKind::VegaBoxPlot(data) => {
            for group in &mut data.groups {
                group.category_index = group
                    .category_index
                    .and_then(|index| positions.get(index).copied().flatten());
            }
            data.categories = domain.to_vec();
        }
        ChartKind::ErrorMark(data) => {
            let category_channel = if data.orient == crate::ir::ErrorMarkOrient::Vertical {
                "x"
            } else {
                "y"
            };
            if channel == category_channel {
                for range in &mut data.ranges {
                    if let crate::ir::ErrorPosition::Category(index) = &mut range.position {
                        *index = positions
                            .get(*index)
                            .and_then(|position| *position)
                            .unwrap_or(*index);
                    }
                }
            }
        }
        ChartKind::VegaRule(data) => {
            let category_channel = if channel == "x" {
                &mut data.x_categories
            } else {
                &mut data.y_categories
            };
            for segment in &mut data.segments {
                let endpoints = if channel == "x" {
                    [&mut segment.x1, &mut segment.x2]
                } else {
                    [&mut segment.y1, &mut segment.y2]
                };
                for endpoint in endpoints {
                    if let crate::ir::VegaRulePosition::Category(index) = endpoint {
                        *index = positions
                            .get(*index)
                            .and_then(|position| *position)
                            .unwrap_or(*index);
                    }
                }
            }
            *category_channel = domain.to_vec();
        }
        ChartKind::VegaTick(data) => {
            let category_channel = if channel == "x" {
                &mut data.x_categories
            } else {
                &mut data.y_categories
            };
            for mark in &mut data.marks {
                let position = if channel == "x" {
                    &mut mark.x
                } else {
                    &mut mark.y
                };
                if let crate::ir::VegaTickPosition::Category(index) = position {
                    *index = positions
                        .get(*index)
                        .and_then(|position| *position)
                        .unwrap_or(*index);
                }
            }
            *category_channel = domain.to_vec();
        }
        _ => {}
    }
    spec.categories = domain.to_vec();
}

fn background_rect(width: f64, height: f64, fill: Color) -> Prim {
    Prim::Rect {
        x: 0.0,
        y: 0.0,
        w: width,
        h: height,
        fill,
    }
}

fn title_primitive(title: &str, width: f64) -> Prim {
    Prim::Text {
        x: width / 2.0,
        y: crate::layout::common::OUTER_PAD + crate::layout::common::TITLE_FONT,
        size: crate::layout::common::TITLE_FONT,
        anchor: Anchor::Middle,
        fill: crate::layout::common::INK,
        content: title.to_owned(),
        rotate_deg: None,
    }
}

fn path_prefix(path: &str) -> String {
    if path.is_empty() {
        "root: ".to_owned()
    } else {
        format!("{path}: ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::vegalite;

    #[test]
    fn titles_of_independent_y_axes_keep_their_span_when_turned() {
        let text = |anchor, rotate_deg| Prim::Text {
            x: 10.0,
            y: 60.0,
            size: 11.0,
            anchor,
            fill: Color {
                r: 0,
                g: 0,
                b: 0,
                a: 1.0,
            },
            content: "Value".into(),
            rotate_deg,
        };
        let mut guides = [
            text(Anchor::Start, Some(-90.0)),
            text(Anchor::Middle, Some(-90.0)),
            text(Anchor::End, Some(-90.0)),
            // A tick label.
            text(Anchor::End, None),
        ];
        position_y_axis_guides(&mut guides, 200.0);
        let placed: Vec<_> = guides
            .iter()
            .filter_map(|guide| match guide {
                Prim::Text {
                    anchor, rotate_deg, ..
                } => Some((*anchor, *rotate_deg)),
                _ => None,
            })
            .collect();
        assert_eq!(
            placed,
            [
                (Anchor::End, Some(90.0)),
                (Anchor::Middle, Some(90.0)),
                (Anchor::Start, Some(90.0)),
                (Anchor::Start, None),
            ]
        );
    }

    #[test]
    fn line_marks_exclude_stroked_frame_paths() {
        let kind = ChartKind::Line {
            stacked: false,
            stacked_missing_values_are_gaps: false,
            layered_overlays: false,
        };
        let ink = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        // A categorical grid is a stroked path from the frame, not a data mark.
        let grid = Prim::Path {
            d: "M 10 0 L 10 100".into(),
            fill: None,
            stroke: Some(ink),
            stroke_width: 1.0,
        };
        let curve = Prim::StyledPath {
            d: "M 0 0 C 10 10 20 10 30 0".into(),
            stroke: ink,
            stroke_width: 2.0,
            dash: Vec::new(),
            dash_offset: 0.0,
        };
        let plot = PlotRect {
            left: 0.0,
            top: 0.0,
            right: 100.0,
            bottom: 100.0,
        };
        assert!(!is_mark_primitive(&grid, &kind, plot));
        assert!(is_mark_primitive(&curve, &kind, plot));
    }

    #[test]
    fn category_remap_moves_rect_cells_with_their_labels() {
        let mut spec = vegalite::parse(
            r#"{"mark":"rect","data":{"values":[{"x":"A","y":"row","v":1},{"x":"B","y":"row","v":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"nominal"},"color":{"field":"v","type":"quantitative"}}}"#,
            true,
        )
        .expect("rect parses");
        let ChartKind::VegaRect { cells, .. } = &spec.kind else {
            panic!("rect kind is preserved")
        };
        let original = cells[0].clone();

        remap_categories(&mut spec, "x", &["B".into(), "A".into(), "C".into()]);

        let ChartKind::VegaRect {
            x_labels, cells, ..
        } = &spec.kind
        else {
            panic!("rect kind is preserved")
        };
        assert_eq!(x_labels, &["B", "A", "C"]);
        assert_eq!(cells[0], [original[1], original[0], None]);
    }

    #[test]
    fn category_remap_moves_boxplot_groups_with_their_labels() {
        let mut spec = vegalite::parse(
            include_str!("../../../../examples/specs/vegalite-boxplot.json"),
            false,
        )
        .expect("boxplot parses");
        let ChartKind::VegaBoxPlot(data) = &spec.kind else {
            panic!("boxplot kind is preserved")
        };
        assert_eq!(data.categories, ["North", "South"]);
        let original_positions = data
            .groups
            .iter()
            .map(|group| group.category_index)
            .collect::<Vec<_>>();

        remap_categories(&mut spec, "x", &["South".into(), "North".into()]);

        let ChartKind::VegaBoxPlot(data) = &spec.kind else {
            panic!("boxplot kind is preserved")
        };
        assert_eq!(data.categories, ["South", "North"]);
        for (group, old_position) in data.groups.iter().zip(original_positions) {
            assert_eq!(group.category_index, old_position.map(|index| 1 - index));
        }
    }

    #[test]
    fn category_remap_keeps_error_range_centers_aligned() {
        let mut spec = vegalite::parse(
            r#"{"mark":"errorbar","data":{"values":[{"x":"A","lo":2,"hi":8}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"}}}"#,
            true,
        )
        .expect("errorbar parses");
        let centers = spec.series[0].values.clone();

        remap_categories(&mut spec, "x", &["B".into(), "A".into()]);

        assert_eq!(spec.series[0].values, centers);
        let ChartKind::ErrorMark(data) = &spec.kind else {
            panic!("errorbar kind is preserved")
        };
        assert_eq!(
            data.ranges[0].position,
            crate::ir::ErrorPosition::Category(1)
        );
    }

    #[test]
    fn category_remap_keeps_trail_widths_aligned_with_values() {
        let mut spec = vegalite::parse(
            r#"{"mark":"trail","data":{"values":[{"x":"B","y":10,"size":0},{"x":"A","y":5,"size":90}]},"encoding":{"x":{"field":"x","type":"nominal","sort":null},"y":{"field":"y","type":"quantitative"},"size":{"field":"size","type":"quantitative"}}}"#,
            true,
        )
        .expect("trail parses");
        assert_eq!(spec.categories, ["B", "A"]);
        assert_eq!(spec.series[0].values, [10.0, 5.0]);
        assert_eq!(spec.series[0].trail_widths_slice(), [1.0, 4.0]);

        remap_categories(&mut spec, "x", &["A".into(), "B".into(), "C".into()]);

        assert_eq!(spec.series[0].values[0..2], [5.0, 10.0]);
        assert!(spec.series[0].values[2].is_nan());
        assert_eq!(spec.series[0].trail_widths_slice(), [4.0, 1.0, 1.0]);
    }
}
