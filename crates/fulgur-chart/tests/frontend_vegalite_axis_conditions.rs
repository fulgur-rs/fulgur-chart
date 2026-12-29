//! Properties of Vega-Lite axes that depend on the tick.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::guard::{InputLimits, validate_spec};
use fulgur_chart::render::render_chart;

const DATA: &str = r#"{"values":[{"n":1,"v":-2,"t":"2012-01-01","c":"a"},{"n":2,"v":4,"t":"2013-07-01","c":"b"},{"n":10,"v":3,"t":"2014-01-01"}]}"#;

fn spec(field: &str, kind: &str, axis: &str, rest: &str) -> String {
    format!(
        r#"{{"width":200,"height":100,"mark":"point","data":{DATA},"encoding":{{"x":{{"field":"{field}","type":"{kind}","axis":{axis}}},"y":{{"field":"v","type":"quantitative","axis":null}}}}{rest}}}"#
    )
}

fn draw(json: &str) -> String {
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    let svg = render_chart(&lenient);
    assert_eq!(svg, render_chart(&strict));
    svg
}

fn drawn(field: &str, kind: &str, axis: &str) -> String {
    draw(&spec(field, kind, axis, ""))
}

/// The labels whose element has `part`.
fn labels_with(svg: &str, part: &str) -> Vec<String> {
    svg.split("<text")
        .skip(1)
        .filter_map(|text| {
            let (attributes, rest) = text.split_once('>')?;
            let label = rest.split_once("</text>")?.0;
            attributes.contains(part).then(|| label.to_owned())
        })
        .collect()
}

fn lines_with(svg: &str, part: &str) -> usize {
    svg.split("<line")
        .skip(1)
        .filter(|line| {
            line.split_once('>')
                .is_some_and(|(line, _)| line.contains(part))
        })
        .count()
}

