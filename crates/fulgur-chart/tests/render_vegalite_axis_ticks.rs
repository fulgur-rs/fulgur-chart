//! Tick labels of quantitative Vega-Lite position axes, against what Vega-Lite 6 draws.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::render::render_chart;

fn svg(spec: &str) -> String {
    render_chart(&vegalite::parse(spec, true).expect("spec parses"))
}

/// The numeric text of the chart, in drawing order without repeats.
fn numbers(svg: &str) -> Vec<f64> {
    let mut found = Vec::new();
    for text in svg.split("<text").skip(1) {
        let content = text
            .split_once('>')
            .and_then(|(_, rest)| rest.split_once("</text>"))
            .map_or("", |(content, _)| content);
        if let Ok(value) = content.parse::<f64>()
            && !found.contains(&value)
        {
            found.push(value);
        }
    }
    found.sort_by(f64::total_cmp);
    found
}

fn labels(spec: &str) -> Vec<f64> {
    numbers(&svg(spec))
}

#[test]
fn a_line_ends_its_nice_domain_between_ticks() {
    // Domain 0..22 (nice for ten ticks), five ticks for 200 px.
    let spec = r#"{"width":300,"height":200,"mark":"line",
        "data":{"values":[{"m":"a","v":12},{"m":"b","v":22}]},
        "encoding":{"x":{"field":"m","type":"nominal"},"y":{"field":"v","type":"quantitative"}}}"#;
    assert_eq!(labels(spec), vec![0.0, 5.0, 10.0, 15.0, 20.0]);
}

#[test]
fn marks_without_a_baseline_include_zero() {
    let data = r#""data":{"values":[{"g":"A","v":24,"w":28},{"g":"B","v":31,"w":36}]}"#;
    let expected = vec![0.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0, 35.0, 40.0];
    for (mark, extra) in [
        ("point", ""),
        ("tick", ""),
        ("rule", r#","y2":{"field":"w"}"#),
        ("errorbar", r#","y2":{"field":"w"}"#),
    ] {
        let spec = format!(
            r#"{{"width":200,"height":320,"mark":"{mark}",{data},
              "encoding":{{"x":{{"field":"g","type":"nominal"}},
                           "y":{{"field":"v","type":"quantitative"}}{extra}}}}}"#
        );
        let labels = labels(&spec);
        assert!(expected.starts_with(&labels), "{mark}: {labels:?}");
        assert!(labels.len() >= 8, "{mark}: {labels:?}");
    }
}

#[test]
fn an_explicit_domain_is_kept_as_written() {
    let spec = r#"{"width":200,"height":200,"mark":"point",
        "data":{"values":[{"x":13.5,"y":33},{"x":19,"y":58}]},
        "encoding":{"x":{"field":"x","type":"quantitative","scale":{"zero":false}},
                    "y":{"field":"y","type":"quantitative","scale":{"domain":[33,58]}}}}"#;
    // x: nice 13.5..19; y: 33..58, whose ends carry no label.
    assert_eq!(
        labels(spec),
        vec![
            14.0, 15.0, 16.0, 17.0, 18.0, 19.0, 35.0, 40.0, 45.0, 50.0, 55.0
        ]
    );
}

#[test]
fn layers_share_one_nice_domain() {
    let spec = r#"{"width":300,"height":200,
        "data":{"values":[{"q":"Q1","a":42,"b":39},{"q":"Q2","a":68,"b":61}]},
        "layer":[
          {"mark":"bar","encoding":{"x":{"field":"q","type":"nominal"},"y":{"field":"a","type":"quantitative"}}},
          {"mark":"line","encoding":{"x":{"field":"q","type":"nominal"},"y":{"field":"b","type":"quantitative"}}}]}"#;
    assert_eq!(
        labels(spec),
        (0..=7).map(|i| f64::from(i) * 10.0).collect::<Vec<_>>()
    );
}

#[test]
fn concatenated_views_count_ticks_for_their_own_height() {
    let view = |height: u32| {
        format!(
            r#"{{"width":100,"height":{height},"mark":"bar",
              "encoding":{{"x":{{"field":"q","type":"nominal"}},"y":{{"field":"a","type":"quantitative"}}}}}}"#
        )
    };
    let concat = |first: u32, second: u32| {
        format!(
            r#"{{"data":{{"values":[{{"q":"Q1","a":100}}]}},"hconcat":[{},{}]}}"#,
            view(first),
            view(second)
        )
    };
    assert_eq!(labels(&concat(80, 80)), vec![0.0, 50.0, 100.0]);
    assert_eq!(
        labels(&concat(80, 200)),
        vec![0.0, 20.0, 40.0, 50.0, 60.0, 80.0, 100.0]
    );
}

#[test]
fn an_output_size_counts_ticks_for_the_plot_left_on_the_canvas() {
    let spec = r#"{"width":100,"height":80,"mark":"bar","data":{"values":[{"q":"Q1","a":100}]},
        "encoding":{"x":{"field":"q","type":"nominal"},"y":{"field":"a","type":"quantitative"}}}"#;
    let mut parsed = vegalite::parse(spec, true).unwrap();
    assert_eq!(numbers(&render_chart(&parsed)), vec![0.0, 50.0, 100.0]);
    fulgur_chart::layout::override_output_size(&mut parsed, Some(300.0), Some(450.0));
    let resized = numbers(&render_chart(&parsed));
    assert_eq!(
        resized,
        (0..=10).map(|i| f64::from(i) * 10.0).collect::<Vec<_>>()
    );
}

#[test]
fn decimal_bins_label_every_boundary() {
    let spec = r#"{"width":200,"height":100,"mark":"bar",
        "data":{"values":[{"a":0.1},{"a":0.15},{"a":0.2},{"a":0.3}]},
        "encoding":{"x":{"field":"a","type":"quantitative","bin":{"step":0.1}},
                    "y":{"aggregate":"count","type":"quantitative"}}}"#;
    assert_eq!(
        labels(spec),
        vec![0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 1.0, 1.5, 2.0]
    );
}

#[test]
fn bins_of_the_data_tick_like_any_other_axis() {
    let spec = r#"{"width":200,"height":100,"mark":"bar",
        "data":{"values":[{"a":0.1,"b":0.2,"c":3},{"a":0.2,"b":0.3,"c":5}]},
        "encoding":{"x":{"field":"a","type":"quantitative","bin":"binned"},"x2":{"field":"b"},
                    "y":{"field":"c","type":"quantitative"}}}"#;
    assert_eq!(labels(spec), vec![0.0, 0.1, 0.15, 0.2, 0.25, 0.3, 2.0, 4.0]);
}

/// The nice domain of these values ends at 0.35, just below the larger one.
#[test]
fn a_value_on_a_rounded_domain_bound_is_drawn() {
    let spec = r#"{"mark":"point",
        "data":{"values":[{"a":0.30000000000000004,"b":1},{"a":0.35000000000000003,"b":2}]},
        "encoding":{"x":{"field":"a","type":"quantitative","scale":{"zero":false}},
                    "y":{"field":"b","type":"quantitative"}}}"#;
    let svg = render_chart(&vegalite::parse(spec, true).unwrap());
    assert_eq!(svg.matches("<circle").count(), 2);
}
