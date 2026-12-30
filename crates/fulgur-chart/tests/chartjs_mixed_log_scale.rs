//! Chart.js logarithmic value scales on bar+line (mixed) charts, vertical and horizontal.
//! Expected geometry follows Chart.js 4.6.2.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::render::render_chart;

fn render(json: &str) -> String {
    render_chart(&chartjs::parse(json, false).unwrap())
}

/// The points of every `<polyline>` stroked in `stroke`, one list per polyline.
fn polylines(svg: &str, stroke: &str) -> Vec<Vec<(f64, f64)>> {
    let stroke = format!(r#"stroke="{stroke}""#);
    svg.split("<polyline ")
        .skip(1)
        .filter(|element| element[..element.find('>').unwrap()].contains(&stroke))
        .map(|line| {
            let start = line.find(r#"points=""#).unwrap() + r#"points=""#.len();
            line[start..start + line[start..].find('"').unwrap()]
                .split(' ')
                .map(|point| {
                    let (x, y) = point.split_once(',').unwrap();
                    (x.parse().unwrap(), y.parse().unwrap())
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_bar_and_line_chart_maps_values_logarithmically() {
    // 10 lies halfway between 1 and 100 on a log scale.
    let svg = render(
        r##"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
            {"label":"B","data":[1,10,100]},
            {"label":"L","type":"line","data":[1,10,100],"borderColor":"#ff0000"}]},
          "options":{"scales":{"y":{"type":"logarithmic","min":1,"max":100}}}}"##,
    );
    let lines = polylines(&svg, "#ff0000");
    let [line] = lines.as_slice() else {
        panic!("one line: {lines:?}")
    };
    let [(_, low), (_, middle), (_, high)] = line.as_slice() else {
        panic!("three points: {line:?}")
    };
    assert!((middle - (low + high) / 2.0).abs() < 0.01, "{line:?}");
}

#[test]
fn a_horizontal_bar_and_line_chart_maps_values_logarithmically() {
    let svg = render(
        r##"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
            {"label":"B","data":[1,10,100]},
            {"label":"L","type":"line","data":[1,10,100],"borderColor":"#ff0000"}]},
          "options":{"indexAxis":"y","scales":{"x":{"type":"logarithmic","min":1,"max":100}}}}"##,
    );
    let lines = polylines(&svg, "#ff0000");
    let [line] = lines.as_slice() else {
        panic!("one line: {lines:?}")
    };
    let [(low, _), (middle, _), (high, _)] = line.as_slice() else {
        panic!("three points: {line:?}")
    };
    assert!((middle - (low + high) / 2.0).abs() < 0.01, "{line:?}");
}

#[test]
fn a_zero_breaks_a_line_on_a_log_scale_in_a_bar_chart() {
    // Chart.js parses 0 on a log scale as missing: the line stops at b and d stands alone.
    let svg = render(
        r##"{"type":"bar","data":{"labels":["a","b","c","d"],"datasets":[
            {"label":"B","data":[2,10,100,1000]},
            {"label":"L","type":"line","data":[5,50,0,500],"borderColor":"#ff0000"}]},
          "options":{"scales":{"y":{"type":"logarithmic"}}}}"##,
    );
    let lines = polylines(&svg, "#ff0000");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].len(), 2, "{lines:?}");
}

#[test]
fn a_negative_value_breaks_a_horizontal_line_on_a_log_scale() {
    // A horizontal line-only chart is drawn as a mixed chart too.
    let svg = render(
        r##"{"type":"line","data":{"labels":["a","b","c","d"],"datasets":[
            {"label":"L","data":[5,50,-3,500],"borderColor":"#ff0000","fill":"start",
             "backgroundColor":"#ffcccc"}]},
          "options":{"indexAxis":"y","scales":{"x":{"type":"logarithmic"}}}}"##,
    );
    let lines = polylines(&svg, "#ff0000");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].len(), 2, "{lines:?}");
    // The fill covers only the drawn run a..b: its path has no point at c's or d's row.
    let fill = svg
        .split("<path ")
        .find(|element| element.contains(r##"fill="#ffcccc""##))
        .expect("fill path");
    let rows: Vec<f64> = lines[0].iter().map(|&(_, y)| y).collect();
    let d = &fill[fill.find(r#"d=""#).unwrap() + 3..];
    let d = &d[..d.find('"').unwrap()];
    for coordinate in d
        .split(|c: char| c.is_ascii_alphabetic())
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let y: f64 = coordinate.split(' ').nth(1).unwrap().parse().unwrap();
        assert!(
            rows.iter().any(|row| (row - y).abs() < 0.01),
            "fill point off the a..b rows: {d}"
        );
    }
}

/// The `y` of every bar `<rect>` filled with `fill` (the legend box sits above `y` 35).
fn rect_tops(svg: &str, fill: &str) -> Vec<f64> {
    let fill = format!(r#"fill="{fill}""#);
    svg.split("<rect ")
        .skip(1)
        .map(|element| &element[..element.find('>').unwrap()])
        .filter(|element| element.contains(&fill))
        .map(|element| {
            let start = element.find(r#" y=""#).unwrap() + 4;
            element[start..start + element[start..].find('"').unwrap()]
                .parse::<f64>()
                .unwrap()
        })
        .filter(|&y| y > 35.0)
        .collect()
}

#[test]
fn a_log_scale_fits_the_stacks_of_a_bar_and_line_chart() {
    // The line stacks on the bar (60 + 60): the automatic maximum is 120, so the line
    // sits above the bars instead of being clamped onto them.
    let svg = render(
        r##"{"type":"bar","data":{"labels":["a","b"],"datasets":[
            {"label":"B","data":[60,60],"stack":"s","backgroundColor":"#0000ff"},
            {"label":"L","type":"line","data":[60,60],"stack":"s","borderColor":"#ff0000"}]},
          "options":{"scales":{"y":{"type":"logarithmic","stacked":true}}}}"##,
    );
    let bars = rect_tops(&svg, "#0000ff");
    let lines = polylines(&svg, "#ff0000");
    assert_eq!(bars.len(), 2, "{svg}");
    let [line] = lines.as_slice() else {
        panic!("one line: {lines:?}")
    };
    for &(_, y) in line {
        assert!(y < bars[0] - 1.0, "line {y} above bar top {}", bars[0]);
    }
}

#[test]
fn a_negative_bar_is_not_drawn_on_a_log_scale_in_a_bar_and_line_chart() {
    let svg = render(
        r##"{"type":"bar","data":{"labels":["a","b"],"datasets":[
            {"label":"B","data":[-5,50],"base":10,"backgroundColor":"#0000ff"},
            {"label":"L","type":"line","data":[1,100],"borderColor":"#ff0000"}]},
          "options":{"scales":{"y":{"type":"logarithmic","min":1,"max":100}}}}"##,
    );
    assert_eq!(rect_tops(&svg, "#0000ff").len(), 1, "{svg}");
}
