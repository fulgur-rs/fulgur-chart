//! Scene composition for recursive Vega-Lite layer and concat views.

use super::vega_axes;
use crate::guard::InputLimits;
use crate::ir::{ChartKind, ChartSpec, Color, VegaCompositionLeaf, VegaCompositionNode};
use crate::scene::{ClipRect, Prim};
use crate::text::TextMeasurer;
use std::collections::HashMap;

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
            let frame = crate::layout::bar::horizontal_bar_frame(spec, measurer, None);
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
        ChartKind::GeoShape { .. } => {
            let viewport = crate::layout::common::map_viewport(spec);
            (
                viewport.x,
                viewport.y,
                viewport.x + viewport.w,
                viewport.y + viewport.h,
            )
        }
        ChartKind::VegaRect { .. } => crate::layout::vega_rect::plot_rect(spec),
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
            let frame = crate::layout::vega_boxplot::compute_frame(spec);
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
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) items: Vec<Prim>,
    pub(super) plot_rect: Option<PlotRect>,
    /// How far the axes reach from the view.
    pub(super) axes: vega_axes::AxisReach,
    /// How many pieces dash patterns cut the lines of the axes into.
    pub(super) axis_dashes: f64,
}

pub(super) fn background(node: &VegaCompositionNode) -> Option<Color> {
    match node {
        VegaCompositionNode::Unit(leaf) => leaf.spec.theme.background,
        VegaCompositionNode::Layer(layer) => layer.background,
        VegaCompositionNode::Concat(concat) => concat.background,
    }
}

/// The chart of a leaf on its canvas cell, with its shared scales in place.
fn leaf_canvas(leaf: &VegaCompositionLeaf) -> ChartSpec {
    let mut spec = (*leaf.spec).clone();
    // Composition dimensions describe the complete view cell. Existing temporal standalone
    // charts use PlotArea sizing, so normalize composition leaves to the same explicit cell
    // dimensions before sharing their plot frame.
    spec.size_mode = crate::ir::SizeMode::Canvas;
    spec.theme.background = None;
    apply_leaf_domains(&mut spec, &leaf.scales);
    spec
}

/// How much of an axis a view draws.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum AxisPart {
    #[default]
    Whole,
    /// Its other parts stand beside all views of a facet.
    Grid,
}

/// What is drawn of the axes of a view.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ViewParts {
    pub(super) x_axis: AxisPart,
    pub(super) y_axis: AxisPart,
}

