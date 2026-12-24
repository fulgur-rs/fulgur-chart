//! Chart.js `ticks.font.family`, `weight` and `style`: every tick label of the axis carries
//! them as SVG font attributes, and the rest of the chart is laid out as before.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::guard::{InputLimits, validate_spec};
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

/// A text's family, weight and style.
type Font = (Option<String>, Option<String>, Option<String>);
/// A text's content and font.
type FontedText = (String, Option<String>, Option<String>, Option<String>);

fn scene(json: &str) -> Scene {
    let spec = chartjs::parse(json, true).unwrap();
    build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

/// `(content, family, weight, style)` of every text in the scene, plain text with no font
/// attributes.
fn texts(scene: &Scene) -> Vec<FontedText> {
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text { content, .. } => Some((content.clone(), None, None, None)),
            Prim::StyledText(text) => Some((
                text.content.clone(),
                text.font_family.clone(),
                text.font_weight.clone(),
                text.font_style.clone(),
            )),
            _ => None,
        })
        .collect()
}

fn styled(
    family: &str,
    weight: &str,
    style: &str,
) -> (Option<String>, Option<String>, Option<String>) {
    (
        Some(family.to_owned()),
        Some(weight.to_owned()),
        Some(style.to_owned()),
    )
}

fn font_of(texts: &[FontedText], content: &str) -> Font {
    let (_, family, weight, style) = texts
        .iter()
        .find(|(text, ..)| text == content)
        .unwrap_or_else(|| panic!("no text {content:?} in {texts:?}"));
    (family.clone(), weight.clone(), style.clone())
}

const X_FONT: &str = r#"{"family":"Georgia","weight":"bold","style":"italic"}"#;
const Y_FONT: &str = r#"{"family":"Courier New","weight":600}"#;

fn line_chart(x_font: &str, y_font: &str) -> String {
    format!(
        r#"{{"type":"line","width":800,"height":450,
            "data":{{"labels":["Alpha","Beta","Gamma"],"datasets":[{{"label":"Visits","data":[10,30,20]}}]}},
            "options":{{"scales":{{"x":{{"ticks":{{"font":{x_font}}}}},"y":{{"ticks":{{"font":{y_font}}}}}}}}}}}"#
    )
}

#[test]
fn each_axis_labels_its_ticks_in_its_own_font() {
    let texts = texts(&scene(&line_chart(X_FONT, Y_FONT)));
    for label in ["Alpha", "Beta", "Gamma"] {
        assert_eq!(
            font_of(&texts, label),
            styled("Georgia", "bold", "italic"),
            "{label}"
        );
    }
    for label in ["10", "20", "30"] {
        let (family, weight, style) = font_of(&texts, label);
        assert_eq!(family.as_deref(), Some("Courier New"), "{label}");
        assert_eq!(weight.as_deref(), Some("600"), "{label}");
        assert_eq!(style, None, "{label}");
    }
    // The legend keeps the theme font.
    assert_eq!(font_of(&texts, "Visits"), (None, None, None));
}

#[test]
fn tick_fonts_leave_the_layout_unchanged() {
    let plain = scene(&line_chart("{}", "{}"));
    let styled = scene(&line_chart(X_FONT, Y_FONT));
    let position = |scene: &Scene| -> Vec<(String, f64, f64)> {
        scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Text { content, x, y, .. } => Some((content.clone(), *x, *y)),
                Prim::StyledText(text) => Some((text.content.clone(), text.x, text.y)),
                _ => None,
            })
            .collect()
    };
    assert_eq!(position(&plain), position(&styled));
    assert!(
        plain
            .items
            .iter()
            .all(|prim| !matches!(prim, Prim::StyledText(_))),
        "no tick font means plain text labels"
    );
}

