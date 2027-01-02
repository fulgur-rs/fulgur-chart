//! Exercise the estimator on ordinary charts, independently of raster encoding.
//! Run with --show-output to see the percentage table, including passing cases.

use super::*;
use crate::frontend::chartjs;
use crate::guard::InputLimits;
use crate::ir::ChartSpec;
use crate::layout::{ChartSize, build_scene_checked_with_limits};
use crate::text::TextMeasurer;
use serde_json::json;

#[path = "../../../benches/cases.rs"]
mod cases;

const INK: Color = Color {
    r: 30,
    g: 80,
    b: 150,
    a: 1.0,
};

fn chart(spec: ChartSpec, scale: f32, face: &TextMeasurer<'_>) -> Work {
    let limits = InputLimits::default();
    crate::guard::validate_spec_before_layout(&spec, &limits, face).unwrap();
    crate::guard::validate_marker_radii(&spec).unwrap();
    let scene = build_scene_checked_with_limits(&spec, face, &limits).unwrap();
    let (w, h) = ChartSize {
        width: scene.width,
        height: scene.height,
    }
    .pixel_dimensions(scale);
    let miter = crate::layout::common::stroke_miter_limit(&spec) as f32;
    measure(&scene.items, w, h, scale, STAMP_MIN_RUN, miter)
}

// Pass the full geometry directly to the estimator. Layout may simplify a flat line.
fn line(count: usize, smooth: bool) -> Work {
    let points = (0..count)
        .map(|i| {
            let t = i as f64 / (count - 1) as f64;
            let y = if smooth {
                200.0 + 100.0 * (6.0 * t).sin()
            } else {
                200.0
            };
            (10.0 + 780.0 * t, y)
        })
        .collect();
    let path = Prim::Polyline {
        points,
        stroke: INK,
        stroke_width: 1.5,
    };
    measure(&[path], 800, 400, 1.0, STAMP_MIN_RUN, SVG_MITER_LIMIT)
}

fn treemap(count: usize) -> ChartSpec {
    let tree: Vec<_> = (0..count)
        .map(|i| json!({"name": i.to_string(), "value": 1}))
        .collect();
    chartjs::parse_value(
        json!({
            "type": "treemap", "width": 800, "height": 400,
            "data": {"datasets": [{
                "tree": tree, "key": "value", "groups": ["name"], "labels": {"display": true}
            }]}
        }),
        false,
    )
    .unwrap()
}

fn scatter() -> Work {
    let points: Vec<_> = (0..100_000)
        .map(|i| Prim::Circle {
            cx: 10.0 + (i % 1000) as f64 * 0.78,
            cy: 10.0 + (i / 1000) as f64 * 3.8,
            r: 3.0,
            fill: INK,
            stroke: INK,
            stroke_width: 1.5,
        })
        .collect();
    measure(&points, 800, 400, 1.0, STAMP_MIN_RUN, SVG_MITER_LIMIT)
}

fn shadow() -> Work {
    let item = Prim::Shadow(Box::new(crate::scene::Shadow {
        bounds: (20.0, 20.0, 220.0, 100.0),
        offset: (2.0, 2.0),
        blur: 4.0,
        color: INK,
        children: vec![Prim::Rect {
            x: 20.0,
            y: 20.0,
            w: 200.0,
            h: 80.0,
            fill: INK,
        }],
    }));
    measure(&[item], 800, 400, 1.0, STAMP_MIN_RUN, SVG_MITER_LIMIT)
}

#[test]
fn representative_scene_percentages() {
    let face = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
    let mut rows = Vec::new();
    for case in cases::all() {
        let spec = chartjs::parse(&case.json, false).unwrap();
        rows.push((case.name, chart(spec, 1.0, &face)));
    }
    let area = chartjs::parse_value(
        json!({
            "type": "line", "data": {"labels": ["Q1","Q2","Q3","Q4"], "datasets": [
                {"data":[30,75,130,210], "fill":true, "tension":0.3},
                {"data":[20,65,100,190], "borderDash":[5,5]}
            ]}
        }),
        false,
    )
    .unwrap();
    rows.extend([
        ("area_dashed", chart(area, 1.0, &face)),
        ("treemap_200_2x", chart(treemap(200), 2.0, &face)),
        ("treemap_600_2x", chart(treemap(600), 2.0, &face)),
        ("flat_20k", line(20_000, false)),
        ("flat_100k", line(100_000, false)),
        ("smooth_100k", line(100_000, true)),
        ("scatter_100k", scatter()),
        ("shadow", shadow()),
    ]);
    #[cfg(feature = "vegalite")]
    for (name, spec) in [
        (
            "facet",
            json!({
                "data":{"values":[{"team":"A","v":2},{"team":"B","v":3}]},
                "facet":{"column":{"field":"team","type":"nominal"}},
                "spec":{"mark":"bar","encoding":{"y":{"field":"v","type":"quantitative"}}}
            }),
        ),
        (
            "repeat",
            json!({
                "data":{"values":[{"x":1,"y":2},{"x":2,"y":3}]},
                "repeat":["x","y"],"spec":{"mark":"bar","encoding":{
                    "y":{"field":{"repeat":"repeat"},"type":"quantitative"}
                }}
            }),
        ),
    ] {
        let spec = crate::frontend::vegalite::parse_value(spec, false).unwrap();
        rows.push((name, chart(spec, 1.0, &face)));
    }

    let mut peaks = Work::default().percentages();
    print!("case");
    for (metric, _) in peaks {
        print!(",{metric}");
    }
    println!();
    for (name, work) in rows {
        print!("{name}");
        for ((metric, pct), (_, peak)) in work.percentages().into_iter().zip(&mut peaks) {
            print!(",{pct:.6}");
            assert!((0.0..=100.0).contains(&pct), "{name}: {metric} = {pct}%");
            *peak = peak.max(pct);
        }
        println!();
        assert!(work.prim_work > 0, "{name}: empty scene");
    }
    for (metric, peak) in peaks {
        assert!(peak > 0.0, "no fixture exercises {metric}");
    }
}
