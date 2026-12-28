//! Chart.js scale titles: the title box is `font.lineHeight` plus the top and bottom
//! `padding` (`getTitleHeight`), the font defaults to the chart font, and the title is
//! centred on its line `padding` inside the outer edge (`drawTitle`), with its font family,
//! weight and style. Vega-Lite titles keep their own layout.

mod support;

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::{chartjs, vegalite};
use fulgur_chart::guard::{InputLimits, validate_spec};
use fulgur_chart::ir::TextBaseline;
use fulgur_chart::scene::{Prim, Scene, StyledText};
use fulgur_chart::text::TextMeasurer;

const EPS: f64 = 1e-6;
/// Outer padding of the canvas around the chart.
const OUTER_PAD: f64 = 8.0;

fn scene(json: &str) -> Scene {
    let spec = chartjs::parse(json, true).unwrap();
    support::build_chart(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap()).unwrap()
}

/// A line chart; `scales` is the `options.scales` object.
fn line(scales: &str) -> String {
    format!(
        r#"{{"type":"line","data":{{"labels":["A","B","C","D"],"datasets":[{{"label":"s","data":[10,20,15,30]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{scales}}}}}"#
    )
}

/// Position `(x, y)` of the plain text `content`.
fn text_at(scene: &Scene, content: &str) -> (f64, f64) {
    scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x, y, content: c, ..
            } if c == content => Some((*x, *y)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no text {content:?}"))
}

fn styled<'a>(scene: &'a Scene, content: &str) -> &'a StyledText {
    scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::StyledText(text) if text.content == content => Some(&**text),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no styled text {content:?}"))
}

/// How far the titles move the plot: the first x label moves right by the y title box and
/// the lowest y label moves up by the x title box.
fn title_shift(scales: &str) -> (f64, f64) {
    let plain = scene(&line("{}"));
    let titled = scene(&line(scales));
    let (a_plain, _) = text_at(&plain, "A");
    let (a_titled, _) = text_at(&titled, "A");
    let (_, low_plain) = text_at(&plain, "10");
    let (_, low_titled) = text_at(&titled, "10");
    (a_titled - a_plain, low_plain - low_titled)
}

const TITLES: &str = r#"{"x":{"title":{"display":true,"text":"Month"}},
                         "y":{"title":{"display":true,"text":"Value"}}}"#;

#[test]
fn default_title_box_is_the_line_height_and_four_pixels_each_side() {
    // Chart.js: 12px font, 1.2 line height, padding 4 + 4 = 22.4px on each axis.
    let (left, bottom) = title_shift(TITLES);
    assert!((left - 22.4).abs() < EPS, "{left}");
    assert!((bottom - 22.4).abs() < EPS, "{bottom}");

    let chart = scene(&line(TITLES));
    let y_title = styled(&chart, "Value");
    let x_title = styled(&chart, "Month");
    for title in [y_title, x_title] {
        assert!((title.size - 12.0).abs() < EPS, "{}", title.size);
        assert_eq!(title.baseline, TextBaseline::Middle);
    }
    assert_eq!(y_title.rotate_deg, Some(-90.0));
    assert_eq!(x_title.rotate_deg, None);
    // Centred 4px + half a line inside the outer edges.
    assert!(
        (y_title.x - (OUTER_PAD + 4.0 + 7.2)).abs() < EPS,
        "{}",
        y_title.x
    );
    assert!(
        (x_title.y - (chart.height - OUTER_PAD - 4.0 - 7.2)).abs() < EPS,
        "{}",
        x_title.y
    );
}

#[test]
fn padding_line_height_and_size_set_the_title_box() {
    // 20px font with a 2× line height and 10px padding: 40 + 20.
    let (left, bottom) = title_shift(
        r#"{"x":{"title":{"display":true,"text":"Month","padding":10,"font":{"size":20,"lineHeight":2}}},
            "y":{"title":{"display":true,"text":"Value","padding":10,"font":{"size":20,"lineHeight":2}}}}"#,
    );
    assert!((left - 60.0).abs() < EPS, "{left}");
    assert!((bottom - 60.0).abs() < EPS, "{bottom}");

    // A side the object leaves out keeps 4px; `lineHeight` in px is taken as is.
    let scales = r#"{"x":{"title":{"display":true,"text":"Month","padding":{"top":0},"font":{"lineHeight":"30px"}}},
                     "y":{"title":{"display":true,"text":"Value","padding":{"top":6,"bottom":0}}}}"#;
    let (left, bottom) = title_shift(scales);
    assert!((left - (14.4 + 6.0)).abs() < EPS, "{left}");
    assert!((bottom - (30.0 + 4.0)).abs() < EPS, "{bottom}");
    let chart = scene(&line(scales));
    // The y title sits `padding.top` from the left edge; the x title `padding.bottom`
    // from the bottom.
    assert!((styled(&chart, "Value").x - (OUTER_PAD + 6.0 + 7.2)).abs() < EPS);
    assert!((styled(&chart, "Month").y - (chart.height - OUTER_PAD - 4.0 - 15.0)).abs() < EPS);
}

