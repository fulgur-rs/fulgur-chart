//! The Chart.js legend box (`Legend.fit` / `_fitRows` / `_fitCols` / `_draw`), checked
//! against Chart.js 4.6.2. fulgur keeps an 8px margin around the canvas that Chart.js
//! does not have, so positions are compared relative to the legend's own band.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Anchor, Prim};
use fulgur_chart::text::TextMeasurer;

/// One legend box rectangle, in canvas coordinates.
#[derive(Debug)]
struct LegendBox {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

struct Flat {
    boxes: Vec<LegendBox>,
    outlines: Vec<f64>,
    texts: Vec<(String, f64, f64, Anchor)>,
    clips: usize,
}

fn flatten(items: &[Prim], dx: f64, dy: f64, out: &mut Flat) {
    for item in items {
        match item {
            Prim::Group {
                translate_x,
                translate_y,
                clip,
                children,
            } => {
                if clip.is_some() {
                    out.clips += 1;
                }
                flatten(children, dx + translate_x, dy + translate_y, out);
            }
            Prim::Rect { x, y, w, h, .. } if *h == 12.0 && (*w == 40.0 || *w == 12.0) => {
                out.boxes.push(LegendBox {
                    x: x + dx,
                    y: y + dy,
                    w: *w,
                    h: *h,
                });
            }
            Prim::Path {
                d,
                fill: None,
                stroke: Some(_),
                stroke_width,
            } if is_box_outline(d) => out.outlines.push(*stroke_width),
            Prim::Text {
                x,
                y,
                content,
                anchor,
                ..
            } => out.texts.push((content.clone(), x + dx, y + dy, *anchor)),
            _ => {}
        }
    }
}

/// `M x y L x+40 y L x+40 y+12 L x y+12 Z`: the outline of a 40x12 legend box.
fn is_box_outline(d: &str) -> bool {
    let numbers: Vec<f64> = d
        .split_whitespace()
        .filter_map(|token| token.parse().ok())
        .collect();
    numbers.len() == 8
        && close(numbers[2] - numbers[0], 40.0)
        && close(numbers[5] - numbers[3], 12.0)
}

fn scene(json: &str) -> (f64, f64, Flat) {
    let spec = chartjs::parse(json, true).unwrap();
    let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    scene_of(&scene)
}

fn scene_of(scene: &fulgur_chart::scene::Scene) -> (f64, f64, Flat) {
    let mut flat = Flat {
        boxes: Vec::new(),
        outlines: Vec::new(),
        texts: Vec::new(),
        clips: 0,
    };
    flatten(&scene.items, 0.0, 0.0, &mut flat);
    (scene.width, scene.height, flat)
}

fn bar(datasets: usize, options: &str) -> String {
    let datasets: Vec<String> = (0..datasets)
        .map(|i| format!(r#"{{"label":"Series number {i}","data":[1,2]}}"#))
        .collect();
    format!(
        r#"{{"type":"bar","data":{{"labels":["a","b"],"datasets":[{}]}},"options":{options}}}"#,
        datasets.join(",")
    )
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn boxes_are_forty_wide_and_as_tall_as_the_font() {
    let (_, _, flat) = scene(
        r#"{"type":"line","data":{"labels":["a"],"datasets":[{"label":"A","data":[1]},{"label":"B","data":[2]}]}}"#,
    );
    assert_eq!(flat.boxes.len(), 2);
    assert!(flat.boxes.iter().all(|b| b.w == 40.0 && b.h == 12.0));
    // Line datasets outline their box with the 3px line width.
    assert_eq!(flat.outlines, vec![3.0, 3.0]);
    // Each label starts half a font size past its box.
    let label = flat.texts.iter().find(|t| t.0 == "A").unwrap();
    assert!(close(label.1, flat.boxes[0].x + 46.0));
}

#[test]
fn bar_boxes_have_no_outline_and_pie_boxes_a_white_one() {
    let (_, _, flat) = scene(&bar(2, "{}"));
    assert!(flat.outlines.is_empty());
    let (_, _, flat) =
        scene(r#"{"type":"pie","data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]}}"#);
    assert_eq!(flat.outlines, vec![2.0, 2.0]);
}

#[test]
fn rows_wrap_and_rows_after_the_first_are_centered_on_their_own_width() {
    let (_, _, flat) = scene(&bar(14, r#"{"plugins":{"legend":{"position":"bottom"}}}"#));
    assert_eq!(flat.boxes.len(), 14);
    let rows: Vec<f64> = {
        let mut ys: Vec<f64> = flat.boxes.iter().map(|b| b.y).collect();
        ys.dedup();
        ys
    };
    // 14 entries of ~146px in an 800px canvas: 5 per row, rows 22px apart (12 + padding 10).
    assert_eq!(rows.len(), 3);
    assert!(close(rows[1] - rows[0], 22.0));
    assert!(close(rows[2] - rows[1], 22.0));
    // The last row (4 entries) is narrower, so it starts further right.
    let first_row_start = flat.boxes[0].x;
    let last_row_start = flat.boxes[10].x;
    assert!(last_row_start > first_row_start + 50.0);
}

#[test]
fn max_height_cuts_the_legend_and_clips_it() {
    let (_, _, full) = scene(&bar(14, r#"{"plugins":{"legend":{"position":"top"}}}"#));
    let (_, _, cut) = scene(&bar(
        14,
        r#"{"plugins":{"legend":{"position":"top","maxHeight":20}}}"#,
    ));
    assert_eq!(full.clips, 0);
    assert_eq!(cut.clips, 1);
    // The plot moves up: the first bar is no longer below a three-row legend.
    let lowest_text = |flat: &Flat| {
        flat.texts
            .iter()
            .filter(|t| t.0 == "a")
            .map(|t| t.2)
            .fold(f64::MIN, f64::max)
    };
    assert!(close(lowest_text(&cut), lowest_text(&full)));
}

#[test]
fn a_right_legend_shares_half_the_width_with_the_y_scale() {
    // Chart.js: vBoxMaxWidth = availableWidth / 2 / visible vertical boxes (y + legend).
    let (width, _, flat) = scene(&bar(30, r#"{"plugins":{"legend":{"position":"right"}}}"#));
    let left = flat.boxes.iter().map(|b| b.x).fold(f64::MAX, f64::min);
    // Legend box = 800 / 2 / 2 = 200 wide, its entries 10px in.
    assert!(close(left, width - 200.0 + 10.0), "left={left}");
    // Two columns.
    let mut xs: Vec<f64> = flat.boxes.iter().map(|b| b.x).collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    assert_eq!(xs.len(), 2);
}

#[test]
fn a_full_size_left_legend_centers_on_the_whole_canvas_under_a_title() {
    let (_, height, flat) = scene(&bar(
        2,
        r#"{"plugins":{"title":{"display":true,"text":"T"},"legend":{"position":"left"}}}"#,
    ));
    // Chart.js: (0 + 10 + 400 - 44) / 2 = 183 for an 800x400 canvas.
    assert_eq!(height, 400.0);
    assert!(close(flat.boxes[0].y, 183.0), "y={}", flat.boxes[0].y);

    let (_, _, flat) = scene(&bar(
        2,
        r#"{"plugins":{"title":{"display":true,"text":"T"},"legend":{"position":"left","fullSize":false}}}"#,
    ));
    // fullSize false: centered on the chart area instead, which starts below the title.
    assert!(flat.boxes[0].y > 183.0);
}

#[test]
fn rtl_runs_entries_right_to_left_with_the_box_on_the_right() {
    let (width, _, flat) = scene(&bar(
        3,
        r#"{"plugins":{"legend":{"rtl":true,"align":"start"}}}"#,
    ));
    // align start under rtl starts at the right edge: box at right - padding - 40.
    assert!(close(flat.boxes[0].x, width - 10.0 - 40.0));
    assert!(flat.boxes[1].x < flat.boxes[0].x);
    let label = flat
        .texts
        .iter()
        .find(|t| t.0 == "Series number 0")
        .unwrap();
    assert_eq!(label.3, Anchor::End);
    assert!(close(label.1, flat.boxes[0].x - 6.0));
}

#[test]
fn text_align_right_ends_labels_at_the_legend_edge() {
    let (width, _, flat) = scene(&bar(
        3,
        r#"{"plugins":{"legend":{"position":"right","labels":{"textAlign":"right"}}}}"#,
    ));
    let labels: Vec<_> = flat
        .texts
        .iter()
        .filter(|t| t.0.starts_with("Series number"))
        .collect();
    assert_eq!(labels.len(), 3);
    for label in labels {
        assert_eq!(label.3, Anchor::End);
        assert!(close(label.1, width), "x={}", label.1);
    }
}

#[test]
fn a_legend_title_adds_its_height_above_the_entries() {
    let (_, height, flat) = scene(&bar(
        3,
        r#"{"plugins":{"legend":{"position":"bottom","title":{"display":true,"text":"Legend T"}}}}"#,
    ));
    // Chart.js: legend 46.4 tall (title 12 * 1.2 + entries 12 + 2 * 10), entries 24.4 in.
    let legend_top = height - 46.4;
    assert!(
        close(flat.boxes[0].y - legend_top, 24.4),
        "y={}",
        flat.boxes[0].y
    );
}

#[test]
fn a_full_size_legend_fits_against_the_whole_canvas_under_a_title() {
    // Chart.js fits a full-size legend against the canvas, so a title next to it changes
    // neither the columns nor where the entries go.
    let plain = scene(&bar(17, r#"{"plugins":{"legend":{"position":"right"}}}"#)).2;
    let titled = scene(&bar(
        17,
        r#"{"plugins":{"title":{"display":true,"text":"T"},"legend":{"position":"right"}}}"#,
    ))
    .2;
    let positions = |flat: &Flat| -> Vec<(f64, f64)> {
        flat.boxes
            .iter()
            .map(|b| ((b.x * 100.0).round(), (b.y * 100.0).round()))
            .collect()
    };
    assert_eq!(positions(&titled), positions(&plain));
    let mut xs: Vec<f64> = plain.boxes.iter().map(|b| b.x).collect();
    xs.dedup();
    assert_eq!(xs.len(), 1, "17 entries fit one 400px column");
}

#[test]
fn a_thick_outline_past_the_band_is_clipped() {
    let (_, _, flat) = scene(
        r#"{"type":"line","data":{"labels":["a"],"datasets":[{"label":"A","data":[1],"borderWidth":60}]}}"#,
    );
    assert_eq!(flat.outlines, vec![60.0]);
    assert_eq!(flat.clips, 1, "the outline reaches past the legend band");
}

#[test]
fn a_chart_area_legend_wraps_within_the_chart_area() {
    // fullSize false: the rows span the chart area, here narrowed by a huge y title.
    let (width, _, flat) = scene(&bar(
        15,
        r#"{"scales":{"y":{"title":{"display":true,"text":"Y","font":{"size":100}}}},"plugins":{"legend":{"fullSize":false}}}"#,
    ));
    assert_eq!(flat.boxes.len(), 15);
    let left = flat.boxes.iter().map(|b| b.x).fold(f64::MAX, f64::min);
    let right = flat
        .boxes
        .iter()
        .map(|b| b.x + b.w)
        .fold(f64::MIN, f64::max);
    assert!(left > 100.0, "rows start in the chart area, left={left}");
    assert!(right < width, "right={right}");
}

/// Legend boxes that some clip rectangle around them cuts, in canvas coordinates.
fn clipped_boxes(items: &[Prim], dx: f64, dy: f64, clips: &[(f64, f64, f64, f64)]) -> usize {
    let mut cut = 0;
    for item in items {
        match item {
            Prim::Group {
                translate_x,
                translate_y,
                clip,
                children,
            } => {
                let (x, y) = (dx + translate_x, dy + translate_y);
                let mut inner = clips.to_vec();
                if let Some(c) = clip {
                    inner.push((x + c.x, y + c.y, x + c.x + c.w, y + c.y + c.h));
                }
                cut += clipped_boxes(children, x, y, &inner);
            }
            Prim::Rect { x, y, w, h, .. } if *h == 12.0 && *w == 40.0 => {
                let (left, top) = (x + dx, y + dy);
                if clips.iter().any(|&(l, t, r, b)| {
                    left < l - 0.01 || top < t - 0.01 || left + w > r + 0.01 || top + h > b + 0.01
                }) {
                    cut += 1;
                }
            }
            _ => {}
        }
    }
    cut
}

#[test]
fn a_full_size_side_legend_is_not_clipped_by_the_title_band() {
    // Chart.js places a fullSize left legend across the whole canvas, above the title's
    // chart viewport, and clips it only at the canvas.
    let spec = chartjs::parse(
        &bar(
            2,
            r#"{"plugins":{"title":{"display":true,"text":"Title"},"legend":{"position":"left","align":"start"}}}"#,
        ),
        true,
    )
    .unwrap();
    let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    let (_, _, flat) = scene_of(&scene);
    assert_eq!(flat.boxes.len(), 2);
    assert!(flat.boxes[0].y < 34.0, "first box sits in the title band");
    assert_eq!(clipped_boxes(&scene.items, 0.0, 0.0, &[]), 0);
}

#[test]
fn point_style_width_stretches_the_marker() {
    let marker = |style: &str| {
        let spec = chartjs::parse(
            &bar(
                1,
                &format!(
                    r#"{{"plugins":{{"legend":{{"labels":{{"usePointStyle":true,"pointStyle":"{style}","pointStyleWidth":60}}}}}}}}"#
                ),
            ),
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
        build_scene(&spec, &m).items
    };
    // Chart.js `drawPointLegend(…, w)`: a rect is `w` wide, a circle an ellipse of `w / 2`
    // across and the point radius (boxHeight·√2/2) down.
    let rect = marker("rect");
    let has_wide_rect = |items: &[Prim]| {
        fn walk(items: &[Prim]) -> bool {
            items.iter().any(|item| match item {
                Prim::Group { children, .. } => walk(children),
                Prim::Path { d, .. } => {
                    let n: Vec<f64> = d
                        .split_whitespace()
                        .filter_map(|token| token.parse().ok())
                        .collect();
                    n.len() == 8 && close(n[2] - n[0], 60.0) && close(n[5] - n[3], 12.0)
                }
                _ => false,
            })
        }
        walk(items)
    };
    assert!(has_wide_rect(&rect), "a 60x12 rect marker");
    let circle = marker("circle");
    let has_ellipse = |items: &[Prim]| {
        fn walk(items: &[Prim]) -> bool {
            items.iter().any(|item| match item {
                Prim::Group { children, .. } => walk(children),
                Prim::Path { d, .. } => d.contains(" A 30 8.49 "),
                _ => false,
            })
        }
        walk(items)
    };
    assert!(has_ellipse(&circle), "an ellipse marker 60 wide");
}

#[test]
fn a_dashed_line_dataset_outlines_its_box_with_its_dash_caps_and_joins() {
    // Chart.js 4.6.2 legend items of a line dataset carry the line element's
    // `lineDash` / `lineDashOffset` / `lineCap` / `lineJoin` ([5,5], 2, "square", "round"
    // here); `drawLegendBox` strokes the box with them.
    let spec = chartjs::parse(
        r##"{"type":"line","data":{"labels":["a","b"],"datasets":[
            {"label":"A","data":[1,2],"borderColor":"#f00","borderDash":[5,5],"borderDashOffset":2,"borderJoinStyle":"round","borderCapStyle":"square"},
            {"label":"B","data":[2,1]}]}}"##,
        true,
    )
    .unwrap();
    let stroke = spec.series[0].legend_stroke.as_ref().unwrap();
    assert_eq!(stroke.dash, [5.0, 5.0]);
    assert_eq!(stroke.dash_offset, 2.0);
    assert_eq!(stroke.cap, fulgur_chart::ir::LineCap::Square);
    assert_eq!(stroke.join, fulgur_chart::ir::LineJoin::Round);
    let solid = spec.series[1].legend_stroke.as_ref().unwrap();
    assert!(solid.dash.is_empty());

    let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    fn find(items: &[Prim], found: &mut Vec<(Vec<f64>, bool)>, styled: bool) {
        for item in items {
            match item {
                Prim::Group { children, .. } => find(children, found, styled),
                Prim::StrokeStyle {
                    children,
                    cap,
                    join,
                } => find(
                    children,
                    found,
                    *cap == fulgur_chart::ir::LineCap::Square
                        && *join == fulgur_chart::ir::LineJoin::Round,
                ),
                Prim::StyledPath { d, dash, .. } if is_box_outline(d) => {
                    found.push((dash.clone(), styled));
                }
                Prim::Path {
                    d, stroke: Some(_), ..
                } if is_box_outline(d) => {
                    found.push((Vec::new(), styled));
                }
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    find(&scene.items, &mut found, false);
    assert_eq!(found, [(vec![5.0, 5.0], true), (Vec::new(), false)]);
}

#[test]
fn point_style_legends_draw_each_datasets_first_point() {
    // Chart.js 4.6.2 `drawPointLegend` draws `labels.pointStyle || getStyle(0).pointStyle`
    // with the first point's fill, outline and rotation, `boxHeight · √2 / 2` in radius.
    let spec = chartjs::parse(
        r##"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
            {"label":"Goal","data":[1,3,2],"pointStyle":"rectRot","pointBackgroundColor":"#fff","pointBorderColor":"orange","pointBorderWidth":2},
            {"label":"Dot","data":[2,1,3],"borderColor":"#00f","backgroundColor":"#f00"},
            {"label":"Star","data":[3,2,1],"pointStyle":"star","pointBorderColor":"#008000","pointBorderWidth":3}]},
          "options":{"plugins":{"legend":{"labels":{"usePointStyle":true}}}}}"##,
        true,
    )
    .unwrap();
    let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    fn find(items: &[Prim], found: &mut Vec<Prim>) {
        for item in items {
            match item {
                Prim::Group { children, .. } | Prim::StrokeStyle { children, .. } => {
                    find(children, found)
                }
                _ => found.push(item.clone()),
            }
        }
    }
    let mut prims = Vec::new();
    find(&scene.items, &mut prims);
    let rgb = |r, g, b| fulgur_chart::ir::Color { r, g, b, a: 1.0 };
    let radius = 12.0 * std::f64::consts::SQRT_2 / 2.0;
    let orange = rgb(255, 165, 0);
    // The hollow diamond of "Goal": white inside, a 2 px orange outline.
    assert!(prims.iter().any(|prim| matches!(
        prim,
        Prim::Path { fill: Some(fill), stroke: Some(stroke), stroke_width, .. }
            if *fill == rgb(255, 255, 255) && *stroke == orange && *stroke_width == 2.0
    )));
    // "Dot" keeps the default circle, now at Chart.js's radius with its 1 px outline.
    assert!(prims.iter().any(|prim| matches!(
        prim,
        Prim::Circle { r, stroke, stroke_width, .. }
            if (*r - radius).abs() < 1e-9 && *stroke == rgb(0, 0, 255) && *stroke_width == 1.0
    )));
    // The star is four strokes in one path, 3 px wide.
    assert!(prims.iter().any(|prim| matches!(
        prim,
        Prim::Path { d, fill: None, stroke: Some(stroke), stroke_width, .. }
            if d.matches('M').count() == 4 && *stroke == rgb(0, 128, 0) && *stroke_width == 3.0
    )));
}

/// The distinct rounded values of `values`, sorted.
fn distinct(values: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut out: Vec<f64> = values.map(|v| (v * 100.0).round() / 100.0).collect();
    out.sort_by(f64::total_cmp);
    out.dedup();
    out
}

#[test]
fn a_chart_area_legend_takes_the_rows_it_needs_across_the_chart_area() {
    // Chart.js refits a fullSize:false legend against the chart area: across the
    // 640px left beside the huge y title, 15 entries take 4 rows (98px), where the
    // whole 800px canvas would take 3.
    let json = bar(
        15,
        r#"{"scales":{"y":{"title":{"display":true,"text":"Y","font":{"size":100}}}},"plugins":{"legend":{"fullSize":false}}}"#,
    );
    let json = json.replacen('{', r#"{"width":800,"height":400,"#, 1);
    let (_, _, flat) = scene(&json);
    let rows = distinct(flat.boxes.iter().map(|b| b.y));
    assert_eq!(rows.len(), 4, "{rows:?}");
    // The chart area starts below the four rows: Chart.js's chartArea.top is 98.
    let top_tick = flat
        .texts
        .iter()
        .find(|t| t.0 == "2.0")
        .expect("the 2.0 tick label");
    assert!(
        top_tick.2 > rows[3] + 12.0,
        "tick at {}, last row at {}",
        top_tick.2,
        rows[3]
    );
}

#[test]
fn a_chart_area_side_legend_widens_to_the_columns_the_chart_area_needs() {
    // Fitted against the canvas below the title, 30 entries take two columns; refitted
    // against the chart area above the x title they need three, so the box takes the
    // whole vBoxMaxWidth (200px here) and the chart area starts at x = 229 in Chart.js.
    let datasets: Vec<String> = (0..30)
        .map(|i| format!(r#"{{"label":"DS {i}","data":[{i},{}]}}"#, i + 1))
        .collect();
    let json = format!(
        r#"{{"width":800,"height":400,"type":"line","data":{{"labels":["a","b"],"datasets":[{}]}},"options":{{"plugins":{{"legend":{{"position":"left","fullSize":false}},"title":{{"display":true,"text":"Title","font":{{"size":30}}}}}},"scales":{{"x":{{"title":{{"display":true,"text":"X","font":{{"size":30}}}}}}}}}}}}"#,
        datasets.join(",")
    );
    let (_, _, flat) = scene(&json);
    let columns = distinct(flat.boxes.iter().map(|b| b.x));
    assert_eq!(columns.len(), 3, "{columns:?}");
    // The y tick labels end 11px (tick length 8 + padding 3) left of the chart area.
    let zero = flat
        .texts
        .iter()
        .find(|t| t.0 == "0" && t.3 == Anchor::End)
        .expect("the 0 tick label");
    assert!(zero.1 > 210.0, "tick label end at {}", zero.1);
}

#[test]
fn a_dashed_radar_dataset_outlines_its_box_with_its_dash_caps_and_joins() {
    // A radar dataset is a line element too, so its legend item carries the line's
    // `lineDash` / `lineDashOffset` / `lineCap` / `lineJoin`.
    let spec = chartjs::parse(
        r##"{"type":"radar","data":{"labels":["a","b","c"],"datasets":[
            {"label":"A","data":[1,2,3],"borderWidth":3,"borderDash":[6,4],"borderDashOffset":1,"borderCapStyle":"round","borderJoinStyle":"bevel"},
            {"label":"B","data":[3,2,1],"borderWidth":2}]}}"##,
        true,
    )
    .unwrap();
    let stroke = spec.series[0].legend_stroke.as_ref().unwrap();
    assert_eq!(stroke.width, 3.0);
    assert_eq!(stroke.dash, [6.0, 4.0]);
    assert_eq!(stroke.dash_offset, 1.0);
    assert_eq!(stroke.cap, fulgur_chart::ir::LineCap::Round);
    assert_eq!(stroke.join, fulgur_chart::ir::LineJoin::Bevel);
    let solid = spec.series[1].legend_stroke.as_ref().unwrap();
    assert_eq!(solid.width, 2.0);
    assert!(solid.dash.is_empty());

    // `elements.line` defaults reach a radar dataset's legend box too.
    let spec = chartjs::parse(
        r#"{"type":"radar","data":{"labels":["a","b","c"],"datasets":[{"label":"A","data":[1,2,3],"borderWidth":2}]},"options":{"elements":{"line":{"borderDash":[3,3]}}}}"#,
        true,
    )
    .unwrap();
    assert_eq!(
        spec.series[0].legend_stroke.as_ref().unwrap().dash,
        [3.0, 3.0]
    );
    // A point-style legend takes datum 0's point options, which have no dash.
    let spec = chartjs::parse(
        r#"{"type":"radar","data":{"labels":["a","b","c"],"datasets":[{"label":"A","data":[1,2,3],"borderWidth":2,"borderDash":[6,4]}]},"options":{"plugins":{"legend":{"labels":{"usePointStyle":true}}}}}"#,
        true,
    )
    .unwrap();
    assert!(
        spec.series[0]
            .legend_stroke
            .as_ref()
            .is_none_or(|s| s.dash.is_empty())
    );
}

#[test]
fn point_style_width_stretches_the_dataset_point_style_sideways() {
    // Chart.js `drawPointLegend(…, w = pointStyleWidth)`: the shape keeps its height
    // (radius boxHeight·√2/2) and spans `w` across, filled and outlined like the dataset's
    // first point. A circle becomes an ellipse, an upright rect a w-wide rectangle.
    let spec = chartjs::parse(
        r##"{"type":"line","data":{"labels":["a"],"datasets":[
            {"label":"A","data":[1],"pointStyle":"circle","pointBorderWidth":2,"pointBorderColor":"#000000"},
            {"label":"B","data":[1],"pointStyle":"rect","pointBorderWidth":2,"pointBorderColor":"#000000"}]},
            "options":{"plugins":{"legend":{"labels":{"usePointStyle":true,"pointStyleWidth":40}}}}}"##,
        true,
    )
    .unwrap();
    let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    fn paths(items: &[Prim], out: &mut Vec<(String, f64)>) {
        for item in items {
            match item {
                Prim::Group { children, .. } | Prim::StrokeStyle { children, .. } => {
                    paths(children, out)
                }
                Prim::Path {
                    d,
                    fill: Some(_),
                    stroke: Some(_),
                    stroke_width,
                } => out.push((d.clone(), *stroke_width)),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    paths(&scene.items, &mut found);
    let numbers = |d: &str| -> Vec<f64> {
        d.split_whitespace()
            .filter_map(|token| token.parse().ok())
            .collect()
    };
    // Radius 12·√2/2 ≈ 8.485 (boxHeight is the 12px font size).
    let r = 12.0 * std::f64::consts::SQRT_2 / 2.0;
    let ellipse = found
        .iter()
        .find(|(d, _)| d.contains(" A "))
        .expect("an elliptical legend marker");
    let n = numbers(&ellipse.0);
    // M x0 y A rx ry 0 1 0 x1 y …
    assert!(close(n[2], 20.0), "rx {}", n[2]);
    assert!((n[3] - r).abs() < 0.01, "ry {}", n[3]);
    assert!(close(n[7] - n[0], 40.0));
    assert_eq!(ellipse.1, 2.0);
    // The rect: 40 wide, 2·r·√½ = 12 tall.
    let rect = found
        .iter()
        .map(|(d, _)| numbers(d))
        .find(|n| n.len() == 8 && close(n[2] - n[0], 40.0) && close(n[5] - n[3], 12.0))
        .is_some();
    assert!(rect, "{found:?}");

    // rectRounded: Chart.js puts the arc centres `cos 45° · (w/2 − cornerRadius)` out
    // sideways (cornerRadius = 0.516·r), so the shape spans twice that plus the radius.
    let spec = chartjs::parse(
        r##"{"type":"line","data":{"labels":["a"],"datasets":[
            {"label":"A","data":[1],"pointStyle":"rectRounded","pointBorderWidth":0},
            {"label":"B","data":[1],"pointStyle":"line","pointRotation":30,"pointBorderWidth":1}]},
            "options":{"plugins":{"legend":{"labels":{"usePointStyle":true,"pointStyleWidth":40}}}}}"##,
        true,
    )
    .unwrap();
    let scene = build_scene(&spec, &m);
    fn all_paths(items: &[Prim], out: &mut Vec<String>) {
        for item in items {
            match item {
                Prim::Group { children, .. } | Prim::StrokeStyle { children, .. } => {
                    all_paths(children, out)
                }
                Prim::Path { d, .. } => out.push(d.clone()),
                _ => {}
            }
        }
    }
    let mut ds = Vec::new();
    all_paths(&scene.items, &mut ds);
    let rounded = ds
        .iter()
        .find(|d| d.matches(" A ").count() == 4)
        .expect("a rounded rect marker");
    let n = numbers(rounded);
    assert!(!n.is_empty());
    let x_values: Vec<f64> = rounded
        .split(['M', 'L', 'A', 'Z'])
        .flat_map(|chunk| {
            let v: Vec<f64> = chunk
                .split_whitespace()
                .filter_map(|t| t.parse().ok())
                .collect();
            match v.len() {
                2 => vec![v[0]],
                7 => vec![v[5]],
                _ => vec![],
            }
        })
        .collect();
    let span = x_values.iter().copied().fold(f64::MIN, f64::max)
        - x_values.iter().copied().fold(f64::MAX, f64::min);
    let corner = 0.516 * r;
    let expected = 2.0 * (std::f64::consts::FRAC_1_SQRT_2 * (20.0 - corner) + corner);
    assert!(
        (span - expected).abs() < 0.02,
        "rectRounded span {span}, expected {expected} in {rounded}"
    );
    // A rotated line spans `w` across and keeps `±sin·r` down.
    let line = ds
        .iter()
        .map(|d| numbers(d))
        .find(|n| n.len() == 4 && close(n[2] - n[0], 40.0))
        .expect("a 40-wide line marker");
    assert!((line[3] - line[1] - 2.0 * 0.5 * r).abs() < 0.01, "{line:?}");
}

#[test]
fn a_scale_with_every_part_off_still_shares_the_side_box_width() {
    // Chart.js counts every scale whose `display` is not false among the left and right
    // boxes (`visibleVerticalBoxCount`), even one with its ticks, grid and border each off:
    // the legend then gets 800 / 2 / 2 = 200px and the chart area starts at x = 208.
    let datasets: Vec<String> = (0..3)
        .map(|i| {
            format!(
                r#"{{"label":"A rather long dataset label number {i} here","data":[{i},{}]}}"#,
                i + 1
            )
        })
        .collect();
    let json = format!(
        r#"{{"width":800,"height":400,"type":"line","data":{{"labels":["a","b"],"datasets":[{}]}},"options":{{"responsive":false,"plugins":{{"legend":{{"position":"left"}}}},"scales":{{"y":{{"ticks":{{"display":false}},"grid":{{"display":false}},"border":{{"display":false}}}}}}}}}}"#,
        datasets.join(",")
    );
    let (_, _, flat) = scene(&json);
    let first = flat
        .texts
        .iter()
        .find(|t| t.0 == "a")
        .expect("the first category label");
    assert!(
        (first.1 - 208.0).abs() < 0.5,
        "chart area starts at {}",
        first.1
    );
    // `display: false` takes the scale out of the count: the legend may take 400px and
    // is as wide as its labels (Chart.js: chartArea.left 301.7).
    let hidden = json.replace(
        r#""y":{"ticks":{"display":false},"grid":{"display":false},"border":{"display":false}}"#,
        r#""y":{"display":false}"#,
    );
    assert_ne!(hidden, json);
    let (_, _, flat) = scene(&hidden);
    let first = flat.texts.iter().find(|t| t.0 == "a").unwrap();
    assert!(
        (first.1 - 301.7).abs() < 2.0,
        "chart area starts at {}",
        first.1
    );
}
