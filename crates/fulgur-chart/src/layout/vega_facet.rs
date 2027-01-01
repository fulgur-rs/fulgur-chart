//! What stands around the views of a Vega-Lite facet: the names of its rows, columns and
//! views, and the axes that the views share.
//!
//! This follows Vega's `trellisLayout` (headers and footers along the grid of the views, then
//! the titles) and `titleLayout` (a text beside what it belongs to).

use super::vega_axes;
use super::vega_composition::PlotRect;
use super::vega_frame::{self, Bounds, Strokes};
use super::{vega_composition, vega_text};
use crate::ir::{
    ChartJsTitleAlign, ChartKind, TextBaseline, VegaCompositionNode, VegaConcatNode, VegaFacet,
    VegaFacetHeader, VegaHeaderOrient, VegaHeaderText, VegaResolutionMode, VegaTextAlign,
};
use crate::scene::{Prim, StyledText};
use crate::text::TextMeasurer;

/// Vega-Lite's distance between the title of the rows or columns and their headers, on top
/// of the padding of the title.
const TITLE_OFFSET: f64 = 10.0;

/// Things drawn around an origin and the box they take.
#[derive(Clone)]
pub(super) struct Drawn {
    pub(super) items: Vec<Prim>,
    pub(super) bounds: Bounds,
}

impl Drawn {
    fn empty(width: f64, height: f64) -> Self {
        Self {
            items: Vec::new(),
            bounds: Bounds {
                left: 0.0,
                top: 0.0,
                right: width,
                bottom: height,
            },
        }
    }

    fn add(&mut self, other: Self) {
        self.items.extend(other.items);
        self.bounds.union(other.bounds);
    }

    fn moved(self, (x, y): (f64, f64)) -> Self {
        Self {
            items: vec![Prim::Group {
                translate_x: x,
                translate_y: y,
                clip: None,
                children: self.items,
            }],
            bounds: self.bounds.translated(x, y),
        }
    }
}

/// Which way a header reads by default.
#[derive(Clone, Copy, PartialEq)]
enum Channel {
    Row,
    /// The columns, or the views of a wrapped facet.
    Column,
}

/// One view of the grid at its place.
#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub(super) origin: (f64, f64),
    pub(super) view: (f64, f64),
    /// What the headers keep clear of.
    pub(super) bounds: Bounds,
}

fn side_of(text: &VegaHeaderText, channel: Channel) -> VegaHeaderOrient {
    text.orient.unwrap_or(match channel {
        Channel::Row => VegaHeaderOrient::Left,
        Channel::Column => VegaHeaderOrient::Top,
    })
}

fn stands_beside(side: VegaHeaderOrient) -> bool {
    matches!(side, VegaHeaderOrient::Left | VegaHeaderOrient::Right)
}

/// Place a header beside `around`. Along that side it is anchored to a view of the size
/// `frame` at the origin.
fn place(
    text: &VegaHeaderText,
    index: usize,
    side: VegaHeaderOrient,
    frame: (f64, f64),
    around: Bounds,
    m: &TextMeasurer,
) -> Option<Drawn> {
    let content = text.texts.get(index).filter(|text| !text.is_empty())?;
    let lines: Vec<String> = content
        .split('\n')
        .map(|line| vega_text::truncate_to(line.trim(), text.limit, None, text.font_size, m))
        .collect();
    let beside = stands_beside(side);
    // Vega-Lite's `defaultHeaderGuideAlign` and `defaultHeaderGuideBaseline`, which take a
    // header for one on the top or on the left, and Vega's own defaults.
    let align = text.align.unwrap_or(match text.anchor {
        ChartJsTitleAlign::Start => VegaTextAlign::Left,
        ChartJsTitleAlign::End => VegaTextAlign::Right,
        ChartJsTitleAlign::Center => text
            .angle
            .and_then(|angle| vega_axes::default_align(Some(angle), !beside, !beside))
            .unwrap_or(VegaTextAlign::Center),
    });
    let baseline = text.baseline.unwrap_or(match text.angle {
        Some(angle) => vega_axes::default_baseline(Some(angle), !beside, !beside)
            .unwrap_or(TextBaseline::Middle),
        None => TextBaseline::Top,
    });
    let angle = text.angle.unwrap_or(match side {
        VegaHeaderOrient::Left => 270.0,
        VegaHeaderOrient::Right => 90.0,
        VegaHeaderOrient::Top | VegaHeaderOrient::Bottom => 0.0,
    });
    let weight = text.font_weight.as_deref();
    let width = lines
        .iter()
        .map(|line| vega_frame::styled_width(line, text.font_size, weight, m))
        .fold(0.0, f64::max);
    let line_height = text
        .line_height
        .unwrap_or(text.font_size + vega_axes::TITLE_LINE_GAP);
    let height = text.font_size + (lines.len() - 1) as f64 * line_height;
    let anchor = vega_axes::anchor_of(align);
    let angle = angle.rem_euclid(360.0);
    let size = vega_frame::text_block_bounds(
        (0.0, 0.0),
        text.font_size,
        anchor,
        baseline,
        (width, height),
        angle,
    );
    let (start, end) = match side {
        VegaHeaderOrient::Left => (frame.1, 0.0),
        VegaHeaderOrient::Right => (0.0, frame.1),
        VegaHeaderOrient::Top | VegaHeaderOrient::Bottom => (0.0, frame.0),
    };
    let along = match text.anchor {
        ChartJsTitleAlign::Start => start,
        ChartJsTitleAlign::Center => (start + end) / 2.0,
        ChartJsTitleAlign::End => end,
    };
    let (width, height) = (size.right - size.left, size.bottom - size.top);
    let (x, y) = match side {
        VegaHeaderOrient::Top => (along, around.top - height - text.padding),
        VegaHeaderOrient::Bottom => (along, around.bottom + text.padding),
        VegaHeaderOrient::Left => (around.left - width - text.padding, along),
        VegaHeaderOrient::Right => (around.right + width + text.padding, along),
    };
    let bounds = size.translated(x, y);
    let (sin, cos) = vega_frame::sin_cos(angle);
    let shift = vega_frame::baseline_shift(baseline, text.font_size);
    let drawn = lines.into_iter().enumerate();
    let items = drawn
        .filter(|(_, line)| !line.is_empty())
        .map(|(index, content)| {
            let down = shift + index as f64 * line_height;
            Prim::StyledText(Box::new(StyledText {
                x: x - down * sin,
                y: y + down * cos,
                size: text.font_size,
                anchor,
                fill: text.color,
                content,
                rotate_deg: vega_axes::rotation(angle),
                baseline: TextBaseline::Alphabetic,
                font_family: text.font_family.clone(),
                font_weight: text.font_weight.clone(),
                font_style: text.font_style.clone(),
                stroke: None,
                shadow: None,
            }))
        });
    Some(Drawn {
        items: items.collect(),
        bounds,
    })
}

