//! `config.countTitle` and `config.fieldTitle`, and bins whose size came with the data.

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
