//! Ranged Vega-Lite marks: `bar` / `rect` with `x2` / `y2` and `area` with `y2`.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec, Color, VegaRuleShape};
use fulgur_chart::layout;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

type Rect = (f64, f64, f64, f64, Color);

fn rects(scene: &Scene) -> Vec<Rect> {
    fn collect(items: &[Prim], output: &mut Vec<Rect>) {
        for item in items {
            match item {
                Prim::Rect { x, y, w, h, fill } => output.push((*x, *y, *w, *h, *fill)),
                Prim::Group { children, .. } => collect(children, output),
                _ => {}
            }
        }
    }
    let mut output = Vec::new();
    collect(&scene.items, &mut output);
    output
}

fn red_rects(spec: &ChartSpec) -> Vec<Rect> {
    let scene = layout::build_scene_checked(spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .expect("ranged mark should render");
    rects(&scene)
        .into_iter()
        .filter(|rect| rect.4.r == 255 && rect.4.g == 0 && rect.4.b == 0)
        .collect()
}

fn parse_both(json: &str) -> ChartSpec {
    let lenient = vegalite::parse(json, false).expect("ranged mark should parse");
    let strict = vegalite::parse(json, true).expect("ranged mark should parse in strict mode");
    assert_eq!(lenient, strict);
    strict
}

const GANTT: &str = r##"{"width":400,"height":200,"mark":{"type":"bar","color":"red"},
  "data":{"values":[
    {"task":"A","start":"2026-01-01","end":"2026-01-10"},
    {"task":"B","start":"2026-01-05","end":"2026-01-20"}]},
  "encoding":{"y":{"field":"task","type":"ordinal"},
    "x":{"field":"start","type":"temporal"},"x2":{"field":"end"}}}"##;

#[test]
fn ranged_bar_with_temporal_x2_draws_gantt_rows() {
    let spec = parse_both(GANTT);
    let ChartKind::VegaRule(data) = &spec.kind else {
        panic!("ranged bar should use the range renderer: {:?}", spec.kind);
    };
    assert_eq!(
        data.shape,
        VegaRuleShape::Rect {
            continuous_size: 5.0,
            whole_share: 0.9,
            x_ranged: true,
            y_ranged: false,
            x_spacing: None,
            y_spacing: None,
        }
    );
    assert_eq!(data.y_categories, ["A", "B"]);
    assert_eq!(
        spec.x_axis.title.as_ref().map(|title| title.text.as_str()),
        Some("start, end")
    );
    assert!(!spec.y_axis.grid.display, "band axes have no grid");

    let bars = red_rects(&spec);
    assert_eq!(bars.len(), 2);
    let (a, b) = (bars[0], bars[1]);
    // B starts later and ends later than A, and sits on the next row.
    assert!(b.0 > a.0);
    assert!(b.0 + b.2 > a.0 + a.2);
    assert!(b.1 > a.1);
    // Each bar covers 90% of its row: one row is the gap-free sum of bar and padding.
    let row = b.1 - a.1;
    assert!((a.3 - row * 0.9).abs() < 1e-6, "{a:?} {row}");
}

#[test]
fn floating_bar_with_y2_includes_zero_in_the_value_axis() {
    let spec = parse_both(
        r##"{"width":300,"height":200,"mark":{"type":"bar","color":"red"},
        "data":{"values":[{"c":"A","lo":10,"hi":40},{"c":"B","lo":20,"hi":70}]},
        "encoding":{"x":{"field":"c","type":"nominal"},
          "y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"}}}"##,
    );
    assert!(spec.y_axis.begin_at_zero);
    let bars = red_rects(&spec);
    assert_eq!(bars.len(), 2);
    // A spans 10..40 and B spans 20..70 on the same linear scale.
    let per_unit_a = bars[0].3 / 30.0;
    let per_unit_b = bars[1].3 / 50.0;
    assert!((per_unit_a - per_unit_b).abs() < 1e-6);
    assert!(bars[1].1 < bars[0].1, "B's top (70) is above A's top (40)");
}

