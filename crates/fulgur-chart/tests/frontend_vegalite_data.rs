//! `data.url` support: listing the URLs of a spec and resolving loaded data into it.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::frontend::vegalite::data::{
    ContentError, DataError, DataLimits, DataResponse, LoadedData, data_requests, resolve_data,
};
use serde_json::{Value, json};

fn urls(spec: &Value) -> Vec<(String, String)> {
    data_requests(spec, &DataLimits::default())
        .unwrap()
        .into_iter()
        .map(|request| (request.url, request.path))
        .collect()
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(url, path)| (url.to_string(), path.to_string()))
        .collect()
}

fn loaded(entries: &[(&str, &str)]) -> LoadedData {
    entries
        .iter()
        .map(|(url, body)| {
            (
                url.to_string(),
                DataResponse {
                    bytes: body.as_bytes().to_vec(),
                    content_type: None,
                },
            )
        })
        .collect()
}

fn bar(data: Value) -> Value {
    json!({
        "mark": "bar",
        "data": data,
        "encoding": {
            "x": {"field": "a", "type": "nominal"},
            "y": {"field": "b", "type": "quantitative"}
        }
    })
}

/// Resolve a bar chart whose `data.url` returned `body`.
fn resolve_body(body: &str) -> Result<Value, DataError> {
    resolve_data(
        bar(json!({"url": "d.json"})),
        loaded(&[("d.json", body)]),
        &DataLimits::default(),
    )
}

