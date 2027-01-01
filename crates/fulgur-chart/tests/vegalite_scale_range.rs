//! `range`, `rangeMin`, `rangeMax` and `null` on position scales. Positions were compared with
//! Vega 6.4 and Vega-Lite 6.5.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout::{build_scene, build_scene_checked, override_output_size_with_font};
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::schema::VegaLiteSpec;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

/// A rectangle, by its left, top, width and height.
type Rect = [f64; 4];

#[derive(Default)]
struct Drawn {
    bars: Vec<Rect>,
    points: Vec<(f64, f64)>,
    lines: Vec<[f64; 4]>,
    texts: Vec<(String, f64, f64)>,
}

fn collect(prims: &[Prim], drawn: &mut Drawn) {
    for prim in prims {
        match prim {
            Prim::Group { children, .. } => collect(children, drawn),
            Prim::Rect {
                x, y, w, h, fill, ..
            } if [fill.r, fill.g, fill.b] != [255; 3] => drawn.bars.push([*x, *y, *w, *h]),
            Prim::Circle { cx, cy, .. } => drawn.points.push((*cx, *cy)),
            Prim::Line { x1, y1, x2, y2, .. } => drawn.lines.push([*x1, *y1, *x2, *y2]),
            Prim::Text { x, y, content, .. } => drawn.texts.push((content.clone(), *x, *y)),
            _ => {}
        }
    }
}

fn scene(spec: &Value) -> Scene {
    let mut spec = spec.clone();
    // Without an outline of the view, only bars are rectangles.
    spec["config"]["view"]["stroke"] = Value::Null;
    serde_json::from_value::<VegaLiteSpec>(spec.clone())
        .unwrap_or_else(|error| panic!("typed schema: {error}: {spec}"));
    // Strict mode must agree with the typed schema.
    let chart =
        vegalite::parse(&spec.to_string(), true).unwrap_or_else(|error| panic!("{error}: {spec}"));
    build_scene(
        &chart,
        &TextMeasurer::new(DEFAULT_FONT).expect("bundled font"),
    )
}

fn draw(spec: &Value) -> Drawn {
    let mut drawn = Drawn::default();
    collect(&scene(spec).items, &mut drawn);
    drawn
}

fn error(spec: &Value) -> String {
    vegalite::parse(&spec.to_string(), false).expect_err("must be rejected")
}

fn data() -> Value {
    json!({"values": [
        {"c": "p", "n": 0, "v": 0, "t": "2024-01-01"},
        {"c": "q", "n": 5, "v": 50, "t": "2024-01-06"},
        {"c": "r", "n": 10, "v": 100, "t": "2024-01-11"}
    ]})
}

fn spec(mark: &str, x: Value, y: Value) -> Value {
    json!({"data": data(), "width": 300, "height": 200, "mark": mark,
           "encoding": {"x": x, "y": y}})
}

fn numbers(field: &str, scale: Value) -> Value {
    json!({"field": field, "type": "quantitative", "scale": scale})
}

fn categories(scale: Value) -> Value {
    json!({"field": "c", "type": "nominal", "scale": scale})
}

#[track_caller]
fn assert_near(actual: &[f64], expected: &[f64]) {
    let near = |(a, b): (&f64, &f64)| (a - b).abs() < 0.05;
    assert!(
        actual.len() == expected.len() && actual.iter().zip(expected).all(near),
        "{actual:?} != {expected:?}"
    );
}

/// Offsets of the points from the first one.
fn steps(points: &[(f64, f64)]) -> Vec<f64> {
    let (x, y) = points[0];
    points
        .iter()
        .flat_map(|point| [point.0 - x, point.1 - y])
        .collect()
}