#[test]
fn ranged_rect_spans_quantitative_x_x2_and_y_y2() {
    let spec = parse_both(
        r##"{"width":300,"height":300,"mark":{"type":"rect","color":"red","opacity":0.5},
        "data":{"values":[{"x":1,"x2":3,"y":1,"y2":2},{"x":2,"x2":6,"y":3,"y2":5}]},
        "encoding":{"x":{"field":"x","type":"quantitative"},"x2":{"field":"x2"},
          "y":{"field":"y","type":"quantitative"},"y2":{"field":"y2"}}}"##,
    );
    let rects = red_rects(&spec);
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].4.a, 0.5);
    // Widths 2 and 4, heights 1 and 2 on linear scales.
    assert!((rects[1].2 / rects[0].2 - 2.0).abs() < 1e-6);
    assert!((rects[1].3 / rects[0].3 - 2.0).abs() < 1e-6);
}

#[test]
fn ranged_rect_category_endpoint_fills_its_whole_band() {
    let spec = parse_both(
        r##"{"width":300,"height":200,"mark":{"type":"rect","color":"red"},
        "data":{"values":[{"c":"A","lo":0,"hi":4},{"c":"B","lo":1,"hi":3}]},
        "encoding":{"y":{"field":"c","type":"nominal"},
          "x":{"field":"lo","type":"quantitative"},"x2":{"field":"hi"}}}"##,
    );
    let rects = red_rects(&spec);
    assert_eq!(rects.len(), 2);
    // rect uses no band padding: adjacent rows touch.
    assert!((rects[0].1 + rects[0].3 - rects[1].1).abs() < 1e-6);
}

#[test]
fn ranged_rect_with_a_lone_continuous_position_uses_the_continuous_band_size() {
    let spec = parse_both(
        r##"{"width":300,"height":200,"mark":{"type":"rect","color":"red"},
        "data":{"values":[{"y":5,"x":1,"x2":4}]},
        "encoding":{"y":{"field":"y","type":"quantitative"},
          "x":{"field":"x","type":"quantitative"},"x2":{"field":"x2"}}}"##,
    );
    let rects = red_rects(&spec);
    assert_eq!(rects.len(), 1);
    assert!((rects[0].3 - 5.0).abs() < 1e-6);
}

#[test]
fn bar_and_rect_without_secondary_channels_keep_their_existing_renderers() {
    let bar = vegalite::parse(
        r##"{"mark":"bar","data":{"values":[{"c":"A","v":1}]},
        "encoding":{"x":{"field":"c","type":"nominal"},"y":{"field":"v","type":"quantitative"}}}"##,
        true,
    )
    .unwrap();
    assert!(matches!(bar.kind, ChartKind::Bar { .. }));
    let rect = vegalite::parse(
        r##"{"mark":"rect","data":{"values":[{"a":"A","b":"B","v":1}]},
        "encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"nominal"},
          "color":{"field":"v","type":"quantitative"}}}"##,
        true,
    )
    .unwrap();
    assert!(matches!(rect.kind, ChartKind::VegaRect { .. }));
}

#[test]
fn strict_ranged_bar_rejects_unsupported_mark_properties() {
    let error = vegalite::parse(
        r##"{"mark":{"type":"bar","strokeDash":[3]},"data":{"values":[{"c":"A","lo":1,"hi":2}]},
        "encoding":{"x":{"field":"c","type":"nominal"},"y":{"field":"lo","type":"quantitative"},
          "y2":{"field":"hi"}}}"##,
        false,
    )
    .unwrap_err();
    assert!(error.contains("strokeDash"), "{error}");
}

const RANGE_AREA: &str = r##"{"width":400,"height":200,
  "mark":{"type":"area","color":"red","opacity":0.6},
  "data":{"values":[
    {"d":"2026-01-01","lo":2,"hi":5},{"d":"2026-01-10","lo":3,"hi":8},
    {"d":"2026-01-20","lo":1,"hi":6}]},
  "encoding":{"x":{"field":"d","type":"temporal"},
    "y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"}}}"##;

#[test]
fn range_area_fills_the_band_between_y_and_y2() {
    let spec = parse_both(RANGE_AREA);
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("range area should draw a band: {:?}", spec.kind);
    };
    assert_eq!(data.style.band.opacity, Some(0.6));
    assert!(!data.style.borders.visible);
    assert!(spec.y_axis.begin_at_zero);
    assert!(!spec.x_axis.begin_at_zero);
    assert_eq!(
        spec.y_axis.title.as_ref().map(|title| title.text.as_str()),
        Some("lo, hi")
    );
    layout::build_scene_checked(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .expect("range area should render");
}

fn texts(scene: &Scene) -> Vec<String> {
    fn collect(items: &[Prim], output: &mut Vec<String>) {
        for item in items {
            match item {
                Prim::Text { content, .. } => output.push(content.clone()),
                Prim::Group { children, .. } => collect(children, output),
                _ => {}
            }
        }
    }
    let mut output = Vec::new();
    collect(&scene.items, &mut output);
    output
}

