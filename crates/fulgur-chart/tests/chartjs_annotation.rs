//! chartjs-plugin-annotation 3.1.0 annotations, checked against the
//! plugin running on Chart.js 4.6.2. fulgur keeps an 8px margin around the canvas that
//! Chart.js does not have, so positions are compared relative to the chart area, which
//! is the clip rectangle of the annotation layer. Label widths follow fulgur's own text
//! metrics, so label centers get a tolerance of a few pixels.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

#[derive(Clone, Copy, Debug)]
struct Area {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

impl Area {
    fn x(&self, fraction: f64) -> f64 {
        self.left + fraction * self.width
    }

    fn y(&self, fraction: f64) -> f64 {
        self.top + fraction * self.height
    }

    fn right(&self) -> f64 {
        self.left + self.width
    }
}

#[derive(Debug)]
struct Layer {
    /// Index of the layer in the scene's top-level items.
    index: usize,
    area: Area,
    children: Vec<Prim>,
}

fn render(json: &str) -> Scene {
    let spec = chartjs::parse(json, true).unwrap();
    let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    build_scene(&spec, &m)
}

/// The top-level groups clipped to the chart area that hold annotations (every group
/// with a clip rectangle and no translation).
fn layers(scene: &Scene) -> Vec<Layer> {
    fn walk(items: &[Prim], out: &mut Vec<Layer>) {
        for (index, item) in items.iter().enumerate() {
            if let Prim::Group {
                translate_x,
                translate_y,
                clip: Some(clip),
                children,
            } = item
                && *translate_x == 0.0
                && *translate_y == 0.0
                && children.iter().any(is_annotation_prim)
            {
                out.push(Layer {
                    index,
                    area: Area {
                        left: clip.x,
                        top: clip.y,
                        width: clip.w,
                        height: clip.h,
                    },
                    children: children.clone(),
                });
            } else if let Prim::Group { children, .. } = item {
                walk(children, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&scene.items, &mut out);
    out
}

fn is_annotation_prim(prim: &Prim) -> bool {
    matches!(
        prim,
        Prim::Line { .. } | Prim::StyledPath { .. } | Prim::Path { .. } | Prim::StyledText(_)
    )
}

fn numbers(d: &str) -> Vec<f64> {
    d.split(|c: char| c.is_whitespace() || c == ',')
        .filter_map(|token| token.parse().ok())
        .collect()
}

/// Bounding box of path data: (min x, min y, max x, max y). Arc flags count as numbers,
/// so this is only used on paths without arcs.
fn path_bounds(d: &str) -> (f64, f64, f64, f64) {
    let values = numbers(d);
    let xs = values.iter().step_by(2);
    let ys = values.iter().skip(1).step_by(2);
    (
        xs.clone().copied().fold(f64::INFINITY, f64::min),
        ys.clone().copied().fold(f64::INFINITY, f64::min),
        xs.copied().fold(f64::NEG_INFINITY, f64::max),
        ys.copied().fold(f64::NEG_INFINITY, f64::max),
    )
}

/// Bounding box of a rounded frame drawn by the annotation layer (`frame_path`): its
/// straight segments' end points.
fn frame_bounds(d: &str) -> (f64, f64, f64, f64) {
    let mut points = Vec::new();
    let tokens: Vec<&str> = d.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        match tokens[i] {
            "M" | "L" => {
                points.push((
                    tokens[i + 1].parse::<f64>().unwrap(),
                    tokens[i + 2].parse::<f64>().unwrap(),
                ));
                i += 3;
            }
            "A" => {
                points.push((
                    tokens[i + 6].parse::<f64>().unwrap(),
                    tokens[i + 7].parse::<f64>().unwrap(),
                ));
                i += 8;
            }
            _ => i += 1,
        }
    }
    (
        points.iter().map(|p| p.0).fold(f64::INFINITY, f64::min),
        points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min),
        points.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max),
        points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max),
    )
}

fn text<'a>(layer: &'a Layer, content: &str) -> &'a fulgur_chart::scene::StyledText {
    layer
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::StyledText(text) if text.content == content => Some(text.as_ref()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no label {content:?}"))
}

fn close(actual: f64, expected: f64, tolerance: f64) -> bool {
    (actual - expected).abs() <= tolerance
}

#[track_caller]
fn assert_close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        close(actual, expected, tolerance),
        "{actual} is not within {tolerance} of {expected}"
    );
}

const BAR: &str = r#"{"type":"bar","data":{"labels":["Jan","Feb","Mar","Apr"],"datasets":[{"label":"A","data":[3,7,4,6]}]},
"options":{"plugins":{"annotation":{"annotations":{
"l1":{"type":"line","yMin":8,"yMax":8,"borderColor":"red","borderWidth":2,"label":{"display":true,"content":"Target"}},
"b1":{"type":"box","xMin":"Feb","xMax":"Mar","yMin":2,"yMax":5,"backgroundColor":"rgba(0,0,255,0.2)"},
"b2":{"type":"box","xMin":0.5,"xMax":1.5},
"t1":{"type":"label","xValue":"Apr","yValue":9,"content":["Hello","World"]}
}}}}}"#;

#[test]
fn bar_chart_lines_boxes_and_labels_sit_on_their_scales() {
    let scene = render(BAR);
    let layers = layers(&scene);
    assert_eq!(layers.len(), 1, "every annotation draws after the datasets");
    let layer = &layers[0];
    let area = layer.area;
    // The y scale widens to the label's 9: Chart.js ticks 0..9. 8 sits 1/9 from the top.
    let line = layer
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Line { x1, y1, x2, y2, .. } => Some((*x1, *y1, *x2, *y2)),
            _ => None,
        })
        .expect("the line annotation");
    assert_close(line.0, area.left, 0.01);
    assert_close(line.2, area.right(), 0.01);
    assert_close(line.1, area.y(1.0 / 9.0), 0.01);
    assert_close(line.3, line.1, 0.01);
    // The line's label: centered on the line, 26.4px high (12px bold + 2 * 6 padding).
    let target = text(layer, "Target");
    assert_close(target.x, (area.left + area.right()) / 2.0, 0.01);
    assert_close(target.y, line.1, 0.01);
    let frames: Vec<(f64, f64, f64, f64)> = layer
        .children
        .iter()
        .filter_map(|prim| match prim {
            Prim::Path { d, .. } => Some(path_bounds(d)),
            _ => None,
        })
        .collect();
    // Box b1: Feb..Mar centers (0.375..0.625 of the width, Chart.js 313.59..508.16 of
    // 21.75..800), values 2..5.
    let b1 = frames
        .iter()
        .find(|(x0, ..)| close(*x0, area.x(0.375), 0.05))
        .expect("box b1");
    assert_close(b1.2, area.x(0.625), 0.05);
    assert_close(b1.1, area.y(4.0 / 9.0), 0.05);
    assert_close(b1.3, area.y(7.0 / 9.0), 0.05);
    // Box b2: x 0.5..1.5 (between the category centers, 0.25..0.5 of the width) across
    // the whole height (no y values).
    let b2 = frames
        .iter()
        .find(|(x0, ..)| close(*x0, area.x(0.25), 0.05))
        .expect("box b2");
    assert_close(b2.2, area.x(0.5), 0.05);
    assert_close(b2.1, area.top, 0.05);
    assert_close(b2.3, area.top + area.height, 0.05);
    // The label annotation: two lines centered on Apr / 9 (the area's top), 14.4px apart.
    let hello = text(layer, "Hello");
    let world = text(layer, "World");
    assert_close(hello.x, area.x(0.875), 0.05);
    assert_close((hello.y + world.y) / 2.0, area.top, 0.01);
    assert_close(world.y - hello.y, 14.4, 0.01);
}

const LINE: &str = r##"{"type":"line","data":{"labels":["a","b","c","d","e"],"datasets":[{"label":"S","data":[10,25,18,30,22]}]},
"options":{"plugins":{"legend":{"display":false},"annotation":{"annotations":[
{"type":"line","xMin":"a","xMax":"e","yMin":5,"yMax":35,"borderColor":"green","borderDash":[6,4],"label":{"display":true,"content":"trend","position":"start","rotation":"auto"}},
{"type":"line","scaleID":"y","value":20,"borderColor":"orange","label":{"display":true,"content":["avg","20"],"position":"end","backgroundColor":"rgba(255,0,0,0.6)"}},
{"type":"box","xMin":1,"xMax":2.5,"yMin":12,"yMax":28,"backgroundColor":"rgba(0,128,0,0.15)","borderColor":"green","borderRadius":8,"drawTime":"beforeDatasetsDraw","label":{"display":true,"content":"zone","position":{"x":"start","y":"end"}}},
{"type":"label","xValue":3,"yValue":30,"content":"peak","position":{"x":"start","y":"end"},"backgroundColor":"#ffe","borderWidth":1,"borderColor":"#333","xAdjust":10,"yAdjust":-5}
]}}}}"##;

