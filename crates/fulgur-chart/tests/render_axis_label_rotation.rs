//! Chart.js x tick label rotation and auto-skip (`ticks.minRotation`, `maxRotation`,
//! `autoSkip`, `autoSkipPadding`). The expected rotations and kept labels come from
//! Chart.js 4.6.2 on the same specs (800x450 canvas).

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Anchor, Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn scene(kind: &str, count: usize, label: &str, ticks: &str) -> Scene {
    let labels: Vec<String> = (0..count)
        .map(|i| format!("\"{}\"", label.replace("{}", &i.to_string())))
        .collect();
    let values: Vec<String> = (0..count)
        .map(|i| ((i * 37 + 13) % 100).to_string())
        .collect();
    let json = format!(
        r#"{{"type":"{kind}","data":{{"labels":[{}],"datasets":[{{"label":"A","data":[{}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"x":{{"ticks":{ticks}}}}}}}}}"#,
        labels.join(","),
        values.join(",")
    );
    let spec = chartjs::parse(&json, true).unwrap();
    build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

/// `(content, rotate_deg, anchor)` of the x labels (those starting with `prefix`).
fn x_labels(scene: &Scene, prefix: &str) -> Vec<(String, Option<f64>, Anchor)> {
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text {
                content,
                rotate_deg,
                anchor,
                ..
            } if content.starts_with(prefix) => Some((content.clone(), *rotate_deg, *anchor)),
            _ => None,
        })
        .collect()
}

fn rotation(labels: &[(String, Option<f64>, Anchor)]) -> f64 {
    -labels[0].1.unwrap_or(0.0)
}

#[test]
fn crowded_bar_labels_turn_until_they_fit() {
    // Chart.js turns these labels 32.9°.
    let labels = x_labels(&scene("bar", 20, "Category {}", "{}"), "Category");
    assert_eq!(labels.len(), 20);
    let rotation = rotation(&labels);
    assert!((rotation - 32.9).abs() < 1.0, "rotation {rotation}");
    assert!(
        labels
            .iter()
            .all(|(_, deg, anchor)| { *deg == Some(-rotation) && *anchor == Anchor::End })
    );
}

#[test]
fn rotation_stops_at_max_rotation_and_auto_skip_drops_the_rest() {
    // 60 labels: Chart.js turns them 50° (the default maxRotation) and keeps every other.
    let labels = x_labels(&scene("bar", 60, "Category {}", "{}"), "Category");
    assert_eq!(rotation(&labels), 50.0);
    let kept: Vec<&str> = labels.iter().map(|(text, _, _)| text.as_str()).collect();
    assert_eq!(kept.len(), 30);
    assert_eq!(&kept[..3], &["Category 0", "Category 2", "Category 4"]);
}

#[test]
fn max_rotation_zero_keeps_labels_flat_and_skips_more() {
    let labels = x_labels(
        &scene("bar", 20, "Category {}", r#"{"maxRotation":0}"#),
        "Category",
    );
    assert!(
        labels
            .iter()
            .all(|(_, deg, anchor)| deg.is_none() && *anchor == Anchor::Middle)
    );
    assert_eq!(labels.len(), 10);
}

#[test]
fn auto_skip_false_draws_every_label() {
    let labels = x_labels(
        &scene("bar", 60, "Category {}", r#"{"autoSkip":false}"#),
        "Category",
    );
    assert_eq!(labels.len(), 60);
    assert_eq!(rotation(&labels), 50.0);
}

#[test]
fn min_rotation_turns_labels_that_would_fit_flat() {
    let labels = x_labels(&scene("line", 5, "Q{}", r#"{"minRotation":90}"#), "Q");
    assert_eq!(labels.len(), 5);
    assert_eq!(rotation(&labels), 90.0);
}

#[test]
fn auto_skip_padding_widens_the_room_each_label_needs() {
    // Chart.js keeps Category 0, 3, 6, … (7 labels).
    let labels = x_labels(
        &scene(
            "bar",
            20,
            "Category {}",
            r#"{"autoSkipPadding":40,"maxRotation":90}"#,
        ),
        "Category",
    );
    let kept: Vec<&str> = labels.iter().map(|(text, _, _)| text.as_str()).collect();
    assert_eq!(kept.len(), 7);
    assert_eq!(&kept[..3], &["Category 0", "Category 3", "Category 6"]);
}

#[test]
fn rotated_labels_take_room_from_the_plot() {
    let plot_bottom = |scene: &Scene| {
        scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Line { y1, y2, .. } if y1 == y2 => Some(*y1),
                _ => None,
            })
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let flat = scene("bar", 4, "Category {}", "{}");
    let turned = scene("bar", 20, "Category {}", "{}");
    assert!(plot_bottom(&flat) - plot_bottom(&turned) > 30.0);
}

#[test]
fn plot_area_mode_keeps_turned_edge_labels_in_the_scene() {
    let labels: Vec<String> = (0..20)
        .map(|i| format!("\"Category Label {i:02}\""))
        .collect();
    let values: Vec<String> = (0..20).map(|i| (i * 5).to_string()).collect();
    let json = format!(
        r#"{{"type":"bar","data":{{"labels":[{}],"datasets":[{{"label":"A","data":[{}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}}}}}}"#,
        labels.join(","),
        values.join(",")
    );
    let mut spec = chartjs::parse(&json, true).unwrap();
    spec.size_mode = fulgur_chart::ir::SizeMode::PlotArea;
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    let first = scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x,
                size,
                content,
                rotate_deg: Some(deg),
                ..
            } if content == "Category Label 00" => Some((*x, *size, *deg)),
            _ => None,
        })
        .expect("turned first label");
    let (x, size, deg) = first;
    // Right-aligned text turned counter-clockwise: its start sits `width * cos` left.
    let width = m.width("Category Label 00", size as f32) as f64;
    let left = x - width * deg.to_radians().cos();
    assert!(left >= 0.0, "first label starts at {left}");
}

