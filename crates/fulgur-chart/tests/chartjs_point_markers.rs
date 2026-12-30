//! Chart.js point element colors and outline widths (`pointBackgroundColor`,
//! `pointBorderColor`, `pointBorderWidth`) and the default point fill and outline.

use fulgur_chart::color::parse_color;
use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::{ChartSpec, Color};
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

fn parse(json: &str, strict: bool) -> Result<ChartSpec, String> {
    chartjs::parse(json, strict).map_err(|error| error.to_string())
}

fn color(text: &str) -> Color {
    parse_color(text).unwrap()
}

/// Every circle marker in paint order: centre x, fill, stroke and outline width.
fn circles(spec: &ChartSpec) -> Vec<(f64, Color, Color, f64)> {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    build_scene(spec, &measurer)
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::Circle {
                cx,
                fill,
                stroke,
                stroke_width,
                ..
            } => Some((*cx, *fill, *stroke, *stroke_width)),
            _ => None,
        })
        .collect()
}

#[test]
fn line_points_take_the_dataset_colors_and_a_one_pixel_outline() {
    let spec = parse(
        r##"{"type":"line","data":{"labels":["a","b"],"datasets":[
          {"data":[1,2],"borderColor":"#ff0000","backgroundColor":"#0000ff"}
        ]}}"##,
        true,
    )
    .unwrap();
    let markers = circles(&spec);
    assert_eq!(markers.len(), 2);
    for (_, fill, stroke, width) in markers {
        assert_eq!(fill, color("#0000ff"));
        assert_eq!(stroke, color("#ff0000"));
        // `elements.point.borderWidth`, not the line's 3px.
        assert_eq!(width, 1.0);
    }
}

#[test]
fn dataset_border_width_outlines_the_points_too() {
    let spec = parse(
        r##"{"type":"line","data":{"labels":["a"],"datasets":[
          {"data":[1],"borderColor":"#ff0000","borderWidth":5}
        ]}}"##,
        true,
    )
    .unwrap();
    assert_eq!(circles(&spec)[0].3, 5.0);
}

#[test]
fn point_options_repeat_by_data_index() {
    let spec = parse(
        r##"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
          {"data":[1,2,3],"borderColor":"#ff0000","borderWidth":5,
           "pointBackgroundColor":["#00ff00","#ffff00"],"pointBorderColor":"#000000",
           "pointBorderWidth":[2,4]}
        ]}}"##,
        true,
    )
    .unwrap();
    let mut markers = circles(&spec);
    markers.sort_by(|a, b| a.0.total_cmp(&b.0));
    let styles: Vec<_> = markers
        .iter()
        .map(|(_, fill, stroke, width)| (*fill, *stroke, *width))
        .collect();
    let (green, yellow, black) = (color("#00ff00"), color("#ffff00"), color("#000000"));
    assert_eq!(
        styles,
        vec![
            (green, black, 2.0),
            (yellow, black, 4.0),
            (green, black, 2.0)
        ]
    );
}

#[test]
fn line_datasets_on_bar_charts_style_their_points() {
    let spec = parse(
        r##"{"type":"bar","data":{"labels":["a"],"datasets":[
          {"data":[1]},
          {"type":"line","data":[2],"borderColor":"#ff0000","pointBackgroundColor":"#00ff00",
           "pointBorderWidth":3}
        ]}}"##,
        true,
    )
    .unwrap();
    let markers = circles(&spec);
    assert_eq!(markers.len(), 1);
    let (_, fill, stroke, width) = markers[0];
    assert_eq!(
        (fill, stroke, width),
        (color("#00ff00"), color("#ff0000"), 3.0)
    );
}