#[test]
fn line_labels_follow_the_plugin_placement() {
    let scene = render(LINE);
    let layers = layers(&scene);
    assert_eq!(
        layers.len(),
        2,
        "beforeDatasetsDraw and afterDatasetsDraw layers"
    );
    let (before, after) = (&layers[0], &layers[1]);
    // The box goes under the dataset line, the rest above it.
    let dataset_line = scene
        .items
        .iter()
        .position(|prim| matches!(prim, Prim::Polyline { .. } | Prim::StyledPath { .. }))
        .expect("the dataset line");
    assert!(before.index < dataset_line && dataset_line < after.index);
    let area = after.area;
    // The diagonal runs corner to corner (y 5..35 is the whole scale), dashed.
    let diagonal = after
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::StyledPath { d, dash, .. } => Some((numbers(d), dash.clone())),
            _ => None,
        })
        .expect("the dashed line");
    assert_eq!(diagonal.1, vec![6.0, 4.0]);
    assert_close(diagonal.0[0], area.left, 0.01);
    assert_close(diagonal.0[1], area.top + area.height, 0.01);
    assert_close(diagonal.0[2], area.right(), 0.01);
    assert_close(diagonal.0[3], area.top, 0.01);
    // "start" with rotation "auto": turned along the line and pushed off the corner.
    // Chart.js puts the center 31.2px right of and 27.2px above the corner.
    let trend = text(after, "trend");
    let angle = (-area.height).atan2(area.width).to_degrees();
    assert_close(trend.rotate_deg.unwrap(), angle, 0.01);
    assert_close(trend.x - area.left, 31.2, 1.5);
    assert_close(area.top + area.height - trend.y, 27.2, 1.0);
    // "end" on a full-width line: 6px (the padding) from the right edge, two lines.
    let avg_frame = after
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Path {
                d,
                fill: Some(fill),
                ..
            } if fill.r == 255 && fill.g == 0 => Some(frame_bounds(d)),
            _ => None,
        })
        .expect("the avg label frame");
    assert_close(avg_frame.2, area.right() - 6.0, 0.01);
    assert_close(avg_frame.3 - avg_frame.1, 40.8, 0.01);
    assert_close((avg_frame.1 + avg_frame.3) / 2.0, area.y(0.5), 0.01);
    // The box label at the box's start / end corner (text inside 6px padding plus half the
    // 1px border); the box spans 1..2.5 and 12..28.
    let zone = text(before, "zone");
    assert_close(zone.x, area.x(0.25) + 0.5 + 6.0, 0.05);
    assert_close(zone.y, area.y(23.0 / 30.0) - 0.5 - 6.0 - 7.2, 0.05);
    // The label annotation hangs from (d, 30): its frame starts 10px right of the point and
    // ends 5px above it.
    let peak_frame = after
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Path {
                d,
                fill: Some(fill),
                stroke: Some(_),
                ..
            } if fill.r == 255 && fill.b == 0xee => Some(frame_bounds(d)),
            _ => None,
        })
        .expect("the peak frame");
    assert_close(peak_frame.0, area.x(0.75) + 10.0, 0.01);
    assert_close(peak_frame.3, area.y(5.0 / 30.0) - 5.0, 0.01);
    assert_close(peak_frame.3 - peak_frame.1, 27.4, 0.01);
}

const HORIZONTAL: &str = r#"{"type":"bar","data":{"labels":["P","Q","R"],"datasets":[{"label":"S","data":[5,12,8]}]},
"options":{"indexAxis":"y","plugins":{"legend":{"display":false},"annotation":{"annotations":{
"v":{"type":"line","scaleID":"x","value":10,"borderColor":"red","label":{"display":true,"content":"goal","position":"25%"}},
"b":{"type":"box","yMin":"Q","yMax":"R","xMin":2,"xMax":15,"backgroundColor":"rgba(0,0,255,0.1)","label":{"display":true,"content":"band","position":"end"}}
}}}}}"#;

#[test]
fn horizontal_charts_put_x_values_on_the_value_scale() {
    let scene = render(HORIZONTAL);
    let layers = layers(&scene);
    assert_eq!(layers.len(), 1);
    let layer = &layers[0];
    let area = layer.area;
    // The box's 15 widens the x scale to Chart.js's 0..16.
    let line = layer
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Line { x1, y1, x2, y2, .. } => Some((*x1, *y1, *x2, *y2)),
            _ => None,
        })
        .expect("the line annotation");
    assert_close(line.0, area.x(10.0 / 16.0), 0.01);
    assert_close(line.2, line.0, 0.01);
    assert_close(line.1, area.top, 0.01);
    let goal = text(layer, "goal");
    assert_close(goal.y, area.y(0.25), 0.01);
    assert_close(goal.x, line.0, 0.01);
    let frame = layer
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Path {
                d,
                fill: Some(fill),
                ..
            } if fill.b == 255 => Some(path_bounds(d)),
            _ => None,
        })
        .expect("the box");
    assert_close(frame.0, area.x(2.0 / 16.0), 0.05);
    assert_close(frame.2, area.x(15.0 / 16.0), 0.05);
    assert_close(frame.1, area.y(0.5), 0.05);
    assert_close(frame.3, area.y(5.0 / 6.0), 0.05);
    // "end" puts the box label against the box's right and bottom edges.
    let band = text(layer, "band");
    assert_close(band.y, frame.3 - 0.5 - 6.0 - 7.2, 0.05);
}

fn bar_with(annotation: &str, extra_options: &str) -> String {
    format!(
        r#"{{"type":"bar","data":{{"labels":["a","b","c","d"],"datasets":[{{"label":"S","data":[1,2,3,4]}}]}},
"options":{{{extra_options}"plugins":{{"legend":{{"display":false}},"annotation":{annotation}}}}}}}"#
    )
}

#[test]
fn values_outside_the_data_widen_the_value_scale_unless_told_not_to() {
    let top_line_y = |json: &str| {
        let scene = render(json);
        let layer = &layers(&scene)[0];
        let area = layer.area;
        layer
            .children
            .iter()
            .find_map(|prim| match prim {
                Prim::Line { y1, .. } => Some((*y1 - area.top) / area.height),
                _ => None,
            })
            .unwrap()
    };
    // 10 widens 0..4 to 0..10: the line sits on the top edge.
    let widened = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":10}]}"#,
        "",
    );
    assert_close(top_line_y(&widened), 0.0, 1e-9);
    // adjustScaleRange: false keeps 0..4, so 10 lies above the area.
    let kept = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":10,"adjustScaleRange":false}]}"#,
        "",
    );
    assert!(top_line_y(&kept) < -1.0);
    // A user max keeps its bound too.
    let bounded = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":10}]}"#,
        r#""scales":{"y":{"max":5}},"#,
    );
    assert_close(top_line_y(&bounded), -1.0, 1e-9);
}

#[test]
fn category_values_count_from_the_whole_label_list() {
    // With x.min "b", "c" is the second category drawn, and the number 3 is "d".
    let json = bar_with(
        r#"{"annotations":[{"type":"box","xMin":"c","xMax":3,"yMin":0,"yMax":1}]}"#,
        r#""scales":{"x":{"min":"b"}},"#,
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let area = layer.area;
    let frame = layer
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Path { d, .. } => Some(path_bounds(d)),
            _ => None,
        })
        .unwrap();
    // Three categories b, c, d: centers at 1/6, 3/6 and 5/6 of the width.
    assert_close(frame.0, area.x(0.5), 0.05);
    assert_close(frame.2, area.x(5.0 / 6.0), 0.05);
}

#[test]
fn clip_false_draws_without_a_clip_group() {
    let json = bar_with(
        r#"{"clip":false,"annotations":[{"type":"line","scaleID":"y","value":2}]}"#,
        "",
    );
    let scene = render(&json);
    assert!(layers(&scene).is_empty());
    assert!(scene.items.iter().any(
        |prim| matches!(prim, Prim::Line { stroke, .. } if stroke.r == 0x66 && stroke.g == 0x66)
    ));
}

#[test]
fn common_fills_only_what_the_type_leaves_undefined() {
    // `common` comes after the type's defaults: its drawTime and coordinates apply, but
    // the line keeps its own default color and width.
    let json = bar_with(
        r#"{"common":{"drawTime":"beforeDraw","yMin":2,"yMax":2},"annotations":[{"type":"line"}]}"#,
        "",
    );
    let scene = render(&json);
    let found = layers(&scene);
    assert_eq!(found.len(), 1);
    // beforeDraw goes under everything else.
    assert_eq!(found[0].index, 0);
    let area = found[0].area;
    let line = found[0]
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Line {
                y1,
                stroke,
                stroke_width,
                ..
            } => Some((*y1, *stroke, *stroke_width)),
            _ => None,
        })
        .unwrap();
    assert_close(line.0, area.y(0.5), 1e-6);
    assert_eq!((line.1.r, line.1.g, line.1.b), (0x66, 0x66, 0x66));
    assert_eq!(line.2, 2.0);
    // Lenient mode ignores the keys every type defines; strict mode rejects them.
    let ignored = bar_with(
        r#"{"common":{"borderColor":"blue","borderWidth":7,"display":false},"annotations":[{"type":"line","scaleID":"y","value":2}]}"#,
        "",
    );
    assert!(chartjs::parse(&ignored, true).is_err());
    let spec = chartjs::parse(&ignored, false).unwrap();
    let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    let line = layers(&scene)[0]
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Line {
                stroke,
                stroke_width,
                ..
            } => Some((stroke.b, *stroke_width)),
            _ => None,
        })
        .expect("display: false in common does not hide it");
    assert_eq!(line, (0x66, 2.0));
}

#[test]
fn a_missing_type_draws_a_line() {
    let json = bar_with(r#"{"annotations":[{"scaleID":"y","value":2}]}"#, "");
    let scene = render(&json);
    assert!(
        layers(&scene)[0]
            .children
            .iter()
            .any(|prim| matches!(prim, Prim::Line { .. }))
    );
}

#[test]
fn a_doughnut_label_is_not_drawn_and_never_widens_a_scale() {
    // A doughnut label is a real plugin type: fulgur skips it (strict mode rejects it),
    // and like the plugin (`isNotDoughnutLabel`) it leaves the scales alone.
    let json = bar_with(
        r#"{"annotations":[{"type":"doughnutLabel","xMin":0,"xMax":1,"yMin":1,"yMax":10},{"type":"line","scaleID":"y","value":2}]}"#,
        "",
    );
    let spec = chartjs::parse(&json, false).unwrap();
    assert_eq!(spec.chartjs_annotations.len(), 1);
    assert_eq!(spec.y_axis.suggested_max, Some(2.0));
}

#[test]
fn a_time_index_scale_widens_to_the_annotations() {
    // The box lies before the data; Chart.js moves the time scale's min to it.
    let json = r#"{"type":"line","data":{"labels":["2024-01-05","2024-01-06","2024-01-07","2024-01-08","2024-01-09","2024-01-10"],
"datasets":[{"label":"S","data":[1,2,3,4,5,6]}]},
"options":{"scales":{"x":{"type":"time"}},"plugins":{"legend":{"display":false},
"annotation":{"annotations":[{"type":"box","xMin":"2024-01-01","xMax":"2024-01-03"}]}}}}"#;
    let scene = render(json);
    let layer = &layers(&scene)[0];
    let area = layer.area;
    let frame = layer
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Path { d, .. } => Some(path_bounds(d)),
            _ => None,
        })
        .unwrap();
    // 2024-01-01 .. 2024-01-10 is 9 days: the box covers the first 2.
    assert_close(frame.0, area.left, 0.05);
    assert_close(frame.2, area.x(2.0 / 9.0), 0.05);
}

