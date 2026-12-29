//! Where Vega-Lite marks sit on a discrete position scale: bars on a band scale, lines and
//! areas on a point scale. Expected pixels are those of Vega-Lite 6.5.0 / Vega 6, relative
//! to the view.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec, VegaCompositionNode};
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

const DATA: &str = r##""data":{"values":[
  {"a":"A","g":"p","v":1,"w":0.5},{"a":"A","g":"q","v":2,"w":0.5},
  {"a":"B","g":"p","v":2,"w":0.5},{"a":"B","g":"q","v":3,"w":0.5},
  {"a":"C","g":"p","v":3,"w":0.5},{"a":"C","g":"q","v":1,"w":0.5}]}"##;

fn prims(body: &str) -> Vec<Prim> {
    let spec: ChartSpec = vegalite::parse(&format!("{{{DATA},{body}}}"), false).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let mut items = Vec::new();
    flatten(build_scene(&spec, &measurer).items, &mut items);
    items
}

fn flatten(items: Vec<Prim>, out: &mut Vec<Prim>) {
    for item in items {
        match item {
            Prim::Group { children, .. } => flatten(children, out),
            other => out.push(other),
        }
    }
}

/// The marks' `(start, size)` along the category axis, relative to the first one's start.
fn bars(items: &[Prim], horizontal: bool) -> Vec<(f64, f64)> {
    items
        .iter()
        .filter_map(|item| match item {
            // Skip the background and the 12 px legend swatches.
            Prim::Rect { x, y, w, h, .. } if *x > 0.0 && (*w, *h) != (12.0, 12.0) => {
                Some(if horizontal { (*y, *h) } else { (*x, *w) })
            }
            _ => None,
        })
        .collect()
}

/// The center of an x-axis label, half a pixel beside its place in the group of its axis.
/// Vertical labels start their baseline 0.3 em beside it.
fn label_x(items: &[Prim], label: &str) -> f64 {
    items
        .iter()
        .find_map(|item| match item {
            Prim::Text {
                x,
                size,
                content,
                rotate_deg,
                ..
            } if content == label => Some(if rotate_deg.is_some() {
                x + 0.5 - size * 0.3
            } else {
                x + 0.5
            }),
            _ => None,
        })
        .unwrap()
}

/// Where a view 300 px along the category axis starts: the start of its longest lines (the
/// other axis's grid).
fn view_start(items: &[Prim], horizontal: bool) -> f64 {
    items
        .iter()
        .find_map(|item| match item {
            Prim::Line { x1, y1, x2, y2, .. } => {
                let (across, start, end) = if horizontal {
                    (x2 - x1, y1, y2)
                } else {
                    (y2 - y1, x1, x2)
                };
                (across == 0.0 && ((end - start).abs() - 300.0).abs() < 1e-6)
                    .then_some(start.min(*end))
            }
            _ => None,
        })
        .unwrap()
}

fn assert_close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}");
}

#[test]
fn bars_fill_nine_tenths_of_a_step_around_the_category() {
    // Vega: x = 5, 105, 205 and width 90 in a 300 px view.
    let items = prims(
        r#""width":300,"transform":[],"mark":"bar","encoding":{
        "x":{"field":"a","type":"nominal"},
        "y":{"aggregate":"sum","field":"v","type":"quantitative"}}"#,
    );
    let bars = bars(&items, false);
    assert_eq!(bars.len(), 3);
    assert_close(bars[0].0 - view_start(&items, false), 5.0);
    for (index, (x, width)) in bars.iter().enumerate() {
        assert_close(*width, 90.0);
        assert_close(x - bars[0].0, 100.0 * index as f64);
        assert_close(x + width / 2.0, label_x(&items, ["A", "B", "C"][index]));
    }
}

