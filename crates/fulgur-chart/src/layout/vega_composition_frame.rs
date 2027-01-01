//! The canvas of layered and concatenated Vega-Lite views, sized like Vega's
//! `autosize: "pad"`.
//!
//! Every node is measured with everything drawn around it (axes, legends, the title), in
//! coordinates whose origin is the top-left corner of its view. A concatenation places the
//! views on Vega's grid layout (`vega_grid`). The view of a concatenation itself has no size.
//!
//! When the size of the whole image is given instead (`SizeMode::Canvas`), the views are
//! scaled until the framed result has that size. `ViewSide` asks for the same along one side
//! of a layer, or for no room around the view at all.

use super::common::OUTER_PAD;
use super::vega_composition::{self, AxisPart, PlotRect, ViewParts};
use super::vega_frame::{
    Bounds, CornerRoom, MIN_TITLED_SHARE, Strokes, clipped, side, title_items, title_span,
    titles_run_upright, view_rectangle,
};
use super::{ChartSize, vega_axes, vega_facet, vega_frame, vega_grid, vega_legend, vega_view};
use crate::guard::InputLimits;
use crate::ir::{
    AxisSpec, ChartJsTitle, ChartKind, ChartSpec, SizeMode, VegaCompositionNode, VegaConcatNode,
    VegaFacet, VegaLegendOrient, VegaResolutionMode, VegaViewBox, ViewFrame, ViewPadding, ViewSide,
};
use crate::scene::{ClipRect, Prim, Scene};
use crate::text::TextMeasurer;

/// Vega's default frame, for compositions built without one.
const DEFAULT_FRAME: ViewFrame = ViewFrame {
    padding: ViewPadding {
        left: 5.0,
        top: 5.0,
        right: 5.0,
        bottom: 5.0,
    },
    width: ViewSide::Pad,
    height: ViewSide::Pad,
};
/// Rounds to find the scale that fills a given canvas.
const FIT_ROUNDS: usize = 12;
/// The smallest view side a given canvas leaves.
const MIN_VIEW_SIDE: f64 = 1.0;
/// Two lengths this close are the same.
const SAME: f64 = 1e-6;

/// A node and everything drawn around it. The origin is the top-left corner of its view.
struct Cell {
    items: Vec<Prim>,
    /// The width and height of the view: nothing for a concatenation.
    view: (f64, f64),
    /// How far the axes of the view reach from it.
    axes: vega_axes::AxisReach,
    /// How many pieces dash patterns cut the lines of all axes in the cell into.
    axis_dashes: f64,
    /// The sizes of the concatenated views, which gradient legends are as long as.
    views: Vec<(f64, f64)>,
    /// The size of the view with the corners that legends stand in: that of `view`, or the
    /// common length of concatenated views across their row or column.
    corner_view: (f64, f64),
    bounds: Bounds,
    /// `bounds` without the length of the title along the side it stands on.
    untitled: Bounds,
    /// `untitled` without the length of the legends either.
    fitted: Bounds,
    /// Whether the title is longer than what it stands beside.
    title_sticks_out: bool,
    title_runs_upright: bool,
    /// Whether a title inside the image that runs along `(x, y)`, of an axis or of a
    /// concatenated view, is longer than everything else beside it.
    inner_titles_stick_out: (bool, bool),
}

impl Cell {
    fn new(items: Vec<Prim>, view: (f64, f64), bounds: Bounds) -> Self {
        Self {
            items,
            view,
            axes: Default::default(),
            axis_dashes: 0.0,
            views: vec![view],
            corner_view: view,
            bounds,
            untitled: bounds,
            fitted: bounds,
            title_sticks_out: false,
            title_runs_upright: false,
            inner_titles_stick_out: (false, false),
        }
    }

    /// Add what the image always makes room for.
    fn surround(&mut self, drawn: vega_facet::Drawn) {
        self.items.extend(drawn.items);
        for bounds in [&mut self.bounds, &mut self.untitled, &mut self.fitted] {
            bounds.union(drawn.bounds);
        }
    }
}

/// What the image makes room for.
#[derive(Clone, Copy)]
struct Room {
    title: TitleRoom,
    /// Whether the titles along `(x, y)` of axes and concatenated views are cut off where
    /// the rest of their view ends.
    cut_titles: (bool, bool),
}

/// How much room the image makes for its title.
#[derive(Clone, Copy, PartialEq)]
enum TitleRoom {
    /// The title is not cut off.
    Whole,
    /// Its lines have room, but not their length.
    Lines,
}

/// What makes room for legends in a corner that stick out of their node.
#[derive(Clone, Copy, PartialEq)]
enum CornerLegends {
    /// Nothing does: the image cuts them off.
    Cut,
    /// The image does, but the views do not give way to them.
    Shown,
    /// The image does, and its views shrink for them if its size is given.
    Fitted,
}

/// A root node with its padding.
struct FramedRoot {
    scene: Scene,
    /// The size the image needs when the length of its legends is left out, in whole pixels
    /// around the view.
    needed: (f64, f64),
    /// `needed` before the far sides are rounded up.
    exact: (f64, f64),
    title_sticks_out: bool,
    title_runs_upright: bool,
    inner_titles_stick_out: (bool, bool),
}

/// A root node whose views were scaled to fill a canvas.
struct FittedRoot {
    framed: FramedRoot,
    scale: (f64, f64),
}

/// How the image and the views relate along one side.
#[derive(Clone, Copy)]
struct SideFit {
    /// The length of the image, or `None` when it grows around the views.
    image: Option<f64>,
    /// The largest scale of the views: 1 for a side the caller did not resize.
    max_scale: f64,
    /// Whether nothing makes room for what is drawn around the views.
    fixed: bool,
}

impl SideFit {
    fn new(side: ViewSide) -> Self {
        let (image, fixed) = match side {
            ViewSide::Pad => (None, false),
            ViewSide::Fit(size) => (Some(size), false),
            ViewSide::Fixed(size) => (Some(size), true),
        };
        Self {
            image,
            max_scale: f64::INFINITY,
            fixed,
        }
    }