#[test]
fn a_large_x_title_on_a_short_canvas_stays_on_the_canvas() {
    // The plot keeps its minimum height, so the 96px title box cannot fit below it; the
    // title line still ends `padding.bottom` above the canvas bottom.
    let json = r#"{"type":"line","data":{"labels":["A","B"],"datasets":[{"label":"s","data":[1,2]}]},
        "options":{"plugins":{"legend":{"display":false}},
          "scales":{"x":{"title":{"display":true,"text":"Month","font":{"size":80}}}}},
        "height":100}"#;
    let spec = chartjs::parse(json, false).unwrap();
    assert!((spec.height - 100.0).abs() < EPS, "{}", spec.height);
    let chart = support::build_chart(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap()).unwrap();
    let title = styled(&chart, "Month");
    assert!(
        title.y + 48.0 <= chart.height - 4.0 + EPS,
        "title centre {} on a {}px canvas",
        title.y,
        chart.height
    );
}

#[test]
fn a_shrunk_x_title_stays_above_a_bottom_legend() {
    // 140px canvas, bottom legend, 100px of padding above the title: the plot keeps its
    // minimum height, so the title is pulled up to end above the legend band.
    let scales =
        r#"{"x":{"title":{"display":true,"text":"Month","padding":{"top":100,"bottom":0}}}}"#;
    let charts = [
        format!(
            r#"{{"type":"line","data":{{"labels":["A","B"],"datasets":[{{"label":"s","data":[1,2]}}]}},
                "options":{{"plugins":{{"legend":{{"position":"bottom"}}}},"scales":{scales}}},"height":140}}"#
        ),
        format!(
            r#"{{"type":"bar","data":{{"labels":["A","B"],"datasets":[{{"label":"s","data":[1,2]}}]}},
                "options":{{"indexAxis":"y","plugins":{{"legend":{{"position":"bottom"}}}},"scales":{scales}}},"height":140}}"#
        ),
        format!(
            r#"{{"type":"scatter","data":{{"datasets":[{{"label":"s","data":[{{"x":1,"y":2}},{{"x":3,"y":4}}]}}]}},
                "options":{{"plugins":{{"legend":{{"position":"bottom"}}}},"scales":{scales}}},"height":140}}"#
        ),
    ];
    for json in charts {
        let chart = support::build_chart(
            &chartjs::parse(&json, false).unwrap(),
            &TextMeasurer::new(DEFAULT_FONT).unwrap(),
        )
        .unwrap();
        let title = styled(&chart, "Month");
        // The legend swatch is the topmost thing in the bottom legend band.
        let legend_top = chart
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Rect { y, .. } if *y > chart.height / 2.0 => Some(*y),
                _ => None,
            })
            .fold(f64::INFINITY, f64::min);
        assert!(legend_top.is_finite(), "{json}");
        assert!(
            title.y + 7.2 <= legend_top + EPS,
            "title line ends at {} below the legend at {legend_top}: {json}",
            title.y + 7.2
        );
    }
}

#[test]
fn a_very_large_title_font_sizes_its_box_by_the_drawn_size() {
    // The box follows the size the title is drawn at, even past 512px.
    let json = r#"{"type":"line","data":{"labels":["A","B"],"datasets":[{"label":"s","data":[1,2]}]},
        "options":{"plugins":{"legend":{"display":false}},
          "scales":{"y":{"title":{"display":true,"text":"Value","font":{"size":1000}}}}},
        "width":4000,"height":4000}"#;
    let chart = support::build_chart(
        &chartjs::parse(json, false).unwrap(),
        &TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .unwrap();
    let title = styled(&chart, "Value");
    assert!((title.size - 1000.0).abs() < EPS);
    assert!(
        (title.x - (OUTER_PAD + 4.0 + 600.0)).abs() < EPS,
        "{}",
        title.x
    );
}