#[test]
fn numbers_and_dates_run_from_the_first_to_the_last_pixel() {
    let steps_of = |x, y| steps(&draw(&spec("circle", x, y)).points);
    let v = || numbers("v", json!({}));
    let cases = [
        (json!({"range": [50, 250]}), 100.0),
        (json!({"range": [250, 50]}), -100.0),
        (json!({"range": [50, 250], "reverse": true}), -100.0),
        (json!({"rangeMin": 100}), 100.0),
        (json!({"rangeMax": 100}), 50.0),
        // Vega-Lite reads these only without a `range`.
        (
            json!({"range": [50, 250], "rangeMin": 0, "rangeMax": 9}),
            100.0,
        ),
        (json!({"range": "width"}), 150.0),
        (json!({"range": null}), 150.0),
    ];
    for (scale, step) in cases {
        let expected = [0.0, 0.0, step, -100.0, 2.0 * step, -200.0];
        assert_near(&steps_of(numbers("n", scale.clone()), v()), &expected);
        if scale.get("range") != Some(&json!("width")) {
            let mut nice = scale.clone();
            nice["nice"] = json!(false);
            let dates = json!({"field": "t", "type": "temporal", "scale": nice});
            assert_near(&steps_of(dates, v()), &expected);
        }
    }
    // The first pixel of a vertical range is counted from the top as well.
    let down = steps_of(
        numbers("n", json!({})),
        numbers("v", json!({"range": [20, 120]})),
    );
    assert_near(&down, &[0.0, 0.0, 150.0, 50.0, 300.0, 100.0]);
    // `rangeMin` takes the place of the bottom.
    let up = steps_of(
        numbers("n", json!({})),
        numbers("v", json!({"rangeMin": 100})),
    );
    assert_near(&up, &[0.0, 0.0, 150.0, -50.0, 300.0, -100.0]);
}

#[test]
fn categories_take_their_bands_inside_the_range() {
    let bars = |scale| draw(&spec("bar", categories(scale), numbers("n", json!({})))).bars;
    let plain = bars(json!({"padding": 0}));
    assert_near(&[plain[1][2]], &[100.0]);
    let ranged = bars(json!({"padding": 0, "range": [60, 210]}));
    assert_near(&[ranged[1][2], ranged[1][0] - plain[1][0]], &[50.0, 10.0]);
    // A range that runs back turns the order around.
    let back = bars(json!({"padding": 0, "range": [210, 60]}));
    assert_near(&[back[1][0] - back[2][0]], &[50.0]);
    let min = bars(json!({"padding": 0, "rangeMin": 150}));
    assert_near(&[min[1][2]], &[50.0]);
    let max = bars(json!({"padding": 0, "rangeMax": 150}));
    assert_near(&[max[1][2]], &[50.0]);
}

#[test]
fn a_view_that_is_sized_by_steps_ignores_the_ends_of_the_range() {
    let of = |scale| {
        let mut spec = spec("bar", categories(scale), numbers("n", json!({})));
        spec.as_object_mut().unwrap().remove("width");
        draw(&spec).bars
    };
    assert_eq!(of(json!({"rangeMin": 30})), of(json!({})));
    assert_eq!(of(json!({"rangeMax": 30})), of(json!({})));
}

#[test]
fn axis_lines_ticks_and_grids_follow_the_range() {
    let drawn = draw(&spec(
        "circle",
        numbers("n", json!({"range": [50, 250]})),
        numbers("v", json!({"range": [150, 50]})),
    ));
    let (left, bottom) = drawn.points[0];
    let vertical = |line: &&[f64; 4]| line[0] == line[2] && (line[3] - line[1]).abs() > 10.0;
    let horizontal = |line: &&[f64; 4]| line[1] == line[3] && (line[2] - line[0]).abs() > 10.0;
    assert!(drawn.lines.iter().filter(vertical).count() > 3);
    for line in drawn.lines.iter().filter(vertical) {
        let (top, end) = (line[1].min(line[3]), line[1].max(line[3]));
        assert!((end - top - 100.0).abs() < 1.1, "{line:?}");
    }
    for line in drawn.lines.iter().filter(horizontal) {
        let (start, end) = (line[0].min(line[2]), line[0].max(line[2]));
        assert!((start - left).abs() < 1.1 && (end - left - 200.0).abs() < 1.1);
    }
    let zero = drawn.texts.iter().find(|text| text.0 == "0").unwrap();
    assert!((zero.1 - left).abs() < 1.0 || (zero.2 - bottom).abs() < 5.0);
}

#[test]
fn a_range_outside_the_view_widens_the_image() {
    let width = |scale| {
        let spec = spec("circle", numbers("n", scale), numbers("v", json!({})));
        scene(&spec).width
    };
    let plain = width(json!({}));
    assert!(width(json!({"range": [0, 400]})) > plain + 90.0);
    assert!((width(json!({"range": [50, 250]})) - plain).abs() < 12.0);
}

