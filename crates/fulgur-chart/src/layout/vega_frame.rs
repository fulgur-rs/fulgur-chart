//! The canvas of a Vega-Lite unit view, sized like Vega's `autosize: "pad"`.
//!
//! The view (plot area) has the size the spec asks for. Everything drawn around it (axes,
//! legends, the title, marks that stick out) is measured, each side is rounded up to whole
//! pixels, and the spec's `padding` goes around the result. A title therefore widens the
//! canvas when it is longer than the chart.
//!
//! When the size of the whole image is given instead (`SizeMode::Canvas`), the view takes
//! what the same surroundings leave of it, like `autosize: "fit"` containing the padding.
//! `ViewSide` asks for the same along one side, or for no room around the view at all.

use super::vega_axes::PIXEL_SHIFT as AXIS_SHIFT;
use super::vega_composition::PlotRect;
use crate::guard::InputLimits;
use crate::ir::{
    ChartJsTitle, ChartJsTitleAlign, ChartJsTitlePosition, ChartKind, ChartSpec, LineJoin,
    SizeMode, TextBaseline, VegaLegendOrient, VegaRuleShape, VegaViewBox, ViewFrame, ViewSide,
};
use crate::scene::{Anchor, Prim, Scene, StyledText};
use crate::text::TextMeasurer;

/// Slack when rounding a side up, so float noise and the two decimals of path data do not
/// add a pixel.
const ROUNDING_SLACK: f64 = 0.02;
/// Bold text is measured with the regular face; bold faces run about this much wider.
const BOLD_WIDTH_RATIO: f64 = 1.1;
/// Rounds to find the view that fills a given canvas. The surroundings rarely depend on
/// the view size, so the second round usually lands on it.
const FIT_ROUNDS: usize = 10;
/// Vega bounds the outline of a shape by its longest miter tips: `miterLimit` (4) half
/// stroke widths.
const MITER_REACH: f64 = 4.0;
/// Room for axes in the first of those rounds.
const INITIAL_MARGIN: f64 = 40.0;
/// The smallest view side a given canvas leaves.
const MIN_VIEW_SIDE: f64 = 1.0;
/// The share of its room a view keeps beside a long title on a canvas of a given size.
pub(super) const MIN_TITLED_SHARE: f64 = 0.5;

/// How the image treats legends in a corner of the view that stick out of it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum CornerRoom {
    /// It grows around them (`autosize: "pad"`).
    Always,
    /// It cuts them off (`autosize: "fit"`).
    Never,
    /// It shows them unless its given `(width, height)` is too short for that.
    Within(Option<f64>, Option<f64>),
}

impl CornerRoom {
    /// Whether an image that shows them whole at `width` by `height` is too long.
    pub(super) fn is_exceeded(self, width: f64, height: f64) -> bool {
        let over = |image: Option<f64>, length| image.is_some_and(|image| length > image + 1e-6);
        matches!(self, Self::Within(w, h) if over(w, width) || over(h, height))
    }
}

/// A unit view laid out on its final canvas.
pub(crate) struct FramedView {
    pub(crate) scene: Scene,
    /// The view rectangle on the canvas.
    pub(crate) view: PlotRect,
    /// The chart without titles and legends, on the canvas its layout draws on.
    pub(crate) chart: ChartSpec,
    /// The canvas the view needs, `(width, height)`. A legend that is longer than the view
    /// it stands beside widens the canvas but does not take room from the view.
    needed: (f64, f64),
    /// Whether a title is longer than what it stands beside and so takes room from the view.
    title_sticks_out: bool,
}

/// The image around a Vega-Lite unit view, or `None` for charts without one.
pub(crate) fn view_frame(spec: &ChartSpec) -> Option<ViewFrame> {
    spec.view_frame
        .filter(|_| !matches!(spec.kind, ChartKind::VegaComposition(_)))
}

/// The unit chart without its titles, on the canvas its layout draws the view on.
fn untitled_canvas(spec: &ChartSpec, m: &TextMeasurer) -> ChartSpec {
    let mut chart = spec.clone();
    chart.chartjs_title = None;
    chart.chartjs_subtitle = None;
    super::vega_view::resolve(&chart, m).into_owned()
}

