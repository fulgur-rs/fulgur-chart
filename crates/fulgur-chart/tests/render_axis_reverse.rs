//! Chart.js scale `reverse`: value scales, category index scales and scatter / bubble axes
//! run backwards.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn scene(json: &str) -> Scene {
    let spec = chartjs::parse(json, true).unwrap();
    build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

/// `(x, y)` of the first text primitive reading `content`.
fn label(scene: &Scene, content: &str) -> (f64, f64) {
    scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x, y, content: c, ..
            } if c == content => Some((*x, *y)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {content:?} label"))
}

/// Anchor `(x, y)` of the first data label line reading `content`.
fn data_label(scene: &Scene, content: &str) -> (f64, f64) {
    scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::StyledText(text) if text.content == content => Some((text.x, text.y)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {content:?} data label"))
}

fn rects(scene: &Scene) -> Vec<(f64, f64, f64, f64)> {
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Rect { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
            _ => None,
        })
        .collect()
}

#[test]
fn reversed_value_scale_puts_its_minimum_at_the_top() {
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B"], "datasets": [{"label": "S", "data": [12, 20]}]},
        "options": {"plugins": {"legend": {"display": false}}, "scales": {"y": {"reverse": true}}}}"#;
    let scene = scene(json);
    let (_, zero_y) = label(&scene, "0");
    let (_, top_y) = label(&scene, "20");
    assert!(zero_y < top_y, "0 at {zero_y}, 20 at {top_y}");
    // The bars hang down from the zero line.
    let bars: Vec<_> = rects(&scene)
        .into_iter()
        .filter(|(_, _, w, h)| *w > 20.0 && *h > 20.0)
        .collect();
    assert_eq!(bars.len(), 2, "{bars:?}");
    for (_, y, _, _) in &bars {
        assert!(
            (y - zero_y).abs() < 8.0,
            "bar top {y} vs zero label {zero_y}"
        );
    }
    assert!(bars[1].3 > bars[0].3);
}

#[test]
fn reversed_horizontal_value_scale_puts_its_minimum_on_the_right() {
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B"], "datasets": [{"label": "S", "data": [3, 8]}]},
        "options": {"indexAxis": "y", "plugins": {"legend": {"display": false}},
          "scales": {"x": {"reverse": true}}}}"#;
    let scene = scene(json);
    assert!(label(&scene, "0").0 > label(&scene, "8").0);
}

#[test]
fn reversed_scatter_axes_run_backwards() {
    let json = r#"{"type": "scatter", "data": {"datasets": [{"label": "P",
          "data": [{"x": 1, "y": 2}, {"x": 9, "y": 8}]}]},
        "options": {"plugins": {"legend": {"display": false}},
          "scales": {"x": {"reverse": true}, "y": {"reverse": true}}}}"#;
    let scene = scene(json);
    assert!(label(&scene, "1").0 > label(&scene, "9").0);
    assert!(label(&scene, "2").1 < label(&scene, "8").1);
}

#[test]
fn reversed_extra_value_axis_runs_backwards_alone() {
    let json = r#"{"type": "line", "data": {"labels": ["A", "B"], "datasets": [
          {"label": "L", "data": [2, 10]},
          {"label": "R", "data": [100, 500], "yAxisID": "y1"}]},
        "options": {"plugins": {"legend": {"display": false}},
          "scales": {"y": {"min": 0, "max": 10}, "y1": {"position": "right", "reverse": true}}}}"#;
    let scene = scene(json);
    assert!(label(&scene, "100").1 < label(&scene, "500").1);
    assert!(label(&scene, "2").1 > label(&scene, "10").1);
}

