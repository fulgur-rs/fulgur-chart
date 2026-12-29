//! Default axis titles and vertical x labels of Vega-Lite charts, against the titles and
//! label angles of Vega-Lite 6.5's compiled axes.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;
use fulgur_chart::render::render_chart;

const DATA: &str = r#""data":{"values":[
    {"c":"Alpha","a":1,"b":20,"s":0,"e":5,"t":"2024-01-03"},
    {"c":"Beta","a":3,"b":40,"s":5,"e":10,"t":"2024-02-03"},
    {"c":"Alpha","a":5,"b":10,"s":10,"e":15,"t":"2024-04-03"}]}"#;
const C: &str = r#""x":{"field":"c","type":"nominal"}"#;
const A: &str = r#""y":{"field":"a","type":"quantitative"}"#;

fn parse(json: &str) -> ChartSpec {
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{error}: {json}"));
    assert_eq!(strict, vegalite::parse(json, false).unwrap());
    strict
}

fn unit(mark: &str, encoding: &str) -> String {
    let text = if mark == "text" {
        r#","text":{"field":"b"}"#
    } else {
        ""
    };
    format!(r#"{{{DATA},"mark":"{mark}","encoding":{{{encoding}{text}}}}}"#)
}

/// `(attributes, content)` of every text element.
fn texts(json: &str) -> Vec<(String, String)> {
    drawn_texts(&parse(json))
}

fn drawn_texts(spec: &ChartSpec) -> Vec<(String, String)> {
    render_chart(spec)
        .split("<text ")
        .skip(1)
        .map(|text| {
            let (attributes, rest) = text.split_once('>').unwrap();
            let content = rest.split_once('<').unwrap().0;
            (attributes.to_owned(), content.to_owned())
        })
        .collect()
}

/// The axis titles, sorted.
fn titles(json: &str) -> Vec<String> {
    bold(texts(json))
}

/// [`titles`] of a spec that strict mode may reject.
fn titles_lenient(json: &str) -> Vec<String> {
    bold(drawn_texts(&vegalite::parse(json, false).unwrap()))
}

fn bold(texts: Vec<(String, String)>) -> Vec<String> {
    let mut titles: Vec<String> = texts
        .into_iter()
        .filter(|(attributes, _)| attributes.contains(r#"font-weight="bold""#))
        .map(|(_, content)| content)
        .collect();
    titles.sort();
    titles
}

/// Whether the text drawing `content` reads bottom to top.
fn is_vertical(json: &str, content: &str) -> bool {
    let texts = texts(json);
    let (attributes, _) = texts
        .iter()
        .find(|(_, text)| text == content)
        .unwrap_or_else(|| panic!("no {content} in {texts:?}"));
    attributes.contains("rotate(-90")
}

#[test]
fn every_mark_titles_its_axes() {
    for mark in [
        "bar", "line", "area", "trail", "point", "circle", "square", "tick", "text", "boxplot",
    ] {
        let drawn = titles(&unit(mark, &format!("{C},{A}")));
        assert_eq!(drawn, ["a", "c"], "{mark}");
    }
    let encoding = r#""x":{"field":"s","type":"quantitative"},"x2":{"field":"e"},"y":{"field":"c","type":"nominal"}"#;
    for mark in ["rule", "bar", "rect"] {
        let drawn = titles(&unit(mark, encoding));
        assert_eq!(drawn, ["c", "s, e"], "{mark}");
    }
}

#[test]
fn every_mark_takes_channel_titles() {
    let encoding = r#""x":{"field":"c","type":"nominal","title":"Group"},"y":{"field":"a","type":"quantitative","title":null}"#;
    for mark in ["bar", "line", "point", "tick", "text", "boxplot"] {
        let json = unit(mark, encoding);
        assert_eq!(titles(&json), ["Group"], "{mark}");
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json)
            .unwrap_or_else(|error| panic!("{mark}: {error}"));
    }
    let ranged = r#""x":{"field":"s","type":"quantitative","title":"From"},"x2":{"field":"e","title":"To"},"y":{"field":"c","type":"nominal","title":""}"#;
    for mark in ["rule", "bar"] {
        let json = unit(mark, ranged);
        assert_eq!(titles(&json), ["From, To"], "{mark}");
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json)
            .unwrap_or_else(|error| panic!("{mark}: {error}"));
    }
}

#[test]
fn aggregates_bins_and_time_units_name_themselves() {
    assert_eq!(
        titles(&unit(
            "bar",
            r#""x":{"field":"a","bin":true},"y":{"aggregate":"count"}"#
        )),
        ["Count of Records", "a (binned)"]
    );
    assert_eq!(
        titles(&unit(
            "line",
            r#""x":{"field":"t","type":"temporal","timeUnit":"yearmonth"},"y":{"field":"a","type":"quantitative","aggregate":"mean"}"#
        )),
        ["Mean of a", "t (year-month)"]
    );
}

#[test]
fn discrete_x_labels_are_vertical_unless_they_are_time_units() {
    for mark in ["bar", "line", "point", "tick", "text", "boxplot"] {
        let json = unit(mark, &format!("{C},{A}"));
        assert!(is_vertical(&json, "Alpha"), "{mark}");
        assert!(is_vertical(&json, "Beta"), "{mark}");
    }
    let month = r#""x":{"field":"t","type":"ordinal","timeUnit":"month"}"#;
    for mark in ["bar", "line", "point"] {
        assert!(
            !is_vertical(&unit(mark, &format!("{month},{A}")), "Jan"),
            "{mark}"
        );
    }
    // Bars draw a quantitative x as categories, but the axis is continuous.
    for (x, label) in [
        (r#""x":{"field":"t","type":"temporal"}"#, "Jan 07"),
        (r#""x":{"field":"b","type":"quantitative"}"#, "20"),
    ] {
        assert!(
            !is_vertical(&unit("bar", &format!("{x},{A}")), label),
            "{x}"
        );
    }
    // Discrete y labels stay horizontal.
    let y = r#""x":{"field":"a","type":"quantitative"},"y":{"field":"c","type":"nominal"}"#;
    assert!(!is_vertical(&unit("bar", y), "Alpha"));
}

#[test]
fn a_long_vertical_label_ends_in_an_ellipsis() {
    let name = "A very long category name that would otherwise make the chart far too tall";
    let json = unit("bar", &format!("{C},{A}")).replace("Beta", name);
    let shown = texts(&json);
    let (_, label) = shown
        .iter()
        .find(|(_, text)| text.starts_with("A very"))
        .unwrap();
    assert!(label.ends_with('…') && label.len() < name.len(), "{label}");
}

#[test]
fn layers_share_one_merged_title() {
    let layer = |first: &str, second: &str, resolve: &str| {
        format!(
            r#"{{{DATA},"encoding":{{{C}}},"layer":[
                {{"mark":"bar","encoding":{{"y":{{"field":"a","type":"quantitative"{first}}}}}}},
                {{"mark":"line","encoding":{{"y":{{"field":"b","type":"quantitative"{second}}}}}}}]{resolve}}}"#
        )
    };
    assert_eq!(titles(&layer("", "", "")), ["a, b", "c"]);
    assert_eq!(titles(&layer("", r#","title":"B!""#, "")), ["B!", "c"]);
    assert_eq!(titles(&layer("", r#","title":null"#, "")), ["c"]);
    let independent = r#","resolve":{"scale":{"y":"independent"}}"#;
    assert_eq!(titles(&layer("", "", independent)), ["a", "b", "c"]);
}

#[test]
fn a_nested_layer_titles_its_independent_axes_apart() {
    let line = |field: &str| {
        format!(
            r#"{{"mark":"line","encoding":{{"y":{{"field":"{field}","type":"quantitative"}}}}}}"#
        )
    };
    let nested = |inner: &str, outer: &str| {
        let resolve = r#""resolve":{"scale":{"y":"independent"}}"#;
        let or_shared = |mode: &str| {
            if mode == "independent" {
                resolve
            } else {
                r#""name":"n""#
            }
        };
        titles_lenient(&format!(
            r#"{{{DATA},"encoding":{{{C}}},{},"layer":[{},{{{},"layer":[{},{}]}}]}}"#,
            or_shared(outer),
            line("a"),
            or_shared(inner),
            line("b"),
            line("e"),
        ))
    };
    let shown = nested("independent", "independent");
    assert!(shown.contains(&"b".to_owned()) && shown.contains(&"e".to_owned()));
    assert!(!shown.iter().any(|title| title.contains(',')), "{shown:?}");
    let shown = nested("shared", "shared");
    assert!(shown.iter().all(|title| title == "a, b, e" || title == "c"));
}

#[test]
fn other_modes_than_strict_draw_titles_that_are_not_strings() {
    let json = |title: &str| {
        unit(
            "bar",
            &format!(r#""x":{{"field":"c","type":"nominal","title":{title}}},{A}"#),
        )
    };
    assert_eq!(
        titles_lenient(&json(r#"["Two","lines"]"#)),
        ["Two", "a", "lines"]
    );
    assert_eq!(titles_lenient(&json(r#"{"signal":"s"}"#)), ["a", "c"]);
    assert!(vegalite::parse(&json("3"), true).is_err());
}
