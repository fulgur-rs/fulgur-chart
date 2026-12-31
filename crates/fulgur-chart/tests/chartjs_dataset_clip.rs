//! Chart.js dataset `clip`: line datasets draw out-of-range values where they fall and are
//! cut at their clip rectangle (`getDatasetClipArea`) instead of being clamped to the axis.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::raster_direct::render_chart_to_png_default;
use fulgur_chart::scene::{ClipRect, Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn chart(data: &str, dataset: &str, y: &str) -> String {
    format!(
        r#"{{"type":"line","data":{{"labels":["a","b","c"],"datasets":[{{"data":{data}{dataset}}}]}},
          "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"y":{{{y}}}}}}}}}"#
    )
}

fn scene(json: &str, strict: bool) -> Scene {
    let spec = chartjs::parse(json, strict).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    build_scene(&spec, &measurer)
}

/// Clip rectangles of the top-level clip groups, in paint order, with their children.
fn clip_groups(scene: &Scene) -> Vec<(ClipRect, &[Prim])> {
    scene
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::Group {
                clip: Some(clip),
                children,
                ..
            } => Some((**clip, children.as_slice())),
            _ => None,
        })
        .collect()
}

fn only_clip(json: &str) -> ClipRect {
    let scene = scene(json, true);
    let groups = clip_groups(&scene);
    assert_eq!(groups.len(), 1, "{json}");
    groups[0].0
}

fn polyline(children: &[Prim]) -> &[(f64, f64)] {
    children
        .iter()
        .find_map(|item| match item {
            Prim::Polyline { points, .. } => Some(points.as_slice()),
            _ => None,
        })
        .expect("dataset line")
}