#[test]
fn a_line_label_position_object_is_the_centre() {
    let json = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"label":{"display":true,"content":"mid","position":{"x":"start"}}}]}"#,
        "",
    );
    assert!(chartjs::parse(&json, true).is_err());
    let spec = chartjs::parse(&json, false).unwrap();
    let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    let layer = &layers(&scene)[0];
    let mid = text(layer, "mid");
    assert_close(mid.x, layer.area.x(0.5), 0.01);
}

#[test]
fn falsy_content_draws_no_label() {
    for content in ["0", "false", "\"\""] {
        let json = bar_with(
            &format!(
                r#"{{"annotations":[{{"type":"label","xValue":1,"yValue":2,"content":{content}}}]}}"#
            ),
            "",
        );
        let spec = chartjs::parse(&json, false).unwrap();
        let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
        assert!(layers(&build_scene(&spec, &m)).is_empty(), "{content}");
    }
}

#[test]
fn a_higher_z_draws_later() {
    let json = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"borderColor":"red","z":1},{"type":"line","scaleID":"y","value":3,"borderColor":"blue"}]}"#,
        "",
    );
    let scene = render(&json);
    let colors: Vec<u8> = layers(&scene)[0]
        .children
        .iter()
        .filter_map(|prim| match prim {
            Prim::Line { stroke, .. } => Some(stroke.r),
            _ => None,
        })
        .collect();
    assert_eq!(colors, vec![0, 255]);
}

#[test]
fn strict_mode_rejects_what_is_not_drawn() {
    let cases = [
        (r#"{"annotations":[{"type":"doughnutLabel"}]}"#, "type"),
        (
            r#"{"annotations":[{"type":"point","borderCapStyle":"round"}]}"#,
            "borderCapStyle",
        ),
        (
            r#"{"annotations":[{"type":"polygon","rotation":"auto"}]}"#,
            "rotation",
        ),
        (
            r#"{"annotations":[{"type":"point","pointStyle":"heart"}]}"#,
            "pointStyle",
        ),
        (
            r#"{"annotations":[{"type":"polygon","sides":100000}]}"#,
            "sides",
        ),
        (
            r#"{"annotations":[{"type":"line","hitTolerance":4}]}"#,
            "hitTolerance",
        ),
        (r#"{"annotations":[{"type":"box","xMin":"zz"}]}"#, "zz"),
        (
            r#"{"annotations":[{"type":"line","label":{"callout":{}}}]}"#,
            "callout",
        ),
        (r#"{"annotations":[{"type":"box","value":3}]}"#, "value"),
        (r#"{"animations":{}}"#, "animations"),
    ];
    for (annotation, needle) in cases {
        let json = bar_with(annotation, "");
        let error = chartjs::parse(&json, true)
            .err()
            .unwrap_or_else(|| panic!("{annotation} parsed"));
        assert!(error.contains(needle), "{annotation}: {error}");
        // Lenient mode draws what it can.
        chartjs::parse(&json, false).unwrap();
    }
}

#[test]
fn other_chart_types_reject_the_plugin_in_strict_mode() {
    let json = r#"{"type":"pie","data":{"labels":["a"],"datasets":[{"data":[1]}]},
"options":{"plugins":{"annotation":{"annotations":[]}}}}"#;
    assert!(chartjs::parse(json, true).is_err());
}

#[test]
fn extra_value_scales_are_found_by_id() {
    // y1 runs 0..100 on the right; a line at 50 on it sits halfway up, and it widens y1
    // only.
    let json = r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[
{"label":"A","data":[1,2]},
{"type":"line","label":"B","data":[20,100],"yAxisID":"y1"}]},
"options":{"scales":{"y1":{"position":"right","beginAtZero":true}},"plugins":{"legend":{"display":false},
"annotation":{"annotations":[{"type":"line","scaleID":"y1","value":50,"borderColor":"red"},
{"type":"line","yScaleID":"y1","yMin":150,"yMax":150,"borderColor":"blue"}]}}}}"#;
    let scene = render(json);
    let layers = layers(&scene);
    let layer = &layers[0];
    let area = layer.area;
    let ys: Vec<(u8, f64)> = layer
        .children
        .iter()
        .filter_map(|prim| match prim {
            Prim::Line { stroke, y1, .. } => Some((stroke.r, (*y1 - area.top) / area.height)),
            _ => None,
        })
        .collect();
    // 150 widens y1 to 0..150 (Chart.js ticks 0..160 step 20): 50 is 11/16 down.
    assert_eq!(ys.len(), 2);
    assert_close(ys[0].1, 1.0 - 50.0 / 160.0, 1e-6);
    assert_close(ys[1].1, 1.0 - 150.0 / 160.0, 1e-6);
}

#[test]
fn horizontal_mixed_charts_draw_annotations_above_their_lines() {
    let json = r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
{"label":"A","data":[1,2,3]},
{"type":"line","label":"B","data":[3,1,2]}]},
"options":{"indexAxis":"y","plugins":{"legend":{"display":false},
"annotation":{"annotations":[{"type":"box","yMin":"b","yMax":"c","backgroundColor":"rgba(255,0,0,0.3)"}]}}}}"#;
    let scene = render(json);
    let layers = layers(&scene);
    assert_eq!(layers.len(), 1);
    let last_dataset = scene
        .items
        .iter()
        .rposition(|prim| {
            matches!(prim, Prim::Polyline { .. })
                || matches!(
                    prim,
                    Prim::Path {
                        fill: None,
                        stroke: Some(_),
                        ..
                    }
                )
        })
        .expect("the line dataset");
    assert!(last_dataset < layers[0].index);
    let area = layers[0].area;
    let frame = layers[0]
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Path { d, .. } => Some(path_bounds(d)),
            _ => None,
        })
        .unwrap();
    // b and c centers: 1/2 and 5/6 down; the box spans the whole value width.
    assert_close(frame.1, area.y(0.5), 0.05);
    assert_close(frame.3, area.y(5.0 / 6.0), 0.05);
    assert_close(frame.0, area.left, 0.05);
    assert_close(frame.2, area.right(), 0.05);
}

#[test]
fn a_value_below_a_log_scale_minimum_stays_outside_the_area() {
    // The plugin maps the value with getPixelForValue: 1 on a 10..100 log scale lies one
    // decade below the bottom, not on it.
    let json = r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"label":"S","data":[20,50]}]},
"options":{"scales":{"y":{"type":"logarithmic","min":10,"max":100}},"plugins":{"legend":{"display":false},
"annotation":{"annotations":[{"type":"line","scaleID":"y","value":1}]}}}}"#;
    let scene = render(json);
    let layer = &layers(&scene)[0];
    let y = layer
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Line { y1, .. } => Some(*y1),
            _ => None,
        })
        .unwrap();
    assert_close(y, layer.area.y(2.0), 0.05);
}

/// The first `M x y` of path data.
fn start(d: &str) -> (f64, f64) {
    let values = numbers(d);
    (values[0], values[1])
}

