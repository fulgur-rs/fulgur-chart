//! Marks placed on a map by `longitude` and `latitude`. The pixels are those of Vega-Lite 6.5
//! with Vega 6.4. Requires the `geo` feature (map projections).
#![cfg(feature = "vegalite")]
#![cfg(feature = "geo")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use serde_json::{Value, json};

fn cities() -> Value {
    json!([
        {"lon": -122.4, "lat": 37.8, "to_lon": -87.6, "to_lat": 41.9, "name": "SF"},
        {"lon": -74, "lat": 40.7, "to_lon": -95.4, "to_lat": 29.8, "name": "NY"},
        {"lon": -149.9, "lat": 61.2, "to_lon": -157.9, "to_lat": 21.3, "name": "ANC"}
    ])
}

fn field(name: &str) -> Value {
    json!({"field": name, "type": "quantitative"})
}

fn places() -> Value {
    json!({"longitude": field("lon"), "latitude": field("lat")})
}

fn land() -> Value {
    json!({
        "type": "Feature",
        "properties": {"k": "a"},
        "geometry": {
            "type": "Polygon",
            "coordinates": [[[-130, 25], [-130, 50], [-65, 50], [-65, 25], [-130, 25]]]
        }
    })
}

fn spec(mark: Value, extra: Value) -> Value {
    let mut spec = json!({
        "width": 200, "height": 100, "data": {"values": cities()}, "mark": mark,
        "encoding": places()
    });
    let entries = extra.as_object().expect("an object").clone();
    spec.as_object_mut().expect("an object").extend(entries);
    spec
}

fn svg(spec: Value) -> String {
    let chart = vegalite::parse_value(spec, true).expect("the map parses");
    render_chart(&chart)
}

fn error(spec: Value, strict: bool) -> String {
    vegalite::parse_value(spec, strict).expect_err("an error")
}

fn attribute(tag: &str, name: &str) -> Option<f64> {
    let (_, rest) = tag.split_once(&format!(" {name}=\""))?;
    rest.split_once('"')?.0.parse().ok()
}

/// The numbers in `names` of every `element`, moved by the groups around it.
fn drawn<const N: usize>(svg: &str, element: &str, names: [&str; N]) -> Vec<[f64; N]> {
    let mut moves = vec![[0.0, 0.0]];
    let mut found = Vec::new();
    for tag in svg.split('<').skip(1) {
        let around = moves[moves.len() - 1];
        if tag.starts_with("g ") || tag.starts_with("g>") {
            let own = tag
                .split_once("translate(")
                .map_or([0.0, 0.0], |(_, rest)| {
                    let numbers = rest.split_once(')').expect("a translate").0;
                    let mut numbers = numbers.split([' ', ',']).map(|n| n.parse::<f64>().unwrap());
                    [numbers.next().unwrap(), numbers.next().unwrap()]
                });
            moves.push([around[0] + own[0], around[1] + own[1]]);
        } else if tag.starts_with("/g>") {
            moves.pop();
        } else if tag.starts_with(&format!("{element} ")) {
            found.push(names.map(|name| {
                let side = usize::from(name.contains('y'));
                attribute(tag, name).expect("the attribute") + around[side]
            }));
        }
    }
    found
}

fn circles(svg: &str) -> Vec<[f64; 2]> {
    drawn(svg, "circle", ["cx", "cy"])
}

#[track_caller]
fn assert_near<const N: usize>(actual: &[[f64; N]], expected: &[[f64; N]]) {
    let is_near = actual.len() == expected.len()
        && actual
            .iter()
            .flatten()
            .zip(expected.iter().flatten())
            .all(|(actual, expected)| (actual - expected).abs() < 0.02);
    assert!(is_near, "{actual:?} instead of {expected:?}");
}

#[test]
fn points_fit_the_view_in_each_projection() {
    let cases = [
        (json!({}), [[17.25, 108.0], [199.43, 94.14], [10.57, 8.0]]),
        (
            json!({"projection": {"type": "mercator"}}),
            [[80.46, 105.77], [208.0, 95.9], [8.0, 8.23]],
        ),
        (
            json!({"projection": {"type": "albersUsa"}}),
            [[8.0, 26.43], [208.0, 15.65], [26.44, 94.35]],
        ),
        (
            json!({"config": {"projection": {"type": "orthographic", "rotate": [100, -40]}}}),
            [[45.02, 108.0], [179.26, 94.95], [30.74, 8.0]],
        ),
    ];
    for (extra, expected) in cases {
        assert_near(&circles(&svg(spec(json!("circle"), extra))), &expected);
    }
}