#[test]
fn numbers_without_a_scale_are_pixels_from_the_top_left() {
    let drawn = draw(&spec(
        "circle",
        numbers("v", Value::Null),
        numbers("n", Value::Null),
    ));
    assert_near(&steps(&drawn.points), &[0.0, 0.0, 50.0, 5.0, 100.0, 10.0]);
    assert!(drawn.texts.is_empty() && drawn.lines.is_empty());
    // Only the other axis is drawn.
    let drawn = draw(&spec(
        "circle",
        numbers("v", Value::Null),
        numbers("n", json!({})),
    ));
    assert!(drawn.texts.iter().any(|text| text.0 == "10"));
    assert!(drawn.texts.iter().all(|text| text.0 != "v"));
}

#[test]
fn pixels_do_not_change_the_scale_of_other_layers() {
    let layer = |scale: Value| {
        json!({"mark": "circle", "encoding": {
            "x": numbers("v", scale), "y": numbers("n", json!({}))}})
    };
    let drawn = draw(&json!({"data": data(), "width": 300, "height": 200,
        "layer": [layer(json!({})), layer(Value::Null)]}));
    let (scaled, pixels) = drawn.points.split_at(3);
    assert_near(&steps(scaled), &[0.0, 0.0, 150.0, -100.0, 300.0, -200.0]);
    assert_near(&steps(pixels), &[0.0, 0.0, 50.0, -100.0, 100.0, -200.0]);
}

#[test]
fn pixels_can_lie_over_categories() {
    let bars = json!({"mark": "bar", "encoding": {
        "x": categories(json!({})), "y": numbers("v", json!({}))}});
    let points = json!({"mark": "circle", "encoding": {
        "x": numbers("v", Value::Null), "y": numbers("v", json!({}))}});
    for layers in [json!([bars, points]), json!([points, bars])] {
        let drawn = draw(&json!({"data": data(), "width": 300, "height": 200, "layer": layers}));
        assert_near(
            &steps(&drawn.points),
            &[0.0, 0.0, 50.0, -100.0, 100.0, -200.0],
        );
        // The bars keep their bands: 90 of 100 pixels, 5 pixels into each step.
        let last = drawn.bars.last().unwrap();
        assert_near(&last[2..], &[90.0, 200.0]);
        assert_near(&[last[0] - drawn.points[0].0], &[205.0]);
    }
}

#[test]
fn the_first_range_of_a_shared_scale_wins_as_a_whole() {
    let layer = |scale: Value| {
        json!({"mark": "circle", "encoding": {
            "x": numbers("n", scale), "y": numbers("v", json!({}))}})
    };
    let points = |first: Value, second: Value| {
        let spec = json!({"data": data(), "width": 300, "height": 200,
            "layer": [layer(first), layer(second)]});
        steps(&draw(&spec).points[..3])
    };
    let (range, min, max) = (
        json!({"range": [50, 250]}),
        json!({"rangeMin": 100}),
        json!({"rangeMax": 100}),
    );
    let of = |step: f64| [0.0, 0.0, step, -100.0, 2.0 * step, -200.0];
    assert_near(&points(min.clone(), range.clone()), &of(100.0));
    assert_near(&points(max.clone(), range.clone()), &of(50.0));
    assert_near(&points(range, max.clone()), &of(100.0));
    assert_near(&points(min, max.clone()), &of(100.0));
    // The side of the view is a range too.
    let side = json!({"range": "width"});
    let end = json!({"range": "width", "rangeMin": 100});
    assert_near(&points(side, json!({"range": [50, 250]})), &of(150.0));
    assert_near(&points(end, json!({})), &of(150.0));
    assert_near(&points(json!({}), max), &of(50.0));
}

#[test]
fn rules_without_a_scale_start_at_the_bottom() {
    let drawn = draw(&spec(
        "rule",
        categories(json!({})),
        numbers("v", Value::Null),
    ));
    let long: Vec<f64> = drawn
        .lines
        .iter()
        .filter(|line| line[0] == line[2] && (line[3] - line[1]).abs() > 10.0)
        .map(|line| (line[3] - line[1]).abs())
        .collect();
    assert_near(&long, &[200.0, 150.0, 100.0]);
}

