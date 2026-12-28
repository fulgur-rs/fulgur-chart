//! Scene layout for the Vega-Lite `boxplot` composite mark.

use crate::ir::{
    AxisSpec, ChartKind, ChartSpec, Color, VegaBoxPlotData, VegaBoxPlotGroup, VegaBoxPlotOrient,
    VegaBoxPlotPartStyle,
};
use crate::scale::{LinearScale, NiceTicks, nice_ticks};
use crate::scene::{Anchor, ClipRect, Prim, Scene};
use crate::text::TextMeasurer;

#[derive(Clone, Debug)]
pub(crate) struct VegaBoxPlotFrame {
    pub plot_left: f64,
    pub plot_right: f64,
    pub plot_top: f64,
    pub plot_bottom: f64,
    pub value_ticks: NiceTicks,
    pub value_min: f64,
    pub value_max: f64,
    /// The padding of the category band scale.
    pub category_padding: crate::ir::BandPadding,
}

impl VegaBoxPlotFrame {
    /// The `(center, step)` of category `index` along the category axis.
    fn category_position(&self, data: &VegaBoxPlotData, index: usize) -> (f64, f64) {
        let (start, end) = match data.orient {
            VegaBoxPlotOrient::Vertical => (self.plot_left, self.plot_right),
            VegaBoxPlotOrient::Horizontal => (self.plot_top, self.plot_bottom),
        };
        self.category_padding
            .position(index, data.categories.len(), start, end)
    }
}

fn data(spec: &ChartSpec) -> &VegaBoxPlotData {
    let ChartKind::VegaBoxPlot(data) = &spec.kind else {
        unreachable!("Vega-Lite boxplot layout only accepts ChartKind::VegaBoxPlot")
    };
    data
}

fn value_axis<'a>(spec: &'a ChartSpec, data: &VegaBoxPlotData) -> &'a AxisSpec {
    match data.orient {
        VegaBoxPlotOrient::Vertical => &spec.y_axis,
        VegaBoxPlotOrient::Horizontal => &spec.x_axis,
    }
}

fn data_domain(data: &VegaBoxPlotData) -> (f64, f64) {
    data.groups
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), group| {
            (
                low.min(group.summary.data_min),
                high.max(group.summary.data_max),
            )
        })
}

pub(crate) fn compute_frame(spec: &ChartSpec, m: &TextMeasurer<'_>) -> VegaBoxPlotFrame {
    let data = data(spec);
    let (data_min, data_max) = data_domain(data);
    let axis = value_axis(spec, data);
    let domain_min = axis.min.unwrap_or(data_min);
    let domain_max = axis.max.unwrap_or(data_max);
    let ticks = crate::layout::common::apply_hard_axis_bounds(
        nice_ticks(domain_min, domain_max, axis.ticks.count.unwrap_or(7)),
        axis,
    );
    let label_font = spec.theme.font_size;
    let max_value_label = ticks
        .ticks
        .iter()
        .map(|tick| m.width(&crate::num::fmt_num(*tick), label_font as f32) as f64)
        .fold(0.0_f64, f64::max);
    let max_category_label = data
        .categories
        .iter()
        .map(|label| m.width(label, label_font as f32) as f64)
        .fold(0.0_f64, f64::max);
    let has_title = spec.title.as_ref().is_some_and(|title| !title.is_empty());
    let has_legend = spec.legend != crate::ir::LegendPos::None;
    let top = 14.0
        + if has_title { 20.0 } else { 0.0 }
        + if has_legend { label_font + 10.0 } else { 0.0 };
    let (left, bottom) = match data.orient {
        VegaBoxPlotOrient::Vertical => (max_value_label + 18.0, label_font + 18.0),
        VegaBoxPlotOrient::Horizontal => (
            if data.has_category {
                max_category_label + 18.0
            } else {
                14.0
            },
            label_font + 18.0,
        ),
    };
    let right = 14.0;
    let plot_left = left.min((spec.width - 2.0).max(0.0));
    let plot_right = (spec.width - right).max(plot_left + 1.0);
    let plot_top = top.min((spec.height - 2.0).max(0.0));
    let plot_bottom = (spec.height - bottom).max(plot_top + 1.0);
    VegaBoxPlotFrame {
        plot_left,
        plot_right,
        plot_top,
        plot_bottom,
        value_min: ticks.min,
        value_max: ticks.max,
        value_ticks: ticks,
        category_padding: match data.orient {
            VegaBoxPlotOrient::Vertical => spec.x_axis.band_padding,
            VegaBoxPlotOrient::Horizontal => spec.y_axis.band_padding,
        },
    }
}

