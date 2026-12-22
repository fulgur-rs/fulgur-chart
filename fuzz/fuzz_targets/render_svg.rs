//! Chart.js / Vega-Lite JSON -> IR -> SVG under the default input limits.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "common.rs"]
mod common;

fuzz_target!(|data: &[u8]| {
    if let Some(spec) = common::parse(data) {
        let _ = fulgur_chart::render::render_chart_with_limits(
            &spec,
            &fulgur_chart::guard::InputLimits::default(),
        );
    }
});