#[test]
fn point_polygon_and_ellipse_annotations_follow_the_plugin() {
    // Plugin geometry on a 4-category bar chart with a 0..4 y scale (Chart.js 4.6.2 with
    // chartjs-plugin-annotation 3.1.0, read from its elements).
    let json = bar_with(
        r#"{"annotations":[
{"type":"point","xValue":1,"yValue":3,"radius":12,"xAdjust":5,"yAdjust":-4},
{"type":"point","xMin":2,"xMax":3,"yMin":1,"yMax":2,"radius":0,"pointStyle":"rect"},
{"type":"polygon","xValue":0,"yValue":2,"sides":5,"radius":20,"rotation":10,"borderJoinStyle":"round"},
{"type":"ellipse","xMin":0,"xMax":1,"yMin":2,"yMax":4,"rotation":30,"label":{"display":true,"content":"E"}}
]}"#,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let a = layer.area;
    let paths: Vec<&str> = layer
        .children
        .iter()
        .flat_map(|prim| match prim {
            Prim::Path { d, .. } => vec![d.as_str()],
            Prim::StrokeStyle { children, .. } => children
                .iter()
                .filter_map(|child| match child {
                    Prim::Path { d, .. } => Some(d.as_str()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(paths.len(), 4, "{paths:?}");

    // A point at a value: radius 12 around (b, 3), moved by the adjustments. Its circle
    // starts at the right end, like canvas `arc`.
    let (x, y) = start(paths[0]);
    assert_close(x, a.x(0.375) + 5.0 + 12.0, 0.01);
    assert_close(y, a.y(0.25) - 4.0, 0.01);

    // A point in a box with radius 0: half the box's shorter side, centred in it. A
    // `rect` point is the square inscribed in that circle.
    let (cx, cy) = (a.x(0.75), a.y(0.625));
    let r = (a.width / 4.0).min(a.height / 4.0) / 2.0 * std::f64::consts::FRAC_1_SQRT_2;
    let (x0, y0, x1, y1) = path_bounds(paths[1]);
    assert_close(x0, cx - r, 0.01);
    assert_close(x1, cx + r, 0.01);
    assert_close(y0, cy - r, 0.01);
    assert_close(y1, cy + r, 0.01);

    // A pentagon of radius 20 at (a, 2), the first corner 10 degrees past the top.
    let (cx, cy) = (a.x(0.125), a.y(0.5));
    let (sin, cos) = 10f64.to_radians().sin_cos();
    let (x, y) = start(paths[2]);
    assert_close(x, cx + sin * 20.0, 0.01);
    assert_close(y, cy - cos * 20.0, 0.01);
    assert_eq!(paths[2].matches(" L ").count(), 4);
    assert!(matches!(
        &layer.children[2],
        Prim::StrokeStyle {
            join: fulgur_chart::ir::LineJoin::Round,
            ..
        }
    ));

    // The ellipse inscribed in a..b × 2..4, turned 30 degrees, starts (like the plugin's
    // canvas ellipse) at the turned bottom of its vertical radius; its label turns with it.
    let (cx, cy) = (a.x(0.25), a.y(0.25));
    let ry = a.height / 4.0;
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let (x, y) = start(paths[3]);
    assert_close(x, cx - ry * sin, 0.01);
    assert_close(y, cy + ry * cos, 0.01);
    assert!(paths[3].contains(&format!(" {} 1 1 ", 30)), "{}", paths[3]);
    let label = text(layer, "E");
    assert_eq!(label.rotate_deg, Some(30.0));
}

#[test]
fn a_point_below_a_tenth_of_a_pixel_and_a_polygon_without_sides_draw_nothing() {
    let json = bar_with(
        r#"{"annotations":[
{"type":"point","xValue":1,"yValue":3,"radius":0.05},
{"type":"polygon","xValue":1,"yValue":3,"sides":0},
{"type":"line","scaleID":"y","value":2}
]}"#,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    assert!(
        layer
            .children
            .iter()
            .all(|prim| matches!(prim, Prim::Line { .. })),
        "{:?}",
        layer.children
    );
}

#[test]
fn shape_annotations_default_like_the_plugin() {
    // Defaults: radius 10, 3 sides, #666 fill and 1px #666 border; `pointStyle: false`
    // still draws the plugin's default circle; 3.5 sides make 4 corners (`i < sides`).
    let json = bar_with(
        r#"{"annotations":[
{"type":"point","xValue":1,"yValue":3,"pointStyle":false},
{"type":"polygon","xValue":2,"yValue":2},
{"type":"polygon","xValue":0,"yValue":1,"sides":3.5,"xAdjust":4}
]}"#,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let a = layer.area;
    let grey = fulgur_chart::ir::Color {
        r: 0x66,
        g: 0x66,
        b: 0x66,
        a: 1.0,
    };
    let paths: Vec<(
        &str,
        Option<fulgur_chart::ir::Color>,
        Option<fulgur_chart::ir::Color>,
        f64,
    )> = layer
        .children
        .iter()
        .filter_map(|prim| match prim {
            Prim::Path {
                d,
                fill,
                stroke,
                stroke_width,
            } => Some((d.as_str(), *fill, *stroke, *stroke_width)),
            _ => None,
        })
        .collect();
    assert_eq!(paths.len(), 3, "{:?}", layer.children);
    for (_, fill, stroke, width) in &paths {
        assert_eq!(*fill, Some(grey));
        assert_eq!(*stroke, Some(grey));
        assert_eq!(*width, 1.0);
    }
    let (x, y) = start(paths[0].0);
    assert_close(x, a.x(0.375) + 10.0, 0.01);
    assert_close(y, a.y(0.25), 0.01);
    let (x, y) = start(paths[1].0);
    assert_close(x, a.x(0.625), 0.01);
    assert_close(y, a.y(0.5) - 10.0, 0.01);
    assert_eq!(paths[1].0.matches(" L ").count(), 2);
    let (x, _) = start(paths[2].0);
    assert_close(x, a.x(0.125) + 4.0, 0.01);
    assert_eq!(paths[2].0.matches(" L ").count(), 3);
}

#[test]
fn strict_mode_accepts_the_shape_options_it_draws() {
    let json = bar_with(
        r#"{"annotations":[
{"type":"point","xValue":1,"yValue":3,"pointStyle":"star","radius":8,"rotation":20,"xAdjust":1,"yAdjust":2,"backgroundColor":"red","borderDash":[2,2]},
{"type":"ellipse","xMin":0,"xMax":1,"yMin":1,"yMax":2,"rotation":10,"label":{"display":true,"content":"E","rotation":0}},
{"type":"polygon","xValue":1,"yValue":2,"sides":6,"radius":12,"rotation":5,"borderCapStyle":"round","borderJoinStyle":"bevel"}
]}"#,
        "",
    );
    chartjs::parse(&json, true).unwrap();
    // A label's own rotation wins over the ellipse's.
    let scene = render(&json);
    assert_eq!(text(&layers(&scene)[0], "E").rotate_deg, None);
}

#[test]
fn a_flat_or_thin_ellipse_still_strokes_a_line() {
    // Canvas strokes a zero-height or zero-width ellipse as a line across the box.
    let json = bar_with(
        r#"{"annotations":[
{"type":"ellipse","xMin":0,"xMax":1,"yMin":2,"yMax":2},
{"type":"ellipse","xMin":2,"xMax":2,"yMin":1,"yMax":3}
]}"#,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let a = layer.area;
    let bounds: Vec<_> = layer
        .children
        .iter()
        .filter_map(|prim| match prim {
            Prim::Path { d, .. } => Some(d.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(bounds.len(), 2, "{:?}", layer.children);
    let (x0, y0, x1, y1) = path_bounds(bounds[0]);
    assert_close(x0, a.x(0.125), 0.01);
    assert_close(x1, a.x(0.375), 0.01);
    assert_close(y0, a.y(0.5), 0.01);
    assert_close(y1, a.y(0.5), 0.01);
    // The thin one is an arc of zero x radius between the turned bottom and top.
    let values = numbers(bounds[1]);
    assert_close(values[0], a.x(0.625), 0.01);
    assert_close(values[1], a.y(0.75), 0.01);
    assert!(bounds[1].contains(" A 0 "), "{}", bounds[1]);
}

#[test]
fn scatter_and_bubble_charts_place_annotations_on_their_linear_scales() {
    // The plugin on a scatter chart: the annotations widen x to -10..15 and y to -2..16,
    // a line at x = 4 sits 14/25 across, and a box spans x -8..0, y 6..10.
    let json = r#"{"type":"scatter","data":{"datasets":[{"label":"pts","data":[{"x":-5,"y":2},{"x":3,"y":8},{"x":10,"y":5},{"x":14,"y":12}]}]},
"options":{"plugins":{"legend":{"display":false},"annotation":{"annotations":[
{"type":"line","scaleID":"x","value":4,"borderColor":"red"},
{"type":"box","xMin":-8,"xMax":0,"yMin":6,"yMax":10,"backgroundColor":"rgba(54,162,235,0.2)"},
{"type":"line","scaleID":"y","value":15}
]}}}}"#;
    let spec = chartjs::parse(json, true).unwrap();
    assert_eq!(spec.x_axis.suggested_min, Some(-8.0));
    assert_eq!(spec.y_axis.suggested_max, Some(15.0));
    let scene = render(json);
    let layer = &layers(&scene)[0];
    let a = layer.area;
    let lines: Vec<(f64, f64, f64, f64)> = layer
        .children
        .iter()
        .filter_map(|prim| match prim {
            Prim::Line { x1, y1, x2, y2, .. } => Some((*x1, *y1, *x2, *y2)),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 2, "{:?}", layer.children);
    let frame = layer
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Path { d, .. } => Some(frame_bounds(d)),
            _ => None,
        })
        .unwrap();
    // x runs -10..15 across the area: the box starts 2/25 in and ends 10/25 in.
    assert_close(frame.0, a.x(2.0 / 25.0), 0.01);
    assert_close(frame.2, a.x(10.0 / 25.0), 0.01);
    // The line at x = 4 is half the box's width past its right edge.
    assert_close(lines[0].0, frame.2 + (frame.2 - frame.0) / 2.0, 0.01);
    assert_close(lines[0].2, lines[0].0, 1e-9);
    // y = 15 is 5/4 of the box's height (6..10) above its top.
    assert_close(lines[1].1, frame.1 - (frame.3 - frame.1) * 5.0 / 4.0, 0.05);
    assert!(lines[1].1 > a.top);

    // A bubble chart takes them too, and strict mode accepts the plugin there.
    let bubble = r#"{"type":"bubble","data":{"datasets":[{"label":"b","data":[{"x":1,"y":2,"r":8}]}]},
"options":{"plugins":{"annotation":{"annotations":[{"type":"point","xValue":1,"yValue":2}]}}}}"#;
    let scene = render(bubble);
    assert!(!layers(&scene).is_empty());
}

fn styled_paths(layer: &Layer) -> Vec<&str> {
    layer
        .children
        .iter()
        .filter_map(|prim| match prim {
            Prim::StyledPath { d, .. } => Some(d.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn line_arrow_heads_follow_the_plugin() {
    // A 2px line across the area at y = 2 with an end head (length 12, width 6): the line
    // stops `getLineAdjust` = 12 · 1 / 6 = 2px short of the tip, and the head's sides reach
    // 12px back from the tip, 6px out.
    let json = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"arrowHeads":{"end":{"display":true}}}]}"#,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let a = layer.area;
    let y = a.y(0.5);
    let paths = styled_paths(layer);
    assert_eq!(paths.len(), 2, "{:?}", layer.children);
    let line = numbers(paths[0]);
    assert_close(line[0], a.left, 0.01);
    assert_close(line[2], a.right() - 2.0, 0.01);
    assert_close(line[1], y, 0.01);
    let head = numbers(paths[1]);
    let expected = [
        a.right() - 14.0,
        y - 6.0,
        a.right() - 2.0,
        y,
        a.right() - 14.0,
        y + 6.0,
    ];
    for (actual, expected) in head.iter().zip(expected) {
        assert_close(*actual, expected, 0.01);
    }

    // A filled head is closed and filled with its background, else the border color.
    let json = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"borderColor":"red","arrowHeads":{"display":true,"fill":true,"start":{"backgroundColor":"blue"}}}]}"#,
        "",
    );
    let scene = render(&json);
    let fills: Vec<_> = layers(&scene)[0]
        .children
        .iter()
        .filter_map(|prim| match prim {
            Prim::Path { d, fill, .. } => Some((d.ends_with(" Z"), *fill)),
            _ => None,
        })
        .collect();
    let rgb = |r, g, b| Some(fulgur_chart::ir::Color { r, g, b, a: 1.0 });
    assert_eq!(fills, vec![(true, rgb(0, 0, 255)), (true, rgb(255, 0, 0))]);
}