#[test]
fn range_area_accepts_endpoints_in_either_order() {
    // Area endpoints are not error bounds: y may be above y2, and the boundaries may cross.
    let spec = parse_both(
        r##"{"mark":"area","data":{"values":[
          {"x":1,"a":5,"b":2},{"x":2,"a":3,"b":4},{"x":3,"a":1,"b":6}]},
        "encoding":{"x":{"field":"x","type":"quantitative"},
          "y":{"field":"a","type":"quantitative"},"y2":{"field":"b"}}}"##,
    );
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("range area should draw a band: {:?}", spec.kind);
    };
    let bounds: Vec<(f64, f64)> = data
        .ranges
        .iter()
        .map(|range| (range.lower, range.upper))
        .collect();
    // Boundaries keep their identity (lower = y, upper = y2) so crossings draw as crossings.
    assert_eq!(bounds, [(5.0, 2.0), (3.0, 4.0), (1.0, 6.0)]);
    layout::build_scene_checked(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .expect("crossing range area should render");
}

#[test]
fn composed_range_area_keeps_a_zero_based_scale() {
    let spec = parse_both(
        r##"{"width":300,"height":200,"data":{"values":[
          {"d":"2026-01-01","lo":20,"hi":40},{"d":"2026-02-01","lo":30,"hi":60}]},
        "layer":[
          {"mark":"area","encoding":{"x":{"field":"d","type":"temporal"},
            "y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"}}},
          {"mark":"rule","encoding":{"y":{"field":"hi",
            "type":"quantitative"}}}]}"##,
    );
    assert!(matches!(spec.kind, ChartKind::VegaComposition(_)));
    let scene = layout::build_scene_checked(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .expect("composed range area should render");
    let labels = texts(&scene);
    assert!(labels.iter().any(|label| label == "0"), "{labels:?}");
}

#[test]
fn composed_range_area_keeps_a_zero_based_quantitative_x_scale() {
    let spec = parse_both(
        r##"{"width":300,"height":200,"data":{"values":[
          {"x":2,"lo":20,"hi":40},{"x":6,"lo":30,"hi":60}]},
        "layer":[
          {"mark":"area","encoding":{"x":{"field":"x","type":"quantitative"},
            "y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"}}},
          {"mark":"rule","encoding":{"y":{"field":"hi","type":"quantitative"}}}]}"##,
    );
    let scene = layout::build_scene_checked(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .expect("composed range area should render");
    let zeros = texts(&scene).iter().filter(|label| *label == "0").count();
    assert_eq!(zeros, 2, "both x and y axes should start at zero");
}

#[test]
fn untyped_ranged_rect_shares_a_quantitative_scale_with_a_rule() {
    let spec = parse_both(
        r##"{"data":{"values":[{"a":1,"b":3,"c":2,"d":5}]},
        "layer":[
          {"mark":"rect","encoding":{"x":{"field":"a"},"x2":{"field":"b"},
            "y":{"field":"c"},"y2":{"field":"d"}}},
          {"mark":"rule","encoding":{"x":{"field":"a"}}}]}"##,
    );
    assert!(matches!(spec.kind, ChartKind::VegaComposition(_)));
}

#[test]
fn floating_bar_aligns_a_layered_line_to_band_centers() {
    use fulgur_chart::ir::VegaCompositionNode;
    let spec = parse_both(
        r##"{"data":{"values":[{"c":"A","lo":1,"hi":4},{"c":"B","lo":2,"hi":6}]},
        "layer":[
          {"mark":"bar","encoding":{"x":{"field":"c","type":"nominal"},
            "y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"}}},
          {"mark":"line","encoding":{"x":{"field":"c","type":"nominal"},
            "y":{"field":"hi","type":"quantitative"}}}]}"##,
    );
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("layer should compose: {:?}", spec.kind);
    };
    let VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("root should be a layer");
    };
    for child in &layer.children {
        let VegaCompositionNode::Unit(leaf) = child else {
            panic!("layer children should be units");
        };
        assert!(leaf.spec.x_axis.offset, "{} should use band x", leaf.path);
    }
}

