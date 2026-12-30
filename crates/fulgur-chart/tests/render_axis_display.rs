//! Chart.js `scales.<id>.display` and the tick label options `ticks.display`,
//! `ticks.color` and `ticks.font.size`.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::Color;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn scene(json: &str) -> Scene {
    let spec = chartjs::parse(json, true).unwrap();
    build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

/// `(content, size, fill)` of every text primitive.
fn texts(scene: &Scene) -> Vec<(String, f64, Color)> {
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text {
                content,
                size,
                fill,
                ..
            } => Some((content.clone(), *size, *fill)),
            _ => None,
        })
        .collect()
}

fn text<'a>(texts: &'a [(String, f64, Color)], content: &str) -> &'a (String, f64, Color) {
    texts
        .iter()
        .find(|(text, _, _)| text == content)
        .unwrap_or_else(|| panic!("no {content:?} label in {texts:?}"))
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r, g, b, a: 1.0 }
}

/// Bottom edge of the plot: the y of the lowest horizontal grid line.
fn plot_bottom(scene: &Scene) -> f64 {
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Line { y1, y2, .. } if y1 == y2 => Some(*y1),
            _ => None,
        })
        .fold(f64::NEG_INFINITY, f64::max)
}

const LABELS: &str = r#""labels": ["Jan", "Feb", "Mar"]"#;

fn chart(kind: &str, scales: &str) -> String {
    format!(
        r#"{{"type": "{kind}", "data": {{{LABELS}, "datasets": [{{"label": "A", "data": [12, 19, 3]}}]}},
            "options": {{"plugins": {{"legend": {{"display": false}}}}, "scales": {scales}}}}}"#
    )
}

#[test]
fn tick_color_and_font_size_style_each_axis() {
    let scene = scene(&chart(
        "bar",
        r##"{"x": {"ticks": {"color": "#ff0000", "font": {"size": 18}}},
            "y": {"ticks": {"color": "#0000ff", "font": {"size": 9}}}}"##,
    ));
    let texts = texts(&scene);
    let (_, size, fill) = text(&texts, "Jan");
    assert_eq!((*size, *fill), (18.0, rgb(255, 0, 0)));
    let (_, size, fill) = text(&texts, "10");
    assert_eq!((*size, *fill), (9.0, rgb(0, 0, 255)));
}