/// The name of the view in a cell, which stands beside that view and not beside the grid:
/// always for a wrapped facet, and for rows and columns whose names are turned to the sides
/// of the other. Vega-Lite draws them even where the header has `labels: false` or is null,
/// which only concerns the names beside the grid.
pub(super) fn cell_label(
    facet: &VegaFacet,
    (row, column, cell): (usize, usize, usize),
    view: (f64, f64),
    around: Bounds,
    m: &TextMeasurer,
) -> Option<Drawn> {
    if let Some(header) = &facet.facet {
        let side = side_of(&header.label, Channel::Column);
        return place(&header.label, cell, side, view, around, m);
    }
    let turned = |header: &Option<VegaFacetHeader>, channel, index| {
        let label = &header.as_ref()?.label;
        let side = side_of(label, channel);
        (stands_beside(side) != (channel == Channel::Row)).then_some((label.clone(), index, side))
    };
    let (label, index, side) = turned(&facet.row, Channel::Row, row)
        .or_else(|| turned(&facet.column, Channel::Column, column))?;
    place(&label, index, side, view, around, m)
}

/// The headers on one side of the grid and how far they reach.
struct Headers {
    drawn: Vec<Prim>,
    bounds: Bounds,
    edge: f64,
}

/// Everything around the grid of `slots`: the axes that the views share and the headers.
/// `grid` is the box of all views.
pub(super) fn surroundings(
    concat: &VegaConcatNode,
    facet: &VegaFacet,
    slots: &[Slot],
    grid: Bounds,
    m: &TextMeasurer,
) -> Drawn {
    let mut out = Drawn {
        items: Vec::new(),
        bounds: Bounds::EMPTY,
    };
    let count = slots.len();
    if count == 0 {
        return out;
    }
    let columns = concat.layout.columns_of(count);
    let rows = count.div_ceil(columns);
    let edge_of = |side: VegaHeaderOrient, bounds: &Bounds| match side {
        VegaHeaderOrient::Left => bounds.left,
        VegaHeaderOrient::Top => bounds.top,
        VegaHeaderOrient::Right => bounds.right,
        VegaHeaderOrient::Bottom => bounds.bottom,
    };
    // Whole pixels outwards.
    let farther = |side: VegaHeaderOrient, a: f64, b: f64| match side {
        VegaHeaderOrient::Left | VegaHeaderOrient::Top => a.min(-vega_frame::side(-b)),
        VegaHeaderOrient::Right | VegaHeaderOrient::Bottom => a.max(vega_frame::side(b)),
    };
    let axes = concat
        .children
        .first()
        .map(|child| shared_axes(child, concat, m))
        .unwrap_or_default();
    let mut place_side = |side: VegaHeaderOrient, axes: Option<Drawn>| -> f64 {
        let beside = stands_beside(side);
        let (lines, header, channel) = if beside {
            (rows, &facet.row, Channel::Row)
        } else {
            (columns, &facet.column, Channel::Column)
        };
        let label = header
            .as_ref()
            .filter(|header| header.has_labels && side_of(&header.label, channel) == side)
            .map(|header| &header.label);
        // The first view on this side of each line, or the next one that exists.
        let first = |line: usize| match side {
            VegaHeaderOrient::Left => line * columns,
            VegaHeaderOrient::Right => line * columns + columns - 1,
            VegaHeaderOrient::Top => line,
            VegaHeaderOrient::Bottom => (rows - 1) * columns + line,
        };
        let start = (0..lines)
            .filter_map(|line| slots.get(first(line)))
            .fold(0.0, |start, slot| {
                farther(side, start, edge_of(side, &slot.bounds))
            });
        let mut headers = Headers {
            drawn: Vec::new(),
            bounds: Bounds::EMPTY,
            edge: 0.0,
        };
        if label.is_none() && axes.is_none() {
            return start;
        }
        for line in 0..lines {
            let step = if beside { 1 } else { columns };
            let mut index = first(line);
            while index >= count && index >= step {
                index -= step;
            }
            let Some(slot) = slots.get(index) else {
                continue;
            };
            let frame = if beside {
                (0.0, slot.view.1)
            } else {
                (slot.view.0, 0.0)
            };
            let mut header = Drawn::empty(frame.0, frame.1);
            if let Some(axes) = &axes {
                header.add(axes.clone());
            }
            let name = label.and_then(|label| place(label, line, side, frame, header.bounds, m));
            if let Some(name) = name {
                header.add(name);
            }
            let header = header.moved(if beside {
                (start, slot.origin.1)
            } else {
                (slot.origin.0, start)
            });
            headers.edge = farther(side, headers.edge, edge_of(side, &header.bounds));
            headers.bounds.union(header.bounds);
            headers.drawn.extend(header.items);
        }
        out.items.extend(headers.drawn);
        out.bounds.union(headers.bounds);
        headers.edge
    };
    let left = place_side(VegaHeaderOrient::Left, axes.left);
    let top = place_side(VegaHeaderOrient::Top, axes.top);
    let right = place_side(VegaHeaderOrient::Right, axes.right);
    let bottom = place_side(VegaHeaderOrient::Bottom, axes.bottom);

    let offset = |header: &Option<VegaFacetHeader>| match header {
        Some(VegaFacetHeader { title: Some(_), .. }) => TITLE_OFFSET,
        _ => 0.0,
    };
    let titles = [
        (&facet.row, Channel::Row),
        (&facet.column, Channel::Column),
        (&facet.facet, Channel::Column),
    ];
    for (header, channel) in titles {
        let Some(title) = header.as_ref().and_then(|header| header.title.as_ref()) else {
            continue;
        };
        let side = side_of(title, channel);
        let beside = stands_beside(side);
        let around = Drawn::empty(0.0, 0.0).bounds;
        let Some(drawn) = place(title, 0, side, (0.0, 0.0), around, m) else {
            continue;
        };
        let band = match title.anchor {
            ChartJsTitleAlign::Center => 0.5,
            anchor => f64::from(u8::from((anchor == ChartJsTitleAlign::Start) == beside)),
        };
        let at = |start: f64, end: f64| (start + band * (end - start) + 0.5).floor();
        let origin = match side {
            VegaHeaderOrient::Left => (left - offset(&facet.row), at(grid.top, grid.bottom)),
            VegaHeaderOrient::Right => (right + offset(&facet.row), at(grid.top, grid.bottom)),
            VegaHeaderOrient::Top => (at(grid.left, grid.right), top - offset(&facet.column)),
            VegaHeaderOrient::Bottom => (at(grid.left, grid.right), bottom + offset(&facet.column)),
        };
        out.add(drawn.moved(origin));
    }
    out
}

