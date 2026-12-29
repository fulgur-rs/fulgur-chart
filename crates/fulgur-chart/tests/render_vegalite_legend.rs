//! Placement and symbols of Vega-Lite legends. Expected offsets were read off the SVG
//! Vega 6 renders for the same specs.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;
use fulgur_chart::layout;
use fulgur_chart::scene::{Anchor, Prim, Scene};
use fulgur_chart::text::TextMeasurer;

mod support;

/// A text's position and content.
type Placed = (f64, f64, String);

const DATA: &str = r#"{"values":[{"x":1,"y":2,"c":"a","s":5},{"x":2,"y":5,"c":"b","s":20},{"x":3,"y":3,"c":"a","s":12},{"x":4,"y":3,"c":"c","s":37}]}"#;

fn parse(json: &str) -> ChartSpec {
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn unit(mark: &str, x: &str, extra: &str) -> String {
    format!(
        r#"{{"data":{DATA},"mark":{mark},"encoding":{{"x":{{"field":"x","type":"{x}"}},"y":{{"field":"y","type":"quantitative"}}{extra}}}}}"#
    )
}

/// The scene without the group that places the view, in the chart's own coordinates.
fn scene(spec: &ChartSpec) -> Scene {
    support::build_chart(spec, &TextMeasurer::new(DEFAULT_FONT).unwrap()).unwrap()
}

/// Where that group puts the chart on the image.
fn offset(spec: &ChartSpec) -> (f64, f64) {
    let scene = layout::build_scene(spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    scene
        .items
        .iter()
        .find_map(|item| match item {
            Prim::Group {
                translate_x,
                translate_y,
                ..
            } => Some((*translate_x, *translate_y)),
            _ => None,
        })
        .expect("the view is placed by a group")
}

/// The bold legend titles, and the labels at or right of them (axis labels are left of them).
fn texts(scene: &Scene) -> (Vec<Placed>, Vec<Placed>) {
    let mut titles = Vec::new();
    let mut labels = Vec::new();
    for item in &scene.items {
        match item {
            // Axis titles are centered.
            Prim::StyledText(text)
                if text.font_weight.as_deref() == Some("bold") && text.anchor == Anchor::Start =>
            {
                titles.push((text.x, text.y, text.content.clone()));
            }
            Prim::Text {
                x,
                y,
                size: 10.0,
                content,
                ..
            } => labels.push((*x, *y, content.clone())),
            _ => {}
        }
    }
    let left = titles.iter().map(|title| title.0).fold(f64::MAX, f64::min);
    labels.retain(|label| label.0 >= left);
    (titles, labels)
}

const COLOR: &str = r#","color":{"field":"c","type":"nominal"}"#;
const SIZE: &str = r#","size":{"field":"s","type":"quantitative"}"#;

/// The rows of a legend relative to its title.
fn offsets(mark: &str, x: &str, extra: &str) -> Vec<Placed> {
    let (titles, labels) = texts(&scene(&parse(&unit(mark, x, extra))));
    let (left, top, _) = titles[0].clone();
    labels
        .into_iter()
        .map(|(x, y, label)| (x - left, ((y - top) * 100.0).round() / 100.0, label))
        .collect()
}

fn rows(expected: &[(f64, f64, &str)]) -> Vec<Placed> {
    expected
        .iter()
        .map(|(x, y, label)| (*x, *y, (*label).to_string()))
        .collect()
}

#[test]
fn legends_stand_right_of_the_plot_at_its_top() {
    let spec = parse(&unit(r#""bar""#, "ordinal", COLOR));
    let scene = scene(&spec);
    let (titles, labels) = texts(&scene);
    let model = fulgur_chart::model::build_model(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    let area = model.geometry.expect("geometry").plot_area;
    let plot_right = (area.x + area.w) * scene.width - offset(&spec).0;
    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0].2, "c");
    // Vega rounds the edge of the plot up.
    assert!((titles[0].0 - (plot_right - 1e-6).ceil() - 18.0).abs() < 1e-6);
    // The title's baseline is 9 px below the plot top (at the 8 px outer padding).
    assert_eq!(titles[0].1, 17.0);
    assert_eq!(
        labels
            .iter()
            .map(|label| label.2.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
}

#[test]
fn rows_follow_the_symbol_outlines() {
    let filled = rows(&[(16.0, 16.0, "a"), (16.0, 29.0, "b"), (16.0, 42.0, "c")]);
    let outlined = rows(&[(16.0, 16.0, "a"), (16.0, 34.0, "b"), (16.0, 52.0, "c")]);
    assert_eq!(offsets(r#""bar""#, "ordinal", COLOR), filled);
    assert_eq!(offsets(r#""circle""#, "quantitative", COLOR), filled);
    assert_eq!(offsets(r#""tick""#, "quantitative", COLOR), filled);
    assert_eq!(offsets(r#""rule""#, "quantitative", COLOR), filled);
    assert_eq!(offsets(r#""point""#, "quantitative", COLOR), outlined);
}

#[test]
fn size_legends_show_round_values_at_their_plotted_size() {
    let labels = offsets(r#""point""#, "quantitative", SIZE);
    assert_eq!(
        labels
            .iter()
            .map(|label| label.2.as_str())
            .collect::<Vec<_>>(),
        ["0", "10", "20", "30"]
    );
    // The rows of `offsets` start below the title: 16, 32, 54 and 79.5 px.
    let first = labels[0].1;
    assert_eq!(
        labels
            .iter()
            .map(|label| label.1 - first)
            .collect::<Vec<_>>(),
        [0.0, 16.0, 38.0, 63.5]
    );

    // A color legend comes first; the size legend then keeps its symbols gray.
    let spec = parse(&unit(
        r#""point""#,
        "quantitative",
        &format!("{COLOR}{SIZE}"),
    ));
    let legends = &spec.legend_options.vega_legends;
    assert_eq!(
        legends
            .iter()
            .map(|legend| legend.title.as_deref())
            .collect::<Vec<_>>(),
        [Some("c"), Some("s")]
    );
    let stroke = legends[1].entries[0].symbol.stroke.expect("outline");
    assert_eq!((stroke.r, stroke.g, stroke.b), (0x88, 0x88, 0x88));
}

#[test]
fn long_legends_are_cut_after_thirty_entries() {
    let values: Vec<String> = (0..35)
        .map(|index| format!(r#"{{"x":{index},"y":{index},"c":"cat{index:02}"}}"#))
        .collect();
    let spec = parse(&format!(
        r#"{{"data":{{"values":[{}]}},"mark":"circle","encoding":{{"x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}}{COLOR}}}}}"#,
        values.join(",")
    ));
    let entries = &spec.legend_options.vega_legends[0].entries;
    assert_eq!(entries.len(), 30);
    assert_eq!(entries[28].label, "cat28");
    assert_eq!(entries[29].label, "\u{2026}6 entries");
}

#[test]
fn every_side_leaves_the_plot_its_view_size() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for orient in ["top", "bottom", "left", "right"] {
        let color = format!(
            r#","color":{{"field":"c","type":"nominal","legend":{{"orient":"{orient}"}}}}"#
        );
        for json in [
            unit(r#""circle""#, "quantitative", &color),
            unit(r#"{"type":"bar"}"#, "ordinal", &color).replacen(
                '{',
                r#"{"width":300,"height":300,"#,
                1,
            ),
        ] {
            let spec = parse(&json);
            let model = fulgur_chart::model::build_model(&spec, &measurer);
            let size = layout::chart_size(&spec, &measurer);
            let scene = scene(&spec);
            assert_eq!((scene.width, scene.height), (size.width, size.height));
            assert_eq!(
                (model.meta.width, model.meta.height),
                (size.width, size.height)
            );
            assert_eq!(model.counts.legend_items, 3);
            let area = model.geometry.expect("geometry").plot_area;
            assert!((area.w * size.width - 300.0).abs() < 1e-6, "{orient}");
            assert!((area.h * size.height - 300.0).abs() < 1e-6, "{orient}");
        }
    }
}

#[test]
fn an_output_size_shrinks_the_plot_beside_the_legend() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let mut spec =
        parse(&unit(r#""bar""#, "ordinal", COLOR).replacen('{', r#"{"title":"Chart","#, 1));
    let natural = layout::chart_size(&spec, &measurer);
    layout::override_output_size(&mut spec, Some(400.0), None);
    let size = layout::chart_size(&spec, &measurer);
    assert_eq!((size.width, size.height), (400.0, natural.height));
    let model = fulgur_chart::model::build_model(&spec, &measurer);
    let area = model.geometry.expect("geometry").plot_area;
    // The legend keeps its place: 18 px and its width, then the outer padding.
    let right = (area.x + area.w) * 400.0;
    assert!((300.0..=400.0 - 18.0 - 16.0).contains(&right), "{right}");
}

#[test]
fn chart_titles_are_centered_over_the_plot() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let spec = parse(&unit(r#""bar""#, "ordinal", COLOR).replacen('{', r#"{"title":"Chart","#, 1));
    let model = fulgur_chart::model::build_model(&spec, &measurer);
    let area = model.geometry.expect("geometry").plot_area;
    let center = (area.x + area.w / 2.0) * model.meta.width;
    fn title_x(items: &[Prim], dx: f64) -> Option<f64> {
        items.iter().find_map(|item| match item {
            Prim::StyledText(text) if text.content == "Chart" => Some(text.x + dx),
            Prim::Group {
                translate_x,
                children,
                ..
            } => title_x(children, dx + translate_x),
            _ => None,
        })
    }
    let x = title_x(&layout::build_scene(&spec, &measurer).items, 0.0).expect("title");
    assert!((x - center).abs() < 1e-6, "{x} vs {center}");
}

#[test]
fn a_legend_taller_than_the_canvas_leaves_the_chart_its_height() {
    let values: Vec<String> = (0..12)
        .map(|index| format!(r#"{{"x":"A","y":1,"c":"c{index}"}}"#))
        .collect();
    let mut spec = vegalite::parse(
        &format!(
            r#"{{"mark":"bar","data":{{"values":[{}]}},"encoding":{{
                "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}},
                "color":{{"field":"c","type":"nominal"}}}}}}"#,
            values.join(",")
        ),
        true,
    )
    .unwrap();
    layout::override_output_size(&mut spec, Some(200.0), Some(120.0));
    let scene = scene(&spec);
    let bars: f64 = scene
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::Rect { h, w, .. } if *w < 199.0 && *h < 119.0 && *w > 11.0 => Some(*h),
            _ => None,
        })
        .sum();
    assert!(bars > 50.0, "stack height {bars}");
}

#[test]
fn the_model_of_a_titled_chart_counts_the_title_band() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let mut json = unit(
        "\"bar\"",
        "nominal",
        r#","color":{"field":"c","type":"nominal"}"#,
    );
    let plain = parse(&json);
    json.insert_str(1, r#""title":"Chart","#);
    let titled = parse(&json);
    let natural_height = |spec: &ChartSpec| layout::chart_size(spec, &measurer).height;
    let band = natural_height(&titled) - natural_height(&plain);
    assert!(band > 0.0);
    for resized in [false, true] {
        let (mut plain, mut titled) = (plain.clone(), titled.clone());
        if resized {
            layout::override_output_size(&mut plain, Some(300.0), Some(300.0 - band));
            layout::override_output_size(&mut titled, Some(300.0), Some(300.0));
        }
        let size = layout::chart_size(&titled, &measurer);
        let plot = |spec: &ChartSpec| {
            let model = fulgur_chart::model::build_model(spec, &measurer);
            let area = model.geometry.unwrap().plot_area;
            let (width, height) = (model.meta.width, model.meta.height);
            (
                (width, height),
                [
                    area.x * width,
                    area.y * height,
                    area.w * width,
                    area.h * height,
                ],
            )
        };
        let ((width, height), [x, y, w, h]) = plot(&titled);
        assert_eq!((width, height), (size.width, size.height));
        let (_, [plain_x, plain_y, plain_w, plain_h]) = plot(&plain);
        for (actual, expected) in [
            (x, plain_x),
            (y, plain_y + band),
            (w, plain_w),
            (h, plain_h),
        ] {
            assert!((actual - expected).abs() < 1e-6, "{actual} vs {expected}");
        }
    }
}

#[test]
fn a_tall_legend_does_not_stretch_the_view_of_a_resized_chart() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let rows: Vec<String> = (0..60)
        .map(|index| {
            format!(
                r#"{{"x":"{}","y":{index},"c":"c{:02}"}}"#,
                index % 3,
                index / 3
            )
        })
        .collect();
    for mark in ["bar", "line", "point"] {
        for title in ["", r#""title":"Chart","#] {
            let spec = parse(&format!(
                r#"{{{title}"height":100,"width":200,"data":{{"values":[{}]}},"mark":"{mark}","encoding":{{
                    "x":{{"field":"x","type":"ordinal"}},"y":{{"field":"y","type":"quantitative"}},
                    "color":{{"field":"c","type":"nominal"}}}}}}"#,
                rows.join(",")
            ));
            let natural = layout::chart_size(&spec, &measurer);
            assert!(natural.height > 200.0, "{mark}: {}", natural.height);
            let mut resized = spec.clone();
            layout::override_output_size(&mut resized, Some(500.0), None);
            let size = layout::chart_size(&resized, &measurer);
            assert_eq!((size.width, size.height), (500.0, natural.height));
            let model = fulgur_chart::model::build_model(&resized, &measurer);
            let area = model.geometry.expect("geometry").plot_area;
            let height = area.h * size.height;
            assert!((height - 100.0).abs() < 1e-6, "{mark} {title}: {height}");
        }
    }
}

#[test]
fn titles_align_to_the_view_beside_a_legend() {
    let json = unit(r#""bar""#, "ordinal", COLOR).replacen('{', r#"{"title":"Chart","#, 1);
    let mut spec = parse(&json);
    let mut subtitle = spec.chartjs_title.clone().expect("title");
    subtitle.align = fulgur_chart::ir::ChartJsTitleAlign::Start;
    subtitle.text = vec!["Below".to_string()];
    spec.chartjs_subtitle = Some(subtitle);
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let area = fulgur_chart::model::build_model(&spec, &measurer)
        .geometry
        .expect("geometry")
        .plot_area;
    let left = offset(&spec).0;
    let scene = scene(&spec);
    let x = |content: &str| {
        let title = scene.items.iter().find_map(|item| match item {
            Prim::StyledText(text) if text.content == content => Some(text.x),
            _ => None,
        });
        title.expect("title") + left
    };
    // The title is centered over the view and the other starts at its left edge.
    assert!((x("Chart") - (area.x + area.w / 2.0) * scene.width).abs() < 1e-6);
    assert!((x("Below") - area.x * scene.width).abs() < 1e-6);
}

#[test]
fn trail_legends_use_the_size_of_each_record() {
    let widths = |x: &str, values: [&str; 2]| {
        let spec = parse(&format!(
            r#"{{"data":{{"values":[{{"x":"{0}","y":1,"s":10}},{{"x":"{0}","y":2,"s":20}},{{"x":"{1}","y":3,"s":10}}]}},
                "mark":"trail","encoding":{{"x":{{"field":"x","type":"{x}"}},"y":{{"field":"y","type":"quantitative"}},
                "size":{{"field":"s","type":"quantitative"}}}}}}"#,
            values[0], values[1]
        ));
        let plotted = spec.series[0].trail_widths.clone().expect("widths");
        let legend = &spec.legend_options.vega_legends[0];
        let entry = |label: &str| {
            let entry = legend.entries.iter().find(|entry| entry.label == label);
            entry.expect(label).symbol.stroke_width
        };
        assert_eq!(*plotted, [entry("10"), entry("20"), entry("10")]);
    };
    widths("ordinal", ["a", "b"]);
    widths("temporal", ["2026-01-01T00:00:00Z", "2026-01-02T00:00:00Z"]);
}

#[test]
fn symbols_beyond_the_marker_limit_are_rejected() {
    let spec = parse(&unit(r#""point""#, "quantitative", SIZE));
    let limits = fulgur_chart::guard::InputLimits::default();
    assert!(fulgur_chart::guard::validate_spec(&spec, &limits).is_ok());
    for radius in [f64::INFINITY, f64::NAN, -1.0, 1e9] {
        let mut spec = spec.clone();
        spec.legend_options.vega_legends[0].entries[0].symbol.radius = radius;
        let error = fulgur_chart::guard::validate_spec(&spec, &limits).unwrap_err();
        assert!(error.contains("legend symbol radius"), "{error}");
    }
}

#[test]
fn legends_built_in_code_are_checked_like_parsed_ones() {
    let spec = parse(&unit(r#""point""#, "quantitative", COLOR));
    let limits = fulgur_chart::guard::InputLimits::default();
    let error = |change: &dyn Fn(&mut fulgur_chart::ir::VegaLegend)| {
        let mut spec = spec.clone();
        change(&mut spec.legend_options.vega_legends[0]);
        fulgur_chart::guard::validate_spec(&spec, &limits).unwrap_err()
    };
    for size in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(error(&|legend| legend.style.title_font_size = Some(size)).contains("font size"));
        assert!(error(&|legend| legend.style.label_font_size = Some(size)).contains("font size"));
    }
    for length in [-1.0, f64::NAN, f64::INFINITY] {
        assert!(error(&|legend| legend.style.offset = Some(length)).contains("lengths"));
        assert!(error(&|legend| legend.style.row_padding = Some(length)).contains("lengths"));
    }
    for dash in [vec![f64::NAN], vec![-1.0], vec![1.0; 10_000]] {
        let error = error(&|legend| legend.entries[0].symbol.dash = dash.clone());
        assert!(error.contains("strokeDash"), "{error}");
    }
    let error_text = error(&|legend| {
        let symbol = &mut legend.entries[0].symbol;
        (symbol.dash, symbol.fill) = (vec![4.0, 2.0], symbol.stroke);
    });
    assert!(error_text.contains("dashed"), "{error_text}");
    let many = limits.max_categorical_primitives + 1;
    let error = error(&|legend| legend.entries = vec![legend.entries[0].clone(); many]);
    assert!(error.contains("legend entry count"), "{error}");
}

#[test]
fn a_legend_below_the_chart_ignores_a_tall_one_beside_it() {
    let below = r#","color":{"field":"c","type":"nominal","legend":{"orient":"bottom"}}"#;
    let title = |both: bool, resized: bool| {
        let mut spec = parse(&unit(
            r#""point""#,
            "quantitative",
            &format!("{below}{SIZE}"),
        ));
        assert_eq!(spec.legend_options.vega_legends.len(), 2);
        if !both {
            // The points keep their sizes, so they stick out as far.
            let legends = &mut spec.legend_options.vega_legends;
            legends.retain(|legend| legend.title.as_deref() == Some("c"));
        }
        if resized {
            layout::override_output_size(&mut spec, Some(400.0), Some(120.0));
        }
        let (titles, _) = texts(&scene(&spec));
        titles.into_iter().find(|title| title.2 == "c").unwrap().1
    };
    for resized in [false, true] {
        let alone = title(false, resized);
        let beside = title(true, resized);
        assert!((beside - alone).abs() < 0.01, "{resized}: {beside} {alone}");
        assert!(!resized || alone < 120.0, "{alone}");
    }
}

#[test]
fn legends_do_not_change_the_ticks_of_the_view() {
    let axis_labels = |width: f64, legend: &str, canvas: Option<f64>| {
        let mut spec = parse(&format!(
            r#"{{"data":{DATA},"mark":"point","width":{width},"height":100,"encoding":{{
                "x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}},
                "color":{{"field":"c","type":"nominal","legend":{legend}}}}}}}"#
        ));
        layout::override_output_size(&mut spec, canvas, None);
        let labels: Vec<_> = scene(&spec)
            .items
            .into_iter()
            .filter_map(|item| match item {
                Prim::Text {
                    size: 10.0,
                    content,
                    ..
                } if content.parse::<f64>().is_ok() => Some(content),
                _ => None,
            })
            .collect();
        assert!(!labels.is_empty());
        labels
    };
    let wide = r#"{"title":"A title much wider than any of the labels"}"#;
    for width in [80.0, 120.0, 200.0] {
        assert_eq!(
            axis_labels(width, wide, None),
            axis_labels(width, "null", None),
            "{width}"
        );
    }
    // On a fixed canvas the ticks suit the plot area left beside the legend.
    assert_ne!(
        axis_labels(200.0, wide, Some(330.0)),
        axis_labels(200.0, "null", Some(330.0))
    );
    assert_eq!(
        axis_labels(200.0, wide, Some(330.0)),
        axis_labels(200.0, "null", Some(134.0))
    );
}

#[test]
fn legends_follow_the_plot_whatever_its_tick_labels() {
    // The labels of the y axis are wider on the heights that take steps of 0.5.
    for (orient, height, canvas) in [
        ("right", 100, None),
        ("bottom", 100, None),
        ("bottom", 180, None),
        ("bottom", 400, None),
        ("right", 180, Some(330.0)),
        ("bottom", 180, Some(330.0)),
        ("bottom", 400, Some(330.0)),
    ] {
        let mut spec = parse(&format!(
            r#"{{"data":{DATA},"mark":"point","width":200,"height":{height},"encoding":{{
                "x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}},
                "color":{{"field":"c","type":"nominal","legend":{{"orient":"{orient}"}}}}}}}}"#
        ));
        layout::override_output_size(&mut spec, canvas, None);
        let scene = scene(&spec);
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let model = fulgur_chart::model::build_model(&spec, &measurer);
        let area = model.geometry.expect("geometry").plot_area;
        let left = offset(&spec).0;
        let expected = if orient == "right" {
            ((area.x + area.w) * scene.width - left - 1e-6).ceil() + 18.0
        } else {
            area.x * scene.width - left
        };
        let title = texts(&scene).0[0].0;
        assert!(
            (title - expected).abs() < 0.01,
            "{orient} {height} {canvas:?}: {title} {expected}"
        );
    }
}

/// The color legend of five values with these properties, as in [`offsets`].
fn arranged(mark: &str, legend: &str) -> Vec<Placed> {
    let values = ["a", "b", "c", "d", "e"];
    let rows: Vec<String> = values
        .iter()
        .enumerate()
        .map(|(index, value)| format!(r#"{{"x":{index},"y":{index},"c":"{value}"}}"#))
        .collect();
    let spec = parse(&format!(
        r#"{{"data":{{"values":[{}]}},"mark":"{mark}","width":260,"height":180,"encoding":{{
            "x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}},
            "color":{{"field":"c","type":"nominal","legend":{legend}}}}}}}"#,
        rows.join(",")
    ));
    let mut scene = scene(&spec);
    // Leave the texts of the axes out: their titles and numbers.
    scene.items.retain(|item| match item {
        Prim::StyledText(text) => text.content == "c",
        Prim::Text { content, .. } => content.parse::<f64>().is_err(),
        _ => false,
    });
    let (titles, labels) = texts(&scene);
    let (left, top, _) = titles[0].clone();
    labels
        .into_iter()
        .map(|(x, y, label)| (x - left, ((y - top) * 100.0).round() / 100.0, label))
        .collect()
}

#[test]
fn columns_and_direction_arrange_the_entries() {
    // The place of each entry as its column and its distance below the title.
    let places = |legend: &str| -> Vec<(usize, f64, String)> {
        let entries = arranged("point", legend);
        let mut columns: Vec<f64> = entries.iter().map(|entry| entry.0).collect();
        columns.sort_by(f64::total_cmp);
        columns.dedup();
        assert_eq!(columns[0], 16.0, "{legend}");
        entries
            .into_iter()
            .map(|(x, y, label)| {
                let column = columns.iter().position(|column| *column == x).unwrap();
                (column, y, label)
            })
            .collect()
    };
    let expect = |legend: &str, expected: &[(usize, f64, &str)]| {
        let expected: Vec<_> = expected
            .iter()
            .map(|(column, y, label)| (*column, *y, (*label).to_string()))
            .collect();
        assert_eq!(places(legend), expected, "{legend}");
    };
    // A vertical legend fills its columns downwards, a horizontal one its rows.
    let down = [
        (0, 16.0, "a"),
        (1, 16.0, "d"),
        (0, 34.0, "b"),
        (1, 34.0, "e"),
        (0, 52.0, "c"),
    ];
    let across = [
        (0, 16.0, "a"),
        (1, 16.0, "b"),
        (0, 34.0, "c"),
        (1, 34.0, "d"),
        (0, 52.0, "e"),
    ];
    let row = [
        (0, 16.0, "a"),
        (1, 16.0, "b"),
        (2, 16.0, "c"),
        (3, 16.0, "d"),
        (4, 16.0, "e"),
    ];
    expect(r#"{"columns":2}"#, &down);
    expect(
        r#"{"columns":2,"orient":"bottom","direction":"vertical"}"#,
        &down,
    );
    expect(r#"{"columns":2,"orient":"bottom"}"#, &across);
    expect(r#"{"columns":2,"direction":"horizontal"}"#, &across);
    expect(r#"{"columns":0}"#, &row);
    expect(r#"{"direction":"horizontal"}"#, &row);
}

#[test]
fn legend_lengths_move_the_entries() {
    let first = |legend: &str| {
        let entries = arranged("point", legend);
        (entries[0].0, entries[0].1, entries[1].1 - entries[0].1)
    };
    assert_eq!(first("{}"), (16.0, 16.0, 18.0));
    assert_eq!(first(r#"{"padding":12}"#), (16.0, 16.0, 18.0));
    assert_eq!(first(r#"{"titlePadding":10}"#), (16.0, 21.0, 18.0));
    assert_eq!(first(r#"{"rowPadding":6}"#), (16.0, 16.0, 22.0));
    assert_eq!(first(r#"{"labelOffset":12}"#), (24.0, 16.0, 18.0));
    assert_eq!(
        first(r#"{"symbolType":"diamond","symbolSize":300,"symbolStrokeWidth":3}"#),
        (25.0, 20.5, 33.0)
    );
    let labels = |legend: &str| -> Vec<String> {
        let entries = arranged("point", legend);
        entries.into_iter().map(|entry| entry.2).collect()
    };
    assert_eq!(
        labels(r#"{"symbolLimit":3}"#),
        ["a", "b", "\u{2026}3 entries"]
    );
    assert_eq!(labels(r#"{"symbolLimit":0}"#).len(), 5);
    assert_eq!(labels(r#"{"labelLimit":1}"#)[0], "\u{2026}");
}

/// The plot area of a 260 px wide view, the image's size and the place of the legend title.
fn cornered(legend: &str, height: f64) -> ([f64; 4], (f64, f64), Option<Placed>) {
    let spec = parse(&format!(
        r#"{{"data":{DATA},"mark":"point","width":260,"height":{height},"encoding":{{
            "x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}},
            "color":{{"field":"c","type":"nominal","legend":{legend}}}}}}}"#
    ));
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let image = layout::build_scene(&spec, &measurer);
    let title = texts(&scene(&spec)).0.pop().map(|(x, y, title)| {
        let (dx, dy) = offset(&spec);
        (x + dx, y + dy, title)
    });
    let area = fulgur_chart::model::build_model(&spec, &measurer);
    let area = area.geometry.expect("geometry").plot_area;
    let edges = [
        area.x * image.width,
        area.y * image.height,
        (area.x + area.w) * image.width,
        (area.y + area.h) * image.height,
    ];
    (edges, (image.width, image.height), title)
}

#[test]
fn corner_legends_stand_inside_the_plot() {
    let close = |a: f64, b: f64| assert!((a - b).abs() < 1.0, "{a} {b}");
    let (_, plain, _) = cornered("null", 180.0);
    for (orient, right, bottom) in [
        ("top-left", false, false),
        ("top-right", true, false),
        ("bottom-left", false, true),
        ("bottom-right", true, true),
    ] {
        for (options, offset, padding) in
            [("", 18.0, 0.0), (r#","offset":5,"padding":6"#, 5.0, 6.0)]
        {
            let legend = format!(r#"{{"orient":"{orient}"{options}}}"#);
            let (plot, size, title) = cornered(&legend, 180.0);
            let (x, y, _) = title.expect("title");
            assert_eq!(size, plain, "{legend}");
            if right {
                assert!(
                    x > plot[2] - 60.0 && x < plot[2] - offset - padding,
                    "{legend}"
                );
            } else {
                close(x, plot[0] + offset + padding);
            }
            // Three rows take 50 px under a title of 16 px.
            let top = if bottom {
                plot[3] - offset - 66.0 - 2.0 * padding
            } else {
                plot[1] + offset
            };
            close(y, top + padding + 9.0);
        }
    }
}

#[test]
fn corner_legends_taller_than_the_plot_grow_the_image() {
    for orient in ["top-left", "bottom-right"] {
        let legend = format!(r#"{{"orient":"{orient}"}}"#);
        let (_, (width, height), title) = cornered(&legend, 40.0);
        let (_, (plain_width, plain_height), _) = cornered("null", 40.0);
        assert_eq!(width, plain_width);
        assert!(height > plain_height, "{orient}: {height} {plain_height}");
        // The title's baseline, below the outer padding.
        assert!(
            title.as_ref().is_some_and(|title| title.1 >= 14.0),
            "{orient}: {title:?}"
        );
    }
}

#[test]
fn color_bars_take_their_direction_and_lengths() {
    let bar = |legend: &str| {
        let spec = parse(&format!(
            r#"{{"data":{DATA},"mark":"point","width":260,"height":180,"encoding":{{
                "x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}},
                "color":{{"field":"s","type":"quantitative","legend":{legend}}}}}}}"#
        ));
        let bar = scene(&spec).items.into_iter().find_map(|item| match item {
            Prim::GradientRect(bar) => Some((bar.w, bar.h, bar.vertical)),
            _ => None,
        });
        bar.expect("a color bar")
    };
    assert_eq!(bar("{}"), (16.0, 180.0, true));
    assert_eq!(bar(r#"{"direction":"horizontal"}"#), (100.0, 16.0, false));
    assert_eq!(bar(r#"{"orient":"top-left"}"#), (100.0, 16.0, false));
    assert_eq!(bar(r#"{"orient":"top"}"#), (200.0, 16.0, false));
    assert_eq!(
        bar(r#"{"orient":"top","direction":"vertical"}"#),
        (16.0, 180.0, true)
    );
    assert_eq!(
        bar(r#"{"gradientLength":140,"gradientThickness":8}"#),
        (8.0, 140.0, true)
    );
}

#[test]
fn large_legend_fonts_are_drawn_at_their_size() {
    for size in [512.0, 600.0] {
        let mut spec = parse(&unit(r#""point""#, "quantitative", COLOR));
        let legend = &mut spec.legend_options.vega_legends[0];
        legend.style.title_font_size = Some(size);
        legend.style.label_font_size = Some(size);
        let scene = scene(&spec);
        let drawn = |item: &&Prim| match item {
            Prim::StyledText(text) => text.size == size,
            Prim::Text { size: drawn, .. } => *drawn == size,
            _ => false,
        };
        // The title and three labels.
        assert_eq!(scene.items.iter().filter(drawn).count(), 4, "{size}");
    }
}

#[test]
fn the_size_limit_counts_the_legends_beside_a_line() {
    let spec = |legend: &str| {
        parse(&format!(
            r#"{{"data":{{"values":[{{"x":"2024-01-01","y":2,"c":"a"}},{{"x":"2024-01-09","y":5,"c":"a"}}]}},
                "mark":"line","width":200,"height":50,"encoding":{{"x":{{"field":"x","type":"temporal"}},
                "y":{{"field":"y","type":"quantitative"}},
                "color":{{"field":"c","type":"nominal","legend":{legend}}}}}}}"#
        ))
    };
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let plain = layout::chart_size(&spec("null"), &measurer).width;
    let limits = fulgur_chart::guard::InputLimits {
        max_dimension_px: plain + 60.0,
        ..Default::default()
    };
    let render = |legend: &str| {
        fulgur_chart::render::render_chart_with_limits(&spec(legend), &limits).map(|_| ())
    };
    assert!(render("null").is_ok());
    let error = render(r#"{"title":"A title much wider than the labels"}"#)
        .unwrap_err()
        .to_string();
    assert!(error.contains("scene width"), "{error}");
}

/// The image size, and the baselines (or left ends) of the text `content` in it.
fn placed_text(spec: &ChartSpec, content: &str) -> ((f64, f64), (f64, f64)) {
    fn find(items: &[Prim], content: &str, (dx, dy): (f64, f64)) -> Option<(f64, f64)> {
        items.iter().find_map(|item| match item {
            Prim::Group {
                translate_x,
                translate_y,
                children,
                ..
            } => find(children, content, (dx + translate_x, dy + translate_y)),
            Prim::StyledText(text) if text.content == content => Some((dx + text.x, dy + text.y)),
            Prim::Text {
                x, y, content: c, ..
            } if c == content => Some((dx + x, dy + y)),
            _ => None,
        })
    }
    let scene = layout::build_scene(spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    let place =
        find(&scene.items, content, (0.0, 0.0)).unwrap_or_else(|| panic!("{content} is not drawn"));
    ((scene.width, scene.height), place)
}

/// A view of `width` by `height` with eight categories in the legend.
fn many_entries(size: &str, legend: &str) -> String {
    let values: Vec<_> = (0..8)
        .map(|i| format!(r#"{{"c":"category {i}","a":{i},"b":{i}}}"#))
        .collect();
    let encoding = format!(
        r#"{{"x":{{"field":"a","type":"quantitative","title":"across"}},"y":{{"field":"b","type":"quantitative"}},
            "color":{{"field":"c","type":"nominal","legend":{legend}}}}}"#
    );
    let data = format!(r#""data":{{"values":[{}]}}"#, values.join(","));
    format!(r#"{{{data},{size},"mark":"point","encoding":{encoding}}}"#)
}

#[test]
fn corner_legends_do_not_move_a_fitted_view() {
    let title = |autosize: &str, legend: &str| {
        let size = format!(r#""width":200,"height":120,"autosize":"{autosize}""#);
        placed_text(&parse(&many_entries(&size, legend)), "across")
    };
    for autosize in ["fit", "fit-x", "fit-y"] {
        let plain = title(autosize, "null");
        for legend in [
            r#"{"orient":"bottom-left"}"#,
            r#"{"orient":"bottom-right"}"#,
            r#"{"orient":"top-left"}"#,
            r#"{"orient":"top-right","direction":"horizontal"}"#,
        ] {
            assert_eq!(title(autosize, legend), plain, "{autosize} {legend}");
        }
    }
    // Without a fit the image grows, and the plot moves down in it.
    let (plain, padded) = (
        title("pad", "null"),
        title("pad", r#"{"orient":"bottom-left"}"#),
    );
    assert!(padded.0.1 > plain.0.1 && padded.1.1 > plain.1.1);
}

#[test]
fn an_image_of_a_given_size_shows_corner_legends_only_if_the_plot_stays_inside() {
    let json = many_entries(
        r#""width":200,"height":60"#,
        r#"{"orient":"bottom-left","title":"Kind"}"#,
    );
    let mut spec = parse(&json);
    spec.size_mode = fulgur_chart::ir::SizeMode::Canvas;
    (spec.width, spec.height) = (300.0, 100.0);
    let (size, title) = placed_text(&spec, "across");
    assert_eq!(size, (300.0, 100.0));
    assert!((0.0..100.0).contains(&title.1), "{title:?}");
}

#[test]
fn a_limit_of_zero_does_not_cut_texts() {
    let long = "a rather long title that is wider than Vega's default limit of 180 pixels";
    let spec = |limits: &str| {
        let legend = format!(r#"{{"title":"{long}"{limits}}}"#);
        texts(&scene(&parse(&many_entries(
            r#""width":200,"height":200"#,
            &legend,
        ))))
    };
    let (titles, labels) = spec(r#","titleLimit":0,"labelLimit":0"#);
    assert_eq!(titles[0].2, long);
    assert!(labels.iter().any(|label| label.2 == "category 7"));
    assert!(spec("").0[0].2.ends_with('\u{2026}'));
}

#[test]
fn symbol_options_apply_to_dashed_lines() {
    // Series with gaps are not equal to themselves, so `parse` cannot compare them.
    let line =
        |channels: &str| vegalite::parse(&unit(r#""line""#, "ordinal", channels), true).unwrap();
    let symbols = |channels: &str| {
        let spec = line(channels);
        fulgur_chart::guard::validate_spec(&spec, &Default::default()).unwrap();
        spec.legend_options.vega_legends[0]
            .entries
            .iter()
            .map(|entry| (entry.symbol.stroke_width, entry.symbol.dash.is_empty()))
            .collect::<Vec<_>>()
    };
    let dash = |legend: &str| {
        format!(r#","strokeDash":{{"field":"c","type":"nominal","legend":{legend}}}"#)
    };
    let both = |legend: &str| {
        format!(
            r#","color":{{"field":"c","type":"nominal","legend":{legend}}},"strokeDash":{{"field":"c","type":"nominal"}}"#
        )
    };
    for channels in [
        dash(r#"{"symbolStrokeWidth":6}"#),
        both(r#"{"symbolStrokeWidth":6}"#),
    ] {
        assert_eq!(
            symbols(&channels),
            [(6.0, true), (6.0, false), (6.0, false)]
        );
    }
    for channels in [
        dash(r#"{"symbolType":"circle"}"#),
        both(r#"{"symbolType":"circle"}"#),
        both(r#"{"symbolType":"square"}"#),
    ] {
        assert_eq!(
            symbols(&channels),
            [(1.5, true), (1.5, false), (1.5, false)]
        );
        let scene = scene(&line(&channels));
        let dashed = scene
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Prim::StyledPath {
                        stroke_width: 1.5,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(dashed, 2, "{channels}");
    }
    // A field that sets the widths wins over the option.
    let widths = symbols(
        r#","strokeWidth":{"field":"c","type":"nominal","legend":{"symbolStrokeWidth":9}}"#,
    );
    assert!(widths.iter().all(|(width, _)| *width <= 4.0), "{widths:?}");
}

#[test]
fn short_color_bars_label_both_ends() {
    let labels = |legend: &str| {
        let json = format!(
            r#"{{"data":{{"values":[{{"x":1,"q":123450}},{{"x":2,"q":1234500}}]}},"mark":"point","encoding":{{
                "x":{{"field":"x","type":"quantitative"}},"y":{{"field":"x","type":"quantitative"}},
                "color":{{"field":"q","type":"quantitative","legend":{legend}}}}}}}"#
        );
        let labels = texts(&scene(&parse(&json))).1;
        labels.into_iter().map(|label| label.2).collect::<Vec<_>>()
    };
    let ends = ["123,450", "1,234,500"];
    assert_eq!(
        labels(r#"{"direction":"horizontal","gradientLength":80}"#),
        ends
    );
    assert_eq!(labels(r#"{"gradientLength":5}"#), ends);
}
