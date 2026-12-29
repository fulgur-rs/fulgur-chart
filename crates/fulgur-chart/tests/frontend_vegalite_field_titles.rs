//! `config.countTitle` and `config.fieldTitle`, and bins whose size came with the data.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::schema::vegalite::VegaLiteSpec;

const DATA: &str = r#"{"values":[{"k":"p","v":1,"d":"2024-01-05","s":0,"e":3},{"k":"q","v":9,"d":"2024-02-05","s":3,"e":6},{"k":"q","v":4,"d":"2024-03-05","s":9,"e":12}]}"#;

fn texts(json: &str) -> Vec<String> {
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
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
fn assert_titles(rest: &str, config: &str, present: &[&str], absent: &[&str]) {
    let json = format!(r#"{{"data":{DATA},"config":{config},{rest}}}"#);
    let texts = texts(&json);
    let has = |title: &str| texts.iter().any(|text| text == title);
    for title in present {
        assert!(has(title), "{title:?} in {texts:?}");
    }
    for title in absent {
        assert!(!has(title), "{title:?} in {texts:?}");
    }
    let is_composed = ["layer", "concat"].iter().any(|key| rest.contains(key));
    if !is_composed {
        serde_json::from_str::<VegaLiteSpec>(&json).unwrap();
    }
}

const COUNTS: &str =
    r#""mark":"bar","encoding":{"x":{"field":"k","type":"nominal"},"y":{"aggregate":"count"}}"#;
const BUBBLES: &str = r#""mark":"point","encoding":{"x":{"field":"k","type":"nominal"},"y":{"field":"v","type":"quantitative","bin":true},"size":{"aggregate":"count"}}"#;

#[test]
fn count_title_names_every_count() {
    let default = "Count of Records";
    assert_titles(
        COUNTS,
        r#"{"countTitle":"Trips"}"#,
        &["Trips", "k"],
        &[default],
    );
    assert_titles(COUNTS, r#"{"countTitle":null}"#, &["k"], &[default]);
    assert_titles(COUNTS, "{}", &[default], &[]);
    assert_titles(BUBBLES, r#"{"countTitle":"Trips"}"#, &["Trips"], &[default]);
    let layers = r#""encoding":{"x":{"field":"k","type":"nominal"}},"layer":[{"mark":"bar","encoding":{"y":{"aggregate":"count"}}},{"mark":"point","encoding":{"y":{"aggregate":"max","field":"v"}}}]"#;
    assert_titles(
        layers,
        r#"{"countTitle":"Trips"}"#,
        &["Trips, Max of v"],
        &[],
    );
}

#[test]
fn field_title_changes_axes_legends_and_facets() {
    let lines = r#""mark":"bar","encoding":{"x":{"field":"d","type":"ordinal","timeUnit":"month"},"y":{"aggregate":"mean","field":"v"},"color":{"field":"d","type":"nominal","timeUnit":"yearmonth"}}"#;
    let verbal = ["d (month)", "Mean of v", "d (year-month)"];
    let functional = ["MONTH(d)", "MEAN(v)", "YEARMONTH(d)"];
    assert_titles(lines, r#"{"fieldTitle":"verbal"}"#, &verbal, &functional);
    assert_titles(
        lines,
        r#"{"fieldTitle":"functional"}"#,
        &functional,
        &verbal,
    );
    assert_titles(lines, r#"{"fieldTitle":"plain"}"#, &["d", "v"], &verbal);
    assert_titles(
        BUBBLES,
        r#"{"fieldTitle":"functional"}"#,
        &["BIN(v)"],
        &["v (binned)"],
    );

    let facet = r#""mark":"point","encoding":{"x":{"field":"v","type":"quantitative"},"column":{"field":"d","type":"ordinal","timeUnit":"month"}}"#;
    assert_titles(
        facet,
        r#"{"fieldTitle":"functional"}"#,
        &["MONTH(d)"],
        &["d (month)"],
    );
    let concat = format!(r#""hconcat":[{{{lines}}},{{{COUNTS}}}]"#);
    let all = ["MONTH(d)", "MEAN(v)", "YEARMONTH(d)", "COUNT(undefined)"];
    assert_titles(&concat, r#"{"fieldTitle":"functional"}"#, &all, &verbal);
}

#[test]
fn own_titles_win_over_the_config() {
    let own = COUNTS.replace(r#""count""#, r#""count","title":"Mine""#);
    assert_titles(&own, r#"{"countTitle":"Trips"}"#, &["Mine"], &["Trips"]);
}

#[test]
fn unknown_title_styles_are_errors() {
    for (config, part) in [
        (r#"{"countTitle":1}"#, "config.countTitle"),
        (r#"{"fieldTitle":"short"}"#, "config.fieldTitle"),
    ] {
        let json = format!(r#"{{"data":{DATA},"config":{config},{COUNTS}}}"#);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).unwrap_err();
            assert!(error.contains(part), "{error}");
        }
    }
}

fn binned(mark: &str, bin: &str, end: &str) -> String {
    format!(
        r#"{{"width":300,"data":{DATA},"mark":"{mark}","encoding":{{"x":{{"field":"s","bin":{bin},"title":null}}{end},"y":{{"field":"v","type":"quantitative","title":null,"axis":{{"labels":false}}}}}}}}"#
    )
}

const END: &str = r#","x2":{"field":"e"}"#;

#[test]
fn the_step_of_given_bins_places_the_ticks() {
    let labels = |step: &str| {
        let bin = format!(r#"{{"binned":true,"step":{step}}}"#);
        texts(&binned("bar", &bin, END))
    };
    assert_eq!(labels("3"), ["0", "3", "6", "9", "12"]);
    assert_eq!(labels("4"), ["0", "4", "8", "12"]);
    assert_eq!(labels("null"), texts(&binned("bar", r#""binned""#, END)));
    // Points may do without the ends of the bins.
    let points = texts(&binned("point", r#"{"binned":true,"step":3}"#, ""));
    assert_eq!(points, ["0", "3", "6", "9"]);
}

#[test]
fn a_tiny_step_does_not_make_countless_ticks() {
    let json = binned("bar", r#"{"binned":true,"step":1e-300}"#, END);
    assert!(texts(&json).len() < 100);
}

#[test]
fn what_given_bins_cannot_have_is_an_error() {
    for (bin, end, part) in [
        (r#"{"binned":true,"maxbins":5}"#, END, "bin.maxbins"),
        (r#"{"binned":true,"step":0}"#, END, "bin.step"),
        (r#"{"binned":true,"step":"3"}"#, END, "bin.step"),
        (r#"{"binned":true,"step":3}"#, "", "encoding.x2"),
    ] {
        let error = vegalite::parse(&binned("bar", bin, end), false).unwrap_err();
        assert!(error.contains(part), "{error}");
    }
}

#[test]
fn different_fields_with_one_name_are_all_named() {
    let layers = r#""encoding":{"x":{"field":"k","type":"nominal"}},"layer":[{"mark":"bar","encoding":{"y":{"aggregate":"mean","field":"v"}}},{"mark":"point","encoding":{"y":{"aggregate":"max","field":"v"}}},{"mark":"point","encoding":{"y":{"aggregate":"max","field":"v"}}}]"#;
    assert_titles(layers, r#"{"fieldTitle":"plain"}"#, &["v, v"], &["v, v, v"]);
}

#[test]
fn a_field_of_the_data_may_be_called_binned() {
    let own = r#""mark":"point","encoding":{"x":{"field":"a (binned)","bin":"binned","type":"quantitative"},"y":{"field":"v","type":"quantitative"}}"#;
    let json = |style: &str| {
        format!(
            r#"{{"data":{{"values":[{{"a (binned)":1,"v":2}},{{"a (binned)":3,"v":5}}]}},"config":{{"fieldTitle":"{style}"}},{own}}}"#
        )
    };
    for style in ["plain", "functional", "verbal"] {
        assert!(texts(&json(style)).contains(&"a (binned)".to_owned()));
    }
}

fn bars(start: f64, end: f64, x: &str) -> Vec<String> {
    texts(&format!(
        r#"{{"width":4000,"data":{{"values":[{{"s":{start},"e":{end},"v":1}}]}},"mark":"bar","encoding":{{"x":{{"field":"s","title":null,{x}}},"x2":{{"field":"e"}},"y":{{"field":"v","type":"quantitative","title":null,"axis":{{"labels":false}}}}}}}}"#
    ))
}

#[test]
fn ticks_of_given_bins_are_where_vega_has_them() {
    // Vega finds no bins in a domain that runs downwards.
    let down = r#""bin":{"binned":true,"step":3},"scale":{"domain":[12,0]}"#;
    assert!(bars(0.0, 12.0, down).is_empty());
    // 3 * 0.1 is more than 0.3.
    let tenths = r#""bin":{"binned":true,"step":0.1}"#;
    assert_eq!(bars(0.0, 0.3, tenths).len(), 3);
}

#[test]
fn too_many_given_bins_have_ticks_at_some_of_them() {
    let step = r#""bin":{"binned":true,"step":3},"axis":{"labelOverlap":false}"#;
    let labels = bars(1.0, 3004.0, step);
    assert!((300..=1001).contains(&labels.len()), "{}", labels.len());
    assert_eq!(labels[..3], ["1", "7", "13"]);
    let step = r#""bin":{"binned":true,"step":1},"axis":{"labelOverlap":false}"#;
    assert_eq!(bars(0.0, 1000.0, step).len(), 1001);
}

#[test]
fn the_first_view_with_bins_decides_on_a_shared_scale() {
    let given = r#"{"mark":"bar","encoding":{"x":{"field":"s","bin":{"binned":true,"step":5},"title":null},"x2":{"field":"e"}}}"#;
    let derived = r#"{"mark":"bar","encoding":{"x":{"field":"w","bin":true,"title":null}}}"#;
    let labels = |first: &str, second: &str| {
        texts(&format!(
            r#"{{"width":600,"data":{{"values":[{{"s":0,"e":5,"w":1}},{{"s":20,"e":25,"w":60}}]}},"layer":[{first},{second}]}}"#
        ))
    };
    assert_eq!(labels(given, derived)[..3], ["0", "5", "10"]);
    assert_eq!(labels(derived, given)[..3], ["0", "10", "20"]);
}

#[test]
fn a_given_step_on_a_log_scale_is_an_error() {
    let point = r#"{"mark":"point","encoding":{"x":{"field":"s","bin":{"binned":true,"step":2},"scale":{"type":"log"}}}}"#;
    let data = r#"{"values":[{"s":2},{"s":16}]}"#;
    let layers = format!(r#"{{"data":{data},"layer":[{point},{point}]}}"#);
    let single = point.replacen('{', &format!(r#"{{"data":{data},"#), 1);
    for json in [single, layers] {
        let error = vegalite::parse(&json, false).unwrap_err();
        assert!(
            error.contains("not supported on a binned channel"),
            "{error}"
        );
    }
}

#[test]
fn a_given_end_is_named_whatever_it_is_called() {
    let json = r#"{"data":{"values":[{"v (binned)":0,"v (binned end)":5,"n":2}]},"mark":"bar","encoding":{"x":{"field":"v (binned)","bin":"binned","type":"quantitative"},"x2":{"field":"v (binned end)"},"y":{"field":"n","type":"quantitative"}}}"#;
    assert!(texts(json).contains(&"v (binned), v (binned end)".to_owned()));
}

#[test]
fn a_view_with_derived_bins_does_not_rename_the_fields_of_another() {
    let spec = |style: &str| {
        format!(
            r#"{{"config":{{"fieldTitle":"{style}"}},"hconcat":[
{{"data":{{"values":[{{"a":1}},{{"a":9}}]}},"mark":"bar","encoding":{{"x":{{"field":"a","bin":true}},"y":{{"field":"a","type":"quantitative"}}}}}},
{{"data":{{"values":[{{"a (binned)":0,"n":2}},{{"a (binned)":5,"n":3}}]}},"mark":"point","encoding":{{"x":{{"field":"a (binned)","bin":"binned"}},"y":{{"field":"n","type":"quantitative"}}}}}}]}}"#
        )
    };
    let named = |style, text: &str| {
        let texts = texts(&spec(style));
        texts.iter().filter(|label| *label == text).count()
    };
    // The derived bins: x of the first view (its y is the plain `a`).
    assert_eq!(named("plain", "a"), 2);
    assert_eq!(named("plain", "a (binned)"), 1);
    assert_eq!(named("functional", "BIN(a)"), 1);
    assert_eq!(named("functional", "a (binned)"), 1);
}

#[test]
fn another_end_in_place_of_a_derived_one_is_named() {
    let json = r#"{"data":{"values":[{"a":1,"e":5},{"a":9,"e":10}]},"encoding":{"x":{"field":"a","bin":true},"y":{"aggregate":"count"}},"layer":[{"mark":"bar"},{"mark":"bar","encoding":{"x2":{"field":"e"}}}]}"#;
    assert!(texts(json).contains(&"a (binned), e".to_owned()));
}

#[test]
fn a_view_with_time_units_does_not_rename_the_numbers_of_another() {
    let spec = |style: &str| {
        format!(
            r#"{{"config":{{"fieldTitle":"{style}"}},"hconcat":[
{{"data":{{"values":[{{"d":"2024-01-05"}},{{"d":"2024-02-05"}}]}},"mark":"point","encoding":{{"x":{{"field":"d","timeUnit":"month"}}}}}},
{{"data":{{"values":[{{"d (month)":1}},{{"d (month)":5}}]}},"mark":"point","encoding":{{"x":{{"field":"d (month)","type":"quantitative"}}}}}}]}}"#
        )
    };
    for (style, derived) in [("plain", "d"), ("functional", "MONTH(d)")] {
        let texts = texts(&spec(style));
        let named = |text: &str| texts.iter().filter(|label| *label == text).count();
        assert_eq!((named(derived), named("d (month)")), (1, 1), "{style}");
    }
}