#[test]
fn scatter_and_bubble_points_take_point_colors() {
    let spec = parse(
        r##"{"type":"bubble","data":{"datasets":[
          {"data":[{"x":1,"y":1,"r":5}],"backgroundColor":"#0000ff","borderColor":"#ff0000",
           "pointBackgroundColor":"#00ff00","pointBorderColor":"#000000","pointBorderWidth":4},
          {"type":"scatter","data":[{"x":2,"y":2}],"backgroundColor":"#0000ff",
           "borderColor":"#ff0000","borderWidth":2,"pointBackgroundColor":["#ffff00"]}
        ]}}"##,
        true,
    )
    .unwrap();
    let mut markers = circles(&spec);
    markers.sort_by(|a, b| a.0.total_cmp(&b.0));
    let styles: Vec<_> = markers
        .iter()
        .map(|(_, fill, stroke, width)| (*fill, *stroke, *width))
        .collect();
    assert_eq!(
        styles,
        vec![
            (color("#00ff00"), color("#000000"), 4.0),
            // An unset point outline keeps the dataset's color and width.
            (color("#ffff00"), color("#ff0000"), 2.0),
        ]
    );
}

#[test]
fn object_data_moves_point_colors_with_their_datum() {
    let spec = parse(
        r##"{"type":"line","data":{"labels":["a","b"],"datasets":[
          {"data":[{"x":"b","y":2},{"x":"a","y":1}],"borderColor":"#ff0000",
           "pointBackgroundColor":["#00ff00","#ffff00"]}
        ]}}"##,
        true,
    )
    .unwrap();
    let mut markers = circles(&spec);
    markers.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Category "a" holds the second datum, so it takes the second color.
    assert_eq!(markers[0].1, color("#ffff00"));
    assert_eq!(markers[1].1, color("#00ff00"));
}

#[test]
fn invalid_point_options_fail_strict_and_are_ignored_otherwise() {
    for option in [
        r#""pointBackgroundColor":"nope""#,
        r#""pointBorderColor":[1]"#,
        r#""pointBorderWidth":-1"#,
        r#""pointBorderWidth":"wide""#,
    ] {
        let json = format!(
            r##"{{"type":"line","data":{{"labels":["a"],"datasets":[{{"data":[1],"borderColor":"#ff0000",{option}}}]}}}}"##
        );
        assert!(parse(&json, true).is_err(), "strict must reject {option}");
        let spec = parse(&json, false).unwrap_or_else(|error| panic!("{option}: {error}"));
        let (_, _, stroke, width) = circles(&spec)[0];
        assert_eq!((stroke, width), (color("#ff0000"), 1.0), "{option}");
    }
}

#[test]
fn bar_datasets_ignore_point_options_outside_strict_mode() {
    let plain = r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[3]}]}}"#;
    for option in [
        r#""pointBackgroundColor":"red""#,
        r#""pointBorderColor":"red""#,
        r#""pointBorderWidth":2"#,
        r#""pointRotation":45"#,
        r#""pointRotation":"bad""#,
    ] {
        let json = plain.replace(r#""data":[3]"#, &format!(r#""data":[3],{option}"#));
        assert_eq!(parse(&json, false).unwrap(), parse(plain, false).unwrap());
        assert!(parse(&json, true).is_err(), "strict must reject {option}");
    }
}

#[test]
fn stroke_only_point_styles_draw_nothing_at_zero_width() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let marker_lines = |width: &str| {
        let spec = parse(
            &format!(
                r##"{{"type":"line","data":{{"labels":["a"],"datasets":[{{"data":[1],"borderColor":"#ff0000","pointStyle":"cross","pointBorderWidth":{width}}}]}}}}"##
            ),
            true,
        )
        .unwrap();
        build_scene(&spec, &measurer)
            .items
            .iter()
            .filter(|item| {
                matches!(item, Prim::Path { fill: None, stroke: Some(stroke), .. } if *stroke == color("#ff0000"))
            })
            .count()
    };
    // Chart.js strokes a point only when its borderWidth is positive, and strokes both
    // arms of the cross as one path.
    assert_eq!(marker_lines("0"), 0);
    assert_eq!(marker_lines("2"), 1);
}

#[test]
fn scatter_legend_swatches_take_the_point_fill() {
    let spec = parse(
        r##"{"type":"scatter","data":{"datasets":[{"label":"pts","data":[{"x":1,"y":1}],
          "backgroundColor":"#0000ff","pointBackgroundColor":"#00ff00"}]}}"##,
        true,
    )
    .unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &measurer);
    let swatch = scene
        .items
        .iter()
        .any(|item| matches!(item, Prim::Rect { fill, .. } if *fill == color("#00ff00")));
    assert!(swatch, "legend swatch must use pointBackgroundColor");
}