/// Build a unit view and the canvas around it.
pub(crate) fn build(
    spec: &ChartSpec,
    frame: ViewFrame,
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<FramedView, String> {
    let fitted = |side: ViewSide| match side {
        ViewSide::Fit(size) => Some(size),
        ViewSide::Pad | ViewSide::Fixed(_) => None,
    };
    let framed = if spec.size_mode == SizeMode::Canvas {
        // A size given from outside is the image's, whatever the spec's autosize says.
        let mut view = spec.clone();
        view.size_mode = match spec.kind {
            ChartKind::Line { .. } | ChartKind::Trail => SizeMode::PlotArea,
            _ => SizeMode::VegaView,
        };
        // A side the caller did not resize keeps its view, unless the other side's size
        // made the surroundings grow.
        let kept = super::vega_legend::kept_view(spec, m);
        let side = |side: ViewSide, kept: Option<f64>| match (side, kept) {
            (ViewSide::Fixed(_), Some(_)) => side,
            _ => ViewSide::Pad,
        };
        let frame = ViewFrame {
            width: side(frame.width, kept.0),
            height: side(frame.height, kept.1),
            ..frame
        };
        let image = (Some(spec.width), Some(spec.height));
        fit_image(&view, image, kept, frame, m, limits)?
    } else {
        match (fitted(frame.width), fitted(frame.height)) {
            (None, None) => frame_view(spec, frame, false, CornerRoom::Always, m, limits)?,
            image => fit_image(spec, image, (None, None), frame, m, limits)?,
        }
    };
    for (name, value) in [
        ("width", framed.scene.width),
        ("height", framed.scene.height),
    ] {
        if !value.is_finite() || value > limits.max_dimension_px {
            return Err(format!(
                "scene {name} {value:.0} exceeds limit {:.0}",
                limits.max_dimension_px
            ));
        }
    }
    Ok(framed)
}

/// Find the view whose framed image has the `(width, height)` of `image`. A side that is
/// `None` keeps the view size of `spec`, and no side gets longer than its `kept` size.
fn fit_image(
    spec: &ChartSpec,
    image: (Option<f64>, Option<f64>),
    kept: (Option<f64>, Option<f64>),
    frame: ViewFrame,
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<FramedView, String> {
    let check = |framed: &FramedView| check_image_ranges(spec, image, kept, frame, framed);
    // The largest view beside everything but the length of the titles.
    let cut = fit_view(spec, image, kept, frame, None, m, limits)?;
    if !cut.title_sticks_out || along_titles(spec, image).is_none() {
        check(&cut)?;
        return Ok(cut);
    }
    // The view gives way to a title that is a little too long. One that would leave it less
    // than half of its room, or that fits beside no view at all, is cut off instead.
    let size = |view: PlotRect| (view.right - view.left, view.bottom - view.top);
    let start = Some(size(cut.view));
    let fitted = fit_view(spec, image, kept, frame, start, m, limits)?;
    let length = |view: PlotRect| along_titles(spec, size(view));
    if length(fitted.view) < MIN_TITLED_SHARE * length(cut.view) {
        check(&cut)?;
        return Ok(cut);
    }
    check(&fitted)?;
    Ok(fitted)
}

/// Vega fits a view only once. That is enough unless something of a fixed length, such as a
/// `range` in pixels, sticks out of the smaller view.
pub(super) fn check_fitted_ranges(
    spec: &ChartSpec,
    fits: (bool, bool),
    view: (f64, f64),
) -> Result<(), String> {
    for (channel, axis, fits, view) in [
        ("x", &spec.x_axis, fits.0, view.0),
        ("y", &spec.y_axis, fits.1, view.1),
    ] {
        // A map gets smaller with its view.
        let Some(range) = axis.range().filter(|range| fits && range.map.is_none()) else {
            continue;
        };
        let inside = |end: f64| (0.0..=view + 1e-6).contains(&end);
        if range.pixels || ![range.first, range.last].into_iter().flatten().all(inside) {
            return Err(format!(
                "encoding.{channel}.scale: the range does not fit in the view that autosize \"fit\" \
                 leaves; pixels outside of the view are not supported with it yet"
            ));
        }
    }
    Ok(())
}

/// A `range` in pixels does not shrink with the view of an image of a given size. `cut` tells
/// the sides where the image has no room for everything.
pub(super) fn check_forced_ranges(
    spec: &ChartSpec,
    forced: (bool, bool),
    view: (f64, f64),
    cut: (bool, bool),
) -> Result<(), String> {
    for (channel, axis, forced, view, cut) in [
        ("x", &spec.x_axis, forced.0, view.0, cut.0),
        ("y", &spec.y_axis, forced.1, view.1, cut.1),
    ] {
        let Some(range) = axis.range().filter(|range| forced && !range.pixels) else {
            continue;
        };
        let end = |end: Option<f64>| end.unwrap_or(0.0);
        let (first, last) = (end(range.first), end(range.last));
        if first.max(last) > view + 1e-6 || cut && first.min(last) < 0.0 {
            return Err(format!(
                "the image size is too small for the range of encoding.{channel}.scale"
            ));
        }
    }
    Ok(())
}

/// Reject a view that a `range` of its scales does not fit in.
fn check_image_ranges(
    spec: &ChartSpec,
    (width, height): (Option<f64>, Option<f64>),
    kept: (Option<f64>, Option<f64>),
    frame: ViewFrame,
    framed: &FramedView,
) -> Result<(), String> {
    let fits = |side| matches!(side, ViewSide::Fit(_));
    let missing = |image: Option<f64>, framed: f64| image.map_or(0.0, |image| image - framed);
    let size = (
        framed.view.right - framed.view.left,
        framed.view.bottom - framed.view.top,
    );
    check_fitted_ranges(spec, (fits(frame.width), fits(frame.height)), size)?;
    let forced = |side, image: Option<f64>, kept: Option<f64>| {
        side == ViewSide::Pad && image.is_some() && kept.is_none()
    };
    check_forced_ranges(
        spec,
        (
            forced(frame.width, width, kept.0),
            forced(frame.height, height, kept.1),
        ),
        size,
        (
            missing(width, framed.needed.0) < -1e-6,
            missing(height, framed.needed.1) < -1e-6,
        ),
    )
}

/// Shrink the view until it fits the canvas with its titles, starting from the size
/// `titled_from`, or find the largest one that fits without the length of its titles.
fn fit_view(
    spec: &ChartSpec,
    (width, height): (Option<f64>, Option<f64>),
    kept: (Option<f64>, Option<f64>),
    frame: ViewFrame,
    titled_from: Option<(f64, f64)>,
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<FramedView, String> {
    let padding = frame.padding;
    let mut sized = spec.clone();
    // The ticks follow the fitted view, not the size it started from.
    super::vega_view::clear_tick_extents(&mut sized);
    let view_side =
        |side: f64, kept: Option<f64>| side.min(kept.unwrap_or(f64::INFINITY)).max(MIN_VIEW_SIDE);
    if let Some(width) = width {
        let start = width - padding.left - padding.right - INITIAL_MARGIN;
        let start = titled_from.map_or(kept.0.unwrap_or(start), |size| size.0);
        sized.width = view_side(start, kept.0);
    }
    if let Some(height) = height {
        let start = height - padding.top - padding.bottom - INITIAL_MARGIN;
        let start = titled_from.map_or(kept.1.unwrap_or(start), |size| size.1);
        sized.height = view_side(start, kept.1);
    }
    // A side without a given length grows with its titles.
    let cut_titles = titled_from.is_none() && along_titles(spec, (width, height)).is_some();
    let fits = |side| matches!(side, ViewSide::Fit(_));
    let corners = if fits(frame.width) || fits(frame.height) {
        CornerRoom::Never
    } else {
        CornerRoom::Within(width, height)
    };
    let missing = |image: Option<f64>, framed: f64| image.map_or(0.0, |image| image - framed);
    let mut framed = frame_view(&sized, frame, cut_titles, corners, m, limits)?;
    // Surroundings that change with the view may alternate between two sizes; a chart that
    // stays inside the canvas is better than one that is cut off.
    let mut inside: Option<FramedView> = None;
    for _ in 1..FIT_ROUNDS {
        let grow_x = missing(width, framed.needed.0);
        let grow_y = missing(height, framed.needed.1);
        let next = (
            view_side(sized.width + grow_x, kept.0),
            view_side(sized.height + grow_y, kept.1),
        );
        if (next.0 - sized.width).abs() <= 1e-6 && (next.1 - sized.height).abs() <= 1e-6 {
            inside = None;
            break;
        }
        let previous = framed;
        (sized.width, sized.height) = next;
        framed = frame_view(&sized, frame, cut_titles, corners, m, limits)?;
        if grow_x >= -1e-6 && grow_y >= -1e-6 {
            inside = Some(previous);
        }
    }
    let overflows =
        missing(width, framed.needed.0) < -1e-6 || missing(height, framed.needed.1) < -1e-6;
    if let Some(inside) = inside.filter(|_| overflows) {
        framed = inside;
    }
    framed.scene.width = width.unwrap_or(framed.scene.width);
    framed.scene.height = height.unwrap_or(framed.scene.height);
    Ok(framed)
}

/// Frame a chart whose `width` / `height` are the size of its view. With `cut_titles` the
/// canvas makes room for the lines of the titles but not for their length.
fn frame_view(
    spec: &ChartSpec,
    frame: ViewFrame,
    cut_titles: bool,
    corners: CornerRoom,
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<FramedView, String> {
    let padding = frame.padding;
    let chart = untitled_canvas(spec, m);
    let legends = super::vega_legend::frame(&chart, m);
    let (inner, shift) = match &legends {
        Some(frame) => (&frame.inner, (frame.placement.dx, frame.placement.dy)),
        None => (&chart, (0.0, 0.0)),
    };
    let mut base = super::build_chart_scene(inner, m, limits)?;
    let view = super::vega_view::plot_rect(inner, m).map_or(
        PlotRect {
            left: shift.0,
            top: shift.1,
            right: shift.0 + base.width,
            bottom: shift.1 + base.height,
        },
        |rect| PlotRect {
            left: rect.left + shift.0,
            top: rect.top + shift.1,
            right: rect.right + shift.0,
            bottom: rect.bottom + shift.1,
        },
    );
    let strokes = Strokes::of(&spec.kind);
    let mut bounds = Bounds::from(view);
    for item in &base.items {
        if !is_grid(item, view, shift) {
            bounds.add_prims(std::slice::from_ref(item), strokes, shift, m);
        }
    }
    if [&inner.x_axis, &inner.y_axis]
        .iter()
        .any(|axis| axis.range().is_some())
    {
        let beyond = super::vega_axes::unit_reach(inner, m).beyond;
        bounds.right = bounds.right.max(view.right + beyond.0);
        bounds.bottom = bounds.bottom.max(view.bottom + beyond.1);
    }
    // Legends only reach away from the view here, not along it.
    let mut fitted = bounds;
    let inner = inner.clone();
    if let Some(frame) = legends {
        for (orient, [x, y, width, height]) in frame.placement.boxes() {
            let legend = Bounds {
                left: x,
                top: y,
                right: x + width,
                bottom: y + height,
            };
            if !orient.is_inside() || corners != CornerRoom::Never {
                bounds.union(legend);
            }
            match orient {
                VegaLegendOrient::Top | VegaLegendOrient::Bottom => {
                    fitted.top = fitted.top.min(legend.top);
                    fitted.bottom = fitted.bottom.max(legend.bottom);
                }
                VegaLegendOrient::Left | VegaLegendOrient::Right => {
                    fitted.left = fitted.left.min(legend.left);
                    fitted.right = fitted.right.max(legend.right);
                }
                // These lie on the view.
                VegaLegendOrient::TopLeft
                | VegaLegendOrient::TopRight
                | VegaLegendOrient::BottomLeft
                | VegaLegendOrient::BottomRight
                | VegaLegendOrient::Free => {}
            }
        }
        base = frame.placement.wrap(base);
    }
    let visible = visible_titles(spec);
    let title_items = title_items(&visible, title_span(&visible, view, bounds), bounds);
    let mut titles = Bounds::EMPTY;
    titles.add_prims(&title_items, strokes, (0.0, 0.0), m);
    let mut title_sticks_out = false;
    if !title_items.is_empty() {
        let upright = titles_run_upright(&visible);
        title_sticks_out = if upright {
            titles.top < fitted.top || titles.bottom > fitted.bottom
        } else {
            titles.left < fitted.left || titles.right > fitted.right
        };
        if cut_titles && upright {
            (titles.top, titles.bottom) = (view.top, view.bottom);
        } else if cut_titles {
            (titles.left, titles.right) = (view.left, view.right);
        }
        bounds.union(titles);
        fitted.union(titles);
    }

    let around = |frame: ViewSide, before: f64, after: f64| match frame {
        ViewSide::Fixed(_) => (0.0, 0.0),
        ViewSide::Pad | ViewSide::Fit(_) => (side(before), side(after)),
    };
    let sides = |bounds: Bounds| {
        let (left, right) = around(
            frame.width,
            view.left - bounds.left,
            bounds.right - view.right,
        );
        let (top, bottom) = around(
            frame.height,
            view.top - bounds.top,
            bounds.bottom - view.bottom,
        );
        (left, right, top, bottom)
    };
    let clip = spec.view_box.as_ref().is_some_and(|view_box| view_box.clip);
    if clip {
        // Vega draws and measures nothing outside a clipped view.
        bounds = Bounds::from(view);
        fitted = bounds;
        title_sticks_out = false;
    }
    let (left, right, top, bottom) = sides(bounds);
    let view_width = view.right - view.left;
    let view_height = view.bottom - view.top;
    let image = |frame: ViewSide, natural: f64| match frame {
        ViewSide::Fixed(size) => size,
        ViewSide::Pad | ViewSide::Fit(_) => natural,
    };
    let size = |(left, right, top, bottom): (f64, f64, f64, f64)| {
        (
            image(
                frame.width,
                padding.left + left + view_width + right + padding.right,
            ),
            image(
                frame.height,
                padding.top + top + view_height + bottom + padding.bottom,
            ),
        )
    };
    let (width, height) = size((left, right, top, bottom));
    if corners.is_exceeded(width, height)
        && chart
            .legend_options
            .vega_legends
            .iter()
            .any(|legend| legend.orient.is_inside())
    {
        return frame_view(spec, frame, cut_titles, CornerRoom::Never, m, limits);
    }
    let needed = size(sides(fitted));

    let origin = (padding.left + left, padding.top + top);
    let mut children: Vec<Prim> = spec
        .view_box
        .as_ref()
        .and_then(|view_box| view_rectangle(view_box, view))
        .into_iter()
        .collect();
    let mut content = base.items;
    content.extend(title_items);
    if clip {
        content = vec![clipped(content, view)];
    }
    children.extend(content);
    Ok(FramedView {
        scene: Scene {
            width,
            height,
            items: vec![Prim::Group {
                translate_x: origin.0 - view.left,
                translate_y: origin.1 - view.top,
                clip: None,
                children,
            }],
        },
        view: PlotRect {
            left: origin.0,
            top: origin.1,
            right: origin.0 + view_width,
            bottom: origin.1 + view_height,
        },
        chart: inner,
        needed,
        title_sticks_out,
    })
}

/// The background and the outline of a view.
pub(super) fn view_rectangle(view_box: &VegaViewBox, view: PlotRect) -> Option<Prim> {
    let (w, h) = (view.right - view.left, view.bottom - view.top);
    let radius = view_box.corner_radius.min(w / 2.0).min(h / 2.0).max(0.0);
    let bounds = super::bar::BarBounds {
        x: view.left + view_box.offset,
        y: view.top + view_box.offset,
        w,
        h,
    };
    let d = super::bar::rounded_rect_path(bounds, [radius; 4], false);
    let is_dashed = view_box.stroke.is_some() && view_box.dash.iter().any(|dash| *dash > 0.0);
    let mut prims = Vec::new();
    let stroke = view_box.stroke.filter(|_| !is_dashed);
    if view_box.fill.is_some() || stroke.is_some() {
        prims.push(Prim::Path {
            d: d.clone(),
            fill: view_box.fill,
            stroke,
            stroke_width: stroke.map_or(0.0, |_| view_box.stroke_width),
        });
    }
    if let Some(stroke) = view_box.stroke.filter(|_| is_dashed) {
        prims.push(Prim::StyledPath {
            d,
            stroke,
            stroke_width: view_box.stroke_width,
            dash: view_box.dash.clone(),
            dash_offset: view_box.dash_offset,
        });
    }
    let is_styled = (view_box.cap, view_box.join) != Default::default();
    if view_box.stroke.is_some() && is_styled {
        return Some(Prim::StrokeStyle {
            cap: view_box.cap,
            join: view_box.join,
            children: prims,
        });
    }
    match prims.len() {
        0 | 1 => prims.pop(),
        _ => Some(Prim::Group {
            translate_x: 0.0,
            translate_y: 0.0,
            clip: None,
            children: prims,
        }),
    }
}

/// Everything drawn for a view, cut off at its edges.
pub(super) fn clipped(children: Vec<Prim>, view: PlotRect) -> Prim {
    Prim::Group {
        translate_x: 0.0,
        translate_y: 0.0,
        clip: Some(Box::new(crate::scene::ClipRect {
            x: view.left,
            y: view.top,
            w: view.right - view.left,
            h: view.bottom - view.top,
        })),
        children,
    }
}

/// The whole pixels a side takes beyond the view.
pub(super) fn side(extent: f64) -> f64 {
    (extent - ROUNDING_SLACK).ceil().max(0.0)
}

fn visible_titles(spec: &ChartSpec) -> Vec<&ChartJsTitle> {
    ChartJsTitle::visible(spec.chartjs_title.as_ref(), spec.chartjs_subtitle.as_ref()).collect()
}

/// Whether titles stand left or right of the view, reading up or down.
pub(super) fn titles_run_upright(titles: &[&ChartJsTitle]) -> bool {
    titles.first().is_some_and(|title| {
        matches!(
            title.position,
            ChartJsTitlePosition::Left | ChartJsTitlePosition::Right
        )
    })
}

/// The one of `(horizontal, vertical)` that runs along the titles.
fn along_titles<T>(spec: &ChartSpec, (horizontal, vertical): (T, T)) -> T {
    if titles_run_upright(&visible_titles(spec)) {
        vertical
    } else {
        horizontal
    }
}

/// What titles are aligned to, as their `frame` says: the view or everything drawn so far.
pub(super) fn title_span(titles: &[&ChartJsTitle], view: PlotRect, chart: Bounds) -> PlotRect {
    if titles.first().is_some_and(|title| title.along_view) {
        return view;
    }
    PlotRect {
        left: chart.left,
        top: chart.top,
        right: chart.right,
        bottom: chart.bottom,
    }
}

/// The title and subtitle beside everything drawn so far, as Vega's `titleLayout` places
/// them: aligned to `span`, `offset` away from the chart.
pub(super) fn title_items(titles: &[&ChartJsTitle], span: PlotRect, chart: Bounds) -> Vec<Prim> {
    let Some(position) = titles.first().map(|title| title.position) else {
        return Vec::new();
    };
    // The frontend stores the boxes from the canvas edge inwards (the subtitle first on the
    // bottom); Vega stacks the title above the subtitle on every side.
    let bottom = position == ChartJsTitlePosition::Bottom;
    let (blocks, offset, gap) = match titles {
        [title] if bottom => (vec![*title], title.padding.top, 0.0),
        [title] => (vec![*title], title.padding.bottom, 0.0),
        [subtitle, title, ..] if bottom => (
            vec![*title, *subtitle],
            title.padding.top,
            subtitle.padding.top,
        ),
        [title, subtitle, ..] => (
            vec![*title, *subtitle],
            subtitle.padding.bottom,
            subtitle.padding.top,
        ),
        [] => return Vec::new(),
    };
    let block_height = |title: &ChartJsTitle| {
        title.font_size + title.text.len().saturating_sub(1) as f64 * title.line_height
    };
    // The extent of all the text: rounding may put a line's box a pixel above its origin.
    let (mut first, mut last, mut start) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
    for title in &blocks {
        let top = start + title_ascent(title.font_size) - (0.8 * title.font_size).round();
        first = first.min(top);
        last = last.max(top + block_height(title));
        start += block_height(title) + gap;
    }
    let total = last - first;

    // `across` runs from the first line towards the last one.
    let mut items = Vec::new();
    let mut across = 0.0;
    for title in blocks {
        for (line, content) in title.text.iter().enumerate() {
            let baseline = across + title_ascent(title.font_size) + line as f64 * title.line_height;
            let (start, end) = match position {
                ChartJsTitlePosition::Top | ChartJsTitlePosition::Bottom => (span.left, span.right),
                ChartJsTitlePosition::Left => (span.bottom, span.top),
                ChartJsTitlePosition::Right => (span.top, span.bottom),
            };
            let (anchor, along) = match title.align {
                ChartJsTitleAlign::Start => (Anchor::Start, start),
                ChartJsTitleAlign::Center => (Anchor::Middle, (start + end) / 2.0),
                ChartJsTitleAlign::End => (Anchor::End, end),
            };
            let (x, y, rotate_deg) = match position {
                ChartJsTitlePosition::Top => (along, chart.top - offset - total + baseline, None),
                ChartJsTitlePosition::Bottom => (along, chart.bottom + offset + baseline, None),
                ChartJsTitlePosition::Left => {
                    (chart.left - offset - total + baseline, along, Some(-90.0))
                }
                ChartJsTitlePosition::Right => {
                    (chart.right + offset + total - baseline, along, Some(90.0))
                }
            };
            items.push(Prim::StyledText(Box::new(StyledText {
                x,
                y,
                size: title.font_size,
                anchor,
                fill: title.color,
                content: content.clone(),
                rotate_deg,
                baseline: TextBaseline::Alphabetic,
                font_family: title.font_family.clone(),
                font_weight: title.font_weight.clone(),
                font_style: title.font_style.clone(),
                stroke: None,
                shadow: None,
            })));
        }
        across += block_height(title) + gap;
    }
    items
}

/// Vega's distance from the top of a text line to its baseline (`baseline: "top"`).
fn title_ascent(font_size: f64) -> f64 {
    (0.79 * font_size).round()
}

/// How the strokes of the primitives being measured are drawn.
#[derive(Clone, Copy)]
pub(super) struct Strokes {
    join: LineJoin,
    /// Closed boxes are bars, which Vega bounds as rectangles, and not square symbols.
    pub(super) boxes_are_bars: bool,
}

impl Strokes {
    pub(super) fn of(kind: &ChartKind) -> Self {
        Self {
            join: LineJoin::Miter,
            boxes_are_bars: match kind {
                ChartKind::Bar { .. } | ChartKind::VegaRect { .. } => true,
                ChartKind::VegaRule(rule) => matches!(rule.shape, VegaRuleShape::Rect { .. }),
                _ => false,
            },
        }
    }
}

/// An axis-aligned box in scene coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bounds {
    pub(super) left: f64,
    pub(super) top: f64,
    pub(super) right: f64,
    pub(super) bottom: f64,
}

impl From<PlotRect> for Bounds {
    fn from(rect: PlotRect) -> Self {
        Self {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}

impl Bounds {
    pub(super) const EMPTY: Self = Self {
        left: f64::INFINITY,
        top: f64::INFINITY,
        right: f64::NEG_INFINITY,
        bottom: f64::NEG_INFINITY,
    };

    fn is_drawn(&self) -> bool {
        [self.left, self.top, self.right, self.bottom]
            .into_iter()
            .all(f64::is_finite)
            && self.left <= self.right
            && self.top <= self.bottom
    }

    pub(super) fn union(&mut self, other: Self) {
        self.left = self.left.min(other.left);
        self.top = self.top.min(other.top);
        self.right = self.right.max(other.right);
        self.bottom = self.bottom.max(other.bottom);
    }

    fn intersection(self, other: Self) -> Option<Self> {
        let overlap = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (overlap.left <= overlap.right && overlap.top <= overlap.bottom).then_some(overlap)
    }

    pub(super) fn translated(self, dx: f64, dy: f64) -> Self {
        Self {
            left: self.left + dx,
            top: self.top + dy,
            right: self.right + dx,
            bottom: self.bottom + dy,
        }
    }

    pub(super) fn expanded(self, by: f64) -> Self {
        Self {
            left: self.left - by,
            top: self.top - by,
            right: self.right + by,
            bottom: self.bottom + by,
        }
    }

    fn of_points(points: impl IntoIterator<Item = (f64, f64)>) -> Self {
        let mut bounds = Self::EMPTY;
        for (x, y) in points {
            if x.is_finite() && y.is_finite() {
                bounds.union(Self {
                    left: x,
                    top: y,
                    right: x,
                    bottom: y,
                });
            }
        }
        bounds
    }

    fn of_clip(clip: &crate::scene::ClipRect) -> Self {
        Self {
            left: clip.x,
            top: clip.y,
            right: clip.x + clip.w,
            bottom: clip.y + clip.h,
        }
    }

    pub(super) fn add_prims(
        &mut self,
        items: &[Prim],
        strokes: Strokes,
        (dx, dy): (f64, f64),
        m: &TextMeasurer,
    ) {
        for prim in items {
            if let Some(bounds) = prim_bounds(prim, strokes, m) {
                self.union(bounds.translated(dx, dy));
            }
        }
    }
}

fn prim_bounds(prim: &Prim, strokes: Strokes, m: &TextMeasurer) -> Option<Bounds> {
    let stroked = |bounds: Bounds, width: f64| bounds.expanded(width.max(0.0) / 2.0);
    // Like Vega's `boundStroke`, which does not look at the angles of the outline.
    let outlined = |bounds: Bounds, width: f64| {
        let reach = if strokes.join == LineJoin::Miter {
            MITER_REACH
        } else {
            1.0
        };
        stroked(bounds, width * reach)
    };
    let path = |d: &str, width: f64| {
        let bounds = path_bounds(d)?;
        Some(if strokes.boxes_are_bars && is_upright_box(d) {
            stroked(bounds, width)
        } else {
            outlined(bounds, width)
        })
    };
    let bounds = match prim {
        Prim::Rect { x, y, w, h, .. } => Bounds::of_points([(*x, *y), (x + w, y + h)]),
        Prim::GradientRect(bar) => {
            Bounds::of_points([(bar.x, bar.y), (bar.x + bar.w, bar.y + bar.h)])
        }
        Prim::Image {
            x,
            y,
            width,
            height,
            ..
        } => Bounds::of_points([(*x, *y), (x + width, y + height)]),
        Prim::Line {
            x1,
            y1,
            x2,
            y2,
            stroke_width,
            ..
        } => stroked(Bounds::of_points([(*x1, *y1), (*x2, *y2)]), *stroke_width),
        Prim::Polyline {
            points,
            stroke_width,
            ..
        }
        | Prim::StyledPolyline {
            points,
            stroke_width,
            ..
        } => outlined(Bounds::of_points(points.iter().copied()), *stroke_width),
        Prim::Path {
            d,
            stroke,
            stroke_width,
            ..
        } => path(d, stroke.map_or(0.0, |_| *stroke_width))?,
        Prim::StyledPath {
            d, stroke_width, ..
        } => path(d, *stroke_width)?,
        Prim::GradientPath { d, .. } => path_bounds(d)?,
        Prim::GradientShape(shape) => path(&shape.d, 0.0)?,
        Prim::EvenOddPath { d, .. } => path(d, 0.0)?,
        Prim::ClippedPath {
            d,
            stroke,
            stroke_width,
            clip,
            ..
        } => path(d, stroke.map_or(0.0, |_| *stroke_width))?.intersection(Bounds::of_clip(clip))?,
        Prim::Circle {
            cx,
            cy,
            r,
            stroke_width,
            ..
        } => outlined(Bounds::of_points([(*cx, *cy)]).expanded(*r), *stroke_width),
        Prim::ClippedCircle {
            cx,
            cy,
            r,
            stroke_width,
            clip,
            ..
        } => outlined(Bounds::of_points([(*cx, *cy)]).expanded(*r), *stroke_width)
            .intersection(Bounds::of_clip(clip))?,
        Prim::Text {
            x,
            y,
            size,
            anchor,
            content,
            rotate_deg,
            ..
        } => text_bounds(
            (*x, *y),
            *size,
            *anchor,
            TextBaseline::Alphabetic,
            f64::from(m.width(content, *size as f32)),
            rotate_deg.unwrap_or(0.0),
        ),
        Prim::StyledText(text) => text_bounds(
            (text.x, text.y),
            text.size,
            text.anchor,
            text.baseline,
            styled_width(&text.content, text.size, text.font_weight.as_deref(), m),
            text.rotate_deg.unwrap_or(0.0),
        ),
        Prim::Group {
            translate_x,
            translate_y,
            clip,
            children,
        } => {
            if clip.is_none()
                && (*translate_x, *translate_y) == (0.0, 0.0)
                && let Some(bounds) = turned_lines_bounds(children, m)
            {
                return Some(bounds).filter(Bounds::is_drawn);
            }
            let mut bounds = Bounds::EMPTY;
            bounds.add_prims(children, strokes, (0.0, 0.0), m);
            if let Some(clip) = clip {
                bounds = bounds.intersection(Bounds::of_clip(clip))?;
            }
            let (x, y) = match clip {
                Some(_) => (*translate_x, *translate_y),
                None => measured_shift((*translate_x, *translate_y)),
            };
            bounds.translated(x, y)
        }
        Prim::StrokeStyle { children, join, .. } => {
            let mut bounds = Bounds::EMPTY;
            let strokes = Strokes {
                join: *join,
                ..strokes
            };
            bounds.add_prims(children, strokes, (0.0, 0.0), m);
            bounds
        }
        // A shadow reaches past its shape by its offset and three standard deviations.
        Prim::Shadow(shadow) => {
            let (left, top, right, bottom) = shadow.bounds;
            let reach = 1.5 * shadow.blur.max(0.0);
            let (dx, dy) = shadow.offset;
            Bounds::of_points([
                (left + dx - reach, top + dy - reach),
                (right + dx + reach, bottom + dy + reach),
            ])
        }
    };
    Some(bounds).filter(Bounds::is_drawn)
}

/// The bounds of a rotated text with several lines: Vega rotates the box around all of them.
/// `None` for any other content.
fn turned_lines_bounds(prims: &[Prim], m: &TextMeasurer) -> Option<Bounds> {
    let angle = match prims {
        [Prim::StyledText(first), _, ..] => first.rotate_deg?,
        _ => return None,
    };
    let (sin, cos) = sin_cos(angle);
    let mut upright = Bounds::EMPTY;
    for prim in prims {
        let Prim::StyledText(text) = prim else {
            return None;
        };
        if text.rotate_deg != Some(angle) {
            return None;
        }
        upright.union(text_bounds(
            (text.x * cos + text.y * sin, text.y * cos - text.x * sin),
            text.size,
            text.anchor,
            text.baseline,
            styled_width(&text.content, text.size, text.font_weight.as_deref(), m),
            0.0,
        ));
    }
    let corners = [
        (upright.left, upright.top),
        (upright.right, upright.top),
        (upright.left, upright.bottom),
        (upright.right, upright.bottom),
    ];
    Some(Bounds::of_points(
        corners.map(|(x, y)| (x * cos - y * sin, x * sin + y * cos)),
    ))
}

/// Whether a primitive at an offset is the grid lines of an axis of `view`. Vega does not
/// count their stroke as room of the axis.
pub(super) fn is_grid(prim: &Prim, view: PlotRect, (dx, dy): (f64, f64)) -> bool {
    let inside = |x: f64, y: f64| {
        let within = |at: f64, start: f64, end: f64| at >= start - 1e-6 && at <= end + 1e-6;
        within(x + dx, view.left, view.right) && within(y + dy, view.top, view.bottom)
    };
    let is_line = |prim: &Prim| matches!(prim, Prim::Line { x1, y1, x2, y2, .. } if inside(*x1, *y1) && inside(*x2, *y2));
    matches!(prim, Prim::Group { translate_x, translate_y, children, .. }
        if (*translate_x, *translate_y) == (AXIS_SHIFT, AXIS_SHIFT)
            && (children.iter().all(is_line) || is_ranged_grid(children)))
}

/// Whether these are grid lines as long as the `range` of the other axis.
fn is_ranged_grid(children: &[Prim]) -> bool {
    matches!(children, [Prim::Group { translate_x: 0.0, translate_y: 0.0, children, .. }]
        if children.iter().all(|child| matches!(child, Prim::Line { .. })))
}

/// How far a group moves the box of its content: Vega bounds its axes without their shift
/// onto whole pixels.
pub(super) fn measured_shift(translate: (f64, f64)) -> (f64, f64) {
    if translate == (AXIS_SHIFT, AXIS_SHIFT) {
        (0.0, 0.0)
    } else {
        translate
    }
}

/// The width of text with a font weight.
pub(super) fn styled_width(
    content: &str,
    size: f64,
    weight: Option<&str>,
    m: &TextMeasurer,
) -> f64 {
    let ratio = if is_bold(weight) {
        BOLD_WIDTH_RATIO
    } else {
        1.0
    };
    f64::from(m.width(content, size as f32)) * ratio
}

/// How far below its point a text's alphabetic baseline lies, as Vega places it.
pub(super) fn baseline_shift(baseline: TextBaseline, size: f64) -> f64 {
    match baseline {
        TextBaseline::Alphabetic => 0.0,
        TextBaseline::Top => (0.79 * size).round(),
        TextBaseline::Middle => (0.30 * size).round(),
        TextBaseline::Bottom => (-0.21 * size).round(),
    }
}

/// The sine and cosine of a rotation, exact for quarter turns.
pub(super) fn sin_cos(degrees: f64) -> (f64, f64) {
    match degrees {
        0.0 => (0.0, 1.0),
        90.0 | -270.0 => (1.0, 0.0),
        -90.0 | 270.0 => (-1.0, 0.0),
        180.0 | -180.0 => (0.0, -1.0),
        degrees => degrees.to_radians().sin_cos(),
    }
}

fn is_bold(weight: Option<&str>) -> bool {
    weight.is_some_and(|weight| {
        matches!(weight, "bold" | "bolder")
            || weight.parse::<f64>().is_ok_and(|weight| weight >= 600.0)
    })
}

/// A text line's box as Vega bounds it: `size` tall, with the baseline 0.8 of it down.
pub(super) fn text_bounds(
    at: (f64, f64),
    size: f64,
    anchor: Anchor,
    baseline: TextBaseline,
    width: f64,
    rotate_deg: f64,
) -> Bounds {
    text_block_bounds(at, size, anchor, baseline, (width, size), rotate_deg)
}

/// [`text_bounds`] of several lines, `width` wide and `height` tall together.
pub(super) fn text_block_bounds(
    (x, y): (f64, f64),
    size: f64,
    anchor: Anchor,
    baseline: TextBaseline,
    (width, height): (f64, f64),
    rotate_deg: f64,
) -> Bounds {
    let left = match anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => -width / 2.0,
        Anchor::End => -width,
    };
    let top = baseline_shift(baseline, size) - (0.8 * size).round();
    let (sin, cos) = sin_cos(rotate_deg);
    Bounds::of_points(
        [
            (left, top),
            (left + width, top),
            (left, top + height),
            (left + width, top + height),
        ]
        .map(|(dx, dy)| (x + dx * cos - dy * sin, y + dx * sin + dy * cos)),
    )
}

/// Whether a path is a closed polygon with only horizontal and vertical sides, and maybe
/// rounded corners, as outlined bars are drawn. Vega bounds those as rectangles, whose corners
/// add no tips.
fn is_upright_box(d: &str) -> bool {
    let mut tokens = d.split_ascii_whitespace();
    let mut previous: Option<(f64, f64)> = None;
    let mut has_side = false;
    let number = |tokens: &mut std::str::SplitAsciiWhitespace| -> Option<f64> {
        tokens.next()?.parse().ok()
    };
    while let Some(command) = tokens.next() {
        match command {
            "M" | "L" => {
                let (Some(x), Some(y)) = (number(&mut tokens), number(&mut tokens)) else {
                    return false;
                };
                if command == "L" && previous.is_some_and(|(px, py)| px != x && py != y) {
                    return false;
                }
                has_side |= command == "L";
                previous = Some((x, y));
            }
            "A" | "C" => {
                // An arc has its radii, rotation and flags before the end, a curve two points.
                let before = if command == "A" { 5 } else { 4 };
                let end = tokens.by_ref().skip(before).take(2).map(str::parse::<f64>);
                let Ok(&[x, y]) = end.collect::<Result<Vec<_>, _>>().as_deref() else {
                    return false;
                };
                previous = Some((x, y));
            }
            // Circles have no straight side.
            "Z" => return has_side && tokens.next().is_none(),
            _ => return false,
        }
    }
    false
}

fn path_bounds(d: &str) -> Option<Bounds> {
    if let Some(bounds) = circular_path_bounds(d) {
        return Some(bounds);
    }
    let rect = crate::raster_direct::parse_path_data(d)?.compute_tight_bounds()?;
    Some(Bounds {
        left: f64::from(rect.left()),
        top: f64::from(rect.top()),
        right: f64::from(rect.right()),
        bottom: f64::from(rect.bottom()),
    })
}

/// The exact bounds of a path made of absolute lines and circular arcs, as pies are drawn.
/// Rasterizing turns arcs into curves that reach slightly past the circle, which would add
/// a pixel to a pie that just fits its view.
fn circular_path_bounds(d: &str) -> Option<Bounds> {
    let mut tokens = d.split_ascii_whitespace();
    let mut points = Vec::new();
    let mut current = (0.0, 0.0);
    // The last arc: where it starts, its radius and flags, and the number of points before it.
    type LastArc = ((f64, f64), (f64, bool, bool), usize);
    let mut half: Option<LastArc> = None;
    while let Some(command) = tokens.next() {
        let mut number = || tokens.next()?.parse::<f64>().ok();
        let first_half = half.take();
        match command {
            "M" | "L" => {
                current = (number()?, number()?);
                points.push(current);
            }
            "A" => {
                let (rx, ry, _rotation) = (number()?, number()?, number()?);
                let (large, sweep) = (number()? != 0.0, number()? != 0.0);
                let end = (number()?, number()?);
                if rx != ry {
                    return None;
                }
                if let Some((start, arc, before)) = first_half
                    && start == end
                    // A slice without thickness goes back along its own arc instead.
                    && arc == (rx, large, sweep)
                {
                    // Two halves of a circle. Their rounded ends tell its center, but the
                    // arcs alone would tell it a pixel or two beside.
                    let center = ((start.0 + current.0) / 2.0, (start.1 + current.1) / 2.0);
                    points.truncate(before);
                    points.push((center.0 - rx, center.1 - rx));
                    points.push((center.0 + rx, center.1 + rx));
                } else {
                    half = Some((current, (rx, large, sweep), points.len()));
                    points.extend(arc_extremes(current, end, rx, large, sweep));
                }
                points.push(end);
                current = end;
            }
            "Z" => {}
            _ => return None,
        }
    }
    (!points.is_empty()).then(|| Bounds::of_points(points))
}

/// The rounded ends of nearly a half circle leave its center open by a pixel or two. Pies have
/// theirs on a whole or half pixel: take the closest one that fits both ends.
fn even_center(center: (f64, f64), ends: [(f64, f64); 2], radius: f64) -> (f64, f64) {
    let near = |value: f64| (value * 2.0).round() / 2.0;
    let fits = |(x, y): (f64, f64)| {
        ends.iter()
            .all(|end| ((end.0 - x).hypot(end.1 - y) - radius).abs() < 0.01)
    };
    let steps = || (-4..=4).map(|step| f64::from(step) / 2.0);
    let distance = |(x, y): (f64, f64)| (x - center.0).hypot(y - center.1);
    steps()
        .flat_map(|dx| steps().map(move |dy| (near(center.0) + dx, near(center.1) + dy)))
        .filter(|candidate| fits(*candidate))
        .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
        .unwrap_or(center)
}

/// `value`, or the whole or half pixel next to it: the ends of an arc are rounded to two
/// digits, which moves its extremes a bit more than that.
fn steady(value: f64) -> f64 {
    let near = (value * 2.0).round() / 2.0;
    if (value - near).abs() < 0.03 {
        near
    } else {
        value
    }
}

/// The topmost, rightmost, lowest and leftmost points of a circle that an SVG arc passes.
fn arc_extremes(
    start: (f64, f64),
    end: (f64, f64),
    radius: f64,
    large: bool,
    sweep: bool,
) -> Vec<(f64, f64)> {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let chord = dx.hypot(dy);
    if chord == 0.0 || radius <= 0.0 {
        return Vec::new();
    }
    // A radius too short for the chord grows to a half circle, as SVG specifies.
    let radius = radius.max(chord / 2.0);
    let height = (radius * radius - chord * chord / 4.0).max(0.0).sqrt();
    let side = if large == sweep { -1.0 } else { 1.0 };
    let center = (
        (start.0 + end.0) / 2.0 - side * height * dy / chord,
        (start.1 + end.1) / 2.0 + side * height * dx / chord,
    );
    let center = if height < radius / 4.0 {
        even_center(center, [start, end], radius)
    } else {
        center
    };
    let angle = |point: (f64, f64)| (point.1 - center.1).atan2(point.0 - center.0);
    let (from, to) = if sweep {
        (angle(start), angle(end))
    } else {
        (angle(end), angle(start))
    };
    let span = (to - from).rem_euclid(TAU);
    (0..4)
        .map(|quarter| f64::from(quarter) * FRAC_PI_2)
        .filter(|quarter| (quarter - from).rem_euclid(TAU) <= span)
        .map(|quarter| {
            (
                steady(center.0 + radius * quarter.cos()),
                steady(center.1 + radius * quarter.sin()),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_full_circle_reaches_as_far_from_any_start() {
        // The ends are rounded to two digits.
        let circle = "M 48.7 55.27 A 150 150 0 1 0 267.3 260.73 A 150 150 0 1 0 48.7 55.27 Z";
        let bounds = super::circular_path_bounds(circle).unwrap();
        for (found, expected) in [
            (bounds.left, 8.0),
            (bounds.top, 8.0),
            (bounds.right, 308.0),
            (bounds.bottom, 308.0),
        ] {
            assert!((found - expected).abs() < 0.01, "{found} {expected}");
        }
    }

    #[test]
    fn a_slice_without_thickness_is_no_circle() {
        // Out along a quarter of the circle around (100, 100) and back.
        let line = "M 100 10 A 90 90 0 0 1 190 100 L 190 100 A 90 90 0 0 0 100 10 Z";
        let direct = line.replace(" L 190 100", "");
        for path in [line, &direct] {
            let bounds = super::circular_path_bounds(path).unwrap();
            for (found, expected) in [
                (bounds.left, 100.0),
                (bounds.top, 10.0),
                (bounds.right, 190.0),
                (bounds.bottom, 100.0),
            ] {
                assert!((found - expected).abs() < 0.01, "{path} {found} {expected}");
            }
        }
    }
}