#[test]
fn a_curved_line_bends_through_its_control_point() {
    // The default control point is half the line's length above its centre; the
    // quadratic curve is written as the equivalent cubic.
    let json = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"curve":true}]}"#,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let a = layer.area;
    let y = a.y(0.5);
    let paths = styled_paths(layer);
    assert_eq!(paths.len(), 1, "{:?}", layer.children);
    assert!(paths[0].contains(" C "), "{}", paths[0]);
    let values = numbers(paths[0]);
    let cp = ((a.left + a.right()) / 2.0, y - a.width / 2.0);
    let expected = [
        a.left,
        y,
        a.left + 2.0 / 3.0 * (cp.0 - a.left),
        y + 2.0 / 3.0 * (cp.1 - y),
        a.right() + 2.0 / 3.0 * (cp.0 - a.right()),
        y + 2.0 / 3.0 * (cp.1 - y),
        a.right(),
        y,
    ];
    for (actual, expected) in values.iter().zip(expected) {
        assert_close(*actual, expected, 0.01);
    }
}

#[test]
fn strict_mode_checks_arrow_heads_and_control_points() {
    let ok = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"curve":true,"controlPoint":{"x":10,"y":"-20%"},"arrowHeads":{"length":8,"start":{"display":true,"fill":true,"borderDash":[2,2]}}}]}"#,
        "",
    );
    chartjs::parse(&ok, true).unwrap();
    for (annotation, needle) in [
        (
            r#"{"annotations":[{"type":"line","arrowHeads":{"hitTolerance":2}}]}"#,
            "hitTolerance",
        ),
        (
            r#"{"annotations":[{"type":"line","arrowHeads":{"end":{"length":"x"}}}]}"#,
            "length",
        ),
        (
            r#"{"annotations":[{"type":"line","controlPoint":{"z":1}}]}"#,
            "z",
        ),
        (r#"{"annotations":[{"type":"box","curve":true}]}"#, "curve"),
    ] {
        let json = bar_with(annotation, "");
        let error = chartjs::parse(&json, true)
            .err()
            .unwrap_or_else(|| panic!("{annotation} parsed"));
        assert!(error.contains(needle), "{annotation}: {error}");
    }
}

#[test]
fn curves_with_heads_keep_their_control_point_and_clipped_curves_bend_from_the_uncut_centre() {
    // `drawCurve` draws `quadraticCurveTo(cp, pe)` from `ps`: the stroke between the
    // heads keeps the original control point.
    let json = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"curve":true,"borderWidth":8,"arrowHeads":{"display":true,"length":40,"width":6}}]}"#,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let a = layer.area;
    let y = a.y(0.5);
    let cp = ((a.left + a.right()) / 2.0, y - a.width / 2.0);
    let curve = numbers(styled_paths(layer)[0]);
    let (ps, c1) = ((curve[0], curve[1]), (curve[2], curve[3]));
    assert_close(c1.0, ps.0 + 2.0 / 3.0 * (cp.0 - ps.0), 0.02);
    assert_close(c1.1, ps.1 + 2.0 / 3.0 * (cp.1 - ps.1), 0.02);
    // ps sits `getLineAdjust` = 40 · 4 / 6 along the curve's length from the start.
    let t = 40.0 * 4.0 / 6.0 / a.width;
    let expected = (
        (1.0 - t) * (1.0 - t) * a.left + 2.0 * (1.0 - t) * t * cp.0 + t * t * a.right(),
        (1.0 - t) * (1.0 - t) * y + 2.0 * (1.0 - t) * t * cp.1 + t * t * y,
    );
    assert_close(ps.0, expected.0, 0.02);
    assert_close(ps.1, expected.1, 0.02);

    // A vertical line from y = -4 (below the area) to y = 4 is cut at y = 0; its control
    // point is half the cut length to the side of the uncut line's centre (y = 0).
    let json = bar_with(
        r#"{"annotations":[{"type":"line","xMin":1,"xMax":1,"yMin":-4,"yMax":4,"curve":true,"adjustScaleRange":false}]}"#,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let a = layer.area;
    let curve = numbers(styled_paths(layer)[0]);
    let (start, c1) = ((curve[0], curve[1]), (curve[2], curve[3]));
    assert_close(start.1, a.y(1.0), 0.01);
    let x = a.x(0.375);
    // Upwards line (angle -90°): `y: -50%` turns to -x.
    let cp = (x - a.height / 2.0, a.y(1.0));
    assert_close(c1.0, start.0 + 2.0 / 3.0 * (cp.0 - start.0), 0.02);
    assert_close(c1.1, start.1 + 2.0 / 3.0 * (cp.1 - start.1), 0.02);
}

#[test]
fn a_head_without_a_border_width_keeps_the_canvas_stroke() {
    // On a straight line there is no save / restore between the heads: the end head
    // (borderWidth 0) strokes with the start head's blue 4px; its fill is its own
    // border color.
    let json = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"borderColor":"black","arrowHeads":{"start":{"display":true,"borderColor":"blue","borderWidth":4},"end":{"display":true,"borderWidth":0,"fill":true,"borderColor":"red"}}}]}"#,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let strokes: Vec<_> = layer
        .children
        .iter()
        .filter_map(|prim| match prim {
            Prim::StyledPath {
                stroke,
                stroke_width,
                ..
            } => Some((stroke.r, stroke.g, stroke.b, *stroke_width)),
            _ => None,
        })
        .collect();
    assert_eq!(
        strokes,
        vec![(0, 0, 0, 2.0), (0, 0, 255, 4.0), (0, 0, 255, 4.0)]
    );
    let fill = layer.children.iter().find_map(|prim| match prim {
        Prim::Path { fill, .. } => *fill,
        _ => None,
    });
    assert_eq!(fill.map(|c| (c.r, c.g, c.b)), Some((255, 0, 0)));
}

#[test]
fn a_box_turns_around_its_centre_and_only_some_types_take_caps_and_joins() {
    // A box turned 90 degrees around its centre spans its height across and its width
    // down; its label turns with it. Its round caps and joins wrap it, while a line's
    // `borderCapStyle` is not read (no line default names it).
    let json = bar_with(
        r#"{"annotations":[
{"type":"box","xMin":0,"xMax":2,"yMin":1,"yMax":2,"rotation":90,"borderCapStyle":"round","borderJoinStyle":"round","label":{"display":true,"content":"B"}},
{"type":"line","scaleID":"y","value":3,"borderDash":[4,4]}
]}"#,
        "",
    );
    let mut lenient = json.clone();
    lenient = lenient.replace(
        r#""borderDash":[4,4]"#,
        r#""borderDash":[4,4],"borderCapStyle":"round""#,
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let a = layer.area;
    let Prim::StrokeStyle {
        cap,
        join,
        children,
    } = &layer.children[0]
    else {
        panic!("{:?}", layer.children[0]);
    };
    assert_eq!(*cap, fulgur_chart::ir::LineCap::Round);
    assert_eq!(*join, fulgur_chart::ir::LineJoin::Round);
    let Prim::Path { d, .. } = &children[0] else {
        panic!("{children:?}");
    };
    let (x0, y0, x1, y1) = frame_bounds(d);
    // Category 0 to 2 runs from the first label's centre to the third's.
    let (cx, cy) = (a.x(0.375), a.y(0.625));
    let (w, h) = (a.width / 2.0, a.height / 4.0);
    assert_close(x0, cx - h / 2.0, 0.02);
    assert_close(x1, cx + h / 2.0, 0.02);
    assert_close(y0, cy - w / 2.0, 0.02);
    assert_close(y1, cy + w / 2.0, 0.02);
    assert_eq!(text(layer, "B").rotate_deg, Some(90.0));

    // The line's cap is ignored (lenient mode), so nothing wraps it.
    let scene = render_lenient(&lenient);
    let layer = &layers(&scene)[0];
    assert!(matches!(
        layer.children.last(),
        Some(Prim::StyledPath { .. })
    ));
    // Strict mode rejects it.
    assert!(chartjs::parse(&lenient, true).is_err());
}

fn render_lenient(json: &str) -> Scene {
    let spec = chartjs::parse(json, false).unwrap();
    let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    build_scene(&spec, &m)
}