#[test]
fn an_explicit_scale_stands_in_the_middle_of_the_view_and_clips() {
    let centered = json!({"projection": {"type": "mercator", "scale": 40}});
    let svg_centered = svg(spec(json!("circle"), centered));
    assert_near(&circles(&svg_centered), &[[19.55, 26.46], [53.34, 23.84]]);
    assert!(svg_centered.contains("clip-path"));
    assert!(svg_centered.contains("width=\"210\" height=\"110\""));

    let moved = json!({"projection": {"type": "mercator", "scale": 40, "translate": [150, 100]}});
    assert_near(
        &circles(&svg(spec(json!("circle"), moved))),
        &[[69.55, 76.46], [103.34, 73.84], [50.35, 50.61]],
    );
}

#[test]
fn views_side_by_side_have_no_middle() {
    let view = json!({
        "width": 100, "height": 100, "mark": "circle", "encoding": places(),
        "projection": {"type": "mercator", "scale": 40}
    });
    let chart = json!({"data": {"values": [{"lon": 50, "lat": -10}]}, "hconcat": [view, view]});
    let x = 50.0_f64.to_radians() * 40.0;
    let y = 50.0_f64.to_radians().tan().ln() * 40.0;
    // Only the height is the same for all views, as it is for the row.
    assert_near(
        &circles(&svg(chart)),
        &[[5.0 + x, 55.0 + y], [125.0 + x, 55.0 + y]],
    );
}

#[test]
fn rules_and_lines_join_places() {
    let mut encoding = places();
    encoding["longitude2"] = json!({"field": "to_lon"});
    encoding["latitude2"] = json!({"field": "to_lat"});
    let mercator = json!({"type": "mercator"});
    let rules = json!({"projection": mercator, "encoding": encoding});
    assert_near(
        &drawn(
            &svg(spec(json!("rule"), rules)),
            "line",
            ["x1", "y1", "x2", "y2"],
        ),
        &[
            [93.5, 71.99, 155.54, 62.47],
            [179.79, 65.31, 141.64, 89.18],
            [44.48, 6.0, 30.21, 106.0],
        ],
    );
    // In the order of the data, not from left to right.
    let line = svg(spec(json!("line"), json!({"projection": mercator})));
    assert!(
        line.contains("points=\"80.46,106.77 208,96.9 8,9.23\""),
        "{line}"
    );
}

#[test]
fn layers_share_the_projection_that_fits_all_of_them() {
    let layers = |projection: Value| {
        json!({
            "width": 200, "height": 100, "projection": projection,
            "layer": [
                {"data": {"values": [land()]}, "mark": "geoshape"},
                {
                    "data": {"values": [cities()[0], cities()[1]]}, "mark": "circle",
                    "encoding": places()
                }
            ]
        })
    };
    // Vega-Lite loses its default where it merges projections, and Vega's is mercator.
    for projection in [json!({"type": "mercator"}), json!({})] {
        let svg = svg(layers(projection));
        assert_near(&circles(&svg), &[[42.44, 67.18], [164.04, 57.77]]);
        assert!(svg.contains("d=\"M 26.34 108 L 26.34 27.41 L"), "{svg}");
    }
}

#[test]
fn places_outside_of_albers_usa_stand_in_the_corner() {
    let data = json!({"values": [
        {"lon": -122.4, "lat": 37.8}, {"lon": 2.3, "lat": 48.9}, {"lon": -74, "lat": 40.7}
    ]});
    let extra = json!({"data": data, "projection": {"type": "albersUsa"}});
    assert_near(
        &circles(&svg(spec(json!("circle"), extra))),
        &[[8.0, 63.39], [8.0, 8.0], [208.0, 52.61]],
    );
}

/// Three places, whose pixels in the tests below are Vega's.
fn worldwide(view: Value) -> Vec<[f64; 2]> {
    let mut chart = json!({
        "width": 300, "height": 200, "mark": "circle", "encoding": places(),
        "data": {"values": [
            {"lon": -50, "lat": -20}, {"lon": 10, "lat": 35}, {"lon": 40, "lat": 5}
        ]}
    });
    let entries = view.as_object().expect("an object").clone();
    chart.as_object_mut().expect("an object").extend(entries);
    if chart.get("layer").is_some() {
        chart.as_object_mut().expect("an object").remove("mark");
    }
    circles(&svg(chart))
}

