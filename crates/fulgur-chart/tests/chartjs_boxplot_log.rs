//! Chart.js boxplot on a logarithmic value scale (chartjs-chart-boxplot 4.4.5). Expected
//! numbers were measured in Chromium with Chart.js 4.6.2 on the same 800x400 canvas.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::render::render_chart;

fn render(json: &str) -> String {
    let spec = chartjs::parse(json, false).expect("parse error");
    render_chart(&spec)
}

fn attr(tag: &str, name: &str) -> Option<f64> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[start..].split('"').next()?.parse().ok()
}

const SPEC: &str = r#"{"type":"boxplot","width":800,"height":400,
    "data":{"labels":["A","B","C"],"datasets":[{"label":"S","data":[
      [1,2,3,5,8,13,40],[3,5,9,20,50,90],[2,4,6,300,700]]}]},
    "options":{"plugins":{"legend":{"display":false}},
      "scales":{"y":{"type":"logarithmic","beginAtZero":false}}}}"#;

#[test]
fn a_boxplot_draws_its_boxes_on_a_logarithmic_value_scale() {
    let svg = render(SPEC);
    // The log ticks from 1 to 700, auto-skipped to these labels.
    let labels: Vec<&str> = svg
        .split("<text ")
        .skip(1)
        .filter(|tag| tag.contains("text-anchor=\"end\""))
        .filter_map(|tag| tag.split('>').nth(1)?.split('<').next())
        .collect();
    assert_eq!(labels, ["1", "3", "10", "20", "100", "200", "400", "600"]);
    // Every tick keeps its grid line, the blank-label ones (4, 6, 7, 8, 9, 30, …) too:
    // Chromium draws 13, from 371.5 up to 18.5.
    let grid: Vec<f64> = svg
        .split("<line ")
        .skip(1)
        .filter_map(|tag| {
            let tag = format!(" {tag}");
            let y = attr(&tag, "y1")?;
            (y == attr(&tag, "y2")? && attr(&tag, "x2")? - attr(&tag, "x1")? > 300.0).then_some(y)
        })
        .filter(|&y| y < 371.0)
        .collect();
    // Without the bottom line (which the x axis line covers): 12 above it.
    assert_eq!(grid.len(), 12, "{grid:?}");
    assert!(grid.iter().any(|y| (y - 18.5).abs() < 1.0), "{grid:?}");
    assert!(grid.iter().any(|y| (y - 256.5).abs() < 1.0), "{grid:?}");
    // The boxes span q1..q3 on the log scale: Chromium puts them at 241.88..321.05,
    // 164.75..272.75 and 56.94..295.12.
    let boxes: Vec<(f64, f64)> = svg
        .split("<rect ")
        .skip(1)
        .filter(|tag| tag.contains("fill-opacity"))
        .filter_map(|tag| {
            let tag = format!(" {tag}");
            let y = attr(&tag, "y")?;
            Some((y, y + attr(&tag, "height")?))
        })
        .collect();
    let expected = [(241.88, 321.05), (164.75, 272.75), (56.94, 295.12)];
    assert_eq!(boxes.len(), 3, "{svg}");
    for ((top, bottom), (want_top, want_bottom)) in boxes.iter().zip(expected) {
        assert!((top - want_top).abs() < 0.5, "{boxes:?}");
        assert!((bottom - want_bottom).abs() < 0.5, "{boxes:?}");
    }
}

fn value_labels(svg: &str) -> Vec<&str> {
    svg.split("<text ")
        .skip(1)
        .filter(|tag| tag.contains("text-anchor=\"end\""))
        .filter_map(|tag| tag.split('>').nth(1)?.split('<').next())
        .collect()
}

#[test]
fn a_box_reaching_zero_puts_the_log_scale_a_decade_below_its_max() {
    // Chart.js clamps the min of 0 to 0, then sets it to `changeExponent(max, -1)`: 10.
    let svg = render(&SPEC.replace("[1,2,3,5,8,13,40]", "[0,2,3,5,8,13,40]"));
    assert_eq!(
        value_labels(&svg),
        [
            "10", "20", "30", "50", "100", "150", "200", "300", "500", "600", "700"
        ]
    );
}

#[test]
fn boxes_of_one_value_span_the_decades_around_it() {
    // min == max == 5: Chart.js spans `changeExponent(5, -1)` to `changeExponent(5, 1)`.
    let svg = render(
        r#"{"type":"boxplot","width":800,"height":400,
            "data":{"labels":["A","B"],"datasets":[{"label":"S","data":[[5,5,5],[5,5]]}]},
            "options":{"plugins":{"legend":{"display":false}},
              "scales":{"y":{"type":"logarithmic","beginAtZero":false}}}}"#,
    );
    let labels = value_labels(&svg);
    assert_eq!(labels.first(), Some(&"0.1"));
    assert_eq!(labels.last(), Some(&"10.0"));
}

fn y_label_ends(y: &str, data: &str) -> (String, String) {
    let svg = render(&format!(
        r#"{{"type":"boxplot","data":{{"labels":["a"],"datasets":[{{"data":{data}}}]}},
            "options":{{"scales":{{"y":{{"type":"logarithmic","beginAtZero":false,{y}}}}}}}}}"#
    ));
    let labels: Vec<String> = svg
        .split("<text ")
        .skip(1)
        .filter(|tag| tag.contains("text-anchor=\"end\""))
        .filter_map(|tag| Some(tag.split('>').nth(1)?.split('<').next()?.to_string()))
        .collect();
    (labels[0].clone(), labels[labels.len() - 1].clone())
}

#[test]
fn user_and_suggested_bounds_join_the_box_range_before_it_is_widened() {
    let ends = y_label_ends;
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    // Chromium: a lone value 5 with min 1 spans 1..5, not 1..10.
    assert_eq!(ends(r#""min":1"#, "[[5,5,5]]"), pair("1.00", "5.00"));
    assert_eq!(
        ends(r#""suggestedMin":1"#, "[[5,5,5]]"),
        pair("1.00", "5.00")
    );
    assert_eq!(ends(r#""suggestedMax":100"#, "[[5,5,5]]"), pair("5", "100"));
    assert_eq!(ends(r#""max":3"#, "[[5,5,5]]"), pair("0.1", "3.0"));
    assert_eq!(ends(r#""min":10"#, "[[5,5,5]]"), pair("10", "100"));
    // A zero bound floors the range to its decade.
    assert_eq!(ends(r#""min":0"#, "[[2,5,40]]"), pair("1", "40"));
    assert_eq!(ends(r#""max":3"#, "[[2,5,40]]"), pair("2.0", "3.0"));
}
