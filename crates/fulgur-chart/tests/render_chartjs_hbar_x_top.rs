//! Chart.js horizontal bars with the value scale on top (`scales.x.position: "top"`):
//! the x axis box (tick marks, labels, title) sits between the chart title and the
//! chart area. Expected geometry from Chart.js 4.6.2 at 800x400.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn scene(x: &str) -> Scene {
    let json = format!(
        r#"{{"type":"bar",
            "data":{{"labels":["Alpha","Beta","Gamma"],"datasets":[{{"label":"s","data":[12,19,7]}}]}},
            "options":{{"indexAxis":"y","plugins":{{"legend":{{"display":false}},
              "title":{{"display":true,"text":"Top x"}}}},"scales":{{"x":{x}}}}}}}"#
    );
    let spec = chartjs::parse(&json, true).unwrap();
    build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

/// Every primitive, with the translation of the groups around it applied to its y.
fn flat(items: &[Prim], dy: f64, out: &mut Vec<(f64, Prim)>) {
    for prim in items {
        match prim {
            Prim::Group {
                translate_y,
                children,
                ..
            } => flat(children, dy + translate_y, out),
            other => out.push((dy, other.clone())),
        }
    }
}

/// The vertical grid lines' span (the chart area's top and bottom) and the y of each text.
fn geometry(scene: &Scene) -> ((f64, f64), Vec<(String, f64)>) {
    let mut items = Vec::new();
    flat(&scene.items, 0.0, &mut items);
    let mut span = (f64::INFINITY, f64::NEG_INFINITY);
    let mut texts = Vec::new();
    for (dy, prim) in items {
        match prim {
            Prim::Line { x1, x2, y1, y2, .. } if x1 == x2 && y2 - y1 > 100.0 => {
                span = (span.0.min(y1 + dy), span.1.max(y2 + dy));
            }
            Prim::Text { content, y, .. } => texts.push((content, y + dy)),
            Prim::StyledText(text) => texts.push((text.content.clone(), text.y + dy)),
            _ => {}
        }
    }
    (span, texts)
}

#[test]
fn the_x_axis_box_sits_above_the_chart_area() {
    let (span, texts) = geometry(&scene(
        r#"{"position":"top","title":{"display":true,"text":["Value","units"]}}"#,
    ));
    // Chart.js: chartArea top 99.6, bottom 389.8.
    assert!((span.0 - 99.6).abs() < 1.0, "{span:?}");
    assert!((span.1 - 389.8).abs() < 1.0, "{span:?}");
    let y = |content: &str| texts.iter().find(|(text, _)| text == content).unwrap().1;
    // Chart.js draws the labels' middle at 81.4 (the baseline sits 0.35 em lower) and the
    // title lines' middles at 45.6 and 60, below the chart title.
    assert!((y("20") - 81.4 - 0.35 * 12.0).abs() < 0.5, "{texts:?}");
    assert!((y("Value") - 45.6).abs() < 0.5, "{texts:?}");
    assert!((y("units") - 60.0).abs() < 0.5, "{texts:?}");
    assert!(y("Top x") < y("Value"), "{texts:?}");
}

#[test]
fn bottom_stays_the_default() {
    let (top, _) = geometry(&scene(r#"{"position":"top"}"#));
    let (bottom, _) = geometry(&scene("{}"));
    assert!(top.0 > bottom.0 && top.1 > bottom.1, "{top:?} {bottom:?}");
}