fn value_scale(frame: &VegaBoxPlotFrame, orient: VegaBoxPlotOrient) -> LinearScale {
    match orient {
        VegaBoxPlotOrient::Vertical => LinearScale::new(
            frame.value_min,
            frame.value_max,
            frame.plot_bottom,
            frame.plot_top,
        ),
        VegaBoxPlotOrient::Horizontal => LinearScale::new(
            frame.value_min,
            frame.value_max,
            frame.plot_left,
            frame.plot_right,
        ),
    }
}

/// Vega-Lite centers every group on its category, so color groups of one category overlap.
fn category_center(
    data: &VegaBoxPlotData,
    frame: &VegaBoxPlotFrame,
    category: Option<usize>,
) -> f64 {
    frame.category_position(data, category.unwrap_or(0)).0
}

fn category_band(data: &VegaBoxPlotData, frame: &VegaBoxPlotFrame) -> f64 {
    frame.category_position(data, 0).1
}

fn component_color(color: Color, group: &VegaBoxPlotGroup, part: &VegaBoxPlotPartStyle) -> Color {
    let opacity = group.opacity.unwrap_or(part.opacity);
    Color {
        a: (color.a as f64 * opacity).clamp(0.0, 1.0) as f32,
        ..color
    }
}

fn mapped_value(frame: &VegaBoxPlotFrame, data: &VegaBoxPlotData, value: f64) -> f64 {
    value_scale(frame, data.orient).map(value)
}

fn add_line(
    items: &mut Vec<Prim>,
    start: (f64, f64),
    end: (f64, f64),
    color: Color,
    width: f64,
    dash: &[f64],
) {
    items.push(Prim::Line {
        x1: start.0,
        y1: start.1,
        x2: end.0,
        y2: end.1,
        stroke: color,
        stroke_width: width,
        dash: dash.to_vec(),
    });
}

fn draw_axes(
    items: &mut Vec<Prim>,
    spec: &ChartSpec,
    data: &VegaBoxPlotData,
    frame: &VegaBoxPlotFrame,
) {
    let ink = spec.theme.text_color;
    let value_axis = value_axis(spec, data);
    let grid = value_axis.grid.color.unwrap_or(spec.theme.grid_color);
    let font = spec.theme.font_size;
    let scale = value_scale(frame, data.orient);
    for &tick in &frame.value_ticks.ticks {
        let label = crate::num::fmt_num(tick);
        match data.orient {
            VegaBoxPlotOrient::Vertical => {
                let y = scale.map(tick);
                if value_axis.grid.display {
                    add_line(
                        items,
                        (frame.plot_left, y),
                        (frame.plot_right, y),
                        grid,
                        1.0,
                        &[],
                    );
                }
                items.push(Prim::Text {
                    x: frame.plot_left - 6.0,
                    y: y + font * 0.35,
                    size: font,
                    anchor: Anchor::End,
                    fill: ink,
                    content: label,
                    rotate_deg: None,
                });
            }
            VegaBoxPlotOrient::Horizontal => {
                let x = scale.map(tick);
                if value_axis.grid.display {
                    add_line(
                        items,
                        (x, frame.plot_top),
                        (x, frame.plot_bottom),
                        grid,
                        1.0,
                        &[],
                    );
                }
                items.push(Prim::Text {
                    x,
                    y: frame.plot_bottom + font + 5.0,
                    size: font,
                    anchor: Anchor::Middle,
                    fill: ink,
                    content: label,
                    rotate_deg: None,
                });
            }
        }
    }
    match data.orient {
        VegaBoxPlotOrient::Vertical => {
            add_line(
                items,
                (frame.plot_left, frame.plot_bottom),
                (frame.plot_right, frame.plot_bottom),
                ink,
                1.0,
                &[],
            );
            for (index, label) in data.categories.iter().enumerate() {
                let (x, _) = frame.category_position(data, index);
                items.push(Prim::Text {
                    x,
                    y: frame.plot_bottom + font + 5.0,
                    size: font,
                    anchor: Anchor::Middle,
                    fill: ink,
                    content: label.clone(),
                    rotate_deg: None,
                });
            }
        }
        VegaBoxPlotOrient::Horizontal => {
            add_line(
                items,
                (frame.plot_left, frame.plot_top),
                (frame.plot_left, frame.plot_bottom),
                ink,
                1.0,
                &[],
            );
            for (index, label) in data.categories.iter().enumerate() {
                let (y, _) = frame.category_position(data, index);
                items.push(Prim::Text {
                    x: frame.plot_left - 6.0,
                    y: y + font * 0.35,
                    size: font,
                    anchor: Anchor::End,
                    fill: ink,
                    content: label.clone(),
                    rotate_deg: None,
                });
            }
        }
    }
    if let Some(title) = spec.title.as_ref().filter(|title| !title.is_empty()) {
        items.push(Prim::Text {
            x: spec.width / 2.0,
            y: 18.0,
            size: 14.0,
            anchor: Anchor::Middle,
            fill: ink,
            content: title.clone(),
            rotate_deg: None,
        });
    }
}