#[test]
fn bar_time_scatter_and_extra_axes_take_the_tick_font() {
    let specs = [
        // Vertical and horizontal bars, with category and value axes.
        r#"{"type":"bar","data":{"labels":["Alpha","Beta"],"datasets":[{"label":"A","data":[10,30]}]},
            "options":{"scales":{"x":{"ticks":{"font":FONT}},"y":{"ticks":{"font":FONT}}}}}"#,
        r#"{"type":"bar","data":{"labels":["Alpha","Beta"],"datasets":[{"label":"A","data":[10,30]}]},
            "options":{"indexAxis":"y","scales":{"x":{"ticks":{"font":FONT}},"y":{"ticks":{"font":FONT}}}}}"#,
        // A time axis.
        r#"{"type":"line","data":{"labels":["2024-01-01","2024-01-03"],"datasets":[{"label":"A","data":[10,30]}]},
            "options":{"scales":{"x":{"type":"time","time":{"unit":"day","displayFormats":{"day":"%b %d"}},
              "ticks":{"font":FONT}},"y":{"ticks":{"font":FONT}}}}}"#,
        // A scatter chart.
        r#"{"type":"scatter","data":{"datasets":[{"label":"A","data":[{"x":10,"y":10},{"x":30,"y":30}]}]},
            "options":{"scales":{"x":{"ticks":{"font":FONT}},"y":{"ticks":{"font":FONT}}}}}"#,
        // A second value axis.
        r#"{"type":"line","data":{"labels":["Alpha","Beta"],"datasets":[{"label":"A","data":[10,30]},
              {"label":"B","data":[100,300],"yAxisID":"y1"}]},
            "options":{"scales":{"x":{"ticks":{"font":FONT}},"y":{"ticks":{"font":FONT}},
              "y1":{"position":"right","ticks":{"font":FONT}}}}}"#,
        // Rotated category labels.
        r#"{"type":"bar","width":300,"height":300,"data":{"labels":["A long category name","Another long category name",
              "Yet another long category"],"datasets":[{"label":"A","data":[10,30,20]}]},
            "options":{"scales":{"x":{"ticks":{"font":FONT}},"y":{"ticks":{"font":FONT}}}}}"#,
    ];
    let font = r#"{"family":"Georgia","weight":"bold"}"#;
    for spec in specs {
        let scene = scene(&spec.replace("FONT", font));
        let texts = texts(&scene);
        let legend = ["A", "B"];
        let plain: Vec<_> = texts
            .iter()
            .filter(|(content, family, ..)| family.is_none() && !legend.contains(&content.as_str()))
            .collect();
        assert!(plain.is_empty(), "{spec}: {plain:?}");
        assert!(
            texts
                .iter()
                .filter(
                    |(_, family, weight, _)| family.as_deref() == Some("Georgia")
                        && weight.as_deref() == Some("bold")
                )
                .count()
                >= 4,
            "{spec}: {texts:?}"
        );
    }
}

#[test]
fn rotated_labels_keep_their_rotation() {
    let spec = r#"{"type":"bar","width":300,"height":300,"data":{"labels":["A long category name",
          "Another long category name","Yet another long category"],"datasets":[{"label":"A","data":[10,30,20]}]},
        "options":{"scales":{"x":{"ticks":{"font":{"weight":"bold"}}}}}}"#;
    let scene = scene(spec);
    let rotated = scene
        .items
        .iter()
        .filter(|prim| {
            matches!(prim, Prim::StyledText(text)
                if text.rotate_deg.is_some_and(|deg| deg != 0.0)
                    && text.font_weight.as_deref() == Some("bold"))
        })
        .count();
    assert_eq!(rotated, 3);
}

#[test]
fn svg_output_writes_the_font_attributes() {
    let spec = chartjs::parse(&line_chart(X_FONT, "{}"), true).unwrap();
    let svg = fulgur_chart::svg::render_svg(
        &build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap()),
        "Noto Sans JP",
    );
    assert!(
        svg.contains(
            r#"font-family="Georgia" font-size="12" font-weight="bold" font-style="italic""#
        ),
        "{svg}"
    );
}

#[test]
fn long_tick_font_strings_are_rejected() {
    let limits = InputLimits::default();
    let long = "a".repeat(limits.max_label_bytes + 1);
    let json = line_chart(&format!(r#"{{"family":"{long}"}}"#), "{}");
    let error = validate_spec(&chartjs::parse(&json, false).unwrap(), &limits).unwrap_err();
    assert!(error.contains("scales.x.ticks.font.family"), "{error}");

    // Each string fits, but copied onto every label they would pass the total text limit.
    let limits = InputLimits {
        max_total_text_bytes: 5_000,
        ..InputLimits::default()
    };
    let json = line_chart(r#"{"family":"Georgia"}"#, "{}");
    let error = validate_spec(&chartjs::parse(&json, false).unwrap(), &limits).unwrap_err();
    assert!(error.contains("tick label font attribute bytes"), "{error}");
    assert!(
        validate_spec(
            &chartjs::parse(&line_chart("{}", "{}"), false).unwrap(),
            &limits
        )
        .is_ok()
    );
}