#[test]
fn plot_area_mode_keeps_the_whole_turned_label_band() {
    let json = r#"{"type":"line","data":{"labels":["A reasonably long category label"],
        "datasets":[{"label":"A","data":[3]}]},
        "options":{"plugins":{"legend":{"display":false}},
            "scales":{"x":{"ticks":{"minRotation":90}}}}}"#;
    let mut spec = chartjs::parse(json, true).unwrap();
    spec.width = 800.0;
    spec.height = 100.0;
    spec.size_mode = fulgur_chart::ir::SizeMode::PlotArea;
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    let (y, size) = scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                y, size, content, ..
            } if content.starts_with("A reasonably") => Some((*y, *size)),
            _ => None,
        })
        .expect("x label");
    // Turned 90°, right-aligned: the text runs down from its anchor by its width.
    let width = m.width("A reasonably long category label", size as f32) as f64;
    assert!(
        y + width <= scene.height,
        "label ends at {} past scene height {}",
        y + width,
        scene.height
    );
}

#[test]
fn plot_area_mode_keeps_a_wide_second_label_in_the_scene() {
    let json = r#"{"type":"line","data":{"labels":["A","A much much wider second category label","C","D","E"],
        "datasets":[{"label":"A","data":[1,2,3,4,5]}]},
        "options":{"plugins":{"legend":{"display":false}},
            "scales":{"x":{"ticks":{"minRotation":45,"maxRotation":45,"autoSkip":false}}}}}"#;
    let mut spec = chartjs::parse(json, true).unwrap();
    spec.width = 400.0;
    spec.size_mode = fulgur_chart::ir::SizeMode::PlotArea;
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    let (x, size, deg) = scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x,
                size,
                content,
                rotate_deg: Some(deg),
                ..
            } if content.starts_with("A much") => Some((*x, *size, *deg)),
            _ => None,
        })
        .expect("turned second label");
    let width = m.width("A much much wider second category label", size as f32) as f64;
    let left = x - width * deg.to_radians().cos();
    assert!(left >= 0.0, "second label starts at {left}");
}

#[test]
fn negative_rotation_keeps_a_flat_label_band() {
    let turned = scene(
        "bar",
        5,
        "Category {}",
        r#"{"minRotation":-60,"maxRotation":-60}"#,
    );
    // The bars end at the plot bottom; below it stay the tick marks, the padding and
    // one turned line (Chart.js defaults: 8 + 3 + cos 60° · 12 · 1.2).
    let plot_bottom = turned
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Rect { y, h, .. } if *h < turned.height => Some(y + h),
            _ => None,
        })
        .fold(0.0_f64, f64::max);
    let band = 8.0 + 3.0 + 0.5 * 12.0 * 1.2;
    assert!(
        plot_bottom + band <= turned.height,
        "plot bottom {plot_bottom} leaves no {band}px band in {}",
        turned.height
    );
}