#[test]
fn a_reversed_category_x_scale_runs_right_to_left() {
    // Chart.js `reverse` on the index scale mirrors its pixels: the first category, its
    // bar and its label sit on the right.
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B", "C"],
          "datasets": [{"label": "S", "data": [1, 2, 3]}]},
        "options": {"plugins": {"legend": {"display": false}}, "scales": {"x": {"reverse": true}}}}"#;
    let scene = scene(json);
    let (a, b, c) = (
        label(&scene, "A").0,
        label(&scene, "B").0,
        label(&scene, "C").0,
    );
    assert!(a > b && b > c, "{a} {b} {c}");
    // The bars follow their labels: the shortest (A) is the rightmost.
    let bars = rects(&scene);
    let shortest = bars
        .iter()
        .min_by(|l, r| l.3.total_cmp(&r.3))
        .expect("bars");
    assert!((shortest.0 + shortest.2 / 2.0 - a).abs() < 0.5, "{bars:?}");
}

#[test]
fn a_reversed_line_x_scale_starts_at_the_right_edge() {
    // A line chart's category scale has no offset: the first point sits on the right edge
    // of the plot, where the value grid lines end.
    let json = r#"{"type": "line", "data": {"labels": ["A", "B", "C"],
          "datasets": [{"label": "S", "data": [1, 2, 3]}]},
        "options": {"plugins": {"legend": {"display": false}}, "scales": {"x": {"reverse": true}}}}"#;
    let scene = scene(json);
    let (a, b, c) = (
        label(&scene, "A").0,
        label(&scene, "B").0,
        label(&scene, "C").0,
    );
    assert!(a > b && b > c, "{a} {b} {c}");
    assert!(((a - b) - (b - c)).abs() < 1e-6, "{a} {b} {c}");
    let right_edge = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Line { x1, y1, x2, y2, .. } if y1 == y2 => Some(x1.max(*x2)),
            _ => None,
        })
        .fold(f64::NEG_INFINITY, f64::max);
    assert!((a - right_edge).abs() < 0.5, "{a} {right_edge}");
}

#[test]
fn a_reversed_category_y_scale_runs_bottom_to_top() {
    for json in [
        r#"{"type": "bar", "data": {"labels": ["A", "B", "C"], "datasets": [{"label": "S", "data": [1, 2, 3]}]},
            "options": {"indexAxis": "y", "plugins": {"legend": {"display": false}}, "scales": {"y": {"reverse": true}}}}"#,
        r#"{"type": "line", "data": {"labels": ["A", "B", "C"], "datasets": [{"label": "S", "data": [1, 2, 3]}]},
            "options": {"indexAxis": "y", "plugins": {"legend": {"display": false}}, "scales": {"y": {"reverse": true}}}}"#,
    ] {
        let scene = scene(json);
        let (a, b, c) = (
            label(&scene, "A").1,
            label(&scene, "B").1,
            label(&scene, "C").1,
        );
        assert!(a > b && b > c, "{a} {b} {c}");
    }
}

#[test]
fn a_reversed_x_scale_measures_its_first_label_against_the_right_edge() {
    // Chart.js `_calculatePadding` measures the first tick's label from that tick's pixel,
    // which a reversed scale puts on the right: a long first label no longer pushes the
    // plot away from the left edge.
    let json = |first: &str| {
        format!(
            r#"{{"type": "bar", "data": {{"labels": ["{first}", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"],
              "datasets": [{{"label": "S", "data": [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]}}]}},
            "options": {{"plugins": {{"legend": {{"display": false}}}}, "scales": {{"x": {{"reverse": true}},
              "y": {{"ticks": {{"display": false}}}}}}}}}}"#
        )
    };
    let left_edge = |scene: &Scene| {
        rects(scene)
            .iter()
            .filter(|r| r.2 < 100.0)
            .map(|r| r.0)
            .fold(f64::INFINITY, f64::min)
    };
    let short = scene(&json("a"));
    let long = scene(&json("a very very very long first category label"));
    assert!((left_edge(&short) - left_edge(&long)).abs() < 1e-6);
}

