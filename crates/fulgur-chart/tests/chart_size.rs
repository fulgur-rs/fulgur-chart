//! `chart_size` が、実際に描画した SVG / PNG の寸法と一致することを固定する。

use fulgur_chart::frontend::{chartjs, vegalite};
use fulgur_chart::guard::InputLimits;
use fulgur_chart::ir::{ChartSpec, SizeMode};
use fulgur_chart::layout::{ChartSize, build_scene_checked, chart_size};
use fulgur_chart::raster_direct::render_chart_to_png;
use fulgur_chart::render::{chart_size_with_font_and_limits, render_chart_with_font};
use fulgur_chart::text::TextMeasurer;

const TEST_FONT: &[u8] = include_bytes!("../assets/fonts/NotoSansJP-Regular.otf");
const TEMPORAL_LINE: &str = include_str!("../../../examples/specs/vegalite-temporal-line.json");

fn size(spec: &ChartSpec) -> ChartSize {
    chart_size_with_font_and_limits(spec, TEST_FONT, &InputLimits::default()).unwrap()
}

fn png_dimensions(png: &[u8]) -> (u32, u32) {
    let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    (side(16), side(20))
}

#[test]
fn matches_the_scene_for_every_example() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/specs");
    let measurer = TextMeasurer::new(TEST_FONT).unwrap();
    let mut checked = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let json = std::fs::read_to_string(&path).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let spec = if value.get("type").is_some() {
            chartjs::parse(&json, false)
        } else {
            vegalite::parse(&json, false)
        }
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let scene = match build_scene_checked(&spec, &measurer) {
            Ok(scene) => scene,
            Err(e) if e == fulgur_chart::geoshape::GEO_FEATURE_DISABLED => continue,
            Err(e) => panic!("{}: {e}", path.display()),
        };
        let expected = ChartSize {
            width: scene.width,
            height: scene.height,
        };
        assert_eq!(chart_size(&spec, &measurer), expected, "{}", path.display());
        checked += 1;
    }
    assert!(checked > 50, "only {checked} examples were checked");
}

#[test]
fn plot_area_specs_report_the_outer_size_of_the_output() {
    let spec = vegalite::parse(TEMPORAL_LINE, false).unwrap();
    assert_eq!(spec.size_mode, SizeMode::PlotArea);
    let size = size(&spec);
    assert!(size.width > spec.width && size.height > spec.height);

    let svg = render_chart_with_font(&spec, TEST_FONT).unwrap();
    let root = svg.split_once('>').unwrap().0;
    let attribute = |name: &str| -> f64 {
        let (_, rest) = root.split_once(&format!(" {name}=\"")).unwrap();
        rest.split_once('"').unwrap().0.parse().unwrap()
    };
    assert!((attribute("width") - size.width).abs() <= 0.005 + 1e-9);
    assert!((attribute("height") - size.height).abs() <= 0.005 + 1e-9);

    for scale in [1.0, 1.5, 0.0] {
        let png = render_chart_to_png(&spec, scale, TEST_FONT).unwrap();
        assert_eq!(size.pixel_dimensions(scale), png_dimensions(&png));
    }
}

#[test]
fn titles_are_included_in_the_outer_size() {
    let titled = chartjs::parse(
        r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
            "options":{"plugins":{"title":{"display":true,"text":"Title"}}}}"#,
        false,
    )
    .unwrap();
    // Canvas ではタイトルが内側に入り、外寸は変わらない。
    assert_eq!(
        size(&titled),
        ChartSize {
            width: titled.width,
            height: titled.height,
        }
    );

    let mut plot_area = vegalite::parse(TEMPORAL_LINE, false).unwrap();
    let untitled_height = size(&plot_area).height;
    plot_area.chartjs_title = titled.chartjs_title;
    let scene = build_scene_checked(&plot_area, &TextMeasurer::new(TEST_FONT).unwrap()).unwrap();
    assert!(scene.height > untitled_height);
    assert_eq!(size(&plot_area).height, scene.height);
}