pub(crate) fn color_legend_groups(
    spec: &ChartSpec,
    data: &VegaBoxPlotData,
    shared_categories: Option<&[String]>,
) -> Vec<(String, Color)> {
    if let Some(categories) = shared_categories {
        // Index local groups once; a linear find per shared category was O(U×G) (FCHART-4).
        let mut local_colors = std::collections::HashMap::with_capacity(data.groups.len());
        for group in &data.groups {
            if let Some(label) = group.color_label.as_deref() {
                local_colors.entry(label).or_insert(group.color);
            }
        }
        return categories
            .iter()
            .enumerate()
            .map(|(index, label)| {
                let color = local_colors
                    .get(label.as_str())
                    .copied()
                    .or_else(|| {
                        let palette = &spec.theme.palette;
                        (!palette.is_empty()).then(|| palette[index % palette.len()])
                    })
                    .unwrap_or(
                        crate::palette::VEGALITE_PALETTE
                            [index % crate::palette::VEGALITE_PALETTE.len()],
                    );
                (label.clone(), color)
            })
            .collect();
    }

    let mut groups = Vec::<(&str, Color)>::new();
    let mut seen = std::collections::HashSet::new();
    for group in &data.groups {
        let Some(label) = group.color_label.as_deref() else {
            continue;
        };
        if seen.insert(label) {
            groups.push((label, group.color));
        }
    }
    groups
        .into_iter()
        .map(|(label, color)| (label.to_owned(), color))
        .collect()
}

fn draw_legend(
    items: &mut Vec<Prim>,
    spec: &ChartSpec,
    data: &VegaBoxPlotData,
    m: &TextMeasurer<'_>,
    shared_categories: Option<&[String]>,
) {
    let groups = color_legend_groups(spec, data, shared_categories);
    if groups.is_empty() || spec.legend == crate::ir::LegendPos::None {
        return;
    }
    let font = spec.theme.font_size;
    let y = if spec.title.is_some() { 34.0 } else { 14.0 };
    let mut x = 14.0;
    for (label, color) in groups {
        items.push(Prim::Rect {
            x,
            y,
            w: 9.0,
            h: 9.0,
            fill: color,
        });
        x += 13.0;
        let width = m.width(&label, font as f32) as f64;
        items.push(Prim::Text {
            x,
            y: y + font * 0.8,
            size: font,
            anchor: Anchor::Start,
            fill: spec.theme.text_color,
            content: label,
            rotate_deg: None,
        });
        x += width + 18.0;
    }
}

/// Thickness of the median and end ticks.
const TICK_THICKNESS: f64 = 1.0;
/// Share of the view an end tick spans when there is no category band.
const CONTINUOUS_TICK_FRACTION: f64 = 0.75;
const MIN_TICK_LENGTH: f64 = 0.25;

