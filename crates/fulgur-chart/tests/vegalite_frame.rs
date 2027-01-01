//! The image around a Vega-Lite view: `padding`, titles and output sizes. Expected sizes
//! are those of Vega-Lite 6.5.0 / Vega 6 for the same specs.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::guard::{InputLimits, validate_spec};
use fulgur_chart::ir::ChartSpec;
use fulgur_chart::layout::{
    ChartSize, build_scene, build_scene_checked_with_limits, chart_size, override_output_size,
    override_output_size_with_font_and_limits,
};
use fulgur_chart::model::build_model;
use fulgur_chart::render::{chart_size_with_limits, render_chart_with_limits};
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn measurer() -> TextMeasurer<'static> {
    TextMeasurer::new(DEFAULT_FONT).unwrap()
}

/// A pie in a 100x50 view, so that only `extra` adds to the view.
fn bare(extra: &str) -> String {
    format!(
        r#"{{"data":{{"values":[{{"a":"A","v":1}},{{"a":"B","v":2}}]}},"mark":"arc","width":100,"height":50,
        "encoding":{{"theta":{{"field":"v","type":"quantitative"}},
          "color":{{"field":"a","type":"nominal","legend":null}}}}{extra}}}"#
    )
}

fn spec(json: &str) -> ChartSpec {
    vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"))
}

/// The group that places the chart, as `(translate_x, translate_y, children)`.
fn frame(scene: &Scene) -> (f64, f64, &[Prim]) {
    scene
        .items
        .iter()
        .find_map(|item| match item {
            Prim::Group {
                translate_x,
                translate_y,
                clip: None,
                children,
            } => Some((*translate_x, *translate_y, children.as_slice())),
            _ => None,
        })
        .expect("a framed view")
}

/// The pie's center on the image and its radius. The pie sits in the middle of the view.
fn pie(spec: &ChartSpec) -> ((f64, f64), f64) {
    let scene = build_scene(spec, &measurer());
    let (dx, dy, children) = frame(&scene);
    let d = children
        .iter()
        .find_map(|item| match item {
            Prim::Path { d, .. } if d.contains(" A ") => Some(d),
            _ => None,
        })
        .expect("a pie slice");
    let numbers: Vec<f64> = d
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    // M x y A r r rotation large sweep x y L cx cy Z
    let [.., cx, cy] = numbers[..] else {
        panic!("{d}")
    };
    ((cx + dx, cy + dy), numbers[2])
}

/// The top left corner of the 100x50 view on the image.
fn origin(spec: &ChartSpec) -> (f64, f64) {
    let ((x, y), radius) = pie(spec);
    assert!((radius - 25.0).abs() < 1e-6, "{radius}");
    (x - 50.0, y - 25.0)
}

fn assert_close(actual: (f64, f64), expected: (f64, f64), context: &str) {
    assert!(
        (actual.0 - expected.0).abs() < 0.01 && (actual.1 - expected.1).abs() < 0.01,
        "{context}: {actual:?} != {expected:?}"
    );
}