#[test]
fn width_and_height_overrides_report_what_is_rendered() {
    // A unit chart renders at the size set on its spec. A composition renders at the size
    // of its root node, so a spec size that its layout does not have is rejected by both
    // the render and the size APIs' input checks (layout::override_output_size resizes the
    // layout instead).
    let measurer = TextMeasurer::new(TEST_FONT).unwrap();
    let limits = InputLimits::default();
    let unit = r#"{"mark":"bar","encoding":{"x":{"field":"c","type":"nominal"},"y":{"field":"v","type":"quantitative"}}}"#;
    let single = unit.strip_prefix('{').unwrap().strip_suffix('}').unwrap();
    for view in [
        single.to_string(),
        format!(r#""layer":[{unit},{unit}]"#),
        format!(r#""hconcat":[{unit},{unit}]"#),
        format!(r#""vconcat":[{unit},{unit}]"#),
    ] {
        let json = format!(r#"{{"data":{{"values":[{{"c":"a","v":1}}]}},{view}}}"#);
        let mut spec = vegalite::parse(&json, false).unwrap_or_else(|e| panic!("{view}: {e}"));
        spec.width += 111.0;
        spec.height += 77.0;
        if view == single {
            let scene = build_scene_checked(&spec, &measurer).unwrap();
            let expected = ChartSize {
                width: scene.width,
                height: scene.height,
            };
            assert_eq!(size(&spec), expected, "{view}");
        } else {
            assert!(render_chart_with_font(&spec, TEST_FONT).is_err(), "{view}");
            assert!(
                chart_size_with_font_and_limits(&spec, TEST_FONT, &limits).is_err(),
                "{view}"
            );
        }
    }
}

#[test]
fn rejects_what_the_render_api_rejects() {
    let json = r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]}]}}"#;
    let mut spec = chartjs::parse(json, false).unwrap();
    let limits = InputLimits::default();
    assert!(chart_size_with_font_and_limits(&spec, b"not a font", &limits).is_err());
    spec.width = 0.0;
    let error = chart_size_with_font_and_limits(&spec, TEST_FONT, &limits).unwrap_err();
    assert_eq!(error, render_chart_with_font(&spec, TEST_FONT).unwrap_err());
}

#[cfg(feature = "default-font")]
#[test]
fn default_font_size_matches_the_default_render() {
    let spec = vegalite::parse(TEMPORAL_LINE, false).unwrap();
    let limits = InputLimits::default();
    let measurer = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    assert_eq!(
        fulgur_chart::render::chart_size_with_limits(&spec, &limits).unwrap(),
        chart_size(&spec, &measurer)
    );
}

#[test]
fn vega_lite_views_grow_the_canvas_and_output_options_size_the_whole_image() {
    let json = r#"{"width":200,"height":120,"mark":"point",
        "data":{"values":[{"x":1,"y":2},{"x":3,"y":4}]},
        "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.size_mode, SizeMode::VegaView);
    // The image is the 200x120 view plus its axes.
    let natural = size(&spec);
    assert!(
        natural.width > 200.0 && natural.height > 120.0,
        "{natural:?}"
    );

    // Output options are whole-image sizes; a side left out keeps the natural size,
    // measured with the font the chart renders with.
    let mut given = spec.clone();
    fulgur_chart::layout::override_output_size_with_font(&mut given, Some(500.0), None, TEST_FONT);
    assert_eq!(given.size_mode, SizeMode::Canvas);
    assert_eq!((given.width, given.height), (500.0, natural.height));
    assert_eq!(
        size(&given),
        ChartSize {
            width: 500.0,
            height: natural.height
        }
    );

    let mut resolved = spec;
    fulgur_chart::layout::resolve_view_size_with_font(&mut resolved, TEST_FONT);
    assert_eq!(
        (resolved.width, resolved.height),
        (natural.width, natural.height)
    );
}