/// Draw every group in Vega-Lite's layer order, so one component of all groups lies below the next.
fn draw_groups(items: &mut Vec<Prim>, data: &VegaBoxPlotData, frame: &VegaBoxPlotFrame) {
    let style = &data.style;
    let parts: [(&VegaBoxPlotPartStyle, DrawPart); 7] = [
        (&style.outliers_part, draw_outliers),
        (&style.rule_part, |items, data, frame, group| {
            let low = group.summary.whisker_low;
            draw_whisker(items, data, frame, group, low, Some(group.summary.q1));
        }),
        (&style.rule_part, |items, data, frame, group| {
            let high = group.summary.whisker_high;
            draw_whisker(items, data, frame, group, Some(group.summary.q3), high);
        }),
        (&style.ticks_part, |items, data, frame, group| {
            draw_end_tick(items, data, frame, group, group.summary.whisker_low);
        }),
        (&style.ticks_part, |items, data, frame, group| {
            draw_end_tick(items, data, frame, group, group.summary.whisker_high);
        }),
        (&style.box_part, draw_box),
        (&style.median_part, draw_median),
    ];
    for (part, draw) in parts {
        if part.visible {
            for group in &data.groups {
                draw(items, data, frame, group);
            }
        }
    }
}

type DrawPart = fn(&mut Vec<Prim>, &VegaBoxPlotData, &VegaBoxPlotFrame, &VegaBoxPlotGroup);

/// Place a measurement on the group's center line.
fn center_point(
    data: &VegaBoxPlotData,
    frame: &VegaBoxPlotFrame,
    group: &VegaBoxPlotGroup,
    value: f64,
) -> (f64, f64) {
    let center = category_center(data, frame, group.category_index);
    let value = mapped_value(frame, data, value);
    match data.orient {
        VegaBoxPlotOrient::Vertical => (center, value),
        VegaBoxPlotOrient::Horizontal => (value, center),
    }
}

fn draw_whisker(
    items: &mut Vec<Prim>,
    data: &VegaBoxPlotData,
    frame: &VegaBoxPlotFrame,
    group: &VegaBoxPlotGroup,
    low: Option<f64>,
    high: Option<f64>,
) {
    let part = &data.style.rule_part;
    if let (Some(low), Some(high), Some(stroke)) = (low, high, part.stroke)
        && low < high
        && group.summary.whisker_low.is_some()
    {
        add_line(
            items,
            center_point(data, frame, group, low),
            center_point(data, frame, group, high),
            component_color(stroke, group, part),
            part.stroke_width,
            &part.stroke_dash,
        );
    }
}

fn draw_box(
    items: &mut Vec<Prim>,
    data: &VegaBoxPlotData,
    frame: &VegaBoxPlotFrame,
    group: &VegaBoxPlotGroup,
) {
    let part = &data.style.box_part;
    let width = group.size.or(part.size).unwrap_or(0.0);
    let (x1, y1) = center_point(data, frame, group, group.summary.q1);
    let (x2, y2) = center_point(data, frame, group, group.summary.q3);
    let (x, y, w, h) = match data.orient {
        VegaBoxPlotOrient::Vertical => (x1 - width / 2.0, y2, width, (y1 - y2).max(0.0)),
        VegaBoxPlotOrient::Horizontal => (x1, y1 - width / 2.0, (x2 - x1).max(0.0), width),
    };
    items.push(Prim::Rect {
        x,
        y,
        w,
        h,
        fill: component_color(part.fill.unwrap_or(group.color), group, part),
    });
    draw_outline(items, (x, y, w, h), group, part);
}

fn draw_outline(
    items: &mut Vec<Prim>,
    (x, y, w, h): (f64, f64, f64, f64),
    group: &VegaBoxPlotGroup,
    part: &VegaBoxPlotPartStyle,
) {
    let Some(stroke) = part.stroke.filter(|_| part.stroke_width > 0.0) else {
        return;
    };
    let num = crate::num::fmt_num;
    // One closed path, so a translucent outline does not blend over itself.
    items.push(Prim::StyledPath {
        d: format!(
            "M {} {} L {} {} L {} {} L {} {} Z",
            num(x),
            num(y),
            num(x + w),
            num(y),
            num(x + w),
            num(y + h),
            num(x),
            num(y + h),
        ),
        stroke: component_color(stroke, group, part),
        stroke_width: part.stroke_width,
        dash: part.stroke_dash.clone(),
        dash_offset: 0.0,
    });
}

