//! The image around layered and concatenated Vega-Lite views: margins, titles, padding and
//! output sizes. The expected origins and sizes come from Vega 6 with Vega-Lite 6.5.0.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::guard::InputLimits;
use fulgur_chart::ir::ChartSpec;
use fulgur_chart::layout::{build_scene_checked, override_output_size_with_font};
use fulgur_chart::render::render_chart_with_font;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

const TEST_FONT: &[u8] = include_bytes!("../assets/fonts/NotoSansJP-Regular.otf");

/// A view without axes, whose image is its view.
fn arc(width: u32, height: u32, extra: &str) -> String {
    format!(
        r#"{{"mark":{{"type":"arc","outerRadius":10}},"width":{width},"height":{height},
          "data":{{"values":[{{"k":"a","v":1}}]}},
          "encoding":{{"theta":{{"field":"v","type":"quantitative"}},
                      "color":{{"field":"k","type":"nominal","legend":null}}}}{extra}}}"#
    )
}

fn bar(width: u32, height: u32, extra: &str) -> String {
    format!(
        r#"{{"mark":"bar","width":{width},"height":{height},
          "data":{{"values":[{{"k":"a","v":1000}},{{"k":"b","v":4000}}]}},
          "encoding":{{"x":{{"field":"k","type":"nominal"}},"y":{{"field":"v","type":"quantitative"}}}}{extra}}}"#
    )
}

