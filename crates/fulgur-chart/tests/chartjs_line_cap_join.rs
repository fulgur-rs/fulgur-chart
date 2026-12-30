//! Chart.js `borderCapStyle` / `borderJoinStyle` on dataset lines.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::{LineCap, LineJoin};
use fulgur_chart::layout::build_scene;
use fulgur_chart::raster_direct::render_chart_to_png_default;
use fulgur_chart::render::render_chart;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

fn line(options: &str) -> String {
    format!(
        r#"{{"type":"line","data":{{"labels":["a","b","c"],"datasets":[{{"data":[1,3,1],"borderWidth":10{options}}}]}}}}"#
    )
}

fn stroke_styles(json: &str) -> Vec<(LineCap, LineJoin, usize)> {
    let spec = chartjs::parse(json, true).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    build_scene(&spec, &measurer)
        .items
        .iter()
        .flat_map(|item| match item {
            Prim::Group { children, .. } => children.iter().collect::<Vec<_>>(),
            other => vec![other],
        })
        .filter_map(|item| match item {
            Prim::StrokeStyle {
                cap,
                join,
                children,
            } => Some((*cap, *join, children.len())),
            _ => None,
        })
        .collect()
}

#[test]
fn default_lines_keep_butt_caps_and_miter_joins() {
    assert!(stroke_styles(&line("")).is_empty());
    assert!(
        stroke_styles(&line(
            r#","borderCapStyle":"butt","borderJoinStyle":"miter""#
        ))
        .is_empty()
    );
    let svg = render_chart(&chartjs::parse(&line(""), true).unwrap());
    assert!(!svg.contains("stroke-linecap"), "{svg}");
}

#[test]
fn cap_and_join_wrap_the_dataset_line() {
    assert_eq!(
        stroke_styles(&line(
            r#","borderCapStyle":"round","borderJoinStyle":"bevel""#
        )),
        vec![(LineCap::Round, LineJoin::Bevel, 1)]
    );
    assert_eq!(
        stroke_styles(&line(r#","borderCapStyle":"square""#)),
        vec![(LineCap::Square, LineJoin::Miter, 1)]
    );
    let svg = render_chart(&chartjs::parse(&line(r#","borderJoinStyle":"round""#), true).unwrap());
    assert!(
        svg.contains(r#"<g stroke-linecap="butt" stroke-linejoin="round"><polyline"#),
        "{svg}"
    );
}

#[test]
fn round_caps_change_the_raster_output() {
    let plain = render_chart_to_png_default(&chartjs::parse(&line(""), true).unwrap(), 1.0);
    let round = render_chart_to_png_default(
        &chartjs::parse(&line(r#","borderCapStyle":"round""#), true).unwrap(),
        1.0,
    );
    assert_ne!(plain.unwrap(), round.unwrap());
}

#[test]
fn scatter_and_mixed_lines_take_the_styles() {
    let scatter = r#"{"type":"scatter","data":{"datasets":[{"showLine":true,"borderJoinStyle":"round",
        "data":[{"x":1,"y":1},{"x":2,"y":3},{"x":3,"y":1}]}]}}"#;
    assert_eq!(
        stroke_styles(scatter),
        vec![(LineCap::Butt, LineJoin::Round, 1)]
    );
    let mixed = r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[{"data":[1,2,3]},
        {"type":"line","borderCapStyle":"round","data":[3,1,2]}]}}"#;
    assert_eq!(
        stroke_styles(mixed),
        vec![(LineCap::Round, LineJoin::Miter, 1)]
    );
    let horizontal = r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
        {"borderCapStyle":"square","data":[3,1,2]}]},"options":{"indexAxis":"y"}}"#;
    assert_eq!(
        stroke_styles(horizontal),
        vec![(LineCap::Square, LineJoin::Miter, 1)]
    );
}

#[test]
fn invalid_values_error_only_in_strict_mode() {
    for (option, key) in [
        (r#","borderCapStyle":"rounded""#, "borderCapStyle"),
        (r#","borderJoinStyle":1"#, "borderJoinStyle"),
    ] {
        let json = line(option);
        let err = chartjs::parse(&json, true).unwrap_err().to_string();
        assert!(err.contains(key), "{err}");
        let spec = chartjs::parse(&json, false).unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build_scene(&spec, &measurer);
        assert!(
            !scene
                .items
                .iter()
                .any(|item| matches!(item, Prim::StrokeStyle { .. })),
            "the canvas ignores {option}"
        );
    }
}

#[test]
fn bar_datasets_reject_the_styles_in_strict_mode_only() {
    let json = r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1],"borderCapStyle":"round"}]}}"#;
    assert!(chartjs::parse(json, true).is_err());
    chartjs::parse(json, false).unwrap();
}

