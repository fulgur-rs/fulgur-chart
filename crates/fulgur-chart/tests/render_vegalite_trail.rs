#![cfg(feature = "vegalite")]

use crate::support;

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{Decimation, DecimationAlgorithm, XPositions};
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

fn example_spec(name: &str) -> fulgur_chart::ir::ChartSpec {
    let path = format!(
        "{}/../../examples/specs/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let json = std::fs::read_to_string(&path).expect("trail example should be readable");
    vegalite::parse(&json, true).expect("trail example should parse")
}

fn trails(scene: &fulgur_chart::scene::Scene) -> Vec<&str> {
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Path {
                d,
                fill: Some(_),
                stroke: None,
                ..
            } => Some(d.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn trail_scene_splits_gaps() {
    let mut spec = example_spec("vegalite-trail-temporal");
    assert!(matches!(spec.x_positions, XPositions::Temporal { .. }));
    // The chart title wraps the plot in a translated group; compare the plot alone.
    spec.chartjs_title = None;
    spec.chartjs_subtitle = None;
    for series in &mut spec.series {
        series.values[2] = f64::NAN;
    }

    let measurer = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = support::build_chart(&spec, &measurer).unwrap();
    let trails = trails(&scene);

    assert_eq!(
        trails.len(),
        4,
        "each color group has two segments around its gap"
    );
    assert!(!scene.items.iter().any(|prim| matches!(
        prim,
        Prim::Polyline { .. } | Prim::StyledPolyline { .. } | Prim::Circle { .. }
    )));
}

#[test]
fn trail_decimation_keeps_widths_aligned() {
    let values = (0..1200)
        .map(|index| format!(r#"{{"x":"{index}","y":{},"size":{index}}}"#, index % 2))
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(
        r#"{{"mark":"trail","width":120,"height":120,"data":{{"values":[{values}]}},"encoding":{{"x":{{"field":"x"}},"y":{{"field":"y","type":"quantitative"}},"size":{{"field":"size"}}}}}}"#
    );
    let mut spec = vegalite::parse(&json, true).expect("large trail should parse");
    spec.decimation = Decimation {
        enabled: true,
        algorithm: DecimationAlgorithm::MinMax,
        samples: Some(3.0),
        threshold: Some(3.0),
    };
    assert_eq!(
        spec.series[0].trail_widths_slice().len(),
        spec.categories.len()
    );

    let measurer = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let decimated_scene = support::build_chart(&spec, &measurer).unwrap();
    let decimated_path = trails(&decimated_scene)
        .into_iter()
        .next()
        .expect("decimated trail should render")
        .to_owned();
    let mut full_spec = spec.clone();
    full_spec.decimation.enabled = false;
    let full_scene = support::build_chart(&full_spec, &measurer).unwrap();
    let full_path = trails(&full_scene)
        .into_iter()
        .next()
        .expect("full trail should render")
        .to_owned();

    assert!(decimated_path.len() < full_path.len());
    assert!(!decimated_path.contains("NaN") && !decimated_path.contains("inf"));
}

const ROWS: &str = r#"[{"day":1,"team":"a","n":0,"at":"2024-01-01"},
    {"day":2,"team":"b","n":10,"at":"2024-01-03"},
    {"day":3,"team":"a","n":5,"at":"2024-01-02"}]"#;
const DAY: &str = r#"{"field":"day","type":"ordinal"}"#;
const DAYS: &str = r#"{"field":"day","type":"quantitative"}"#;
const TEAM: &str = r#"{"field":"team","type":"nominal"}"#;
const NUMBER: &str = r#"{"field":"n","type":"quantitative"}"#;

fn trail_of(rows: &str, x: &str, y: &str, rest: &str) -> String {
    format!(
        r#"{{"data":{{"values":{rows}}},"width":100,"height":100,"mark":"trail","encoding":{{
            "x":{x},"y":{y}{rest}}}}}"#
    )
}

/// The fill and the drawing commands of each trail.
fn drawn(json: &str) -> Vec<(String, String)> {
    serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(json)
        .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let svg = fulgur_chart::render::render_chart(&strict);
    assert_eq!(svg, fulgur_chart::render::render_chart(&lenient));
    let attribute = |tag: &str, name: &str| {
        let (_, rest) = tag.split_once(&format!(" {name}=\""))?;
        rest.split('"').next().map(str::to_owned)
    };
    svg.split("<path")
        .skip(1)
        .filter_map(|tag| {
            let tag = tag.split('>').next()?;
            let d = attribute(tag, "d")?;
            // Every segment has round caps; symbols of legends are single circles.
            (d.contains('A') && d.contains('L')).then_some((attribute(tag, "fill")?, d))
        })
        .collect()
}

