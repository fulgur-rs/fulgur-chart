//! `config.numberFormat`, `config.normalizedNumberFormat`, `config.timeFormat` and the
//! `format` of legends. Expected labels come from Vega 6.4 with Vega-Lite 6.5.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::schema::vegalite::VegaLiteSpec;

const DATA: &str = r#"{"values":[{"k":"p","n":1,"v":0,"d":"2024-01-05"},{"k":"q","n":2,"v":2000,"d":"2024-02-05"},{"k":"q","n":1,"v":4000,"d":"2024-03-05"}]}"#;

fn json(config: &str, rest: &str) -> String {
    format!(r#"{{"data":{DATA},"config":{config},{rest}}}"#)
}

fn texts(config: &str, rest: &str) -> Vec<String> {
    let json = json(config, rest);
    let lenient = vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    serde_json::from_str::<VegaLiteSpec>(&json).unwrap_or_else(|error| panic!("{json}: {error}"));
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

#[track_caller]
fn assert_labels(config: &str, rest: &str, present: &[&str], absent: &[&str]) {
    let texts = texts(config, rest);
    let has = |label: &str| texts.iter().any(|text| text == label);
    for label in present {
        assert!(has(label), "{label} is missing: {texts:?}");
    }
    for label in absent {
        assert!(!has(label), "{label} is there: {texts:?}");
    }
}

const MONEY: &str = r#"{"numberFormat":"$,.2f"}"#;

#[test]
fn number_format_is_for_numbers_without_their_own_format() {
    let point = |x: &str, more: &str| {
        format!(
            r#""mark":"point","encoding":{{"x":{{"field":"v","type":"quantitative"{x}}}{more}}}"#
        )
    };
    let y = r#","y":{"field":"k","type":"nominal"}"#;
    assert_labels(MONEY, &point("", y), &["$2,000.00", "q"], &["2,000"]);
    assert_labels(
        MONEY,
        &point(r#","axis":{"format":"d"}"#, y),
        &["2000"],
        &["$2,000.00"],
    );
    assert_labels(
        MONEY,
        &point(r#","axis":{"labelExpr":"datum.label + '!'"}"#, y),
        &["$2,000.00!"],
        &[],
    );
    // Dates and categories are not numbers.
    let dates = r#""mark":"point","encoding":{"x":{"field":"d","type":"temporal"},"y":{"field":"n","type":"nominal"}}"#;
    assert_labels(MONEY, dates, &["1", "2", "Feb 04"], &["$1.00"]);
    let size = r#","size":{"field":"v","type":"quantitative"}"#;
    assert_labels(MONEY, &point("", size), &["$4,000.00"], &["4,000"]);
}

#[test]
fn normalized_number_format_is_for_shares() {
    let bars = r#""mark":"bar","encoding":{"x":{"field":"n","type":"nominal"},"y":{"field":"v","type":"quantitative","aggregate":"sum","stack":"normalize"},"color":{"field":"k","type":"nominal"}}"#;
    assert_labels(MONEY, bars, &["50%"], &["$0.50"]);
    let own = r#"{"numberFormat":"$,.2f","normalizedNumberFormat":".1%"}"#;
    assert_labels(own, bars, &["50.0%"], &["50%"]);
    let none = r#"{"numberFormat":"$,.2f","normalizedNumberFormat":null}"#;
    assert_labels(none, bars, &["$0.50"], &["50%"]);
}

#[test]
fn layers_write_the_numbers_of_a_shared_axis_like_the_first_one() {
    let bars = r#"{"mark":"bar","encoding":{"x":{"field":"n","type":"nominal"},"y":{"field":"v","type":"quantitative","aggregate":"sum"}}}"#;
    let shares = r#"{"mark":"bar","encoding":{"x":{"field":"n","type":"nominal"},"y":{"field":"v","type":"quantitative","aggregate":"sum","stack":"normalize"},"color":{"field":"k","type":"nominal"}}}"#;
    let layers = |layers: &[&str]| format!(r#""layer":[{}]"#, layers.join(","));
    assert_labels(MONEY, &layers(&[bars]), &["$2,000.00"], &["0%", "2,000"]);
    assert_labels(MONEY, &layers(&[bars, shares]), &["$2,000.00"], &["0%"]);
    assert_labels(MONEY, &layers(&[shares]), &["50%"], &["$0.50"]);
    let none = r#"{"normalizedNumberFormat":".1%"}"#;
    assert_labels(none, &layers(&[shares]), &["50.0%"], &["50%"]);
    assert_labels(none, &layers(&[bars]), &["2,000"], &["0.0%"]);
}

#[test]
fn counts_and_bins_of_any_type_take_the_number_format() {
    let count = r#""mark":"text","encoding":{"x":{"field":"k","type":"nominal"},"text":{"aggregate":"count"}}"#;
    assert_labels(MONEY, count, &["$2.00"], &["2"]);
    let bins = r#""mark":"point","encoding":{"x":{"field":"k","type":"nominal"},"row":{"field":"v","bin":{"step":2000},"type":"ordinal"}}"#;
    assert_labels(MONEY, bins, &["$2,000.00 – $4,000.00"], &["2000 – 4000"]);
}

#[test]
fn a_format_type_of_numbers_keeps_the_config() {
    let point = r#""mark":"point","encoding":{"x":{"field":"v","type":"quantitative","axis":{"formatType":"number"}}}"#;
    assert_labels(MONEY, point, &["$2,000.00"], &["2,000"]);
}

#[test]
fn texts_and_headers_take_the_formats() {
    let config = r#"{"numberFormat":".1f","timeFormat":"%Y/%m"}"#;
    let text = |channel: &str| {
        format!(
            r#""mark":"text","encoding":{{"x":{{"field":"n","type":"nominal"}},"text":{channel}}}"#
        )
    };
    let number = r#"{"field":"v","type":"quantitative"}"#;
    assert_labels(config, &text(number), &["2000.0"], &["2000"]);
    let own = r#"{"field":"v","type":"quantitative","format":"~s"}"#;
    assert_labels(config, &text(own), &["2k"], &["2000.0"]);
    let date = r#"{"field":"d","type":"temporal"}"#;
    assert_labels(config, &text(date), &["2024/02"], &[]);
    let facet = r#""mark":"point","encoding":{"x":{"field":"n","type":"nominal"},"column":{"field":"d","type":"temporal"}}"#;
    assert_labels(config, facet, &["2024/01", "2024/03"], &[]);
    // Headers of any type are dates with `formatType: "time"`.
    let day = |options: &str| {
        format!(
            r#""mark":"point","encoding":{{"x":{{"field":"n","type":"nominal"}},"column":{{"field":"v","type":"ordinal","header":{{"formatType":"time"{options}}}}}}}"#
        )
    };
    assert_labels("{}", &day(""), &["Jan 01, 1970"], &["2000"]);
    assert_labels(config, &day(""), &["1970/01"], &["2000.0"]);
    assert_labels(
        config,
        &day(r#","format":"%d.%m.""#),
        &["01.01."],
        &["1970/01"],
    );
    // The axis of dates keeps its own labels.
    let axis = r#""mark":"point","encoding":{"x":{"field":"d","type":"temporal"}}"#;
    assert_labels(config, axis, &["Feb 04"], &["2024/02"]);
}

#[test]
fn a_legend_format_writes_its_labels() {
    let point = |channel: &str| {
        format!(r#""mark":"point","encoding":{{"x":{{"field":"n","type":"nominal"}},{channel}}}"#)
    };
    let gradient = r#""color":{"field":"v","type":"quantitative","legend":{"format":".1e"}}"#;
    assert_labels(
        MONEY,
        &point(gradient),
        &["2.0e+3"],
        &["2,000", "$2,000.00"],
    );
    let size = r#""size":{"field":"v","type":"quantitative","legend":{"format":"~s"}}"#;
    assert_labels("{}", &point(size), &["4k"], &["4,000"]);
    // Categories are read as numbers.
    let numbers = r#""color":{"field":"n","type":"nominal","legend":{"format":".2f"}}"#;
    assert_labels("{}", &point(numbers), &["1.00", "2.00"], &["NaN"]);
    let names = r#""color":{"field":"k","type":"nominal","legend":{"format":".2f"}}"#;
    assert_labels("{}", &point(names), &["NaN"], &["p", "q"]);
}

#[test]
fn an_si_prefix_suits_the_only_value_of_a_legend() {
    let single = |format: &str| {
        let json = format!(
            r#"{{"data":{{"values":[{{"k":"a","v":1234}},{{"k":"b","v":1234}}]}},"mark":"point","encoding":{{"x":{{"field":"k","type":"nominal"}},"color":{{"field":"v","type":"quantitative","legend":{{"format":"{format}"}}}}}}}}"#
        );
        fulgur_chart::render::render_chart(&vegalite::parse(&json, true).unwrap())
    };
    assert!(single("s").contains(">1.234000k</text>"));
    assert!(single(".3s").contains(">1.23k</text>"));
}

#[test]
fn unusable_formats_are_errors_where_they_are_used() {
    let nominal = r#""mark":"point","encoding":{"x":{"field":"k","type":"nominal"}}"#;
    let point = r#""mark":"point","encoding":{"x":{"field":"v","type":"quantitative"}}"#;
    for (key, value) in [
        ("numberFormat", r#""zz""#),
        ("numberFormat", "3"),
        ("normalizedNumberFormat", "{}"),
        ("timeFormat", "true"),
    ] {
        let json = json(&format!(r#"{{"{key}":{value}}}"#), nominal);
        let error = vegalite::parse(&json, true).unwrap_err();
        assert!(error.contains(&format!("config.{key}")), "{error}");
        // Nothing is written in it.
        assert!(vegalite::parse(&json, false).is_ok());
    }
    let used = json(r#"{"numberFormat":"zz"}"#, point);
    let error = vegalite::parse(&used, false).unwrap_err();
    assert!(error.contains("format"), "{error}");
    for (channel, expected) in [
        (
            r#"{"field":"d","type":"temporal","legend":{"format":"%Y"}}"#,
            "format is not supported yet on dates and bins",
        ),
        (
            r#"{"field":"k","type":"nominal","legend":{"format":3}}"#,
            "legend.format must be a string",
        ),
        (
            r#"{"field":"k","type":"nominal","legend":{"format":"zz"}}"#,
            "legend.format",
        ),
    ] {
        let rest = format!(
            r#""mark":"point","encoding":{{"x":{{"field":"v","type":"quantitative"}},"color":{channel}}}"#
        );
        for strict in [false, true] {
            let error = vegalite::parse(&json("{}", &rest), strict).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }
}

#[test]
fn the_number_format_works_on_every_scale_of_numbers() {
    for scale in ["linear", "pow", "sqrt", "symlog"] {
        let point = format!(
            r#""mark":"point","encoding":{{"x":{{"field":"v","type":"quantitative","scale":{{"type":"{scale}"}}}}}}"#
        );
        assert_labels(MONEY, &point, &["$2,000.00"], &["2,000"]);
        assert_labels(
            MONEY,
            &format!(r#""layer":[{{{point}}}]"#),
            &["$2,000.00"],
            &[],
        );
    }
    let log = r#""mark":"point","encoding":{"x":{"field":"n","type":"quantitative","scale":{"type":"log"}}}"#;
    assert_labels(MONEY, log, &["$1.00", "$2.00"], &["1"]);
}

#[test]
fn headers_of_bins_stay_numbers_with_a_time_format_type() {
    let bins = r#""mark":"point","encoding":{"x":{"field":"k","type":"nominal"},"row":{"field":"v","bin":{"step":2000},"type":"quantitative","header":{"formatType":"time"}}}"#;
    assert_labels(MONEY, bins, &["$2,000.00 – $4,000.00"], &["Jan 01, 1970"]);
    assert_labels("{}", bins, &["2000 – 4000"], &["Jan 01, 1970"]);
}
