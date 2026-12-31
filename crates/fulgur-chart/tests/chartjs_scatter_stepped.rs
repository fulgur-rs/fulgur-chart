//! A scatter dataset that shows its line draws a Chart.js line element, which
//! honors `stepped`.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::render::render_chart;

/// The vertices of every `<polyline>`, in order.
fn polylines(json: &str) -> Vec<Vec<(f64, f64)>> {
    let svg = render_chart(&chartjs::parse(json, false).unwrap());
    svg.split("<polyline points=\"")
        .skip(1)
        .map(|rest| {
            rest[..rest.find('"').unwrap()]
                .split(' ')
                .map(|pair| {
                    let (x, y) = pair.split_once(',').unwrap();
                    (x.parse().unwrap(), y.parse().unwrap())
                })
                .collect()
        })
        .collect()
}

fn spec(root: &str, dataset: &str) -> String {
    format!(
        r#"{{"type":"{root}","data":{{"datasets":[{{{dataset},"data":[{{"x":1,"y":1,"r":4}},{{"x":2,"y":3,"r":4}},{{"x":4,"y":2,"r":4}}]}}]}}}}"#
    )
}

#[test]
fn a_stepped_scatter_line_has_step_corners() {
    let straight = polylines(&spec("scatter", r#""showLine":true"#));
    assert_eq!(straight.len(), 1);
    let [a, b, c] = straight[0][..] else {
        panic!("{straight:?}")
    };
    // `true` and "before" hold each y until the next x; "after" jumps to it first.
    for stepped in ["true", r#""before""#] {
        let lines = polylines(&spec(
            "scatter",
            &format!(r#""showLine":true,"stepped":{stepped}"#),
        ));
        assert_eq!(lines, [vec![a, (b.0, a.1), b, (c.0, b.1), c]], "{stepped}");
    }
    let lines = polylines(&spec("scatter", r#""showLine":true,"stepped":"after""#));
    assert_eq!(lines, [vec![a, (a.0, b.1), b, (b.0, c.1), c]]);
    let lines = polylines(&spec("scatter", r#""showLine":true,"stepped":"middle""#));
    let (m1, m2) = ((a.0 + b.0) / 2.0, (b.0 + c.0) / 2.0);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].len(), 7);
    assert!((lines[0][1].0 - m1).abs() < 0.02 && lines[0][1].1 == a.1);
    assert!((lines[0][4].0 - m2).abs() < 0.02 && lines[0][4].1 == b.1);
}

#[test]
fn stepped_reaches_line_datasets_on_scatter_roots() {
    // Next to a plain scatter dataset (a scatter root whose datasets are all lines is
    // another case).
    let with_points = |dataset: &str| {
        spec("scatter", dataset).replacen(
            r#""datasets":["#,
            r#""datasets":[{"data":[{"x":3,"y":2}]},"#,
            1,
        )
    };
    let straight = polylines(&with_points(r#""type":"line""#));
    let [a, b, c] = straight[0][..] else {
        panic!("{straight:?}")
    };
    let lines = polylines(&with_points(r#""type":"line","stepped":true"#));
    assert_eq!(lines, [vec![a, (b.0, a.1), b, (c.0, b.1), c]]);
    // `options.elements.line.stepped` reaches a scatter dataset that shows its line.
    let json = spec("scatter", r#""showLine":true"#).replacen(
        r#""data":{"#,
        r#""options":{"elements":{"line":{"stepped":true}}},"data":{"#,
        1,
    );
    assert_eq!(polylines(&json)[0].len(), 5);
}
