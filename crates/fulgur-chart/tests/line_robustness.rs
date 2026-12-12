//! 折れ線描画の panic / 計算量回帰テスト。
#![cfg(feature = "default-font")]

use fulgur_chart::frontend::chartjs;
use fulgur_chart::guard::{InputLimits, validate_spec};
use fulgur_chart::render::render_chart;

fn render_validated(json: &str) -> String {
    let spec = chartjs::parse(json, false).expect("parse");
    validate_spec(&spec, &InputLimits::default()).expect("valid");
    render_chart(&spec)
}

// FCHART-47
#[test]
fn tiny_canvas_with_tension_does_not_panic() {
    for kind in ["line", "bar"] {
        let datasets = if kind == "bar" {
            r#"[{"type":"bar","data":[1,2]},{"type":"line","data":[1,2],"tension":0.4}]"#
        } else {
            r#"[{"data":[1,2],"tension":0.4}]"#
        };
        for height in [1, 10, 37] {
            let json = format!(
                r#"{{"type":"{kind}","height":{height},"data":{{"labels":["a","b"],"datasets":{datasets}}}}}"#
            );
            assert!(render_validated(&json).starts_with("<svg"));
        }
    }
}

// FCHART-13: 空の spanGaps + fill:"stack" dataset を大量に並べても、span-gap target の
// 計算は描画全体で系列ごとに高々 1 回で済む(以前は source ごとに全先行系列を再計算)。
#[test]
fn many_empty_stack_fill_datasets_render_quickly() {
    let labels = vec!["\"a\""; 1_000].join(",");
    let datasets = vec![r#"{"data":[],"spanGaps":true,"fill":"stack"}"#; 1_000].join(",");
    let json =
        format!(r#"{{"type":"line","data":{{"labels":[{labels}],"datasets":[{datasets}]}}}}"#);
    let started = std::time::Instant::now();
    assert!(render_validated(&json).starts_with("<svg"));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "took {:?}",
        started.elapsed()
    );
}

// FCHART-13: span-gap 補間を共有キャッシュにしても stack fill の結果は変わらない。
#[test]
fn shared_span_gap_cache_keeps_stack_fill_output() {
    let json = r#"{"type":"line","data":{"labels":["a","b","c","d"],"datasets":[
        {"data":[1,null,3,4],"spanGaps":true},
        {"data":[2,3,null,5],"spanGaps":true,"fill":"stack"},
        {"data":[3,4,5,6],"fill":"stack"}]}}"#;
    let first = render_validated(json);
    assert!(first.contains("<path"));
    assert_eq!(first, render_validated(json));
}