#[test]
fn a_box_turns_clockwise_and_its_label_can_keep_its_own_angle() {
    // 30 degrees clockwise around the centre: the top-left corner (no radius) moves to
    // (cx - w/2·cos + h/2·sin, cy - w/2·sin - h/2·cos). A label `rotation` of its own,
    // `null` included, stops the fallback to the box's.
    let json = bar_with(
        r#"{"annotations":[{"type":"box","xMin":0,"xMax":2,"yMin":1,"yMax":2,"rotation":30,"label":{"display":true,"content":"B","rotation":null}}]}"#,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let a = layer.area;
    let Prim::Path { d, .. } = &layer.children[0] else {
        panic!("{:?}", layer.children[0]);
    };
    let (cx, cy) = (a.x(0.375), a.y(0.625));
    let (w, h) = (a.width / 2.0, a.height / 4.0);
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let (x, y) = start(d);
    assert_close(x, cx - w / 2.0 * cos + h / 2.0 * sin, 0.02);
    assert_close(y, cy - w / 2.0 * sin - h / 2.0 * cos, 0.02);
    assert_eq!(text(layer, "B").rotate_deg, None);
    let strict = bar_with(r#"{"annotations":[{"type":"box","rotation":"auto"}]}"#, "");
    assert!(chartjs::parse(&strict, true).is_err());
}

#[test]
fn label_lines_take_their_own_font_and_color_and_an_outline() {
    // `font` / `color` arrays give one per line (later lines take the last); the text block
    // grows by `textStrokeWidth` and starts half of it down; an unset stroke color is black.
    let json = bar_with(
        r#"{"annotations":[{"type":"label","xValue":1,"yValue":2,"padding":0,"content":["A","B","C"],
"font":[{"size":20,"lineHeight":1},{"size":10,"lineHeight":1,"style":"italic"}],"color":["red","blue"],"textStrokeWidth":2}]}"#,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    // `drawLabel` outlines every line first, then fills them: an outline-only pass (no
    // fill), then the fills without outlines.
    let texts: Vec<&fulgur_chart::scene::StyledText> = layer
        .children
        .iter()
        .filter_map(|prim| match prim {
            Prim::StyledText(text) => Some(text.as_ref()),
            _ => None,
        })
        .collect();
    let order: Vec<&str> = texts.iter().map(|text| text.content.as_str()).collect();
    assert_eq!(order, ["A", "B", "C", "A", "B", "C"]);
    let black = fulgur_chart::color::parse_color("black").unwrap();
    for outline in &texts[..3] {
        let stroke = outline.stroke.as_deref().expect("an outline");
        assert_eq!((stroke.color, stroke.width), (black, 2.0));
        assert_eq!(outline.fill.a, 0.0);
    }
    let (a, b, c) = (texts[3], texts[4], texts[5]);
    for (outline, fill) in texts[..3].iter().zip(&texts[3..]) {
        assert!(fill.stroke.is_none());
        assert_eq!(
            (outline.x, outline.y, outline.size),
            (fill.x, fill.y, fill.size)
        );
    }
    assert_eq!((a.size, b.size, c.size), (20.0, 10.0, 10.0));
    assert_eq!(b.font_style.as_deref(), Some("italic"));
    assert_eq!(c.font_style.as_deref(), Some("italic"));
    let red = fulgur_chart::color::parse_color("red").unwrap();
    let blue = fulgur_chart::color::parse_color("blue").unwrap();
    assert_eq!((a.fill, b.fill, c.fill), (red, blue, blue));
    assert_close(b.y - a.y, 15.0, 1e-9);
    assert_close(c.y - b.y, 10.0, 1e-9);
    // The block (2 + 20 + 10 + 10 = 42 high) is centred on the point; line A is centred
    // 1 + 10 below its top.
    let top = a.y - 11.0;
    assert_close(top + 21.0, layer.area.y(0.5), 0.6);

    // Strict mode takes the arrays and the outline, but not empty or wrong entries.
    assert!(chartjs::parse(&json, true).is_ok());
    for bad in [
        r#""font":[]"#,
        r#""font":[{"size":-1}]"#,
        r#""color":["red",1]"#,
        r#""color":[]"#,
        r#""textStrokeWidth":-1"#,
    ] {
        let spec = bar_with(
            &format!(
                r#"{{"annotations":[{{"type":"label","xValue":1,"yValue":2,"content":"x",{bad}}}]}}"#
            ),
            "",
        );
        assert!(chartjs::parse(&spec, true).is_err(), "{bad}");
    }
    let sub = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"label":{"display":true,"content":"x","textStrokeColor":"white","textStrokeWidth":3,"font":[{"size":9}],"color":["red"]}}]}"#,
        "",
    );
    assert!(chartjs::parse(&sub, true).is_ok());
    let scene = render(&sub);
    let layer = &layers(&scene)[0];
    let x = text(layer, "x");
    assert_eq!(x.size, 9.0);
    let white = fulgur_chart::color::parse_color("white").unwrap();
    assert_eq!(
        x.stroke.as_deref().map(|s| (s.color, s.width)),
        Some((white, 3.0))
    );
    // A font entry still takes the line label's bold default.
    assert_eq!(x.font_weight.as_deref(), Some("bold"));
}