#[test]
fn image_sizes_and_view_origins_match_vega() {
    for (extra, size, view) in [
        ("", (110.0, 60.0), (5.0, 5.0)),
        (r#","padding":0"#, (100.0, 50.0), (0.0, 0.0)),
        (
            r#","padding":{"left":30,"top":1}"#,
            (130.0, 51.0),
            (30.0, 1.0),
        ),
        (r#","config":{"padding":12}"#, (124.0, 74.0), (12.0, 12.0)),
        (
            r#","padding":0,"config":{"padding":12}"#,
            (100.0, 50.0),
            (0.0, 0.0),
        ),
        (r#","title":"T""#, (110.0, 77.0), (5.0, 22.0)),
        (
            r#","title":{"text":"T","subtitle":"S"}"#,
            (110.0, 91.0),
            (5.0, 36.0),
        ),
        (r#","title":["T","U"]"#, (110.0, 92.0), (5.0, 37.0)),
        (
            r#","title":{"text":"T","orient":"bottom"}"#,
            (110.0, 77.0),
            (5.0, 5.0),
        ),
        (
            r#","title":{"text":"T","orient":"left"}"#,
            (127.0, 60.0),
            (22.0, 5.0),
        ),
        (
            r#","title":{"text":"T","orient":"right"}"#,
            (127.0, 60.0),
            (5.0, 5.0),
        ),
        (
            r#","title":{"text":"T","fontSize":12,"subtitle":"S"}"#,
            (110.0, 92.0),
            (5.0, 37.0),
        ),
        (
            r#","title":{"text":"T","fontSize":12,"orient":"bottom"}"#,
            (110.0, 75.0),
            (5.0, 5.0),
        ),
        (
            r#","title":{"text":"T","subtitle":["S","S"],"orient":"left"}"#,
            (155.0, 60.0),
            (50.0, 5.0),
        ),
        (
            r#","title":{"text":"T","offset":10}"#,
            (110.0, 83.0),
            (5.0, 28.0),
        ),
    ] {
        let spec = spec(&bare(extra));
        let actual = chart_size(&spec, &measurer());
        assert_close((actual.width, actual.height), size, extra);
        let scene = build_scene(&spec, &measurer());
        assert_close((scene.width, scene.height), size, extra);
        assert_close(origin(&spec), view, extra);
    }
}

#[test]
fn a_title_longer_than_the_chart_widens_the_image() {
    let title = "A long title over a small plot";
    for (anchor, starts_at_view) in [("middle", false), ("start", true)] {
        let spec = spec(&bare(&format!(
            r#","title":{{"text":"{title}","anchor":"{anchor}"}}"#
        )));
        let size = chart_size(&spec, &measurer());
        let text_width = f64::from(measurer().width(title, 13.0));
        assert!(size.width >= text_width + 10.0, "{anchor}: {size:?}");
        assert_eq!((size.width.fract(), size.height), (0.0, 77.0), "{anchor}");
        let (left, _) = origin(&spec);
        if starts_at_view {
            assert_eq!(left, 5.0);
        } else {
            // The view stays centered under the title.
            assert!((left + 50.0 - size.width / 2.0).abs() < 1e-6, "{left}");
        }
    }
}

#[test]
fn axes_take_whole_pixels_so_the_view_starts_on_one() {
    let json = r#"{"data":{"values":[{"a":"A","v":1},{"a":"B","v":2}]},"mark":"bar",
        "width":100.4,"height":50.5,
        "encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"v","type":"quantitative"}}}"#;
    let spec = spec(json);
    let size = chart_size(&spec, &measurer());
    let model = build_model(&spec, &measurer());
    let area = &model.geometry.as_ref().unwrap().plot_area;
    let (left, top) = (area.x * size.width, area.y * size.height);
    for whole in [left, top, size.width - 100.4, size.height - 50.5] {
        assert!((whole - whole.round()).abs() < 1e-6, "{whole}");
    }
}

#[test]
fn a_given_image_size_is_filled_by_the_view_and_its_surroundings() {
    for (extra, view, padding) in [
        ("", (290.0, 190.0), 5.0),
        (r#","padding":20"#, (260.0, 160.0), 20.0),
        (r#","title":"T""#, (290.0, 173.0), 5.0),
    ] {
        let mut spec = spec(&bare(extra));
        override_output_size(&mut spec, Some(300.0), Some(200.0));
        assert_eq!(
            chart_size(&spec, &measurer()),
            ChartSize {
                width: 300.0,
                height: 200.0
            }
        );
        let (center, radius) = pie(&spec);
        assert!((radius - f64::min(view.0, view.1) / 2.0).abs() < 0.01);
        assert_close(center, (150.0, 200.0 - padding - view.1 / 2.0), extra);
    }
}

#[test]
fn an_image_too_small_for_its_surroundings_keeps_the_given_size() {
    let mut spec = spec(&bare(r#","title":"T","padding":40"#));
    override_output_size(&mut spec, Some(20.0), Some(10.0));
    let scene = build_scene(&spec, &measurer());
    assert_eq!((scene.width, scene.height), (20.0, 10.0));
}

#[test]
fn padding_past_the_image_limit_is_rejected() {
    let spec = spec(&bare(r#","padding":500"#));
    let limits = InputLimits {
        max_dimension_px: 1000.0,
        ..InputLimits::default()
    };
    let error = build_scene_checked_with_limits(&spec, &measurer(), &limits)
        .err()
        .unwrap();
    assert_eq!(error, "scene width 1100 exceeds limit 1000");
    assert_eq!(chart_size(&spec, &measurer()).width, 1100.0);
    assert_eq!(validate_spec(&spec, &limits), Err(error.clone()));
    assert_eq!(chart_size_with_limits(&spec, &limits), Err(error));
}

#[test]
fn padding_that_overflows_the_image_size_is_rejected_before_rendering() {
    let limits = InputLimits::default();
    let spec = spec(&bare(r#","padding":1e308"#));
    let error = render_chart_with_limits(&spec, &limits).unwrap_err();
    assert!(error.contains("scene width"), "{error}");
    assert_eq!(validate_spec(&spec, &limits), Err(error.clone()));
    assert_eq!(chart_size_with_limits(&spec, &limits), Err(error));
}

#[test]
fn the_image_limit_applies_to_the_framed_image() {
    let limits = InputLimits {
        max_dimension_px: 110.0,
        ..InputLimits::default()
    };
    let spec = spec(&bare(""));
    assert_eq!(validate_spec(&spec, &limits), Ok(()));
    assert_eq!(chart_size_with_limits(&spec, &limits).unwrap().width, 110.0);
    render_chart_with_limits(&spec, &limits).unwrap();
}

#[test]
fn padding_wider_than_a_thousand_pixels_is_accepted() {
    let spec = spec(&bare(r#","padding":{"left":1200}"#));
    assert_eq!(chart_size(&spec, &measurer()).width, 1300.0);
}

#[test]
fn a_title_longer_than_a_given_image_is_cut_and_leaves_the_view_its_room() {
    let text = "a title that is much longer than the image it stands on ".repeat(3);
    let mut top = spec(&bare(&format!(r#","title":"{text}""#)));
    override_output_size(&mut top, Some(300.0), Some(200.0));
    let (center, radius) = pie(&top);
    assert!((radius - 173.0 / 2.0).abs() < 0.01, "{radius}");
    assert_close(center, (150.0, 195.0 - 173.0 / 2.0), "top");

    let mut left = spec(&bare(&format!(
        r#","title":{{"text":"{text}","orient":"left"}}"#
    )));
    override_output_size(&mut left, Some(300.0), Some(200.0));
    let (center, radius) = pie(&left);
    assert!((radius - 95.0).abs() < 0.01, "{radius}");
    assert_close(center, (295.0 - 273.0 / 2.0, 100.0), "left");
}

#[test]
fn a_title_does_not_squeeze_the_view_between_axes_and_legends() {
    let bar = |title: &str| {
        spec(&format!(
            r#"{{"data":{{"values":[{{"k":"a","v":100}},{{"k":"b","v":200}}]}},"mark":"bar",
              "width":150,"height":100,"title":{title},
              "encoding":{{"x":{{"field":"k","type":"nominal"}},"y":{{"field":"v","type":"quantitative"}},
              "color":{{"field":"k","type":"nominal"}}}}}}"#
        ))
    };
    let view_width = |mut spec: ChartSpec, width: f64| {
        override_output_size(&mut spec, Some(width), Some(200.0));
        let model = build_model(&spec, &measurer());
        assert_eq!(model.meta.width, width);
        model.geometry.unwrap().plot_area.w * width
    };
    let text = "a title of a middling length for a chart";
    let title_width = f64::from(measurer().width(text, 13.0)) * 1.1;
    for anchor in ["start", "middle", "end"] {
        let titled = format!(r#"{{"text":"{text}","anchor":"{anchor}"}}"#);
        // The title fits on every one of these images by itself.
        for extra in [15.0, 30.0, 60.0, 120.0, 240.0] {
            let width = title_width + extra;
            let untitled = view_width(bar("null"), width);
            let titled = view_width(bar(&titled), width);
            assert!(untitled > 80.0, "{untitled}");
            assert!(
                titled >= untitled / 2.0 - 1.0,
                "{anchor} {width}: {titled} of {untitled}"
            );
        }
    }
}

#[test]
fn a_title_that_fits_leaves_the_view_all_its_room() {
    for anchor in ["start", "middle", "end"] {
        let mut spec = spec(&bare(&format!(
            r#","title":{{"text":"A long title over a small plot","anchor":"{anchor}"}}"#
        )));
        let title = chart_size(&spec, &measurer()).width;
        assert!(title > 150.0, "{title}");
        // Only the title is as wide as this image.
        override_output_size(&mut spec, Some(title), Some(500.0));
        let (_, radius) = pie(&spec);
        assert!(
            (radius - (title - 10.0) / 2.0).abs() < 0.01,
            "{anchor} {title}: {radius}"
        );
    }
}

#[test]
fn a_title_past_the_image_limit_does_not_block_an_output_width() {
    let limits = InputLimits {
        max_dimension_px: 400.0,
        ..InputLimits::default()
    };
    let text = "a long title ".repeat(20);
    let mut spec = spec(&bare(&format!(r#","title":"{text}""#)));
    let natural = chart_size(&spec, &measurer());
    assert!(natural.width > 800.0, "{natural:?}");
    override_output_size_with_font_and_limits(&mut spec, Some(300.0), None, DEFAULT_FONT, &limits);
    let size = chart_size_with_limits(&spec, &limits).unwrap();
    assert_eq!((size.width, size.height), (300.0, natural.height));
    assert!((pie(&spec).1 - 25.0).abs() < 0.01);
}

#[test]
fn text_marks_move_with_the_view() {
    let spec = spec(
        r#"{"data":{"values":[{"x":0,"y":0,"t":"a"},{"x":10,"y":10,"t":"b"}]},"mark":"text",
          "width":100,"height":50,"padding":{"left":30,"top":40},
          "encoding":{"x":{"field":"x","type":"quantitative"},
            "y":{"field":"y","type":"quantitative"},"text":{"field":"t"}}}"#,
    );
    let model = build_model(&spec, &measurer());
    let area = model.geometry.unwrap().plot_area;
    let (left, top) = (area.x * model.meta.width, area.y * model.meta.height);
    assert!(left > 30.0 && top >= 40.0, "{left} {top}");
    let scene = build_scene(&spec, &measurer());
    let (dx, dy, children) = frame(&scene);
    let label = |content: &str| {
        children
            .iter()
            .find_map(|item| match item {
                Prim::StyledText(text) if text.content == content => {
                    Some((text.x + dx, text.y + dy))
                }
                _ => None,
            })
            .expect("a label")
    };
    assert_close(label("a"), (left, top + 50.0), "a");
    assert_close(label("b"), (left + 100.0, top), "b");
}

#[test]
fn a_side_without_an_output_size_keeps_its_view() {
    let mut spec = spec(&bare(
        r#","title":{"text":"a title longer than the view is tall","orient":"left"}"#,
    ));
    let natural = chart_size(&spec, &measurer());
    assert!(natural.height > 150.0, "{natural:?}");
    override_output_size(&mut spec, Some(400.0), None);
    let size = chart_size(&spec, &measurer());
    assert_eq!((size.width, size.height), (400.0, natural.height));
    assert!((pie(&spec).1 - 25.0).abs() < 0.01);
}

#[test]
fn outlines_take_the_room_of_their_tips() {
    // The topmost point stands on the top edge of the view. Vega adds two stroke widths.
    for (mark, above) in [
        (r#"{"type":"point"}"#, 7.0),
        (r#"{"type":"point","shape":"triangle-up"}"#, 7.0),
        (r#"{"type":"point","shape":"square","strokeWidth":6}"#, 15.0),
        (
            r#"{"type":"point","shape":"triangle-up","strokeWidth":20}"#,
            43.0,
        ),
    ] {
        let spec = spec(&format!(
            r#"{{"data":{{"values":[{{"x":0,"y":0}},{{"x":4,"y":10}}]}},"mark":{mark},"width":100,"height":100,
              "padding":0,"encoding":{{"x":{{"field":"x","type":"quantitative"}},
              "y":{{"field":"y","type":"quantitative"}}}}}}"#
        ));
        let model = build_model(&spec, &measurer());
        let area = model.geometry.unwrap().plot_area;
        let top = area.y * model.meta.height;
        assert!((top - above).abs() < 1e-6, "{mark}: {top}");
    }
}

#[test]
fn invalid_padding_is_rejected_with_its_path() {
    for (extra, error) in [
        (r#","padding":-1"#, "padding"),
        (r#","padding":"5""#, "padding"),
        (r#","padding":{"left":-1}"#, "padding.left"),
        (r#","padding":{"start":1}"#, "padding.start"),
        (r#","config":{"padding":{"top":"1"}}"#, "config.padding.top"),
        (r#","padding":10,"config":{"padding":-1}"#, "config.padding"),
    ] {
        let message = vegalite::parse(&bare(extra), false).unwrap_err();
        assert!(message.starts_with(error), "{extra}: {message}");
    }
}

#[test]
fn a_view_is_drawn_inside_one_group() {
    let scene = build_scene(&spec(&bare(r#","title":"T""#)), &measurer());
    let (_, _, children) = frame(&scene);
    assert!(children.iter().any(|prim| matches!(
        prim,
        Prim::StyledText(text) if text.content == "T"
    )));
}