#[test]
fn datasets_inside_their_area_keep_plain_primitives() {
    for json in [
        chart("[1,5,3]", "", ""),
        chart("[1,5,3]", "", r#""min":0,"max":10"#),
    ] {
        assert!(clip_groups(&scene(&json, true)).is_empty(), "{json}");
    }
}

#[test]
fn bounded_sides_clip_at_the_area_and_free_sides_allow_the_overflow() {
    // `clip: null` clips every side at the chart area: the reference rectangle.
    let area = only_clip(&chart("[1,12,3]", r#","clip":null"#, r#""min":0,"max":10"#));
    let default = only_clip(&chart("[1,12,3]", "", r#""min":0,"max":10"#));
    // y sets min and max: no overflow there. x is free: half the widest of the line (3) and
    // the end points ((hover radius 4 + border 1) * 2 = 10), so 5px.
    assert_eq!((default.y, default.h), (area.y, area.h));
    assert!((default.x - (area.x - 5.0)).abs() < 1e-9);
    assert!((default.w - (area.w + 10.0)).abs() < 1e-9);

    // Only the max is set: the bottom may overflow, the top may not.
    let top_only = only_clip(&chart("[1,12,3]", "", r#""max":10"#));
    let top_only_area = only_clip(&chart("[1,12,3]", r#","clip":null"#, r#""max":10"#));
    assert!((top_only.y - top_only_area.y).abs() < 1e-9);
    assert!((top_only.h - (top_only_area.h + 5.0)).abs() < 1e-9);

    // A reversed scale swaps the ends: its min sits at the top.
    let reversed = only_clip(&chart("[-2,5,3]", "", r#""min":0,"reverse":true"#));
    let reversed_area = only_clip(&chart(
        "[-2,5,3]",
        r#","clip":null"#,
        r#""min":0,"reverse":true"#,
    ));
    assert!((reversed.y - reversed_area.y).abs() < 1e-9);
    assert!((reversed.h - (reversed_area.h + 5.0)).abs() < 1e-9);
}

#[test]
fn large_points_widen_the_default_overflow() {
    let area = only_clip(&chart("[1,12,3]", r#","clip":null"#, r#""min":0,"max":10"#));
    let wide = only_clip(&chart(
        "[1,12,3]",
        r#","pointRadius":8,"pointBorderWidth":2"#,
        r#""min":0,"max":10"#,
    ));
    // (8 + 2) * 2 / 2.
    assert!((wide.x - (area.x - 10.0)).abs() < 1e-9);
}

#[test]
fn out_of_range_values_keep_their_position() {
    let scene = scene(&chart("[1,20,3]", "", r#""min":0,"max":10"#), true);
    let groups = clip_groups(&scene);
    let points = polyline(groups[0].1);
    assert_eq!(points.len(), 3);
    // 20 sits a whole axis span above the top: as far above it as 0 is below it.
    let top = groups[0].0.y;
    let bottom = top + groups[0].0.h;
    assert!(
        (top - points[1].1 - (bottom - top)).abs() < 1e-6,
        "{points:?}"
    );
    // Only the in-range points get markers.
    let markers = groups[0]
        .1
        .iter()
        .filter(|item| matches!(item, Prim::Circle { .. }))
        .count();
    assert_eq!(markers, 2);
}

#[test]
fn far_out_values_stop_at_the_canvas_pixel_limit() {
    // Chart.js `getPixelForDecimal` keeps pixels in [-32768, 32767], which bends the
    // segment toward a far-out value instead of following its true slope.
    let scene = scene(
        &chart("[-10000,5,5]", r#","clip":0"#, r#""min":0,"max":10"#),
        true,
    );
    let groups = clip_groups(&scene);
    let points = polyline(groups[0].1);
    assert_eq!(points[0].1, 32767.0, "{points:?}");
}

#[test]
fn sharp_miter_joins_near_a_bound_are_clipped() {
    let spike = |style: &str| {
        format!(
            r#"{{"type":"line","data":{{"labels":["a","b","c","d","e","f","g","h","i"],
              "datasets":[{{"data":[1,1,1,1,9.8,1,1,1,1],"borderWidth":10,"pointRadius":0,{style}}}]}},
              "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"y":{{"min":0,"max":10}}}}}}}}"#
        )
    };
    // The spike's miter tip reaches well past half the line width above 9.8.
    let json = spike(r#""borderCapStyle":"round""#);
    assert_eq!(clip_groups(&scene(&json, true)).len(), 1);
    // A round join stays within half the line width, which fits below the bound.
    let json = spike(r#""borderJoinStyle":"round""#);
    assert!(clip_groups(&scene(&json, true)).is_empty());
}

#[test]
fn square_caps_on_diagonal_ends_are_clipped() {
    // The first segment's square cap reaches a corner past half the line width.
    let json = format!(
        r#"{{"type":"line","data":{{"labels":["a","b"],
          "datasets":[{{"data":[9.85,1],"borderWidth":10,"pointRadius":0,{}}}]}},
          "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"y":{{"min":0,"max":10}}}}}}}}"#,
        r#""borderCapStyle":"square""#
    );
    assert_eq!(clip_groups(&scene(&json, true)).len(), 1);
}

#[test]
fn explicit_clips_are_always_applied() {
    let area = only_clip(&chart("[1,5,3]", r#","clip":null"#, ""));
    let wide = only_clip(&chart("[1,5,3]", r#","clip":20"#, ""));
    assert!((wide.x - (area.x - 20.0)).abs() < 1e-9);
    assert!((wide.y - (area.y - 20.0)).abs() < 1e-9);
    assert!((wide.w - (area.w + 40.0)).abs() < 1e-9);
    let sides = only_clip(&chart(
        "[1,5,3]",
        r#","clip":{"left":true,"top":-4,"right":false,"bottom":6}"#,
        "",
    ));
    assert!((sides.x - area.x).abs() < 1e-9);
    assert!((sides.y - (area.y + 4.0)).abs() < 1e-9);
    assert!((sides.y + sides.h - (area.y + area.h + 6.0)).abs() < 1e-9);
    // `false` runs to the canvas edge.
    assert!((sides.x + sides.w - 800.0).abs() < 1e-9);

    // The canvas is the 800×450 container at the bar chart's 2:1 aspect ratio.
    let off = only_clip(&chart("[1,5,3]", r#","clip":false"#, ""));
    assert_eq!((off.x, off.y, off.w, off.h), (0.0, 0.0, 800.0, 400.0));
}

#[test]
fn unreadable_clips_hide_the_dataset_outside_strict_mode() {
    // Chart.js turns a missing side or a string into a NaN clip rectangle, which the canvas
    // ignores, so nothing of the dataset is drawn.
    for clip in [r#"{"left":5}"#, r#""wide""#] {
        let json = chart("[1,5,3]", &format!(r#","clip":{clip}"#), "");
        let scene = scene(&json, false);
        let groups = clip_groups(&scene);
        assert_eq!(groups.len(), 1, "{json}");
        assert_eq!((groups[0].0.w, groups[0].0.h), (0.0, 0.0));
        let error = chartjs::parse(&json, true).unwrap_err().to_string();
        assert!(error.contains("clip"), "{error}");
    }
}

#[test]
fn fills_are_cut_at_the_chart_area() {
    let json = r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
        {"data":[1,20,3],"fill":"origin"}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"min":0,"max":10}}}}"#;
    let scene = scene(json, true);
    let groups = clip_groups(&scene);
    assert_eq!(groups.len(), 2, "fill, then line and points");
    let (fill, line) = (groups[0].0, groups[1].0);
    // The fill stays inside the chart area; the line may overflow on the free x sides.
    assert_eq!((fill.y, fill.h), (line.y, line.h));
    assert!((fill.x - (line.x + 5.0)).abs() < 1e-9);
    assert!(matches!(groups[0].1, [Prim::Path { .. }]));
}

#[test]
fn clips_are_only_read_on_vertical_line_and_mixed_charts() {
    let bar = r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1],"clip":4}]}}"#;
    assert!(chartjs::parse(bar, true).is_err());
    assert!(chartjs::parse(bar, false).is_ok());
    let mixed = r#"{"type":"line","data":{"labels":["a"],"datasets":[
        {"data":[1],"clip":4},{"type":"bar","data":[2]}]}}"#;
    let spec = chartjs::parse(mixed, true).unwrap();
    let clip = spec.series[0].line_style.as_ref().unwrap().clip.unwrap();
    assert_eq!(clip.left, fulgur_chart::ir::ClipSide::Pixels(4.0));
    // A horizontal mixed chart still clamps its lines.
    let horizontal = r#"{"type":"bar","data":{"labels":["a"],"datasets":[
        {"type":"line","data":[1],"clip":4},{"data":[2]}]},"options":{"indexAxis":"y"}}"#;
    let error = chartjs::parse(horizontal, true).unwrap_err().to_string();
    assert!(error.contains("clip"), "{error}");
    assert!(chartjs::parse(horizontal, false).is_ok());
}

#[test]
fn clipped_datasets_render_to_png() {
    let spec = chartjs::parse(&chart("[1,20,3]", "", r#""min":0,"max":10"#), true).unwrap();
    let png = render_chart_to_png_default(&spec, 1.0).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
}

#[test]
fn fills_toward_an_out_of_range_target_are_clipped() {
    // Dataset 0 stays inside 0..10 but fills up to dataset 1 at 20.
    let json = r#"{"type":"line","data":{"labels":["a","b"],"datasets":[
        {"data":[5,5],"fill":1,"backgroundColor":"red"},
        {"data":[20,20]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"min":0,"max":10}}}}"#;
    let scene = scene(json, true);
    let groups = clip_groups(&scene);
    assert!(
        groups
            .iter()
            .any(|(_, children)| children.iter().any(|child| matches!(
                child,
                Prim::Path { fill: Some(_), .. } | Prim::ClippedPath { .. }
            ))),
        "the fill must sit in a clip group: {groups:?}"
    );
}

#[test]
fn far_out_values_on_log_axes_map_before_the_pixel_limit() {
    let json = r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[{"data":[1e100,2,2],"clip":0}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"type":"logarithmic","min":1,"max":10}}}}"#;
    let scene = scene(json, true);
    let groups = clip_groups(&scene);
    assert_eq!(polyline(groups[0].1)[0].1, -32768.0);
}

#[test]
fn fills_toward_a_target_on_another_axis_are_clipped() {
    // The target sits past its own value axis, which differs from the source's.
    let json = r#"{"type":"line","data":{"labels":["a","b"],"datasets":[
        {"data":[5,5],"fill":1,"backgroundColor":"red"},
        {"data":[200,200],"yAxisID":"y1"}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"min":0,"max":10},
        "y1":{"position":"right","min":0,"max":100}}}}"#;
    let scene = scene(json, true);
    let groups = clip_groups(&scene);
    assert!(
        groups
            .iter()
            .any(|(_, children)| children.iter().any(|child| matches!(
                child,
                Prim::Path { fill: Some(_), .. } | Prim::ClippedPath { .. }
            ))),
        "the fill must sit in a clip group: {groups:?}"
    );
}