#[test]
fn each_label_line_counts_only_its_own_font_against_the_text_budget() {
    use fulgur_chart::guard::{InputLimits, validate_spec};
    // 1,500 lines with 1,500 identical fonts cost what one font would.
    let lines = vec!["\"x\""; 1500].join(",");
    let fonts = vec![r#"{"family":"sans-serif"}"#; 1500].join(",");
    let json = bar_with(
        &format!(
            r#"{{"annotations":[{{"type":"label","xValue":1,"yValue":2,"content":[{lines}],"font":[{fonts}]}}]}}"#
        ),
        "",
    );
    let spec = chartjs::parse(&json, true).unwrap();
    validate_spec(&spec, &InputLimits::default()).unwrap();
}

#[test]
fn an_arrow_head_dash_is_bounded_like_the_line_dash() {
    use fulgur_chart::guard::{InputLimits, validate_spec};
    let dash = vec!["1"; 65].join(",");
    let json = bar_with(
        &format!(
            r#"{{"annotations":[{{"type":"line","scaleID":"y","value":2,"arrowHeads":{{"end":{{"display":true,"borderDash":[{dash}]}}}}}}]}}"#
        ),
        "",
    );
    let spec = chartjs::parse(&json, false).unwrap();
    let error = validate_spec(&spec, &InputLimits::default()).unwrap_err();
    assert!(error.contains("borderDash"), "{error}");
}

/// The label box (unrotated, no radius) and the callout paths of the first layer.
fn callout_case(callout: &str, extra: &str) -> (Layer, (f64, f64, f64, f64), Vec<String>) {
    let json = bar_with(
        &format!(
            r##"{{"annotations":[{{"type":"label","xValue":1,"yValue":2,"xAdjust":-80,"yAdjust":-60,"content":"Hi","backgroundColor":"#eee"{extra},"callout":{callout}}}]}}"##
        ),
        "",
    );
    let scene = render(&json);
    let layer = layers(&scene).remove(0);
    let rect = layer
        .children
        .iter()
        .find_map(|prim| match prim {
            Prim::Path {
                d, fill: Some(_), ..
            } => Some(frame_bounds(d)),
            _ => None,
        })
        .expect("a label box");
    // Caps and joins wrap a callout in a stroke style.
    let paths = layer
        .children
        .iter()
        .flat_map(|prim| match prim {
            Prim::StrokeStyle { children, .. } => children.iter().collect::<Vec<_>>(),
            other => vec![other],
        })
        .filter_map(|prim| match prim {
            Prim::StyledPath { d, .. } => Some(d.clone()),
            _ => None,
        })
        .collect();
    (layer, rect, paths)
}

fn assert_path(d: &str, expected: &[(&str, f64, f64)]) {
    let tokens: Vec<&str> = d.split_whitespace().collect();
    assert_eq!(tokens.len(), expected.len() * 3, "{d}");
    for (chunk, (command, x, y)) in tokens.chunks(3).zip(expected) {
        assert_eq!(chunk[0], *command, "{d}");
        assert_close(chunk[1].parse().unwrap(), *x, 0.01);
        assert_close(chunk[2].parse().unwrap(), *y, 0.01);
    }
}

#[test]
fn a_label_callout_follows_the_plugin() {
    // Measured on the plugin (label 80 left of and 60 above its point, no border): `auto`
    // picks `right`, whose candidate is the bottom-right corner; the separator runs the
    // box's height 5px (margin) right of it, the side leaves its middle for 5px, then the
    // line goes to the point. The color is Chart.js's default `#666`, not the label's.
    let (layer, (x, y, x2, y2), paths) = callout_case(r#"{"display":true}"#, "");
    let point = ((x + x2) / 2.0 + 80.0, (y + y2) / 2.0 + 60.0);
    assert_eq!(paths.len(), 1, "{:?}", layer.children);
    let mid = (y + y2) / 2.0;
    assert_path(
        &paths[0],
        &[
            ("M", x2 + 5.0, y),
            ("L", x2 + 5.0, y2),
            ("M", x2 + 5.0, mid),
            ("L", x2 + 10.0, mid),
            ("L", point.0, point.1),
        ],
    );
    let Prim::StyledPath {
        stroke,
        stroke_width,
        dash,
        ..
    } = &layer.children[0]
    else {
        panic!("the callout comes before the box: {:?}", layer.children);
    };
    let grey = fulgur_chart::color::parse_color("#666").unwrap();
    assert_eq!((*stroke, *stroke_width, dash.is_empty()), (grey, 1.0, true));

    // A label border of 2 with margin 0: no separator, and the side leaves 1px out.
    let (_, (x, y, x2, y2), paths) = callout_case(
        r#"{"display":true,"margin":0,"position":"top","start":4,"side":3,"borderColor":"red","borderDash":[2,1],"borderCapStyle":"round"}"#,
        r#","borderWidth":2"#,
    );
    let point = ((x + x2) / 2.0 + 80.0, (y + y2) / 2.0 + 60.0);
    assert_path(
        &paths[0],
        &[
            ("M", x + 4.0, y - 1.0),
            ("L", x + 4.0, y - 4.0),
            ("L", point.0, point.1),
        ],
    );
    let styled = layer_of_callout(
        r#"{"display":true,"borderDash":[2,1],"borderCapStyle":"round","borderColor":null}"#,
    );
    assert_eq!(styled.0, fulgur_chart::color::parse_color("black").unwrap());
    assert_eq!(styled.1, vec![2.0, 1.0]);
    assert!(styled.2, "round caps wrap the callout");

    // A point inside the box (margin included) draws no callout; nor does width 0.
    let json = bar_with(
        r##"{"annotations":[{"type":"label","xValue":1,"yValue":2,"content":"Hi","backgroundColor":"#eee","callout":{"display":true}}]}"##,
        "",
    );
    assert!(styled_paths(&layers(&render(&json))[0]).is_empty());
    let (_, _, paths) = callout_case(r#"{"display":true,"borderWidth":0}"#, "");
    assert!(paths.is_empty());
    let (_, _, paths) = callout_case(r#"{"display":true,"borderWidth":null}"#, "");
    assert!(paths.is_empty());

    // `bottom` at a quarter of the width; a `null` margin and side count as 0, so a
    // borderless label still gets its separator, right on the box's edge.
    let (_, (x, y, x2, y2), paths) = callout_case(
        r#"{"display":true,"position":"bottom","start":"25%","margin":null,"side":null}"#,
        "",
    );
    let point = ((x + x2) / 2.0 + 80.0, (y + y2) / 2.0 + 60.0);
    let qx = x + (x2 - x) / 4.0;
    assert_path(
        &paths[0],
        &[
            ("M", x, y2),
            ("L", x2, y2),
            ("M", qx, y2),
            ("L", qx, y2),
            ("L", point.0, point.1),
        ],
    );
}

/// The callout's stroke color, dash and whether caps or joins wrap it.
fn layer_of_callout(callout: &str) -> (fulgur_chart::ir::Color, Vec<f64>, bool) {
    let json = bar_with(
        &format!(
            r##"{{"annotations":[{{"type":"label","xValue":1,"yValue":2,"xAdjust":-80,"yAdjust":-60,"content":"Hi","callout":{callout}}}]}}"##
        ),
        "",
    );
    let scene = render_lenient(&json);
    let layer = &layers(&scene)[0];
    match &layer.children[0] {
        Prim::StrokeStyle { children, .. } => match &children[0] {
            Prim::StyledPath { stroke, dash, .. } => (*stroke, dash.clone(), true),
            other => panic!("{other:?}"),
        },
        Prim::StyledPath { stroke, dash, .. } => (*stroke, dash.clone(), false),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_turned_label_turns_its_callout_but_still_reaches_the_point() {
    let (_, (x, y, x2, y2), _) = callout_case(r#"{"display":true,"position":"left"}"#, "");
    let (cx, cy) = ((x + x2) / 2.0, (y + y2) / 2.0);
    let point = (cx + 80.0, cy + 60.0);
    let (_, _, paths) = callout_case(r#"{"display":true,"position":"left"}"#, r#","rotation":90"#);
    // Turned 90° clockwise about the centre: (dx, dy) goes to (-dy, dx).
    let turn = |(px, py): (f64, f64)| (cx - (py - cy), cy + (px - cx));
    let sx = x - 5.0;
    let mid = (y + y2) / 2.0;
    let expected: Vec<(&str, f64, f64)> = [
        ("M", turn((sx, y))),
        ("L", turn((sx, y2))),
        ("M", turn((sx, mid))),
        ("L", turn((sx - 5.0, mid))),
        ("L", point),
    ]
    .into_iter()
    .map(|(c, (px, py))| (c, px, py))
    .collect();
    assert_path(&paths[0], &expected);
}

#[test]
fn strict_mode_checks_callouts() {
    let ok = bar_with(
        r#"{"annotations":[{"type":"label","xValue":1,"yValue":2,"content":"x","callout":{"display":true,"position":"auto","start":"25%","margin":0,"side":8,"borderWidth":2,"borderJoinStyle":"bevel"}}]}"#,
        "",
    );
    assert!(chartjs::parse(&ok, true).is_ok());
    for bad in [
        r#""callout":true"#,
        r#""callout":{"position":"middle"}"#,
        r#""callout":{"start":"x%"}"#,
        r#""callout":{"side":"5"}"#,
        r#""callout":{"borderWidth":-1}"#,
        r#""callout":{"display":true,"offset":2}"#,
        r#""callout":{"display":true,"borderDash":null}"#,
    ] {
        let spec = bar_with(
            &format!(
                r#"{{"annotations":[{{"type":"label","xValue":1,"yValue":2,"content":"x",{bad}}}]}}"#
            ),
            "",
        );
        assert!(chartjs::parse(&spec, true).is_err(), "{bad}");
    }
    // The plugin turns the callouts of line and box labels off.
    let sub = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"label":{"display":true,"content":"x","callout":{"display":true}}}]}"#,
        "",
    );
    assert!(chartjs::parse(&sub, true).is_err());
    let other = bar_with(
        r#"{"annotations":[{"type":"box","callout":{"display":true}}]}"#,
        "",
    );
    assert!(chartjs::parse(&other, true).is_err());
}

#[test]
fn a_callout_dash_is_bounded_like_the_label_dash() {
    use fulgur_chart::guard::{InputLimits, validate_spec};
    let dash = vec!["1"; 65].join(",");
    let json = bar_with(
        &format!(
            r#"{{"annotations":[{{"type":"label","xValue":1,"yValue":2,"xAdjust":-80,"content":"x","callout":{{"display":true,"borderDash":[{dash}]}}}}]}}"#
        ),
        "",
    );
    let spec = chartjs::parse(&json, false).unwrap();
    let error = validate_spec(&spec, &InputLimits::default()).unwrap_err();
    assert!(error.contains("borderDash"), "{error}");
}

/// The shadows in a layer's children (inside stroke styles too): color, blur, offset and
/// the kinds of their children.
fn shadows(layer: &Layer) -> Vec<(fulgur_chart::ir::Color, f64, (f64, f64), usize)> {
    fn walk(items: &[Prim], out: &mut Vec<(fulgur_chart::ir::Color, f64, (f64, f64), usize)>) {
        for item in items {
            match item {
                Prim::Shadow(shadow) => out.push((
                    shadow.color,
                    shadow.blur,
                    shadow.offset,
                    shadow.children.len(),
                )),
                Prim::StrokeStyle { children, .. } => walk(children, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&layer.children, &mut out);
    out
}

#[test]
fn annotations_cast_their_fill_and_border_shadows() {
    // `drawBox`: the fill's shadow, the fill, the border's shadow, the border.
    let json = bar_with(
        r#"{"annotations":[{"type":"box","xMin":0,"xMax":1,"yMin":1,"yMax":2,"backgroundColor":"lightblue","borderWidth":3,
"backgroundShadowColor":"red","borderShadowColor":"lime","shadowBlur":6,"shadowOffsetX":8,"shadowOffsetY":-4}]}"#,
        "",
    );
    assert!(chartjs::parse(&json, true).is_ok());
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let red = fulgur_chart::color::parse_color("red").unwrap();
    let lime = fulgur_chart::color::parse_color("lime").unwrap();
    assert_eq!(
        shadows(layer),
        vec![(red, 6.0, (8.0, -4.0), 1), (lime, 6.0, (8.0, -4.0), 1)]
    );
    let kinds: Vec<&str> = layer
        .children
        .iter()
        .map(|prim| match prim {
            Prim::Shadow(_) => "shadow",
            Prim::Path {
                fill: Some(_),
                stroke: None,
                ..
            } => "fill",
            Prim::Path {
                fill: None,
                stroke: Some(_),
                ..
            } => "stroke",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["shadow", "fill", "shadow", "stroke"]);
    let svg = fulgur_chart::svg::render_svg(&scene, "sans-serif");
    assert!(svg.contains(r#"<feOffset in="b" dx="8" dy="-4""#), "{svg}");
    assert!(svg.contains(r#"stdDeviation="3""#));

    // Without a blur or an offset, or with transparent colors, nothing changes.
    for quiet in [
        r#""backgroundShadowColor":"red""#,
        r#""shadowOffsetX":4,"backgroundShadowColor":"transparent""#,
    ] {
        let json = bar_with(
            &format!(
                r#"{{"annotations":[{{"type":"box","xMin":0,"xMax":1,"yMin":1,"yMax":2,"backgroundColor":"blue",{quiet}}}]}}"#
            ),
            "",
        );
        let scene = render(&json);
        assert!(shadows(&layers(&scene)[0]).is_empty(), "{quiet}");
    }
}

#[test]
fn lines_heads_and_labels_cast_the_plugins_shadows() {
    // A line's stroke casts its border shadow; a filled head its fill's (falling back to the
    // line's options) and no border shadow.
    let json = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"borderShadowColor":"blue","backgroundShadowColor":"red","shadowOffsetY":5,
"arrowHeads":{"end":{"display":true,"fill":true}}}]}"#,
        "",
    );
    assert!(chartjs::parse(&json, true).is_ok());
    let scene = render(&json);
    let blue = fulgur_chart::color::parse_color("blue").unwrap();
    let red = fulgur_chart::color::parse_color("red").unwrap();
    let found: Vec<_> = shadows(&layers(&scene)[0])
        .into_iter()
        .map(|(color, _, offset, _)| (color, offset))
        .collect();
    assert_eq!(found, vec![(blue, (0.0, 5.0)), (red, (0.0, 5.0))]);

    // A label annotation: the callout, then the box with its shadow, then the text, which
    // casts none.
    let json = bar_with(
        r##"{"annotations":[{"type":"label","xValue":1,"yValue":2,"xAdjust":-80,"content":"Hi","backgroundColor":"#eee",
"backgroundShadowColor":"black","shadowBlur":4,"callout":{"display":true}}]}"##,
        "",
    );
    let scene = render(&json);
    let layer = &layers(&scene)[0];
    let kinds: Vec<&str> = layer
        .children
        .iter()
        .map(|prim| match prim {
            Prim::Shadow(_) => "shadow",
            Prim::StyledPath { .. } => "callout",
            Prim::StyledText(_) => "text",
            _ => "box",
        })
        .collect();
    assert_eq!(kinds, ["callout", "shadow", "box", "text"]);

    // A line's label box casts its own label's shadows.
    let json = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"label":{"display":true,"content":"x","backgroundShadowColor":"red","shadowOffsetX":3}}]}"#,
        "",
    );
    assert!(chartjs::parse(&json, true).is_ok());
    let scene = render(&json);
    assert_eq!(shadows(&layers(&scene)[0]).len(), 1);

    // Strict mode checks the values.
    for bad in [
        r#""shadowBlur":-1"#,
        r#""shadowOffsetX":"4""#,
        r#""borderShadowColor":"nope""#,
    ] {
        let spec = bar_with(
            &format!(r#"{{"annotations":[{{"type":"box",{bad}}}]}}"#),
            "",
        );
        assert!(chartjs::parse(&spec, true).is_err(), "{bad}");
    }
}

#[test]
fn png_output_draws_the_shadows() {
    // A crisp red shadow 10px right of a blue box: red pixels appear only with it.
    let red_pixels = |shadow: &str| {
        let json = bar_with(
            &format!(
                r#"{{"annotations":[{{"type":"box","xMin":0,"xMax":1,"yMin":1,"yMax":2,"backgroundColor":"blue"{shadow}}}]}}"#
            ),
            "",
        );
        let spec = chartjs::parse(&json, true).unwrap();
        let bytes = fulgur_chart::raster_direct::render_chart_to_png_default(&spec, 1.0).unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgba);
        buf[..info.buffer_size()]
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 200 && p[1] < 40 && p[2] < 40 && p[3] > 200)
            .count()
    };
    assert_eq!(red_pixels(""), 0);
    let shadowed = red_pixels(r#","backgroundShadowColor":"red","shadowOffsetX":10"#);
    assert!(shadowed > 100, "{shadowed}");
}

