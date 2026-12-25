//! Chart.js floating bars: a bar datum `[start, end]` (Chart.js `parseFloatBar`) keeps both
//! ends, its end on the value scale like any bar and its start as `Series::bar_start`.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::ChartSpec;

fn parse(json: &str) -> ChartSpec {
    chartjs::parse(json, true).unwrap_or_else(|error| panic!("{error}"))
}

/// `(start, end)` per category, `None` where the bar is not floating or has no end.
fn ranges(spec: &ChartSpec, series: usize) -> Vec<Option<(f64, f64)>> {
    let series = &spec.series[series];
    (0..series.values.len())
        .map(|index| {
            let end = series.values[index];
            series
                .bar_start(index)
                .filter(|_| !end.is_nan())
                .map(|start| (start, end))
        })
        .collect()
}

#[test]
fn array_data_keeps_min_as_start_unless_its_magnitude_is_larger() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a","b","c","d"],"datasets":[
          {"data":[[1,5],[6,2],[-5,2],[-1,-4]]}
        ]}}"#,
    );
    // Chart.js `parseFloatBar`: start = min, end = max, swapped when |min| > |max|.
    assert_eq!(
        ranges(&spec, 0),
        [
            Some((1.0, 5.0)),
            Some((2.0, 6.0)),
            Some((2.0, -5.0)),
            Some((-1.0, -4.0)),
        ]
    );
}

#[test]
fn numbers_and_ranges_mix_in_one_dataset() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a","b","c","d"],"datasets":[
          {"data":[3,[1,4],null,["2","7"]]}
        ]}}"#,
    );
    let series = &spec.series[0];
    assert_eq!(series.values[0], 3.0);
    assert_eq!(series.bar_start(0), None);
    assert_eq!(ranges(&spec, 0)[1], Some((1.0, 4.0)));
    assert!(series.values[2].is_nan());
    assert_eq!(ranges(&spec, 0)[3], Some((2.0, 7.0)));
}

#[test]
fn a_missing_end_counts_as_zero() {
    // `Math.min(null, x)` reads null as 0.
    let spec = parse(r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[[null,4]]}]}}"#);
    assert_eq!(ranges(&spec, 0), [Some((0.0, 4.0))]);
}

#[test]
fn object_data_with_array_values_float() {
    let spec = parse(
        r#"{"type":"bar","data":{"datasets":[
          {"data":[{"x":"a","y":[1,5]},{"x":"b","y":4}]},
          {"data":{"a":[2,3],"b":[0,1]}}
        ]}}"#,
    );
    assert_eq!(spec.categories, ["a", "b"]);
    assert_eq!(ranges(&spec, 0), [Some((1.0, 5.0)), None]);
    assert_eq!(spec.series[0].values[1], 4.0);
    assert_eq!(ranges(&spec, 1), [Some((2.0, 3.0)), Some((0.0, 1.0))]);
}

#[test]
fn horizontal_bars_float_along_x() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["Design","Build"],"datasets":[
          {"data":[{"y":"Design","x":[0,3]},{"y":"Build","x":[2,7]}]}
        ]},"options":{"indexAxis":"y"}}"#,
    );
    assert_eq!(ranges(&spec, 0), [Some((0.0, 3.0)), Some((2.0, 7.0))]);
}

#[test]
fn datalabels_print_a_range_like_javascript() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[[1,5],[6,2]]}]},
           "options":{"plugins":{"datalabels":{"display":true}}}}"#,
    );
    let texts = spec.series[0]
        .data_label
        .as_ref()
        .expect("datalabels style")
        .texts
        .to_vec();
    assert_eq!(texts, [Some("1,5".to_owned()), Some("6,2".to_owned())]);
}

#[test]
fn string_ranges_float_on_bars_but_stay_points_on_lines() {
    let bar = parse(
        r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[["2","7"],["1",3]]}]}}"#,
    );
    assert_eq!(ranges(&bar, 0), [Some((2.0, 7.0)), Some((1.0, 3.0))]);
    // A line reads `[x, y]` as a point (Chart.js `parseArrayData`): "b" names a category.
    let line =
        parse(r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[["b",7]]}]}}"#);
    assert!(line.series[0].values[0].is_nan());
    assert_eq!(line.series[0].values[1], 7.0);
    assert_eq!(line.series[0].bar_start(1), None);
}

#[test]
fn objects_after_an_array_have_no_value() {
    // The first datum picks primitive parsing; an object then parses as no number.
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[["1","4"],{"x":"b","y":7}]}]}}"#,
    );
    assert_eq!(ranges(&spec, 0)[0], Some((1.0, 4.0)));
    assert!(spec.series[0].values[1].is_nan());
}

#[test]
fn datalabels_keep_empty_array_items() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[["1","4",null,"L"],["2","5",null]]}]},
           "options":{"plugins":{"datalabels":{"display":true}}}}"#,
    );
    let texts = spec.series[0]
        .data_label
        .as_ref()
        .expect("datalabels style")
        .texts
        .to_vec();
    assert_eq!(texts, [Some("1,4,,L".to_owned()), Some("2,5,".to_owned())]);
}

#[test]
fn a_category_window_keeps_starts_with_their_ends() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[{"data":[[1,2],[3,4],[5,6]]}]},
           "options":{"scales":{"x":{"min":"b"}}}}"#,
    );
    assert_eq!(spec.categories, ["b", "c"]);
    assert_eq!(ranges(&spec, 0), [Some((3.0, 4.0)), Some((5.0, 6.0))]);
}
