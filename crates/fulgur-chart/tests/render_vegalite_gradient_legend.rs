//! Default colors and gradient legends of numeric and ordinal Vega-Lite color fields.
//! Expected colors and offsets were read off the SVG Vega 6 renders for the same specs.

mod support;

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;
use fulgur_chart::render::render_chart;
use fulgur_chart::scene::{Anchor, GradientRect, Prim, Scene};
use fulgur_chart::text::TextMeasurer;

const CELLS: &str = r#"{"x":"A","y":"r","q":4},{"x":"B","y":"r","q":18},{"x":"C","y":"r","q":31},{"x":"A","y":"s","q":12},{"x":"B","y":"s","q":27},{"x":"C","y":"s","q":9}"#;

fn parse(json: &str) -> ChartSpec {
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn chart(rows: &str, mark: &str, color: &str, size: &str) -> ChartSpec {
    parse(&format!(
        r#"{{"data":{{"values":[{rows}]}},"mark":"{mark}"{size},"encoding":{{
            "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"nominal"}},
            "color":{{"field":"q",{color}}}}}}}"#
    ))
}

/// The scene without the group that places the view, in the chart's own coordinates.
fn scene(spec: &ChartSpec) -> Scene {
    support::build_chart(spec, &TextMeasurer::new(DEFAULT_FONT).unwrap()).unwrap()
}

/// Where that group puts the chart on the image.
fn offset(spec: &ChartSpec) -> (f64, f64) {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene(spec, &measurer);
    let placed = scene.items.iter().find_map(|item| match item {
        Prim::Group {
            translate_x,
            translate_y,
            ..
        } => Some((*translate_x, *translate_y)),
        _ => None,
    });
    placed.expect("the view is placed by a group")
}

/// The bar and the labels relative to its top left corner.
fn legend(scene: &Scene) -> (GradientRect, Vec<(f64, f64, Anchor, String)>) {
    let drawn = scene.items.iter().enumerate();
    let (index, bar) = drawn
        .filter_map(|(index, item)| match item {
            Prim::GradientRect(bar) => Some((index, (**bar).clone())),
            _ => None,
        })
        .next()
        .expect("a gradient");
    let round = |value: f64| (value * 100.0).round() / 100.0;
    // The axes, drawn before the legend, use the same font size.
    let labels = scene.items[index..]
        .iter()
        .filter_map(|item| match item {
            Prim::Text {
                x,
                y,
                size: 10.0,
                anchor,
                content,
                ..
            } => Some((round(x - bar.x), round(y - bar.y), *anchor, content.clone())),
            _ => None,
        })
        .collect();
    (bar, labels)
}

fn label(x: f64, y: f64, anchor: Anchor, text: &str) -> (f64, f64, Anchor, String) {
    (x, y, anchor, text.to_string())
}

const NUMBER: &str = r#""type":"quantitative""#;

#[test]
fn a_heatmap_shows_its_color_scale_as_a_bar() {
    let (bar, labels) = legend(&scene(&chart(CELLS, "rect", NUMBER, "")));
    assert!(bar.vertical);
    // At least 64 px beside a 40 px high view.
    assert_eq!((bar.w, bar.h), (16.0, 64.0));
    assert_eq!(
        labels,
        [
            label(18.0, 52.78, Anchor::Start, "10"),
            label(18.0, 29.07, Anchor::Start, "20"),
            label(18.0, 5.37, Anchor::Start, "30"),
        ]
    );
}

#[test]
fn the_bar_grows_with_the_view_up_to_200_px() {
    let size = r#","width":200,"height":300"#;
    let (bar, labels) = legend(&scene(&chart(CELLS, "rect", NUMBER, size)));
    assert_eq!(bar.h, 200.0);
    let texts: Vec<_> = labels.iter().map(|label| label.3.as_str()).collect();
    assert_eq!(texts, ["5", "10", "15", "20", "25", "30"]);
    assert_eq!(labels[0].1, 195.59);
}