#[test]
fn a_projection_replaces_the_one_around_it() {
    let layers = |outer: Value, own: Value| {
        worldwide(json!({"projection": outer, "layer": [{"mark": "circle", "projection": own}]}))
    };
    assert_near(
        &layers(
            json!({"type": "mercator", "rotate": [60, 20]}),
            json!({"type": "orthographic"}),
        ),
        &[[8.44, 208.0], [196.75, 8.0], [305.56, 114.25]],
    );
    assert_near(
        &layers(
            json!({"type": "mercator", "scale": 60}),
            json!({"type": "mercator"}),
        ),
        &[[8.0, 201.37], [208.0, 8.63], [308.0, 116.62]],
    );
}

#[test]
fn the_config_cannot_keep_a_map_from_being_fitted() {
    for config in [
        json!({}),
        json!({"scale": 100}),
        json!({"translate": [500, 5]}),
    ] {
        assert_near(
            &worldwide(json!({"config": {"projection": config}})),
            &[[32.51, 208.0], [192.21, 8.0], [277.49, 115.56]],
        );
    }
}

#[test]
fn points_on_a_line_are_a_layer() {
    let points = worldwide(json!({"mark": {"type": "line", "point": true}}));
    assert_near(&points, &[[9.0, 202.37], [209.0, 9.63], [309.0, 117.62]]);
}

#[test]
fn places_without_a_scale_stand_in_the_corner() {
    // The clip circle of the first one shows one of them, and that of the second one none.
    let gnomonic = json!({"type": "gnomonic", "rotate": [96, 0]});
    assert_near(&worldwide(json!({"projection": gnomonic})), &[[8.0; 2]; 3]);
    let clipped = json!({"type": "mercator", "clipAngle": 30, "rotate": [150, 0]});
    assert_near(&worldwide(json!({"projection": clipped})), &[[8.0; 2]; 3]);
}

fn paths(svg: &str) -> Vec<String> {
    let paths = svg.split("<path ").skip(1);
    let paths = paths.filter_map(|path| Some(path.split_once("d=\"")?.1.split_once('"')?.0));
    paths.map(str::to_owned).collect()
}

fn shape(geometry: Value, projection: Value) -> Value {
    json!({
        "width": 300, "height": 200, "mark": "geoshape", "projection": projection,
        "data": {"values": [{"type": "Feature", "properties": {}, "geometry": geometry}]}
    })
}

#[test]
fn a_shape_around_an_inset_of_albers_usa_fills_it() {
    let usa = json!({"type": "albersUsa"});
    let ring = json!([[-161, 14], [-161, 26], [-149, 26], [-149, 14], [-161, 14]]);
    let around = json!({"type": "Polygon", "coordinates": [ring]});
    // 0.099 by 0.068 of the scale.
    let hawaii = "M 12.41 8 L 303.59 8 L 303.59 208 L 12.41 208 Z";
    assert!(paths(&svg(shape(around, usa.clone()))).contains(&hawaii.to_owned()));

    // A hole in it, as in Vega's M0,21.545L300,21.545L300,178.455L0,178.455Z and
    // M110.7,119.5L157.3,121.5L156.9,80.8L114.5,79.0Z.
    let shell = json!([[-140, 10], [-140, 60], [-55, 60], [-55, 10], [-140, 10]]);
    let hole = json!([[-105, 35], [-95, 35], [-95, 42], [-105, 42], [-105, 35]]);
    let mask = json!({"type": "Polygon", "coordinates": [shell, hole]});
    let paths = paths(&svg(shape(mask, usa)));
    let lower48 = paths
        .iter()
        .find(|path| path.starts_with("M 8 29.54 L 308 29.54"));
    let lower48 = lower48.unwrap_or_else(|| panic!("{paths:?}"));
    assert_eq!(lower48.matches('M').count(), 2, "{lower48}");
    assert!(
        lower48.contains("118.7") || lower48.contains("118.6"),
        "{lower48}"
    );
}

#[test]
fn a_map_of_one_point_in_layers_stands_in_the_middle() {
    let point = json!({"type": "Point", "coordinates": [-90, 40]});
    let mut spec = shape(point, json!({}));
    let layer = json!({"mark": spec["mark"].take()});
    let spec = spec.as_object_mut().expect("an object");
    spec.remove("mark");
    spec.insert("layer".into(), json!([layer, layer]));
    assert_near(&circles(&svg(json!(spec))), &[[155.0, 105.0]; 2]);
}

