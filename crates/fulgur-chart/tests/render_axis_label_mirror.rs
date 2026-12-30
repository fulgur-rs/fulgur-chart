//! Chart.js vertical-axis tick label placement: `ticks.mirror` and `ticks.crossAlign`.
//! The expected positions follow Chart.js 4.6.2 (`_getYAxisLabelAlignment`, `fit`) on
//! the same specs: offsets from the axis line, text alignment and the room the band keeps.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Anchor, Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn scene(json: &str) -> Scene {
    let spec = chartjs::parse(json, true).unwrap();
    build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

fn width(text: &str) -> f64 {
    TextMeasurer::new(DEFAULT_FONT).unwrap().width(text, 12.0) as f64
}

/// A line chart with a left `y` and a right `y1` axis, both with the given `ticks`.
fn two_axes(ticks: &str) -> Scene {
    scene(&format!(
        r#"{{"type":"line","width":800,"height":450,
            "data":{{"labels":["Jan","Feb","Mar"],"datasets":[
              {{"label":"A","data":[10,-20,80],"yAxisID":"y"}},
              {{"label":"B","data":[300,5000,-100],"yAxisID":"y1"}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{
              "y":{{"position":"left","ticks":{ticks}}},
              "y1":{{"position":"right","ticks":{ticks}}}}}}}}}"#
    ))
}

/// A line chart with one left axis.
fn one_axis(ticks: &str) -> Scene {
    scene(&format!(
        r#"{{"type":"line","width":800,"height":450,
            "data":{{"labels":["Jan","Feb","Mar"],"datasets":[{{"label":"A","data":[10,-20,80]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"y":{{"ticks":{ticks}}}}}}}}}"#
    ))
}

/// Left and right edges of the plot, from the horizontal grid lines.
fn plot_edges(scene: &Scene) -> (f64, f64) {
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Line { x1, y1, x2, y2, .. } if y1 == y2 && x2 - x1 > 100.0 => Some((*x1, *x2)),
            _ => None,
        })
        .next()
        .expect("a horizontal grid line")
}

/// `(x, anchor)` of the text labelled `content`.
fn label(scene: &Scene, content: &str) -> (f64, Anchor) {
    scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x,
                anchor,
                content: text,
                ..
            } if text == content => Some((*x, *anchor)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no label {content}"))
}

#[test]
fn mirrored_labels_sit_inside_the_plot() {
    let scene = two_axes(r#"{"mirror":true}"#);
    let (left, right) = plot_edges(&scene);
    // Chart.js: left labels start `padding` right of the axis line; right labels end
    // `padding` right of theirs (both add the padding rightwards).
    let (x, anchor) = label(&scene, "-20");
    assert_eq!(anchor, Anchor::Start);
    assert!(
        (x - (left + 3.0)).abs() < 1e-9,
        "left label x {x}, plot {left}"
    );
    let (x, anchor) = label(&scene, "5,000");
    assert_eq!(anchor, Anchor::End);
    assert!(
        (x - (right + 3.0)).abs() < 1e-9,
        "right label x {x}, plot {right}"
    );
}

#[test]
fn mirrored_axes_keep_only_tick_marks_and_padding() {
    // Chart.js `fit`: a mirrored band is tickLength (8) + 2 × padding (3) = 14 wide, so
    // the plot grows by the widest label on each side.
    let (left, right) = plot_edges(&two_axes(r#"{"mirror":true}"#));
    let (plain_left, plain_right) = plot_edges(&two_axes("{}"));
    assert!((left - 14.0).abs() < 1e-6, "plot left {left}");
    assert!((plain_left - left - width("-20")).abs() < 1e-6);
    assert!((right - plain_right - width("-1,000")).abs() < 1e-6);
}

#[test]
fn mirrored_labels_line_up_across_the_widest_label() {
    let widest = width("-20");
    let scene = two_axes(r#"{"mirror":true,"crossAlign":"center"}"#);
    let (left, right) = plot_edges(&scene);
    let (x, anchor) = label(&scene, "0");
    assert_eq!(anchor, Anchor::Middle);
    assert!((x - (left + 3.0 + widest / 2.0)).abs() < 1e-6);
    let widest_right = width("-1,000");
    let (x, anchor) = label(&scene, "5,000");
    assert_eq!(anchor, Anchor::Middle);
    assert!((x - (right + 3.0 - widest_right / 2.0)).abs() < 1e-6);

    let scene = two_axes(r#"{"mirror":true,"crossAlign":"far"}"#);
    let (left, right) = plot_edges(&scene);
    let (x, anchor) = label(&scene, "0");
    assert_eq!(anchor, Anchor::End);
    assert!((x - (left + 3.0 + widest)).abs() < 1e-6);
    let (x, anchor) = label(&scene, "5,000");
    assert_eq!(anchor, Anchor::Start);
    assert!((x - (right + 3.0 - widest_right)).abs() < 1e-6);
}

#[test]
fn cross_align_centres_or_pushes_labels_to_the_far_band_edge() {
    let widest = width("-20");
    let scene = one_axis(r#"{"crossAlign":"center"}"#);
    let (left, _) = plot_edges(&scene);
    let (x, anchor) = label(&scene, "0");
    assert_eq!(anchor, Anchor::Middle);
    // Tick marks (8) and padding (3), then half the widest label.
    assert!((x - (left - 11.0 - widest / 2.0)).abs() < 1e-6);

    // `far` aligns the labels' left edges with the band's left edge.
    let scene = one_axis(r#"{"crossAlign":"far"}"#);
    let (left, _) = plot_edges(&scene);
    let (x, anchor) = label(&scene, "0");
    assert_eq!(anchor, Anchor::Start);
    assert!((x - (left - 14.0 - widest)).abs() < 1e-6);
}

#[test]
fn right_axis_far_labels_end_at_the_band_edge() {
    let scene = two_axes(r#"{"crossAlign":"far"}"#);
    let (_, right) = plot_edges(&scene);
    let (x, anchor) = label(&scene, "5,000");
    assert_eq!(anchor, Anchor::End);
    assert!((x - (right + 14.0 + width("-1,000"))).abs() < 1e-6);
}

#[test]
fn horizontal_bar_category_labels_mirror() {
    let scene = scene(
        r#"{"type":"bar","width":800,"height":450,
            "data":{"labels":["Alpha","Gamma long"],"datasets":[{"label":"A","data":[3,5]}]},
            "options":{"indexAxis":"y","plugins":{"legend":{"display":false}},
              "scales":{"y":{"ticks":{"mirror":true}}}}}"#,
    );
    let (x, anchor) = label(&scene, "Gamma long");
    assert_eq!(anchor, Anchor::Start);
    // The band keeps 14px from the canvas edge (Chart.js keeps no outer padding).
    assert!((x - (14.0 + 3.0)).abs() < 1e-6, "x {x}");
}

#[test]
fn scatter_value_labels_cross_align() {
    let scene = scene(
        r#"{"type":"scatter","width":800,"height":450,
            "data":{"datasets":[{"label":"A","data":[{"x":1,"y":100},{"x":5,"y":900}]}]},
            "options":{"plugins":{"legend":{"display":false}},
              "scales":{"y":{"ticks":{"mirror":true}}}}}"#,
    );
    let (left, _) = plot_edges(&scene);
    let (x, anchor) = label(&scene, "500");
    assert_eq!(anchor, Anchor::Start);
    assert!((x - (left + 3.0)).abs() < 1e-6);
    assert!((left - 14.0).abs() < 1e-6, "plot left {left}");
}

#[test]
fn unknown_cross_align_is_rejected() {
    let json = r#"{"type":"line","data":{"labels":["a"],"datasets":[{"data":[1]}]},
        "options":{"scales":{"y":{"ticks":{"crossAlign":"middle"}}}}}"#;
    assert!(chartjs::parse(json, true).is_err());
}

/// A bar chart (800x400) with the given `scales.x` options.
fn x_axis(x: &str) -> Scene {
    scene(&format!(
        r#"{{"type":"bar","data":{{"labels":["Alpha","Beta","Gamma"],
            "datasets":[{{"label":"A","data":[3,7,5]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"x":{x}}}}}}}"#
    ))
}

/// Top and bottom of the plot: the outermost horizontal grid lines (the value scale's
/// first and last ticks sit on the plot edges).
fn plot_rows(scene: &Scene) -> (f64, f64) {
    let ys: Vec<f64> = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Line { x1, y1, x2, y2, .. } if y1 == y2 && x2 - x1 > 100.0 => Some(*y1),
            _ => None,
        })
        .collect();
    assert!(!ys.is_empty(), "no horizontal grid line");
    (
        ys.iter().copied().fold(f64::INFINITY, f64::min),
        ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    )
}

