//! 公開 render API が CLI/bindings と同じ入力 guard を必ず適用することの回帰テスト（FCHART-15）。
#![cfg(feature = "default-font")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::guard::MAX_SANKEY_NODES;
use fulgur_chart::ir::ChartSpec;
use fulgur_chart::raster_direct::{render_chart_to_png, render_chart_to_webp};
use fulgur_chart::render::{render_chart_with_font, render_chart_with_limits};

fn huge_sankey_column() -> ChartSpec {
    let json = format!(
        r#"{{"type":"sankey","data":{{"datasets":[{{
            "data":[{{"from":"A","to":"B","flow":1}}],
            "column":{{"A":{}}}
        }}]}}}}"#,
        MAX_SANKEY_NODES * 1_000_000
    );
    chartjs::parse(&json, false).expect("parse")
}

fn oversized_canvas() -> ChartSpec {
    let mut spec = chartjs::parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]}]}}"#,
        false,
    )
    .expect("parse");
    spec.width = 1.0e9;
    spec
}

fn assert_all_render_apis_reject(spec: &ChartSpec) {
    let limits = fulgur_chart::guard::InputLimits::default();
    assert!(render_chart_with_limits(spec, &limits).is_err());
    assert!(render_chart_with_font(spec, DEFAULT_FONT).is_err());
    assert!(render_chart_to_png(spec, 1.0, DEFAULT_FONT).is_err());
    assert!(render_chart_to_webp(spec, 1.0, DEFAULT_FONT).is_err());
}

#[test]
fn render_apis_reject_huge_sankey_column_before_layout() {
    assert_all_render_apis_reject(&huge_sankey_column());
}

#[test]
fn render_apis_reject_out_of_range_dimensions() {
    assert_all_render_apis_reject(&oversized_canvas());
}
