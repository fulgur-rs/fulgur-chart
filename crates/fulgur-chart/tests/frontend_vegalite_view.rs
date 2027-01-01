//! Vega-Lite top-level `title`, `background` and `description` on unit marks.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartJsTitleAlign, ChartJsTitlePosition, ChartSpec, Color};
use fulgur_chart::render::render_chart;
use fulgur_chart::scene::Prim;
use fulgur_chart::schema::VegaLiteSpec;
use fulgur_chart::text::TextMeasurer;

const DATA: &str =
    r#"{"values":[{"a":"A","b":28,"c":"x"},{"a":"B","b":55,"c":"y"},{"a":"C","b":43,"c":"x"}]}"#;

/// One strict-valid unit spec per mark family, with `{view}` where the view properties go.
const UNITS: &[(&str, &str)] = &[
    (
        "bar",
        r#"{"mark":"bar","encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}}"#,
    ),
    (
        "line",
        r#"{"mark":"line","encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}}"#,
    ),
    (
        "area",
        r#"{"mark":"area","encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}}"#,
    ),
    (
        "point",
        r#"{"mark":"point","encoding":{"x":{"field":"b","type":"quantitative"},"y":{"field":"b","type":"quantitative"}}"#,
    ),
    (
        "arc",
        r#"{"mark":"arc","encoding":{"theta":{"field":"b","type":"quantitative"},"color":{"field":"a","type":"nominal"}}"#,
    ),
    (
        "tick",
        r#"{"mark":"tick","encoding":{"x":{"field":"b","type":"quantitative"}}"#,
    ),
    (
        "rule",
        r#"{"mark":"rule","encoding":{"y":{"field":"b","type":"quantitative"}}"#,
    ),
    (
        "text",
        r#"{"mark":"text","encoding":{"x":{"field":"b","type":"quantitative"},"y":{"field":"b","type":"quantitative"},"text":{"field":"a","type":"nominal"}}"#,
    ),
];