    /// The fit of a side whose image length was given from outside; `kept` when that is
    /// its natural length.
    fn canvas(side: ViewSide, size: f64, kept: bool) -> Self {
        Self {
            image: Some(size),
            max_scale: if kept { 1.0 } else { f64::INFINITY },
            fixed: kept && matches!(side, ViewSide::Fixed(_)),
        }
    }

    fn overflows(self, needed: f64) -> bool {
        self.image.is_some_and(|image| image < needed - SAME)
    }
}

/// What a root is fitted to.
#[derive(Clone, Copy)]
struct Fit {
    width: SideFit,
    height: SideFit,
    padding: ViewPadding,
    corners: CornerRoom,
    /// Whether the views give way to legends that stick out of a corner.
    fits_corners: bool,
}

impl Fit {
    /// The part of `bounds` the image makes room for beside a view at the origin.
    fn around(self, bounds: Bounds, view: (f64, f64)) -> Bounds {
        let mut bounds = bounds;
        if self.width.fixed {
            (bounds.left, bounds.right) = (0.0, view.0);
        }
        if self.height.fixed {
            (bounds.top, bounds.bottom) = (0.0, view.1);
        }
        bounds
    }

    /// Whether something of the size `needed` does not fit the image.
    fn overflows(self, needed: (f64, f64)) -> bool {
        self.width.overflows(needed.0) || self.height.overflows(needed.1)
    }
}