#[test]
fn plot_area_mode_measures_every_label_past_the_sampling_limit() {
    // 257 labels switch the widest-label estimate to sampling by character count; the
    // short but wide label at index 40 must still fit.
    let labels: Vec<String> = (0..257)
        .map(|i| match i {
            0 => "\"A\"".to_string(),
            40 => "\"WWWWWWWWW\"".to_string(),
            _ if i < 33 => "\"iiiiiiiiii\"".to_string(),
            _ => "\"i\"".to_string(),
        })
        .collect();
    let values: Vec<String> = (0..257).map(|i| (i % 7).to_string()).collect();
    let json = format!(
        r#"{{"type":"line","data":{{"labels":[{}],"datasets":[{{"label":"A","data":[{}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},
                "scales":{{"x":{{"ticks":{{"font":{{"size":24}},"minRotation":45,"maxRotation":45,"autoSkip":false}}}}}}}}}}"#,
        labels.join(","),
        values.join(",")
    );
    let mut spec = chartjs::parse(&json, true).unwrap();
    spec.width = 400.0;
    spec.size_mode = fulgur_chart::ir::SizeMode::PlotArea;
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    let (x, y, size, deg) = scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x,
                y,
                size,
                content,
                rotate_deg: Some(deg),
                ..
            } if content == "WWWWWWWWW" => Some((*x, *y, *size, *deg)),
            _ => None,
        })
        .expect("turned wide label");
    let width = m.width("WWWWWWWWW", size as f32) as f64;
    let (sin, cos) = deg.to_radians().sin_cos();
    let left = x - width * cos;
    let bottom = y - width * sin;
    assert!(left >= 0.0, "wide label starts at {left}");
    assert!(
        bottom <= scene.height,
        "wide label ends at {bottom} of {}",
        scene.height
    );
}

#[test]
fn plot_area_mode_keeps_upright_glyph_tops_of_a_vertical_first_label() {
    let json = r#"{"type":"line","data":{"labels":["ABC","DEF"],
        "datasets":[{"label":"A","data":[1,2]}]},
        "options":{"plugins":{"legend":{"display":false}},
            "scales":{"y":{"display":false},
                "x":{"ticks":{"font":{"size":96},"minRotation":90}}}}}"#;
    let mut spec = chartjs::parse(json, true).unwrap();
    spec.size_mode = fulgur_chart::ir::SizeMode::PlotArea;
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    let (x, size) = scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x, size, content, ..
            } if content == "ABC" => Some((*x, *size)),
            _ => None,
        })
        .expect("first label");
    // Turned 90°, the glyph tops (about 0.73 em for capitals) rise to the left of x.
    let left = x - 0.75 * size;
    assert!(left >= 0.0, "glyph tops reach {left}");
}

#[test]
fn plot_area_mode_keeps_a_wide_last_label_past_a_right_value_axis() {
    let json = r#"{"type":"line","data":{"labels":["A","B","A very very wide last category label"],
        "datasets":[{"label":"A","data":[1,2,3]},{"label":"B","data":[3,2,1],"yAxisID":"y1"}]},
        "options":{"plugins":{"legend":{"display":false}},
            "scales":{"y1":{"position":"right"},"x":{"ticks":{"maxRotation":0}}}}}"#;
    let mut spec = chartjs::parse(json, true).unwrap();
    spec.width = 400.0;
    spec.size_mode = fulgur_chart::ir::SizeMode::PlotArea;
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &m);
    let (x, size) = scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x, size, content, ..
            } if content.starts_with("A very") => Some((*x, *size)),
            _ => None,
        })
        .expect("last label");
    let width = m.width("A very very wide last category label", size as f32) as f64;
    assert!(
        x + width / 2.0 <= scene.width,
        "last label ends at {} past {}",
        x + width / 2.0,
        scene.width
    );
}

/// A bar chart of 20 short labels whose fourth label is long, with `ticks` on x.
fn one_long_label(ticks: &str) -> String {
    let mut labels: Vec<String> = (0..20).map(|i| format!("\"L{i}\"")).collect();
    labels[3] = "\"A very long label that is not sampled at all\"".to_string();
    let json = format!(
        r#"{{"type":"bar","data":{{"labels":[{}],"datasets":[{{"label":"A","data":[{}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"x":{{"ticks":{ticks}}}}}}}}}"#,
        labels.join(","),
        (0..20).map(|i| i.to_string()).collect::<Vec<_>>().join(",")
    );
    let spec = chartjs::parse(&json, true).unwrap();
    fulgur_chart::render::render_chart(&spec)
}

#[test]
fn a_long_label_turns_every_label_when_all_are_measured() {
    // Chart.js 4.6.2: about 44.8°.
    assert!(one_long_label("{}").contains("rotate(-44"));
}

