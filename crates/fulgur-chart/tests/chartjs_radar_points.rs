//! Chart.js radar datasets: points and lines take the line dataset options, and datasets
//! are painted last to first.

use fulgur_chart::color::parse_color;
use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::LineCap;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

fn radar(datasets: &str) -> String {
    format!(
        r#"{{"type":"radar","data":{{"labels":["a","b","c","d"],"datasets":[{datasets}]}},
          "options":{{"plugins":{{"legend":{{"display":false}}}}}}}}"#
    )
}

fn items(json: &str) -> Vec<Prim> {
    fn flatten(items: Vec<Prim>, out: &mut Vec<Prim>) {
        for item in items {
            match item {
                Prim::Group { children, .. } | Prim::StrokeStyle { children, .. } => {
                    flatten(children, out)
                }
                other => out.push(other),
            }
        }
    }
    let spec = chartjs::parse(json, true).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let mut out = Vec::new();
    flatten(build_scene(&spec, &measurer).items, &mut out);
    out
}

#[test]
fn points_take_their_own_options() {
    let red = parse_color("#ff0000").unwrap();
    let scene = items(&radar(
        r##"{"data":[1,2,3,4],"pointRadius":[2,4,6,8],"pointBackgroundColor":"#ff0000"}"##,
    ));
    let radii: Vec<f64> = scene
        .iter()
        .filter_map(|item| match item {
            Prim::Circle { r, fill, .. } if *fill == red => Some(*r),
            _ => None,
        })
        .collect();
    assert_eq!(radii, vec![2.0, 4.0, 6.0, 8.0]);

    let diamonds = items(&radar(
        r##"{"data":[1,2,3,4],"pointStyle":"rectRot","pointBackgroundColor":"#ff0000"}"##,
    ))
    .iter()
    .filter(|item| matches!(item, Prim::Path { fill: Some(fill), .. } if *fill == red))
    .count();
    assert_eq!(diamonds, 4);

    let hidden_points = items(&radar(r#"{"data":[1,2,3,4],"pointRadius":0}"#))
        .iter()
        .filter(|item| matches!(item, Prim::Circle { .. }))
        .count();
    assert_eq!(hidden_points, 0);
}

#[test]
fn lines_take_dash_width_cap_and_join() {
    let scene = items(&radar(
        r#"{"data":[1,2,3,4],"borderDash":[6,4],"borderWidth":5}"#,
    ));
    assert!(scene.iter().any(|item| matches!(
        item,
        Prim::StyledPath { dash, stroke_width, .. } if dash == &[6.0, 4.0] && *stroke_width == 5.0
    )));

    let spec = chartjs::parse(
        &radar(r#"{"data":[1,2,3,4],"borderCapStyle":"round"}"#),
        true,
    )
    .unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let caps: Vec<LineCap> = build_scene(&spec, &measurer)
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::StrokeStyle { cap, .. } => Some(*cap),
            _ => None,
        })
        .collect();
    assert_eq!(caps, vec![LineCap::Round]);
}

#[test]
fn the_first_dataset_is_painted_last() {
    let first = parse_color("#112233").unwrap();
    let second = parse_color("#445566").unwrap();
    let scene = items(&radar(
        r##"{"data":[1,2,3,4],"backgroundColor":"#112233"},{"data":[4,3,2,1],"backgroundColor":"#445566"}"##,
    ));
    let fill_index = |color| {
        scene
            .iter()
            .position(|item| matches!(item, Prim::Path { fill: Some(fill), stroke: None, .. } if *fill == color))
            .unwrap()
    };
    assert!(fill_index(second) < fill_index(first));
}

#[test]
fn strict_mode_checks_radar_dataset_keys() {
    assert!(chartjs::parse(&radar(r#"{"data":[1,2,3,4],"pointStyle":"star"}"#), true).is_ok());
    assert!(chartjs::parse(&radar(r#"{"data":[1,2,3,4],"pointSize":3}"#), true).is_err());
    assert!(chartjs::parse(&radar(r#"{"data":[1,2,3,4],"pointStyle":"blob"}"#), true).is_err());
}

#[test]
fn missing_values_draw_no_point() {
    let circles = items(&radar(r#"{"data":[1,2],"pointRadius":5}"#))
        .into_iter()
        .filter(|item| matches!(item, Prim::Circle { .. }))
        .count();
    assert_eq!(circles, 2, "only the two values get points");
}