#[test]
fn resolving_a_titled_view_keeps_its_natural_size() {
    let json = r#"{"width":200,"height":120,"mark":"point","title":"Points",
        "data":{"values":[{"x":1,"y":2},{"x":3,"y":4}]},
        "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}"#;
    let spec = vegalite::parse(json, true).unwrap();
    let natural = size(&spec);
    let natural_svg = render_chart_with_font(&spec, TEST_FONT).unwrap();

    let mut resolved = spec.clone();
    fulgur_chart::layout::resolve_view_size_with_font(&mut resolved, TEST_FONT);
    assert_eq!(size(&resolved), natural);
    assert_eq!(
        render_chart_with_font(&resolved, TEST_FONT).unwrap(),
        natural_svg
    );

    let mut given = spec;
    fulgur_chart::layout::override_output_size_with_font(&mut given, Some(400.0), None, TEST_FONT);
    assert_eq!(
        size(&given),
        ChartSize {
            width: 400.0,
            height: natural.height
        }
    );
}

#[test]
fn whole_image_overrides_apply_to_vega_lite_lines() {
    for json in [
        r#"{"mark":"line","data":{"values":[{"c":"a","v":1},{"c":"b","v":3}]},
            "encoding":{"x":{"field":"c","type":"nominal"},"y":{"field":"v","type":"quantitative"}}}"#,
        TEMPORAL_LINE,
    ] {
        let spec = vegalite::parse(json, false).unwrap();
        assert_eq!(spec.size_mode, SizeMode::PlotArea);
        let natural = size(&spec);

        let mut given = spec.clone();
        fulgur_chart::layout::override_output_size_with_font(
            &mut given,
            Some(500.0),
            Some(200.0),
            TEST_FONT,
        );
        assert_eq!(
            size(&given),
            ChartSize {
                width: 500.0,
                height: 200.0
            }
        );

        let mut one_side = spec;
        fulgur_chart::layout::override_output_size_with_font(
            &mut one_side,
            Some(500.0),
            None,
            TEST_FONT,
        );
        assert_eq!(
            size(&one_side),
            ChartSize {
                width: 500.0,
                height: natural.height
            }
        );
    }
}

#[test]
fn a_side_left_out_keeps_its_natural_size_past_the_image_limit() {
    // A 32768 px wide view resolves past the image limit; overriding the width brings it
    // back, and the height left out keeps the natural canvas height, not the view height.
    let spec = vegalite::parse(
        r#"{"mark":"point","width":32768,"height":120,
          "data":{"values":[{"x":1,"y":1}]},
          "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}"#,
        false,
    )
    .unwrap();
    let measurer = TextMeasurer::new(TEST_FONT).unwrap();
    let mut probe = spec.clone();
    probe.width = 300.0;
    let natural_height = chart_size(&probe, &measurer).height;
    assert!(natural_height > 120.0);

    let mut given = spec;
    fulgur_chart::layout::override_output_size_with_font(&mut given, Some(500.0), None, TEST_FONT);
    assert_eq!(given.size_mode, SizeMode::Canvas);
    assert_eq!((given.width, given.height), (500.0, natural_height));
}