#[test]
fn offset_bars_share_a_padded_band() {
    // Vega: step 300 / 3.2 = 93.75, bandwidth 75 split in two, x = 18.75 + 93.75 i.
    for (channel, offset, horizontal) in [("x", "xOffset", false), ("y", "yOffset", true)] {
        let value = if horizontal { "x" } else { "y" };
        let items = prims(&format!(
            r#""width":300,"height":300,"mark":"bar","encoding":{{
            "{channel}":{{"field":"a","type":"nominal"}},"{offset}":{{"field":"g"}},
            "{value}":{{"field":"v","type":"quantitative"}}}}"#
        ));
        let mut bars = bars(&items, horizontal);
        bars.sort_by(|left, right| left.0.total_cmp(&right.0));
        assert_eq!(bars.len(), 6, "{channel}");
        assert_close(bars[0].0 - view_start(&items, horizontal), 18.75);
        for (index, (start, size)) in bars.iter().enumerate() {
            assert_close(*size, 37.5);
            assert_close(
                start - bars[0].0,
                93.75 * (index / 2) as f64 + 37.5 * (index % 2) as f64,
            );
        }
        if !horizontal {
            assert_close(bars[1].0, label_x(&items, "A"));
            assert_close(bars[5].0, label_x(&items, "C"));
        }
    }
}

#[test]
fn lines_and_areas_sit_half_a_step_inside_the_view() {
    // Vega: x = 50, 150, 250 in a 300 px view, the axis half a pixel to the right.
    let items = prims(
        r#""width":300,"mark":"line","encoding":{
        "x":{"field":"a","type":"nominal"},
        "y":{"aggregate":"sum","field":"v","type":"quantitative"}}"#,
    );
    let points = items
        .iter()
        .find_map(|item| match item {
            Prim::Polyline { points, .. } => Some(points.clone()),
            _ => None,
        })
        .unwrap();
    let axis_start = view_start(&items, false);
    for (index, point) in points.iter().enumerate() {
        assert_close(point.0 - axis_start, 50.0 + 100.0 * index as f64);
        assert_close(point.0 + 0.5, label_x(&items, ["A", "B", "C"][index]));
    }
    for mark in ["area", "trail"] {
        let spec = vegalite::parse(
            &format!(
                r#"{{{DATA},"mark":"{mark}","encoding":{{
                "x":{{"field":"a","type":"nominal"}},
                "y":{{"aggregate":"sum","field":"v","type":"quantitative"}}}}}}"#
            ),
            false,
        )
        .unwrap();
        assert!(spec.x_axis.offset, "{mark}");
    }
}

#[test]
fn layered_marks_follow_the_padding_of_offset_bars() {
    let spec = vegalite::parse(
        &format!(
            r#"{{{DATA},"width":300,"layer":[
            {{"mark":"bar","encoding":{{"x":{{"field":"a","type":"nominal"}},
              "xOffset":{{"field":"g"}},"y":{{"field":"v","type":"quantitative"}}}}}},
            {{"mark":"point","encoding":{{"x":{{"field":"a","type":"nominal"}},
              "y":{{"field":"v","type":"quantitative"}}}}}},
            {{"mark":"tick","encoding":{{"x":{{"field":"a","type":"nominal"}},
              "y":{{"field":"v","type":"quantitative"}}}}}}]}}"#
        ),
        false,
    )
    .unwrap();
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition expected");
    };
    let VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("layer expected");
    };
    for child in &layer.children {
        let VegaCompositionNode::Unit(leaf) = child else {
            panic!("unit expected");
        };
        let padding = leaf.spec.x_axis.band_padding;
        assert_eq!((padding.inner, padding.outer), (0.2, 0.2), "{}", leaf.path);
    }
}