#[test]
fn larger_x_tick_font_takes_more_room_below_the_plot() {
    let small = scene(&chart("bar", r#"{"x": {"ticks": {"font": {"size": 12}}}}"#));
    let large = scene(&chart("bar", r#"{"x": {"ticks": {"font": {"size": 24}}}}"#));
    let default = scene(&chart("bar", "{}"));
    assert_eq!(plot_bottom(&small), plot_bottom(&default));
    // The label line takes the font's Chart.js line height (1.2 em).
    assert!((plot_bottom(&small) - plot_bottom(&large) - 14.4).abs() < 1e-9);
}

#[test]
fn hidden_tick_labels_free_their_room() {
    let shown = scene(&chart("line", "{}"));
    let hidden = scene(&chart(
        "line",
        r#"{"x": {"ticks": {"display": false}}, "y": {"ticks": {"display": false}}}"#,
    ));
    let texts = texts(&hidden);
    assert!(
        !texts.iter().any(|(t, _, _)| t == "Jan" || t == "10"),
        "{texts:?}"
    );
    assert!(plot_bottom(&hidden) > plot_bottom(&shown));
    // The grid stays: only the labels go.
    assert!(
        hidden
            .items
            .iter()
            .any(|prim| matches!(prim, Prim::Line { y1, y2, .. } if y1 == y2))
    );
}

#[test]
fn undisplayed_scale_draws_nothing() {
    let scene = scene(&chart(
        "bar",
        r#"{"x": {"display": false, "title": {"display": true, "text": "Month"}},
            "y": {"display": false}}"#,
    ));
    // No labels, no titles, no grid lines or borders: only the bars remain.
    assert!(texts(&scene).is_empty(), "{:?}", texts(&scene));
    assert!(
        !scene
            .items
            .iter()
            .any(|prim| matches!(prim, Prim::Line { .. })),
        "{:?}",
        scene.items
    );
}

#[test]
fn horizontal_bar_and_scatter_take_tick_options() {
    let horizontal = scene(&chart(
        "bar",
        r#"{"x": {"ticks": {"display": false}}, "y": {"ticks": {"color": "green", "font": {"size": 16}}}}"#,
    )
    .replace(r#""scales""#, r#""indexAxis": "y", "scales""#));
    let texts_h = texts(&horizontal);
    let (_, size, fill) = text(&texts_h, "Feb");
    assert_eq!((*size, *fill), (16.0, rgb(0, 128, 0)));
    assert!(!texts_h.iter().any(|(t, _, _)| t == "10"), "{texts_h:?}");

    let scatter = scene(
        r#"{"type": "scatter",
            "data": {"datasets": [{"label": "A", "data": [{"x": 1, "y": 2}, {"x": 5, "y": 9}]}]},
            "options": {"plugins": {"legend": {"display": false}},
              "scales": {"x": {"ticks": {"font": {"size": 16}, "color": "purple"}},
                         "y": {"display": false}}}}"#,
    );
    let texts_s = texts(&scatter);
    assert!(
        texts_s
            .iter()
            .all(|(_, size, fill)| *size == 16.0 && *fill == rgb(128, 0, 128)),
        "{texts_s:?}"
    );
    assert!(!texts_s.is_empty());
}

#[test]
fn extra_value_axis_takes_tick_options() {
    let scene = scene(&format!(
        r##"{{"type": "bar", "data": {{{LABELS}, "datasets": [
              {{"label": "A", "data": [12, 19, 3]}},
              {{"label": "B", "data": [1000, 2000, 3000], "yAxisID": "y1"}}]}},
            "options": {{"plugins": {{"legend": {{"display": false}}}}, "scales": {{
              "y1": {{"position": "right", "ticks": {{"color": "#00ff00", "font": {{"size": 7}}}}}}}}}}}}"##
    ));
    let texts = texts(&scene);
    let (_, size, fill) = text(&texts, "3,000");
    assert_eq!((*size, *fill), (7.0, rgb(0, 255, 0)));
}

#[test]
fn strict_mode_rejects_a_non_boolean_display() {
    let err = chartjs::parse(&chart("bar", r#"{"x": {"display": "auto"}}"#), true)
        .err()
        .unwrap();
    assert!(err.to_string().contains("display"), "{err}");
}

/// Top of the highest text glyph, from each label's baseline and an ascent of 0.75 em.
fn highest_glyph_top(scene: &Scene) -> f64 {
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text { y, size, .. } => Some(y - size * 0.75),
            _ => None,
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn large_y_tick_labels_stay_inside_the_canvas() {
    for json in [
        chart(
            "line",
            r#"{"x": {"display": false}, "y": {"ticks": {"font": {"size": 64}}}}"#,
        ),
        r#"{"type": "scatter",
            "data": {"datasets": [{"label": "A", "data": [{"x": 1, "y": 2}, {"x": 5, "y": 9}]}]},
            "options": {"plugins": {"legend": {"display": false}},
              "scales": {"x": {"display": false}, "y": {"ticks": {"font": {"size": 64}}}}}}"#
            .to_string(),
    ] {
        let scene = scene(&json);
        assert!(highest_glyph_top(&scene) >= 0.0, "{json}");
        let lowest_glyph_bottom = scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Text { y, size, .. } => Some(y + size * 0.25),
                _ => None,
            })
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(lowest_glyph_bottom <= scene.height, "{json}");
    }
}

#[test]
fn large_y_tick_labels_stay_clear_of_the_legend() {
    for (legend, legend_label) in [("top", "Series"), ("bottom", "Series")] {
        let json = format!(
            r#"{{"type": "line", "data": {{{LABELS}, "datasets": [{{"label": "{legend_label}", "data": [12, 19, 3]}}]}},
                "options": {{"plugins": {{"legend": {{"position": "{legend}", "align": "start"}}}},
                  "scales": {{"y": {{"ticks": {{"font": {{"size": 64}}}}}}}}}}}}"#
        );
        let scene = scene(&json);
        let texts: Vec<(f64, f64, String)> = scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Text {
                    y, size, content, ..
                } => Some((*y, *size, content.clone())),
                _ => None,
            })
            .collect();
        let (legend_y, legend_size, _) = texts
            .iter()
            .find(|(_, _, content)| content == legend_label)
            .expect("legend label");
        let ticks = texts.iter().filter(|(_, size, _)| *size == 64.0);
        for (y, size, content) in ticks {
            if legend == "top" {
                assert!(
                    y - size * 0.75 >= legend_y + legend_size * 0.25,
                    "{content} overlaps the top legend"
                );
            } else {
                assert!(
                    y + size * 0.25 <= legend_y - legend_size * 0.75,
                    "{content} overlaps the bottom legend"
                );
            }
        }
    }
}