#[test]
fn a_null_clip_survives_the_typed_schema() {
    use fulgur_chart::schema::chartjs::ChartJsSpec;
    for (clip, kept) in [(r#","clip":null"#, true), ("", false)] {
        let json = chart("[1,2,3]", clip, r#""min":0,"max":10"#);
        let typed: ChartJsSpec = serde_json::from_str(&json).unwrap();
        let back = serde_json::to_string(&typed).unwrap();
        assert_eq!(back.contains(r#""clip":null"#), kept, "{back}");
    }
}

#[test]
fn values_below_a_log_minimum_sit_below_the_area() {
    let json = r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[{"data":[0.1,2,2],"clip":0}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"type":"logarithmic","min":1,"max":10}}}}"#;
    let scene = scene(json, true);
    let groups = clip_groups(&scene);
    let (clip, children) = &groups[0];
    let points = polyline(children);
    // One decade below the minimum: a whole axis height under the bottom edge.
    let bottom = clip.y + clip.h;
    assert!((points[0].1 - bottom - clip.h).abs() < 1e-6, "{points:?}");
}

#[test]
fn curved_lines_are_always_clipped() {
    // Bézier segments bulge past their points, which the point test cannot see.
    let json = r#"{"type":"line","data":{"labels":["a","b","c","d"],
        "datasets":[{"data":[1,9.8,9.8,1],"tension":1,"borderWidth":10,"pointRadius":0}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"min":0,"max":10}}}}"#;
    assert_eq!(clip_groups(&scene(json, true)).len(), 1);
}