#[test]
fn bubble_datasets_check_the_styles_in_strict_mode() {
    let bad = r#"{"type":"bubble","data":{"datasets":[{"data":[{"x":1,"y":1,"r":2}],"borderCapStyle":"rounded"}]}}"#;
    let error = chartjs::parse(bad, true).unwrap_err().to_string();
    assert!(error.contains("borderCapStyle"), "{error}");
    assert!(chartjs::parse(bad, false).is_ok());
    let bad_join = bad.replace("borderCapStyle\":\"rounded", "borderJoinStyle\":\"rounded");
    assert!(chartjs::parse(&bad_join, true).is_err());
    let good = bad.replace("rounded", "round");
    assert!(chartjs::parse(&good, true).is_ok());
}

fn clip_of_styled_lines(json: &str) -> Vec<Option<(f64, f64, f64, f64)>> {
    let spec = chartjs::parse(json, true).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &measurer);
    let mut out = Vec::new();
    for item in &scene.items {
        match item {
            Prim::Group { clip, children, .. }
                if children
                    .iter()
                    .any(|child| matches!(child, Prim::StrokeStyle { .. })) =>
            {
                out.push(clip.as_ref().map(|c| (c.x, c.y, c.w, c.h)));
            }
            Prim::StrokeStyle { .. } => out.push(None),
            _ => {}
        }
    }
    out
}

#[test]
fn styled_scatter_lines_clip_at_explicit_axis_bounds() {
    let json = r#"{"type":"scatter","data":{"datasets":[{"showLine":true,"borderWidth":12,"borderCapStyle":"square","data":[{"x":-1,"y":0.5},{"x":2,"y":0.5}]}]},"options":{"scales":{"x":{"min":0,"max":1},"y":{"min":0,"max":1}}}}"#;
    let clips = clip_of_styled_lines(json);
    assert_eq!(clips.len(), 1, "{clips:?}");
    let (x, y, w, h) = clips[0].expect("clipped");
    // Every side sets a bound, so the clip is the plot area itself: no 6px cap overflow.
    let spec = chartjs::parse(json, true).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &measurer);
    let line_x: Vec<f64> = scene
        .items
        .iter()
        .flat_map(|item| match item {
            Prim::Group { children, .. } => children.clone(),
            _ => Vec::new(),
        })
        .flat_map(|child| match child {
            Prim::StrokeStyle { children, .. } => children,
            _ => Vec::new(),
        })
        .flat_map(|child| match child {
            Prim::Polyline { points, .. } => points.into_iter().map(|p| p.0).collect(),
            _ => Vec::new(),
        })
        .collect();
    let (min, max) = line_x
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    assert!(
        (min - x).abs() < 1e-6 && (max - (x + w)).abs() < 1e-6,
        "{min} {max} {x} {w}"
    );
    assert!(h > 0.0 && y > 0.0);
}

