//! Lines and points with looks of their own over paths, and gradients.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout::build_scene;
use fulgur_chart::schema::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn render(spec: &Value, strict: bool) -> Result<String, String> {
    let chart = vegalite::parse(&spec.to_string(), strict)?;
    let measurer = TextMeasurer::new(DEFAULT_FONT).expect("bundled font");
    Ok(render_svg(&build_scene(&chart, &measurer), "sans-serif"))
}

/// Draw in strict mode, which the typed schema must agree with.
fn svg(spec: &Value) -> String {
    serde_json::from_value::<VegaLiteSpec>(spec.clone())
        .unwrap_or_else(|error| panic!("typed schema: {error}: {spec}"));
    render(spec, true).unwrap_or_else(|error| panic!("{error}: {spec}"))
}

fn quantitative(field: &str) -> Value {
    json!({"field": field, "type": "quantitative"})
}

fn encoding() -> Value {
    json!({"x": quantitative("a"), "y": quantitative("b")})
}

fn rows() -> Value {
    json!({"values": [
        {"a": 1, "b": 3, "k": "u"}, {"a": 2, "b": 6, "k": "v"}, {"a": 4, "b": 2, "k": "w"}
    ]})
}

fn unit(mark: Value) -> Value {
    json!({"data": rows(), "mark": mark, "encoding": encoding()})
}

fn layered(marks: Vec<Value>) -> Value {
    let layers: Vec<Value> = marks
        .into_iter()
        .map(|mark| json!({"mark": mark, "encoding": encoding()}))
        .collect();
    json!({"data": rows(), "layer": layers})
}

#[test]
fn a_line_with_a_look_over_an_area_is_a_layer() {
    let area = json!({
        "type": "area", "interpolate": "monotone", "color": "red",
        "line": {"color": "darkgreen", "strokeWidth": 4}
    });
    let layers = layered(vec![
        json!({"type": "area", "interpolate": "monotone", "color": "red", "opacity": 0.7}),
        json!({
            "type": "line", "interpolate": "monotone", "color": "darkgreen", "strokeWidth": 4
        }),
    ]);
    assert_eq!(svg(&unit(area)), svg(&layers));
}

#[test]
fn points_with_a_look_over_a_path_are_filled_and_opaque() {
    let line = json!({"type": "line", "color": "red", "point": {"size": 80, "color": "blue"}});
    let points =
        json!({"type": "point", "filled": true, "opacity": 1, "size": 80, "color": "blue"});
    let layers = layered(vec![json!({"type": "line", "color": "red"}), points]);
    assert_eq!(svg(&unit(line)), svg(&layers));
    // Hollow points and those that nobody sees.
    let hollow = json!({"type": "line", "point": {"filled": false, "fill": "white"}});
    assert!(svg(&unit(hollow)).contains("fill=\"#ffffff\" stroke=\"#4c78a8\""));
    svg(&unit(json!({"type": "line", "point": "transparent"})));
}

#[test]
fn an_area_below_an_overlay_fades_unless_an_opacity_is_given() {
    let faded = |mark: Value| svg(&unit(mark)).contains("fill-opacity=\"0.7\"");
    let line = json!({"color": "red"});
    assert!(faded(json!({"type": "area", "line": line})));
    assert!(!faded(json!({"type": "area", "line": line, "opacity": 1})));
    assert!(!faded(
        json!({"type": "area", "line": line, "fillOpacity": 1})
    ));
}

#[test]
fn the_configuration_gives_overlays_their_looks() {
    let configured = |mark: Value| {
        let mut spec = unit(mark);
        spec["config"] = json!({"area": {"line": {"color": "red"}}});
        svg(&spec)
    };
    let own = unit(json!({"type": "area", "line": {"color": "red"}}));
    assert_eq!(configured(json!("area")), svg(&own));
    let plain = unit(json!("area"));
    assert_eq!(
        configured(json!({"type": "area", "line": false})),
        svg(&plain)
    );
}

#[test]
fn overlays_work_inside_compositions() {
    let line = json!({"type": "line", "point": {"color": "red"}});
    let single = unit(line.clone());
    let count = |spec: &Value| svg(spec).matches("#ff0000").count();
    assert_eq!(count(&single), 3);
    assert_eq!(count(&layered(vec![line.clone(), json!("point")])), 3);
    assert_eq!(count(&json!({"hconcat": [single, unit(line)]})), 6);
}

#[test]
fn a_look_over_stacked_areas_is_an_error() {
    let mut spec = unit(json!({"type": "area", "line": {"color": "red"}}));
    spec["encoding"]["color"] = json!({"field": "k", "type": "nominal"});
    assert!(render(&spec, false).unwrap_err().contains("stack"));
    // Areas that do not stack leave the lines where they are.
    spec["encoding"]["y"]["stack"] = Value::Null;
    svg(&spec);
}

fn gradient() -> Value {
    json!({
        "gradient": "linear", "x1": 1, "y1": 1, "x2": 1, "y2": 0,
        "stops": [{"offset": 0, "color": "white"}, {"offset": 1, "color": "rgba(0, 128, 0, 0.5)"}]
    })
}

fn bars(mark: Value) -> Value {
    let x = json!({"field": "k", "type": "nominal"});
    json!({"data": rows(), "mark": mark, "encoding": {"x": x, "y": quantitative("b")}})
}

