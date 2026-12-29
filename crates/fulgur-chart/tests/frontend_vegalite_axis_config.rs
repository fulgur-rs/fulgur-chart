//! Vega-Lite `config.axis`, `config.axisX`, `config.axisBand`, ...: the defaults of position
//! axes.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;

const DATA: &str = r#"{"values":[{"a":"A","b":28},{"a":"B","b":55},{"a":"C","b":91}]}"#;

fn parse_both(json: &str) -> ChartSpec {
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn svg(json: &str) -> String {
    fulgur_chart::render::render_chart(&parse_both(json))
}

/// Bars with `x` and `y` as the `axis` of the channels.
fn bars(config: &str, x: &str, y: &str) -> String {
    format!(
        r#"{{"width":300,"height":200,"mark":"bar","data":{DATA},"encoding":{{"x":{{"field":"a","type":"nominal","axis":{x}}},"y":{{"field":"b","type":"quantitative","axis":{y}}}}},"config":{config}}}"#
    )
}

/// Draws both and expects the same picture.
fn assert_same(config: &str, x: &str, y: &str) {
    assert_eq!(
        svg(&bars(config, "{}", "{}")),
        svg(&bars("{}", x, y)),
        "{config}"
    );
}

#[test]
fn config_sets_the_defaults_of_the_axes() {
    let red = r##"{"labelColor":"#ff0000","grid":true,"tickSize":9}"##;
    assert_same(&format!(r#"{{"axis":{red}}}"#), red, red);
    assert_same(&format!(r#"{{"axisX":{red}}}"#), red, "{}");
    assert_same(&format!(r#"{{"axisY":{red}}}"#), "{}", red);
    assert_same(&format!(r#"{{"axisBottom":{red}}}"#), red, "{}");
    assert_same(&format!(r#"{{"axisLeft":{red}}}"#), "{}", red);
    assert_same(&format!(r#"{{"axisBand":{red}}}"#), red, "{}");
    assert_same(&format!(r#"{{"axisDiscrete":{red}}}"#), red, "{}");
    assert_same(&format!(r#"{{"axisQuantitative":{red}}}"#), "{}", red);
    assert_same(&format!(r#"{{"axisYQuantitative":{red}}}"#), "{}", red);
    // None of the two axes is of these kinds.
    for other in [
        "axisTop",
        "axisRight",
        "axisPoint",
        "axisTemporal",
        "axisXQuantitative",
        "axisYBand",
    ] {
        assert_same(&format!(r#"{{"{other}":{red}}}"#), "{}", "{}");
    }
}

#[test]
fn narrower_defaults_win() {
    let size = |size: u32| format!(r#"{{"tickSize":{size}}}"#);
    let config = |members: &[(&str, u32)]| {
        let members: Vec<String> = members
            .iter()
            .map(|(name, value)| format!(r#""{name}":{}"#, size(*value)))
            .collect();
        format!("{{{}}}", members.join(","))
    };
    let mut members = vec![("axis", 1)];
    for (name, value) in [
        ("axisX", 2),
        ("axisBottom", 3),
        ("axisDiscrete", 4),
        ("axisBand", 5),
        ("axisXDiscrete", 6),
        ("axisXBand", 7),
    ] {
        members.push((name, value));
        assert_same(&config(&members), &size(value), &size(1));
    }
    // The channel beats the side for what Vega-Lite resolves itself.
    assert_same(
        r#"{"axisX":{"grid":true},"axisBottom":{"grid":false}}"#,
        r#"{"grid":true}"#,
        "{}",
    );
    // The axis itself beats them all.
    assert_eq!(
        svg(&bars(&config(&members), &size(12), &size(12))),
        svg(&bars("{}", &size(12), &size(12)))
    );
}

#[test]
fn sides_follow_the_orient_of_the_axis() {
    let red = r##"{"labelColor":"#ff0000"}"##;
    let config = format!(r#"{{"axisTop":{red},"axisX":{{"orient":"top"}}}}"#);
    assert_same(
        &config,
        r##"{"orient":"top","labelColor":"#ff0000"}"##,
        "{}",
    );
    assert_eq!(
        svg(&bars(
            &format!(r#"{{"axisRight":{red}}}"#),
            "{}",
            r#"{"orient":"right"}"#
        )),
        svg(&bars(
            "{}",
            "{}",
            r##"{"orient":"right","labelColor":"#ff0000"}"##
        ))
    );
}

#[test]
fn a_kind_of_scale_can_move_the_axis() {
    let hidden = r#"{"labels":false}"#;
    for (side, y) in [
        ("axisRight", r#"{"orient":"right","labels":false}"#),
        ("axisLeft", r#"{"orient":"right"}"#),
    ] {
        assert_same(
            &format!(r#"{{"axisYQuantitative":{{"orient":"right"}},"{side}":{hidden}}}"#),
            "{}",
            y,
        );
    }
}

#[test]
fn an_orient_of_all_axes_is_for_those_that_have_the_side() {
    for orient in ["left", "right", "top", "bottom"] {
        let own = format!(r#"{{"orient":"{orient}"}}"#);
        let (x, y) = match orient {
            "left" | "right" => ("{}", own.as_str()),
            _ => (own.as_str(), "{}"),
        };
        assert_same(&format!(r#"{{"axis":{own}}}"#), x, y);
    }
}

#[test]
fn config_titles_and_disable_give_way_to_the_axis() {
    let chart = parse_both(&bars(r#"{"axis":{"title":null}}"#, "{}", "{}"));
    assert!(chart.x_axis.title.is_none() && chart.y_axis.title.is_none());
    let chart = parse_both(&bars(
        r#"{"axis":{"title":null}}"#,
        r#"{"title":"Letter"}"#,
        "{}",
    ));
    assert_eq!(chart.x_axis.title.expect("x title").text, "Letter");
    let out = svg(&bars(r#"{"axis":{"disable":true}}"#, "null", "null"));
    assert!(!out.contains("<text"), "{out}");
}

/// The left ends of the grid lines of the y axis, in the order they are drawn.
fn grid_starts(json: &str) -> Vec<f64> {
    use fulgur_chart::scene::Prim;
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene(&parse_both(json), &measurer);
    fn visit(items: &[Prim], found: &mut Vec<f64>) {
        for item in items {
            match item {
                Prim::Group { children, .. } => visit(children, found),
                Prim::Line { x1, x2, .. } if (x2 - x1).abs() > 100.0 => found.push(*x1),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    visit(&scene.items, &mut found);
    found
}

#[test]
fn an_offset_of_the_config_moves_the_grid_lines_too() {
    let hidden = r#""axisX":{"domain":false}"#;
    let starts = |config: &str, y: &str| grid_starts(&bars(config, "{}", y));
    let config = format!(r#"{{"axisY":{{"offset":10}},{hidden}}}"#);
    let plain = starts(&format!("{{{hidden}}}"), "{}");
    let moved = starts(&config, "{}");
    assert!(!plain.is_empty());
    assert_eq!(moved, plain.iter().map(|x| x - 10.0).collect::<Vec<_>>());
    // Not if another `offset` overrides it.
    assert_eq!(starts(&config, r#"{"offset":0}"#), plain);
    let config =
        format!(r#"{{"axisY":{{"offset":10}},"axisQuantitative":{{"offset":3}},{hidden}}}"#);
    assert_eq!(starts(&config, "{}"), plain);
}

#[test]
fn views_of_a_composition_take_the_defaults_of_the_whole_spec() {
    let red = r##"{"labelColor":"#ff0000"}"##;
    let composed = |kind: &str, config: &str, inner: &str, y: &str| {
        let view = format!(
            r#"{{"mark":"point","encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative","axis":{y}}}}}{inner}}}"#
        );
        format!(r#"{{"data":{DATA},"{kind}":[{view},{view}],"config":{config}}}"#)
    };
    for kind in ["layer", "hconcat", "vconcat"] {
        let config = format!(r#"{{"axisY":{red}}}"#);
        assert_eq!(
            svg(&composed(kind, &config, "", "{}")),
            svg(&composed(kind, "{}", "", red)),
            "{kind}"
        );
    }
}

#[test]
fn axes_that_a_layer_moves_take_the_defaults_of_their_new_side() {
    let layered = |config: &str, first: &str, second: &str| {
        let view = |field: &str, y: &str| {
            format!(
                r#"{{"mark":"point","encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"{field}","type":"quantitative","axis":{y}}}}}}}"#
            )
        };
        format!(
            r#"{{"data":{DATA},"layer":[{},{}],"resolve":{{"scale":{{"y":"independent"}}}},"config":{config}}}"#,
            view("b", first),
            view("b", second)
        )
    };
    let look = r##"{"labels":false,"tickColor":"#ff0000","titleColor":"#0000ff","tickSize":9}"##;
    // The first axis is on the left, and the second one moves to the right.
    for (side, first, second) in [
        ("axisLeft", look, "{}"),
        ("axisRight", "{}", look),
        ("axisY", look, look),
    ] {
        assert_eq!(
            svg(&layered(&format!(r#"{{"{side}":{look}}}"#), "{}", "{}")),
            svg(&layered("{}", first, second)),
            "{side}"
        );
    }
    // A shared axis goes by the side that any of the layers chooses.
    let shared = |config: &str, first: &str, second: &str| {
        layered(config, first, second).replace("independent", "shared")
    };
    let right = r#"{"orient":"right"}"#;
    for config in [
        format!(r#"{{"axisLeft":{look}}}"#),
        r#"{"axisLeft":{"title":null,"offset":9,"minExtent":60,"tickCount":2}}"#.to_owned(),
    ] {
        assert_eq!(
            svg(&shared(&config, "{}", right)),
            svg(&shared("{}", "{}", right)),
            "{config}"
        );
    }
    // An `orient` of the config is where they start: the second one moves to the left.
    assert_eq!(
        svg(&layered(r#"{"axisY":{"orient":"right"}}"#, "{}", "{}")),
        svg(&layered(
            "{}",
            r#"{"orient":"right"}"#,
            r#"{"orient":"left"}"#
        ))
    );
    // Only the first axis draws the grid lines of the config.
    assert_eq!(
        svg(&layered(r#"{"axisY":{"grid":true}}"#, "{}", "{}")),
        svg(&layered("{}", "{}", "{}"))
    );
}

#[test]
fn members_are_checked() {
    for (config, message) in [
        (r#"{"axis":3}"#, "config.axis must be an object"),
        (r#"{"axisX":[]}"#, "config.axisX must be an object"),
        (r#"{"axisY":{"tickSize":"big"}}"#, "config.axisY.tickSize"),
        (
            r#"{"axisBand":{"grid":1}}"#,
            "config.axisBand.grid must be a boolean",
        ),
    ] {
        for strict in [false, true] {
            let error = vegalite::parse(&bars(config, "{}", "{}"), strict).unwrap_err();
            assert!(error.contains(message), "{config}: {error}");
        }
    }
    for (config, message) in [
        (
            r#"{"axisY":{"tickLength":3}}"#,
            "unknown key: config.axisY.tickLength",
        ),
        (
            r#"{"axis":{"values":[1]}}"#,
            "unknown key: config.axis.values",
        ),
    ] {
        let json = bars(config, "{}", "{}");
        let error = vegalite::parse(&json, true).unwrap_err();
        assert!(error.contains(message), "{config}: {error}");
        assert_eq!(
            vegalite::parse(&json, false).unwrap(),
            parse_both(&bars("{}", "{}", "{}"))
        );
    }
}

#[test]
fn binned_axes_tick_on_every_bin() {
    // 120 px ask for 3 ticks, but Vega never takes fewer than there are bins.
    let json = r#"{"width":120,"height":200,"mark":"bar",
        "data":{"values":[{"v":1},{"v":12},{"v":13},{"v":18},{"v":24}]},
        "encoding":{"x":{"field":"v","type":"quantitative","bin":{"step":4}},"y":{"aggregate":"count"}}}"#;
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let model = fulgur_chart::model::build_model(&parse_both(json), &measurer);
    let model = serde_json::to_value(&model).unwrap();
    assert_eq!(
        model["axes"]["x"]["ticks"],
        serde_json::json!([0.0, 4.0, 8.0, 12.0, 16.0, 20.0, 24.0]),
        "{model}"
    );
}