#[test]
fn point_style_legends_take_the_point_fill() {
    let spec_for = |use_point_style: bool| {
        parse(
            &format!(
                r##"{{"type":"line","data":{{"labels":["a"],"datasets":[{{"label":"d","data":[1],
                  "backgroundColor":"#0000ff","borderColor":"#0000ff","pointBackgroundColor":"#00ff00"}}]}},
                  "options":{{"plugins":{{"legend":{{"labels":{{"usePointStyle":{use_point_style}}}}}}}}}}}"##
            ),
            true,
        )
        .unwrap()
    };
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let lime_circles = |spec: &ChartSpec| {
        build_scene(spec, &measurer)
            .items
            .iter()
            .filter(|item| matches!(item, Prim::Circle { fill, .. } if *fill == color("#00ff00")))
            .count()
    };
    // The data point plus the legend's point-style swatch.
    assert_eq!(lime_circles(&spec_for(true)), 2);
    // A box legend keeps the dataset color.
    assert_eq!(lime_circles(&spec_for(false)), 1);
}

#[test]
fn point_style_legends_keep_the_first_datum_color_in_a_category_window() {
    let spec = parse(
        r##"{"type":"line","data":{"labels":["a","b"],"datasets":[{"label":"d","data":[1,2],
          "borderColor":"#0000ff","pointBackgroundColor":["#ff0000","#00ff00"]}]},
          "options":{"scales":{"x":{"min":1}},"plugins":{"legend":{"labels":{"usePointStyle":true}}}}}"##,
        true,
    )
    .unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    // The line runs on to datum 0 before the window, so the dataset is clipped as a group.
    fn circles(items: &[Prim], out: &mut Vec<Color>) {
        for item in items {
            match item {
                Prim::Circle { fill, .. } => out.push(*fill),
                Prim::Group { children, .. } => circles(children, out),
                _ => {}
            }
        }
    }
    let mut fills = Vec::new();
    circles(&build_scene(&spec, &measurer).items, &mut fills);
    // The visible point is datum 1 (lime); the legend uses datum 0 (red), as getStyle(0).
    assert!(fills.contains(&color("#00ff00")), "{fills:?}");
    assert!(fills.contains(&color("#ff0000")), "{fills:?}");
}

#[test]
fn star_points_draw_nothing_at_zero_width() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let item_count = |style: &str, width: &str| {
        let spec = parse(
            &format!(
                r##"{{"type":"line","data":{{"labels":["a"],"datasets":[{{"data":[1],"borderColor":"#ff0000",
                  "pointBackgroundColor":"#00ff00","pointStyle":"{style}","pointBorderWidth":{width}}}]}}}}"##
            ),
            true,
        )
        .unwrap();
        build_scene(&spec, &measurer).items.len()
    };
    // Chart.js draws `star` as line segments only, like `cross`.
    assert_eq!(item_count("star", "0"), item_count("cross", "0"));
    assert!(item_count("star", "2") > item_count("star", "0"));
}

#[test]
fn mixed_scatter_legend_swatches_take_the_point_fill() {
    let spec = parse(
        r##"{"type":"bar","data":{"labels":["a","b"],"datasets":[
          {"label":"bars","data":[1,2],"backgroundColor":"#ff0000"},
          {"type":"scatter","label":"pts","data":[1,2],
           "backgroundColor":"#0000ff","pointBackgroundColor":"#00ff00"}]}}"##,
        true,
    )
    .unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &measurer);
    let rect_fills: Vec<Color> = scene
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::Rect { fill, .. } => Some(*fill),
            _ => None,
        })
        .collect();
    // A scatter controller has no dataset element, so its box legend uses datum 0's point.
    assert!(rect_fills.contains(&color("#00ff00")), "{rect_fills:?}");
    assert!(!rect_fills.contains(&color("#0000ff")), "{rect_fills:?}");
}