#[test]
fn a_gradient_spans_each_shape() {
    let definition = concat!(
        r##"<linearGradient id="fill0" x1="1" y1="1" x2="1" y2="0">"##,
        r##"<stop offset="0" stop-color="#ffffff"/>"##,
        r##"<stop offset="1" stop-color="#008000" stop-opacity="0.5"/></linearGradient>"##
    );
    let area = svg(&unit(
        json!({"type": "area", "color": gradient(), "opacity": 0.4}),
    ));
    assert!(area.contains(definition), "{area}");
    assert_eq!(
        area.matches(r##"fill="url(#fill0)" fill-opacity="0.4""##)
            .count(),
        1
    );
    let bars = svg(&bars(
        json!({"type": "bar", "fill": gradient(), "stroke": "red"}),
    ));
    assert_eq!(bars.matches("<linearGradient").count(), 1);
    assert_eq!(bars.matches(r##"fill="url(#fill0)""##).count(), 3);
    assert_eq!(bars.matches(r##"fill="none" stroke="#ff0000""##).count(), 3);
}

#[test]
fn colors_of_the_data_win_over_a_gradient_like_over_a_color() {
    let colored = |mark: Value| {
        let mut spec = bars(mark);
        spec["encoding"]["color"] = json!({"field": "k", "type": "nominal"});
        svg(&spec)
    };
    assert_eq!(
        colored(json!({"type": "bar", "color": gradient()})),
        colored(json!("bar"))
    );
    assert!(colored(json!({"type": "bar", "fill": gradient()})).contains("url(#fill0)"));
    let mut constant = bars(json!({"type": "bar", "color": gradient()}));
    constant["encoding"]["color"] = json!({"value": "red"});
    assert!(!svg(&constant).contains("linearGradient"));
}

#[test]
fn gradients_that_cannot_be_drawn_are_errors() {
    let error = |mark: Value| render(&bars(mark), false).unwrap_err();
    let radial = json!({"gradient": "radial", "stops": gradient()["stops"]});
    assert!(error(json!({"type": "bar", "color": radial})).contains("radial"));
    let empty = json!({"gradient": "linear", "stops": []});
    assert!(error(json!({"type": "bar", "color": empty})).contains("mark.color.stops"));
    let mut far = gradient();
    far["stops"][1]["offset"] = json!(2);
    assert!(error(json!({"type": "bar", "color": far})).contains("stops[1]"));
    assert!(error(json!({"type": "point", "color": gradient()})).contains("point"));
}

#[test]
fn raster_output_draws_gradients() {
    let spec = unit(json!({"type": "area", "color": {
        "gradient": "linear", "x1": 0, "x2": 1,
        "stops": [{"offset": 0, "color": "red"}, {"offset": 1, "color": "blue"}]
    }}));
    let chart = vegalite::parse(&spec.to_string(), true).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&chart, &measurer);
    let png = fulgur_chart::raster_direct::scene_to_png(&scene, 1.0, DEFAULT_FONT).unwrap();
    let image = tiny_skia::Pixmap::decode_png(&png).unwrap();
    let count = |is: fn(u8, u8) -> bool| {
        let pixels = image.pixels().iter();
        pixels
            .filter(|pixel| pixel.green() < 10 && is(pixel.red(), pixel.blue()))
            .count()
    };
    assert!(count(|red, blue| red > 200 && blue < 50) > 100);
    assert!(count(|red, blue| red < 50 && blue > 200) > 100);
    assert!(count(|red, blue| red.abs_diff(blue) < 20 && red > 100) > 100);
}

#[test]
fn points_over_an_area_stack_by_the_encoding_around_it() {
    let rows = json!({"values": [
        {"a": 1, "b": 3, "k": "u"}, {"a": 2, "b": 6, "k": "u"},
        {"a": 1, "b": 2, "k": "v"}, {"a": 2, "b": 5, "k": "v"}
    ]});
    let mark = json!({"type": "area", "point": {"size": 90}});
    let color = json!({"field": "k", "type": "nominal"});
    let (x, y) = (quantitative("a"), quantitative("b"));
    let whole = json!({"x": x, "y": y, "color": color});
    let expected = svg(&json!({"data": rows, "layer": [{"mark": mark, "encoding": whole}]}));
    for (around, own) in [
        (whole.clone(), json!({})),
        (json!({"color": color}), json!({"x": x, "y": y})),
        (json!({"x": x, "y": y}), json!({"color": color})),
    ] {
        let spec = json!({
            "data": rows, "encoding": around, "layer": [{"mark": mark, "encoding": own}]
        });
        assert_eq!(svg(&spec), expected, "{spec}");
    }
}

#[test]
fn a_line_over_an_area_takes_no_points_from_the_configuration() {
    let mut spec = unit(json!({"type": "area", "line": {"color": "red"}}));
    let plain = svg(&spec);
    for point in [json!(true), json!({"color": "green"})] {
        spec["config"] = json!({"line": {"point": point}});
        assert_eq!(render(&spec, false).expect("a chart"), plain);
    }
}

#[test]
fn only_a_mark_hides_its_points() {
    let mut spec = unit(json!("line"));
    spec["config"] = json!({"line": {"point": true}});
    let shown = svg(&spec);
    spec["config"] = json!({"line": {"point": "transparent"}});
    let circles = |svg: &str| svg.matches("<circle").count();
    assert!(circles(&shown) > 0);
    let found = render(&spec, false).expect("a chart");
    assert_eq!(circles(&found), circles(&shown));
}

#[test]
fn a_line_over_an_area_takes_a_stack_that_is_turned_off_around_it() {
    let mut spec = unit(json!({"type": "area", "line": {"color": "red"}}));
    spec["encoding"]["y"]["stack"] = Value::Null;
    let own = json!({"mark": spec["mark"], "encoding": spec["encoding"]});
    let expected = svg(&json!({"data": spec["data"], "layer": [own]}));
    let layered = json!({
        "data": spec["data"],
        "encoding": spec["encoding"],
        "layer": [{"mark": spec["mark"]}]
    });
    assert_eq!(render(&layered, true).expect("a chart"), expected);
}