#[test]
fn untyped_range_area_shares_a_quantitative_scale_with_a_rule() {
    let spec = parse_both(
        r##"{"data":{"values":[{"x":1,"lo":1,"hi":3},{"x":2,"lo":2,"hi":5}]},
        "layer":[
          {"mark":"area","encoding":{"x":{"field":"x"},
            "y":{"field":"lo"},"y2":{"field":"hi"}}},
          {"mark":"rule","encoding":{"x":{"field":"x"}}}]}"##,
    );
    assert!(matches!(spec.kind, ChartKind::VegaComposition(_)));
}

#[test]
fn categorical_range_area_aligns_a_layered_line_to_band_centers() {
    use fulgur_chart::ir::VegaCompositionNode;
    let spec = parse_both(
        r##"{"data":{"values":[{"c":"A","lo":1,"hi":4},{"c":"B","lo":2,"hi":6}]},
        "layer":[
          {"mark":"area","encoding":{"x":{"field":"c","type":"nominal"},
            "y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"}}},
          {"mark":"line","encoding":{"x":{"field":"c","type":"nominal"},
            "y":{"field":"hi","type":"quantitative"}}}]}"##,
    );
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("layer should compose: {:?}", spec.kind);
    };
    let VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("root should be a layer");
    };
    for child in &layer.children {
        let VegaCompositionNode::Unit(leaf) = child else {
            panic!("layer children should be units");
        };
        assert!(leaf.spec.x_axis.offset, "{} should use band x", leaf.path);
    }
}

#[test]
fn sparse_ranged_bars_skip_the_dense_bar_budget_inside_a_layer() {
    // 2,000 categories × 1,000 colors would exceed the dense bar budget, but a ranged
    // bar draws only one rectangle per record.
    let values: Vec<String> = (0..2000)
        .map(|i| format!(r#"{{"c":"c{i}","g":"g{}","lo":0,"hi":1}}"#, i % 1000))
        .collect();
    let json = format!(
        // 2,000 default 20px steps would be wider than the canvas limit.
        r##"{{"width":800,"data":{{"values":[{}]}},"layer":[{{"mark":"bar","encoding":{{
          "x":{{"field":"c","type":"nominal"}},"color":{{"field":"g","type":"nominal"}},
          "y":{{"field":"lo","type":"quantitative"}},"y2":{{"field":"hi"}}}}}}]}}"##,
        values.join(",")
    );
    let spec = vegalite::parse(&json, false).expect("sparse ranged bars should parse");
    assert!(matches!(spec.kind, ChartKind::VegaComposition(_)));
}

/// Vertices of the first filled path in the scene.
fn first_fill_polygon(scene: &Scene) -> Vec<(f64, f64)> {
    fn find(items: &[Prim]) -> Option<String> {
        items.iter().find_map(|item| match item {
            Prim::Path {
                d, fill: Some(_), ..
            }
            | Prim::ClippedPath {
                d, fill: Some(_), ..
            } => Some(d.clone()),
            Prim::Group { children, .. } => find(children),
            _ => None,
        })
    }
    let d = find(&scene.items).expect("a filled path");
    let numbers: Vec<f64> = d
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter(|token| !token.is_empty())
        .map(|token| token.parse().unwrap())
        .collect();
    numbers.chunks(2).map(|pair| (pair[0], pair[1])).collect()
}

#[test]
fn crossing_range_area_draws_crossing_boundaries() {
    // (x, y, y2) = (0, 0, 10), (10, 10, 0): the boundaries cross, so the fill is a bow-tie
    // whose y2 boundary runs from the top-left to the bottom-right, not a full rectangle.
    let spec = parse_both(
        r##"{"width":200,"height":200,"mark":"area","data":{"values":[
          {"x":0,"a":0,"b":10},{"x":10,"a":10,"b":0}]},
        "encoding":{"x":{"field":"x","type":"quantitative"},
          "y":{"field":"a","type":"quantitative"},"y2":{"field":"b"}}}"##,
    );
    let scene = layout::build_scene_checked(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .expect("crossing range area should render");
    let polygon = first_fill_polygon(&scene);
    assert!(polygon.len() >= 4, "{polygon:?}");
    let (start, end) = (polygon[0], polygon[1]);
    assert!(start.0 < end.0, "{polygon:?}");
    assert!(
        start.1 < end.1,
        "the y2 boundary should fall from 10 to 0: {polygon:?}"
    );
}

