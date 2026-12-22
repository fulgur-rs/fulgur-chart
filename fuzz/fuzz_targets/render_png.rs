//! Chart.js / Vega-Lite JSON -> IR -> PNG under the default input limits.
//! Layout runs at the spec's own size; only the raster is scaled down so its
//! long side is at most 640 px, which keeps each run fast enough to fuzz. The
//! fixed pixel-area hard stop still applies.
#![no_main]

use fulgur_chart::guard::InputLimits;
use libfuzzer_sys::fuzz_target;

#[path = "common.rs"]
mod common;

const MAX_RASTER_PX: f64 = 640.0;

fuzz_target!(|data: &[u8]| {
    if let Some(spec) = common::parse(data) {
        let long_side = spec.width.max(spec.height);
        let scale = if long_side.is_finite() && long_side > MAX_RASTER_PX {
            (MAX_RASTER_PX / long_side) as f32
        } else {
            1.0
        };
        let _ = fulgur_chart::raster_direct::render_chart_to_png_with_limits(
            &spec,
            scale,
            fulgur_chart::font::DEFAULT_FONT,
            &InputLimits::default(),
        );
    }
});