#[test]
fn the_resolved_composition_size_is_checked_against_the_image_limit() {
    let spec = vegalite::parse(
        r#"{"hconcat":[
          {"mark":"point","width":200,"height":120,"data":{"values":[{"x":1,"y":1}]},
           "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}},
          {"mark":"point","width":200,"height":120,"data":{"values":[{"x":1,"y":1}]},
           "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}],
          "spacing":0}"#,
        false,
    )
    .unwrap();
    let limits = InputLimits {
        max_dimension_px: 400.0,
        ..InputLimits::default()
    };
    let measurer = TextMeasurer::new(TEST_FONT).unwrap();
    let error =
        fulgur_chart::guard::validate_spec_with_measurer(&spec, &limits, &measurer).unwrap_err();
    assert!(error.contains("exceeds limit"), "{error}");
}

#[test]
fn an_unresolvable_view_keeps_its_view_size_mode_under_partial_overrides() {
    let mut spec = vegalite::parse(
        r#"{"mark":"point","data":{"values":[{"x":1,"y":1}]},
          "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}"#,
        false,
    )
    .unwrap();
    // Past what validation accepts even with the relaxed limit: no natural size exists.
    spec.width = 1.0e9;
    for (width, height) in [(Some(500.0), None), (None, Some(200.0))] {
        let mut given = spec.clone();
        fulgur_chart::layout::override_output_size_with_font(&mut given, width, height, TEST_FONT);
        assert_eq!(given.size_mode, SizeMode::VegaView);
        assert_eq!((given.width, given.height), (spec.width, spec.height));
    }
}

#[test]
fn a_height_left_out_keeps_its_natural_size_past_the_image_limit() {
    let spec = vegalite::parse(
        r#"{"mark":"point","width":120,"height":32768,
          "data":{"values":[{"x":1,"y":1}]},
          "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}"#,
        false,
    )
    .unwrap();
    let measurer = TextMeasurer::new(TEST_FONT).unwrap();
    let mut probe = spec.clone();
    // Within the limit, and tall enough for tick labels as wide as the full height's.
    probe.height = 30_000.0;
    let natural_width = chart_size(&probe, &measurer).width;
    assert!(natural_width > 120.0);

    let mut given = spec;
    fulgur_chart::layout::override_output_size_with_font(&mut given, None, Some(500.0), TEST_FONT);
    assert_eq!(given.size_mode, SizeMode::Canvas);
    assert_eq!((given.width, given.height), (natural_width, 500.0));
}

#[test]
fn output_sizes_resize_the_whole_composition() {
    let point = r#"{"mark":"point","data":{"values":[{"x":1,"y":1}]},
        "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}"#;
    let line = r#"{"mark":"circle","data":{"values":[{"x":1,"y":1},{"x":2,"y":3}]},
        "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}"#;
    let measurer = TextMeasurer::new(TEST_FONT).unwrap();
    for (json, width, height) in [
        (
            format!(r#"{{"layer":[{point},{line}]}}"#),
            Some(500.0),
            Some(200.0),
        ),
        (
            format!(r#"{{"hconcat":[{point},{line}]}}"#),
            Some(900.0),
            Some(250.0),
        ),
        (
            format!(r#"{{"vconcat":[{point},{line}],"title":"T"}}"#),
            Some(400.0),
            Some(700.0),
        ),
        (
            format!(r#"{{"layer":[{point},{line}]}}"#),
            Some(500.0),
            None,
        ),
    ] {
        let spec = vegalite::parse(&json, false).unwrap();
        let natural = chart_size(&spec, &measurer);
        let mut given = spec;
        fulgur_chart::layout::override_output_size_with_font(&mut given, width, height, TEST_FONT);
        let expected = (
            width.unwrap_or(natural.width),
            height.unwrap_or(natural.height),
        );
        let scene = build_scene_checked(&given, &measurer).unwrap();
        assert!(
            (scene.width - expected.0).abs() < 1e-6 && (scene.height - expected.1).abs() < 1e-6,
            "{json}: {}x{} != {expected:?}",
            scene.width,
            scene.height
        );
    }
}

#[test]
fn output_sizes_a_composition_cannot_reach_are_rejected() {
    let point = r#"{"mark":"point","data":{"values":[{"x":1,"y":1}]},
        "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}"#;
    let mut spec = vegalite::parse(&format!(r#"{{"hconcat":[{point},{point}]}}"#), false).unwrap();
    // Two children need the 20 px default spacing plus 1 px each.
    fulgur_chart::layout::override_output_size_with_font(&mut spec, Some(10.0), None, TEST_FONT);
    let error = render_chart_with_font(&spec, TEST_FONT).unwrap_err();
    assert!(error.contains("cannot be sized 10"), "{error}");

    // A fraction of a pixel short is still a size the composition cannot reach.
    let mut spec = vegalite::parse(
        &format!(r#"{{"hconcat":[{point},{point}],"spacing":20.2}}"#),
        false,
    )
    .unwrap();
    fulgur_chart::layout::override_output_size_with_font(&mut spec, Some(22.0), None, TEST_FONT);
    let error = render_chart_with_font(&spec, TEST_FONT).unwrap_err();
    assert!(error.contains("cannot be sized 22"), "{error}");
}

#[test]
fn a_composition_past_the_image_limit_keeps_the_natural_side_left_out() {
    let spec = vegalite::parse(
        r#"{"hconcat":[{"mark":"bar","width":32768,"height":120,
          "data":{"values":[{"x":"A","y":1}]},
          "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}]}"#,
        false,
    )
    .unwrap();
    let measurer = TextMeasurer::new(TEST_FONT).unwrap();
    let mut probe = spec.clone();
    fulgur_chart::layout::override_output_size_with_font(&mut probe, Some(300.0), None, TEST_FONT);
    let natural_height = chart_size(&probe, &measurer).height;
    assert!(natural_height > 120.0, "{natural_height}");

    let mut given = spec;
    fulgur_chart::layout::override_output_size_with_font(&mut given, Some(500.0), None, TEST_FONT);
    let scene = build_scene_checked(&given, &measurer).unwrap();
    assert_eq!((scene.width, scene.height), (500.0, natural_height));
}

#[test]
fn compositions_shrink_unequal_children_to_the_minimum() {
    let point = |width: u32| {
        format!(
            r#"{{"mark":"point","width":{width},"height":100,"data":{{"values":[{{"x":1,"y":1}}]}},
            "encoding":{{"x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}}}}}}"#
        )
    };
    let mut spec = vegalite::parse(
        &format!(
            r#"{{"hconcat":[{},{}],"spacing":20}}"#,
            point(100),
            point(300)
        ),
        false,
    )
    .unwrap();
    fulgur_chart::layout::override_output_size_with_font(&mut spec, Some(22.0), None, TEST_FONT);
    let size = chart_size_with_font_and_limits(&spec, TEST_FONT, &InputLimits::default()).unwrap();
    assert_eq!(size.width, 22.0);
}

#[test]
fn an_arc_view_in_a_concat_gets_its_view() {
    let spec = vegalite::parse(
        r#"{"hconcat":[{"mark":"arc","width":300,"height":300,
          "data":{"values":[{"c":"a","v":1},{"c":"b","v":2}]},
          "encoding":{"theta":{"field":"v","type":"quantitative"},
                      "color":{"field":"c","type":"nominal"}}}]}"#,
        false,
    )
    .unwrap();
    let measurer = TextMeasurer::new(TEST_FONT).unwrap();
    let size = chart_size(&spec, &measurer);
    assert!(size.width > 300.0 && size.height > 300.0, "{size:?}");
}

#[test]
fn output_overrides_resolve_natural_sizes_under_custom_limits() {
    // A view past twice the default image limit, accepted by the caller's limits: the
    // side left out still resolves to its natural size under those limits.
    let limits = InputLimits {
        max_dimension_px: 100_000.0,
        ..InputLimits::default()
    };
    let json = r#"{"mark":"point","width":70000,"height":120,"data":{"values":[{"x":1,"y":1}]},
      "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}"#;
    let spec = vegalite::parse_with_limits(json, false, &limits).unwrap();
    let mut by_default = spec.clone();
    fulgur_chart::layout::override_output_size_with_font(
        &mut by_default,
        Some(500.0),
        None,
        TEST_FONT,
    );
    assert_eq!(
        by_default.size_mode,
        SizeMode::VegaView,
        "defaults cannot resolve it"
    );
    let mut given = spec;
    fulgur_chart::layout::override_output_size_with_font_and_limits(
        &mut given,
        Some(500.0),
        None,
        TEST_FONT,
        &limits,
    );
    assert_eq!(given.size_mode, SizeMode::Canvas);
    assert_eq!(given.width, 500.0);
    assert!(given.height > 120.0, "{}", given.height);
}