/// Pass the axes of a unit view or a layer to `each`, with the plot they stand beside.
pub(super) fn with_axes(
    node: &VegaCompositionNode,
    measurer: &TextMeasurer<'_>,
    each: impl FnOnce(&[vega_axes::ViewAxis<'_>], PlotRect),
) {
    match node {
        VegaCompositionNode::Unit(leaf) => {
            let spec = leaf_canvas(leaf);
            let spec = super::vega_view::resolve(&spec, measurer);
            vega_axes::with_unit_axes(&spec, measurer, each);
        }
        VegaCompositionNode::Layer(layer) => {
            if let Some(plot) = layer_plot(layer, measurer) {
                vega_axes::with_layer_axes(layer, plot, measurer, &leaf_canvas, |axes| {
                    each(axes, plot);
                });
            }
        }
        VegaCompositionNode::Concat(_) => {}
    }
}

/// The plot that all views of a layer share.
fn layer_plot(layer: &crate::ir::VegaLayerNode, measurer: &TextMeasurer<'_>) -> Option<PlotRect> {
    let plots = layer.children.iter().map(|child| match child {
        VegaCompositionNode::Unit(leaf) => plot_rect_for_spec(&leaf_canvas(leaf), measurer),
        VegaCompositionNode::Layer(layer) => layer_plot(layer, measurer),
        VegaCompositionNode::Concat(_) => None,
    });
    plots.reduce(|a, b| a?.intersection(b?)).flatten()
}

/// Lay out a unit view or a layer with its axes on its canvas cell, without the background,
/// the title and the legends around it.
pub(super) fn build_view(
    node: &VegaCompositionNode,
    parts: ViewParts,
    measurer: &TextMeasurer<'_>,
    limits: &InputLimits,
) -> Result<VegaNodeLayout, String> {
    let canvas = |leaf: &VegaCompositionLeaf| {
        let mut spec = leaf_canvas(leaf);
        for (axis, look) in [
            (&mut spec.x_axis, parts.x_axis),
            (&mut spec.y_axis, parts.y_axis),
        ] {
            if look == AxisPart::Grid {
                axis.ticks.vega_look_mut().grid_only = true;
            }
        }
        spec
    };
    match node {
        VegaCompositionNode::Unit(leaf) => {
            let spec = canvas(leaf);
            let scene = crate::layout::build_scene_checked_with_limits(&spec, measurer, limits)
                .map_err(|error| format!("{}: {error}", leaf.path))?;
            let axes = vega_axes::unit_axes(&spec, measurer);
            Ok(VegaNodeLayout {
                width: scene.width,
                height: scene.height,
                items: scene.items,
                plot_rect: plot_rect_for_spec(&spec, measurer),
                axes: axes.reach,
                axis_dashes: axes.dashes,
            })
        }
        VegaCompositionNode::Layer(layer) => {
            let mut layout = build_marks(node, measurer, limits)?;
            if let Some(plot) = layout.plot_rect {
                let axes = vega_axes::layer_axes(layer, plot, measurer, &canvas);
                layout.axes = axes.reach;
                layout.axis_dashes = axes.dashes;
                layout.items = axes.around(layout.items);
            }
            // A layer child's background fills the view, under the axes.
            if let (Some(plot), Some(fill)) = (
                layout.plot_rect,
                layer.children.first().and_then(background),
            ) {
                layout.items.insert(0, view_background(plot, fill));
            }
            Ok(layout)
        }
        VegaCompositionNode::Concat(concat) => Err(format!(
            "{}a concatenation is not a view",
            path_prefix(&concat.path)
        )),
    }
}

fn view_background(plot: PlotRect, fill: Color) -> Prim {
    Prim::Rect {
        x: plot.left,
        y: plot.top,
        w: plot.right - plot.left,
        h: plot.bottom - plot.top,
        fill,
    }
}

/// The marks of a layer child without any axes.
fn build_marks(
    node: &VegaCompositionNode,
    measurer: &TextMeasurer<'_>,
    limits: &InputLimits,
) -> Result<VegaNodeLayout, String> {
    let layer = match node {
        VegaCompositionNode::Unit(leaf) => {
            let spec = leaf_canvas(leaf);
            let scene = crate::layout::build_marks_checked(&spec, measurer, limits)
                .map_err(|error| format!("{}: {error}", leaf.path))?;
            return Ok(VegaNodeLayout {
                width: scene.width,
                height: scene.height,
                items: scene.items,
                plot_rect: plot_rect_for_spec(&spec, measurer),
                axes: Default::default(),
                axis_dashes: 0.0,
            });
        }
        VegaCompositionNode::Layer(layer) => layer,
        VegaCompositionNode::Concat(concat) => {
            return Err(format!(
                "{}a concatenation is not a view",
                path_prefix(&concat.path)
            ));
        }
    };
    let mut children = Vec::with_capacity(layer.children.len());
    let mut common: Option<PlotRect> = None;
    for (index, node) in layer.children.iter().enumerate() {
        let child = build_marks(node, measurer, limits)?;
        if (child.width - layer.width).abs() > f64::EPSILON
            || (child.height - layer.height).abs() > f64::EPSILON
        {
            return Err(format!(
                "{}layer child {index} has dimensions {}×{}, expected {}×{}",
                path_prefix(&layer.path),
                child.width,
                child.height,
                layer.width,
                layer.height
            ));
        }
        let rect = child.plot_rect.ok_or_else(|| {
            format!(
                "{}layer child {index} has no Cartesian plot rectangle",
                path_prefix(&layer.path)
            )
        })?;
        common = Some(match common {
            Some(parent) => parent.intersection(rect).ok_or_else(|| {
                format!(
                    "{}layer child plot rectangles do not overlap at child {index}",
                    path_prefix(&layer.path)
                )
            })?,
            None => rect,
        });
        children.push((node, child.items, rect));
    }
    let common = common.expect("layer has at least one child");
    let mut items = Vec::with_capacity(children.len());
    for (index, (node, mut marks, rect)) in children.into_iter().enumerate() {
        if let Some(fill) = background(node)
            && index > 0
            && !matches!(node, VegaCompositionNode::Unit(_))
        {
            items.push(view_background(common, fill));
        }
        transform_layer_scene_to_rect(&mut marks, rect, common)
            .map_err(|error| format!("{}{error}", path_prefix(&layer.path)))?;
        items.push(Prim::Group {
            translate_x: 0.0,
            translate_y: 0.0,
            clip: None,
            children: marks,
        });
    }
    Ok(VegaNodeLayout {
        width: layer.width,
        height: layer.height,
        items,
        plot_rect: Some(common),
        axes: Default::default(),
        axis_dashes: 0.0,
    })
}

fn transform_layer_scene_to_rect(
    items: &mut [Prim],
    from: PlotRect,
    to: PlotRect,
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
        transform_primitive(item, scale_x, scale_y, offset_x, offset_y, true)?;
    }
    Ok(())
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
        Prim::Path { d, .. } | Prim::EvenOddPath { d, .. } | Prim::StyledPath { d, .. } => {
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
        Prim::GradientShape(shape) => {
            shape.d =
                transform_path_data(&shape.d, scale_x, scale_y, offset_x, offset_y, apply_offset)?;
        }
        Prim::GradientRect(rect) => {
            rect.x = x(rect.x);
            rect.y = y(rect.y);
            rect.w *= scale_x;
            rect.h *= scale_y;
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
        Prim::Shadow(shadow) => {
            let (left, top, right, bottom) = shadow.bounds;
            shadow.bounds = (x(left), y(top), x(right), y(bottom));
            shadow.offset = (shadow.offset.0 * scale_x, shadow.offset.1 * scale_y);
            shadow.blur *= scale_x.abs().max(scale_y.abs());
            for child in &mut shadow.children {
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
    let own = if channel == "x" {
        &spec.x_axis
    } else {
        &spec.y_axis
    };
    if own.ticks.vega_fixed.is_some() {
        return;
    }
    match domain {
        crate::ir::VegaScaleDomain::Numeric { min, max } => {
            let axis = if channel == "x" {
                &mut spec.x_axis
            } else {
                &mut spec.y_axis
            };
            // The union of the views' data domains gets the scale's zero and bounds, as
            // Vega applies them after merging domains. Its ticks add padding and nice.
            let (mut min, mut max) = (*min, *max);
            let scale = axis.ticks.vega_scale.as_deref();
            // The domain of the spec is on the axis already.
            if scale.is_some_and(|scale| scale.domain.is_some()) {
                return;
            }
            if axis.begin_at_zero {
                min = min.min(0.0);
                max = max.max(0.0);
            }
            if let Some(scale) = scale {
                min = scale.domain_min.unwrap_or(min);
                max = scale.domain_max.unwrap_or(max);
            }
            // The ticks of a log scale open up a single value without reaching zero.
            let single_log = max == min
                && axis.ticks.vega.is_some_and(|vega| {
                    matches!(vega.curve, crate::ir::VegaScaleCurve::Log { .. })
                });
            if max <= min && !single_log && axis.ticks.vega.is_some_and(|vega| vega.nice) {
                max = min + 1.0;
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
            // Like a numeric domain: the scale's own bounds stay.
            let scale = axis.ticks.vega_scale.as_deref();
            if scale.is_some_and(|scale| scale.domain.is_some()) {
                return;
            }
            let bound = |own: fn(&crate::ir::VegaScaleSpec) -> Option<f64>, shared: i64| {
                scale.and_then(own).unwrap_or(shared as f64)
            };
            axis.min = Some(bound(|scale| scale.domain_min, *min_millis));
            axis.max = Some(bound(|scale| scale.domain_max, *max_millis));
        }
        crate::ir::VegaScaleDomain::Categories(categories) => {
            remap_categories(spec, channel, categories);
        }
    }
}

/// Move the vertices of a path with several values per category to the categories of a
/// shared domain (`positions[old] = new`), in the order of that domain.
pub(crate) fn remap_path_rows(series: &mut crate::ir::Series, positions: &[Option<usize>]) {
    let mut rows: Vec<(usize, usize)> = (0..series.values.len())
        .filter_map(|index| {
            let category = positions
                .get(series.category_of(index))
                .copied()
                .flatten()?;
            Some((category, index))
        })
        .collect();
    let groups = series
        .line_style
        .as_deref()
        .map(|style| style.path_groups.clone())
        .unwrap_or_default();
    // An `encoding.order` wins over the order of the domain.
    if series
        .line_style
        .as_deref()
        .is_none_or(|style| !style.ordered)
    {
        rows.sort_by_key(|&(category, index)| (groups.get(index).copied(), category));
    }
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
        if !groups.is_empty() {
            style.path_groups = rows.iter().map(|&(_, index)| groups[index]).collect();
        }
        style.row_categories = rows.into_iter().map(|(category, _)| category).collect();
    }
}

/// Move the colors of single categories (`positions[old] = new`). One color is for all of them.
fn remap_colors(colors: &mut Vec<crate::ir::Color>, positions: &[Option<usize>], count: usize) {
    if colors.len() < 2 {
        return;
    }
    // Nothing is drawn where only other views have a category.
    let mut moved = vec![colors[0]; count];
    for (index, position) in positions.iter().enumerate() {
        if let Some(position) = position {
            moved[*position] = colors[index % colors.len()];
        }
    }
    *colors = moved;
}

/// The categories of a discrete `channel` axis from its first one, or `None` for other axes.
#[cfg(feature = "vegalite")]
pub(crate) fn category_labels(spec: &ChartSpec, channel: &str) -> Option<Vec<String>> {
    let axis = if channel == "x" {
        &spec.x_axis
    } else {
        &spec.y_axis
    };
    if !axis.ticks.point_labels.is_empty() {
        let mut labels = axis.ticks.point_labels.clone();
        // The labels of a y axis run upwards.
        if channel == "y" {
            labels.reverse();
        }
        return Some(labels);
    }
    let positions = if channel == "x" {
        &spec.x_positions
    } else {
        &spec.y_positions
    };
    if axis.time.is_some() || !matches!(positions, crate::ir::XPositions::Category) {
        return None;
    }
    has_category_axis(spec, channel).then(|| drawn_categories(spec, channel))
}

fn has_category_axis(spec: &ChartSpec, channel: &str) -> bool {
    match &spec.kind {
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
    }
}

fn drawn_categories(spec: &ChartSpec, channel: &str) -> Vec<String> {
    match (&spec.kind, channel) {
        (ChartKind::VegaRect { x_labels, .. }, "x") => x_labels.clone(),
        (ChartKind::VegaRect { y_labels, .. }, "y") => y_labels.clone(),
        (ChartKind::VegaBoxPlot(data), "x" | "y") => data.categories.clone(),
        (ChartKind::VegaRule(data), "x") => data.x_categories.clone(),
        (ChartKind::VegaRule(data), "y") => data.y_categories.clone(),
        (ChartKind::VegaTick(data), "x") => data.x_categories.clone(),
        (ChartKind::VegaTick(data), "y") => data.y_categories.clone(),
        _ => spec.categories.clone(),
    }
}

/// Move the marks of a discrete axis to the categories of `domain`.
pub(crate) fn remap_categories(spec: &mut ChartSpec, channel: &str, domain: &[String]) {
    if remap_point_scale(spec, channel, domain) || !has_category_axis(spec, channel) {
        return;
    }
    let previous = drawn_categories(spec, channel);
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
        for rows in &mut spec.vega_bar_rows {
            let mut moved = vec![usize::MAX; domain.len()];
            for (row, position) in rows.iter().zip(&positions) {
                if let Some(position) = position {
                    moved[*position] = *row;
                }
            }
            *rows = moved;
        }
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
            // Bars with looks of their own keep them at their new places.
            remap_colors(&mut series.fill, &positions, domain.len());
            remap_colors(&mut series.stroke, &positions, domain.len());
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

pub(super) fn path_prefix(path: &str) -> String {
    if path.is_empty() {
        "root: ".to_owned()
    } else {
        format!("{path}: ")
    }
}

#[cfg(all(test, feature = "vegalite"))]
mod tests {
    use super::*;
    use crate::frontend::vegalite;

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