#[test]
fn a_position_counts_before_a_place() {
    let mut encoding = places();
    encoding["x"] = json!({"field": "a", "type": "quantitative", "axis": null});
    let data = json!({"values": [
        {"lon": -122.4, "lat": 37.8, "a": 5}, {"lon": 2.3, "lat": 48.9, "a": 7}
    ]});
    let extra = json!({"data": data, "encoding": encoding});
    let svg = svg(spec(json!("circle"), extra));
    assert_near(&circles(&svg), &[[147.86, 66.2], [205.0, 43.8]]);
}

#[test]
fn a_small_shape_stays_small_in_wide_clip_circles() {
    let square = json!({
        "type": "Polygon",
        "coordinates": [[[0, -40], [0, -30], [10, -30], [10, -40], [0, -40]]]
    });
    for (projection, first) in [
        ("stereographic", "M 75.55 203.09 L 75.55 8"),
        ("azimuthalEqualArea", "M 65.4 205.24 L 65.41 8"),
    ] {
        let svg = svg(json!({
            "width": 300, "height": 200, "mark": {"type": "geoshape", "fill": "#4c78a8"},
            "projection": {"type": projection},
            "data": {"values": [{"type": "Feature", "properties": {}, "geometry": square}]}
        }));
        assert!(svg.contains(first), "{projection}: {svg}");
        let path = svg
            .split("<path")
            .find(|path| path.contains("fill=\"#4c78a8\""));
        assert!(path.expect("the shape").matches(" L ").count() < 10);
    }
}

#[test]
fn unusable_places_are_errors() {
    let projection = json!({"type": "mercator"});
    let with = |mark: &str, encoding: Value| {
        spec(
            json!(mark),
            json!({"encoding": encoding, "projection": projection}),
        )
    };
    let mut second = places();
    second["longitude2"] = field("to_lon");
    second["latitude2"] = field("to_lat");
    let mut mean = places();
    mean["latitude"]["aggregate"] = json!("mean");
    for (spec, expected) in [
        (
            with("circle", json!({"longitude": field("lon")})),
            "encoding.longitude and encoding.latitude are only supported together",
        ),
        (
            with("bar", places()),
            "encoding.longitude and encoding.latitude are not supported on bar marks",
        ),
        (
            with("circle", second),
            "encoding.longitude2 and encoding.latitude2 are not supported on circle marks",
        ),
        (
            with("circle", mean),
            "encoding.latitude.aggregate is not supported",
        ),
        (
            with("circle", json!({"longitude": {}, "latitude": field("lat")})),
            "encoding.longitude needs a field or a datum",
        ),
    ] {
        for strict in [false, true] {
            assert_eq!(error(spec.clone(), strict), expected);
        }
    }
}

#[test]
fn strict_mode_names_what_a_map_does_not_use() {
    let mut unknown = places();
    unknown["longitude"]["axis"] = json!({"grid": true});
    for (extra, expected) in [
        (
            json!({"encoding": unknown}),
            "unknown key: encoding.longitude.axis",
        ),
        (
            json!({"projection": {"type": "mercator", "zoom": 2}}),
            "unknown key: projection.zoom",
        ),
        (
            json!({"config": {"projection": {"zoom": 2}}}),
            "unknown key: config.projection.zoom",
        ),
    ] {
        let spec = spec(json!("circle"), extra);
        assert_eq!(error(spec.clone(), true), expected);
        vegalite::parse_value(spec, false).expect("lenient mode goes on");
    }
}

#[test]
fn every_mark_of_a_map_draws() {
    for mark in [
        "circle", "line", "point", "rule", "square", "text", "tick", "trail",
    ] {
        let mut encoding = places();
        if mark == "rule" {
            encoding["longitude2"] = json!({"field": "to_lon"});
            encoding["latitude2"] = json!({"field": "to_lat"});
        } else if mark == "text" {
            encoding["text"] = json!({"field": "name"});
        }
        let colored = json!({"type": mark, "color": "#123456"});
        let spec = spec(colored, json!({"encoding": encoding}));
        serde_json::from_value::<VegaLiteSpec>(spec.clone()).expect("a spec of the schema");
        let svg = svg(spec);
        assert!(svg.contains("#123456"), "{mark}: {svg}");
    }
}