#[test]
fn rules_between_dates_start_where_the_range_does() {
    let dates = |scale: Value| json!({"field": "t", "type": "temporal", "scale": scale});
    let drawn = draw(&spec(
        "rule",
        dates(json!({"range": [50, 250], "nice": false})),
        json!({"field": "t", "type": "temporal", "scale": {"rangeMin": 120, "nice": false}}),
    ));
    let sloped: Vec<f64> = drawn
        .lines
        .iter()
        .filter(|line| line[0] != line[2] && line[1] != line[3])
        .flat_map(|line| [line[2] - line[0], line[3] - line[1]])
        .map(f64::abs)
        .collect();
    assert_near(&sloped, &[100.0, 60.0, 200.0, 120.0]);
}

#[test]
fn only_reverse_swaps_the_gap_between_bins() {
    let bars = |scale: Value| {
        let mut x = numbers("n", scale);
        x["bin"] = json!({"step": 5});
        let mut bars = draw(&spec("bar", x, json!({"aggregate": "count"}))).bars;
        bars.sort_by(|a, b| a[0].total_cmp(&b[0]));
        bars
    };
    let gap = |bars: Vec<Rect>| bars[1][0] - (bars[0][0] + bars[0][2]);
    assert_near(&[gap(bars(json!({"range": [50, 250]})))], &[1.0]);
    let reversed = json!({"range": [50, 250], "reverse": true});
    assert_near(&[gap(bars(reversed))], &[1.0]);
    // As in Vega, bars overlap when the range runs back.
    assert_near(&[gap(bars(json!({"range": [250, 50]})))], &[-1.0]);
}

#[test]
fn a_range_counts_in_the_view_that_layers_share() {
    // A box plot lays out its own margins before its layer is moved to the common view.
    let values: Vec<Value> = ["a", "b"]
        .iter()
        .flat_map(|c| [0, 20, 50, 100].map(|v| json!({"c": c, "v": v})))
        .collect();
    let draw_with = |scale: Value, own: Value| {
        draw(
            &json!({"data": {"values": values}, "width": 300, "height": 200, "layer": [
            {"mark": "boxplot", "encoding": {
                "x": {"field": "c", "type": "nominal"}, "y": numbers("v", scale)}},
            {"mark": "circle", "encoding": {
                "x": {"field": "c", "type": "nominal"}, "y": numbers("v", own)}}]}),
        )
        .points
    };
    let span = |points: &[(f64, f64)]| {
        let ys = points.iter().map(|point| point.1);
        ys.clone().fold(f64::MIN, f64::max) - ys.fold(f64::MAX, f64::min)
    };
    let ranged = draw_with(json!({"range": [150, 50]}), json!({}));
    assert_near(&[span(&ranged[ranged.len() - 8..])], &[100.0]);
    let pixels = draw_with(json!({}), Value::Null);
    assert_near(&[span(&pixels[pixels.len() - 8..])], &[100.0]);
}

#[test]
fn composed_views_that_are_sized_by_steps_ignore_the_ends_of_the_range() {
    let unit = |scale: &Value| {
        json!({"mark": "bar", "encoding": {
            "x": categories(scale.clone()), "y": numbers("n", json!({}))}})
    };
    let composed = |scale: Value| {
        let unit = unit(&scale);
        let mut faceted = unit.clone();
        faceted["encoding"]["row"] = json!({"field": "c"});
        [
            json!({"layer": [unit, unit]}),
            json!({"hconcat": [unit, unit]}),
            json!({"facet": {"field": "c"}, "spec": unit}),
            json!({"facet": {"field": "c"}, "spec": unit,
                   "resolve": {"scale": {"x": "independent"}}}),
            faceted,
        ]
        .map(|mut spec| {
            spec["data"] = data();
            draw(&spec).bars
        })
    };
    let plain = composed(json!({}));
    assert_eq!(composed(json!({"rangeMin": 30})), plain);
    assert_eq!(composed(json!({"rangeMax": 30})), plain);
}

#[test]
fn numbers_without_a_scale_take_no_defaults_from_the_config() {
    for config in [json!({"clamp": true}), json!({"xReverse": true})] {
        let mut spec = spec("bar", numbers("v", Value::Null), categories(json!({})));
        spec["config"]["scale"] = config;
        let widths: Vec<f64> = draw(&spec).bars.iter().map(|bar| bar[2]).collect();
        assert_near(&widths[widths.len() - 2..], &[50.0, 100.0]);
    }
}