#[test]
fn large_horizontal_category_labels_stay_inside_the_canvas() {
    let json = r#"{"type": "bar", "height": 120,
        "data": {"labels": ["A", "B", "C"], "datasets": [{"label": "A", "data": [1, 2, 3]}]},
        "options": {"indexAxis": "y", "plugins": {"legend": {"display": false}},
          "scales": {"y": {"ticks": {"font": {"size": 64}}}}}}"#;
    let scene = scene(json);
    assert!(highest_glyph_top(&scene) >= 0.0);
}

#[test]
fn large_tick_labels_and_x_title_leave_a_plot() {
    // The label room is taken first; the x title band gives way to keep the plot.
    let json = r#"{"type": "line", "height": 120,
        "data": {"labels": ["A", "B"], "datasets": [{"label": "A", "data": [1, 2]}]},
        "options": {"plugins": {"legend": {"display": false}},
          "scales": {"x": {"title": {"display": true, "text": "X", "font": {"size": 160}}},
                     "y": {"ticks": {"font": {"size": 80}}}}}}"#;
    let without_title = json.replace(r#""display": true, "text": "X""#, r#""display": false"#);
    let height = |scene: &Scene| {
        let ys: Vec<f64> = scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Line { y1, y2, .. } if y1 == y2 => Some(*y1),
                _ => None,
            })
            .collect();
        ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
            - ys.iter().cloned().fold(f64::INFINITY, f64::min)
    };
    let with = height(&scene(json));
    let without = height(&scene(&without_title));
    assert!(with > 0.0, "plot collapsed");
    assert!(without >= with);
}

#[test]
fn large_y_tick_labels_stay_inside_a_plot_area_sized_scene() {
    let mut spec = chartjs::parse(
        &chart(
            "line",
            r#"{"x": {"ticks": {"display": false}}, "y": {"ticks": {"font": {"size": 80}}}}"#,
        ),
        true,
    )
    .unwrap();
    spec.size_mode = fulgur_chart::ir::SizeMode::PlotArea;
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    assert!(highest_glyph_top(&scene) >= 0.0);
    let lowest_glyph_bottom = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text { y, size, .. } => Some(y + size * 0.25),
            _ => None,
        })
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(lowest_glyph_bottom <= scene.height);
}

#[test]
fn top_legend_stays_above_a_plot_area_sized_plot() {
    let json = format!(
        r#"{{"type": "line", "data": {{{LABELS}, "datasets": [{{"label": "Series", "data": [12, 19, 3]}}]}},
            "options": {{"plugins": {{"legend": {{"position": "top", "align": "start"}}}},
              "scales": {{"y": {{"ticks": {{"font": {{"size": 64}}}}}}}}}}}}"#
    );
    let mut spec = chartjs::parse(&json, true).unwrap();
    spec.size_mode = fulgur_chart::ir::SizeMode::PlotArea;
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    let texts: Vec<(f64, f64, String)> = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text {
                y, size, content, ..
            } => Some((*y, *size, content.clone())),
            _ => None,
        })
        .collect();
    let (legend_y, legend_size, _) = texts
        .iter()
        .find(|(_, _, content)| content == "Series")
        .expect("legend label");
    let plot_top = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Line { y1, y2, .. } if y1 == y2 => Some(*y1),
            _ => None,
        })
        .fold(f64::INFINITY, f64::min);
    assert!(
        plot_top >= legend_y + legend_size * 0.25,
        "plot overlaps the legend"
    );
    for (y, size, content) in texts.iter().filter(|(_, size, _)| *size == 64.0) {
        assert!(
            y - size * 0.75 >= legend_y + legend_size * 0.25,
            "{content} overlaps the top legend"
        );
    }
}