/// Draw a tick across the group's center line.
fn draw_tick(
    items: &mut Vec<Prim>,
    data: &VegaBoxPlotData,
    (x, y): (f64, f64),
    length: f64,
    fill: Color,
    group: &VegaBoxPlotGroup,
    part: &VegaBoxPlotPartStyle,
) {
    let half = length / 2.0;
    let half_thickness = TICK_THICKNESS / 2.0;
    let (start, end, rect) = match data.orient {
        VegaBoxPlotOrient::Vertical => (
            (x - half, y),
            (x + half, y),
            (x - half, y - half_thickness, length, TICK_THICKNESS),
        ),
        VegaBoxPlotOrient::Horizontal => (
            (x, y - half),
            (x, y + half),
            (x - half_thickness, y - half, TICK_THICKNESS, length),
        ),
    };
    let fill = component_color(fill, group, part);
    add_line(items, start, end, fill, TICK_THICKNESS, &[]);
    draw_outline(items, rect, group, part);
}

fn draw_median(
    items: &mut Vec<Prim>,
    data: &VegaBoxPlotData,
    frame: &VegaBoxPlotFrame,
    group: &VegaBoxPlotGroup,
) {
    let part = &data.style.median_part;
    let fill = if group.summary.q1 >= group.summary.q3 {
        data.style.flat_median_fill
    } else {
        part.fill
    };
    let length = group.size.or(part.size).unwrap_or(0.0);
    let point = center_point(data, frame, group, group.summary.median);
    let fill = fill.unwrap_or(group.color);
    draw_tick(items, data, point, length, fill, group, part);
}

fn draw_end_tick(
    items: &mut Vec<Prim>,
    data: &VegaBoxPlotData,
    frame: &VegaBoxPlotFrame,
    group: &VegaBoxPlotGroup,
    endpoint: Option<f64>,
) {
    let part = &data.style.ticks_part;
    let (Some(endpoint), Some(fill)) = (endpoint, part.fill) else {
        return;
    };
    let length = part.size.unwrap_or_else(|| {
        let band = category_band(data, frame);
        if data.has_category {
            band.max(MIN_TICK_LENGTH)
        } else {
            band * CONTINUOUS_TICK_FRACTION
        }
    });
    let point = center_point(data, frame, group, endpoint);
    draw_tick(items, data, point, length, fill, group, part);
}

fn draw_outliers(
    items: &mut Vec<Prim>,
    data: &VegaBoxPlotData,
    frame: &VegaBoxPlotFrame,
    group: &VegaBoxPlotGroup,
) {
    let part = &data.style.outliers_part;
    let transparent = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 0.0,
    };
    let fill = component_color(part.fill.unwrap_or(transparent), group, part);
    let stroke = component_color(part.stroke.unwrap_or(group.color), group, part);
    let radius = part.size.unwrap_or(0.0).sqrt() / 2.0;
    let dashed = !part.stroke_dash.is_empty();
    for &outlier in &group.summary.outliers {
        let (cx, cy) = center_point(data, frame, group, outlier);
        items.push(Prim::Circle {
            cx,
            cy,
            r: radius,
            fill,
            stroke: if dashed { transparent } else { stroke },
            stroke_width: if dashed { 0.0 } else { part.stroke_width },
        });
        if dashed && part.stroke_width > 0.0 {
            items.push(Prim::StyledPath {
                d: circle_outline_path(cx, cy, radius),
                stroke,
                stroke_width: part.stroke_width,
                dash: part.stroke_dash.clone(),
                dash_offset: 0.0,
            });
        }
    }
}

