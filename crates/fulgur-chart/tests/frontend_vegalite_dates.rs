//! The date forms a Vega-Lite temporal field takes, on every mark that reads one.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::render::render_chart;
use serde_json::{Value, json};

/// The same three instants (UTC) in every form the data may spell them.
fn spellings() -> Vec<(&'static str, [Value; 3])> {
    vec![
        (
            "slashes",
            [
                json!("2001/01/01"),
                json!("2001/01/14 21:55"),
                json!("2001/02/03 04:05:06"),
            ],
        ),
        (
            "month names",
            [
                json!("Jan 1 2001"),
                json!("14 January 2001, 9:55 PM"),
                json!("Sat, 03 Feb 2001 04:05:06 GMT"),
            ],
        ),
        (
            "month first",
            [
                json!("1/1/2001"),
                json!("01/14/2001 21:55"),
                json!("2/3/01 13:05:06 +0900"),
            ],
        ),
        (
            "epoch milliseconds",
            [
                json!(978_307_200_000_i64),
                json!(979_509_300_000.0),
                json!(981_173_106_000_i64),
            ],
        ),
        (
            "mixed",
            [
                json!("2001"),
                json!(979_509_300_000_i64),
                json!("2001/02/03 04:05:06"),
            ],
        ),
    ]
}

fn iso() -> [Value; 3] {
    [
        json!("2001-01-01"),
        json!("2001-01-14T21:55:00Z"),
        json!("2001-02-03T04:05:06Z"),
    ]
}

fn render(mark: &str, encoding: &Value, dates: &[Value; 3]) -> String {
    let [a, b, c] = dates;
    let spec = json!({
        "data": {"values": [
            {"t": a, "v": 1, "w": 2, "g": "p"}, {"t": a, "v": 3, "w": 5, "g": "q"},
            {"t": b, "v": 4, "w": 6, "g": "p"}, {"t": b, "v": 2, "w": 3, "g": "q"},
            {"t": c, "v": 6, "w": 7, "g": "p"}, {"t": c, "v": 5, "w": 8, "g": "q"},
        ]},
        "mark": mark,
        "encoding": encoding,
    })
    .to_string();
    for strict in [true, false] {
        vegalite::parse(&spec, strict).unwrap_or_else(|error| panic!("{spec}: {error}"));
    }
    render_chart(&vegalite::parse(&spec, true).unwrap())
}

#[test]
fn every_spelling_of_a_date_draws_the_same_chart() {
    let t = json!({"field": "t", "type": "temporal"});
    let month = json!({"field": "t", "type": "temporal", "timeUnit": "yearmonth"});
    let v = json!({"field": "v", "type": "quantitative"});
    let mean = json!({"field": "v", "type": "quantitative", "aggregate": "mean"});
    let g = json!({"field": "g", "type": "nominal"});
    let charts = [
        ("line", json!({"x": t, "y": v, "color": g})),
        ("line", json!({"x": t, "y": mean})),
        ("line", json!({"x": month, "y": mean})),
        ("area", json!({"x": t, "y": v, "color": g})),
        ("trail", json!({"x": t, "y": v, "color": g})),
        ("point", json!({"x": t, "y": v})),
        ("circle", json!({"x": v, "y": t})),
        ("tick", json!({"x": t, "y": g})),
        ("rule", json!({"x": t})),
        ("errorband", json!({"x": t, "y": v})),
        ("errorbar", json!({"x": t, "y": v})),
        (
            "text",
            json!({"x": v, "y": {"field": "w", "type": "quantitative"}, "text": t}),
        ),
        (
            "bar",
            json!({
                "x": {"field": "t", "type": "ordinal", "timeUnit": "month"},
                "y": mean,
            }),
        ),
    ];
    for (mark, encoding) in &charts {
        let expected = render(mark, encoding, &iso());
        for (name, dates) in spellings() {
            assert!(
                render(mark, encoding, &dates) == expected,
                "{mark} with {name} dates differs from ISO dates: {encoding}"
            );
        }
    }
}

#[test]
fn aggregates_group_different_spellings_of_one_instant() {
    for mark in ["point", "circle", "square", "line"] {
        let render = |second: Value| {
            let spec = json!({
                "data": {"values": [
                    {"t": "2001-01-01", "v": 1}, {"t": second, "v": 3},
                    {"t": "2001-01-14", "v": 5},
                ]},
                "mark": mark,
                "encoding": {
                    "x": {"field": "t", "type": "temporal"},
                    "y": {"field": "v", "type": "quantitative", "aggregate": "mean"},
                },
            });
            render_chart(&vegalite::parse(&spec.to_string(), true).unwrap())
        };
        let expected = render(json!("2001-01-01"));
        for second in [json!("2001/1/1"), json!(978_307_200_000_i64)] {
            assert!(render(second.clone()) == expected, "{mark} {second}");
        }
    }
}

/// The stack order of a temporal color: numbers are epoch milliseconds, strings are dates.
#[test]
fn temporal_colors_stack_by_date_whatever_the_spelling() {
    let stack = |first: Value, second: Value| {
        let spec = json!({
            "data": {"values": [
                {"k": "a", "v": 1, "t": first}, {"k": "a", "v": 2, "t": second},
            ]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "k", "type": "nominal"},
                "y": {"field": "v", "type": "quantitative"},
                "color": {"field": "t", "type": "temporal"},
                "order": {"field": "t"},
            },
        });
        let spec = vegalite::parse(&spec.to_string(), true).unwrap();
        spec.series
            .iter()
            .map(|series| series.name.clone())
            .collect::<Vec<_>>()
    };
    // "Feb" sorts before "Jan" as text; 2001 ms is long before 1999 the year.
    assert_eq!(
        stack(json!("Feb 1 2000"), json!("Jan 1 2000")),
        ["946684800000", "949363200000"]
    );
    assert_eq!(stack(json!("1999"), json!(2001)), ["2001", "915148800000"]);
}

#[test]
fn a_string_that_is_no_date_is_an_error_on_every_mark() {
    let encoding = json!({
        "x": {"field": "t", "type": "temporal"},
        "y": {"field": "v", "type": "quantitative"},
    });
    for mark in [
        "line",
        "area",
        "point",
        "tick",
        "rule",
        "errorbar",
        "errorband",
    ] {
        for (value, expected) in [
            (json!("31/12/2001"), "contains an invalid date"),
            (json!(8.7e15), "outside the supported date range"),
            (json!(true), "must be a date string or epoch milliseconds"),
        ] {
            let spec = json!({
                "data": {"values": [{"t": value, "v": 1}, {"t": value, "v": 2}]},
                "mark": mark,
                "encoding": encoding,
            });
            let error = vegalite::parse(&spec.to_string(), false).unwrap_err();
            assert!(error.contains(expected), "{mark} {value}: {error}");
        }
    }
}