#[test]
fn time_index_scale_reverse_is_strict_error_and_lenient_no_op() {
    let json = r#"{"type": "line", "data": {"labels": ["2024-01-01", "2024-01-02"], "datasets": [{"label": "S", "data": [1, 2]}]},
        "options": {"scales": {"x": {"type": "time", "reverse": true}}}}"#;
    let error = chartjs::parse(json, true).unwrap_err();
    assert!(error.contains("options.scales.x.reverse"), "{error}");
    let spec = chartjs::parse(json, false).unwrap();
    assert!(!spec.x_axis.band_padding.reverse);
}

#[test]
fn strict_mode_rejects_a_non_boolean_reverse() {
    let json = r#"{"type": "bar", "data": {"labels": ["A"], "datasets": [{"label": "S", "data": [1]}]},
        "options": {"scales": {"y": {"reverse": "yes"}}}}"#;
    assert!(chartjs::parse(json, true).is_err());
}

#[test]
fn min_bar_length_grows_with_a_reversed_value_scale() {
    // Small bars still reach `minBarLength`, hanging down from the zero line at the top.
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B"],
          "datasets": [{"label": "S", "data": [1, 100], "minBarLength": 20}]},
        "options": {"plugins": {"legend": {"display": false}}, "scales": {"y": {"reverse": true}}}}"#;
    let scene = scene(json);
    let (_, zero_y) = label(&scene, "0");
    let small = rects(&scene)
        .into_iter()
        .filter(|(_, _, w, _)| *w > 20.0)
        .map(|(_, y, _, h)| (y, h))
        .fold((f64::NAN, f64::INFINITY), |acc, bar| {
            if bar.1 < acc.1 { bar } else { acc }
        });
    assert!((small.1 - 20.0).abs() < 1e-6, "{small:?}");
    assert!(
        (small.0 - zero_y).abs() < 8.0,
        "{small:?} vs zero label {zero_y}"
    );
}

#[test]
fn zero_bar_on_a_reversed_edge_grows_as_chart_js() {
    // Chart.js centers a zero bar on the zero pixel and clips what passes the plot edge, so
    // at the right-hand zero of a reversed horizontal scale only half of it shows.
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B"],
          "datasets": [{"label": "S", "data": [0, 100], "minBarLength": 20}]},
        "options": {"indexAxis": "y", "plugins": {"legend": {"display": false}},
          "scales": {"x": {"reverse": true}}}}"#;
    let scene = scene(json);
    let narrowest = rects(&scene)
        .into_iter()
        .filter(|(_, _, _, h)| *h > 20.0)
        .map(|(_, _, w, _)| w)
        .fold(f64::INFINITY, f64::min);
    assert!((narrowest - 10.0).abs() < 1e-6, "{narrowest}");
}

#[test]
fn data_labels_follow_bars_on_a_reversed_vertical_scale() {
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B"], "datasets": [{"label": "S", "data": [13, 17]}]},
        "options": {"plugins": {"legend": {"display": false}, "datalabels": {"display": true, "textAlign": "center"}},
          "scales": {"y": {"reverse": true}}}}"#;
    let scene = scene(json);
    let bars: Vec<_> = rects(&scene)
        .into_iter()
        .filter(|(_, _, w, h)| *w > 20.0 && *h > 20.0)
        .collect();
    assert_eq!(bars.len(), 2, "{bars:?}");
    // Each label is centered on its bar.
    for ((x, y, w, h), value) in bars.iter().zip(["13", "17"]) {
        let (label_x, label_y) = data_label(&scene, value);
        assert!(
            (label_x - (x + w / 2.0)).abs() < 1e-9,
            "{value} label x {label_x}"
        );
        assert!(
            (label_y - (y + h / 2.0)).abs() < 1e-9,
            "{value} label at {label_y}, bar spans {y}..{}",
            y + h
        );
    }
}

