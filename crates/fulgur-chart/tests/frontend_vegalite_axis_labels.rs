//! What the labels of Vega-Lite axes say: time formats, tick intervals and `labelExpr`.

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