/// The radii of the caps in drawing order, two for each segment: its end, then its start.
fn radii(d: &str) -> Vec<f64> {
    d.split('A')
        .skip(1)
        .filter_map(|arc| arc.trim().split([' ', ',']).next()?.parse().ok())
        .collect()
}

#[test]
fn a_trail_on_names_runs_from_left_to_right() {
    // Vega-Lite never runs a trail from top to bottom, also when only x is a measure.
    for x in [DAY, DAYS] {
        let trails = drawn(&trail_of(ROWS, x, TEAM, &format!(r#","size":{NUMBER}"#)));
        assert_eq!(trails.len(), 1);
        // Widths from 1 to 4 px: 1, 4 and 2.5 at the days 1, 2 and 3.
        assert_eq!(radii(&trails[0].1), [2.0, 0.5, 1.25, 2.0]);
    }
}

#[test]
fn dates_and_order_place_a_trail() {
    let at = r#"{"field":"at","type":"temporal"}"#;
    let size = format!(r#","size":{NUMBER}"#);
    assert_eq!(
        radii(&drawn(&trail_of(ROWS, DAY, at, &size))[0].1),
        [2.0, 0.5, 1.25, 2.0]
    );
    let order = format!(r#"{size},"order":{{"field":"at","type":"temporal"}}"#);
    assert_eq!(
        radii(&drawn(&trail_of(ROWS, DAY, at, &order))[0].1),
        [1.25, 0.5, 2.0, 1.25]
    );
}

#[test]
fn numbers_color_one_trail_each() {
    let rows = r#"[{"day":1,"n":1,"v":2},{"day":2,"n":1,"v":3},
        {"day":1,"n":2,"v":5},{"day":2,"n":2,"v":1}]"#;
    let value = r#"{"field":"v","type":"quantitative"}"#;
    let color = r#","color":{"field":"n","type":"quantitative","scale":{"range":["red","blue"]}}"#;
    let trails = drawn(&trail_of(rows, DAY, value, color));
    let fills: Vec<&str> = trails.iter().map(|(fill, _)| fill.as_str()).collect();
    assert_eq!(fills, ["#ff0000", "#0000ff"]);
    // Two pixels wide without a size.
    assert!(trails.iter().all(|(_, d)| radii(d) == [1.0, 1.0]));
}

#[test]
fn the_width_takes_scales_constants_and_aggregates() {
    let widths = |y: &str, size: &str| {
        radii(&drawn(&trail_of(ROWS, DAY, y, &format!(r#","size":{size}"#)))[0].1)
    };
    for y in [TEAM, NUMBER] {
        assert_eq!(widths(y, r#"{"value":6}"#), [3.0; 4]);
        let range = r#"{"field":"n","type":"quantitative","scale":{"range":[2,12]}}"#;
        assert_eq!(widths(y, range), [6.0, 1.0, 3.5, 6.0]);
        // The numbers themselves, where nothing means one pixel.
        let own = r#"{"field":"n","type":"quantitative","scale":null}"#;
        assert_eq!(widths(y, own), [5.0, 0.5, 2.5, 5.0]);
    }
    let rows = r#"[{"day":1,"team":"a"},{"day":2,"team":"b"},{"day":2,"team":"b"}]"#;
    let count = r#","size":{"aggregate":"count","scale":{"range":[2,4],"zero":false}}"#;
    assert_eq!(
        radii(&drawn(&trail_of(rows, DAY, TEAM, count))[0].1),
        [2.0, 1.0]
    );
}

#[test]
fn a_missing_width_breaks_the_trail() {
    let rows = r#"[{"day":1,"team":"a","n":0},{"day":2,"team":"b","n":10},{"day":3,"team":"a"},
        {"day":4,"team":"a","n":10},{"day":5,"team":"b","n":10}]"#;
    let size = format!(r#","size":{NUMBER}"#);
    let trails = drawn(&trail_of(rows, DAY, TEAM, &size));
    // Both pieces are one element, as in Vega.
    assert_eq!(trails.len(), 1);
    assert_eq!(radii(&trails[0].1), [2.0, 0.5, 2.0, 2.0]);
}

#[test]
fn a_missing_measure_breaks_the_trail() {
    let rows = r#"[{"day":"d","v":1,"n":1},{"day":"a","v":4,"n":1},{"day":"c","v":null,"n":1},
        {"day":"b","v":2,"n":1},{"day":"e","v":3,"n":1}]"#;
    let value = r#"{"field":"v","type":"quantitative"}"#;
    let line = drawn(&trail_of(rows, DAY, value, &format!(r#","size":{NUMBER}"#)));
    assert_eq!(line.iter().map(|(_, d)| radii(d).len()).sum::<usize>(), 4);
    for rest in [
        r#","size":{"field":"n","type":"quantitative","scale":{}}"#,
        r#","size":{"value":4}"#,
        r#","color":{"field":"n","type":"quantitative"}"#,
    ] {
        let trails = drawn(&trail_of(rows, DAY, value, rest));
        assert_eq!(trails.len(), 1);
        // From a to b, and from d to e, over c.
        assert_eq!(radii(&trails[0].1).len(), 4, "{rest}");
    }
}

#[test]
fn trails_share_a_view_with_points() {
    let trail =
        format!(r#"{{"mark":"trail","encoding":{{"x":{DAY},"y":{TEAM},"size":{NUMBER}}}}}"#);
    let points = format!(r#"{{"mark":"point","encoding":{{"x":{DAY},"y":{TEAM}}}}}"#);
    let trails = drawn(&format!(
        r#"{{"data":{{"values":{ROWS}}},"layer":[{trail},{points}]}}"#
    ));
    assert_eq!(trails.len(), 1);
    assert_eq!(radii(&trails[0].1), [2.0, 0.5, 1.25, 2.0]);
}

#[test]
fn what_trails_cannot_do_is_an_error() {
    let sort = r#","size":{"field":"n","type":"quantitative","sort":"descending"}"#;
    let kind = r#","size":{"field":"team","type":"nominal"}"#;
    let condition = r#","size":{"value":3,"condition":{"test":"datum.n>3","value":2}}"#;
    for (rest, message) in [
        (sort, "encoding.size.sort is not supported for trail charts"),
        (kind, "encoding.size.type must be \"quantitative\""),
        (
            condition,
            "encoding.size.condition is not supported on trail marks yet",
        ),
    ] {
        let json = trail_of(ROWS, DAY, TEAM, rest);
        assert_eq!(vegalite::parse(&json, false).unwrap_err(), message);
        assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json).is_err());
    }
}

#[test]
fn a_record_without_a_color_keeps_its_place_on_the_scales() {
    let axes = |color: &str| {
        let rows = format!(
            r#"[{{"day":1,"team":"a","n":5,"s":1}},{{"day":2,"team":"b","n":5,"s":2}},
                {{"day":10,"team":"c","n":{color},"s":40}}]"#
        );
        let rest = r#","color":{"field":"n","type":"quantitative"},
            "size":{"field":"s","type":"quantitative"}"#;
        drawn(&trail_of(&rows, DAYS, TEAM, rest))
    };
    // The record is a trail of its own, or none.
    let colored = axes("6");
    let uncolored = axes("null");
    assert_eq!(uncolored.len(), 1);
    assert_eq!(uncolored[0].1, colored[0].1);
}

#[test]
fn a_view_may_have_no_color_at_all() {
    let rest = r#","color":{"field":"n","type":"quantitative"}"#;
    let rows = r#"[{"day":1,"team":"a","n":null},{"day":2,"team":"b","n":null}]"#;
    assert!(drawn(&trail_of(rows, DAY, TEAM, rest)).is_empty());
    let rows = r#"[{"day":1,"team":"a","n":null,"g":"u"},{"day":2,"team":"b","n":null,"g":"u"},
        {"day":1,"team":"a","n":3,"g":"v"},{"day":2,"team":"b","n":3,"g":"v"}]"#;
    let faceted = format!(r#"{rest},"column":{{"field":"g","type":"nominal"}}"#);
    assert_eq!(drawn(&trail_of(rows, DAY, TEAM, &faceted)).len(), 1);
    let unknown = trail_of(r#"[{"day":1,"team":"a"}]"#, DAY, TEAM, rest);
    assert!(vegalite::parse(&unknown, false).is_err());
}

#[test]
fn composed_trails_share_the_scale_of_their_size() {
    let trail = |size: &str| {
        format!(r#"{{"mark":"trail","encoding":{{"x":{DAY},"y":{TEAM},"size":{size}}}}}"#)
    };
    let ranged = trail(r#"{"field":"n","type":"quantitative","scale":{"range":[2,12]}}"#);
    for operator in ["layer", "hconcat"] {
        let trails = drawn(&format!(
            r#"{{"data":{{"values":{ROWS}}},"{operator}":[{ranged},{}]}}"#,
            trail(NUMBER)
        ));
        assert_eq!(trails.len(), 2);
        assert!(trails.iter().all(|(_, d)| radii(d) == [6.0, 1.0, 3.5, 6.0]));
        let constant = drawn(&format!(
            r#"{{"data":{{"values":{ROWS}}},"{operator}":[{}]}}"#,
            trail(r#"{"value":6}"#)
        ));
        assert_eq!(radii(&constant[0].1), [3.0; 4]);
    }
}

#[test]
fn trails_take_sorted_names_and_constant_colors_over_bins() {
    let sorted = r#"{"field":"team","type":"nominal","sort":"descending"}"#;
    assert_eq!(drawn(&trail_of(ROWS, DAYS, sorted, "")).len(), 1);
    let bins = r#"{"field":"day","type":"quantitative","bin":true}"#;
    let red = r#","color":{"value":"red"}"#;
    assert_eq!(drawn(&trail_of(ROWS, bins, TEAM, red))[0].0, "#ff0000");
}

#[test]
fn widths_out_of_range_and_unknown_members_are_errors() {
    for (size, message) in [
        (r#"{"value":-4}"#, "encoding.size: the width"),
        (r#"{"value":1000000}"#, "encoding.size: the width"),
        (
            r#"{"field":"n","type":"quantitative","scale":{"range":[-5,20]}}"#,
            "encoding.size: the width",
        ),
        (
            r#"{"field":"n","type":"quantitative","scale":null,"other":1}"#,
            "encoding.size.other",
        ),
    ] {
        let json = trail_of(ROWS, DAY, TEAM, &format!(r#","size":{size}"#));
        let error = vegalite::parse(&json, true).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn a_gradient_fills_trails_on_every_kind_of_y() {
    let gradient = r#"{"type":"trail","color":{"gradient":"linear","stops":[
        {"offset":0,"color":"red"},{"offset":1,"color":"blue"}]}}"#;
    for y in [TEAM, NUMBER] {
        let json = trail_of(ROWS, DAY, y, "").replace(r#""trail""#, gradient);
        assert!(drawn(&json)[0].0.starts_with("url(#"));
    }
}

#[test]
fn an_aggregate_groups_dates_and_sorts_by_whole_categories() {
    // One instant, written in two ways.
    let rows = r#"[{"at":"1970-01-01T00:00:00Z","n":2},{"at":0,"n":6},
        {"at":"1970-01-02","n":9}]"#;
    let mean = r#"{"field":"n","type":"quantitative","aggregate":"mean"}"#;
    let at = r#"{"field":"at","type":"temporal"}"#;
    assert_eq!(radii(&drawn(&trail_of(rows, mean, at, ""))[0].1).len(), 2);

    // The mean of a is 6 and that of b is 4, whatever the sizes divide.
    let rows = r#"[{"day":"a","n":9,"s":2},{"day":"a","n":9,"s":2},{"day":"a","n":0,"s":1},
        {"day":"b","n":4,"s":1},{"day":"b","n":4,"s":1},{"day":"b","n":4,"s":1}]"#;
    let sorted = r#"{"field":"day","type":"nominal","sort":"y"}"#;
    let size = r#","size":{"field":"s","type":"quantitative"}"#;
    let spec = vegalite::parse(&trail_of(rows, sorted, mean, size), true).unwrap();
    assert_eq!(spec.categories, ["b", "a"]);
}

#[test]
fn classes_of_sizes_take_trail_widths_and_ignore_missing_ones() {
    let widths = |rows: &str, scale: &str| {
        let size = format!(
            r#","size":{{"field":"s","type":"quantitative","legend":null,"scale":{scale}}}"#
        );
        let y = r#"{"field":"y","type":"ordinal"}"#;
        let x = r#"{"field":"x","type":"quantitative"}"#;
        let spec = trail_of(&format!("[{rows}]"), x, y, &size);
        let mut radii: Vec<f64> = drawn(&spec).iter().flat_map(|(_, d)| radii(d)).collect();
        radii.sort_by(f64::total_cmp);
        radii.dedup();
        radii
    };
    let whole = r#"{"x":0,"y":"a","s":1},{"x":1,"y":"b","s":2},{"x":2,"y":"a","s":3},{"x":3,"y":"b","s":4}"#;
    let gappy = format!(r#"{whole},{{"x":4,"y":"a","s":null}}"#);
    for kind in ["quantize", "quantile"] {
        let scale = format!(r#"{{"type":"{kind}"}}"#);
        assert_eq!(widths(whole, &scale), [0.5, 1.0, 1.5, 2.0], "{kind}");
        assert_eq!(widths(&gappy, &scale), [0.5, 1.0, 1.5, 2.0], "{kind}");
    }
    let threshold = r#"{"type":"threshold","domain":[2,3]}"#;
    assert_eq!(widths(whole, threshold), [0.5, 1.25, 2.0]);
    // The median is 2.5 with and without the missing size.
    let ranged = r#"{"type":"quantile","range":[2,10]}"#;
    let path = |rows: &str| {
        let size = format!(
            r#","size":{{"field":"s","type":"quantitative","legend":null,"scale":{ranged}}}"#
        );
        let x = r#"{"field":"x","type":"quantitative","scale":{"domain":[0,4]}}"#;
        drawn(&trail_of(
            &format!("[{rows}]"),
            x,
            r#"{"field":"y","type":"ordinal"}"#,
            &size,
        ))
    };
    assert_eq!(path(whole), path(&gappy));
}