#[test]
fn data_labels_follow_bars_on_a_reversed_horizontal_scale() {
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B"], "datasets": [{"label": "S", "data": [3.5, 7.5]}]},
        "options": {"indexAxis": "y", "plugins": {"legend": {"display": false}, "datalabels": {"display": true, "textAlign": "center"}},
          "scales": {"x": {"reverse": true, "max": 10}}}}"#;
    let scene = scene(json);
    let bars: Vec<_> = rects(&scene)
        .into_iter()
        .filter(|(_, _, w, h)| *w > 20.0 && *h > 20.0)
        .collect();
    assert_eq!(bars.len(), 2, "{bars:?}");
    for ((x, y, w, h), value) in bars.iter().zip(["3.5", "7.5"]) {
        let (label_x, label_y) = data_label(&scene, value);
        assert!(
            (label_x - (x + w / 2.0)).abs() < 1e-9,
            "{value} label at {label_x}, bar spans {x}..{}",
            x + w
        );
        assert!(
            (label_y - (y + h / 2.0)).abs() < 1e-9,
            "{value} label y {label_y}"
        );
    }
}

#[test]
fn data_labels_follow_mixed_bars_on_a_reversed_vertical_scale() {
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B"], "datasets": [
          {"label": "S", "data": [13, 17]},
          {"label": "L", "type": "line", "data": [5, 6]}]},
        "options": {"plugins": {"legend": {"display": false}, "datalabels": {"display": true, "textAlign": "center"}},
          "scales": {"y": {"reverse": true}}}}"#;
    let scene = scene(json);
    let bars: Vec<_> = rects(&scene)
        .into_iter()
        .filter(|(_, _, w, h)| *w > 20.0 && *h > 20.0)
        .collect();
    assert_eq!(bars.len(), 2, "{bars:?}");
    for ((x, y, w, h), value) in bars.iter().zip(["13", "17"]) {
        let (label_x, label_y) = data_label(&scene, value);
        assert!(
            (label_x - (x + w / 2.0)).abs() < 1e-9,
            "{value} label x {label_x}"
        );
        assert!(
            (label_y - (y + h / 2.0)).abs() < 1e-9,
            "{value} label at {label_y}, bar spans {y}..{}",
            y + h
        );
    }
}

#[test]
fn reversed_scatter_x_keeps_the_wide_maximum_label_on_the_canvas() {
    let json = r#"{"type": "scatter", "data": {"datasets": [{"label": "P",
          "data": [{"x": 0, "y": 1}, {"x": 1000000, "y": 2}]}]},
        "options": {"plugins": {"legend": {"display": false}},
          "scales": {"x": {"reverse": true, "max": 1000000}, "y": {"ticks": {"display": false}}}}}"#;
    let scene = scene(json);
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let (x, size) = scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x, size, content, ..
            } if content == "1,000,000" => Some((*x, *size)),
            _ => None,
        })
        .expect("maximum tick label");
    let half = f64::from(measurer.width("1,000,000", size as f32)) / 2.0;
    assert!(x - half >= 0.0, "label centre {x}, half width {half}");
}

#[test]
fn reversed_horizontal_value_scale_keeps_the_wide_minimum_label_on_the_canvas() {
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B"], "datasets": [{"label": "S", "data": [-1000000, 0]}]},
        "options": {"indexAxis": "y", "plugins": {"legend": {"display": false}},
          "scales": {"x": {"reverse": true}}}}"#;
    let scene = scene(json);
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let (x, size) = scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x, size, content, ..
            } if content == "-1,000,000" => Some((*x, *size)),
            _ => None,
        })
        .expect("minimum tick label");
    let half = f64::from(measurer.width("-1,000,000", size as f32)) / 2.0;
    assert!(
        x + half <= scene.width,
        "label centre {x}, half width {half}, canvas {}",
        scene.width
    );
}

