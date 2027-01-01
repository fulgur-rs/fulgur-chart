//! Vega-Lite aggregate operators beyond the basics, and aggregation on horizontal and
//! grouped bars.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;

const DATA: &str = r#"{"values":[
  {"a":"p","g":"u","b":1,"w":3},{"a":"p","g":"v","b":3,"w":1},
  {"a":"p","g":"u","b":5,"w":2},{"a":"q","g":"u","b":4,"w":7},
  {"a":"q","g":"v","b":2,"w":9}]}"#;

fn parse(encoding: &str) -> ChartSpec {
    let json = format!(r#"{{"mark":"bar","data":{DATA},"encoding":{encoding}}}"#);
    let lenient = vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn values(spec: &ChartSpec) -> Vec<Vec<f64>> {
    spec.series
        .iter()
        .map(|series| series.values.clone())
        .collect()
}

#[test]
fn horizontal_bars_aggregate_their_x_measure() {
    let spec = parse(
        r#"{"y":{"field":"a","type":"nominal"},
            "x":{"field":"b","aggregate":"mean","type":"quantitative"}}"#,
    );
    assert_eq!(spec.categories, ["p", "q"]);
    assert_eq!(values(&spec), [[3.0, 3.0]]);
    let count = parse(r#"{"y":{"field":"a","type":"nominal"},"x":{"aggregate":"count"}}"#);
    assert_eq!(values(&count), [[3.0, 2.0]]);
}

#[test]
fn grouped_bars_aggregate_per_offset() {
    let spec = parse(
        r#"{"x":{"field":"a","type":"nominal"},"xOffset":{"field":"g"},
            "color":{"field":"g"},"y":{"field":"b","aggregate":"sum","type":"quantitative"}}"#,
    );
    assert_eq!(values(&spec), [[6.0, 4.0], [3.0, 2.0]]);
}

#[test]
fn argmax_stderr_and_product() {
    // p: w max 3 at b=1; q: w max 9 at b=2.
    let argmax = parse(
        r#"{"x":{"field":"a","type":"nominal"},
            "y":{"field":"b","aggregate":{"argmax":"w"},"type":"quantitative"}}"#,
    );
    assert_eq!(values(&argmax), [[1.0, 2.0]]);
    let product =
        parse(r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","aggregate":"product"}}"#);
    assert_eq!(values(&product), [[15.0, 8.0]]);
    let stderr =
        parse(r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","aggregate":"stderr"}}"#);
    // p: sample variance of 1,3,5 is 4 -> sqrt(4/3); q: variance of 4,2 is 2 -> 1.
    let [p, q] = values(&stderr)[0][..] else {
        panic!("two categories")
    };
    assert!((p - (4.0_f64 / 3.0).sqrt()).abs() < 1e-12 && (q - 1.0).abs() < 1e-12);
}

#[test]
fn confidence_interval_bounds_bracket_the_mean() {
    let bound = |op: &str| {
        values(&parse(&format!(
            r#"{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","aggregate":"{op}"}}}}"#
        )))[0]
            .clone()
    };
    let (lower, upper) = (bound("ci0"), bound("ci1"));
    // Means: p = 3, q = 3; every resample mean lies within the group's range.
    assert!(lower[0] >= 1.0 && lower[0] <= 3.0 && upper[0] >= 3.0 && upper[0] <= 5.0);
    assert!(lower[1] >= 2.0 && lower[1] <= 3.0 && upper[1] >= 3.0 && upper[1] <= 4.0);
    assert_eq!(bound("ci0"), lower, "bootstrap is reproducible");
}

#[test]
fn typed_schema_accepts_new_operators_and_horizontal_aggregates() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    for encoding in [
        r#"{"x":{"field":"a"},"y":{"field":"b","aggregate":{"argmin":"w"}}}"#,
        r#"{"x":{"field":"a"},"y":{"field":"b","aggregate":"ci1"}}"#,
        r#"{"y":{"field":"a","type":"nominal"},"x":{"field":"b","aggregate":"stderr"}}"#,
        r#"{"y":{"field":"a","type":"nominal"},"x":{"aggregate":"count"}}"#,
    ] {
        let json = format!(r#"{{"mark":"bar","data":{DATA},"encoding":{encoding}}}"#);
        let typed: VegaLiteSpec =
            serde_json::from_str(&json).unwrap_or_else(|error| panic!("{encoding}: {error}"));
        let expected: serde_json::Value = serde_json::from_str(encoding).unwrap();
        assert_eq!(serde_json::to_value(&typed).unwrap()["encoding"], expected);
    }
    let bad = format!(
        r#"{{"mark":"bar","data":{DATA},"encoding":{{"x":{{"field":"a"}},
          "y":{{"field":"b","aggregate":{{"argmedian":"w"}}}}}}}}"#
    );
    assert!(serde_json::from_str::<VegaLiteSpec>(&bad).is_err());
}