/// The middle of the label line of `content` (its baseline less 0.35 em).
fn label_middle(scene: &Scene, content: &str) -> f64 {
    scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                y, content: text, ..
            } if text == content => Some(*y - 12.0 * 0.35),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no label {content}"))
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn x_labels_hang_below_the_axis_by_default() {
    // Chart.js 4.6.2: the label line's middle sits tick (8) + padding (3) + half a line
    // (7.2) below the axis.
    let scene = x_axis("{}");
    let (_, bottom) = plot_rows(&scene);
    assert!(close(label_middle(&scene, "Alpha"), bottom + 18.2));
}

#[test]
fn mirrored_x_labels_sit_inside_the_plot_and_free_their_band() {
    // Chart.js 4.6.2: the band keeps only tick marks and twice the padding (14), and the
    // label middle sits padding + half a line (10.2) above the axis.
    let plain = x_axis("{}");
    let mirrored = x_axis(r#"{"ticks":{"mirror":true}}"#);
    let (_, plain_bottom) = plot_rows(&plain);
    let (_, bottom) = plot_rows(&mirrored);
    assert!(
        close(bottom - plain_bottom, 14.4),
        "{plain_bottom} → {bottom}"
    );
    assert!(close(label_middle(&mirrored, "Alpha"), bottom - 10.2));
}

#[test]
fn x_cross_align_center_and_far_lift_flat_labels_by_half_a_line() {
    // Chart.js 4.6.2: `textOffset` is 0 instead of half a line for single-line labels.
    for cross in ["center", "far"] {
        let scene = x_axis(&format!(r#"{{"ticks":{{"crossAlign":"{cross}"}}}}"#));
        let (_, bottom) = plot_rows(&scene);
        assert!(
            close(label_middle(&scene, "Alpha"), bottom + 11.0),
            "{cross}"
        );
    }
}

#[test]
fn a_top_x_axis_mirrors_and_cross_aligns_downwards() {
    // Chart.js 4.6.2 with `position: "top"`: mirrored labels hang padding + half a line
    // below the axis inside the plot; `crossAlign: "center"` centres them tick + padding
    // above it.
    let mirrored = x_axis(r#"{"position":"top","ticks":{"mirror":true}}"#);
    let (top, _) = plot_rows(&mirrored);
    assert!(close(label_middle(&mirrored, "Alpha"), top + 10.2));
    let centred = x_axis(r#"{"position":"top","ticks":{"crossAlign":"center"}}"#);
    let (top, _) = plot_rows(&centred);
    assert!(close(label_middle(&centred, "Alpha"), top - 11.0));
}