#[test]
fn range_area_rejects_x2_and_unsupported_keys() {
    for (json, needle) in [
        (
            r##"{"mark":"area","data":{"values":[{"x":1,"x2":2,"y":1}]},
            "encoding":{"x":{"field":"x","type":"quantitative"},"x2":{"field":"x2"},
              "y":{"field":"y","type":"quantitative"}}}"##,
            "x2",
        ),
        (
            r##"{"mark":{"type":"area","line":true},"data":{"values":[{"x":1,"y":1,"y2":2}]},
            "encoding":{"x":{"field":"x","type":"quantitative"},
              "y":{"field":"y","type":"quantitative"},"y2":{"field":"y2"}}}"##,
            "line",
        ),
        (
            r##"{"mark":"area","data":{"values":[{"x":1,"y":1,"y2":2}]},
            "encoding":{"x":{"field":"x","type":"quantitative"},
              "y":{"field":"y","type":"quantitative"},"y2":{"field":"y2"},
              "size":{"value":3}}}"##,
            "size",
        ),
        (
            r##"{"mark":"area","data":{"values":[{"lo":2,"hi":8}]},
            "encoding":{"y":{"field":"lo"},"y2":{"field":"hi"}}}"##,
            "encoding.x.field",
        ),
    ] {
        for strict in [false, true] {
            let error = vegalite::parse(json, strict).unwrap_err();
            assert!(error.contains(needle), "strict={strict}: {error}");
        }
    }
}

#[test]
fn ranged_marks_compose_in_layers_and_concats() {
    let spec = parse_both(
        r##"{"data":{"values":[{"c":"A","lo":10,"hi":40},{"c":"B","lo":20,"hi":70}]},
        "hconcat":[
          {"mark":{"type":"bar","color":"red"},"encoding":{"y":{"field":"c","type":"nominal"},
            "x":{"field":"lo","type":"quantitative"},"x2":{"field":"hi"}}},
          {"layer":[
            {"mark":"rect","encoding":{"y":{"field":"c","type":"nominal"},
              "x":{"field":"lo","type":"quantitative"},"x2":{"field":"hi"}}},
            {"mark":"tick","encoding":{"y":{"field":"c","type":"nominal"},
              "x":{"field":"hi","type":"quantitative"}}}]}]}"##,
    );
    assert!(matches!(spec.kind, ChartKind::VegaComposition(_)));
    let bars = red_rects(&spec);
    assert_eq!(bars.len(), 2);
}

#[test]
fn typed_schema_accepts_ranged_marks() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    for json in [
        GANTT,
        RANGE_AREA,
        include_str!("../../../examples/specs/vegalite-bar-ranged.json"),
        include_str!("../../../examples/specs/vegalite-rect-ranged.json"),
        include_str!("../../../examples/specs/vegalite-area-ranged.json"),
        // A null secondary channel means "not set", as in the parser.
        r##"{"mark":"bar","data":{"values":[{"c":"A","lo":1,"hi":3}]},
          "encoding":{"x":{"field":"c","type":"nominal"},"x2":null,
            "y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"}}}"##,
    ] {
        serde_json::from_str::<VegaLiteSpec>(json)
            .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
    }
}

#[test]
fn ranged_bar_spans_a_quantitative_other_axis_from_zero() {
    // Vega-Lite draws a bar's quantitative y down to the zero baseline when only x is
    // ranged (and vice versa), unlike rect.
    let spec = parse_both(
        r##"{"width":300,"height":200,"mark":{"type":"bar","color":"red"},
        "data":{"values":[{"y":5,"x":1,"x2":4},{"y":2,"x":4,"x2":6}]},
        "encoding":{"y":{"field":"y","type":"quantitative"},
          "x":{"field":"x","type":"quantitative"},"x2":{"field":"x2"}}}"##,
    );
    let rects = red_rects(&spec);
    assert_eq!(rects.len(), 2);
    // Both bars share the baseline (their bottom edges) and the taller one is 2.5x as tall.
    assert!((rects[0].1 + rects[0].3 - (rects[1].1 + rects[1].3)).abs() < 1e-6);
    assert!((rects[0].3 / rects[1].3 - 2.5).abs() < 1e-6, "{rects:?}");
    let horizontal = parse_both(
        r##"{"width":300,"height":200,"mark":{"type":"bar","color":"red"},
        "data":{"values":[{"x":3,"y":1,"y2":4}]},
        "encoding":{"x":{"field":"x","type":"quantitative"},
          "y":{"field":"y","type":"quantitative"},"y2":{"field":"y2"}}}"##,
    );
    let rects = red_rects(&horizontal);
    assert!(rects[0].2 > 5.0, "the bar spans x from 0 to 3: {rects:?}");
}
