//! Chart.js `ticks.align`: horizontal-axis labels start at, end at, or (for `inner`) stay
//! inside their edge ticks, and vertical-axis labels hang below or stand on their ticks.
//! The expected alignment follows Chart.js 4.6.2 (`_getXAxisLabelAlignment`,
//! `_computeLabelItems`, `_calculatePadding`) on the same specs.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Anchor, Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn scene(json: &str) -> Scene {
    let spec = chartjs::parse(json, true).unwrap();
    build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

fn line(align: &str) -> Scene {
    scene(&line_json(align))
}

fn line_json(align: &str) -> String {
    format!(
        r#"{{"type":"line","width":800,"height":450,
            "data":{{"labels":["January","Feb","Mar","Apr","May","Jun","December"],
              "datasets":[{{"label":"A","data":[10,-20,35,60,-5,80,40]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{
              "x":{{"ticks":{{"align":"{align}"}}}},"y":{{"ticks":{{"align":"{align}"}}}}}}}}}}"#
    )
}

/// `(x, y, anchor)` of the text labelled `content`.
fn label(scene: &Scene, content: &str) -> (f64, f64, Anchor) {
    scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x,
                y,
                anchor,
                content: text,
                ..
            } if text == content => Some((*x, *y, *anchor)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no label {content}"))
}

fn anchors(scene: &Scene) -> Vec<Anchor> {
    ["January", "Feb", "December"]
        .iter()
        .map(|content| label(scene, content).2)
        .collect()
}

#[test]
fn x_labels_follow_align() {
    use Anchor::*;
    assert_eq!(anchors(&line("center")), [Middle, Middle, Middle]);
    assert_eq!(anchors(&line("start")), [Start, Start, Start]);
    assert_eq!(anchors(&line("end")), [End, End, End]);
    // Chart.js `inner`: the first label starts and the last one ends at its tick.
    assert_eq!(anchors(&line("inner")), [Start, Middle, End]);
}

#[test]
fn edge_labels_only_claim_the_room_they_reach_into() {
    // Chart.js `_calculatePadding`: `start` labels need room right of the last tick
    // only, `end` labels left of the first tick only, `inner` labels neither.
    let (center_first, _, _) = label(&line("center"), "January");
    let (center_last, _, _) = label(&line("center"), "December");
    let (start_first, _, _) = label(&line("start"), "January");
    let (start_last, _, _) = label(&line("start"), "December");
    let (end_first, _, _) = label(&line("end"), "January");
    let (end_last, _, _) = label(&line("end"), "December");
    let (inner_first, _, _) = label(&line("inner"), "January");
    let (inner_last, _, _) = label(&line("inner"), "December");
    assert!(start_first <= center_first + 1e-9 && start_last < center_last);
    assert!(end_first > center_first && end_last > center_last);
    assert!(inner_first <= center_first + 1e-9 && inner_last > center_last);
    // The last `end` label ends at its tick, which keeps only the tick padding (3px) and
    // the points' auto padding (5px, the wider) from the right edge (Chart.js 795).
    assert!((end_last - (800.0 - 5.0)).abs() < 1.0, "{end_last}");
}

#[test]
fn y_labels_hang_below_or_stand_on_their_ticks() {
    // Same tick positions with `center` and `start` (a top legend and the x band hold
    // the end labels): `start` moves the baseline half an em down, `end` half up.
    let with_legend = |align: &str| {
        scene(&line_json(align).replace(
            r#""legend":{"display":false}"#,
            r#""legend":{"display":true}"#,
        ))
    };
    let (_, center, _) = label(&with_legend("center"), "0");
    let (_, start, _) = label(&with_legend("start"), "0");
    assert!(
        (start - center - 6.0).abs() < 1e-6,
        "start {start} center {center}"
    );
    // `end` labels stand on their ticks: the top one needs room above the plot, so
    // the plot shrinks a little and the ticks move.
    let (_, end_top, _) = label(&line("end"), "80");
    let (_, center_top, _) = label(&line("center"), "80");
    assert!(
        end_top > center_top - 6.0 + 1e-6,
        "end {end_top} center {center_top}"
    );
    assert!(
        end_top - 12.0 * 0.7 >= 0.0,
        "the top label stays on the canvas"
    );
}

#[test]
fn scatter_value_labels_follow_align() {
    let scene = scene(
        r#"{"type":"scatter","width":800,"height":450,
            "data":{"datasets":[{"label":"A","data":[{"x":0,"y":1},{"x":100,"y":5}]}]},
            "options":{"plugins":{"legend":{"display":false}},
              "scales":{"x":{"ticks":{"align":"inner"}}}}}"#,
    );
    assert_eq!(label(&scene, "0").2, Anchor::Start);
    assert_eq!(label(&scene, "50").2, Anchor::Middle);
    let (x, _, anchor) = label(&scene, "100");
    assert_eq!(anchor, Anchor::End);
    // The last label ends at its tick, so the plot runs to the points' auto padding
    // (radius 3 grown to the hover radius 4, plus the 1px border).
    assert!((x - (800.0 - 5.0)).abs() < 1e-6, "{x}");
}

