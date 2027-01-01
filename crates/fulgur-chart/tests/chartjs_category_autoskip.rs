//! Chart.js `autoSkip` on the category index scale of a horizontal bar chart. Expected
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

fn chart(count: usize, extra: &str) -> String {
    let labels: Vec<String> = (0..count).map(|i| format!("\"C{i}\"")).collect();
    let data: Vec<String> = (0..count).map(|i| ((i * 7) % 13 + 1).to_string()).collect();
    format!(
        r#"{{"type":"bar","width":800,"height":400,
            "data":{{"labels":[{}],"datasets":[{{"label":"A","data":[{}]}}]}},
            "options":{{"indexAxis":"y","plugins":{{"legend":{{"display":false}}}}{extra}}}}}"#,
        labels.join(","),
        data.join(",")
    )
}

/// The category labels drawn, and the y of every full-width horizontal grid line.
fn labels_and_grid(svg: &str) -> (Vec<String>, Vec<f64>) {
    let labels = svg
        .split("<text ")
        .skip(1)
        .filter_map(|tag| {
            let text = tag.split('>').nth(1)?.split('<').next()?;
            text.starts_with('C').then(|| text.to_string())
        })
        .collect();
    let grid = svg
        .split("<line ")
        .skip(1)
        .filter_map(|tag| {
            let tag = format!(" {tag}");
            let y = attr(&tag, "y1")?;
            (y == attr(&tag, "y2")? && attr(&tag, "x2")? - attr(&tag, "x1")? > 500.0).then_some(y)
        })
        .collect();
    (labels, grid)
}

#[test]
fn a_horizontal_bar_chart_skips_the_category_labels_that_do_not_fit() {
    // 60 categories on a 361.4px scale: Chart.js keeps every third (C0, C3, …, C57) and
    // draws its grid lines between the kept ticks, from 22.5 to 365.5, 18.07 apart.
    let svg = render(&chart(60, ""));
    let (labels, grid) = labels_and_grid(&svg);
    let expected: Vec<String> = (0..60).step_by(3).map(|i| format!("C{i}")).collect();
    assert_eq!(labels, expected);
    // The grid lines between the kept ticks, then the x axis line at the bottom.
    assert_eq!(grid.len(), 21, "{grid:?}");
    assert!((grid[0] - 22.5).abs() < 1.0, "{grid:?}");
    assert!((grid[19] - 365.5).abs() < 1.0, "{grid:?}");
    assert!(
        grid.windows(2)
            .take(19)
            .all(|pair| (pair[1] - pair[0] - 18.07).abs() < 0.05)
    );
}

#[test]
fn every_category_label_stays_when_auto_skip_is_off_or_they_fit() {
    let svg = render(&chart(
        60,
        r#","scales":{"y":{"ticks":{"autoSkip":false}}}"#,
    ));
    assert_eq!(labels_and_grid(&svg).0.len(), 60);
    let svg = render(&chart(12, ""));
    assert_eq!(labels_and_grid(&svg).0.len(), 12);
}

#[test]
fn max_ticks_limit_caps_the_kept_category_labels() {
    // Chart.js: maxTicksLimit 5 keeps C0, C12, C24, C36 and C48.
    let svg = render(&chart(
        60,
        r#","scales":{"y":{"ticks":{"maxTicksLimit":5}}}"#,
    ));
    let expected: Vec<String> = (0..60).step_by(12).map(|i| format!("C{i}")).collect();
    assert_eq!(labels_and_grid(&svg).0, expected);
}

#[test]
fn max_ticks_limit_also_steps_over_the_grid_lines() {
    // `_computeGridLineItems` draws every ceil((5 + 1) / 5) = 2nd of the offset lines; the
    // first falls off the scale, so Chromium draws two: at 121.5 and 266.5.
    let svg = render(&chart(
        60,
        r#","scales":{"y":{"ticks":{"maxTicksLimit":5}}}"#,
    ));
    let grid = labels_and_grid(&svg).1;
    assert_eq!(grid.len(), 3, "{grid:?}");
    assert!((grid[0] - 121.5).abs() < 1.0, "{grid:?}");
    assert!((grid[1] - 266.5).abs() < 1.0, "{grid:?}");
}

#[test]
fn min_rotation_does_not_thin_out_the_unrotated_y_labels() {
    // The y category labels are drawn unrotated, so a `minRotation` must not size them as
    // rotated (which would keep one wide label only).
    let labels: Vec<String> = (0..12)
        .map(|i| format!("\"C{i} a rather long category label\""))
        .collect();
    let json = format!(
        r#"{{"type":"bar","width":800,"height":400,
            "data":{{"labels":[{}],"datasets":[{{"label":"A","data":[1,2,3,4,5,6,7,8,9,10,11,12]}}]}},
            "options":{{"indexAxis":"y","plugins":{{"legend":{{"display":false}}}},
              "scales":{{"y":{{"ticks":{{"minRotation":90}}}}}}}}}}"#,
        labels.join(",")
    );
    let shown = labels_and_grid(&render(&json)).0;
    assert_eq!(shown.len(), 12, "{shown:?}");
}
