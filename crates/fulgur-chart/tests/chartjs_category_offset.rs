//! Chart.js category index scales with `offset: false`: categories on the scale edges,
//! a lone category at the scale start. Expected numbers were measured in Chromium with
//! Chart.js 4.6.2 on the same 800x400 canvas.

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

/// The `(left, top, right, bottom)` boxes of the dataset's bars, as `<rect>`s or, when
/// clipped to the chart area, as closed `<path>`s.
fn bars(svg: &str) -> Vec<(f64, f64, f64, f64)> {
    svg.split('<')
        .filter(|tag| tag.contains("fill=\"#36a2eb\""))
        .filter_map(|tag| {
            if tag.starts_with("rect ") {
                let (x, y) = (attr(tag, "x")?, attr(tag, "y")?);
                Some((x, y, x + attr(tag, "width")?, y + attr(tag, "height")?))
            } else if tag.starts_with("path ") {
                let d = tag.split("d=\"").nth(1)?.split('"').next()?;
                let numbers: Vec<f64> = d.split(' ').filter_map(|part| part.parse().ok()).collect();
                let xs = numbers.iter().step_by(2);
                let ys = numbers.iter().skip(1).step_by(2);
                Some((
                    xs.clone().copied().fold(f64::INFINITY, f64::min),
                    ys.clone().copied().fold(f64::INFINITY, f64::min),
                    xs.copied().fold(f64::NEG_INFINITY, f64::max),
                    ys.copied().fold(f64::NEG_INFINITY, f64::max),
                ))
            } else {
                None
            }
        })
        .collect()
}

fn centre_and_height(bar: (f64, f64, f64, f64)) -> (f64, f64) {
    ((bar.1 + bar.3) / 2.0, bar.3 - bar.1)
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 0.02
}

fn horizontal(labels: &[&str], y: &str) -> String {
    let data: Vec<String> = (0..labels.len()).map(|i| (3 + i).to_string()).collect();
    let labels: Vec<String> = labels.iter().map(|label| format!("\"{label}\"")).collect();
    format!(
        r#"{{"type":"bar","width":800,"height":400,
            "data":{{"labels":[{}],"datasets":[{{"label":"A","data":[{}]}}]}},
            "options":{{"indexAxis":"y","plugins":{{"legend":{{"display":false}}}},
              "scales":{{"y":{y}}}}}}}"#,
        labels.join(","),
        data.join(",")
    )
}

