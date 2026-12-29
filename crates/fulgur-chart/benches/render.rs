//! E2E render-speed benchmarks (report-only; never gates CI).
//! Times JSON -> SVG and JSON -> PNG for each representative case.
use std::hint::black_box;
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};

use fulgur_chart::frontend::chartjs;
#[cfg(feature = "vegalite")]
use fulgur_chart::frontend::vegalite;
use fulgur_chart::raster_direct::render_chart_to_png_default;
use fulgur_chart::render::render_chart;

#[path = "cases.rs"]
mod cases;

fn bench_e2e(c: &mut Criterion) {
    let cases = cases::all();

    let mut svg = c.benchmark_group("e2e_svg");
    // Keep CI wall-clock bounded; this bench is informational, not a gate.
    svg.sample_size(20).measurement_time(Duration::from_secs(3));
    for case in &cases {
        svg.bench_function(case.name, |b| {
            b.iter(|| {
                let spec = chartjs::parse(black_box(&case.json), false).unwrap();
                black_box(render_chart(&spec));
            });
        });
    }
    svg.finish();

    let mut png = c.benchmark_group("e2e_png");
    png.sample_size(20).measurement_time(Duration::from_secs(3));
    for case in &cases {
        png.bench_function(case.name, |b| {
            b.iter(|| {
                let spec = chartjs::parse(black_box(&case.json), false).unwrap();
                black_box(render_chart_to_png_default(&spec, 1.0).unwrap());
            });
        });
    }
    png.finish();
}

fn bench_frontend(c: &mut Criterion) {
    let cases = cases::all();
    let mut group = c.benchmark_group("frontend");
    group
        .sample_size(20)
        .measurement_time(Duration::from_secs(3));
    for case in &cases {
        for strict in [false, true] {
            let name = format!("{}/{}", case.name, if strict { "strict" } else { "normal" });
            group.bench_function(name, |b| {
                b.iter(|| {
                    black_box(
                        fulgur_chart::frontend::parse_with_error_kind(
                            black_box(&case.json),
                            "chartjs",
                            strict,
                        )
                        .unwrap(),
                    );
                })
            });
        }
    }
    group.finish();
}

#[cfg(feature = "vegalite")]
/// Wide shared data is representative of gallery layers that read only two columns.
fn vegalite_wide_layer() -> String {
    let rows: Vec<_> = (0..3_201)
        .map(|i| {
            let genre = ["Action", "Comedy", "Drama", "Sci-Fi"][i % 4];
            serde_json::json!({
                "Major Genre": genre,
                "IMDB Rating": (i % 91) as f64 / 10.0,
                "unused_01": i,
                "unused_02": "an unencoded field",
                "unused_03": i + 1,
                "unused_04": "another unencoded field",
                "unused_05": i + 2,
                "unused_06": "a third unencoded field",
                "unused_07": i + 3,
                "unused_08": "a fourth unencoded field",
                "unused_09": i + 4,
                "unused_10": "a fifth unencoded field",
                "unused_11": i + 5,
                "unused_12": "a sixth unencoded field"
            })
        })
        .collect();
    serde_json::json!({
        "data": {"values": rows},
        "width": 200,
        "height": {"step": 16},
        "encoding": {"y": {"field": "Major Genre", "type": "nominal", "axis": null}},
        "layer": [
            {"mark": {"type": "bar", "color": "#ddd"}, "encoding": {
                "x": {"field": "IMDB Rating", "aggregate": "mean", "scale": {"domain": [0, 10]}}
            }},
            {"mark": {"type": "text", "align": "left", "x": 5}, "encoding": {
                "text": {"field": "Major Genre"}, "detail": {"aggregate": "count"}
            }}
        ]
    })
    .to_string()
}

#[cfg(feature = "vegalite")]
fn bench_vegalite_wide(c: &mut Criterion) {
    let json = vegalite_wide_layer();
    let mut group = c.benchmark_group("vegalite_wide");
    group
        .sample_size(20)
        .measurement_time(Duration::from_secs(3));
    group.bench_function("layer_labels_svg", |b| {
        b.iter(|| {
            let spec = vegalite::parse(black_box(&json), false).unwrap();
            black_box(render_chart(&spec));
        });
    });
    group.bench_function("layer_labels_frontend", |b| {
        b.iter(|| black_box(vegalite::parse(black_box(&json), false).unwrap()));
    });
    group.bench_function("json_value", |b| {
        b.iter(|| black_box(serde_json::from_str::<serde_json::Value>(&json).unwrap()));
    });
    group.finish();
}

#[cfg(feature = "vegalite")]
criterion_group!(benches, bench_e2e, bench_frontend, bench_vegalite_wide);
#[cfg(not(feature = "vegalite"))]
criterion_group!(benches, bench_e2e, bench_frontend);
criterion_main!(benches);
