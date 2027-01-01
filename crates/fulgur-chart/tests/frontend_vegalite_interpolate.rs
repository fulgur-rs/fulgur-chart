//! Vega-Lite `interpolate` and `tension` on line and area marks.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartSpec, LineInterpolation, VegaCurve};
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

const ROWS: &str =
    r#"[{"x":"a","y":3},{"x":"b","y":1},{"x":"c","y":4},{"x":"d","y":2},{"x":"e","y":5}]"#;

fn line(mark: &str) -> String {
    format!(
        r#"{{"data":{{"values":{ROWS}}},"config":{{"view":{{"stroke":null}}}},"mark":{mark},"encoding":{{
            "x":{{"field":"x","type":"ordinal"}},"y":{{"field":"y","type":"quantitative"}}}}}}"#
    )
}

fn area(mark: &str) -> String {
    line(mark)
}

fn parse_both(json: &str) -> ChartSpec {
    serde_json::from_str::<VegaLiteSpec>(json)
        .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn curve(spec: &ChartSpec) -> LineInterpolation {
    spec.series[0].interpolation
}

/// The `d` attribute of the stroked line path.
fn line_path(svg: &str) -> &str {
    let start = svg
        .find("<path d=\"M")
        .unwrap_or_else(|| panic!("no path in {svg}"))
        + "<path d=\"".len();
    &svg[start..start + svg[start..].find('"').unwrap()]
}

fn commands(path: &str) -> String {
    path.chars().filter(char::is_ascii_alphabetic).collect()
}

#[test]
fn every_interpolate_value_resolves_to_its_d3_curve() {
    for (name, expected) in [
        ("basis", VegaCurve::Basis),
        ("basis-open", VegaCurve::BasisOpen),
        ("basis-closed", VegaCurve::BasisClosed),
        ("bundle", VegaCurve::Bundle(0.85)),
        ("cardinal", VegaCurve::Cardinal(0.0)),
        ("cardinal-open", VegaCurve::CardinalOpen(0.0)),
        ("cardinal-closed", VegaCurve::CardinalClosed(0.0)),
        ("catmull-rom", VegaCurve::CatmullRom(0.5)),
        ("linear-closed", VegaCurve::LinearClosed),
        ("monotone", VegaCurve::MonotoneX),
        ("natural", VegaCurve::Natural),
        ("step", VegaCurve::Step(0.5)),
        ("step-before", VegaCurve::Step(0.0)),
        ("step-after", VegaCurve::Step(1.0)),
    ] {
        for json in [
            line(&format!(r#"{{"type":"line","interpolate":"{name}"}}"#)),
            area(&format!(r#"{{"type":"area","interpolate":"{name}"}}"#)),
        ] {
            assert_eq!(
                curve(&parse_both(&json)),
                LineInterpolation::Vega(expected),
                "{json}"
            );
        }
    }
    // Plain linear keeps the polyline.
    let spec = parse_both(&line(r#"{"type":"line","interpolate":"linear"}"#));
    assert_eq!(curve(&spec), LineInterpolation::Linear);
}

#[test]
fn tension_sets_beta_tension_or_alpha_like_vega() {
    for (name, expected) in [
        ("bundle", VegaCurve::Bundle(0.3)),
        ("cardinal", VegaCurve::Cardinal(0.3)),
        ("cardinal-open", VegaCurve::CardinalOpen(0.3)),
        ("cardinal-closed", VegaCurve::CardinalClosed(0.3)),
        ("catmull-rom", VegaCurve::CatmullRom(0.3)),
        // The other curves ignore it.
        ("natural", VegaCurve::Natural),
    ] {
        let spec = parse_both(&line(&format!(
            r#"{{"type":"line","interpolate":"{name}","tension":0.3}}"#
        )));
        assert_eq!(curve(&spec), LineInterpolation::Vega(expected), "{name}");
    }
    // Tension alone leaves the line linear, as in Vega.
    let spec = parse_both(&line(r#"{"type":"line","tension":0.3}"#));
    assert_eq!(curve(&spec), LineInterpolation::Linear);
}

#[test]
fn lines_draw_vega_curve_commands() {
    // Command sequences of the Vega 6 scenegraph paths for the same five points.
    for (name, expected) in [
        ("monotone", "MCCCC"),
        ("basis", "MLCCCCL"),
        ("step-after", "MLLLLLLLL"),
        ("natural", "MCCCC"),
        ("cardinal", "MCCCC"),
        ("basis-closed", "MCCCCC"),
        ("linear-closed", "MLLLLZ"),
    ] {
        let spec = parse_both(&line(&format!(
            r#"{{"type":"line","interpolate":"{name}"}}"#
        )));
        let svg = render_chart(&spec);
        assert_eq!(commands(line_path(&svg)), expected, "{name}: {svg}");
    }
}

#[test]
fn monotone_line_passes_through_its_points_with_vega_tangents() {
    let spec = parse_both(&line(r#"{"type":"line","interpolate":"monotone"}"#));
    let svg = render_chart(&spec);
    let numbers: Vec<f64> = line_path(&svg)
        .split(|c: char| c.is_ascii_alphabetic() || c == ' ')
        .filter(|token| !token.is_empty())
        .map(|token| token.parse().unwrap())
        .collect();
    // Vega's path is M0,120C25,180,50,240,75,240C100,240,… for a 300×300 view: the first
    // control point lies a third of the way along x with the one-sided tangent.
    let (x0, y0) = (numbers[0], numbers[1]);
    let (c1x, c1y, x1, y1) = (numbers[2], numbers[3], numbers[6], numbers[7]);
    assert!(((c1x - x0) - (x1 - x0) / 3.0).abs() < 0.02, "{numbers:?}");
    assert!(((c1y - y0) - (y1 - y0) / 2.0).abs() < 0.02, "{numbers:?}");
    // The second point is a local extremum, so its tangent is flat.
    assert!((numbers[5] - y1).abs() < 0.02, "{numbers:?}");
}

#[test]
fn area_fills_follow_the_curve() {
    let straight = render_chart(&parse_both(&area(r#""area""#)));
    let curved = render_chart(&parse_both(&area(
        r#"{"type":"area","interpolate":"basis"}"#,
    )));
    // The filled path is the first path: the straight fill has no curve commands.
    let fill = |svg: &str| {
        let start = svg.find("<path d=\"").unwrap();
        let end = start + svg[start..].find("fill=").unwrap();
        svg[start..end].to_string()
    };
    assert!(!fill(&straight).contains(" C "), "{straight}");
    assert!(fill(&curved).contains(" C "), "{curved}");
}

#[test]
fn closed_area_curves_keep_one_subpath_per_edge() {
    let svg = render_chart(&parse_both(&area(
        r#"{"type":"area","interpolate":"linear-closed"}"#,
    )));
    let start = svg.find("<path d=\"").unwrap();
    let end = start + svg[start..].find("fill=").unwrap();
    let fill = &svg[start..end];
    // d3 closes the upper edge and the baseline as two separate subpaths.
    assert_eq!(fill.matches('M').count(), 2, "{fill}");
    assert_eq!(fill.matches('Z').count(), 2, "{fill}");
}

#[test]
fn ranged_areas_keep_their_interpolate() {
    let ranged = |mark: &str| {
        format!(
            r#"{{"data":{{"values":[{{"x":1,"lo":1,"hi":3}},{{"x":2,"lo":2,"hi":5}},{{"x":3,"lo":0,"hi":2}}]}},
                "mark":{mark},"encoding":{{"x":{{"field":"x","type":"quantitative"}},
                "y":{{"field":"lo","type":"quantitative"}},"y2":{{"field":"hi"}}}}}}"#
        )
    };
    let plain = parse_both(&ranged(r#""area""#));
    let stepped = parse_both(&ranged(r#"{"type":"area","interpolate":"step-after"}"#));
    // The errorband rewrite still sees `interpolate`, so the band is drawn stepped.
    assert_ne!(plain, stepped);
    assert_ne!(render_chart(&plain), render_chart(&stepped));
    for mark in [
        r#"{"type":"area","interpolate":"natural"}"#,
        r#"{"type":"area","interpolate":"catmull-rom","tension":0.8}"#,
    ] {
        let curved = parse_both(&ranged(mark));
        assert_ne!(render_chart(&plain), render_chart(&curved), "{mark}");
    }
    let alpha = |tension: &str| {
        render_chart(&parse_both(&ranged(&format!(
            r#"{{"type":"area","interpolate":"catmull-rom","tension":{tension}}}"#
        ))))
    };
    assert_ne!(alpha("0.2"), alpha("0.9"));
}

#[test]
fn layered_lines_take_the_curve() {
    const TWO: &str = r#"[{"x":"a","y":3,"z":1},{"x":"b","y":1,"z":4},{"x":"c","y":4,"z":2}]"#;
    let json = format!(
        r#"{{"data":{{"values":{TWO}}},"layer":[
            {{"mark":{{"type":"line","interpolate":"step"}},"encoding":{{
                "x":{{"field":"x","type":"ordinal"}},"y":{{"field":"y","type":"quantitative"}}}}}},
            {{"mark":{{"type":"line","interpolate":"natural"}},"encoding":{{
                "x":{{"field":"x","type":"ordinal"}},"y":{{"field":"z","type":"quantitative"}}}}}}]}}"#
    );
    serde_json::from_str::<VegaLiteSpec>(&json).expect("typed schema");
    let spec = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{error}"));
    let svg = render_chart(&spec);
    // The step line and the natural spline are both drawn as paths.
    assert!(svg.contains(" L "), "{svg}");
    assert!(svg.contains(" C "), "{svg}");
}

#[test]
fn invalid_interpolate_and_tension_are_rejected() {
    for (mark, expected) in [
        (
            r#"{"type":"line","interpolate":"wiggly"}"#,
            "mark.interpolate",
        ),
        (r#"{"type":"line","interpolate":3}"#, "mark.interpolate"),
        (r#"{"type":"area","tension":"tight"}"#, "mark.tension"),
    ] {
        let json = line(mark);
        assert!(
            serde_json::from_str::<VegaLiteSpec>(&json).is_err(),
            "typed schema must reject {json}"
        );
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).unwrap_err();
            assert!(error.contains(expected), "{json}: {error}");
        }
    }
}

#[test]
fn lines_draw_points_only_with_mark_point() {
    let plain = render_chart(&parse_both(&line(r#""line""#)));
    assert!(!plain.contains("<circle"), "{plain}");
    assert!(plain.contains(r#"stroke-width="2""#), "{plain}");
    let pointed = render_chart(&parse_both(&line(r#"{"type":"line","point":true}"#)));
    // One size-30 circle (radius sqrt(30) / 2) per datum, as Vega-Lite overlays them.
    assert_eq!(pointed.matches(r#"r="2.74""#).count(), 5, "{pointed}");
}

#[test]
fn areas_draw_no_outline_or_points_by_default() {
    let plain = render_chart(&parse_both(&area(r#""area""#)));
    assert!(!plain.contains("<circle"), "{plain}");
    assert!(!plain.contains("<polyline"), "{plain}");
    let overlaid = render_chart(&parse_both(&area(
        r#"{"type":"area","point":true,"line":true}"#,
    )));
    assert_eq!(overlaid.matches("<circle").count(), 5, "{overlaid}");
    assert!(overlaid.contains("<polyline"), "{overlaid}");
    assert!(overlaid.contains(r#"fill-opacity="0.7""#), "{overlaid}");
}

#[test]
fn an_explicit_fill_opacity_replaces_the_overlay_default() {
    let svg = render_chart(&parse_both(&area(
        r#"{"type":"area","line":true,"fillOpacity":0.5}"#,
    )));
    assert!(svg.contains(r#"fill-opacity="0.5""#), "{svg}");
    assert!(!svg.contains(r#"fill-opacity="0.35""#), "{svg}");
}

#[test]
fn stacked_area_overlays_draw_above_every_area() {
    let json = r#"{"data":{"values":[
        {"x":"a","y":3,"c":"p"},{"x":"b","y":1,"c":"p"},
        {"x":"a","y":2,"c":"q"},{"x":"b","y":4,"c":"q"}]},
      "mark":{"type":"area","point":true,"line":true},
      "encoding":{"x":{"field":"x","type":"ordinal"},"y":{"field":"y","type":"quantitative"},
                  "color":{"field":"c","type":"nominal"}}}"#;
    let svg = render_chart(&parse_both(json));
    // The legend, which follows the chart, starts with its first 5 px circle.
    let legend = svg.find(r#"r="5""#).expect("legend");
    let svg = &svg[..svg[..legend].rfind('<').expect("legend circle")];
    let last_area = svg.rfind(r#"fill-opacity="0.7""#).expect("area fills");
    let first_line = svg.find("<polyline").expect("overlay lines");
    let first_point = svg.find("<circle").expect("overlay points");
    let last_line = svg.rfind("<polyline").unwrap();
    assert!(last_area < first_line, "{svg}");
    assert!(last_line < first_point, "{svg}");
}

#[test]
fn overlays_ignore_the_marks_own_opacity() {
    // Vega-Lite's overlay layers take no opacity from the area or line mark.
    let svg = render_chart(&parse_both(&area(
        r#"{"type":"area","point":true,"line":true,"opacity":0.2}"#,
    )));
    assert!(svg.contains(r#"fill-opacity="0.2""#), "area fill: {svg}");
    assert_overlays(&svg);
    for tag in svg
        .split('<')
        .filter(|tag| tag.starts_with("polyline") || tag.starts_with("circle"))
    {
        assert!(!tag.contains("opacity"), "overlay faded: {tag}");
    }

    let svg = render_chart(&parse_both(&line(
        r#"{"type":"line","point":true,"opacity":0.3}"#,
    )));
    assert_overlays(&svg);
    let polyline = svg
        .split('<')
        .find(|tag| tag.starts_with("polyline"))
        .unwrap();
    assert!(polyline.contains(r#"stroke-opacity="0.3""#), "{polyline}");
    for circle in svg.split('<').filter(|tag| tag.starts_with("circle")) {
        assert!(!circle.contains("opacity"), "point faded: {circle}");
    }
}

#[test]
fn encoding_opacity_reaches_the_overlays() {
    let json = line(r#"{"type":"line","point":true}"#).replace(
        r#""y":{"field":"y","type":"quantitative"}"#,
        r#""y":{"field":"y","type":"quantitative"},"opacity":{"value":0.5}"#,
    );
    let svg = render_chart(&parse_both(&json));
    assert_overlays(&svg);
    for circle in svg.split('<').filter(|tag| tag.starts_with("circle")) {
        assert!(circle.contains(r#"fill-opacity="0.5""#), "{circle}");
    }
}

/// One overlay line and one point per row, so style checks never pass on nothing.
fn assert_overlays(svg: &str) {
    assert_eq!(tags(svg, "polyline").count(), 1, "line overlay: {svg}");
    assert_eq!(tags(svg, "circle").count(), 5, "point overlay: {svg}");
}

fn with_encoding(json: String, extra: &str) -> String {
    json.replace(
        r#""y":{"field":"y","type":"quantitative"}"#,
        &format!(r#""y":{{"field":"y","type":"quantitative"}},{extra}"#),
    )
}

fn tags<'a>(svg: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    svg.split('<').filter(move |tag| tag.starts_with(name))
}

#[test]
fn encoded_fill_opacity_reaches_the_point_overlay() {
    // Vega 6 renders these circles with fill-opacity 0.2; the overlay line is a stroke.
    let svg = render_chart(&parse_both(&with_encoding(
        area(r#"{"type":"area","point":true,"line":true}"#),
        r#""fillOpacity":{"value":0.2}"#,
    )));
    assert_overlays(&svg);
    for circle in tags(&svg, "circle") {
        assert!(circle.contains(r#"fill-opacity="0.2""#), "{circle}");
    }
    for polyline in tags(&svg, "polyline") {
        assert!(
            !polyline.contains("opacity"),
            "line overlay faded: {polyline}"
        );
    }
}

#[test]
fn mark_colors_stay_out_of_the_overlays() {
    // Vega 6: the area is red, its line and point overlays keep the default #4c78a8.
    let svg = render_chart(&parse_both(&area(
        r##"{"type":"area","point":true,"line":true,"color":"red"}"##,
    )));
    assert!(svg.contains(r##"fill="#ff0000""##), "area: {svg}");
    assert_overlays(&svg);
    for tag in tags(&svg, "polyline").chain(tags(&svg, "circle")) {
        assert!(tag.contains("#4c78a8") && !tag.contains("#ff0000"), "{tag}");
    }

    // A line keeps its own stroke, the points the default.
    let svg = render_chart(&parse_both(&line(
        r##"{"type":"line","point":true,"color":"red"}"##,
    )));
    assert_overlays(&svg);
    let polyline = tags(&svg, "polyline").next().unwrap();
    assert!(polyline.contains(r##"stroke="#ff0000""##), "{polyline}");
    for circle in tags(&svg, "circle") {
        assert!(circle.contains(r##"fill="#4c78a8""##), "{circle}");
    }

    // An encoded color is shared by every layer.
    let svg = render_chart(&parse_both(&with_encoding(
        area(r#"{"type":"area","point":true,"line":true}"#),
        r#""color":{"value":"green"}"#,
    )));
    assert_overlays(&svg);
    for tag in tags(&svg, "polyline").chain(tags(&svg, "circle")) {
        assert!(tag.contains("#008000"), "{tag}");
    }
}

#[test]
fn encoded_fill_reaches_a_lines_point_overlay() {
    // Vega 6: the points are red at fill-opacity 0.5, the line keeps its #4c78a8 stroke.
    let svg = render_chart(&parse_both(&with_encoding(
        line(r#"{"type":"line","point":true}"#),
        r#""fill":{"value":"red"},"fillOpacity":{"value":0.5}"#,
    )));
    assert_overlays(&svg);
    let polyline = tags(&svg, "polyline").next().unwrap();
    assert!(
        polyline.contains(r##"stroke="#4c78a8""##) && !polyline.contains("opacity"),
        "{polyline}"
    );
    for circle in tags(&svg, "circle") {
        assert!(
            circle.contains(r##"fill="#ff0000""##) && circle.contains(r#"fill-opacity="0.5""#),
            "{circle}"
        );
    }
}

#[test]
fn an_encoded_fill_on_the_area_keeps_the_overlay_color() {
    // Vega 6: the color is dropped only for the area, which fills red. The line overlay
    // shares the original encoding and strokes green; the filled points take the red fill.
    let svg = render_chart(&parse_both(&with_encoding(
        area(r#"{"type":"area","point":true,"line":true}"#),
        r#""color":{"value":"green"},"fill":{"value":"red"}"#,
    )));
    assert_overlays(&svg);
    // The area itself: the only path at the overlay default opacity 0.7.
    let areas: Vec<_> = tags(&svg, "path d=")
        .filter(|tag| tag.contains(r#"fill-opacity="0.7""#))
        .collect();
    assert_eq!(areas.len(), 1, "{svg}");
    assert!(areas[0].contains(r##"fill="#ff0000""##), "{}", areas[0]);
    let polyline = tags(&svg, "polyline").next().unwrap();
    assert!(polyline.contains(r##"stroke="#008000""##), "{polyline}");
    for circle in tags(&svg, "circle") {
        assert!(circle.contains(r##"fill="#ff0000""##), "{circle}");
    }
}

#[test]
fn a_temporal_lines_point_overlay_takes_an_encoded_fill() {
    let json = r#"{"data":{"values":[{"t":"2020-01-01","y":1},{"t":"2020-02-01","y":3}]},
        "mark":{"type":"line","point":true},
        "encoding":{"x":{"field":"t","type":"temporal"},"y":{"field":"y","type":"quantitative"},
            "fill":{"value":"red"}}}"#;
    let svg = render_chart(&parse_both(json));
    assert_eq!(tags(&svg, "circle").count(), 2, "{svg}");
    for circle in tags(&svg, "circle") {
        assert!(circle.contains(r##"fill="#ff0000""##), "{circle}");
    }
}

#[test]
fn points_do_not_change_how_an_overridden_color_field_groups_the_line() {
    // The stroke value drops the color field, so both groups average into one line,
    // with or without the point overlay.
    for point in ["false", "true"] {
        let json = format!(
            r#"{{"data":{{"values":[{{"x":"a","y":2,"c":"p"}},{{"x":"a","y":4,"c":"q"}},
                {{"x":"b","y":2,"c":"p"}},{{"x":"b","y":4,"c":"q"}}]}},
            "mark":{{"type":"line","point":{point}}},
            "encoding":{{"x":{{"field":"x","type":"ordinal"}},
                "y":{{"field":"y","type":"quantitative","aggregate":"mean"}},
                "color":{{"field":"c","type":"nominal"}},"stroke":{{"value":"red"}}}}}}"#
        );
        let spec = parse_both(&json);
        assert_eq!(spec.series.len(), 1, "point: {point}");
        assert_eq!(spec.series[0].values, vec![3.0, 3.0], "point: {point}");
    }
}