#[test]
fn labels_at_the_ends_stay_inside_the_bar() {
    // Two ticks or fewer: the ends of the domain are labeled instead.
    let rows = r#"{"x":"A","y":"r","q":11},{"x":"B","y":"r","q":19}"#;
    let (_, labels) = legend(&scene(&chart(rows, "rect", NUMBER, "")));
    let ends = [
        label(18.0, 62.0, Anchor::Start, "11"),
        label(18.0, 8.0, Anchor::Start, "19"),
    ];
    let texts: Vec<_> = labels.iter().map(|label| label.3.as_str()).collect();
    if texts.len() == 2 {
        assert_eq!(labels, ends);
    } else {
        panic!("{texts:?}");
    }

    let rows = r#"{"x":"A","y":"r","q":4}"#;
    let (_, labels) = legend(&scene(&chart(rows, "rect", NUMBER, "")));
    assert_eq!(labels, [label(18.0, 35.0, Anchor::Start, "4.000000")]);
}

#[test]
fn cells_and_marks_take_the_default_schemes() {
    let fills = |mark: &str, color: &str, expected: &[&str]| {
        let svg = render_chart(&chart(CELLS, mark, color, ""));
        for fill in expected {
            assert!(svg.contains(&format!(r#"fill="{fill}""#)), "{fill}: {svg}");
        }
    };
    fills("rect", NUMBER, &["#eff9bd", "#1c3185"]);
    fills("circle", NUMBER, &["#cfe1f2", "#0a4a90"]);
    fills(
        "rect",
        r#""type":"ordinal""#,
        &[
            "#b5d4e9", "#93c3df", "#6daed5", "#4b97c9", "#2f7ebb", "#1864aa",
        ],
    );
    fills("rect", r#""type":"nominal""#, &["#4c78a8", "#f58518"]);
}

#[test]
fn legends_above_the_view_lie_flat() {
    let color = r#""type":"quantitative","legend":{"orient":"top"}"#;
    let (bar, labels) = legend(&scene(&chart(CELLS, "circle", color, "")));
    assert!(!bar.vertical);
    assert_eq!((bar.w, bar.h), (100.0, 16.0));
    assert_eq!(
        labels,
        [
            label(22.22, 26.0, Anchor::Middle, "10"),
            label(59.26, 26.0, Anchor::Middle, "20"),
            label(96.3, 26.0, Anchor::Middle, "30"),
        ]
    );
}

#[test]
fn layers_and_concats_share_one_bar() {
    let rect = r#"{"mark":"rect","encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"nominal"},"color":{"field":"q","type":"quantitative"}}}"#;
    let other = rect.replace(r#""field":"q""#, r#""field":"p""#);
    for (operator, views) in [("hconcat", [rect, rect]), ("layer", [rect, rect])] {
        let views = views.join(",");
        let spec = parse(&format!(
            r#"{{"data":{{"values":[{CELLS}]}},"{operator}":[{views}]}}"#
        ));
        assert_eq!(render_chart(&spec).matches("<linearGradient").count(), 1);
    }
    // The bar covers the domain of both views.
    let spec = parse(&format!(
        r#"{{"hconcat":[{},{}]}}"#,
        rect.replacen('{', &format!(r#"{{"data":{{"values":[{CELLS}]}},"#), 1),
        other.replacen('{', r#"{"data":{"values":[{"x":"A","y":"r","p":100}]},"#, 1),
    ));
    let svg = render_chart(&spec);
    assert_eq!(svg.matches("<linearGradient").count(), 1);
    assert!(svg.contains(">q, p<") && svg.contains(">100<"), "{svg}");
}

#[test]
fn png_output_draws_the_bar() {
    let spec = chart(CELLS, "rect", NUMBER, "");
    let (mut bar, _) = legend(&scene(&spec));
    let (dx, dy) = offset(&spec);
    bar.x += dx;
    bar.y += dy;
    let png = fulgur_chart::raster_direct::render_chart_to_png_default(&spec, 2.0).unwrap();
    let image = tiny_skia::Pixmap::decode_png(&png).unwrap();
    let pixel = |y: f64| {
        let color = image
            .pixel(((bar.x + 8.0) * 2.0) as u32, (y * 2.0) as u32)
            .unwrap();
        [color.red(), color.green(), color.blue()]
    };
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 8);
    assert!(near(pixel(bar.y + 1.0), [28, 49, 133]));
    assert!(near(pixel(bar.y + 32.0), [69, 180, 194]));
    assert!(near(pixel(bar.y + 63.0), [239, 249, 189]));
}