#[test]
fn labels_depend_on_their_value() {
    let red = |field: &str, kind: &str, test: &str| {
        let axis = format!(
            r##"{{"title":null,"labelOverlap":false,"labelColor":{{"condition":{{"test":{test},"value":"#ff0000"}},"value":"#0000ff"}}}}"##
        );
        labels_with(&drawn(field, kind, &axis), "#ff0000")
    };
    // Numbers of an ordinal axis stay numbers.
    assert_eq!(red("n", "ordinal", r#""datum.value + 1 === 3""#), ["2"]);
    assert_eq!(
        red("n", "ordinal", r#"{"field":"value","lt":10}"#),
        ["1", "2"]
    );
    assert_eq!(red("v", "quantitative", r#""datum.value === 0""#), ["0"]);
    assert_eq!(
        red(
            "t",
            "temporal",
            r#"{"field":"value","timeUnit":"month","equal":1}"#
        ),
        ["2012", "2013", "2014"]
    );
    assert_eq!(
        red("c", "nominal", r#""!isValid(datum.value)""#),
        ["undefined"]
    );
    assert_eq!(red("c", "nominal", r#""datum.index == 1""#), ["b"]);
}

#[test]
fn lines_depend_on_their_tick() {
    let svg = drawn(
        "v",
        "quantitative",
        r##"{"title":null,"gridColor":{"condition":[{"test":"datum.value === 0","value":"#ff0000"},{"test":"datum.value === 2","value":"#00ff00"}],"value":"#0000ff"},"gridDash":{"condition":{"test":"datum.value > 0","value":[3,1]},"value":null},"tickSize":{"condition":{"test":"datum.value === 0","value":12},"value":3}}"##,
    );
    assert_eq!(lines_with(&svg, "#ff0000"), 1, "{svg}");
    assert_eq!(lines_with(&svg, "#00ff00"), 1, "{svg}");
    assert!(lines_with(&svg, "#0000ff") > 1, "{svg}");
    assert!(lines_with(&svg, "stroke-dasharray") > 1, "{svg}");
}

#[test]
fn an_opacity_for_all_ticks_works_on_conditional_colors() {
    let draw = |opacity: &str, color: &str| {
        drawn(
            "v",
            "quantitative",
            &format!(r#"{{"gridOpacity":{opacity},"gridColor":{color}}}"#),
        )
    };
    let always = |value: &str| {
        format!(r#"{{"condition":{{"test":"true","value":{value}}},"value":{value}}}"#)
    };
    let plain = draw("0.5", r#""red""#);
    assert_eq!(plain, draw("0.5", &always(r#""red""#)));
    assert_eq!(plain, draw(&always("0.5"), r#""red""#));
    assert_eq!(plain, draw(&always("0.5"), &always(r#""red""#)));
}

#[test]
fn config_sets_conditions() {
    let condition =
        r##"{"condition":{"test":"datum.value === 2","value":"#ff0000"},"value":"#0000ff"}"##;
    let own = spec(
        "n",
        "ordinal",
        &format!(r#"{{"labelColor":{condition}}}"#),
        "",
    );
    for member in ["axis", "axisX", "axisBottom", "axisPoint"] {
        let config = format!(r#","config":{{"{member}":{{"labelColor":{condition}}}}}"#);
        assert_eq!(
            draw(&own),
            draw(&spec("n", "ordinal", "{}", &config)),
            "{member}"
        );
    }
    // What the axis says itself wins.
    let config = format!(r#","config":{{"axis":{{"labelColor":{condition}}}}}"#);
    let svg = draw(&spec(
        "n",
        "ordinal",
        r##"{"labelColor":"#00ff00"}"##,
        &config,
    ));
    assert!(!svg.contains("#ff0000"), "{svg}");
}

#[test]
fn config_only_tries_conditions_that_can_apply() {
    // The y axis of numbers has nothing that these could read.
    let color = r##"{"condition":{"test":"datum.value[0].length > 0","value":"#ff0000"},"value":"#0000ff"}"##;
    let y = r#""y":{"field":"n","type":"quantitative""#;
    let chart = |member: &str, axis: &str| {
        format!(
            r#"{{"mark":"point","data":{{"values":[{{"c":"a","n":1}}]}},"encoding":{{"x":{{"field":"c","type":"nominal"}},{y}{axis}}}}},"config":{{"{member}":{{"labelColor":{color}}}}}}}"#
        )
    };
    for member in ["axisX", "axisBottom", "axisPoint", "axisXDiscrete"] {
        assert_eq!(labels_with(&draw(&chart(member, "")), "#ff0000"), ["a"]);
    }
    for axis in [r#","axis":null"#, r#","axis":{"labelColor":"black"}"#] {
        assert_eq!(labels_with(&draw(&chart("axis", axis)), "#ff0000"), ["a"]);
    }
    let error = vegalite::parse(&chart("axis", ""), false).unwrap_err();
    assert!(
        error.contains("config.axis.labelColor.condition.test"),
        "{error}"
    );
}

#[test]
fn a_channel_of_config_beats_its_side() {
    let red = r##"{"condition":{"test":"datum.value === 2","value":"#ff0000"},"value":"#0000ff"}"##;
    let green = r##""#00ff00""##;
    let labels = |channel: &str, side: &str, color: &str| {
        let config = format!(
            r#","config":{{"axisX":{{"labelColor":{channel}}},"axisBottom":{{"labelColor":{side}}}}}"#
        );
        labels_with(&draw(&spec("n", "ordinal", "{}", &config)), color)
    };
    assert_eq!(labels(red, green, "#ff0000"), ["2"]);
    assert_eq!(labels(red, green, "#0000ff"), ["1", "10"]);
    // Vega reads the side then, but knows no conditions.
    assert_eq!(labels(green, red, "#0000ff"), ["1", "2", "10"]);
}

#[test]
fn a_side_of_config_can_draw_nothing() {
    let nothing = |property: &str, usual: &str| {
        format!(
            r#""{property}":{{"condition":{{"test":"datum.index < 0.5","value":{usual}}},"value":null}}"#
        )
    };
    let properties = [
        nothing("gridColor", r#""red""#),
        nothing("tickColor", r#""red""#),
        nothing("labelColor", r##""#ff0000""##),
        nothing("gridDash", "[2,2]"),
        nothing("tickDash", "[2,2]"),
    ]
    .join(",");
    let y = r#"{"field":"v","type":"quantitative","axis":{"title":null}}"#;
    let layer = format!(r#"{{"mark":"point","encoding":{{"y":{y}}}}}"#);
    for (side, red) in [("axisLeft", true), ("axisRight", false), ("axisTop", false)] {
        let config = format!(r#","config":{{"{side}":{{{properties}}}}}"#);
        let unit = draw(&format!(
            r#"{{"mark":"point","data":{DATA},"encoding":{{"y":{y}}}{config}}}"#
        ));
        assert_eq!(!labels_with(&unit, "#ff0000").is_empty(), red, "{side}");
        let moved = draw(&format!(
            r#"{{"data":{DATA},"layer":[{layer},{layer}],"resolve":{{"scale":{{"y":"independent"}}}}{config}}}"#
        ));
        assert_eq!(!labels_with(&moved, "#ff0000").is_empty(), red, "{side}");
    }
}

#[test]
fn a_moved_axis_keeps_the_conditions_of_its_first_side() {
    let red = |side: &str| {
        let layer = r#"{"mark":"point","encoding":{"y":{"field":"v","type":"quantitative","axis":{"title":null}}}}"#;
        let json = format!(
            r##"{{"height":100,"data":{DATA},"layer":[{layer},{layer}],"resolve":{{"scale":{{"y":"independent"}}}},"config":{{"{side}":{{"labelColor":{{"condition":{{"test":"datum.value === 0","value":"#ff0000"}},"value":"#0000ff"}}}}}}}}"##
        );
        let svg = draw(&json);
        (
            labels_with(&svg, "#ff0000").len(),
            labels_with(&svg, "#0000ff").len() + labels_with(&svg, "#ff0000").len(),
            svg.matches("<text").count(),
        )
    };
    let (both, colored, all) = red("axisLeft");
    assert_eq!((both, colored), (2, all));
    let (none, colored, all) = red("axisRight");
    assert_eq!((none, colored * 2), (0, all));
}

#[test]
fn tests_run_to_their_end_wherever_they_apply() {
    let many: Vec<String> = (1000..3000).map(|value| value.to_string()).collect();
    let axis = format!(
        r##"{{"title":null,"values":[0,2,4],"labelColor":{{"condition":{{"test":{{"and":[{{"field":"index","gt":0}},{{"not":{{"field":"value","oneOf":[{}]}}}}]}},"value":"#ff0000"}},"value":"#0000ff"}}}}"##,
        many.join(",")
    );
    assert_eq!(
        labels_with(&drawn("v", "quantitative", &axis), "#ff0000"),
        ["2", "4"]
    );
}

#[test]
fn invisible_ticks_take_no_room() {
    let width = |axis: &str| {
        let svg = drawn(
            "v",
            "quantitative",
            &format!(r#"{{"labels":false,"title":null,"tickSize":5{axis}}}"#),
        );
        svg.split_once("height=\"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(height, _)| height.to_owned())
    };
    let hidden = width(
        r#","tickWidth":20,"tickColor":{"condition":{"test":"true","value":null},"value":"red"}"#,
    );
    assert_ne!(hidden, width(r#","tickWidth":20"#));
    assert_eq!(hidden, width(r#","tickWidth":0"#));
    // Vega counts lines that only have a transparent color.
    assert_eq!(
        width(r#","tickWidth":20,"tickColor":"transparent""#),
        width(r#","tickWidth":20"#)
    );
}

#[test]
fn values_have_the_limits_of_constants() {
    for (property, value, part) in [
        (
            "labelFont",
            format!("\"{}\"", "A".repeat(100_000)),
            "ticks.font.family length 100000 bytes exceeds limit",
        ),
        (
            "labelFontStyle",
            format!("\"{}\"", "A".repeat(100_000)),
            "ticks.font.style length",
        ),
        ("gridWidth", "1e300".to_owned(), "grid.lineWidth must be"),
        ("tickWidth", "1e300".to_owned(), "grid.tickWidth must be"),
        ("tickSize", "1e300".to_owned(), "grid.tickLength must be"),
        ("labelPadding", "1e300".to_owned(), "ticks.padding must be"),
    ] {
        let usual = if value.starts_with('"') {
            "\"serif\""
        } else {
            "1"
        };
        let axis = format!(
            r#"{{"{property}":{{"condition":{{"test":"true","value":{value}}},"value":{usual}}}}}"#
        );
        let chart = vegalite::parse(&spec("v", "quantitative", &axis, ""), true).expect(property);
        let error = validate_spec(&chart, &InputLimits::default()).expect_err(property);
        assert!(error.contains(part), "{property}: {error}");
    }
}

#[test]
fn layers_and_facets_take_conditions() {
    let x = r##"{"field":"n","type":"ordinal","axis":{"labelColor":{"condition":{"test":"datum.value === 2","value":"#ff0000"},"value":"#0000ff"}}}"##;
    let y = r#"{"field":"v","type":"quantitative"}"#;
    let layer = format!(
        r#"{{"data":{DATA},"layer":[{{"mark":"point","encoding":{{"x":{{"field":"n","type":"ordinal"}},"y":{y}}}}},{{"mark":"point","encoding":{{"x":{x},"y":{y}}}}}]}}"#
    );
    assert_eq!(labels_with(&draw(&layer), "#ff0000"), ["2"]);
    let facet = format!(
        r#"{{"data":{DATA},"facet":{{"row":{{"field":"c"}}}},"spec":{{"mark":"point","encoding":{{"x":{x},"y":{y}}}}}}}"#
    );
    assert_eq!(labels_with(&draw(&facet), "#ff0000"), ["2"]);
}

#[test]
fn what_cannot_be_read_is_an_error() {
    for (axis, part) in [
        (
            r#"{"gridColor":{"condition":{"test":"datum.value ===","value":"red"},"value":"blue"}}"#,
            "encoding.x.axis.gridColor.condition.test",
        ),
        (
            r#"{"gridColor":{"condition":{"value":"red"},"value":"blue"}}"#,
            "must be an expression or a predicate",
        ),
        (
            r#"{"gridColor":{"condition":{"param":"p","value":"red"},"value":"blue"}}"#,
            "gridColor.condition",
        ),
        (
            r#"{"gridColor":{"condition":{"test":"true","value":"red"}}}"#,
            "gridColor must have a condition and a value",
        ),
        (
            r#"{"gridColor":{"condition":{"test":"true","value":3},"value":"blue"}}"#,
            "encoding.x.axis.gridColor.condition.value must be a color",
        ),
        (
            r#"{"gridColor":{"condition":[{"test":"true","value":"red"},{"test":"true","value":3}],"value":"blue"}}"#,
            "encoding.x.axis.gridColor.condition[1].value must be a color",
        ),
        (
            r#"{"gridColor":{"condition":{"test":"true","value":"red"},"value":3}}"#,
            "encoding.x.axis.gridColor.value must be a color",
        ),
        (
            r#"{"gridWidth":{"condition":{"test":"true","value":null},"value":1}}"#,
            "must not be null",
        ),
        (
            r#"{"domainColor":{"condition":{"test":"true","value":"red"},"value":"blue"}}"#,
            "domainColor with a condition or a signal is not supported",
        ),
    ] {
        let json = spec("v", "quantitative", axis, "");
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(axis);
            assert!(error.contains(part), "{axis}: {error}");
        }
    }
    let config = r#","config":{"axisX":{"gridColor":{"condition":{"test":"now()","value":"red"},"value":"blue"}}}"#;
    let error = vegalite::parse(&spec("v", "quantitative", "{}", config), false).unwrap_err();
    assert!(
        error.contains("config.axisX.gridColor.condition.test"),
        "{error}"
    );
}
