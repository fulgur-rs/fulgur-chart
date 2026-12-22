//! Chart.js / Vega-Lite JSON -> IR -> PNG under the default input limits,
//! except a smaller canvas so each run stays fast enough to fuzz. The fixed
//! pixel-area hard stop still applies.
#![no_main]

use fulgur_chart::guard::InputLimits;
use libfuzzer_sys::fuzz_target;

#[path = "common.rs"]
mod common;

fuzz_target!(|data: &[u8]| {
    if let Some(spec) = common::parse(data) {
        let limits = InputLimits {
            max_dimension_px: 640.0,
            ..InputLimits::default()
        };
        let _ = fulgur_chart::raster_direct::render_chart_to_png_with_limits(
            &spec,
            1.0,
            fulgur_chart::font::DEFAULT_FONT,
            &limits,
        );
    }
});
