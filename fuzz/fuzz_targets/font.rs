//! Untrusted font bytes: loading, family-name lookup, shaping and measuring.
#![no_main]

use fulgur_chart::text::{FontContext, TextMeasurer};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = fulgur_chart::font::family_name(data);
    if FontContext::new(data).is_ok() {
        let m = TextMeasurer::new(data).expect("FontContext accepted these bytes");
        for text in ["Sales 2026", "売上 ①", "fi ffl 1/2 \u{200d}", ""] {
            std::hint::black_box(m.width(text, 12.0));
            std::hint::black_box(m.shape(text, 31.5));
        }
    }
});