fn compose(operator: &str, views: &[String], extra: &str) -> ChartSpec {
    let json = format!(r#"{{"{operator}":[{}]{extra}}}"#, views.join(","));
    vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{json}: {error}"))
}

fn scene(spec: &ChartSpec) -> Scene {
    build_scene_checked(spec, &TextMeasurer::new(TEST_FONT).unwrap()).unwrap()
}

fn size(spec: &ChartSpec) -> (f64, f64) {
    let scene = scene(spec);
    (scene.width, scene.height)
}

/// The position, anchor and size of a text on the image.
fn text(scene: &Scene, content: &str) -> Option<(f64, f64, fulgur_chart::scene::Anchor)> {
    fn find(
        items: &[Prim],
        (dx, dy): (f64, f64),
        content: &str,
    ) -> Option<(f64, f64, fulgur_chart::scene::Anchor)> {
        items.iter().find_map(|item| match item {
            Prim::StyledText(text) if text.content == content => {
                Some((dx + text.x, dy + text.y, text.anchor))
            }
            Prim::Group {
                translate_x,
                translate_y,
                children,
                ..
            } => find(children, (dx + translate_x, dy + translate_y), content),
            _ => None,
        })
    }
    find(&scene.items, (0.0, 0.0), content)
}

fn resized(spec: &ChartSpec, width: Option<f64>, height: Option<f64>) -> ChartSpec {
    let mut spec = spec.clone();
    override_output_size_with_font(&mut spec, width, height, TEST_FONT);
    spec
}

#[test]
fn concatenated_views_stand_spacing_apart() {
    let views = [arc(80, 100, ""), arc(60, 150, "")];
    assert_eq!(size(&compose("hconcat", &views, "")), (170.0, 160.0));
    assert_eq!(size(&compose("vconcat", &views, "")), (90.0, 280.0));
    let near = compose("hconcat", &views, r#","spacing":0"#);
    assert_eq!(size(&near), (150.0, 160.0));
}

#[test]
fn a_layer_is_framed_like_a_single_view() {
    let unit = vegalite::parse(&bar(80, 100, ""), true).unwrap();
    let layer = compose("layer", &[bar(80, 100, ""), bar(80, 100, "")], "");
    assert_eq!(size(&layer), size(&unit));
}

#[test]
fn padding_goes_around_the_composition() {
    let views = [arc(80, 100, ""), arc(60, 150, "")];
    for padding in [r#","padding":20"#, r#","config":{"padding":20}"#] {
        assert_eq!(size(&compose("hconcat", &views, padding)), (200.0, 190.0));
    }
    let sides = compose("hconcat", &views, r#","padding":{"left":10,"bottom":30}"#);
    assert_eq!(size(&sides), (170.0, 180.0));
    let nested = format!(r#"{{"vconcat":[{}],"padding":3}}"#, views[0]);
    let json = format!(r#"{{"hconcat":[{nested}]}}"#);
    let error = vegalite::parse(&json, true).unwrap_err();
    assert!(error.contains("padding is not supported"), "{error}");
}

#[test]
fn a_concat_title_starts_at_the_left_of_everything_drawn() {
    use fulgur_chart::scene::Anchor;
    let views = [bar(80, 100, ""), bar(60, 150, "")];
    let plain = scene(&compose("hconcat", &views, ""));
    let titled = scene(&compose("hconcat", &views, r#","title":"Title""#));
    assert_eq!(titled.height, plain.height + 17.0);
    let (x, _, anchor) = text(&titled, "Title").unwrap();
    // The labels of the first axis start inside the first pixel after the padding.
    assert!((5.0..6.0).contains(&x), "{x}");
    assert_eq!(anchor, Anchor::Start);

    let middle = r#","title":{"text":"Title","anchor":"middle","subtitle":"Sub"}"#;
    let titled = scene(&compose("hconcat", &views, middle));
    let (x, y, anchor) = text(&titled, "Title").unwrap();
    assert!((x - titled.width / 2.0).abs() <= 1.0, "{x}");
    assert_eq!(anchor, Anchor::Middle);
    assert!(text(&titled, "Sub").unwrap().1 > y);
}

#[test]
fn view_titles_are_centered_and_move_the_next_view() {
    let titled = |title: &str| {
        let title = format!(r#","title":"{title}""#);
        scene(&compose(
            "hconcat",
            &[arc(80, 100, ""), arc(60, 150, &title)],
            "",
        ))
    };
    let short = titled("T");
    // The second view starts at 5 + 80 + 20.
    assert_eq!(text(&short, "T").unwrap().0, 105.0 + 30.0);
    // Titles take room above both views, which stay aligned.
    assert_eq!((short.width, short.height), (170.0, 177.0));
    let long = titled("A title that is wider than its view");
    assert!(long.width > short.width + 20.0);
}

#[test]
fn a_layer_draws_its_own_title_or_the_first_of_its_views() {
    let views = [
        bar(80, 100, r#","title":"First""#),
        bar(80, 100, r#","title":"Second""#),
    ];
    let own = scene(&compose("layer", &views, r#","title":"Own""#));
    assert!(text(&own, "Own").is_some() && text(&own, "First").is_none());
    let untitled = [&[bar(80, 100, "")], &views[..]].concat();
    let first = scene(&compose("layer", &untitled, ""));
    assert!(text(&first, "First").is_some() && text(&first, "Second").is_none());
}

#[test]
fn unsupported_title_properties_name_the_node() {
    let views = [arc(80, 100, r#","title":{"text":"T","dx":3}"#)];
    let json = format!(r#"{{"hconcat":[{}]}}"#, views[0]);
    let error = vegalite::parse(&json, false).unwrap_err();
    assert!(
        error.contains("hconcat[0].title.dx is not supported"),
        "{error}"
    );
}

#[test]
fn output_sizes_scale_the_views() {
    let nested = format!(
        r#"{{"hconcat":[{},{}]}}"#,
        bar(80, 100, ""),
        bar(200, 50, r#","title":"T""#)
    );
    for spec in [
        compose("layer", &[bar(80, 100, ""), bar(80, 100, "")], ""),
        compose("hconcat", &[bar(80, 100, ""), bar(200, 50, "")], ""),
        compose("vconcat", &[nested, bar(60, 60, "")], r#","title":"Root""#),
    ] {
        for (width, height) in [(600.0, 700.0), (200.0, 400.0), (333.5, 260.25)] {
            let resized = resized(&spec, Some(width), Some(height));
            let measurer = TextMeasurer::new(TEST_FONT).unwrap();
            assert_eq!(size(&resized), (width, height));
            assert_eq!(
                fulgur_chart::layout::chart_size(&resized, &measurer),
                fulgur_chart::layout::ChartSize { width, height }
            );
            // The bars grow with the image: nothing but the axes, titles and gaps, under
            // 150 px together, is left beside them.
            let taken = bars_extent(&scene(&resized));
            assert!(
                taken.0 > width - 150.0 && taken.1 > height - 150.0,
                "{taken:?} of {width}x{height}"
            );
        }
    }
}

/// The size of the box around every bar; the background spans the whole image.
fn bars_extent(scene: &Scene) -> (f64, f64) {
    fn visit(items: &[Prim], (dx, dy): (f64, f64), image: f64, bounds: &mut [f64; 4]) {
        for item in items {
            match item {
                Prim::Rect { x, y, w, h, .. } if *w < image => {
                    bounds[0] = bounds[0].min(dx + x);
                    bounds[1] = bounds[1].min(dy + y);
                    bounds[2] = bounds[2].max(dx + x + w);
                    bounds[3] = bounds[3].max(dy + y + h);
                }
                Prim::Group {
                    translate_x,
                    translate_y,
                    children,
                    ..
                } => visit(
                    children,
                    (dx + translate_x, dy + translate_y),
                    image,
                    bounds,
                ),
                _ => {}
            }
        }
    }
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    visit(&scene.items, (0.0, 0.0), scene.width, &mut bounds);
    (bounds[2] - bounds[0], bounds[3] - bounds[1])
}

#[test]
fn a_side_left_out_keeps_its_views() {
    let legend = r#","encoding":{"color":{"field":"k","type":"nominal"}}"#;
    let spec = compose("layer", &[bar(80, 20, ""), bar(80, 20, "")], legend);
    let natural = scene(&spec);
    // The legend is taller than the view and must not stretch it.
    let labels = text_y(&natural, "0");
    let wide = scene(&resized(&spec, Some(500.0), None));
    assert_eq!((wide.width, wide.height), (500.0, natural.height));
    assert_eq!(text_y(&wide, "0"), labels);
}

fn text_y(scene: &Scene, label: &str) -> f64 {
    fn find(items: &[Prim], dy: f64, label: &str) -> Option<f64> {
        items.iter().find_map(|item| match item {
            Prim::Text { y, content, .. } if content == label => Some(dy + y),
            Prim::Group {
                translate_y,
                children,
                ..
            } => find(children, dy + translate_y, label),
            _ => None,
        })
    }
    find(&scene.items, 0.0, label).expect("label")
}

#[test]
fn a_long_title_is_cut_off_instead_of_squeezing_the_views() {
    let title = format!(r#","title":"{}""#, "Long title ".repeat(20));
    let spec = compose("hconcat", &[bar(80, 100, ""), bar(80, 100, "")], &title);
    let given = scene(&resized(&spec, Some(300.0), Some(200.0)));
    let plain = compose("hconcat", &[bar(80, 100, ""), bar(80, 100, "")], "");
    let untitled = scene(&resized(&plain, Some(300.0), Some(183.0)));
    assert_eq!((given.width, given.height), (300.0, 200.0));
    assert_eq!(text_y(&given, "b") - 17.0, text_y(&untitled, "b"));
}

#[test]
fn a_size_without_room_for_the_views_is_an_error() {
    let spec = compose("hconcat", &[bar(80, 100, ""), bar(80, 100, "")], "");
    let error = render_chart_with_font(&resized(&spec, Some(30.0), None), TEST_FONT).unwrap_err();
    assert!(error.contains("cannot be sized 30"), "{error}");
}

#[test]
fn a_size_below_the_limits_is_an_error() {
    for operator in ["layer", "hconcat"] {
        let spec = compose(operator, &[bar(80, 100, "")], "");
        for length in [-10.0, 0.0, 0.5, f64::NAN] {
            for spec in [
                resized(&spec, Some(length), Some(200.0)),
                resized(&spec, Some(200.0), Some(length)),
            ] {
                let limits = InputLimits::default();
                let error = fulgur_chart::guard::validate_spec(&spec, &limits);
                assert!(error.is_err(), "{operator} {length}");
                assert!(render_chart_with_font(&spec, TEST_FONT).is_err());
            }
        }
    }
}

#[test]
fn a_small_size_shows_every_view_or_is_an_error() {
    let views: Vec<String> = (0..5).map(|_| bar(80, 100, "")).collect();
    for (operator, across) in [("hconcat", true), ("vconcat", false)] {
        let spec = compose(operator, &views, "");
        let mut results = [0, 0];
        for length in (20..400).step_by(7).map(f64::from) {
            let spec = if across {
                resized(&spec, Some(length), None)
            } else {
                resized(&spec, None, Some(length))
            };
            let Ok(scene) = build_scene_checked(&spec, &TextMeasurer::new(TEST_FONT).unwrap())
            else {
                results[0] += 1;
                continue;
            };
            results[1] += 1;
            // Bars start inside the first view, so the padding covers their offset.
            let bars = bars_extent(&scene);
            let bars = if across { bars.0 } else { bars.1 };
            assert!(bars < length, "{operator} {length}: {bars}");
            assert!(
                last_text(&scene, "b", across) < length - 5.0,
                "{operator} {length}"
            );
        }
        assert!(results[0] > 3 && results[1] > 3, "{operator}: {results:?}");
    }
}

/// How far the last copy of a label reaches along the image.
fn last_text(scene: &Scene, label: &str, across: bool) -> f64 {
    fn find(items: &[Prim], at: f64, label: &str, across: bool) -> f64 {
        items.iter().fold(f64::NEG_INFINITY, |last, item| {
            last.max(match item {
                Prim::Text { x, y, content, .. } if content == label => {
                    at + if across { *x } else { *y }
                }
                Prim::Group {
                    translate_x,
                    translate_y,
                    children,
                    ..
                } => {
                    let by = if across { translate_x } else { translate_y };
                    find(children, at + by, label, across)
                }
                _ => f64::NEG_INFINITY,
            })
        })
    }
    find(&scene.items, 0.0, label, across)
}

#[test]
fn small_layers_grow_to_a_given_size() {
    let spec = compose("layer", &[bar(20, 20, ""), bar(20, 20, "")], "");
    let given = scene(&resized(&spec, None, Some(400.0)));
    assert_eq!(given.height, 400.0);
    assert!(bars_extent(&given).1 > 300.0);
}

#[test]
fn a_layer_places_its_legend_like_a_single_view() {
    for orient in ["top", "bottom", "left", "right"] {
        let color = format!(
            r#"{{"mark":"point","width":80,"height":100,
              "data":{{"values":[{{"k":"a","v":1000}},{{"k":"b","v":4000}}]}},
              "encoding":{{"x":{{"field":"v","type":"quantitative"}},"y":{{"field":"v","type":"quantitative"}},
                "color":{{"field":"k","type":"nominal","legend":{{"orient":"{orient}"}}}}}}}}"#
        );
        let unit = vegalite::parse(&color, true).unwrap();
        let layer = compose("layer", &[color], "");
        // The two round the box of a legend at different points.
        let (layer, unit) = (size(&layer), size(&unit));
        assert!(
            (layer.0 - unit.0).abs() <= 2.0 && (layer.1 - unit.1).abs() <= 2.0,
            "{orient}: {layer:?} {unit:?}"
        );
    }
}

/// A bar chart whose axis titles are longer than its 40×100 view.
fn long_titled() -> String {
    let title = "A long axis title that is much wider and taller than the view";
    format!(
        r#"{{"mark":"bar","height":100,"data":{{"values":[{{"k":"a","v":1}},{{"k":"b","v":4}}]}},
          "encoding":{{"x":{{"field":"k","type":"nominal","title":"{title}"}},
                      "y":{{"field":"v","type":"quantitative","title":"{title}"}}}}}}"#
    )
}

#[test]
fn views_have_room_for_long_axis_titles() {
    let view = long_titled();
    let unit = size(&vegalite::parse(&view, true).unwrap());
    // The titles are over 300 px long.
    assert!(unit.0 > 300.0 && unit.1 > 300.0, "{unit:?}");
    let near = |given: f64, expected: f64| (given - expected).abs() <= 3.0;
    let views = [view.clone(), view];
    let layer = size(&compose("layer", &views, ""));
    assert!(near(layer.0, unit.0) && near(layer.1, unit.1), "{layer:?}");
    // Everything but the padding again, and the gap.
    let row = size(&compose("hconcat", &views, ""));
    assert!(near(row.0, 2.0 * unit.0 + 10.0), "{row:?} {unit:?}");
    assert!(near(row.1, unit.1), "{row:?} {unit:?}");
    let column = size(&compose("vconcat", &views, ""));
    assert!(near(column.1, 2.0 * unit.1 + 10.0), "{column:?} {unit:?}");
}

#[test]
fn a_given_size_cuts_long_axis_titles_instead_of_the_views() {
    let views = [long_titled(), long_titled()];
    for operator in ["layer", "hconcat", "vconcat"] {
        let spec = compose(operator, &views, "");
        let large = scene(&resized(&spec, Some(1200.0), Some(1200.0)));
        assert_eq!(clipped_titles(&large.items), 0, "{operator}");
        let small = scene(&resized(&spec, Some(200.0), Some(200.0)));
        assert_eq!((small.width, small.height), (200.0, 200.0));
        assert!(clipped_titles(&small.items) > 0, "{operator}");
        // The axes and gaps leave the bars more than half of the image.
        let bars = bars_extent(&small);
        assert!(bars.0 > 100.0 && bars.1 > 100.0, "{operator}: {bars:?}");
    }
    // Only the side that is too short cuts its titles.
    let low = scene(&resized(&compose("layer", &views, ""), None, Some(200.0)));
    assert!(low.width > 300.0);
    assert_eq!(clipped_titles(&low.items), 1);
}

#[test]
fn a_given_size_cuts_long_titles_of_concatenated_views() {
    let title = "A long title ".repeat(20);
    for (operator, orient) in [("hconcat", "top"), ("vconcat", "top"), ("vconcat", "left")] {
        let titled = format!(r#","title":{{"text":"{title}","orient":"{orient}"}}"#);
        let views = [bar(80, 100, &titled), bar(80, 100, "")];
        let inner = format!(r#"{{"{operator}":[{}]{titled}}}"#, views.join(","));
        let nested = [inner, bar(80, 100, "")];
        for (views, cut) in [(views.to_vec(), 1), (nested.to_vec(), 2)] {
            let spec = compose(operator, &views, "");
            let natural = scene(&spec);
            assert_eq!(clipped_titles(&natural.items), 0);
            assert!(natural.width.max(natural.height) > 1000.0);
            let small = scene(&resized(&spec, Some(400.0), Some(400.0)));
            assert_eq!((small.width, small.height), (400.0, 400.0));
            assert_eq!(clipped_titles(&small.items), cut, "{operator} {orient}");
            let bars = bars_extent(&small);
            assert!(bars.0 > 150.0 && bars.1 > 150.0, "{operator}: {bars:?}");
        }
    }
}

#[test]
fn a_mark_with_the_text_of_an_axis_title_is_not_cut() {
    let label = "A long label as wide as a view";
    let view = |angle: u32, title: &str| {
        let (along, other) = if angle == 0 { ("x", "y") } else { ("y", "x") };
        format!(
            r#"{{"width":80,"height":80,"data":{{"values":[{{"a":1,"t":"{label}"}}]}},
            "mark":{{"type":"text","align":"left","angle":{angle}}},
            "encoding":{{"text":{{"field":"t","type":"nominal"}},
            "{along}":{{"field":"a","type":"quantitative","title":"{title}"}},
            "{other}":{{"field":"a","type":"quantitative","title":null}}}}}}"#
        )
    };
    for operator in ["layer", "hconcat"] {
        for angle in [0, 270] {
            let sized = |title: &str| {
                let spec = compose(operator, &[view(angle, title)], "");
                scene(&resized(&spec, Some(230.0), Some(230.0)))
            };
            // The label takes the room it needs, whatever the title says.
            let (same, other) = (sized(label), sized("A long title as wide as a view"));
            assert_eq!(clipped_titles(&same.items), 1, "{operator} {angle}");
            assert_eq!(clipped_titles(&other.items), 1, "{operator} {angle}");
        }
    }
}

/// The number of axis titles that are cut off, none of them across its line.
fn clipped_titles(items: &[Prim]) -> usize {
    items
        .iter()
        .map(|item| match item {
            Prim::Group { clip, children, .. } => {
                let mut titles = 0;
                if let Some(clip) = clip {
                    for child in children {
                        let Prim::StyledText(text) = child else {
                            continue;
                        };
                        if !text.content.starts_with("A long") {
                            continue;
                        }
                        titles += 1;
                        let (at, start, end) = if text.rotate_deg.is_some() {
                            (text.x, clip.x, clip.x + clip.w)
                        } else {
                            (text.y, clip.y, clip.y + clip.h)
                        };
                        assert!(start < at - text.size && at + text.size < end);
                    }
                }
                clipped_titles(children) + titles
            }
            _ => 0,
        })
        .sum()
}

#[test]
fn an_empty_title_takes_no_room() {
    let views = [bar(80, 100, "")];
    for operator in ["layer", "hconcat"] {
        let plain = size(&compose(operator, &views, ""));
        for title in [r#""""#, "[]", r#"{"text":"","subtitle":"Sub"}"#] {
            let titled = compose(operator, &views, &format!(r#","title":{title}"#));
            assert_eq!(size(&titled), plain, "{operator} {title}");
        }
        // Only the whole text counts, not one of its lines.
        let line = size(&compose(operator, &views, r#","title":[""]"#));
        assert_eq!(line, (plain.0, plain.1 + 17.0));
        let blank = r#","title":{"text":"T","subtitle":""}"#;
        assert_eq!(size(&compose(operator, &views, blank)), line);
    }
}

#[test]
fn the_image_limit_counts_everything_around_the_views() {
    let limits = InputLimits {
        max_dimension_px: 160.0,
        ..InputLimits::default()
    };
    let views = format!(
        r#"{{"hconcat":[{},{}]}}"#,
        arc(80, 100, ""),
        arc(60, 100, "")
    );
    let spec = vegalite::parse_with_limits(&views, true, &limits).unwrap();
    let error = fulgur_chart::guard::validate_spec(&spec, &limits).unwrap_err();
    assert!(error.contains("width 170 exceeds limit 160"), "{error}");
}

#[test]
fn the_background_fills_the_whole_image() {
    let scene = |extra: &str| scene(&compose("hconcat", &[bar(80, 100, "")], extra));
    for (extra, color) in [("", "white"), (r##","background":"#abcdef""##, "#abcdef")] {
        let scene = scene(extra);
        let color = fulgur_chart::color::parse_color(color).unwrap();
        assert!(
            matches!(&scene.items[0], Prim::Rect { x, y, w, h, fill }
                if (*x, *y, *w, *h) == (0.0, 0.0, scene.width, scene.height) && *fill == color),
            "{extra}"
        );
    }
}