#[test]
fn a_horizontal_bar_index_scale_without_offset_puts_the_categories_on_its_edges() {
    // Chromium: bars centred at 10.2, 130.67, 251.13 and 371.6, each 86.74 tall
    // (120.47 between categories x 0.8 x 0.9), the end ones cut at the chart area.
    let svg = render(&horizontal(&["a", "b", "c", "d"], r#"{"offset":false}"#));
    let shapes = bars(&svg);
    assert_eq!(shapes.len(), 4, "{svg}");
    // The end bars keep their whole shape under the chart area's clip path.
    for (bar, centre) in shapes.iter().zip([10.2, 130.67, 251.13, 371.6]) {
        let (actual_centre, height) = centre_and_height(*bar);
        assert!(
            close(actual_centre, centre) && close(height, 86.74),
            "{bar:?} vs {centre}"
        );
    }
    let clipped: Vec<bool> = svg
        .split('<')
        .filter(|tag| tag.contains("fill=\"#36a2eb\""))
        .map(|tag| tag.contains("clip-path="))
        .collect();
    assert_eq!(clipped, [true, false, false, true], "{svg}");

    // The bar default stays offset: 90.35 px bands, bars 65.05 tall.
    let svg = render(&horizontal(&["a", "b", "c", "d"], "{}"));
    let (centre, height) = centre_and_height(bars(&svg)[0]);
    assert!(close(centre, 55.375) && close(height, 65.05), "{svg}");
}

#[test]
fn a_lone_category_without_offset_sits_at_the_start_of_the_scale() {
    // Chromium: the bar is centred on the top edge (bottom when reversed) and spans
    // 361.4 x 0.8 x 0.9 = 260.21 px, cut at the chart area.
    let svg = render(&horizontal(&["a"], r#"{"offset":false}"#));
    let (centre, height) = centre_and_height(bars(&svg)[0]);
    assert!(close(centre, 10.2) && close(height, 260.21), "{svg}");
    let svg = render(&horizontal(&["a"], r#"{"offset":false,"reverse":true}"#));
    let (centre, height) = centre_and_height(bars(&svg)[0]);
    assert!(close(centre, 371.6) && close(height, 260.21), "{svg}");

    // Chart.js spans the lone category's scale over one value: an annotation at 0.5 sits
    // half way down (Chromium: y 190.9).
    let svg = render(
        r#"{"type":"bar","width":800,"height":400,
            "data":{"labels":["a"],"datasets":[{"label":"A","data":[3]}]},
            "options":{"indexAxis":"y","plugins":{"legend":{"display":false},
              "annotation":{"annotations":{"l":{"type":"line","yMin":0.5,"yMax":0.5,
                "borderColor":"red","borderWidth":2}}}},
              "scales":{"y":{"offset":false}}}}"#,
    );
    let line = svg
        .split("<line ")
        .find(|tag| tag.contains("#ff0000"))
        .expect("annotation line");
    assert!(
        attr(&format!(" {line}"), "y1").is_some_and(|y| close(y, 190.9)),
        "{svg}"
    );

    // A vertical bar sits on the left edge of the plot, under its label, 0.72 of the plot
    // wide.
    let svg = render(
        r#"{"type":"bar","width":800,"height":400,
            "data":{"labels":["a"],"datasets":[{"label":"A","data":[3]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{"x":{"offset":false}}}}"#,
    );
    let bar = bars(&svg)[0];
    let label = svg
        .split("<text ")
        .find(|tag| tag.contains(">a</text>"))
        .and_then(|tag| attr(&format!(" {tag}"), "x"))
        .expect("label");
    let plot_left = label;
    assert!(close((bar.0 + bar.2) / 2.0, plot_left), "{bar:?} {label}");
    assert!(close(bar.2 - bar.0, (800.0 - plot_left) * 0.72), "{bar:?}");
    assert!(plot_left < 40.0, "{label}");

    // A reversed line puts its lone point on the right edge.
    let svg = render(
        r#"{"type":"line","width":800,"height":400,
            "data":{"labels":["a"],"datasets":[{"label":"A","data":[3]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{"x":{"reverse":true}}}}"#,
    );
    let point = svg.split("<circle").nth(1).expect("point");
    assert!(attr(point, "cx").is_some_and(|x| x > 790.0), "{svg}");
}

#[test]
fn a_lone_category_at_the_scale_edge_keeps_room_for_its_label() {
    // Chart.js measures the padding for the first tick against where it sits. Reversed, a
    // lone category of a line chart sits at the right edge, so the plot gives up half the
    // label's width there: in Chromium the tick is at 752.57 of 800.
    let svg = render(
        r#"{"type":"line","width":800,"height":400,
            "data":{"labels":["Single category"],"datasets":[{"label":"A","data":[3]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{"x":{"reverse":true}}}}"#,
    );
    let label = svg
        .split("<text ")
        .skip(1)
        .find(|tag| tag.contains(">Single category"))
        .expect("the category label");
    let x = attr(&format!(" {label}"), "x").expect("label x");
    assert!((745.0..760.0).contains(&x), "{x}");
}

/// The x of every full-height vertical grid line, and of every x tick label, in order.
fn x_grid_and_labels(svg: &str) -> (Vec<f64>, Vec<f64>) {
    let grid = svg
        .split("<line ")
        .skip(1)
        .filter_map(|tag| {
            let tag = format!(" {tag}");
            let x = attr(&tag, "x1")?;
            (x == attr(&tag, "x2")? && attr(&tag, "y1")? < 20.0 && attr(&tag, "y2")? > 300.0)
                .then_some(x)
        })
        .collect();
    let labels = svg
        .split("<text ")
        .skip(1)
        .filter(|tag| tag.contains("text-anchor=\"middle\""))
        .filter_map(|tag| attr(&format!(" {tag}"), "x"))
        .collect();
    (grid, labels)
}

fn time_chart(chart_type: &str) -> String {
    format!(
        r#"{{"type":"{chart_type}","width":800,"height":400,
            "data":{{"datasets":[{{"label":"A","data":[
              {{"x":"2024-01-01","y":3}},{{"x":"2024-01-03","y":5}},{{"x":"2024-01-04","y":2}}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},
              "scales":{{"x":{{"type":"time","time":{{"unit":"day"}}}},"y":{{"grid":{{"display":false}}}}}}}}}}"#
    )
}

#[test]
fn a_bar_charts_time_axis_draws_its_grid_between_the_ticks() {
    // Chart.js turns `grid.offset` on for a bar chart's index scale whatever its type. In
    // Chromium the day ticks sit at 128.06, 320.04, 512.03 and 704.01 and the grid lines at
    // 32.07, 224.05, 416.04, 608.02 and 800: half way between the ticks, the outer ones
    // mirroring the first and last gaps. The y axis line at the left edge comes last.
    let svg = render(&time_chart("bar"));
    let (grid, labels) = x_grid_and_labels(&svg);
    assert_eq!(labels.len(), 4, "{svg}");
    let gap = labels[1] - labels[0];
    let expected: Vec<f64> = std::iter::once(labels[0] - gap / 2.0)
        .chain(labels.windows(2).map(|pair| (pair[0] + pair[1]) / 2.0))
        .chain(std::iter::once(labels[3] + gap / 2.0))
        .collect();
    assert_eq!(grid.len(), expected.len() + 1, "{grid:?}");
    for (line, x) in grid.iter().zip(&expected) {
        assert!(close(*line, *x), "{grid:?} vs {expected:?}");
    }
    assert!(close(expected[4], 800.0), "{expected:?}");

    // A line chart keeps its grid on the ticks.
    let svg = render(&time_chart("line"));
    let (grid, labels) = x_grid_and_labels(&svg);
    assert!(
        labels
            .iter()
            .all(|x| grid.iter().any(|line| close(*line, *x))),
        "{svg}"
    );
}