#[test]
fn zero_bar_label_follows_its_min_bar_length_direction_on_a_reversed_scale() {
    // Chart.js grows a zero bar the `barSign` way (up when the scale starts at 0), even
    // on a reversed scale; an `end` anchor puts the label on the bar's top edge (the
    // plugin's bar segment runs bottom to top whatever the scale direction).
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B"],
          "datasets": [{"label": "S", "data": [0, 3], "minBarLength": 20}]},
        "options": {"plugins": {"legend": {"display": false},
            "datalabels": {"display": true, "textAlign": "center", "anchor": "end", "align": "end"}},
          "scales": {"y": {"min": 0, "max": 10, "reverse": true}}}}"#;
    let scene = scene(json);
    let (bx, by, bw, bh) = rects(&scene)
        .into_iter()
        // The stretched zero bar is clamped to 10px at the plot edge; the 3 bar is far taller.
        .find(|(_, _, w, h)| *w > 20.0 && *h > 0.0 && *h < 20.0)
        .expect("zero bar");
    let cx = bx + bw / 2.0;
    let (label_x, label_y) = data_label(&scene, "0");
    assert!(
        (label_x - cx).abs() < 1e-6,
        "label x {label_x}, bar center {cx}"
    );
    assert!(
        label_y < by,
        "label at {label_y}, bar spans {by}..{}",
        by + bh
    );
}

#[test]
fn annotations_follow_a_reversed_category_scale() {
    // An annotation at category "A" lands where the reversed scale draws "A".
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B", "C"],
          "datasets": [{"label": "S", "data": [1, 2, 3]}]},
        "options": {"plugins": {"legend": {"display": false}, "annotation": {"annotations": {
          "l": {"type": "line", "xMin": "A", "xMax": "A", "borderWidth": 7}}}},
          "scales": {"x": {"reverse": true}}}}"#;
    let scene = scene(json);
    let svg = fulgur_chart::render::render_chart(&chartjs::parse(json, true).unwrap());
    let tag = svg
        .split("<line ")
        .find(|tag| tag[..tag.find('>').unwrap()].contains(r#"stroke-width="7""#))
        .expect("annotation line");
    let start = tag.find(r#"x1=""#).unwrap() + 4;
    let x: f64 = tag[start..start + tag[start..].find('"').unwrap()]
        .parse()
        .unwrap();
    assert!((x - label(&scene, "A").0).abs() < 0.5, "{x}");
}

#[test]
fn inner_aligned_labels_of_a_reversed_x_scale_stay_inside_the_plot() {
    // Chart.js aligns the rightmost label to its end and the leftmost to its start, so on a
    // reversed scale the first label ends at its tick and the last one starts at its tick.
    let json = r#"{"type": "bar", "data": {"labels": ["first", "b", "last"],
          "datasets": [{"label": "S", "data": [1, 2, 3]}]},
        "options": {"plugins": {"legend": {"display": false}},
          "scales": {"x": {"reverse": true, "ticks": {"align": "inner"}}}}}"#;
    let scene = scene(json);
    let anchor = |content: &str| {
        scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Text {
                    anchor, content: c, ..
                } if c == content => Some(*anchor),
                _ => None,
            })
            .unwrap()
    };
    use fulgur_chart::scene::Anchor;
    assert_eq!(anchor("first"), Anchor::End);
    assert_eq!(anchor("last"), Anchor::Start);
    assert_eq!(anchor("b"), Anchor::Middle);
}

#[test]
fn a_reversed_x_scale_rejects_datasets_on_an_extra_x_scale() {
    // An extra x scale is not reversed, so its datasets cannot share the reversed scale's
    // positions: strict mode rejects them.
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B"],
          "datasets": [{"label": "S", "data": [1, 2]}, {"label": "T", "data": [2, 1], "xAxisID": "x2"}]},
        "options": {"scales": {"x": {"reverse": true}, "x2": {}}}}"#;
    let error = chartjs::parse(json, true).unwrap_err();
    assert!(error.contains("xAxisID `x2`"), "{error}");
}