#[test]
fn curved_line_heads_and_box_labels_take_the_plugins_shadow_options() {
    // A curve's heads cast their own shadows, as on a straight line: a filled head its
    // fill's and no border shadow, after the curve's stroke.
    let json = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":2,"curve":true,"borderShadowColor":"blue","shadowOffsetY":5,
"arrowHeads":{"end":{"display":true,"fill":true,"backgroundShadowColor":"red"}}}]}"#,
        "",
    );
    assert!(chartjs::parse(&json, true).is_ok());
    let scene = render(&json);
    let blue = fulgur_chart::color::parse_color("blue").unwrap();
    let red = fulgur_chart::color::parse_color("red").unwrap();
    let found: Vec<_> = shadows(&layers(&scene)[0])
        .into_iter()
        .map(|(color, ..)| color)
        .collect();
    assert_eq!(found, vec![blue, red]);

    // A box's label border casts the box's border shadow unless the label sets its own.
    for (label, expected) in [
        (r#""borderWidth":2"#, Some(blue)),
        (r#""borderWidth":2,"borderShadowColor":"red""#, Some(red)),
        (r#""borderWidth":2,"shadowOffsetY":0"#, None),
    ] {
        let json = bar_with(
            &format!(
                r#"{{"annotations":[{{"type":"box","xMin":0,"xMax":1,"yMin":1,"yMax":2,"borderWidth":0,"borderShadowColor":"blue","shadowOffsetY":5,
"label":{{"display":true,"content":"x",{label}}}}}]}}"#
            ),
            "",
        );
        assert!(chartjs::parse(&json, true).is_ok(), "{label}");
        let scene = render(&json);
        let colors: Vec<_> = layers(&scene)
            .iter()
            .flat_map(shadows)
            .map(|(color, ..)| color)
            .collect();
        assert_eq!(colors.last().copied(), expected, "{label}");
    }
}

#[test]
fn element_scopes_give_annotations_their_options() {
    let svg = |json: &str| fulgur_chart::svg::render_svg(&render(json), "sans-serif");
    // `options.elements.<type>Annotation` sits between an annotation's own options and its
    // type's defaults: every key, objects filled in key by key, own values (`null`
    // included) first.
    let scoped = bar_with(
        r#"{"annotations":{"b":{"type":"box","xMin":0,"xMax":1,"yMin":1,"yMax":2,"borderColor":"black","label":{"content":"Hi"}},
"l":{"type":"line","scaleID":"y","value":1,"borderDash":null}}}"#,
        r#""elements":{"boxAnnotation":{"backgroundColor":"red","borderColor":"blue","borderWidth":5,"label":{"display":true,"color":"blue"}},
"lineAnnotation":{"borderColor":"green","borderWidth":6,"borderDash":[4,4]},"pointAnnotation":{"radius":40}},"#,
    );
    let inline = bar_with(
        r#"{"annotations":{"b":{"type":"box","xMin":0,"xMax":1,"yMin":1,"yMax":2,"borderColor":"black","backgroundColor":"red","borderWidth":5,
"label":{"content":"Hi","display":true,"color":"blue"}},
"l":{"type":"line","scaleID":"y","value":1,"borderDash":null,"borderColor":"green","borderWidth":6}}}"#,
        // A color in any element scope turns the colors plugin off, as in Chart.js.
        r#""elements":{"pointAnnotation":{"borderColor":"red"}},"#,
    );
    assert_eq!(svg(&scoped), svg(&inline));

    // `common` still comes after the scope.
    let scoped = bar_with(
        r#"{"common":{"drawTime":"beforeDraw"},"annotations":[{"type":"line","scaleID":"y","value":1}]}"#,
        r#""elements":{"lineAnnotation":{"drawTime":"afterDraw"}},"#,
    );
    let inline = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":1,"drawTime":"afterDraw"}]}"#,
        "",
    );
    assert_eq!(svg(&scoped), svg(&inline));

    // Strict mode checks a scope like an annotation of its type, also without annotations.
    for bad in [
        r#"{"boxAnnotation":{"borderWidht":2}}"#,
        r#"{"lineAnnotation":{"borderColor":"nope"}}"#,
        r#"{"boxAnnotation":{"type":"line"}}"#,
        r#"{"lineAnnotation":{"label":{"fontt":{}}}}"#,
        r#"{"pointAnnotation":3}"#,
    ] {
        let spec = bar_with("{}", &format!(r#""elements":{bad},"#));
        assert!(chartjs::parse(&spec, true).is_err(), "{bad}");
    }
    let pie = r#"{"type":"pie","data":{"labels":["a"],"datasets":[{"data":[1]}]},"options":{"elements":{"boxAnnotation":{"borderWidth":2}}}}"#;
    assert!(chartjs::parse(pie, true).is_ok());

    // A scope too large to copy into every annotation: strict mode refuses it, lenient
    // mode leaves it out.
    let dash = vec!["1"; 300].join(",");
    let big = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":1}]}"#,
        &format!(r#""elements":{{"lineAnnotation":{{"borderWidth":9,"borderDash":[{dash}]}}}},"#),
    );
    assert!(chartjs::parse(&big, true).is_err());
    let plain = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":1}]}"#,
        "",
    );
    assert_eq!(
        fulgur_chart::svg::render_svg(&render_lenient(&big), "sans-serif"),
        svg(&plain)
    );
}

#[test]
fn element_scopes_stay_within_the_limits() {
    // A scope is copied into every annotation of its type: all copies together stay within
    // the text budget. Strict mode refuses one past it; lenient mode leaves it out.
    let text = "x".repeat(4000);
    let lines = vec![format!("\"{text}\""); 200].join(",");
    let many = vec![r#"{"type":"line","scaleID":"y","value":1}"#; 100].join(",");
    let spec = bar_with(
        &format!(r#"{{"annotations":[{many}]}}"#),
        &format!(
            r#""elements":{{"lineAnnotation":{{"label":{{"display":true,"content":[{lines}]}}}}}},"#
        ),
    );
    let error = chartjs::parse(&spec, true).unwrap_err();
    assert!(error.contains("lineAnnotation"), "{error}");
    let lenient = render_lenient(&spec);
    assert!(!fulgur_chart::svg::render_svg(&lenient, "sans-serif").contains(&text[..100]));
    // One annotation can still take the same scope.
    let one = bar_with(
        r#"{"annotations":[{"type":"line","scaleID":"y","value":1}]}"#,
        &format!(
            r#""elements":{{"lineAnnotation":{{"label":{{"display":true,"content":[{lines}]}}}}}},"#
        ),
    );
    assert!(chartjs::parse(&one, true).is_ok());
}

#[test]
fn a_scope_scale_id_counts_for_the_horizontal_x_scale_check() {
    let spec = r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]},{"data":[2],"xAxisID":"x2"}]},
"options":{"indexAxis":"y","scales":{"x":{},"x2":{"position":"top"}},"elements":{"lineAnnotation":{"scaleID":"x2"}},
"plugins":{"annotation":{"annotations":[{"type":"line","value":1}]}}}}"#;
    let error = chartjs::parse(spec, true).unwrap_err();
    assert!(error.contains("besides `x`"), "{error}");
}

#[test]
fn a_scope_type_draws_that_shape_as_chart_js_does() {
    // The plugin picks the scope by the annotation's own type, but the element it draws by
    // the type its options resolve to, scope included.
    let spec = bar_with(
        r#"{"annotations":[{"scaleID":"y","value":1,"xMin":0,"xMax":1,"yMin":1,"yMax":2}]}"#,
        r#""elements":{"lineAnnotation":{"type":"box","borderColor":"red"}},"#,
    );
    let scene = render_lenient(&spec);
    let layer = &layers(&scene)[0];
    let closed = layer.children.iter().any(|prim| match prim {
        Prim::Path { d, .. } => d.contains('Z'),
        _ => false,
    });
    assert!(closed, "{:?}", layer.children.len());
}

#[test]
fn common_label_gives_line_labels_what_their_defaults_leave_unset() {
    let svg = |json: &str| fulgur_chart::svg::render_svg(&render(json), "sans-serif");
    // A line label takes `common.label`'s font size, family and style and its text stroke
    // color; its color and rotation have defaults, so `common` cannot reach them. A box
    // label falls back to its box instead.
    let common = bar_with(
        r#"{"common":{"label":{"font":{"size":30,"family":"serif"},"textStrokeColor":"red"}},"annotations":[
{"type":"line","scaleID":"y","value":1,"label":{"display":true,"content":"Line","textStrokeWidth":2,"font":{"style":"italic"}}},
{"type":"box","xMin":2,"xMax":3,"yMin":2,"yMax":3,"label":{"display":true,"content":"Box"}}]}"#,
        "",
    );
    let inline = bar_with(
        r#"{"annotations":[
{"type":"line","scaleID":"y","value":1,"label":{"display":true,"content":"Line","textStrokeWidth":2,"textStrokeColor":"red","font":{"style":"italic","size":30,"family":"serif"}}},
{"type":"box","xMin":2,"xMax":3,"yMin":2,"yMax":3,"label":{"display":true,"content":"Box"}}]}"#,
        "",
    );
    assert_eq!(svg(&common), svg(&inline));
    // An own value wins.
    let own = bar_with(
        r#"{"common":{"label":{"font":{"size":30}}},"annotations":[
{"type":"line","scaleID":"y","value":1,"label":{"display":true,"content":"Line","font":{"size":10}}}]}"#,
        "",
    );
    let plain = bar_with(
        r#"{"annotations":[
{"type":"line","scaleID":"y","value":1,"label":{"display":true,"content":"Line","font":{"size":10}}}]}"#,
        "",
    );
    assert_eq!(svg(&own), svg(&plain));
    // Strict mode refuses what `common.label` cannot give.
    for bad in [
        r#"{"color":"red"}"#,
        r#"{"rotation":30}"#,
        r#"{"font":{"weight":"normal"}}"#,
        r#"{"textStrokeColor":"nope"}"#,
        r#"{"font":3}"#,
    ] {
        let spec = bar_with(
            &format!(r#"{{"common":{{"label":{bad}}},"annotations":[]}}"#),
            "",
        );
        assert!(chartjs::parse(&spec, true).is_err(), "{bad}");
    }
}
