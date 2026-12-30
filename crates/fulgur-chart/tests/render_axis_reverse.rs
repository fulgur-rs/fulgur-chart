//! Chart.js scale `reverse`: value scales and scatter / bubble axes run backwards.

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
fn index_scale_reverse_is_strict_error_and_lenient_no_op() {
    let json = r#"{"type": "bar", "data": {"labels": ["A", "B"], "datasets": [{"label": "S", "data": [1, 2]}]},
        "options": {"scales": {"x": {"reverse": true}}}}"#;
    let error = chartjs::parse(json, true).unwrap_err();
    assert!(error.contains("options.scales.x.reverse"), "{error}");
    let spec = chartjs::parse(json, false).unwrap();
    assert!(!spec.x_axis.ticks.reverse);
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    assert!(label(&scene, "A").0 < label(&scene, "B").0);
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
