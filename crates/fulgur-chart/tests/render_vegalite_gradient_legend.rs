//! Default colors and gradient legends of numeric and ordinal Vega-Lite color fields.
//! Expected colors and offsets were read off the SVG Vega 6 renders for the same specs.

#![cfg(feature = "vegalite")]

use crate::support;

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
    // As text: a bar that is absent is NaN, which never equals itself.
    assert_eq!(format!("{lenient:?}"), format!("{strict:?}"));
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

#[test]
fn labels_of_whole_steps_are_grouped_and_use_a_minus_sign() {
    let labels = |rows: &str| -> Vec<String> {
        let spec = chart(rows, "circle", NUMBER, r#","height":200"#);
        let labels = legend(&scene(&spec)).1;
        labels.into_iter().map(|label| label.3).collect()
    };
    assert_eq!(
        labels(r#"{"x":"A","y":"r","q":-5},{"x":"B","y":"r","q":10}"#),
        ["\u{2212}5", "0", "5", "10"]
    );
    assert_eq!(
        labels(r#"{"x":"A","y":"r","q":12340},{"x":"B","y":"r","q":12346}"#)[0],
        "12,340"
    );
    // Vega does not shorten the labels of a gradient.
    assert_eq!(
        labels(r#"{"x":"A","y":"r","q":1e17},{"x":"B","y":"r","q":9e17}"#)[0],
        "200,000,000,000,000,000"
    );
}

#[test]
fn a_descending_sort_turns_the_colors_around() {
    const DOWN: &str = r#""type":"quantitative","sort":"descending""#;
    for (mark, low, high) in [
        ("rect", "#eff9bd", "#1c3185"),
        ("circle", "#cfe1f2", "#0a4a90"),
    ] {
        let (up, down) = (chart(CELLS, mark, NUMBER, ""), chart(CELLS, mark, DOWN, ""));
        let mut stops = legend(&scene(&up)).0.stops;
        stops.reverse();
        assert_eq!(legend(&scene(&down)).0.stops, stops, "{mark}");
        // The marks follow, too: Vega gives the lowest value the last color.
        let fill = |spec: &ChartSpec, value: &str| {
            let svg = render_chart(spec);
            let marks = svg.split("</linearGradient>").last().unwrap();
            assert!(marks.contains(value), "{mark}: {svg}");
            (
                marks.find(&format!(r#"fill="{low}""#)),
                marks.find(&format!(r#"fill="{high}""#)),
            )
        };
        if mark == "rect" {
            let (first, last) = fill(&up, low);
            assert!(first < last);
            let (first, last) = fill(&down, low);
            assert!(first > last);
        } else {
            let color = |name: &str| {
                let series = down.series.iter().find(|series| series.name == name);
                let color = series.unwrap().fill[0];
                (color.r, color.g, color.b)
            };
            assert_eq!(color("4"), (0x0a, 0x4a, 0x90));
            assert_eq!(color("31"), (0xcf, 0xe1, 0xf2));
        }
    }
}

/// Two views of `CELLS` with these marks and color channels.
fn views(operator: &str, views: [(&str, &str); 2]) -> ChartSpec {
    let views = views.map(|(mark, color)| {
        format!(
            r#"{{"mark":{mark},"encoding":{{"x":{{"field":"x","type":"nominal"}},"y":{{"field":"q","type":"quantitative"}},"color":{{"field":"q",{color}}}}}}}"#
        )
    });
    parse(&format!(
        r#"{{"data":{{"values":[{CELLS}]}},"{operator}":[{}]}}"#,
        views.join(",")
    ))
}

fn root_legends(spec: &ChartSpec) -> &[fulgur_chart::ir::VegaLegend] {
    let fulgur_chart::ir::ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition root expected")
    };
    &root.legends().legends
}

#[test]
fn a_shared_bar_has_the_first_opacity_that_a_view_sets() {
    let faded = r#"{"type":"circle","opacity":0.3}"#;
    for (marks, opacity) in [
        ([r#""bar""#, r#""circle""#], 0.7),
        ([r#""bar""#, faded], 0.3),
        ([r#""circle""#, faded], 0.7),
        ([r#"{"type":"bar","opacity":1}"#, faded], 1.0),
    ] {
        for operator in ["layer", "hconcat"] {
            let spec = views(operator, marks.map(|mark| (mark, NUMBER)));
            let [legend] = root_legends(&spec) else {
                panic!("one legend expected")
            };
            let gradient = legend.gradient.as_ref().unwrap();
            assert_eq!(gradient.opacity, opacity, "{operator} {marks:?}");
        }
    }
}

#[test]
fn a_scale_that_fills_and_outlines_marks_has_symbols() {
    let marks = [r#""point""#, r#""circle""#].map(|mark| (mark, NUMBER));
    let spec = views("layer", marks);
    let [legend] = root_legends(&spec) else {
        panic!("one legend expected")
    };
    assert!(legend.gradient.is_none());
    let labels: Vec<_> = legend
        .entries
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(labels, ["5", "10", "15", "20", "25", "30"]);
    let symbol = &legend.entries[5].symbol;
    let fill = symbol.fill.unwrap();
    assert_eq!((fill.r, fill.g, fill.b, fill.a), (13, 81, 151, 1.0));
    assert_eq!(symbol.stroke, symbol.fill);
}

#[test]
fn views_that_share_a_scale_share_its_colors() {
    let (nominal, ordinal) = (r#""type":"nominal""#, r#""type":"ordinal""#);
    let bar = r#""bar""#;
    for operator in ["layer", "hconcat", "vconcat"] {
        let svg = render_chart(&views(operator, [(bar, nominal), (bar, ordinal)]));
        assert!(
            svg.contains("#4c78a8") && !svg.contains("#b5d4e9"),
            "{operator}"
        );
        let svg = render_chart(&views(operator, [(bar, ordinal), (bar, nominal)]));
        assert!(
            !svg.contains("#4c78a8") && svg.contains("#b5d4e9"),
            "{operator}"
        );
    }
}

#[test]
fn the_legend_of_an_ordinal_box_plot_has_the_colors_of_its_boxes() {
    let spec = parse(&format!(
        r#"{{"data":{{"values":[{CELLS}]}},"mark":"boxplot","encoding":{{
            "x":{{"field":"x","type":"nominal"}},"y":{{"field":"q","type":"quantitative"}},
            "color":{{"field":"x","type":"ordinal"}}}}}}"#
    ));
    let fulgur_chart::ir::ChartKind::VegaBoxPlot(data) = &spec.kind else {
        panic!("box plot expected")
    };
    let hex = |color: fulgur_chart::ir::Color| (color.r, color.g, color.b);
    let boxes: Vec<_> = data.groups.iter().map(|group| hex(group.color)).collect();
    let entries = &spec.legend_options.vega_legends[0].entries;
    let symbols: Vec<_> = entries
        .iter()
        .map(|entry| hex(entry.symbol.fill.unwrap()))
        .collect();
    assert_eq!(symbols, boxes);
    assert_eq!(
        symbols,
        [(0x9c, 0xc8, 0xe2), (0x5b, 0xa3, 0xcf), (0x29, 0x78, 0xb8)]
    );
}

#[test]
fn shapes_keep_their_own_legend_beside_a_gradient() {
    let legends = |color: &str, shape: &str| {
        let spec = parse(&format!(
            r#"{{"data":{{"values":[{{"y":1,"q":3}},{{"y":2,"q":-10}},{{"y":3,"q":2}}]}},"mark":"point","encoding":{{
                "x":{{"field":"y","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}},
                "color":{{"field":"q","type":"quantitative"{color}}},"shape":{{"field":"q","type":"nominal"{shape}}}}}}}"#
        ));
        spec.legend_options.vega_legends
    };
    let both = legends("", "");
    let [bar, shapes] = &both[..] else {
        panic!("two legends expected: {both:?}")
    };
    assert!(bar.gradient.is_some() && shapes.gradient.is_none());
    assert_eq!(shapes.title.as_deref(), Some("q"));
    let labels: Vec<_> = shapes
        .entries
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(labels, ["-10", "2", "3"]);
    let first = &shapes.entries[0].symbol;
    assert!(
        shapes.entries[1..]
            .iter()
            .all(|entry| entry.symbol.shape != first.shape)
    );
    assert_eq!(first.radius, 5.0);
    // `legend` applies to its own channel only.
    let styled = legends("", r#","legend":{"title":"S","orient":"left"}"#);
    assert_eq!(styled[0], *bar);
    assert_eq!(styled[1].title.as_deref(), Some("S"));
    assert_ne!(styled[1].orient, bar.orient);
    assert_eq!(legends("", r#","legend":null"#), std::slice::from_ref(bar));
    assert_eq!(
        legends(r#","legend":null"#, ""),
        std::slice::from_ref(shapes)
    );
}

#[test]
fn a_named_scheme_wins_over_the_default_colors() {
    let legend = |mark: &str, x: &str, color: &str| {
        let json = format!(
            r#"{{"data":{{"values":[{{"d":"2024-01-01","v":1,"c":1}},{{"d":"2024-01-02","v":2,"c":1}},{{"d":"2024-01-01","v":3,"c":2}},{{"d":"2024-01-02","v":4,"c":2}}]}},"mark":"{mark}","encoding":{{
                "x":{{"field":"d","type":"{x}"}},"y":{{"field":"v","type":"quantitative"}},
                "color":{{"field":"c",{color},"scale":{{"scheme":"tableau10"}}}}}}}}"#
        );
        // Strict mode takes a scheme on lines only.
        let spec = vegalite::parse(&json, mark == "line").unwrap();
        spec.legend_options.vega_legends[0].clone()
    };
    for (mark, x) in [("line", "temporal"), ("bar", "nominal")] {
        let entries = legend(mark, x, r#""type":"ordinal""#).entries;
        let colors: Vec<_> = entries
            .iter()
            .map(|entry| {
                let symbol = &entry.symbol;
                let color = if mark == "line" {
                    symbol.stroke
                } else {
                    symbol.fill
                };
                color.map(|color| (color.r, color.g, color.b))
            })
            .collect();
        assert_eq!(
            colors,
            [Some((76, 120, 168)), Some((245, 133, 24))],
            "{mark}"
        );
    }
    let bar = legend("bar", "nominal", r#""type":"quantitative""#);
    assert!(bar.gradient.is_some());
}

#[test]
fn symbols_of_a_single_number_have_six_digits() {
    let encoding = r#"{"x":{"field":"q","type":"quantitative"},"y":{"field":"q","type":"quantitative"},"color":{"field":"q","type":"quantitative"}}"#;
    let spec = parse(&format!(
        r#"{{"data":{{"values":[{{"q":3}}]}},"encoding":{encoding},"layer":[{{"mark":"point"}},{{"mark":"circle"}}]}}"#
    ));
    let [legend] = root_legends(&spec) else {
        panic!("one legend expected")
    };
    let labels: Vec<_> = legend.entries.iter().map(|entry| &entry.label).collect();
    assert_eq!(labels, ["3.000000"]);
}

#[test]
fn numbers_and_categories_do_not_share_a_scale() {
    let nominal = r#""type":"nominal""#;
    for (operator, mark) in [("layer", "bar"), ("hconcat", "circle"), ("vconcat", "bar")] {
        let mark = format!("\"{mark}\"");
        let spec = views(operator, [(&mark, nominal), (&mark, NUMBER)]);
        let at_root = if operator == "layer" { 2 } else { 0 };
        assert_eq!(root_legends(&spec).len(), at_root, "{operator}");
        let svg = render_chart(&spec);
        assert!(
            svg.contains("#4c78a8") && svg.contains("linearGradient"),
            "{operator}"
        );
    }
}

#[test]
fn a_color_field_without_a_type_shares_the_scale_of_its_numbers() {
    let view = |values: &str, color: &str| {
        format!(
            r#"{{"data":{{"values":[{values}]}},"mark":"rect","encoding":{{"x":{{"field":"q","type":"nominal"}},"y":{{"field":"q","type":"nominal"}},"color":{{"field":"q"{color}}}}}}}"#
        )
    };
    let spec = parse(&format!(
        r#"{{"hconcat":[{},{}]}}"#,
        view(r#"{"q":1},{"q":2}"#, r#","type":"quantitative""#),
        view(r#"{"q":2},{"q":3}"#, "")
    ));
    let [legend] = root_legends(&spec) else {
        panic!("one legend expected")
    };
    let ramp = &legend.gradient.as_ref().unwrap().ramp;
    assert_eq!((ramp.min, ramp.max), (1.0, 3.0));
}

#[test]
fn views_without_a_color_field_keep_their_color() {
    let view = |channel: &str| {
        format!(
            r#"{{"mark":"bar","encoding":{{"x":{{"field":"x","type":"nominal"}},"y":{{"field":"q","type":"quantitative"}},"{channel}":{{"field":"y","type":"ordinal"}}}}}}"#
        )
    };
    let svg = render_chart(&parse(&format!(
        r#"{{"data":{{"values":[{CELLS}]}},"hconcat":[{},{}]}}"#,
        view("color"),
        view("xOffset")
    )));
    assert_eq!(svg.matches("#4c78a8").count(), 6);
}

#[test]
fn a_shared_bar_is_as_long_as_the_first_view_with_its_colors() {
    // The sizes of all bars in an SVG.
    let bars = |spec: &str| -> Vec<(f64, f64)> {
        let svg = render_chart(&parse(spec));
        let number = |rect: &str, name: &str| -> f64 {
            let value = rect.split(&format!(" {name}=\"")).nth(1).unwrap();
            value.split('"').next().unwrap().parse().unwrap()
        };
        svg.split("<rect")
            .skip(1)
            .map(|rect| rect.split('>').next().unwrap())
            .filter(|rect| rect.contains("fill=\"url("))
            .map(|rect| (number(rect, "width"), number(rect, "height")))
            .collect()
    };
    let view = |width: u32, height: u32, color: &str| {
        format!(
            r#"{{"width":{width},"height":{height},"mark":"point","encoding":{{
                "x":{{"field":"q","type":"quantitative"}}{color}}}}}"#
        )
    };
    let color = r#","color":{"field":"q","type":"quantitative"}"#;
    let below = r#","color":{"field":"q","type":"quantitative","legend":{"orient":"bottom"}}"#;
    let hidden = r#","color":{"field":"q","type":"quantitative","legend":null}"#;
    let concat = |views: &[String]| {
        let views = views.join(",");
        bars(&format!(
            r#"{{"data":{{"values":[{CELLS}]}},"hconcat":[{views}]}}"#
        ))
    };
    let plain = view(90, 150, "");
    let tall = view(90, 120, color);
    let low = view(90, 80, color);
    assert_eq!(concat(&[plain.clone(), low.clone()]), [(16.0, 80.0)]);
    // `legend: null` hides the bar for all, as in Vega.
    assert_eq!(concat(&[view(90, 150, hidden), low.clone()]), []);
    // Also if the view is part of a column.
    let column = format!(r#"{{"vconcat":[{plain},{low}]}}"#);
    assert_eq!(concat(&[column, tall.clone()]), [(16.0, 80.0)]);
    let column = format!(r#"{{"vconcat":[{plain},{plain}]}}"#);
    assert_eq!(concat(&[column, tall.clone()]), [(16.0, 120.0)]);
    // Independent legends are as long as their own views.
    let apart = r#""resolve":{"legend":{"color":"independent"}}"#;
    let column = format!(r#"{{"vconcat":[{plain},{low},{tall}],{apart}}}"#);
    assert_eq!(
        concat(&[plain.clone(), column]),
        [(16.0, 80.0), (16.0, 120.0)]
    );
    // A later view can lay the bar down, and the length stays the height of the first.
    let beside = [low.clone(), view(180, 120, below)];
    assert_eq!(concat(&beside), [(80.0, 16.0)]);
    // A facet counts its views with data: two of the four cells here.
    let facet = format!(
        r#"{{"data":{{"values":[{{"x":"A","y":"r","q":4}},{{"x":"B","y":"s","q":9}}]}},
            "facet":{{"row":{{"field":"x"}},"column":{{"field":"y"}}}},"spec":{plain}}}"#
    );
    assert_eq!(concat(&[facet, low.clone(), tall]), [(16.0, 80.0)]);
    // A view that gives its colors itself takes part in the shared legend.
    let own = r#","color":{"field":"k","type":"nominal","scale":null}"#;
    let own = view(90, 150, own).replacen(
        '{',
        r#"{"data":{"values":[{"q":4,"k":"red"},{"q":9,"k":"blue"}]},"#,
        1,
    );
    assert_eq!(concat(&[own, low.clone()]), [(16.0, 150.0)]);
    // A bar that `config.legend` lays down stays so on the side from another view.
    let right = r#","color":{"field":"q","type":"quantitative","legend":{"orient":"right"}}"#;
    let moved = |first: &str, second: &str| {
        bars(&format!(
            r#"{{"data":{{"values":[{CELLS}]}},"hconcat":[{},{}],
                "config":{{"legend":{{"orient":"bottom"}}}}}}"#,
            view(90, 80, first),
            view(90, 120, second)
        ))
    };
    assert_eq!(moved(color, right), [(100.0, 16.0)]);
    assert_eq!(moved(right, color), [(80.0, 16.0)]);
}
