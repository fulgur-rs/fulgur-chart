//! スタイル値経由の資源増幅を入力 guard が拒否することの回帰テスト。

use fulgur_chart::frontend::chartjs;
use fulgur_chart::guard::{InputLimits, validate_spec};

fn check(json: &str) -> Result<(), String> {
    let spec = chartjs::parse(json, false).expect("parse");
    validate_spec(&spec, &InputLimits::default())
}

#[test]
fn small_baseline_specs_still_pass() {
    check(r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
        "options":{"scales":{"x":{"border":{"dash":[4,2]},"grid":{"drawTicks":true,"tickLength":12}}},
        "plugins":{"legend":{"labels":{"font":{"family":"Noto Sans JP","weight":"bold"}}}}}}"#)
    .unwrap();
    check(r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"pointRadius":40}]}}"#)
        .unwrap();
}

// FCHART-23
#[test]
fn rejects_oversized_axis_border_dash() {
    let dash = vec!["1"; 65].join(",");
    let json = format!(
        r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[{{"data":[1]}}]}},
        "options":{{"scales":{{"x":{{"border":{{"dash":[{dash}]}}}}}}}}}}"#
    );
    let err = check(&json).unwrap_err();
    assert!(err.contains("border.dash"), "{err}");
}

// FCHART-18
#[test]
fn rejects_huge_tick_length() {
    let err = check(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]}]},
        "options":{"scales":{"y":{"grid":{"drawTicks":true,"tickLength":10000000}}}}}"#,
    )
    .unwrap_err();
    assert!(err.contains("tickLength"), "{err}");
}

// FCHART-14
#[test]
fn rejects_legend_font_amplified_by_entries() {
    let labels = vec!["\"\""; 10_000].join(",");
    let data = vec!["1"; 10_000].join(",");
    let family = "f".repeat(4_000);
    let json = format!(
        r#"{{"type":"pie","data":{{"labels":[{labels}],"datasets":[{{"data":[{data}]}}]}},
        "options":{{"plugins":{{"legend":{{"labels":{{"font":{{"family":"{family}"}}}}}}}}}}}}"#
    );
    let err = check(&json).unwrap_err();
    assert!(err.contains("legend label font"), "{err}");
}

#[test]
fn rejects_overlong_legend_font_string() {
    let family = "f".repeat(5_000);
    let json = format!(
        r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[{{"data":[1]}}]}},
        "options":{{"plugins":{{"legend":{{"labels":{{"font":{{"family":"{family}"}}}}}}}}}}}}"#
    );
    let err = check(&json).unwrap_err();
    assert!(err.contains("labels.font.family"), "{err}");
}

// FCHART-22
#[test]
fn rejects_huge_total_marker_area() {
    let labels = vec!["\"a\""; 2_000].join(",");
    let data = vec!["1"; 2_000].join(",");
    let json = format!(
        r#"{{"type":"line","width":8000,"height":8000,"data":{{"labels":[{labels}],
        "datasets":[{{"data":[{data}],"pointRadius":30000}}]}}}}"#
    );
    let err = check(&json).unwrap_err();
    assert!(err.contains("marker area"), "{err}");
}

// FCHART-54
#[test]
fn rejects_oversized_marker_radius_in_mixed_chart() {
    let err = check(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[
            {"type":"bar","data":[1]},
            {"type":"line","data":[1],"pointRadius":10000000,"pointStyle":"crossRot"}]},
        "options":{"plugins":{"decimation":{"enabled":true,"threshold":-1}}}}"#,
    )
    .unwrap_err();
    assert!(err.contains("pointRadius"), "{err}");
    let spec = chartjs::parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"type":"bar","data":[1]},{"type":"line","data":[1]}]}}"#,
        false,
    )
    .unwrap();
    assert!(matches!(spec.kind, fulgur_chart::ir::ChartKind::Mixed));
}

// FCHART-40
#[test]
fn rejects_color_arrays_far_larger_than_data() {
    let colors = vec!["\"#fff\""; 2_000_001].join(",");
    let json = format!(
        r#"{{"type":"scatter","data":{{"datasets":[{{"data":[{{"x":1,"y":1}}],"backgroundColor":[{colors}]}}]}}}}"#
    );
    let err = check(&json).unwrap_err();
    assert!(err.contains("color entries"), "{err}");
}