/// Every mark that shares a band scale with offset bars uses the bars' padding, so that its
/// categories stay under the same labels.
#[test]
fn every_layered_mark_centers_on_the_padded_bands() {
    let x = r#""x":{"field":"a","type":"nominal"}"#;
    let y = r#""y":{"field":"v","type":"quantitative"}"#;
    for (mark, encoding) in [
        ("boxplot", format!("{x},{y}")),
        ("errorbar", format!("{x},{y}")),
        ("tick", format!("{x},{y}")),
    ] {
        let items = prims(&format!(
            r#""width":300,"layer":[
            {{"mark":"bar","encoding":{{{x},"xOffset":{{"field":"g"}},{y}}}}},
            {{"mark":"{mark}","encoding":{{{encoding}}}}}]"#
        ));
        // Band centers for three categories over 300 px with Vega's 0.2 paddings.
        let view_left = view_start(&items, false);
        for (label, center) in [("A", 56.25), ("B", 150.0), ("C", 243.75)] {
            // Fitting a layer to the shared view scales the label's baseline offset slightly.
            assert!((label_x(&items, label) - view_left - center).abs() < 0.1);
            // The grouped bars sit beside the center, so only the layered mark can match.
            let centered = items.iter().any(|item| match item {
                Prim::Line { x1, x2, .. } => {
                    ((x1 + x2) / 2.0 - view_left - center).abs() < 1e-6 && (x2 - x1).abs() < 299.0
                }
                Prim::Rect { x, w, .. } => {
                    (x + w / 2.0 - view_left - center).abs() < 1e-6 && *w < 299.0
                }
                _ => false,
            });
            assert!(centered, "{mark} is centered on {label}");
        }
    }
}

/// A step per group stays the width of a grouped bar when another layer decides the padding.
#[test]
fn grouped_bars_keep_their_step_under_another_padding() {
    for (channel, offset, size, value) in [
        ("x", "xOffset", "width", "y"),
        ("y", "yOffset", "height", "x"),
    ] {
        let position = format!(r#""{channel}":{{"field":"a","type":"nominal"}}"#);
        let value = format!(r#""{value}":{{"field":"v","type":"quantitative"}}"#);
        let items = prims(&format!(
            r#""layer":[
            {{"mark":"bar","encoding":{{{position},{value}}}}},
            {{"{size}":{{"step":20}},"mark":"bar",
              "encoding":{{{position},"{offset}":{{"field":"g"}},{value}}}}}]"#
        ));
        let grouped = bars(&items, channel == "y")
            .iter()
            .filter(|(_, size)| (size - 20.0).abs() < 1e-6)
            .count();
        assert_eq!(grouped, 6, "{channel}");
    }
}

/// The first layer decides the padding of a shared band scale, and bars fill the band.
#[test]
fn bars_fill_the_band_of_the_first_layer() {
    let x = r#""x":{"field":"a","type":"nominal"}"#;
    let y = r#""y":{"field":"v","type":"quantitative","aggregate":"sum"}"#;
    let value = r#""y":{"field":"v","type":"quantitative"}"#;
    let layer = |name: char| match name {
        'O' => {
            format!(r#"{{"mark":"bar","encoding":{{{x},"xOffset":{{"field":"g"}},{y}}}}}"#)
        }
        'B' => format!(r#"{{"mark":"bar","encoding":{{{x},{y}}}}}"#),
        'L' => format!(r#"{{"mark":"line","encoding":{{{x},{y}}}}}"#),
        'T' => format!(r#"{{"mark":"tick","encoding":{{{x},{value}}}}}"#),
        // Ranged marks: a rectangle from `v` to `w`.
        'R' | 'S' => format!(
            r#"{{"mark":"{}","encoding":{{{x},{value},"y2":{{"field":"w"}}}}}}"#,
            if name == 'R' { "rect" } else { "bar" }
        ),
        _ => unreachable!(),
    };
    // Bar widths in Vega for three categories over 300 px.
    for (layers, widths) in [
        ("OB", &[37.5, 75.0][..]),
        ("BO", &[45.0, 90.0]),
        ("LB", &[100.0]),
        ("LO", &[50.0]),
        ("TB", &[75.0]),
        ("BT", &[90.0]),
        ("OR", &[37.5, 75.0]),
        ("OS", &[37.5, 75.0]),
        ("BR", &[90.0]),
        ("RB", &[100.0]),
        ("S", &[90.0]),
    ] {
        let children: Vec<String> = layers.chars().map(layer).collect();
        let items = prims(&format!(r#""width":300,"layer":[{}]"#, children.join(",")));
        for &width in widths {
            assert!(
                bars(&items, false)
                    .iter()
                    .any(|(_, actual)| (actual - width).abs() < 1e-6),
                "{layers}: no {width} px bar in {:?}",
                bars(&items, false)
            );
        }
    }
}
