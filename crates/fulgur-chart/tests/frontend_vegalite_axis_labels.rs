//! What the labels of Vega-Lite axes say: time formats, tick intervals and `labelExpr`.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;

const MONTHS: &str = r#"{"values":[{"t":"2012-01-01","v":3,"n":1.3e12},{"t":"2012-07-01","v":8,"n":1.35e12},{"t":"2014-01-01","v":5,"n":1.4e12}]}"#;
const V: &str = r#"{"field":"v","type":"quantitative"}"#;

fn view(x: &str) -> String {
    format!(
        r#"{{"width":300,"height":100,"mark":"point","data":{MONTHS},"encoding":{{"x":{x},"y":{V}}}}}"#
    )
}

/// The texts of the image, without those of the y axis and the titles.
fn labels(x: &str) -> Vec<String> {
    let json = view(&x.replacen('{', r#"{"title":null,"#, 1)).replace(
        V,
        r#"{"field":"v","type":"quantitative","title":null,"axis":{"labels":false}}"#,
    );
    let lenient = vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    let svg = fulgur_chart::render::render_chart(&lenient);
    assert_eq!(svg, fulgur_chart::render::render_chart(&strict));
    svg.split("<text")
        .skip(1)
        .map(|text| {
            let text = text.split_once('>').unwrap().1;
            text.split_once("</text>").unwrap().0.to_owned()
        })
        .collect()
}

fn time(axis: &str) -> Vec<String> {
    labels(&format!(
        r#"{{"field":"t","type":"temporal","axis":{axis}}}"#
    ))
}

#[track_caller]
fn assert_error(x: &str, part: &str) {
    let error = vegalite::parse(&view(x), false).expect_err(x);
    assert!(error.contains(part), "{x}: {error}");
}

#[test]
fn dates_take_time_formats() {
    assert_eq!(
        time(r#"{"tickCount":"year","format":"%b '%y"}"#),
        ["Jan '12", "Jan '13", "Jan '14"]
    );
    // Only the units that the object names change.
    assert_eq!(
        time(r#"{"tickCount":{"interval":"month","step":6},"format":{"quarter":"%m"}}"#),
        ["2012", "07", "2013", "07", "2014"]
    );
    assert_eq!(
        labels(
            r#"{"field":"n","type":"ordinal","axis":{"formatType":"time","format":"%Y","labelAngle":0}}"#
        ),
        ["2011", "2012", "2014"]
    );
}

#[test]
fn time_units_choose_format_and_ticks() {
    // Vega-Lite puts ticks at least a year apart.
    assert_eq!(
        labels(r#"{"timeUnit":"year","field":"t","type":"temporal"}"#),
        ["2012", "2013", "2014"]
    );
    assert_eq!(
        labels(
            r#"{"timeUnit":"yearquarter","field":"t","type":"ordinal","axis":{"labelAngle":0}}"#
        ),
        ["2012 Q1", "2012 Q3", "2014 Q1"]
    );
    assert_eq!(
        labels(
            r#"{"timeUnit":"yearmonth","field":"t","type":"ordinal","axis":{"labelAngle":0,"format":"%m/%Y"}}"#
        ),
        ["01/2012", "07/2012", "01/2014"]
    );
}

#[test]
fn intervals_that_an_axis_cannot_hold_fall_back() {
    let many = time(r#"{"tickCount":"millisecond","format":"%Y"}"#);
    assert!(!many.is_empty() && many.len() < 20, "{many:?}");
}

#[test]
fn expressions_write_labels() {
    // An array writes lines, an empty one leaves the others in place.
    assert_eq!(
        time(
            r#"{"tickCount":{"interval":"month","step":6},"labelExpr":"[timeFormat(datum.value, '%b'), month(datum.value) == 0 ? year(datum.value) : '']"}"#
        ),
        ["Jan", "2012", "Jul", "Jan", "2013", "Jul", "Jan", "2014"]
    );
    assert_eq!(
        labels(
            r#"{"field":"v","type":"quantitative","axis":{"values":[0,4,8],"format":".1f","labelExpr":"datum.index + ': ' + datum.label + '/' + datum.value"}}"#
        ),
        ["0: 0.0/0", "0.5: 4.0/4", "1: 8.0/8"]
    );
    // Categories keep the type that they have in the data.
    assert_eq!(
        labels(
            r#"{"field":"v","type":"ordinal","axis":{"labelAngle":0,"labelExpr":"datum.value + 1"}}"#
        ),
        ["4", "6", "9"]
    );
    assert_eq!(
        labels(
            r#"{"timeUnit":"month","field":"t","type":"ordinal","axis":{"labelAngle":0,"labelExpr":"month(datum.value) + datum.label"}}"#
        ),
        ["0Jan", "6Jul"]
    );
    assert!(time(r#"{"labelExpr":"null"}"#).is_empty());
}

#[test]
fn expressions_work_in_layers_and_facets() {
    let x = r#"{"field":"v","type":"quantitative","axis":{"labelExpr":"datum.label + 'km'"}}"#;
    for json in [
        format!(
            r#"{{"data":{MONTHS},"layer":[{{"mark":"point","encoding":{{"x":{x},"y":{V}}}}},{{"mark":"point","encoding":{{"x":{V},"y":{V}}}}}]}}"#
        ),
        format!(
            r#"{{"data":{MONTHS},"mark":"point","encoding":{{"row":{{"field":"t"}},"x":{x},"y":{V}}}}}"#
        ),
    ] {
        let spec = vegalite::parse(&json, true).unwrap();
        let svg = fulgur_chart::render::render_chart(&spec);
        assert!(svg.contains(">0km<"), "{json}");
    }
}

#[test]
fn what_cannot_be_done_is_an_error() {
    for (axis, part) in [
        (r#"{"labelExpr":3}"#, "labelExpr must be a string"),
        (r#"{"labelExpr":"datum."}"#, "encoding.x.axis.labelExpr"),
        (r#"{"labelExpr":"now()"}"#, "now()"),
        (r#"{"format":{"decade":"%Y"}}"#, "decade"),
        (r#"{"format":3}"#, "must be a string or an object"),
        (r#"{"formatType":"mine"}"#, "formatType"),
        (r#"{"tickCount":"fortnight"}"#, "tickCount"),
    ] {
        assert_error(
            &format!(r#"{{"field":"t","type":"temporal","axis":{axis}}}"#),
            part,
        );
    }
    assert_error(
        r#"{"field":"v","type":"quantitative","axis":{"tickCount":"month"}}"#,
        "time scale",
    );
}

#[test]
fn work_of_expressions_is_limited() {
    let mut deep = "datum.label".to_owned();
    for _ in 0..30 {
        deep = format!("({deep} + {deep})");
        if deep.len() > 100_000 {
            break;
        }
    }
    assert_error(
        &format!(r#"{{"field":"v","type":"quantitative","axis":{{"labelExpr":"{deep}"}}}}"#),
        "labelExpr",
    );
}

#[test]
fn bars_label_dates_by_their_unit() {
    let json = view(r#"{"timeUnit":"month","field":"t","type":"temporal"}"#)
        .replace(r#""mark":"point""#, r#""mark":"bar""#);
    let svg = fulgur_chart::render::render_chart(&vegalite::parse(&json, true).unwrap());
    assert!(svg.contains(">Jan<") && svg.contains(">Jul<"), "{svg}");
}

fn drawn(json: &str) -> String {
    let spec = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    fulgur_chart::render::render_chart(&spec)
}

/// Views that share a scale show categories of each other.
#[test]
fn categories_of_other_views_keep_their_type() {
    let x = r#"{"field":"n","type":"ordinal","axis":{"labelExpr":"datum.value + 1"}}"#;
    let facets = drawn(&format!(
        r#"{{"data":{{"values":[{{"n":3,"g":"a","v":1}},{{"n":2,"g":"b","v":2}}]}},"facet":{{"row":{{"field":"g"}}}},"spec":{{"mark":"point","encoding":{{"x":{x},"y":{V}}}}}}}"#
    ));
    assert!(
        facets.contains(">3<") && !facets.contains(">21<"),
        "{facets}"
    );

    let domain = x.replace("\"axis\"", r#""scale":{"domain":[1,2,3]},"axis""#);
    let more = drawn(&format!(
        r#"{{"mark":"point","data":{{"values":[{{"n":1,"v":1}},{{"n":2,"v":2}}]}},"encoding":{{"x":{domain},"y":{V}}}}}"#
    ));
    assert!(more.contains(">4<") && !more.contains(">31<"), "{more}");
}

#[test]
fn null_and_dates_as_text_are_read_as_vega_does() {
    let view = |axis: &str, first: &str, second: &str| {
        drawn(&format!(
            r#"{{"mark":"point","data":{{"values":[{{"n":{first},"v":1}},{{"n":{second},"v":2}}]}},"encoding":{{"x":{{"field":"n","type":"ordinal","axis":{axis}}},"y":{V}}}}}"#
        ))
    };
    let named = view(
        r#"{"labelExpr":"datum.value == null ? 'none' : datum.label"}"#,
        "null",
        "3",
    );
    assert!(named.contains(">none<") && named.contains(">3<"), "{named}");
    assert!(view(r#"{"format":".1f"}"#, "null", "3").contains(">3.0<"));
    let dates = view(
        r#"{"formatType":"time","format":"%b %Y"}"#,
        r#""2012-01-01""#,
        r#""2013-03-05""#,
    );
    assert!(dates.contains(">Jan 2012<") && dates.contains(">Mar 2013<"));
}

#[test]
fn config_sets_time_intervals() {
    let with = |config: &str| {
        let x = r#"{"field":"t","type":"temporal"}"#;
        let json = view(x);
        let open = json.strip_suffix('}').unwrap();
        drawn(&format!(r#"{open},"config":{config}}}"#))
    };
    let yearly = with(r#"{"axis":{"tickCount":"year"}}"#);
    assert!(yearly.contains(">2013<") && !yearly.contains(">July<"));
    let json = view(r#"{"field":"t","type":"temporal"}"#).replacen(
        '{',
        r#"{"config":{"axisX":{"tickCount":"fortnight"}},"#,
        1,
    );
    assert!(vegalite::parse(&json, false).is_err());
}

/// Vega-Lite counts ticks by the size of the view unless all layers leave them to Vega.
#[test]
fn layers_with_and_without_a_unit_count_ticks_by_size() {
    let data = r#"{"values":[{"t":"2012-01-01T00:00Z","v":1},{"t":"2012-01-02T18:00Z","v":2}]}"#;
    let layers = |first: &str, second: &str| {
        let layer = |unit: &str| {
            format!(
                r#"{{"mark":"point","encoding":{{"x":{{{unit}"field":"t","type":"temporal"}},"y":{V}}}}}"#
            )
        };
        let svg = drawn(&format!(
            r#"{{"width":200,"data":{data},"layer":[{},{}]}}"#,
            layer(first),
            layer(second)
        ));
        svg.matches("<text").count()
    };
    let hours = r#""timeUnit":"hours","#;
    assert_eq!(layers(hours, ""), layers("", ""));
    assert_eq!(layers("", hours), layers("", ""));

    let x = r#"{"timeUnit":"hours","field":"t","type":"temporal"}"#;
    let counted = x.replace('}', r#","axis":{"tickCount":10}}"#);
    let twice = |x: &str| {
        let layer = format!(r#"{{"mark":"point","encoding":{{"x":{x},"y":{V}}}}}"#);
        drawn(&format!(
            r#"{{"width":200,"data":{data},"layer":[{layer},{layer}]}}"#
        ))
    };
    assert_eq!(twice(x), twice(&counted));
}

#[test]
fn layers_with_their_own_data_keep_the_type_of_categories() {
    let layer = |n: u32, axis: &str| {
        format!(
            r#"{{"mark":"point","data":{{"values":[{{"n":{n},"v":1}}]}},"encoding":{{"x":{{"field":"n","type":"ordinal"{axis}}},"y":{V}}}}}"#
        )
    };
    let first = layer(11, r#","axis":{"labelExpr":"datum.value + 1"}"#);
    let svg = drawn(&format!(r#"{{"layer":[{first},{}]}}"#, layer(22, "")));
    assert!(svg.contains(">12<") && svg.contains(">23<"), "{svg}");
}

#[test]
fn unknown_intervals_take_the_default_ticks() {
    // Vega reads no shortest distance without a number of ticks.
    assert_eq!(
        time(r#"{"tickCount":"hour","tickMinStep":4e10}"#),
        time("{}")
    );
}

#[test]
fn numbers_and_dates_of_one_field_stay_apart() {
    let x = |kind: &str| {
        format!(
            r#""mark":"bar","width":300,"encoding":{{"x":{{"field":"m","type":"{kind}","axis":{{"labelExpr":"isDate(datum.value)?'D':'N'+datum.value","labelOverlap":false}}}},"y":{{"field":"v","type":"quantitative"}}}}"#
        )
    };
    let data = r#""data":{"values":[{"m":1325376000000,"g":"a","v":1},{"m":1328832000000,"g":"b","v":2}]}"#;
    let faceted = format!(
        r#"{{{data},"facet":{{"row":{{"field":"g"}}}},"spec":{{{}}}}}"#,
        x("ordinal")
    );
    let dates = format!("{{{data},{}}}", x("temporal"));
    for views in [format!("{faceted},{dates}"), format!("{dates},{faceted}")] {
        let svg = drawn(&format!(r#"{{"vconcat":[{views}]}}"#));
        assert!(svg.contains(">D</text>"), "{svg}");
        for number in ["1325376000000", "1328832000000"] {
            assert!(svg.contains(&format!(">N{number}</text>")), "{svg}");
        }
    }
}

#[test]
fn categories_of_another_field_do_not_change_the_type() {
    // The number 2 is only in the domain, and a string on the other axis.
    let svg = drawn(
        r#"{"data":{"values":[{"n":1,"s":"2"}]},"mark":"point","encoding":{"x":{"field":"n","type":"ordinal","scale":{"domain":[1,2]},"axis":{"labelExpr":"'x'+(datum.value+1)"}},"y":{"field":"s","type":"nominal","axis":{"labelExpr":"'y'+(datum.value+1)"}}}}"#,
    );
    for label in ["x2", "x3", "y21"] {
        assert!(svg.contains(&format!(">{label}</text>")), "{label}: {svg}");
    }
}

#[test]
fn layers_with_other_fields_keep_the_type_of_categories() {
    let layer = |field: &str| {
        format!(
            r#"{{"mark":"point","encoding":{{"x":{{"field":"{field}","type":"ordinal","axis":{{"labelExpr":"'x'+(datum.value+1)"}}}}}}}}"#
        )
    };
    let plain = r#"{"mark":"point","encoding":{"x":{"field":"b","type":"ordinal"}}}"#;
    for second in [layer("b"), plain.to_owned()] {
        let svg = drawn(&format!(
            r#"{{"data":{{"values":[{{"a":1,"b":2,"s":"2"}},{{"a":1,"b":3,"s":"3"}}]}},"encoding":{{"y":{{"field":"s","type":"nominal"}}}},"layer":[{},{second}]}}"#,
            layer("a"),
        ));
        for label in ["x2", "x3", "x4"] {
            assert!(svg.contains(&format!(">{label}</text>")), "{label}: {svg}");
        }
    }
}

#[test]
fn absent_fields_are_undefined() {
    let svg = drawn(
        r#"{"data":{"values":[{"n":"a","v":1},{"v":2},{"n":null,"v":3}]},"mark":"bar","encoding":{"x":{"field":"n","type":"ordinal","axis":{"labelExpr":"!isDefined(datum.value) ? 'absent' : datum.value === null ? 'empty' : datum.value"}},"y":{"field":"v","type":"quantitative"}}}"#,
    );
    for label in ["a", "absent", "empty"] {
        assert!(svg.contains(&format!(">{label}</text>")), "{label}: {svg}");
    }
}
