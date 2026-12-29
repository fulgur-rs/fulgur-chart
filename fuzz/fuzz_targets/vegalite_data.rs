#![no_main]
//! The input is the response behind a `data.url`. Whatever `resolve_data` accepts must be
//! what `serde_json` reads, and must then parse without panicking.
use fulgur_chart::frontend::vegalite;
use fulgur_chart::frontend::vegalite::data::{DataLimits, DataResponse, resolve_data};
use libfuzzer_sys::fuzz_target;
use serde_json::{Value, json};

fuzz_target!(|data: &[u8]| {
    let resolve = |spec: Value| {
        let response = DataResponse {
            bytes: data.to_vec(),
            content_type: None,
        };
        let loaded = [("d".to_string(), response)].into();
        resolve_data(spec, loaded, &DataLimits::default())
    };
    let x = json!({"field": "a", "type": "nominal"});
    let y = json!({"field": "b", "type": "quantitative"});

    let bar = json!({"mark": "bar", "data": {"url": "d"}, "encoding": {"x": x, "y": y}});
    if let Ok(spec) = resolve(bar) {
        let text = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
        let expected: Value = serde_json::from_slice(text).expect("resolve_data accepted it");
        // Compare text: Value equality ignores key order.
        assert_eq!(spec["data"]["values"].to_string(), expected.to_string());
        let _ = vegalite::parse_value(spec, false);
    }

    let layers = json!({
        "data": {"url": "d", "format": {"property": "rows"}},
        "layer": [
            {"mark": "line", "encoding": {"x": x, "y": y}},
            {"mark": "geoshape", "data": {"url": "d"}}
        ]
    });
    if let Ok(spec) = resolve(layers) {
        let _ = vegalite::parse_value(spec, false);
    }

    if let Ok(spec) = resolve(json!({"mark": "geoshape", "data": {"url": "d"}})) {
        let _ = vegalite::parse_value(spec, false);
    }
});