#[test]
fn sample_size_measures_only_the_sampled_labels() {
    // Chart.js `sampleSize: 3` measures L0, L6 and L13 (`sample`), so the long label never
    // turns the labels: they stay flat, and all 20 are kept.
    let svg = one_long_label(r#"{"sampleSize":3}"#);
    assert!(!svg.contains("rotate("), "labels turned");
    assert!(svg.contains(">L19</text>"));
}

#[test]
fn max_ticks_limit_measures_every_limit_th_label() {
    // Chart.js `maxTicksLimit: 5` measures labels 0, 4, 8, 12 and 16 only (and keeps
    // those), so the long fourth label does not turn them.
    let svg = one_long_label(r#"{"maxTicksLimit":5}"#);
    assert!(!svg.contains("rotate("), "labels turned");
    for label in ["L0", "L4", "L8", "L12", "L16"] {
        assert!(svg.contains(&format!(">{label}</text>")), "{label} missing");
    }
    assert!(!svg.contains(">L1</text>"));
}

/// The right end of the plot: where the horizontal grid lines end.
fn plot_right(svg: &str) -> String {
    let line = svg.split("<line ").nth(1).expect("a grid line");
    line.split("x2=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_string()
}

#[test]
fn a_sampled_last_label_does_not_pad_the_right_edge() {
    // Chart.js `_computeLabelSizes` measures every 2nd of 20 labels under
    // `maxTicksLimit: 7` and then reads the last size past the measured ones (0): with
    // `autoSkip: false`, a long last label leaves the right edge where a short one does.
    let line = |last: &str| {
        let mut labels: Vec<String> = (0..20).map(|i| format!("\"L{i}\"")).collect();
        labels[19] = format!("\"{last}\"");
        let json = format!(
            r#"{{"type":"line","data":{{"labels":[{}],"datasets":[{{"label":"A","data":[{}]}}]}},
                "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"x":{{"ticks":
                {{"maxTicksLimit":7,"autoSkip":false}}}}}}}}}}"#,
            labels.join(","),
            (0..20).map(|i| i.to_string()).collect::<Vec<_>>().join(",")
        );
        fulgur_chart::render::render_chart(&chartjs::parse(&json, true).unwrap())
    };
    assert_eq!(
        plot_right(&line("Last label is long")),
        plot_right(&line("L19"))
    );
}

#[test]
fn sample_size_sizes_a_horizontal_bar_category_axis() {
    // Chart.js measures only the sampled y labels, so the long one does not widen the axis.
    let hbar = |ticks: &str| {
        let mut labels: Vec<String> = (0..20).map(|i| format!("\"L{i}\"")).collect();
        labels[3] = "\"A very long label that is not sampled\"".to_string();
        let json = format!(
            r#"{{"type":"bar","data":{{"labels":[{}],"datasets":[{{"label":"A","data":[{}]}}]}},
                "options":{{"indexAxis":"y","plugins":{{"legend":{{"display":false}}}},
                "scales":{{"y":{{"ticks":{ticks}}}}}}}}}"#,
            labels.join(","),
            (0..20).map(|i| i.to_string()).collect::<Vec<_>>().join(",")
        );
        fulgur_chart::render::render_chart(&chartjs::parse(&json, true).unwrap())
    };
    let left = |svg: &str| -> f64 {
        let line = svg.split("<line x1=\"").nth(1).unwrap();
        line.split('"').next().unwrap().parse().unwrap()
    };
    let sampled = left(&hbar(r#"{"sampleSize":3}"#));
    let full = left(&hbar("{}"));
    assert!(
        sampled < 60.0 && full > 150.0,
        "sampled {sampled}, full {full}"
    );
}

#[test]
fn an_unmeasured_last_label_leaves_no_turned_padding() {
    // Chart.js 4.6.2: 20 labels turn by about 15° under `maxTicksLimit: 10` and
    // `autoSkip: false`; the last size is unmeasured, so `_calculatePadding` adds no
    // `sin · height` on the right: the plot reaches 795 of 800 (line overflow 5) — here the
    // usual 8px margin less the 3px tick padding.
    let labels: Vec<String> = (0..20).map(|i| format!("\"Label number {i}\"")).collect();
    let json = format!(
        r#"{{"type":"line","data":{{"labels":[{}],"datasets":[{{"label":"A","data":[{}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"x":{{"ticks":
            {{"maxTicksLimit":10,"autoSkip":false}}}}}}}}}}"#,
        labels.join(","),
        (0..20).map(|i| i.to_string()).collect::<Vec<_>>().join(",")
    );
    let svg = fulgur_chart::render::render_chart(&chartjs::parse(&json, true).unwrap());
    assert!(svg.contains("rotate(-15"), "labels should turn");
    assert_eq!(plot_right(&svg), "789");
}