fn content_error(body: &str) -> ContentError {
    match resolve_body(body).unwrap_err() {
        DataError::InvalidContent { path, reason } => {
            assert_eq!(path, "data.url");
            reason
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

fn exceeded(result: Result<Value, DataError>) -> &'static str {
    match result.unwrap_err() {
        DataError::LimitExceeded { limit, .. } => limit,
        other => panic!("unexpected error: {other:?}"),
    }
}

// --- listing ---

#[test]
fn lists_nothing_for_inline_specs() {
    for spec in [
        bar(json!({"values": []})),
        json!({"mark": "bar"}),
        json!({"data": null}),
        json!({"concat": [{"mark": "bar", "data": {"values": []}}]}),
        json!([1]),
        json!(null),
    ] {
        assert_eq!(urls(&spec), []);
    }
}

#[test]
fn lists_urls_in_document_order_once_each() {
    let spec = json!({
        "data": {"url": "root.json"},
        "vconcat": [
            {"layer": [
                {"mark": "line"},
                {"mark": "point", "data": {"url": "https://example.test/p.json?k=1"}}
            ]},
            {"hconcat": [
                {"mark": "bar", "data": {"url": "root.json"}},
                {"mark": "bar", "data": {"url": "other"}}
            ]}
        ]
    });
    assert_eq!(
        urls(&spec),
        pairs(&[
            ("root.json", "data.url"),
            (
                "https://example.test/p.json?k=1",
                "vconcat[0].layer[1].data.url"
            ),
            ("other", "vconcat[1].hconcat[1].data.url"),
        ])
    );
}

#[test]
fn lists_the_urls_of_repeated_and_concatenated_views() {
    let view = |url: &str| json!({"mark": "bar", "data": {"url": url}});
    let spec = json!({
        "repeat": {"row": ["a", "b"], "column": ["c"]},
        "spec": {"concat": [view("one.json"), {"repeat": ["d"], "spec": view("two.json")}]}
    });
    assert_eq!(
        urls(&spec),
        pairs(&[
            ("one.json", "spec.concat[0].data.url"),
            ("two.json", "spec.concat[1].spec.data.url"),
        ])
    );
}

#[test]
fn does_not_list_image_urls_or_urls_in_rows() {
    let spec = json!({
        "mark": "image",
        "data": {"values": [{"x": 1, "y": 1, "url": "https://example.test/a.png",
                             "data": {"url": "b.json"}}]},
        "encoding": {"url": {"value": "https://example.test/c.png"}}
    });
    assert_eq!(urls(&spec), []);
}

#[test]
fn refuses_ambiguous_or_malformed_data_definitions() {
    for data in [
        json!({"url": ""}),
        json!({"url": 1}),
        json!({"url": null}),
        json!({"url": "d.json", "values": []}),
        json!({"url": "d.json", "format": "json"}),
        json!({"url": "d.json", "format": {"type": 1}}),
        json!({"url": "d.json", "format": {"property": 1}}),
        json!({"url": "d.json", "format": {"parse": {"a": "number"}}}),
    ] {
        let error = data_requests(&bar(data.clone()), &DataLimits::default()).unwrap_err();
        assert!(
            matches!(&error, DataError::InvalidSpec { path, .. } if path.starts_with("data")),
            "{data}: {error:?}"
        );
    }
}

#[test]
fn leaves_the_format_of_inline_data_to_the_parser() {
    let spec = bar(json!({"values": [], "format": {"parse": {"a": "number"}}}));
    assert_eq!(urls(&spec), []);
}

#[test]
fn takes_the_format_from_the_definition_then_the_extension() {
    for data in [
        json!({"url": "d.json"}),
        json!({"url": "d.geojson"}),
        json!({"url": "d"}),
        json!({"url": "v1.2/rows"}),
        json!({"url": "rows?file=a.csv"}),
        json!({"url": "rows#a.csv"}),
        json!({"url": "d.csv", "format": {"type": "json"}}),
        json!({"url": "d.json", "format": null}),
    ] {
        assert_eq!(urls(&bar(data)).len(), 1);
    }
    for (data, expected) in [
        (json!({"url": "d.csv"}), "csv"),
        (json!({"url": "dir/d.TSV?v=1"}), "tsv"),
        (json!({"url": "d.topojson"}), "topojson"),
        (json!({"url": "d.json", "format": {"type": "csv"}}), "csv"),
        (
            json!({"url": "d.json", "format": {"type": "topojson", "feature": "f"}}),
            "topojson",
        ),
    ] {
        assert_eq!(
            data_requests(&bar(data), &DataLimits::default()),
            Err(DataError::UnsupportedFormat {
                path: "data.url".into(),
                format: expected.into()
            })
        );
    }
}

#[test]
fn asks_for_the_data_in_and_around_a_facet() {
    let view = json!({"layer": [{"mark": "bar"}, {"mark": "rule", "data": {"url": "b.json"}}]});
    let spec = json!({"data": {"url": "a.json"}, "facet": {"field": "g"}, "spec": view});
    let found: Vec<String> = urls(&spec).into_iter().map(|(url, _)| url).collect();
    assert_eq!(found, ["a.json", "b.json"]);
}

#[test]
fn facet_channels_count_the_data_twice() {
    let limits = DataLimits {
        max_rows: 3,
        ..DataLimits::default()
    };
    let rows = r#"[{"a": "p", "b": 1}, {"a": "q", "b": 2}]"#;
    let view = |channel: &str| {
        let mut view = bar(json!({"url": "d.json"}));
        view["encoding"][channel] = json!({"field": "a"});
        view
    };
    let resolve = |spec| resolve_data(spec, loaded(&[("d.json", rows)]), &limits);
    for channel in ["row", "column", "facet"] {
        let error = resolve(view(channel)).unwrap_err();
        assert!(
            matches!(
                error,
                DataError::LimitExceeded {
                    limit: "max_rows",
                    ..
                }
            ),
            "{error}"
        );
    }
    assert!(resolve(view("detail")).is_ok());
    // Vega-Lite drops them in a layer.
    assert!(resolve(json!({"layer": [view("row")]})).is_ok());
}

#[test]
fn limits_the_number_of_distinct_urls() {
    let limits = DataLimits {
        max_requests: 2,
        ..DataLimits::default()
    };
    let layer = |urls: &[&str]| {
        let views: Vec<Value> = urls
            .iter()
            .map(|url| json!({"mark": "bar", "data": {"url": url}}))
            .collect();
        json!({"layer": views})
    };
    assert_eq!(
        data_requests(&layer(&["a", "b", "a"]), &limits)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        data_requests(&layer(&["a", "b", "c"]), &limits),
        Err(DataError::LimitExceeded {
            path: "layer[2].data.url".into(),
            limit: "max_requests",
            max: 2
        })
    );
}

// --- resolving ---

#[test]
fn replaces_url_and_format_with_values() {
    let spec = bar(json!({
        "name": "kept", "url": "d.json", "format": {"type": "json", "property": "out.rows"}
    }));
    let resolved = resolve_data(
        spec,
        loaded(&[("d.json", r#"{"out": {"rows": [{"a": "p", "b": 1}]}}"#)]),
        &DataLimits::default(),
    )
    .unwrap();
    assert_eq!(
        resolved,
        bar(json!({"name": "kept", "values": [{"a": "p", "b": 1}]}))
    );
}

#[test]
fn returns_inline_specs_unchanged() {
    let spec = bar(json!({"values": [{"a": "p", "b": 1}], "format": {"type": "json"}}));
    assert_eq!(
        resolve_data(spec.clone(), LoadedData::new(), &DataLimits::default()),
        Ok(spec)
    );
}

#[test]
fn views_can_take_different_parts_of_one_response() {
    let view = |property: &str| json!({"mark": "bar", "data": {"url": "d.json", "format": {"property": property}}});
    let resolved = resolve_data(
        json!({"hconcat": [view("p"), view("q"), view("p")]}),
        loaded(&[("d.json", r#"{"p": [{"v": 1}], "q": [{"v": 2}]}"#)]),
        &DataLimits::default(),
    )
    .unwrap();
    let values: Vec<&Value> = (0..3)
        .map(|view| &resolved["hconcat"][view]["data"]["values"][0]["v"])
        .collect();
    assert_eq!(values, [&json!(1), &json!(2), &json!(1)]);
}

#[test]
fn decodes_like_serde_json() {
    let row = r#"{"z": 1, "a": -0.0, "m": 1e400, "z": 2, "big": 18446744073709551615,
        "huge": 123456789012345678901234567890, "neg": -9223372036854775808, "e": 1.5E+3,
        "u": "\u00e9\ud83d\ude00", "n": null, "t": [true, false, [], {}]}"#;
    // 1e400 is out of range for serde_json as well.
    let row = row.replace(r#""m": 1e400, "#, "");
    let body = format!("[{row}]");
    let expected: Value = serde_json::from_str(&body).unwrap();
    let resolved = resolve_body(&body).unwrap();
    let values = &resolved["data"]["values"];
    // Compare text: Value equality ignores key order.
    assert_eq!(values.to_string(), expected.to_string());
}

#[test]
fn ignores_a_byte_order_mark() {
    let resolved = resolve_body("\u{feff}[{\"a\": \"p\", \"b\": 1}]").unwrap();
    assert_eq!(resolved["data"]["values"], json!([{"a": "p", "b": 1}]));
}

#[test]
fn refuses_content_that_is_not_rows() {
    assert_eq!(
        content_error("[{\"a\": 1},\n  oops]"),
        ContentError::InvalidJson { line: 2, column: 3 }
    );
    for body in ["", "[{\"a\": 1}", "[] []", "<html></html>", "[1e400]"] {
        assert!(
            matches!(content_error(body), ContentError::InvalidJson { .. }),
            "{body}"
        );
    }
    for body in ["1", "\"text\"", "null", "true"] {
        assert_eq!(content_error(body), ContentError::NotRows);
    }
    assert_eq!(
        content_error(r#"[{"a": 1}, 2]"#),
        ContentError::RowNotObject { row: 1 }
    );
}

#[test]
fn refuses_invalid_utf8() {
    let mut data = loaded(&[("d.json", "")]);
    data.get_mut("d.json").unwrap().bytes = b"[{\"a\": \"\xff\"}]".to_vec();
    assert_eq!(
        resolve_data(bar(json!({"url": "d.json"})), data, &DataLimits::default()),
        Err(DataError::InvalidContent {
            path: "data.url".into(),
            reason: ContentError::InvalidUtf8
        })
    );
}

#[test]
fn refuses_a_property_that_names_nothing() {
    for property in ["missing", "rows.missing", "rows.0", "."] {
        assert_eq!(
            resolve_data(
                bar(json!({"url": "d.json", "format": {"property": property}})),
                loaded(&[("d.json", r#"{"rows": [{"a": 1}]}"#)]),
                &DataLimits::default()
            ),
            Err(DataError::InvalidContent {
                path: "data.url".into(),
                reason: ContentError::PropertyNotFound
            })
        );
    }
}

#[test]
fn requires_a_response_for_every_url() {
    let spec = json!({"layer": [
        {"mark": "bar", "data": {"url": "a"}},
        {"mark": "bar", "data": {"url": "b"}}
    ]});
    assert_eq!(
        resolve_data(spec, loaded(&[("a", "[]")]), &DataLimits::default()),
        Err(DataError::MissingResponse {
            path: "layer[1].data.url".into()
        })
    );
}

#[test]
fn refuses_content_types_that_are_not_json() {
    let resolve = |content_type: &str| {
        let mut data = loaded(&[("d", "[]")]);
        data.get_mut("d").unwrap().content_type = Some(content_type.into());
        resolve_data(bar(json!({"url": "d"})), data, &DataLimits::default())
    };
    for accepted in [
        "application/json",
        "Application/JSON; charset=utf-8",
        "application/geo+json",
        "text/plain",
        "application/octet-stream",
        "",
    ] {
        assert!(resolve(accepted).is_ok(), "{accepted}");
    }
    for refused in ["text/html; charset=utf-8", "text/csv", "image/svg+xml"] {
        assert_eq!(
            resolve(refused),
            Err(DataError::ContentTypeMismatch {
                path: "data.url".into()
            })
        );
    }
}

// --- limits ---

/// `[{"a": 1}, {"a": 1}]` has 5 JSON values, 2 rows, 20 bytes and nests 2 deep.
const TWO_ROWS: &str = r#"[{"a": 1}, {"a": 1}]"#;

fn resolve_two_rows(limits: &DataLimits) -> Result<Value, DataError> {
    resolve_data(bar(json!({"url": "d"})), loaded(&[("d", TWO_ROWS)]), limits)
}

#[test]
fn enforces_each_limit_at_its_boundary() {
    assert_eq!(TWO_ROWS.len(), 20);
    let exact = DataLimits {
        max_requests: 1,
        max_response_bytes: 20,
        max_total_bytes: 20,
        max_rows: 2,
        max_json_values: 5,
        max_json_depth: 2,
    };
    assert!(resolve_two_rows(&exact).is_ok());

    type Lower = fn(&mut DataLimits);
    let cases: [(&str, Lower); 5] = [
        ("max_response_bytes", |l| l.max_response_bytes -= 1),
        ("max_total_bytes", |l| l.max_total_bytes -= 1),
        ("max_rows", |l| l.max_rows -= 1),
        ("max_json_values", |l| l.max_json_values -= 1),
        ("max_json_depth", |l| l.max_json_depth -= 1),
    ];
    for (name, lower) in cases {
        let mut limits = exact.clone();
        lower(&mut limits);
        assert_eq!(exceeded(resolve_two_rows(&limits)), name);
    }
}

#[test]
fn totals_count_data_once_per_view_that_uses_it() {
    let own = json!({"layer": [
        {"mark": "bar", "data": {"url": "d"}},
        {"mark": "line", "data": {"url": "d"}}
    ]});
    let inherited = json!({"data": {"url": "d"}, "layer": [
        {"mark": "bar"},
        {"hconcat": [{"mark": "line"}, {"mark": "bar", "data": {"values": []}}]}
    ]});
    let repeated = |spec: Value| json!({"data": {"url": "d"}, "repeat": ["a", "b"], "spec": spec});
    let plain = repeated(json!({"mark": "bar"}));
    let null = repeated(json!({"mark": "bar", "data": null}));
    let inside = json!({"repeat": {"row": ["a", "b"]}, "spec": bar(json!({"url": "d"}))});
    for spec in [own, inherited, plain, null, inside] {
        let exact = DataLimits {
            max_response_bytes: 20,
            max_total_bytes: 40,
            max_rows: 4,
            max_json_values: 10,
            ..DataLimits::default()
        };
        let resolve =
            |limits: &DataLimits| resolve_data(spec.clone(), loaded(&[("d", TWO_ROWS)]), limits);
        assert!(resolve(&exact).is_ok());
        for (name, limits) in [
            (
                "max_total_bytes",
                DataLimits {
                    max_total_bytes: 39,
                    ..exact.clone()
                },
            ),
            (
                "max_rows",
                DataLimits {
                    max_rows: 3,
                    ..exact.clone()
                },
            ),
            (
                "max_json_values",
                DataLimits {
                    max_json_values: 9,
                    ..exact.clone()
                },
            ),
        ] {
            assert_eq!(exceeded(resolve(&limits)), name);
        }
    }
}

#[test]
fn totals_span_responses() {
    let spec = json!({"layer": [
        {"mark": "bar", "data": {"url": "a"}},
        {"mark": "line", "data": {"url": "b"}}
    ]});
    let limits = DataLimits {
        max_json_values: 9,
        ..DataLimits::default()
    };
    assert_eq!(
        resolve_data(spec, loaded(&[("a", TWO_ROWS), ("b", TWO_ROWS)]), &limits),
        Err(DataError::LimitExceeded {
            path: "layer[1].data.url".into(),
            limit: "max_json_values",
            max: 9
        })
    );
}

#[test]
fn deep_nesting_is_a_limit_error_whatever_the_limit() {
    let limits = DataLimits {
        max_json_depth: usize::MAX,
        ..DataLimits::default()
    };
    let nested = |depth: usize| {
        let body = "[".repeat(depth) + &"]".repeat(depth);
        resolve_data(bar(json!({"url": "d"})), loaded(&[("d", &body)]), &limits)
    };
    assert_eq!(
        nested(126),
        Err(DataError::InvalidContent {
            path: "data.url".into(),
            reason: ContentError::RowNotObject { row: 0 }
        })
    );
    assert_eq!(exceeded(nested(127)), "max_json_depth");
    assert_eq!(exceeded(nested(100_000)), "max_json_depth");
}

// --- messages ---

#[test]
fn messages_name_the_place_but_not_the_url_or_the_data() {
    let secret = "s3cret";
    let url = format!("https://example.test/{secret}");
    let run = |body: &str, content_type: Option<&str>, limits: &DataLimits| {
        let data = [(
            url.clone(),
            DataResponse {
                bytes: body.as_bytes().to_vec(),
                content_type: content_type.map(str::to_owned),
            },
        )];
        resolve_data(bar(json!({"url": url})), data.into(), limits)
            .unwrap_err()
            .to_string()
    };
    let limits = DataLimits::default();
    let small = DataLimits {
        max_response_bytes: 1,
        ..DataLimits::default()
    };
    let messages = [
        run(&format!("[{secret}]"), None, &limits),
        run(&format!("[\"{secret}\"]"), None, &limits),
        run(&format!("\"{secret}\""), None, &limits),
        run("[]", Some(&format!("text/{secret}")), &limits),
        run("[1]", None, &small),
        resolve_data(bar(json!({"url": url})), LoadedData::new(), &limits)
            .unwrap_err()
            .to_string(),
    ];
    for message in &messages {
        assert!(message.starts_with("data.url"), "{message}");
        assert!(!message.contains(secret), "{message}");
    }
    assert_eq!(
        messages[0],
        "data.url: the response is not valid JSON (line 1, column 2)"
    );
    assert_eq!(
        messages[4],
        "data.url: the data exceeds max_response_bytes (1)"
    );
}

// --- end to end ---

fn render_all(spec: Value, strict: bool) -> [Vec<u8>; 3] {
    let ir = vegalite::parse_value(spec, strict).unwrap();
    [
        fulgur_chart::render::render_chart(&ir).into_bytes(),
        fulgur_chart::raster_direct::render_chart_to_png(&ir, 1.0, DEFAULT_FONT).unwrap(),
        fulgur_chart::raster_direct::render_chart_to_webp(&ir, 1.0, DEFAULT_FONT).unwrap(),
    ]
}

/// The same chart with `rows` inline and behind a URL.
fn assert_same_output(spec: impl Fn(Value) -> Value, rows: Value) {
    let by_url = resolve_data(
        spec(json!({"url": "d.json", "format": {"type": "json"}})),
        loaded(&[("d.json", &rows.to_string())]),
        &DataLimits::default(),
    )
    .unwrap();
    let inline = spec(json!({"values": rows}));
    for strict in [false, true] {
        assert_eq!(
            render_all(by_url.clone(), strict),
            render_all(inline.clone(), strict)
        );
    }
}

#[test]
fn url_data_draws_the_same_bytes_as_inline_data() {
    let rows = json!([
        {"a": "p", "b": 1.5, "c": 2}, {"a": "q", "b": 4, "c": 1},
        {"a": "p", "b": 3, "c": 5}, {"a": "q", "b": 2.25, "c": 3}
    ]);
    let quantitative = |field: &str| json!({"field": field, "type": "quantitative"});
    let nominal = |field: &str| json!({"field": field, "type": "nominal"});
    for (mark, x, y, extra) in [
        ("bar", nominal("a"), quantitative("c"), None),
        ("line", nominal("a"), quantitative("b"), None),
        ("point", quantitative("b"), quantitative("c"), None),
        (
            "text",
            quantitative("b"),
            quantitative("c"),
            Some(("text", json!({"field": "a", "type": "nominal"}))),
        ),
        ("tick", quantitative("b"), nominal("a"), None),
        ("rule", quantitative("b"), quantitative("c"), None),
        ("boxplot", nominal("a"), quantitative("b"), None),
        (
            "bar",
            json!({"field": "b", "type": "quantitative", "bin": true}),
            json!({"aggregate": "count", "type": "quantitative"}),
            None,
        ),
    ] {
        assert_same_output(
            |data| {
                let mut spec = json!({"mark": mark, "data": data, "encoding": {"x": x, "y": y}});
                if let Some((channel, definition)) = &extra {
                    spec["encoding"][*channel] = definition.clone();
                }
                spec
            },
            rows.clone(),
        );
    }
}

#[test]
fn inherited_url_data_draws_the_same_bytes_as_inline_data() {
    assert_same_output(
        |data| {
            json!({"data": data, "hconcat": [
                {"layer": [
                    {"mark": "line", "encoding": {
                        "x": {"field": "a", "type": "nominal"},
                        "y": {"field": "b", "type": "quantitative"}}},
                    {"mark": "point", "encoding": {
                        "x": {"field": "a", "type": "nominal"},
                        "y": {"field": "b", "type": "quantitative"}}}
                ]},
                {"mark": "bar", "data": {"values": [{"c": "k", "d": 2}]}, "encoding": {
                    "x": {"field": "c", "type": "nominal"},
                    "y": {"field": "d", "type": "quantitative"}}}
            ]})
        },
        json!([{"a": 1, "b": 2}, {"a": 2, "b": 5}]),
    );
}

#[test]
fn resolved_geojson_parses_like_inline_geojson() {
    let feature = json!({"type": "Feature", "properties": {"name": "f"}, "geometry": {
        "type": "Polygon", "coordinates": [[[0, 0], [0, 10], [10, 10], [10, 0], [0, 0]]]}});
    for values in [
        json!([feature]),
        json!({"type": "FeatureCollection", "features": [feature]}),
    ] {
        let spec = |data: Value| json!({"mark": "geoshape", "data": data});
        let resolved = resolve_data(
            spec(json!({"url": "map.geojson"})),
            loaded(&[("map.geojson", &values.to_string())]),
            &DataLimits::default(),
        )
        .unwrap();
        assert_eq!(resolved, spec(json!({"values": values})));
        vegalite::parse_value(resolved, true).unwrap();
    }
}

#[test]
fn loaded_image_urls_pass_the_same_check_as_inline_ones() {
    let resolved = resolve_data(
        json!({"mark": {"type": "image", "width": 10, "height": 10}, "data": {"url": "d"}, "encoding": {
            "x": {"field": "x", "type": "quantitative"},
            "y": {"field": "y", "type": "quantitative"},
            "url": {"field": "u", "type": "nominal"}}}),
        loaded(&[("d", r#"[{"x": 1, "y": 1, "u": "file:///etc/passwd"}]"#)]),
        &DataLimits::default(),
    )
    .unwrap();
    let error = vegalite::parse_value(resolved, false).unwrap_err();
    assert!(error.contains("URL"), "{error}");
}

#[test]
fn parsing_still_refuses_unresolved_urls() {
    for spec in [
        bar(json!({"url": "d.json"})),
        json!({"layer": [bar(json!({"url": "d.json"}))]}),
    ] {
        let error = vegalite::parse_value(spec, false).unwrap_err();
        assert!(error.contains("url"), "{error}");
    }
}