#[test]
fn title_font_family_weight_and_style_are_written() {
    let chart = scene(&line(
        r#"{"x":{"title":{"display":true,"text":"Month","font":{"family":"Georgia","weight":"bold","style":"italic"}}},
            "y":{"title":{"display":true,"text":"Value","font":{"weight":600}}}}"#,
    ));
    let x_title = styled(&chart, "Month");
    assert_eq!(x_title.font_family.as_deref(), Some("Georgia"));
    assert_eq!(x_title.font_weight.as_deref(), Some("bold"));
    assert_eq!(x_title.font_style.as_deref(), Some("italic"));
    let y_title = styled(&chart, "Value");
    assert_eq!(y_title.font_family, None);
    assert_eq!(y_title.font_weight.as_deref(), Some("600"));

    let svg = fulgur_chart::svg::render_svg(&chart, "sans-serif");
    let month = svg
        .split("<text")
        .find(|text| text.contains(">Month<"))
        .expect("x title in the SVG");
    for attribute in [
        r#"font-family="Georgia""#,
        r#"font-weight="bold""#,
        r#"font-style="italic""#,
        r#"dominant-baseline="central""#,
    ] {
        assert!(month.contains(attribute), "{month}");
    }
}

#[test]
fn bar_horizontal_bar_scatter_and_extra_axes_use_the_title_box() {
    let bar = |index_axis: &str, scales: &str| {
        format!(
            r#"{{"type":"bar","data":{{"labels":["A","B"],"datasets":[{{"label":"s","data":[10,20]}}]}},
                "options":{{"indexAxis":"{index_axis}","plugins":{{"legend":{{"display":false}}}},"scales":{scales}}}}}"#
        )
    };
    for index_axis in ["x", "y"] {
        let chart = scene(&bar(index_axis, TITLES));
        let y_title = styled(&chart, "Value");
        let x_title = styled(&chart, "Month");
        assert!((y_title.x - (OUTER_PAD + 11.2)).abs() < EPS, "{index_axis}");
        assert!(
            (x_title.y - (chart.height - OUTER_PAD - 11.2)).abs() < EPS,
            "{index_axis}: {}",
            x_title.y
        );
        assert_eq!(x_title.baseline, TextBaseline::Middle);
    }

    let scatter = scene(&format!(
        r#"{{"type":"scatter","data":{{"datasets":[{{"label":"s","data":[{{"x":1,"y":2}},{{"x":3,"y":4}}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{TITLES}}}}}"#
    ));
    assert!((styled(&scatter, "Value").x - (OUTER_PAD + 11.2)).abs() < EPS);
    assert!((styled(&scatter, "Month").size - 12.0).abs() < EPS);

    // A right-hand axis reads top to bottom, centred `padding.top` inside its outer edge.
    let multi = scene(
        r#"{"type":"line","data":{"labels":["A","B"],"datasets":[
              {"label":"l","data":[1,2]},{"label":"r","data":[10,20],"yAxisID":"y1"}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y1":{"position":"right","title":{"display":true,"text":"Right"}}}}}"#,
    );
    let right = styled(&multi, "Right");
    assert_eq!(right.rotate_deg, Some(90.0));
    assert_eq!(right.baseline, TextBaseline::Middle);
    assert!((right.size - 12.0).abs() < EPS);
}

#[test]
fn vega_lite_axis_titles_keep_their_layout() {
    let spec = vegalite::parse(
        r#"{"mark":"bar","data":{"values":[{"a":"A","b":1},{"a":"B","b":2}]},
            "encoding":{"x":{"field":"a","type":"nominal","axis":{"title":"Cat"}},
                        "y":{"field":"b","type":"quantitative","axis":{"title":"Val"}}}}"#,
        true,
    )
    .unwrap();
    let chart = support::build_chart(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap()).unwrap();
    // Plain text at 1.1 em of the theme font (11px for Vega-Lite), as before.
    let expected = 1.1 * spec.theme.font_size;
    for title in ["Cat", "Val"] {
        assert!(
            chart.items.iter().any(|prim| matches!(
                prim,
                Prim::Text { content, size, .. } if content == title && (*size - expected).abs() < EPS
            )),
            "Vega-Lite title {title:?} stays plain text"
        );
    }
}

#[test]
fn long_title_font_strings_are_rejected() {
    let limits = InputLimits::default();
    let long = "a".repeat(limits.max_label_bytes + 1);
    let json = line(&format!(
        r#"{{"y":{{"title":{{"display":true,"text":"Value","font":{{"style":"{long}"}}}}}}}}"#
    ));
    let error = validate_spec(&chartjs::parse(&json, false).unwrap(), &limits).unwrap_err();
    assert!(error.contains("scales.y.title.font.style"), "{error}");
    assert!(validate_spec(&chartjs::parse(&line(TITLES), false).unwrap(), &limits).is_ok());
}