#[test]
fn a_range_must_stay_inside_a_fitted_view() {
    let build = |y: Value, layered: bool| {
        let mut spec = spec("circle", numbers("n", json!({})), y);
        if layered {
            let unit = json!({"mark": "circle", "encoding": spec["encoding"]});
            spec = json!({"data": data(), "width": 300, "height": 200, "layer": [unit, unit]});
        }
        spec["autosize"] = json!("fit");
        let chart = vegalite::parse(&spec.to_string(), true).unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        build_scene_checked(&chart, &measurer)
    };
    for layered in [false, true] {
        assert!(build(numbers("v", json!({"range": [120, 20]})), layered).is_ok());
        for outside in [
            json!({"range": [200, 0]}),
            json!({"rangeMax": -5}),
            Value::Null,
        ] {
            let error = build(numbers("v", outside), layered).unwrap_err();
            assert!(error.contains("autosize"), "{error}");
        }
    }
}

#[test]
fn padding_must_leave_a_part_of_the_range() {
    let build = |scale: Value| {
        let mut before = None;
        for (field, kind) in [("t", "temporal"), ("n", "quantitative")] {
            let x = json!({"field": field, "type": kind, "scale": scale});
            let spec = spec("circle", x, numbers("v", json!({})));
            let chart = vegalite::parse(&spec.to_string(), true).unwrap();
            let scene = build_scene_checked(&chart, &TextMeasurer::new(DEFAULT_FONT).unwrap());
            if let Some(ok) = before.replace(scene.is_ok()) {
                assert_eq!(ok, scene.is_ok(), "dates and numbers: {scale}");
                return scene;
            }
        }
        unreachable!()
    };
    let error = build(json!({"rangeMin": 290, "padding": 10})).unwrap_err();
    assert!(error.contains("padding"), "{error}");
    assert!(build(json!({"rangeMin": 270, "padding": 10})).is_ok());
    // Ends that a `range` replaces do not matter.
    assert!(build(json!({"range": [0, 300], "rangeMin": 1e9})).is_ok());
    // More than half of the view, but not of the range.
    assert!(build(json!({"range": [0, 1000], "padding": 200})).is_ok());
    // Bars at dates have some padding of their own, and may all be at one place.
    let x = json!({"field": "t", "type": "temporal", "scale": {"rangeMax": 0}});
    draw(&spec("bar", x, numbers("v", json!({}))));
}

#[test]
fn an_image_that_is_too_small_for_a_range_is_an_error() {
    let own = spec(
        "circle",
        numbers("n", json!({"range": [50, 250]})),
        numbers("v", json!({"range": [180, 20]})),
    );
    let unit = json!({"mark": "circle", "encoding": own["encoding"]});
    let layers = json!({"data": data(), "width": 300, "height": 200, "layer": [unit, unit]});
    for spec in [own, layers] {
        let sized = |width: Option<f64>, height: Option<f64>| {
            let mut chart = vegalite::parse(&spec.to_string(), true).unwrap();
            let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
            override_output_size_with_font(&mut chart, width, height, DEFAULT_FONT);
            build_scene_checked(&chart, &measurer)
        };
        assert!(sized(Some(600.0), Some(400.0)).is_ok());
        assert!(sized(None, None).is_ok());
        for (width, height) in [
            (Some(200.0), Some(150.0)),
            (Some(200.0), None),
            (None, Some(150.0)),
        ] {
            let error = sized(width, height).unwrap_err();
            assert!(error.contains("image size is too small"), "{error}");
        }
    }
    let left = spec(
        "circle",
        numbers("n", json!({"range": [-300, -100]})),
        numbers("v", json!({})),
    );
    let mut chart = vegalite::parse(&left.to_string(), true).unwrap();
    override_output_size_with_font(&mut chart, Some(250.0), Some(150.0), DEFAULT_FONT);
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    assert!(build_scene_checked(&chart, &measurer).is_err());
}