#[test]
fn horizontal_bar_value_labels_follow_align() {
    let scene = scene(
        r#"{"type":"bar","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[3,5]}]},
            "options":{"indexAxis":"y","plugins":{"legend":{"display":false}},
              "scales":{"x":{"ticks":{"align":"end"}}}}}"#,
    );
    assert_eq!(label(&scene, "5.0").2, Anchor::End);
    assert_eq!(label(&scene, "0").2, Anchor::End);
}

#[test]
fn unknown_align_is_rejected() {
    let json = r#"{"type":"line","data":{"labels":["a"],"datasets":[{"data":[1]}]},
        "options":{"scales":{"x":{"ticks":{"align":"middle"}}}}}"#;
    assert!(chartjs::parse(json, true).is_err());
}

fn time_line(align: &str, plot_area: bool) -> Scene {
    time_line_formatted(align, plot_area, "%Y-%m-%d")
}

fn time_line_formatted(align: &str, plot_area: bool, format: &str) -> Scene {
    let json = format!(
        r#"{{"type":"line","width":800,"height":450,
            "data":{{"labels":["2024-01-01","2024-02-01"],"datasets":[{{"label":"A","data":[1,2]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"x":{{"type":"time",
              "time":{{"unit":"month","displayFormats":{{"month":"{format}"}}}},
              "ticks":{{"align":"{align}"}}}}}}}}}}"#
    );
    let mut spec = chartjs::parse(&json, true).unwrap();
    if plot_area {
        spec.size_mode = fulgur_chart::ir::SizeMode::PlotArea;
    }
    build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

#[test]
fn time_axis_edge_labels_stay_in_the_scene_for_every_align() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for plot_area in [false, true] {
        for align in ["center", "start", "end", "inner"] {
            let scene = time_line(align, plot_area);
            for content in ["2024-01-01", "2024-02-01"] {
                let (x, _, anchor) = label(&scene, content);
                let width = measurer.width(content, 12.0) as f64;
                let left = match anchor {
                    Anchor::Start => x,
                    Anchor::Middle => x - width / 2.0,
                    Anchor::End => x - width,
                };
                assert!(
                    left >= -1e-6 && left + width <= scene.width + 1e-6,
                    "{align} (plot area {plot_area}): {content} spans {left}..{} of {}",
                    left + width,
                    scene.width
                );
            }
        }
    }
}

#[test]
fn time_axis_edge_room_follows_the_formatted_tick_labels() {
    // A display format longer than the input labels: the edge room comes from the
    // labels actually drawn.
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let content = "2024-02-01 00:00:00";
    for align in ["center", "start"] {
        let scene = time_line_formatted(align, false, "%Y-%m-%d %H:%M:%S");
        let (x, _, anchor) = label(&scene, content);
        let width = measurer.width(content, 12.0) as f64;
        let right = match anchor {
            Anchor::Start => x + width,
            Anchor::Middle => x + width / 2.0,
            Anchor::End => x,
        };
        assert!(right <= scene.width + 1e-6, "{align}: ends at {right}");
    }
}

#[test]
fn time_axis_edge_room_follows_the_ticks_drawn_over_the_narrower_plot() {
    // Wide y labels narrow the plot; the ticks drawn over it may pick a coarser unit with
    // a longer display format than ticks laid out over the whole canvas would.
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for end in [
        "2024-02-15",
        "2024-03-01",
        "2024-04-01",
        "2024-05-01",
        "2024-06-01",
    ] {
        for y in ["2", "2000000000000000"] {
            for width in [300, 400, 500] {
                let json = format!(
                    r#"{{"type":"line","width":{width},"height":300,
                        "data":{{"labels":["2024-01-01","{end}"],
                          "datasets":[{{"label":"A","data":[1,{y}]}}]}},
                        "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{
                          "x":{{"type":"time","time":{{"displayFormats":{{
                            "day":"%d","week":"%d","month":"%Y-%m-%d %H:%M:%S"}}}}}}}}}}}}"#
                );
                let scene = scene(&json);
                for prim in &scene.items {
                    let Prim::Text {
                        x,
                        anchor,
                        content,
                        rotate_deg,
                        ..
                    } = prim
                    else {
                        continue;
                    };
                    if !content.starts_with("2024-") && content.len() != 2 {
                        continue;
                    }
                    // A turned label spans its width times the cosine across the axis.
                    let cos = rotate_deg.unwrap_or(0.0).to_radians().cos();
                    let w = measurer.width(content, 12.0) as f64 * cos;
                    let left = match anchor {
                        Anchor::Start => *x,
                        Anchor::Middle => x - w / 2.0,
                        Anchor::End => x - w,
                    };
                    assert!(
                        left >= -1e-6 && left + w <= scene.width + 1e-6,
                        "{end} y {y} width {width}: {content} spans {left}..{}",
                        left + w
                    );
                }
            }
        }
    }
}