fn circle_outline_path(cx: f64, cy: f64, radius: f64) -> String {
    let control = radius * 0.552_284_749_830_793_6;
    let num = crate::num::fmt_num;
    format!(
        "M {} {} C {} {} {} {} {} {} C {} {} {} {} {} {} C {} {} {} {} {} {} C {} {} {} {} {} {} Z",
        num(cx + radius),
        num(cy),
        num(cx + radius),
        num(cy + control),
        num(cx + control),
        num(cy + radius),
        num(cx),
        num(cy + radius),
        num(cx - control),
        num(cy + radius),
        num(cx - radius),
        num(cy + control),
        num(cx - radius),
        num(cy),
        num(cx - radius),
        num(cy - control),
        num(cx - control),
        num(cy - radius),
        num(cx),
        num(cy - radius),
        num(cx + control),
        num(cy - radius),
        num(cx + radius),
        num(cy - control),
        num(cx + radius),
        num(cy),
    )
}

fn ensure_finite_geometry(items: &[Prim]) -> Result<(), String> {
    for item in items {
        let finite = match item {
            Prim::Rect { x, y, w, h, .. } => [*x, *y, *w, *h].into_iter().all(f64::is_finite),
            Prim::Line {
                x1,
                y1,
                x2,
                y2,
                stroke_width,
                dash,
                ..
            } => [*x1, *y1, *x2, *y2, *stroke_width]
                .into_iter()
                .chain(dash.iter().copied())
                .all(f64::is_finite),
            Prim::Circle {
                cx,
                cy,
                r,
                stroke_width,
                ..
            } => [*cx, *cy, *r, *stroke_width]
                .into_iter()
                .all(f64::is_finite),
            Prim::Text {
                x,
                y,
                size,
                rotate_deg,
                ..
            } => [Some(*x), Some(*y), Some(*size), *rotate_deg]
                .into_iter()
                .flatten()
                .all(f64::is_finite),
            Prim::Group {
                translate_x,
                translate_y,
                clip,
                children,
            } => {
                [*translate_x, *translate_y].into_iter().all(f64::is_finite)
                    && clip.as_deref().is_none_or(|clip| {
                        [clip.x, clip.y, clip.w, clip.h]
                            .into_iter()
                            .all(f64::is_finite)
                    })
                    && ensure_finite_geometry(children).is_ok()
            }
            _ => true,
        };
        if !finite {
            return Err("Vega-Lite boxplot generated non-finite geometry".into());
        }
    }
    Ok(())
}

pub(crate) fn build_checked(
    spec: &ChartSpec,
    m: &TextMeasurer<'_>,
    limits: &crate::guard::InputLimits,
) -> Result<Scene, String> {
    build_checked_with_layer_parts(spec, m, limits, None).map(|(scene, _)| scene)
}

pub(crate) fn build_checked_with_layer_parts(
    spec: &ChartSpec,
    m: &TextMeasurer<'_>,
    limits: &crate::guard::InputLimits,
    shared_color_categories: Option<&[String]>,
) -> Result<(Scene, usize), String> {
    crate::guard::validate_vega_boxplot(spec, limits)?;
    let data = data(spec);
    let frame = compute_frame(spec, m);
    if ![
        frame.plot_left,
        frame.plot_right,
        frame.plot_top,
        frame.plot_bottom,
        frame.value_min,
        frame.value_max,
    ]
    .into_iter()
    .all(f64::is_finite)
    {
        return Err("Vega-Lite boxplot frame must be finite".into());
    }
    let mut items = Vec::new();
    draw_axes(&mut items, spec, data, &frame);
    draw_legend(&mut items, spec, data, m, shared_color_categories);
    let mut marks = Vec::new();
    draw_groups(&mut marks, data, &frame);
    let mark_count = if data.style.clip {
        items.push(Prim::Group {
            translate_x: 0.0,
            translate_y: 0.0,
            clip: Some(Box::new(ClipRect {
                x: frame.plot_left,
                y: frame.plot_top,
                w: frame.plot_right - frame.plot_left,
                h: frame.plot_bottom - frame.plot_top,
            })),
            children: marks,
        });
        1
    } else {
        let mark_count = marks.len();
        items.extend(marks);
        mark_count
    };
    ensure_finite_geometry(&items)?;
    Ok((
        Scene {
            width: spec.width,
            height: spec.height,
            items,
        },
        mark_count,
    ))
}