#[test]
fn grids_cover_the_shared_range_if_their_layer_has_no_scale_across() {
    let lengths = |resolve: &str| {
        let drawn = draw(
            &json!({"data": data(), "width": 300, "height": 200, "layer": [
            {"mark": "rule", "encoding": {"y": numbers("v", json!({}))}},
            {"mark": "circle", "encoding": {
                "x": numbers("n", json!({"range": [20, 200]})), "y": numbers("v", json!({}))}}],
            "resolve": {"scale": {"y": resolve}}}),
        );
        let long = |length: f64| {
            let horizontal = drawn.lines.iter().filter(|line| line[1] == line[3]);
            horizontal
                .filter(|line| ((line[2] - line[0]).abs() - length).abs() < 1.1)
                .count()
        };
        (long(180.0) > 5, long(300.0) > 5)
    };
    assert_eq!(lengths("shared"), (true, false));
    // The axis of a scale of its own has nothing across.
    assert!(lengths("independent").1);
}

#[test]
fn grids_take_the_range_of_the_view_that_shares_their_axis() {
    let layer = |x: Value, resolve: Value| {
        json!({"data": data(), "width": 300, "height": 200, "resolve": resolve, "layer": [
            {"mark": "rule", "encoding": {"y": numbers("v", json!({}))}},
            {"mark": "circle", "encoding": {"x": x, "y": numbers("v", json!({}))}}
        ]})
    };
    let grid = |spec: &Value| {
        let lines = draw(spec).lines;
        let level = lines.iter().filter(|line| line[1] == line[3]);
        level
            .map(|line| (line[2] - line[0]).abs())
            // Without ticks. The first ones are those of the rules.
            .find(|length| *length > 10.0)
            .unwrap()
    };
    let range = json!({"range": [20, 200]});
    for mut x in [numbers("n", range.clone()), categories(range)] {
        let independent = json!({"scale": {"y": "independent"}});
        let nested = json!({"data": data(), "width": 300, "height": 200,
            "layer": [layer(x.clone(), independent.clone())]});
        assert_near(&[grid(&layer(x.clone(), json!({})))], &[180.0]);
        // The rules have an axis of their own, and no x.
        assert_near(&[grid(&nested)], &[300.0]);
        // It still merges with one that the layer around them shares.
        let rules = json!({"layer": [
            {"mark": "rule", "encoding": {"y": numbers("v", json!({}))}}], "resolve": independent});
        let circles = json!({"mark": "circle", "encoding": {
            "x": x, "y": numbers("v", json!({}))}});
        let merged = json!({"data": data(), "width": 300, "height": 200,
            "layer": [rules, circles]});
        assert_near(&[grid(&merged)], &[180.0]);
        // The range stays without an axis.
        x["axis"] = Value::Null;
        assert_near(&[grid(&layer(x, json!({})))], &[180.0]);
    }
}

#[test]
fn a_title_that_is_cut_off_does_not_count_against_a_range() {
    let mut spec = spec(
        "circle",
        numbers("n", json!({"range": [0, 100]})),
        numbers("v", json!({})),
    );
    spec["autosize"] = json!("fit");
    spec["title"] = json!("A title that is much longer than the image ".repeat(4));
    let chart = vegalite::parse(&spec.to_string(), true).unwrap();
    let scene = build_scene_checked(&chart, &TextMeasurer::new(DEFAULT_FONT).unwrap()).unwrap();
    assert_near(&[scene.width, scene.height], &[310.0, 210.0]);
}

#[test]
fn unsupported_ranges_are_errors() {
    let x = |scale| {
        error(&spec(
            "circle",
            numbers("n", scale),
            numbers("v", json!({})),
        ))
    };
    for scale in [
        json!({"range": [1]}),
        json!({"range": [1, "a"]}),
        json!({"range": [0, 1e9]}),
        json!({"range": "height"}),
        json!({"range": {"step": 20}}),
        json!({"range": [60, 70], "padding": 5}),
        json!({"rangeMin": 60, "rangeMax": 50, "padding": 20}),
        json!({"rangeMin": "a"}),
        json!({"rangeMax": -1e9}),
    ] {
        let message = x(scale.clone());
        assert!(
            message.contains("encoding.x.scale.range")
                || message.contains("encoding.x.scale range"),
            "{message}"
        );
    }
    let message = error(&spec(
        "circle",
        categories(Value::Null),
        numbers("v", json!({})),
    ));
    assert!(message.contains("only supported on quantitative channels"));
    // Bars that do not stack would stand on the bottom of the view.
    let mut y = numbers("v", Value::Null);
    y["aggregate"] = json!("mean");
    let message = error(&spec("bar", categories(json!({})), y));
    assert!(message.contains("without a stack"), "{message}");
}
