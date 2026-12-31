//! Chart.js arc `borderColor` / `borderWidth` on pie, doughnut and polarArea charts.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::Color;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{LineJoin, Prim};
use fulgur_chart::text::TextMeasurer;

const WHITE: Color = Color {
    r: 255,
    g: 255,
    b: 255,
    a: 1.0,
};

/// Each filled slice's (outline color, outline width, join), in drawing order.
fn slices(json: &str) -> Vec<(Option<Color>, f64, LineJoin)> {
    fn walk(items: &[Prim], join: LineJoin, out: &mut Vec<(Option<Color>, f64, LineJoin)>) {
        for item in items {
            match item {
                Prim::StrokeStyle { join, children, .. } => walk(children, *join, out),
                Prim::Group { children, .. } => walk(children, join, out),
                Prim::Path {
                    fill: Some(_),
                    stroke,
                    stroke_width,
                    d,
                } if d.contains(" A ") => out.push((*stroke, *stroke_width, join)),
                _ => {}
            }
        }
    }
    let spec = chartjs::parse(json, true).unwrap();
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    let mut out = Vec::new();
    walk(&scene.items, LineJoin::Miter, &mut out);
    out
}

fn hex(r: u8, g: u8, b: u8) -> Option<Color> {
    Some(Color { r, g, b, a: 1.0 })
}

#[test]
fn arcs_default_to_white_two_pixel_bevelled_borders() {
    for kind in ["pie", "doughnut", "polarArea"] {
        let got = slices(&format!(
            r#"{{"type":"{kind}","data":{{"labels":["a","b","c"],"datasets":[{{"data":[1,2,3]}}]}}}}"#
        ));
        assert_eq!(got.len(), 3, "{kind}");
        for slice in got {
            assert_eq!(slice, (Some(WHITE), 2.0, LineJoin::Bevel), "{kind}");
        }
    }
}

#[test]
fn arcs_draw_each_datas_border_color_and_width() {
    for kind in ["pie", "doughnut", "polarArea"] {
        let got = slices(&format!(
            r##"{{"type":"{kind}","data":{{"labels":["a","b","c"],"datasets":[{{"data":[1,2,3],
                "borderColor":["#ff0000","#00ff00","#0000ff"],"borderWidth":[1,0,5]}}]}}}}"##
        ));
        assert_eq!(
            got,
            vec![
                (hex(255, 0, 0), 1.0, LineJoin::Bevel),
                (None, 0.0, LineJoin::Bevel),
                (hex(0, 0, 255), 5.0, LineJoin::Bevel),
            ],
            "{kind}"
        );
    }
    // A scalar border applies to every arc, and short arrays cycle.
    let got = slices(
        r##"{"type":"doughnut","data":{"labels":["a","b","c"],"datasets":[{"data":[1,2,3],
            "borderColor":"#000000","borderWidth":[3,4]}]}}"##,
    );
    let widths: Vec<f64> = got.iter().map(|slice| slice.1).collect();
    assert_eq!(widths, [3.0, 4.0, 3.0]);
    assert!(got.iter().all(|slice| slice.0 == hex(0, 0, 0)));
}

#[test]
fn doughnut_rings_keep_room_for_the_widest_border_of_the_first_dataset() {
    let outer = |widths: &str| {
        let spec = chartjs::parse(
            &format!(
                r#"{{"type":"doughnut","data":{{"labels":["a","b"],"datasets":[{{"data":[1,1],"borderWidth":{widths}}}]}},
                    "options":{{"plugins":{{"legend":{{"display":false}}}}}}}}"#
            ),
            true,
        )
        .unwrap();
        let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let svg = fulgur_chart::svg::render_svg(&scene, "sans-serif");
        let d = svg.split("d=\"").nth(1).unwrap();
        // "M x y A r r ...": the outer radius.
        d.split_whitespace().nth(4).unwrap().parse::<f64>().unwrap()
    };
    // Chart.js `getMaxBorderWidth`: the room is the largest width, not the first.
    assert_eq!(outer("[2,10]") - outer("10"), 0.0);
    assert!((outer("2") - outer("[2,10]") - 4.0).abs() < 0.011);
}

#[test]
fn border_width_arrays_are_rejected_off_arcs() {
    let error = chartjs::parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1],"borderWidth":[1,2]}]}}"#,
        true,
    )
    .unwrap_err();
    assert!(error.contains("borderWidth"), "{error}");
}