/// Build a composition and the canvas around it.
pub(super) fn build(
    spec: &ChartSpec,
    root: &VegaCompositionNode,
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<Scene, String> {
    let frame = spec.view_frame.unwrap_or(DEFAULT_FRAME);
    let (width, height) = if spec.size_mode == SizeMode::Canvas {
        // A side the caller did not resize keeps its views, unless the other side's size
        // made the surroundings grow.
        let kept = spec.legend_options.vega_inner_size;
        (
            SideFit::canvas(frame.width, spec.width, kept.0.is_some()),
            SideFit::canvas(frame.height, spec.height, kept.1.is_some()),
        )
    } else {
        (SideFit::new(frame.width), SideFit::new(frame.height))
    };
    let fits = |side| matches!(side, ViewSide::Fit(_));
    let corners = if spec.size_mode == SizeMode::Canvas {
        CornerRoom::Within(width.image, height.image)
    } else if fits(frame.width) || fits(frame.height) {
        CornerRoom::Never
    } else {
        CornerRoom::Always
    };
    let fit = Fit {
        corners,
        fits_corners: false,
        width,
        height,
        padding: frame.padding,
    };
    let scene = if spec.size_mode == SizeMode::Canvas && is_concat(root) && has_corner_legends(root)
    {
        fit_concat_corners(root, fit, m, limits)?
    } else {
        fit_image(root, fit, m, limits)?
    };
    if spec.size_mode == SizeMode::Canvas {
        let kept = spec.legend_options.vega_inner_size;
        let forced = (kept.0.is_none(), kept.1.is_none());
        let needed = scene.framed.needed;
        let cut = (
            fit.width.overflows(needed.0),
            fit.height.overflows(needed.1),
        );
        check_ranges(root, forced, scene.scale, &|spec, sides, view| {
            super::vega_frame::check_forced_ranges(spec, sides, view, cut)
        })?;
    } else {
        let fitted = (fits(frame.width), fits(frame.height));
        check_ranges(
            root,
            fitted,
            scene.scale,
            &super::vega_frame::check_fitted_ranges,
        )?;
    }
    let scene = scene.framed.scene;
    for (name, value) in [("width", scene.width), ("height", scene.height)] {
        if !value.is_finite() || value > limits.max_dimension_px {
            return Err(format!(
                "scene {name} {value:.0} exceeds limit {:.0}",
                limits.max_dimension_px
            ));
        }
    }
    Ok(scene)
}

/// Run `check` on every view, with its size once the views are scaled.
fn check_ranges(
    node: &VegaCompositionNode,
    sides: (bool, bool),
    scale: (f64, f64),
    check: &impl Fn(&ChartSpec, (bool, bool), (f64, f64)) -> Result<(), String>,
) -> Result<(), String> {
    let children = match node {
        VegaCompositionNode::Unit(leaf) => {
            let view = match scale {
                (1.0, 1.0) => (leaf.spec.width, leaf.spec.height),
                (x, y) => (
                    (leaf.spec.width * x).max(MIN_VIEW_SIDE),
                    (leaf.spec.height * y).max(MIN_VIEW_SIDE),
                ),
            };
            return check(&leaf.spec, sides, view)
                .map_err(|error| format!("{}: {error}", leaf.path));
        }
        VegaCompositionNode::Layer(layer) => &layer.children,
        VegaCompositionNode::Concat(concat) => &concat.children,
    };
    children
        .iter()
        .try_for_each(|child| check_ranges(child, sides, scale, check))
}

/// Lay out a concatenation on an image of a given size. Growing views never cover the
/// legends in its corners, because it has no width or height of its own, so the views give
/// way to them, unless they would lose half of their size or of what the image leaves them.
fn fit_concat_corners(
    root: &VegaCompositionNode,
    fit: Fit,
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<FittedRoot, String> {
    let with = |corners, fits_corners| Fit {
        corners,
        fits_corners,
        ..fit
    };
    let cut = fit_image(root, with(CornerRoom::Never, false), m, limits)?;
    // Views that grew into the room of the legends lose nothing by staying as they are.
    let least = |cut: f64| MIN_TITLED_SHARE * cut.min(1.0);
    Ok(
        match fit_image(root, with(CornerRoom::Always, true), m, limits) {
            Ok(shown)
                if shown.scale.0 >= least(cut.scale.0) && shown.scale.1 >= least(cut.scale.1) =>
            {
                shown
            }
            _ => cut,
        },
    )
}

/// Whether a node or a view in it has a legend in a corner.
fn has_corner_legends(node: &VegaCompositionNode) -> bool {
    node.legends()
        .legends
        .iter()
        .any(|legend| legend.orient.is_inside())
        || match node {
            VegaCompositionNode::Unit(_) | VegaCompositionNode::Layer(_) => false,
            VegaCompositionNode::Concat(concat) => concat.children.iter().any(has_corner_legends),
        }
}

/// Lay out the image, scaling the views along the sides whose length is given.
fn fit_image(
    root: &VegaCompositionNode,
    fit: Fit,
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<FittedRoot, String> {
    let mut fitted = fit_title(root, fit, (false, false), m, limits)?;
    let long = fitted.framed.inner_titles_stick_out;
    let long = (
        long.0 && fit.width.image.is_some(),
        long.1 && fit.height.image.is_some(),
    );
    if long.0 || long.1 {
        // Titles that leave the views no room, or less than half of it, are cut off.
        let cut = fit_title(root, fit, long, m, limits)?;
        let needed = fitted.framed.needed;
        let squeezed = (
            long.0
                && (fit.width.overflows(needed.0)
                    || fitted.scale.0 < MIN_TITLED_SHARE * cut.scale.0),
            long.1
                && (fit.height.overflows(needed.1)
                    || fitted.scale.1 < MIN_TITLED_SHARE * cut.scale.1),
        );
        if squeezed == long {
            fitted = cut;
        } else if squeezed.0 || squeezed.1 {
            fitted = fit_title(root, fit, squeezed, m, limits)?;
        }
    }
    if is_concat(root) && fit.overflows(fitted.framed.needed) {
        // Layers are cut off at the edges like a single view, but whole views of a
        // concatenation would be missing.
        let least = fitted.framed.needed;
        return Err(format!(
            "Vega-Lite composition cannot be sized {:.0}×{:.0}: its spacing, axes, legends and titles need at least {:.0}×{:.0}",
            fit.width.image.unwrap_or(least.0),
            fit.height.image.unwrap_or(least.1),
            least.0,
            least.1
        ));
    }
    let scene = &mut fitted.framed.scene;
    scene.width = fit.width.image.unwrap_or(scene.width);
    scene.height = fit.height.image.unwrap_or(scene.height);
    Ok(fitted)
}

/// Lay out the image with its title, scaling the views along the sides whose length is given.
fn fit_title(
    root: &VegaCompositionNode,
    fit: Fit,
    cut_titles: (bool, bool),
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<FittedRoot, String> {
    let room = |title| Room { title, cut_titles };
    // The largest views beside everything but the length of the title.
    let mut fitted = scale_to(root, fit, room(TitleRoom::Lines), m, limits)?;
    if fitted.framed.title_sticks_out {
        let upright = fitted.framed.title_runs_upright;
        let side = if upright { fit.height } else { fit.width };
        let along = |scale: (f64, f64)| if upright { scale.1 } else { scale.0 };
        // The views give way to a title that is a little too long. One that would take half
        // of their room is cut off instead, as for a single view.
        let titled = scale_to(root, fit, room(TitleRoom::Whole), m, limits)?;
        if side.image.is_none()
            || (along(titled.scale) >= MIN_TITLED_SHARE * along(fitted.scale)
                && !fit.overflows(titled.framed.needed))
        {
            fitted = titled;
        }
    }
    Ok(fitted)
}

fn scale_to(
    root: &VegaCompositionNode,
    fit: Fit,
    room: Room,
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<FittedRoot, String> {
    let span = view_span(root);
    let mut search = (
        ScaleSearch::new(fit.width, span.0),
        ScaleSearch::new(fit.height, span.1),
    );
    let mut scale = (1.0, 1.0);
    let mut framed = frame(root, scale, fit, room, m, limits)?;
    // Surroundings that change with the views may alternate between two sizes; an image
    // whose content stays inside is better than one that is cut off.
    let mut inside: Option<FittedRoot> = None;
    for _ in 0..FIT_ROUNDS {
        let next = (
            search.0.next(framed.needed.0, framed.exact.0),
            search.1.next(framed.needed.1, framed.exact.1),
        );
        if (next.0 - scale.0).abs() <= SAME && (next.1 - scale.1).abs() <= SAME {
            break;
        }
        let resized = frame(root, next, fit, room, m, limits)?;
        let previous = FittedRoot {
            framed: std::mem::replace(&mut framed, resized),
            scale: std::mem::replace(&mut scale, next),
        };
        if !fit.overflows(previous.framed.needed) {
            inside = Some(previous);
        }
    }
    let last = FittedRoot { framed, scale };
    if !fit.overflows(last.framed.needed) {
        return Ok(last);
    }
    let shrunk = shrink_to(root, fit, last, room, m, limits)?;
    match inside {
        // Losing whole views is worse than leaving some of the canvas empty.
        Some(inside) if is_concat(root) && fit.overflows(shrunk.framed.needed) => Ok(inside),
        _ => Ok(shrunk),
    }
}

/// Shrink the views of a `fitted` root along the sides that run over the image, keeping the
/// other side. A side whose surroundings alone are too long ends up at its shortest.
fn shrink_to(
    root: &VegaCompositionNode,
    fit: Fit,
    mut fitted: FittedRoot,
    room: Room,
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<FittedRoot, String> {
    for across in [true, false] {
        let along = |(x, y): (f64, f64)| if across { x } else { y };
        let side = if across { fit.width } else { fit.height };
        let too_long = |root: &FittedRoot| side.overflows(along(root.framed.needed));
        if !too_long(&fitted) {
            continue;
        }
        let (mut low, mut high) = (0.0, along(fitted.scale));
        let kept = fitted.scale;
        let at = |by: f64| -> Result<FittedRoot, String> {
            let scale = if across { (by, kept.1) } else { (kept.0, by) };
            let framed = frame(root, scale, fit, room, m, limits)?;
            Ok(FittedRoot { framed, scale })
        };
        fitted = at(low)?;
        if too_long(&fitted) {
            continue;
        }
        for _ in 0..FIT_ROUNDS {
            let middle = (low + high) / 2.0;
            let tried = at(middle)?;
            if too_long(&tried) {
                high = middle;
            } else {
                low = middle;
                fitted = tried;
            }
        }
    }
    Ok(fitted)
}

/// The search for the scale of the views along one side of the image.
struct ScaleSearch {
    fit: SideFit,
    scale: f64,
    /// The length of the views the image size depends on, at scale 1.
    span: f64,
    /// The scale and image length of the round before.
    previous: Option<(f64, f64)>,
}

impl ScaleSearch {
    fn new(fit: SideFit, span: f64) -> Self {
        Self {
            fit,
            scale: 1.0,
            span,
            previous: None,
        }
    }

    /// The next scale to try, given the image length this one needs in whole pixels and
    /// exactly. The rounding would distort the slope, so that is measured without it.
    fn next(&mut self, needed: f64, exact: f64) -> f64 {
        let Some(image) = self.fit.image.filter(|image| (image - needed).abs() > SAME) else {
            return self.scale;
        };
        // Images grow at most as fast as their views, and slower where the longest part of
        // a row or column is not the one with the longest view.
        let measured = self.previous.and_then(|(scale, length)| {
            let slope = (exact - length) / (self.scale - scale);
            (slope.is_finite() && slope > SAME).then_some(slope)
        });
        let slope = measured.map_or(self.span, |slope| slope.min(self.span));
        self.previous = Some((self.scale, exact));
        self.scale = (self.scale + (image - needed) / slope).clamp(0.0, self.fit.max_scale);
        self.scale
    }
}

fn is_concat(node: &VegaCompositionNode) -> bool {
    matches!(node, VegaCompositionNode::Concat(_))
}

/// The view in each cell of the grid of a concatenation, and whether it has data. Cells of
/// a facet without data are as large as its first view.
fn grid_views(concat: &VegaConcatNode) -> impl Iterator<Item = (&VegaCompositionNode, bool)> {
    let children = &concat.children;
    let cells = concat.facet.as_deref().map(|facet| &facet.cells);
    (0..cells.map_or(children.len(), Vec::len)).filter_map(move |index| {
        let child = cells.map_or(Some(index), |cells| cells[index]);
        Some((children.get(child.unwrap_or(0))?, child.is_some()))
    })
}

/// The length of the views across and down a node, without anything around them.
fn view_span(node: &VegaCompositionNode) -> (f64, f64) {
    match node {
        VegaCompositionNode::Unit(leaf) => (
            leaf.spec.width.max(MIN_VIEW_SIDE),
            leaf.spec.height.max(MIN_VIEW_SIDE),
        ),
        VegaCompositionNode::Layer(layer) => (
            layer.width.max(MIN_VIEW_SIDE),
            layer.height.max(MIN_VIEW_SIDE),
        ),
        VegaCompositionNode::Concat(concat) => {
            let spans: Vec<_> = grid_views(concat)
                .map(|(child, _)| view_span(child))
                .collect();
            concat.layout.span(&spans)
        }
    }
}

/// Scale every view of a node, keeping what is drawn around them.
fn scale_views(node: &mut VegaCompositionNode, (sx, sy): (f64, f64)) {
    let scaled = |side: f64, by: f64| (side * by).max(MIN_VIEW_SIDE);
    match node {
        VegaCompositionNode::Unit(leaf) => {
            leaf.spec.width = scaled(leaf.spec.width, sx);
            leaf.spec.height = scaled(leaf.spec.height, sy);
        }
        VegaCompositionNode::Layer(layer) => {
            layer.width = scaled(layer.width, sx);
            layer.height = scaled(layer.height, sy);
            for child in &mut layer.children {
                scale_views(child, (sx, sy));
            }
        }
        VegaCompositionNode::Concat(concat) => {
            for child in &mut concat.children {
                scale_views(child, (sx, sy));
            }
        }
    }
}

/// Lay out the root at a `scale` of its views, with the padding around it.
fn frame(
    root: &VegaCompositionNode,
    scale: (f64, f64),
    fit: Fit,
    room: Room,
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<FramedRoot, String> {
    let mut node = root.clone();
    if scale != (1.0, 1.0) {
        scale_views(&mut node, scale);
    }
    vega_view::resolve_node(&mut node, m);
    let root = lay_out_root(&node, fit, fit.corners, room, m, limits)?;
    if !fit.corners.is_exceeded(root.scene.width, root.scene.height) {
        return Ok(root);
    }
    lay_out_root(&node, fit, CornerRoom::Never, room, m, limits)
}

/// Lay out the scaled root, with or without room for legends that stick out of a corner.
fn lay_out_root(
    node: &VegaCompositionNode,
    fit: Fit,
    corners: CornerRoom,
    room: Room,
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<FramedRoot, String> {
    let legends = match corners {
        CornerRoom::Never => CornerLegends::Cut,
        _ if fit.fits_corners => CornerLegends::Fitted,
        _ => CornerLegends::Shown,
    };
    let place = Place::default();
    let cell = measure(node, place, legends, room.cut_titles, m, limits)?;
    let (drawn, fitted) = match room.title {
        TitleRoom::Lines => (cell.untitled, cell.fitted),
        TitleRoom::Whole => {
            // Only the length of the title differs between the two.
            let mut fitted = cell.fitted;
            if cell.title_sticks_out && cell.title_runs_upright {
                (fitted.top, fitted.bottom) = (cell.bounds.top, cell.bounds.bottom);
            } else if cell.title_sticks_out {
                (fitted.left, fitted.right) = (cell.bounds.left, cell.bounds.right);
            }
            (cell.bounds, fitted)
        }
    };
    // Nothing makes room for what is drawn around a view of a fixed size.
    let (drawn, fitted) = (fit.around(drawn, cell.view), fit.around(fitted, cell.view));
    let near = (side(-fitted.left), side(-fitted.top));
    let (left, top) = if legends != CornerLegends::Cut {
        (side(-drawn.left), side(-drawn.top))
    } else {
        near
    };
    let padding = fit.padding;
    let origin = (padding.left + left, padding.top + top);
    let far = |bounds: Bounds| {
        (
            (bounds.right - cell.view.0).max(0.0),
            (bounds.bottom - cell.view.1).max(0.0),
        )
    };
    let size = |near: (f64, f64), far: (f64, f64)| {
        (
            padding.left + near.0 + cell.view.0 + far.0 + padding.right,
            padding.top + near.1 + cell.view.1 + far.1 + padding.bottom,
        )
    };
    let whole = |(x, y): (f64, f64)| (side(x), side(y));
    let (width, height) = size((left, top), whole(far(drawn)));
    let needed = size(near, whole(far(fitted)));
    let exact = size(near, far(fitted));
    Ok(FramedRoot {
        scene: Scene {
            width,
            height,
            items: vec![group(origin, cell.items)],
        },
        needed,
        exact,
        title_sticks_out: cell.title_sticks_out,
        title_runs_upright: cell.title_runs_upright,
        inner_titles_stick_out: cell.inner_titles_stick_out,
    })
}

fn group((translate_x, translate_y): (f64, f64), children: Vec<Prim>) -> Prim {
    Prim::Group {
        translate_x,
        translate_y,
        clip: None,
        children,
    }
}

/// Where a node stands in the composition.
#[derive(Clone, Copy, Default)]
struct Place<'a> {
    /// Whether it is a child of a concatenation, whose children always keep clear of each
    /// other's legends.
    concatenated: bool,
    parts: ViewParts,
    /// The facet it is a view of, with its row, its column and its cell there.
    facet: Option<(&'a VegaFacet, (usize, usize, usize))>,
}

/// Lay out a node with the legends and the title around it.
fn measure(
    node: &VegaCompositionNode,
    place: Place<'_>,
    corners: CornerLegends,
    cut_titles: (bool, bool),
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<Cell, String> {
    let concatenated = place.concatenated;
    let mut cell = match node {
        VegaCompositionNode::Concat(concat) => concat_cell(concat, corners, cut_titles, m, limits)?,
        VegaCompositionNode::Unit(_) | VegaCompositionNode::Layer(_) => {
            view_cell(node, place.parts, cut_titles, m, limits)?
        }
    };
    add_legends(&mut cell, node, corners, m);
    let label = place.facet.and_then(|(facet, position)| {
        vega_facet::cell_label(facet, position, cell.view, cell.bounds, m)
    });
    if let Some(label) = label {
        // The name of the view stands where its title would.
        cell.surround(label);
    } else if let Some(title) = node.title() {
        let cut = concatenated.then_some(cut_titles);
        add_titles(&mut cell, is_concat(node), title, cut, m);
    }
    if let Some(view_box) = view_box(node) {
        let view = PlotRect {
            left: 0.0,
            top: 0.0,
            right: cell.view.0,
            bottom: cell.view.1,
        };
        if view_box.clip {
            // Vega draws and measures nothing outside a clipped view.
            cell.items = vec![clipped(std::mem::take(&mut cell.items), view)];
            for bounds in [&mut cell.bounds, &mut cell.untitled, &mut cell.fitted] {
                *bounds = Bounds::from(view);
            }
            cell.title_sticks_out = false;
            cell.inner_titles_stick_out = (false, false);
        }
        if let Some(rectangle) = view_rectangle(view_box, view) {
            cell.items.insert(0, rectangle);
        }
        if concatenated {
            // The outline goes around the view, but Vega adds it to everything drawn for it.
            for bounds in [&mut cell.bounds, &mut cell.untitled, &mut cell.fitted] {
                *bounds = bounds.expanded(view_box.reach);
            }
        }
    }
    if concatenated && let Some(fill) = vega_composition::background(node) {
        let Bounds {
            left,
            top,
            right,
            bottom,
        } = cell.bounds;
        cell.items.insert(
            0,
            Prim::Rect {
                x: left,
                y: top,
                w: right - left,
                h: bottom - top,
                fill,
            },
        );
    }
    Ok(cell)
}

/// A unit view or a layer with its axes.
fn view_cell(
    node: &VegaCompositionNode,
    parts: ViewParts,
    cut_titles: (bool, bool),
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<Cell, String> {
    let mut layout = vega_composition::build_view(node, parts, m, limits)?;
    let rect = match node {
        // Pies and maps have a view but no Cartesian plot.
        VegaCompositionNode::Unit(leaf) if layout.plot_rect.is_none() => {
            vega_view::plot_rect(&leaf.spec, m)
        }
        _ => layout.plot_rect,
    }
    .unwrap_or(PlotRect {
        left: 0.0,
        top: 0.0,
        right: layout.width,
        bottom: layout.height,
    });
    let view = (rect.right - rect.left, rect.bottom - rect.top);
    let origin = (-rect.left, -rect.top);
    let mut bounds = Bounds {
        left: 0.0,
        top: 0.0,
        right: view.0,
        bottom: view.1,
    };
    let names = AxisTitleNames::of(node, view);
    let mut titles = Vec::new();
    names.split_bounds(
        &layout.items,
        strokes(node),
        origin,
        m,
        &mut bounds,
        &mut titles,
    );
    let mut sticks_out = (false, false);
    let rest = bounds;
    for (upright, mut title) in titles {
        let (longer, cut) = if upright {
            let longer = title.top < rest.top || title.bottom > rest.bottom;
            sticks_out.1 |= longer;
            (longer, cut_titles.1)
        } else {
            let longer = title.left < rest.left || title.right > rest.right;
            sticks_out.0 |= longer;
            (longer, cut_titles.0)
        };
        if longer && cut {
            // Only the line of the title has room.
            if upright {
                (title.top, title.bottom) = (rest.top, rest.bottom);
            } else {
                (title.left, title.right) = (rest.left, rest.right);
            }
        }
        bounds.union(title);
    }
    let reach = layout.axes;
    bounds.right = bounds.right.max(view.0 + reach.beyond.0);
    bounds.bottom = bounds.bottom.max(view.1 + reach.beyond.1);
    if parts.x_axis == AxisPart::Grid {
        bounds.top = bounds.top.min(-reach.top);
        bounds.bottom = bounds.bottom.max(view.1 + reach.bottom);
    }
    if parts.y_axis == AxisPart::Grid {
        bounds.left = bounds.left.min(-reach.left);
        bounds.right = bounds.right.max(view.0 + reach.right);
    }
    if (sticks_out.0 && cut_titles.0) || (sticks_out.1 && cut_titles.1) {
        names.clip(&mut layout.items, origin, bounds, cut_titles);
    }
    let mut cell = Cell::new(vec![group(origin, layout.items)], view, bounds);
    cell.inner_titles_stick_out = sticks_out;
    cell.axes = layout.axes;
    cell.axis_dashes = layout.axis_dashes;
    crate::guard::validate_axis_dashes(cell.axis_dashes)?;
    Ok(cell)
}

/// The texts of the axis titles of a view, and its size.
struct AxisTitleNames<'a> {
    view: (f64, f64),
    x: Vec<&'a str>,
    y: Vec<&'a str>,
}

impl<'a> AxisTitleNames<'a> {
    fn of(node: &'a VegaCompositionNode, view: (f64, f64)) -> Self {
        fn visit<'a>(node: &'a VegaCompositionNode, names: &mut AxisTitleNames<'a>) {
            match node {
                VegaCompositionNode::Unit(leaf) => {
                    let title = |axis: &'a AxisSpec| Some(vega_axes::title(axis)?.text.as_str());
                    names.x.extend(title(&leaf.spec.x_axis));
                    names.y.extend(title(&leaf.spec.y_axis));
                }
                VegaCompositionNode::Layer(layer) => {
                    for child in &layer.children {
                        visit(child, names);
                    }
                }
                VegaCompositionNode::Concat(_) => {}
            }
        }
        let mut names = Self {
            view,
            x: Vec::new(),
            y: Vec::new(),
        };
        visit(node, &mut names);
        names
    }

    /// Whether a primitive at an offset from the view is an axis title, and whether it runs
    /// along the y axis. Marks and labels can have the same text, but marks stand in
    /// the view, and the titles beside it.
    fn upright(&self, prim: &Prim, (dx, dy): (f64, f64)) -> Option<bool> {
        let Prim::StyledText(text) = prim else {
            return None;
        };
        let upright = text.rotate_deg.is_some();
        let (names, across, side) = if upright {
            (&self.y, text.x + dx, self.view.0)
        } else {
            (&self.x, text.y + dy, self.view.1)
        };
        let title = !(0.0..=side).contains(&across) && names.contains(&text.content.as_str());
        title.then_some(upright)
    }

    /// Add everything but the axis titles to `bounds`, and those to `titles` with whether
    /// they run along the y axis.
    fn split_bounds(
        &self,
        items: &[Prim],
        strokes: Strokes,
        (dx, dy): (f64, f64),
        m: &TextMeasurer,
        bounds: &mut Bounds,
        titles: &mut Vec<(bool, Bounds)>,
    ) {
        let view = PlotRect {
            left: 0.0,
            top: 0.0,
            right: self.view.0,
            bottom: self.view.1,
        };
        for item in items {
            if vega_frame::is_grid(item, view, (dx, dy)) {
                continue;
            }
            if let Prim::Group {
                translate_x,
                translate_y,
                clip: None,
                children,
            } = item
            {
                let shift = vega_frame::measured_shift((*translate_x, *translate_y));
                let offset = (dx + shift.0, dy + shift.1);
                self.split_bounds(children, strokes, offset, m, bounds, titles);
            } else if let Some(upright) = self.upright(item, (dx, dy)) {
                let mut title = Bounds::EMPTY;
                title.add_prims(std::slice::from_ref(item), strokes, (dx, dy), m);
                titles.push((upright, title));
            } else {
                bounds.add_prims(std::slice::from_ref(item), strokes, (dx, dy), m);
            }
        }
    }

    /// Cut the titles of the `(x, y)` axes off at the ends of `bounds`. Across its line a
    /// title is never cut: letters may reach out of the box it is measured by.
    fn clip(
        &self,
        items: &mut [Prim],
        (dx, dy): (f64, f64),
        bounds: Bounds,
        (cut_x, cut_y): (bool, bool),
    ) {
        for item in items {
            if let Prim::Group {
                translate_x,
                translate_y,
                clip: None,
                children,
            } = item
            {
                let offset = (dx + *translate_x, dy + *translate_y);
                self.clip(children, offset, bounds, (cut_x, cut_y));
            } else if let Some(upright) = self
                .upright(item, (dx, dy))
                .filter(|&upright| if upright { cut_y } else { cut_x })
            {
                let title = item.clone();
                let across = match &title {
                    Prim::StyledText(text) => text.size,
                    _ => 0.0,
                };
                let (over_x, over_y) = if upright {
                    (across, 0.0)
                } else {
                    (0.0, across)
                };
                *item = Prim::Group {
                    translate_x: 0.0,
                    translate_y: 0.0,
                    clip: Some(Box::new(ClipRect {
                        x: bounds.left - over_x - dx,
                        y: bounds.top - over_y - dy,
                        w: bounds.right - bounds.left + 2.0 * over_x,
                        h: bounds.bottom - bounds.top + 2.0 * over_y,
                    })),
                    children: vec![title],
                };
            }
        }
    }
}

/// The rectangle behind a view.
fn view_box(node: &VegaCompositionNode) -> Option<&VegaViewBox> {
    match node {
        VegaCompositionNode::Unit(leaf) => leaf.spec.view_box.as_deref(),
        VegaCompositionNode::Layer(layer) => layer.view_box.as_deref(),
        VegaCompositionNode::Concat(_) => None,
    }
}

/// How the marks of a node are bounded: as bars as soon as one of its layers draws bars.
fn strokes(node: &VegaCompositionNode) -> Strokes {
    fn first_bars(node: &VegaCompositionNode) -> Option<Strokes> {
        match node {
            VegaCompositionNode::Unit(leaf) => {
                Some(Strokes::of(&leaf.spec.kind)).filter(|strokes| strokes.boxes_are_bars)
            }
            VegaCompositionNode::Layer(layer) => layer.children.iter().find_map(first_bars),
            VegaCompositionNode::Concat(_) => None,
        }
    }
    first_bars(node).unwrap_or(Strokes::of(&ChartKind::Scatter))
}

/// The views of a concatenation, placed on their grid.
fn concat_cell(
    concat: &VegaConcatNode,
    corners: CornerLegends,
    cut_titles: (bool, bool),
    m: &TextMeasurer,
    limits: &InputLimits,
) -> Result<Cell, String> {
    let corners = match corners {
        CornerLegends::Fitted => CornerLegends::Fitted,
        CornerLegends::Shown | CornerLegends::Cut => CornerLegends::Shown,
    };
    let layout = &concat.layout;
    let facet = concat.facet.as_deref();
    let mut cells: Vec<Cell> = Vec::with_capacity(concat.children.len());
    let mut empty = Vec::new();
    for (index, (child, has_data)) in grid_views(concat).enumerate() {
        if !has_data {
            empty.push(index);
            cells.push(Cell::new(Vec::new(), (0.0, 0.0), Bounds::EMPTY));
            continue;
        }
        let mut place = Place {
            concatenated: true,
            ..Place::default()
        };
        if let Some(facet) = facet {
            let columns = layout.columns_of(facet.cells.len());
            place.facet = Some((facet, (index / columns, index % columns, index)));
            let part = |mode| match mode {
                VegaResolutionMode::Shared => AxisPart::Grid,
                VegaResolutionMode::Independent => AxisPart::Whole,
            };
            place.parts = ViewParts {
                x_axis: part(concat.resolve.x_axis),
                y_axis: part(concat.resolve.y_axis),
            };
        }
        cells.push(measure(child, place, corners, cut_titles, m, limits)?);
    }
    if let Some(sample) = facet.and_then(|facet| facet.cells.iter().position(Option::is_some)) {
        // Vega draws no more of a view without data than its background and its outline.
        let view = cells[sample].view;
        let fill = concat
            .children
            .first()
            .and_then(vega_composition::background);
        for index in empty {
            let bounds = Bounds {
                left: 0.0,
                top: 0.0,
                right: view.0,
                bottom: view.1,
            };
            let fill = fill.map(|fill| Prim::Rect {
                x: 0.0,
                y: 0.0,
                w: view.0,
                h: view.1,
                fill,
            });
            let view_box = concat.children.first().and_then(view_box);
            let rectangle = view_box.and_then(|view_box| {
                view_rectangle(
                    view_box,
                    PlotRect {
                        left: 0.0,
                        top: 0.0,
                        right: view.0,
                        bottom: view.1,
                    },
                )
            });
            let items = fill.into_iter().chain(rectangle).collect();
            let reach = view_box.map_or(0.0, |view_box| view_box.reach);
            cells[index] = Cell::new(items, view, bounds.expanded(reach));
            // Legends count only the views with data.
            cells[index].views.clear();
        }
    }
    let boxes: Vec<Bounds> = cells
        .iter()
        .map(|cell| match layout.flush {
            true => Bounds {
                left: 0.0,
                top: 0.0,
                right: cell.view.0,
                bottom: cell.view.1,
            },
            false => cell.bounds,
        })
        .collect();
    let mut bounds = Bounds::EMPTY;
    let mut fitted = Bounds::EMPTY;
    let mut inner_titles_stick_out = (false, false);
    let mut items = Vec::with_capacity(cells.len());
    let mut axis_dashes = 0.0;
    let corner_view = cells.first().map(|cell| cell.corner_view);
    let mut views = Vec::with_capacity(cells.len());
    let mut slots = Vec::with_capacity(cells.len());
    let origins = vega_grid::origins(&boxes, layout);
    for ((cell, bounding), origin) in cells.into_iter().zip(boxes).zip(origins) {
        views.extend_from_slice(&cell.views);
        inner_titles_stick_out.0 |= cell.inner_titles_stick_out.0;
        inner_titles_stick_out.1 |= cell.inner_titles_stick_out.1;
        // A legend longer than its view is cut off across a single row or column, like the
        // one of a single view, but never runs into the next view.
        let mut kept = cell.bounds;
        if !cell.title_sticks_out {
            if layout.is_row() {
                (kept.top, kept.bottom) = (cell.fitted.top, cell.fitted.bottom);
            } else if layout.is_column() {
                (kept.left, kept.right) = (cell.fitted.left, cell.fitted.right);
            }
        }
        fitted.union(kept.translated(origin.0, origin.1));
        let placed = cell.bounds.translated(origin.0, origin.1);
        bounds.union(placed);
        slots.push(vega_facet::Slot {
            origin,
            view: cell.view,
            bounds: match layout.flush {
                true => bounding.translated(origin.0, origin.1),
                false => placed,
            },
        });
        axis_dashes += cell.axis_dashes;
        items.push(group(origin, cell.items));
    }
    let surroundings =
        facet.map(|facet| vega_facet::surroundings(concat, facet, &slots, bounds, m));
    if let Some(surroundings) = &surroundings {
        axis_dashes += vega_axes::dash_pieces(&surroundings.items);
    }
    crate::guard::validate_axis_dashes(axis_dashes)?;
    let mut cell = Cell::new(items, (0.0, 0.0), bounds);
    cell.axis_dashes = axis_dashes;
    cell.views = views;
    if let Some(corner_view) = corner_view {
        if concat.has_common_side && layout.is_row() {
            cell.corner_view = (0.0, corner_view.1);
        } else if concat.has_common_side {
            cell.corner_view = (corner_view.0, 0.0);
        }
    }
    cell.fitted = fitted;
    cell.inner_titles_stick_out = inner_titles_stick_out;
    if let Some(surroundings) = surroundings {
        // Vega draws the shared axes and the headers first, so the views cover them.
        let views = std::mem::take(&mut cell.items);
        cell.surround(surroundings);
        cell.items.extend(views);
    }
    Ok(cell)
}

/// Draw the legends of a node around everything drawn for it so far.
fn add_legends(
    cell: &mut Cell,
    node: &VegaCompositionNode,
    corners: CornerLegends,
    m: &TextMeasurer,
) {
    let legends = &node.legends().legends;
    if legends.is_empty() {
        return;
    }
    // Legends on the right and on the top clear the axes there. The labels of a y axis that
    // stick out above the view do not move a legend on the top.
    let (right, top) = if is_concat(node) {
        (cell.bounds.right, side(-cell.bounds.top))
    } else {
        (cell.view.0 + cell.axes.right, cell.axes.top.ceil())
    };
    // The legend layout expects a chart on a canvas with the usual margin.
    let shift = (OUTER_PAD + side(-cell.bounds.left), OUTER_PAD + top);
    let plot = PlotRect {
        left: shift.0,
        top: shift.1,
        right: shift.0 + right,
        bottom: shift.1 + cell.view.1,
    };
    let size = ChartSize {
        width: shift.0 + cell.bounds.right + OUTER_PAD,
        height: shift.1 + cell.bounds.bottom.ceil() + OUTER_PAD,
    };
    let placement = vega_legend::arrange(
        legends,
        Some(plot),
        &cell.views,
        Some(cell.corner_view),
        size,
        m,
    );
    let back = (-(placement.dx + shift.0), -(placement.dy + shift.1));
    for (orient, [x, y, width, height]) in placement.boxes() {
        let legend = Bounds {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        }
        .translated(back.0, back.1);
        if corners != CornerLegends::Cut || !orient.is_inside() {
            cell.bounds.union(legend);
        }
        match orient {
            VegaLegendOrient::Top | VegaLegendOrient::Bottom => {
                cell.fitted.top = cell.fitted.top.min(legend.top);
                cell.fitted.bottom = cell.fitted.bottom.max(legend.bottom);
            }
            VegaLegendOrient::Left | VegaLegendOrient::Right => {
                cell.fitted.left = cell.fitted.left.min(legend.left);
                cell.fitted.right = cell.fitted.right.max(legend.right);
            }
            // Vega leaves the legends in a corner of the plot out of the fit.
            _ if corners == CornerLegends::Fitted => cell.fitted.union(legend),
            _ => {}
        }
    }
    cell.untitled = cell.bounds;
    let scene = placement.wrap(Scene {
        width: size.width,
        height: size.height,
        items: vec![group(shift, std::mem::take(&mut cell.items))],
    });
    cell.items = vec![group(back, scene.items)];
}

/// Draw the title of a view or a concatenation (`concat`) beside everything drawn so far, along
/// what its `frame` names. `cut` tells for the title of a concatenated node whether one along
/// `(x, y)` ends where the rest of the node does.
fn add_titles(
    cell: &mut Cell,
    concat: bool,
    title: &crate::ir::VegaTitle,
    cut: Option<(bool, bool)>,
    m: &TextMeasurer,
) {
    let titles: Vec<&ChartJsTitle> = title.visible().collect();
    // The group of a concatenation has no size of its own in Vega.
    let (right, bottom) = if concat { (0.0, 0.0) } else { cell.view };
    let group = PlotRect {
        left: 0.0,
        top: 0.0,
        right,
        bottom,
    };
    let along = title_span(&titles, group, cell.bounds);
    let mut items = title_items(&titles, along, cell.bounds);
    if items.is_empty() {
        return;
    }
    let mut bounds = Bounds::EMPTY;
    bounds.add_prims(&items, Strokes::of(&ChartKind::Scatter), (0.0, 0.0), m);
    let upright = titles_run_upright(&titles);
    let across = if upright {
        cell.title_sticks_out = bounds.top < cell.fitted.top || bounds.bottom > cell.fitted.bottom;
        Bounds {
            top: along.top,
            bottom: along.bottom,
            ..bounds
        }
    } else {
        cell.title_sticks_out = bounds.left < cell.fitted.left || bounds.right > cell.fitted.right;
        Bounds {
            left: along.left,
            right: along.right,
            ..bounds
        }
    };
    cell.title_runs_upright = upright;
    if let Some(cut) = cut.filter(|_| cell.title_sticks_out) {
        let (sticks_out, cut) = if upright {
            (&mut cell.inner_titles_stick_out.1, cut.1)
        } else {
            (&mut cell.inner_titles_stick_out.0, cut.0)
        };
        *sticks_out = true;
        if cut {
            // Letters may reach out of the box they are measured by, so only the ends of
            // the lines are cut.
            let mut clip = bounds;
            if upright {
                (clip.top, clip.bottom) = (cell.bounds.top, cell.bounds.bottom);
                let slack = bounds.right - bounds.left;
                (clip.left, clip.right) = (bounds.left - slack, bounds.right + slack);
            } else {
                (clip.left, clip.right) = (cell.bounds.left, cell.bounds.right);
                let slack = bounds.bottom - bounds.top;
                (clip.top, clip.bottom) = (bounds.top - slack, bounds.bottom + slack);
            }
            items = vec![Prim::Group {
                translate_x: 0.0,
                translate_y: 0.0,
                clip: Some(Box::new(ClipRect {
                    x: clip.left,
                    y: clip.top,
                    w: clip.right - clip.left,
                    h: clip.bottom - clip.top,
                })),
                children: items,
            }];
            cell.title_sticks_out = false;
            bounds = across;
        }
    }
    cell.bounds.union(bounds);
    cell.untitled.union(across);
    cell.fitted.union(across);
    cell.items.extend(items);
}