#[test]
fn styled_scatter_lines_allow_overflow_on_auto_bounds() {
    let json = r#"{"type":"scatter","data":{"datasets":[{"showLine":true,"borderWidth":12,"borderCapStyle":"round","data":[{"x":0,"y":0},{"x":1,"y":1}]}]}}"#;
    let clips = clip_of_styled_lines(json);
    assert_eq!(clips.len(), 1, "{clips:?}");
    assert!(clips[0].is_some());
    // Default caps stay unwrapped.
    let plain = json.replace(r#","borderCapStyle":"round""#, "");
    assert!(clip_of_styled_lines(&plain).is_empty());
}

#[test]
fn styled_category_lines_clip_tighter_at_explicit_value_bounds() {
    for horizontal in [false, true] {
        let (axis, index_axis) = if horizontal {
            ("x", r#","indexAxis":"y""#)
        } else {
            ("y", "")
        };
        let spec = |scales: &str| {
            format!(
                r#"{{"type":"line","data":{{"labels":["a","b","c"],"datasets":[{{"data":[0,1,0.5],"pointRadius":0,"borderWidth":12,"borderCapStyle":"round"}}]}},"options":{{"scales":{{{scales}}}{index_axis}}}}}"#
            )
        };
        let bounded = clip_of_styled_lines(&spec(&format!(r#""{axis}":{{"min":0,"max":1}}"#)));
        let auto = clip_of_styled_lines(&spec(""));
        let Some(bounded) = bounded[0] else {
            panic!("bounded styled lines must be clipped: {bounded:?}");
        };
        // A line chart's dataset clip is only emitted when something reaches past it.
        let Some(auto) = auto.first().copied().flatten() else {
            assert!(!horizontal, "{auto:?}");
            continue;
        };
        // The bounded sides lose the 6px overflow; the index sides keep it.
        let (bounded_len, auto_len, bounded_cross, auto_cross) = if horizontal {
            (bounded.2, auto.2, bounded.3, auto.3)
        } else {
            (bounded.3, auto.3, bounded.2, auto.2)
        };
        assert!(
            bounded_len < auto_len - 11.0,
            "{horizontal}: {bounded:?} {auto:?}"
        );
        assert!(
            (bounded_cross - auto_cross).abs() < 1e-6,
            "{horizontal}: {bounded:?} {auto:?}"
        );
    }
}

#[test]
fn label_valued_category_bounds_clip_styled_lines() {
    let spec = |scales: &str| {
        format!(
            r#"{{"type":"line","data":{{"labels":["a","b","c"],"datasets":[{{"data":[1,1,1],"pointRadius":0,"borderWidth":12,"borderCapStyle":"round"}}]}},"options":{{"scales":{{{scales}}}}}}}"#
        )
    };
    let bounded = clip_of_styled_lines(&spec(r#""x":{"min":"a","max":"c"}"#));
    let auto = clip_of_styled_lines(&spec(r#""y":{"min":0,"max":2}"#));
    let Some(_) = bounded[0] else {
        panic!("bounded styled lines must be clipped: {bounded:?}");
    };
    // The dataset clip is only emitted when something reaches past it: the unbounded
    // x sides let the caps through.
    assert!(auto.first().copied().flatten().is_none(), "{auto:?}");
    // Hidden y labels keep the plot width the same whatever the y bounds' label digits.
    let x_only = clip_of_styled_lines(&spec(
        r#""x":{"min":"a","max":"c"},"y":{"ticks":{"display":false}}"#,
    ));
    let y_bounded = clip_of_styled_lines(&spec(
        r#""x":{"min":"a","max":"c"},"y":{"min":0,"max":2,"ticks":{"display":false}}"#,
    ));
    assert!(x_only[0].is_some(), "{x_only:?}");
    assert_eq!(
        y_bounded[0].map(|clip| clip.2),
        x_only[0].map(|clip| clip.2)
    );
}

#[test]
fn horizontal_clip_sides_follow_chartjs_scale_ends() {
    // Chart.js `defaultClip` takes the y scale's start (min) for the bottom edge even on a
    // horizontal chart, where the first category is drawn at the top.
    let spec = |y: &str| {
        format!(
            r#"{{"type":"line","data":{{"labels":["a","b","c"],"datasets":[{{"data":[1,1,1],"pointRadius":0,"borderWidth":12,"borderCapStyle":"round"}}]}},"options":{{"indexAxis":"y","scales":{{"x":{{"min":0,"max":2}},"y":{y}}}}}}}"#
        )
    };
    let both = clip_of_styled_lines(&spec(r#"{"min":"a","max":"c"}"#))[0].unwrap();
    let min_only = clip_of_styled_lines(&spec(r#"{"min":"a"}"#))[0].unwrap();
    let max_only = clip_of_styled_lines(&spec(r#"{"max":"c"}"#))[0].unwrap();
    let bottom = |c: (f64, f64, f64, f64)| c.1 + c.3;
    // min set: the bottom stays closed, the top opens by the 6px overflow.
    assert!(
        (bottom(min_only) - bottom(both)).abs() < 1e-6,
        "{min_only:?} {both:?}"
    );
    assert!(
        (both.1 - min_only.1 - 6.0).abs() < 1e-6,
        "{min_only:?} {both:?}"
    );
    // max set: the top stays closed, the bottom opens.
    assert!((max_only.1 - both.1).abs() < 1e-6, "{max_only:?} {both:?}");
    assert!(
        (bottom(max_only) - bottom(both) - 6.0).abs() < 1e-6,
        "{max_only:?} {both:?}"
    );
    // The value axis (canvas x) is bounded on both sides.
    assert!((min_only.0 - both.0).abs() < 1e-6 && (min_only.2 - both.2).abs() < 1e-6);
}