fn unit(head: &str, view: &str) -> String {
    format!(r#"{head},"data":{DATA},"width":300,"height":200{view}}}"#)
}

fn parse_both(json: &str) -> ChartSpec {
    serde_json::from_str::<VegaLiteSpec>(json)
        .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn reject_both(json: &str, expected: &str) {
    for strict in [false, true] {
        let error = vegalite::parse(json, strict).expect_err(json);
        assert!(error.contains(expected), "{json}: {error}");
    }
    assert!(
        serde_json::from_str::<VegaLiteSpec>(json).is_err(),
        "typed schema must also reject {json}"
    );
}

const BLACK: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 1.0,
};

#[test]
fn every_unit_mark_accepts_title_background_and_description() {
    let view = r##","title":{"text":"Sales","subtitle":"2026"},"background":"#fafafa","description":"Sales by product""##;
    for (mark, head) in UNITS {
        let spec = parse_both(&unit(head, view));
        assert_eq!(spec.title, None, "{mark}");
        let title = spec.chartjs_title.as_ref().expect(mark);
        assert_eq!(title.text, vec!["Sales".to_string()], "{mark}");
        let subtitle = spec.chartjs_subtitle.as_ref().expect(mark);
        assert_eq!(subtitle.text, vec!["2026".to_string()], "{mark}");
        assert_eq!(
            spec.theme.background,
            Some(Color {
                r: 250,
                g: 250,
                b: 250,
                a: 1.0
            }),
            "{mark}"
        );
        let svg = render_chart(&spec);
        assert!(svg.contains(r##"fill="#fafafa""##), "{mark}: background");
        assert!(svg.contains(">Sales</text>"), "{mark}: title");
        assert!(svg.contains(">2026</text>"), "{mark}: subtitle");
        assert!(!svg.contains("Sales by product"), "{mark}: description");
    }
}

#[test]
fn titles_use_vega_defaults() {
    let spec = parse_both(&unit(
        UNITS[0].1,
        r#","title":{"text":"Sales","subtitle":"2026"}"#,
    ));
    let title = spec.chartjs_title.unwrap();
    assert_eq!(title.font_size, 13.0);
    assert_eq!(title.font_weight.as_deref(), Some("bold"));
    assert_eq!(title.color, BLACK);
    assert_eq!(title.align, ChartJsTitleAlign::Center);
    assert_eq!(title.position, ChartJsTitlePosition::Top);
    assert_eq!(title.line_height, 15.0);
    // 5px chart padding above; the subtitle carries the 4px offset.
    assert_eq!((title.padding.top, title.padding.bottom), (5.0, 0.0));
    let subtitle = spec.chartjs_subtitle.unwrap();
    assert_eq!(subtitle.font_size, 12.0);
    assert_eq!(subtitle.font_weight, None);
    assert_eq!(subtitle.color, BLACK);
    assert_eq!((subtitle.padding.top, subtitle.padding.bottom), (3.0, 4.0));

    let plain = parse_both(&unit(UNITS[0].1, r#","title":"Sales""#));
    let title = plain.chartjs_title.unwrap();
    assert_eq!((title.padding.top, title.padding.bottom), (5.0, 4.0));
    assert_eq!(plain.chartjs_subtitle, None);
}

#[test]
fn title_lines_and_styles_are_applied() {
    let spec = parse_both(&unit(
        UNITS[0].1,
        r##","title":{"text":["Line 1","Line 2"],"subtitle":["Sub"],"anchor":"start","orient":"bottom","color":"#ff0000","fontSize":20,"fontWeight":"normal","subtitleColor":"blue","subtitleFontSize":9,"subtitleFontWeight":600,"offset":10,"subtitlePadding":6}"##,
    ));
    // On the bottom the subtitle sits below the title, nearest the canvas edge, so it
    // takes the first (edge-most) title slot.
    let title = spec.chartjs_subtitle.unwrap();
    assert_eq!(title.text, vec!["Line 1".to_string(), "Line 2".to_string()]);
    assert_eq!(title.align, ChartJsTitleAlign::Start);
    assert_eq!(title.position, ChartJsTitlePosition::Bottom);
    assert_eq!(
        title.color,
        Color {
            r: 255,
            g: 0,
            b: 0,
            a: 1.0
        }
    );
    assert_eq!(title.font_size, 20.0);
    assert_eq!(title.line_height, 22.0);
    assert_eq!(title.font_weight.as_deref(), Some("normal"));
    // `padding.top` faces the plot on the bottom: the offset, then nothing to the subtitle.
    assert_eq!((title.padding.top, title.padding.bottom), (10.0, 0.0));
    let subtitle = spec.chartjs_title.unwrap();
    assert_eq!(subtitle.text, vec!["Sub".to_string()]);
    assert_eq!(subtitle.font_size, 9.0);
    assert_eq!(subtitle.font_weight.as_deref(), Some("600"));
    assert_eq!((subtitle.padding.top, subtitle.padding.bottom), (6.0, 5.0));

    // The JSON Schema accepts `600.0` for the enum value `600`, so the renderer does too.
    let decimal = parse_both(&unit(
        UNITS[0].1,
        r#","title":{"text":"T","subtitle":"S","fontWeight":700.0,"subtitleFontWeight":600.0}"#,
    ));
    assert_eq!(
        decimal.chartjs_title.unwrap().font_weight.as_deref(),
        Some("700")
    );
    assert_eq!(
        decimal.chartjs_subtitle.unwrap().font_weight.as_deref(),
        Some("600")
    );

    let lines = parse_both(&unit(UNITS[0].1, r#","title":["A","B"]"#));
    assert_eq!(
        lines.chartjs_title.unwrap().text,
        vec!["A".to_string(), "B".to_string()]
    );

    for (orient, position) in [
        ("top", ChartJsTitlePosition::Top),
        ("left", ChartJsTitlePosition::Left),
        ("right", ChartJsTitlePosition::Right),
    ] {
        let spec = parse_both(&unit(
            UNITS[0].1,
            &format!(r#","title":{{"text":"T","orient":"{orient}","anchor":"end"}}"#),
        ));
        let title = spec.chartjs_title.unwrap();
        assert_eq!(title.position, position);
        assert_eq!(title.align, ChartJsTitleAlign::End);
    }
}

#[test]
fn a_title_keeps_a_given_canvas_size() {
    let mut spec = parse_both(&unit(UNITS[0].1, r#","title":"Sales""#));
    // A canvas size (the CLI's --width / --height), not a Vega-Lite view size.
    fulgur_chart::layout::override_output_size(&mut spec, Some(300.0), Some(200.0));
    let svg = render_chart(&spec);
    assert!(svg.starts_with(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="200" viewBox="0 0 300 200">"#
    ));
    // The title sits at Vega's place: its baseline 10 px below the 5 px padding.
    let (_, y) = text_position(&spec, "Sales");
    assert!((y - 15.0).abs() < 1.0, "{y}");
}

#[test]
fn null_view_properties_are_ignored() {
    let spec = parse_both(&unit(
        UNITS[0].1,
        r#","title":null,"background":null,"description":null"#,
    ));
    assert_eq!(spec.chartjs_title, None);
    assert_eq!(spec.title, None);
    let plain = parse_both(&unit(UNITS[0].1, ""));
    assert_eq!(spec.theme.background, plain.theme.background);
}

#[test]
fn unsupported_view_properties_are_rejected() {
    for (view, expected) in [
        (r#","title":{"text":"T","dx":3}"#, "title.dx"),
        (r#","title":{"text":"T","frame":"view"}"#, "title.frame"),
        (r#","title":{"subtitle":"S"}"#, "title.text"),
        (r#","title":{"text":3}"#, "title.text"),
        (r#","title":{"text":["A",3]}"#, "title.text"),
        (r#","title":{"text":"T","anchor":"center"}"#, "title.anchor"),
        (r#","title":{"text":"T","orient":"none"}"#, "title.orient"),
        (r#","title":3"#, "title"),
        (r#","background":3"#, "background"),
        (r#","description":3"#, "description"),
    ] {
        reject_both(&unit(UNITS[0].1, view), expected);
    }
    // The typed schema types colors as plain strings and leaves number ranges to the JSON
    // Schema document (checked below); the renderer checks them.
    for (view, expected) in [
        (r#","title":{"text":"T","fontSize":0}"#, "title.fontSize"),
        (
            r#","title":{"text":"T","subtitleFontSize":201}"#,
            "title.subtitleFontSize",
        ),
        (
            r#","title":{"text":"T","fontWeight":450}"#,
            "title.fontWeight",
        ),
        (r#","title":{"text":"T","offset":-1}"#, "title.offset"),
        (
            r#","title":{"text":"T","subtitlePadding":1001}"#,
            "title.subtitlePadding",
        ),
        (r#","title":{"text":"T","color":"nope"}"#, "title.color"),
        (
            r#","title":{"text":"T","subtitleColor":"nope"}"#,
            "title.subtitleColor",
        ),
        (r#","background":"nope""#, "background"),
    ] {
        for strict in [false, true] {
            let json = unit(UNITS[0].1, view);
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert!(error.contains(expected), "{json}: {error}");
        }
    }
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../bindings/wasm/src/vegalite-schema.json")).unwrap();
    assert_eq!(
        schema["$defs"]["VlTitleParams"]["required"],
        serde_json::json!(["text"])
    );
    let params = &schema["$defs"]["VlTitleParams"]["properties"];
    for key in ["fontSize", "subtitleFontSize"] {
        assert_eq!(params[key]["exclusiveMinimum"], 0.0, "{key}");
        assert_eq!(params[key]["maximum"], 200.0, "{key}");
    }
    for key in ["offset", "subtitlePadding"] {
        assert_eq!(params[key]["minimum"], 0.0, "{key}");
        assert_eq!(params[key]["maximum"], 1000.0, "{key}");
    }
    assert_eq!(
        schema["$defs"]["VlFontWeight"]["anyOf"][1]["enum"],
        serde_json::json!([100, 200, 300, 400, 500, 600, 700, 800, 900])
    );
}

/// Canvas position of the styled text `content` in the chart's scene.
fn text_position(spec: &ChartSpec, content: &str) -> (f64, f64) {
    fn find(items: &[Prim], dx: f64, dy: f64, content: &str) -> Option<(f64, f64)> {
        items.iter().find_map(|item| match item {
            Prim::Group {
                translate_x,
                translate_y,
                children,
                ..
            } => find(children, dx + translate_x, dy + translate_y, content),
            Prim::StyledText(text) if text.content == content => Some((dx + text.x, dy + text.y)),
            _ => None,
        })
    }
    let measurer = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene(spec, &measurer);
    find(&scene.items, 0.0, 0.0, content).unwrap_or_else(|| panic!("{content} not drawn"))
}

fn text_coordinate(spec: &ChartSpec, content: &str, attribute: &str) -> f64 {
    let (x, y) = text_position(spec, content);
    if attribute == "x" { x } else { y }
}

#[test]
fn offset_moves_the_title_away_from_the_plot_on_every_edge() {
    // Distance from the canvas edge to the title text stays the 5px chart padding; the
    // offset only grows the gap on the plot side, so the text does not move.
    for (orient, attribute) in [("top", "y"), ("bottom", "y"), ("left", "x"), ("right", "x")] {
        let at = |offset: u32| {
            let json = unit(
                UNITS[0].1,
                &format!(r#","title":{{"text":"T","orient":"{orient}","offset":{offset}}}"#),
            );
            let mut spec = parse_both(&json);
            // On a given canvas size the offset does not move the text.
            fulgur_chart::layout::override_output_size(&mut spec, Some(300.0), Some(200.0));
            text_coordinate(&spec, "T", attribute)
        };
        assert!((at(0) - at(40)).abs() < 1e-6, "{orient}");
    }
    // The baseline of a right title is 10 px inside the padding, less the rounding of the
    // chart's own right edge.
    let json = unit(UNITS[0].1, r#","title":{"text":"T","orient":"right"}"#);
    let mut spec = parse_both(&json);
    fulgur_chart::layout::override_output_size(&mut spec, Some(300.0), Some(200.0));
    let x = text_coordinate(&spec, "T", "x");
    assert!((284.0..=285.0).contains(&x), "{x}");
}

#[test]
fn subtitles_sit_below_the_title_on_every_edge() {
    for (orient, attribute, title_first) in [
        ("top", "y", true),
        ("bottom", "y", true),
        ("left", "x", true),
        ("right", "x", false),
    ] {
        let json = unit(
            UNITS[0].1,
            &format!(r#","title":{{"text":"T","subtitle":"S","orient":"{orient}"}}"#),
        );
        let spec = parse_both(&json);
        let title = text_coordinate(&spec, "T", attribute);
        let subtitle = text_coordinate(&spec, "S", attribute);
        assert_eq!(
            title < subtitle,
            title_first,
            "{orient}: {title} vs {subtitle}"
        );
    }
}