/// The axes that all views of a facet share, each beside a view without room of its own.
#[derive(Default)]
struct SharedAxes {
    left: Option<Drawn>,
    top: Option<Drawn>,
    right: Option<Drawn>,
    bottom: Option<Drawn>,
}

fn shared_axes(
    child: &VegaCompositionNode,
    concat: &VegaConcatNode,
    m: &TextMeasurer,
) -> SharedAxes {
    let mut shared = SharedAxes::default();
    let modes = (concat.resolve.x_axis, concat.resolve.y_axis);
    vega_composition::with_axes(child, m, |axes, plot| {
        for axis in axes.iter().filter(|axis| axis.is_drawn()) {
            let mode = if axis.horizontal { modes.0 } else { modes.1 };
            if mode != VegaResolutionMode::Shared {
                continue;
            }
            // The header is as long as the view and has no room across.
            let flat = if axis.horizontal {
                PlotRect {
                    bottom: plot.top,
                    ..plot
                }
            } else {
                PlotRect {
                    right: plot.left,
                    ..plot
                }
            };
            let items = vega_axes::axis_body(axis, flat, m).items;
            let mut bounds = Bounds::EMPTY;
            bounds.add_prims(&items, Strokes::of(&ChartKind::Scatter), (0.0, 0.0), m);
            let drawn = Drawn { items, bounds }.moved((-plot.left, -plot.top));
            let side = match (axis.horizontal, axis.opposite) {
                (true, false) => &mut shared.bottom,
                (true, true) => &mut shared.top,
                (false, false) => &mut shared.left,
                (false, true) => &mut shared.right,
            };
            match side {
                Some(side) => side.add(drawn),
                None => *side = Some(drawn),
            }
        }
    });
    shared
}