#[test]
fn curved_lines_are_clipped_at_hard_x_bounds() {
    let json = r#"{"type":"line","data":{"labels":["2024-01-02","2024-01-03","2024-02-01"],
        "datasets":[{"data":[2,8,3],"tension":1,"borderCapStyle":"round"}]},
        "options":{"scales":{"x":{"type":"time","min":1704067200000,"max":1706832000000}}}}"#;
    assert_eq!(clip_groups(&scene(json, true)).len(), 1);
}

#[test]
fn curved_lines_are_clipped_without_hard_bounds() {
    let json = r#"{"type":"line","data":{"labels":["2024-01-02","2024-01-03","2024-02-01"],
        "datasets":[{"data":[2,8,3],"tension":1,"borderCapStyle":"round"}]},
        "options":{"scales":{"x":{"type":"time"}}}}"#;
    assert_eq!(clip_groups(&scene(json, true)).len(), 1);
}

#[test]
fn clipped_datasets_with_layered_overlays_do_not_panic() {
    for (points, fill) in [("0", "false"), ("3", "true"), ("0", "true")] {
        let json = format!(
            r#"{{"type":"line","data":{{"labels":["a","b","c"],"datasets":[
              {{"data":[1,20,3],"pointRadius":{points},"fill":{fill}}},
              {{"data":[2,30,1],"pointRadius":{points}}}]}},
              "options":{{"scales":{{"y":{{"min":0,"max":10}}}}}}}}"#
        );
        let mut spec = chartjs::parse(&json, true).unwrap();
        if let fulgur_chart::ir::ChartKind::Line {
            layered_overlays, ..
        } = &mut spec.kind
        {
            *layered_overlays = true;
        }
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build_scene(&spec, &measurer);
        assert!(!clip_groups(&scene).is_empty(), "{json}");
    }
}
