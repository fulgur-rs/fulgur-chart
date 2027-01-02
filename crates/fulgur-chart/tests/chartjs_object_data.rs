//! Chart.js object data on bar / line charts: point objects, `parsing` keys and object
//! `data`, laid out by the categories they name (Chart.js `parseObjectData`).

use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::ChartSpec;

fn parse(json: &str) -> ChartSpec {
    chartjs::parse(json, true).unwrap_or_else(|error| panic!("{error}"))
}

/// Values with NaN written as `None`, so they compare.
fn values(spec: &ChartSpec, series: usize) -> Vec<Option<f64>> {
    spec.series[series]
        .values
        .iter()
        .map(|value| (!value.is_nan()).then_some(*value))
        .collect()
}

fn lenient(json: &str) -> ChartSpec {
    chartjs::parse(json, false).unwrap_or_else(|error| panic!("{error}"))
}

fn absent(spec: &ChartSpec, series: usize) -> Vec<bool> {
    spec.series[series]
        .line_style
        .as_ref()
        .map(|style| style.absent_categories.clone())
        .unwrap_or_default()
}

#[test]
fn point_objects_add_labels_in_dataset_order_and_mark_absent_categories() {
    let spec = parse(
        r#"{"type":"line","data":{"datasets":[
          {"label":"A","data":[{"x":"Jan","y":10},{"x":"Mar","y":20}]},
          {"label":"B","data":[{"x":"Feb","y":5},{"x":"Jan","y":7}]}
        ]}}"#,
    );
    assert_eq!(spec.categories, ["Jan", "Mar", "Feb"]);
    assert_eq!(values(&spec, 0), [Some(10.0), Some(20.0), None]);
    assert_eq!(absent(&spec, 0), [false, false, true]);
    // B visits Feb before Jan: Chart.js joins its points in data order.
    assert_eq!(values(&spec, 1), [Some(5.0), Some(7.0)]);
    assert_eq!(spec.series[1].row_categories(), Some(&[2, 0][..]));
}

#[test]
fn explicit_null_values_stay_gaps() {
    let spec = parse(
        r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
          {"data":[{"x":"a","y":1},{"x":"b","y":null},{"x":"c","y":3}]}
        ]}}"#,
    );
    assert_eq!(values(&spec, 0), [Some(1.0), None, Some(3.0)]);
    assert!(absent(&spec, 0).is_empty());
}

#[test]
fn object_data_keys_become_categories_in_javascript_key_order() {
    let spec = parse(r#"{"type":"bar","data":{"datasets":[{"data":{"2":5,"b":3,"1":4}}]}}"#);
    assert_eq!(spec.categories, ["1", "2", "b"]);
    assert_eq!(values(&spec, 0), [Some(4.0), Some(5.0), Some(3.0)]);
}

#[test]
fn parsing_keys_read_nested_fields_and_merge_with_chart_keys() {
    let spec = parse(
        r#"{"type":"line","data":{"datasets":[
          {"data":[{"m":"Jan","v":{"net":100},"c":50},{"m":"Feb","v":{"net":null},"c":55}],
           "parsing":{"yAxisKey":"v.net"}},
          {"data":[{"m":"Jan","c":50},{"m":"Feb","c":55}],"parsing":{"yAxisKey":"c"}}
        ]},"options":{"parsing":{"xAxisKey":"m"}}}"#,
    );
    assert_eq!(spec.categories, ["Jan", "Feb"]);
    assert_eq!(values(&spec, 0), [Some(100.0), None]);
    assert_eq!(values(&spec, 1), [Some(50.0), Some(55.0)]);
}

#[test]
fn horizontal_charts_read_the_category_from_y() {
    let spec = parse(
        r#"{"type":"bar","options":{"indexAxis":"y"},"data":{"datasets":[
          {"data":[{"y":"Jan","x":10},{"y":"Feb","x":-5}]},
          {"data":{"Feb":7,"Apr":3}}
        ]}}"#,
    );
    assert_eq!(spec.categories, ["Jan", "Feb", "Apr"]);
    assert_eq!(values(&spec, 0), [Some(10.0), Some(-5.0), None]);
    assert_eq!(values(&spec, 1), [None, Some(7.0), Some(3.0)]);
}

#[test]
fn per_datum_colors_follow_their_categories() {
    let spec = parse(
        r##"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
          {"data":[{"x":"c","y":3},{"x":"a","y":5}],"backgroundColor":["#ff0000","#00ff00"]}
        ]}}"##,
    );
    let series = &spec.series[0];
    // The legend keeps the first color; each bar keeps its datum's color.
    assert_eq!((series.fill_at(0).r, series.fill_at(0).g), (255, 0));
    assert_eq!(
        (series.point_fill_at(0).r, series.point_fill_at(0).g),
        (0, 255)
    );
    assert_eq!(
        (series.point_fill_at(2).r, series.point_fill_at(2).g),
        (255, 0)
    );
}

#[test]
fn data_labels_show_the_original_datum_like_the_plugin() {
    let spec = parse(
        r#"{"type":"bar","options":{"plugins":{"datalabels":{"display":true}}},"data":{"datasets":[
          {"data":{"2":5,"b":3,"1":4}},
          {"data":[{"x":"b","y":2,"label":"hi"},{"x":"1","y":6}]},
          {"data":[{"k":"b","v":{"n":1}}],"parsing":{"xAxisKey":"k","yAxisKey":"v.n"}}
        ]}}"#,
    );
    let texts = |series: usize| {
        spec.series[series]
            .data_label
            .as_ref()
            .unwrap()
            .texts
            .clone()
    };
    // The plugin reads `data[index]` of an object `data` by key: the datum at index 1
    // (category "2") shows `data["1"]`.
    assert_eq!(texts(0), [None, Some("4".to_owned()), Some("5".to_owned())]);
    assert_eq!(
        texts(1),
        [Some("x: 1, y: 6".to_owned()), None, Some("hi".to_owned())]
    );
    assert_eq!(
        texts(2),
        [None, None, Some("k: b, v: [object Object]".to_owned())]
    );
}

#[test]
fn a_label_added_later_is_unknown_to_earlier_primitive_datasets() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[
          {"type":"line","data":[1,2]},
          {"data":[{"x":"b","y":3}]},
          {"type":"line","data":[4,5]}
        ]}}"#,
    );
    assert_eq!(spec.categories, ["a", "b"]);
    assert_eq!(values(&spec, 0), [Some(1.0), None]);
    assert_eq!(values(&spec, 2), [Some(4.0), Some(5.0)]);
}

#[test]
fn strict_mode_checks_parsing_options() {
    let with = |parsing: &str| {
        format!(
            r#"{{"type":"line","data":{{"datasets":[{{"data":[{{"k":"a","v":1}}],"parsing":{parsing}}}]}}}}"#
        )
    };
    assert!(chartjs::parse(&with(r#"{"xAxisKey":"k","yAxisKey":"v"}"#), true).is_ok());
    assert!(chartjs::parse(&with("true"), true).is_err()); // `k` / `v` are unknown point keys
    assert!(chartjs::parse(&with(r#"{"xAxisKey":1}"#), true).is_err());
    assert!(chartjs::parse(&with(r#"{"key":"v"}"#), true).is_err());
    assert!(chartjs::parse(&with("false"), true).is_err());
    assert!(chartjs::parse(&with("false"), false).is_ok());
    assert!(chartjs::parse(&with("3"), true).is_err());
}

#[test]
fn object_data_on_a_labelled_time_index_scale_is_still_rejected() {
    let json = r#"{"type":"line","options":{"scales":{"x":{"type":"time"}}},
      "data":{"labels":["2024-01-01"],"datasets":[{"data":[{"x":"2024-01-01T00:00:00Z","y":1}]}]}}"#;
    assert!(chartjs::parse(json, false).is_err());
    let unlabelled = json.replace(r#""labels":["2024-01-01"],"#, "");
    assert!(chartjs::parse(&unlabelled, true).is_ok());
}

#[test]
fn a_null_datum_among_point_objects_is_rejected() {
    let json = r#"{"type":"bar","data":{"datasets":[{"data":[{"x":"a","y":1},null]}]}}"#;
    assert!(chartjs::parse(json, false).is_err());
}

#[test]
fn numeric_strings_read_like_a_linear_scale() {
    let spec = parse(
        r#"{"type":"bar","data":{"datasets":[
          {"data":[{"x":"a","y":" 12 "},{"x":"b","y":"0x10"},{"x":"c","y":"abc"},{"x":"d","y":""}]}
        ]}}"#,
    );
    assert_eq!(values(&spec, 0), [Some(12.0), Some(16.0), None, Some(0.0)]);
}

#[test]
fn an_index_window_moves_the_absent_categories_with_the_values() {
    let spec = parse(
        r#"{"type":"line","options":{"scales":{"x":{"min":"b"}}},
          "data":{"labels":["a","b","c","d"],"datasets":[
          {"data":[{"x":"b","y":1},{"x":"d","y":3}]}
        ]}}"#,
    );
    assert_eq!(values(&spec, 0), [Some(1.0), None, Some(3.0)]);
    assert_eq!(absent(&spec, 0), [false, true, false]);
}

#[test]
fn index_values_javascript_cannot_read_as_numbers_have_no_position() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
          {"data":[{"x":{"name":"a"},"y":100},{"x":["z"],"y":5},{"x":true,"y":7}]}
        ]}}"#,
    );
    // `true` reads as a number, so it takes its data index; the others draw nothing.
    assert_eq!(values(&spec, 0), [None, None, Some(7.0)]);
}

#[test]
fn explicit_default_parsing_keys_keep_every_field_in_label_texts() {
    let spec = lenient(
        r#"{"type":"line","options":{"plugins":{"datalabels":{"display":true}}},"data":{"datasets":[
          {"data":[{"x":"Jan","y":10,"note":"units"}],"parsing":{"xAxisKey":"x","yAxisKey":"y"}}
        ]}}"#,
    );
    let label = spec.series[0].data_label.as_ref().unwrap();
    assert_eq!(label.texts, [Some("x: Jan, y: 10, note: units".to_owned())]);
    assert_eq!(values(&spec, 0), [Some(10.0)]);
}

#[test]
fn the_schema_accepts_keyed_objects_read_through_parsing_keys() {
    let json = r#"{"type":"bar","data":{"datasets":[
      {"data":{"Jan":{"n":5}},"parsing":{"yAxisKey":"y.n"}}
    ]}}"#;
    serde_json::from_str::<fulgur_chart::schema::chartjs::ChartJsSpec>(json).unwrap();
    assert_eq!(values(&parse(json), 0), [Some(5.0)]);
}

#[test]
fn labelled_points_under_default_keys_show_the_original_datum() {
    let json = r#"{"type":"bar","options":{"plugins":{"datalabels":{}}},"data":{"datasets":[
      {"data":[{"y":2,"x":"a","r":null},{"x":"b","y":3,"note":"n"}]}
    ]}}"#;
    let spec = chartjs::parse(json, false).unwrap();
    let label = spec.series[0].data_label.as_ref().unwrap();
    assert_eq!(
        label.texts,
        [
            Some("y: 2, x: a, r: null".to_owned()),
            Some("x: b, y: 3, note: n".to_owned())
        ]
    );
}

#[test]
fn escaped_parsing_keys_are_read() {
    let spec = parse(
        r#"{"type":"bar","data":{"datasets":[
          {"data":[{"k":"a","v":1}],"\u0070arsing":{"xAxisKey":"k","yAxisKey":"v"}}
        ]}}"#,
    );
    assert_eq!(spec.categories, ["a"]);
    assert_eq!(values(&spec, 0), [Some(1.0)]);
}

#[test]
fn strict_mode_checks_point_keys_against_the_resolved_keys() {
    // `parsing: true` on the dataset hides the chart's keys: the defaults apply.
    let json = r#"{"type":"bar","options":{"parsing":{"xAxisKey":"k"}},"data":{"datasets":[
      {"parsing":true,"data":[{"x":"a","y":1,"yy":2}]}
    ]}}"#;
    assert!(chartjs::parse(json, true).is_err());
}

#[test]
fn object_data_expansion_uses_caller_limits_for_both_parsers() {
    use fulgur_chart::guard::InputLimits;

    for kind in ["bar", "line"] {
        let value = serde_json::json!({
            "type": kind,
            "data": {"datasets": [
                {"data": [{"x": "Jan", "y": 10}]},
                {"data": [{"x": "Feb", "y": 20}]}
            ]}
        });
        let json = value.to_string();
        let mut limits = InputLimits {
            max_categorical_primitives: 3,
            ..Default::default()
        };
        for error in [
            chartjs::parse_with_limits(&json, true, &limits).unwrap_err(),
            chartjs::parse_value_with_limits(value.clone(), false, &limits).unwrap_err(),
        ] {
            assert!(error.contains("max_categorical_primitives"), "{error}");
            assert!(error.contains('3'), "{error}");
        }
        limits.max_categorical_primitives = 4;
        for spec in [
            chartjs::parse_with_limits(&json, true, &limits).unwrap(),
            chartjs::parse_value_with_limits(value, false, &limits).unwrap(),
        ] {
            assert_eq!(values(&spec, 0), [Some(10.0), None]);
            assert_eq!(values(&spec, 1), [None, Some(20.0)]);
        }
    }
}

#[test]
fn object_data_expanding_past_the_bound_are_rejected() {
    let labels: Vec<String> = (0..2_000).map(|i| format!("\"c{i}\"")).collect();
    let datasets: Vec<&str> = (0..600).map(|_| r#"{"data":[{"x":"c0","y":1}]}"#).collect();
    let json = format!(
        r#"{{"type":"bar","data":{{"labels":[{}],"datasets":[{}]}}}}"#,
        labels.join(","),
        datasets.join(",")
    );
    let error = chartjs::parse(&json, false).unwrap_err();
    assert!(error.contains("上限"), "{error}");
}

#[test]
fn lenient_pre_parsed_points_keep_the_original_datum_in_labels() {
    for (options, dataset) in [(r#""parsing":false,"#, ""), ("", r#""parsing":false,"#)] {
        let json = format!(
            r#"{{"type":"bar","options":{{{options}"plugins":{{"datalabels":{{}}}}}},"data":{{"datasets":[
              {{{dataset}"data":[{{"x":"a","y":2,"r":null}}]}}
            ]}}}}"#
        );
        let spec = lenient(&json);
        let label = spec.series[0].data_label.as_ref().unwrap();
        assert_eq!(label.texts, [Some("x: a, y: 2, r: null".to_owned())]);
        assert_eq!(values(&spec, 0), [Some(2.0)]);
    }
}

#[test]
fn keyed_data_keep_their_order_through_the_public_types() {
    let json = r#"{"type":"bar","data":{"datasets":[{"data":{"Jan":10,"Feb":20}}]}}"#;
    let typed: fulgur_chart::schema::chartjs::ChartJsSpec = serde_json::from_str(json).unwrap();
    let spec = parse(&serde_json::to_string(&typed).unwrap());
    assert_eq!(spec.categories, ["Jan", "Feb"]);
    assert_eq!(values(&spec, 0), [Some(10.0), Some(20.0)]);
}

#[test]
fn line_values_read_arrays_through_their_text() {
    let spec = lenient(
        r#"{"type":"line","data":{"datasets":[{"data":[
          {"x":"a","y":[12]},{"x":"b","y":[]},{"x":"c","y":[null]},{"x":"d","y":[1,2]},{"x":"e","y":{"v":1}}
        ]}]}}"#,
    );
    // Chart.js 4.6.2 parses these to 12, 0, 0, null, null.
    assert_eq!(
        values(&spec, 0),
        [Some(12.0), Some(0.0), Some(0.0), None, None]
    );
}

#[test]
fn parsing_paths_read_canonical_indices_of_arrays_and_strings() {
    let spec = parse(
        r#"{"type":"line","data":{"datasets":[
          {"data":[{"x":"a","v":[2,9]},{"x":"b","v":[2,9]}],"parsing":{"yAxisKey":"v.01"}},
          {"data":[{"x":"a","v":"12"},{"x":"b","v":[2,9]}],"parsing":{"yAxisKey":"v.0"}}
        ]}}"#,
    );
    // `[2,9]["01"]` is undefined; `"12"[0]` is "1".
    assert_eq!(values(&spec, 0), [None, None]);
    assert_eq!(values(&spec, 1), [Some(1.0), Some(2.0)]);
}

#[test]
fn default_keys_read_falsy_primitives_as_unpositioned() {
    let spec = lenient(
        r#"{"type":"line","data":{"labels":["a","b"],"datasets":[
          {"data":[{"x":"a","y":5},0],"parsing":{}}
        ]}}"#,
    );
    assert_eq!(values(&spec, 0), [Some(5.0), None]);
}

fn render_800x400(json: &str) -> String {
    let mut spec = parse(json);
    (spec.width, spec.height) = (800.0, 400.0);
    fulgur_chart::guard::validate_spec(&spec, &Default::default())
        .unwrap_or_else(|error| panic!("{error}"));
    fulgur_chart::render::render_chart(&spec)
}

/// The x tick labels of an SVG, in drawing order (centred texts only).
fn centred_texts(svg: &str) -> Vec<(f64, String)> {
    svg.split("<text ")
        .skip(1)
        .filter(|text| text.contains(r#"text-anchor="middle""#))
        .map(|text| {
            let x = text
                .split(r#"x=""#)
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .and_then(|x| x.parse().ok())
                .expect("text x");
            let content = text.split('>').nth(1).unwrap().split('<').next().unwrap();
            (x, content.to_owned())
        })
        .collect()
}

fn polylines(svg: &str) -> Vec<&str> {
    svg.split(r#"<polyline points=""#)
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap())
        .collect()
}

#[test]
fn line_charts_on_a_linear_x_scale_place_points_by_their_x_value() {
    // Chart.js 4.6.2 at 800x400: area 32.07..790.77; points at the tick positions below
    // (fulgur's y labels measure ~1.4 px narrower, as on category axes).
    let svg = render_800x400(
        r#"{"type":"line","data":{"datasets":[
          {"label":"A","data":[{"x":1,"y":3},{"x":4,"y":1},{"x":10,"y":5}]},
          {"label":"B","data":[{"x":2,"y":2},{"x":7,"y":4}]}]},
          "options":{"scales":{"x":{"type":"linear"}}}}"#,
    );
    assert_eq!(
        polylines(&svg),
        [
            "30.66,201.8 283.89,371.6 790.34,32",
            "115.07,286.7 537.11,116.9"
        ]
    );
    let labels = centred_texts(&svg);
    let texts: Vec<&str> = labels.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(texts, ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"]);
    assert_eq!(labels[0].0, 30.66);
    assert_eq!(labels[9].0, 790.34);
    // Grid lines and tick marks stand at every tick.
    assert!(svg.contains(r#"<line x1="537.11" y1="32" x2="537.11" y2="371.6""#));
    assert!(svg.contains(r#"<line x1="537.11" y1="371.6" x2="537.11" y2="379.6""#));
}

#[test]
fn linear_x_ticks_are_nice_numbers_over_unsorted_string_and_fractional_x() {
    // Chart.js: ticks -200..1,400 by 200, values parsed from strings too.
    let svg = render_800x400(
        r#"{"type":"line","data":{"datasets":[
          {"label":"A","data":[{"x":-37,"y":3},{"x":120.5,"y":1},{"x":1234,"y":5}]},
          {"label":"B","data":[{"x":"300","y":2},{"x":905,"y":4}]}]},
          "options":{"scales":{"x":{"type":"linear","ticks":{"maxRotation":0}}}}}"#,
    );
    let texts: Vec<String> = centred_texts(&svg)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert_eq!(
        texts,
        [
            "-200", "0", "200", "400", "600", "800", "1,000", "1,200", "1,400"
        ]
    );
    assert_eq!(
        polylines(&svg),
        [
            "107.2,201.8 181.16,371.6 704.06,32",
            "265.46,286.7 549.56,116.9"
        ]
    );
}

#[test]
fn a_reversed_linear_x_runs_right_to_left_within_its_bounds() {
    let svg = render_800x400(
        r#"{"type":"line","data":{"datasets":[
          {"label":"A","data":[{"x":-37,"y":3},{"x":120.5,"y":1},{"x":1234,"y":5}]},
          {"label":"B","data":[{"x":"300","y":2},{"x":905,"y":4}]}]},
          "options":{"scales":{"x":{"type":"linear","reverse":true,"min":0,"max":1000,
            "ticks":{"maxRotation":0}}}}}"#,
    );
    let labels = centred_texts(&svg);
    assert_eq!(labels.first(), Some(&(793.67, "0".to_owned())));
    assert_eq!(labels.last(), Some(&(30.66, "1,000".to_owned())));
    assert_eq!(
        polylines(&svg),
        [
            "821.9,201.8 701.73,371.6 -147.89,32",
            "564.77,286.7 103.14,116.9"
        ]
    );
}

#[test]
fn linear_x_bounds_are_values_not_label_indices() {
    let svg = render_800x400(
        r#"{"type":"line","data":{"datasets":[
          {"label":"A","data":[{"x":1,"y":3},{"x":4,"y":1},{"x":10,"y":5}]},
          {"label":"B","data":[{"x":2,"y":2},{"x":7,"y":4}]}]},
          "options":{"scales":{"x":{"type":"linear","min":2,"max":8}}}}"#,
    );
    let texts: Vec<String> = centred_texts(&svg)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert_eq!(texts, ["2", "3", "4", "5", "6", "7", "8"]);
    // Every point is still drawn (clipped by the area), the first one left of x = 2.
    let lines = polylines(&svg);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].split(' ').count(), 3);
    let first_x: f64 = lines[0].split(',').next().unwrap().parse().unwrap();
    let second_x: f64 = lines[1].split(',').next().unwrap().parse().unwrap();
    assert!(first_x < second_x, "{lines:?}");
}

#[test]
fn inner_aligned_labels_hang_inside_a_reversed_linear_x() {
    let svg = render_800x400(
        r#"{"type":"line","data":{"datasets":[
          {"label":"A","data":[{"x":1,"y":3},{"x":4,"y":1},{"x":10,"y":5}]}]},
          "options":{"scales":{"x":{"type":"linear","reverse":true,"ticks":{"align":"inner"}}}}}"#,
    );
    assert!(
        svg.contains(r##"text-anchor="end" fill="#666666">1</text>"##),
        "{svg}"
    );
    assert!(
        svg.contains(r##"text-anchor="start" fill="#666666">10</text>"##),
        "{svg}"
    );
}

#[test]
fn a_null_y_keeps_the_numeric_x_of_the_other_points_on_a_linear_x() {
    // A null y makes the data raw; x must still be read as a value.
    let svg = render_800x400(
        r#"{"type":"line","data":{"datasets":[{"label":"A","data":[
          {"x":1,"y":3},{"x":2,"y":null},{"x":4,"y":5}]}]},
          "options":{"scales":{"x":{"type":"linear"}}}}"#,
    );
    let texts: Vec<String> = centred_texts(&svg)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert_eq!(texts.first().map(String::as_str), Some("1.0"));
    assert_eq!(texts.last().map(String::as_str), Some("4.0"));
    // The null at x = 2 breaks the line: the two points are drawn alone.
    assert!(polylines(&svg).is_empty(), "{svg}");
}

#[test]
fn linear_x_offset_insets_the_ends_and_hidden_datasets_leave_the_domain() {
    // Chart.js: ticks 1..10, half a tick step (0.5) of room at each end; the hidden
    // dataset's x = 1000 does not widen the axis.
    let svg = render_800x400(
        r#"{"type":"line","data":{"datasets":[
          {"label":"A","data":[{"x":1,"y":3},{"x":4,"y":1},{"x":10,"y":5}]},
          {"label":"H","hidden":true,"data":[{"x":1000,"y":2},{"x":4,"y":9}]}]},
          "options":{"scales":{"x":{"type":"linear","offset":true}}}}"#,
    );
    assert_eq!(polylines(&svg), ["68.87,201.8 298.18,371.6 756.78,32"]);
    let labels = centred_texts(&svg);
    assert_eq!(labels.first(), Some(&(68.87, "1".to_owned())));
    assert_eq!(labels.last(), Some(&(756.78, "10".to_owned())));
}

#[test]
fn line_charts_on_a_time_x_scale_place_object_data_at_their_times() {
    // Chart.js 4.6.2 (date-fns adapter): ticks every day Jan 1..Feb 1, points at Jan 1,
    // Jan 5 and Feb 1.
    let svg = render_800x400(
        r#"{"type":"line","data":{"datasets":[{"data":[
          {"x":"2024-01-01","y":3},{"x":"2024-01-05","y":1},{"x":"2024-02-01","y":5}]}]},
          "options":{"scales":{"x":{"type":"time"}}}}"#,
    );
    assert_eq!(polylines(&svg), ["30.66,179.5 128.12,348.8 785.97,10.2"]);
}

#[test]
fn bar_charts_on_a_time_x_scale_merge_the_datasets_times() {
    let svg = render_800x400(
        r#"{"type":"bar","data":{"datasets":[
          {"label":"A","data":[{"x":"2024-01-01","y":3},{"x":"2024-01-03","y":1},{"x":"2024-01-08","y":5}]},
          {"label":"B","data":[{"x":"2024-01-03","y":2},{"x":"2024-01-05","y":4}]}]},
          "options":{"scales":{"x":{"type":"time","time":{"unit":"day"}}}}}"#,
    );
    let rect = |x: &str, height: &str| {
        svg.split("<rect ").any(|rect| {
            rect.starts_with(&format!(r#"x="{x}" "#))
                && rect.contains(&format!(r#"height="{height}""#))
        })
    };
    // A at Jan 1, Jan 3 and Jan 8, B at Jan 3 and Jan 5; each time keeps a slot per dataset.
    assert!(rect("42.2", "203.76"), "{svg}");
    assert!(rect("234.53", "67.92"), "{svg}");
    assert!(rect("273", "135.84"), "{svg}");
    assert!(rect("465.34", "271.68"), "{svg}");
    assert!(rect("715.37", "339.6"), "{svg}");
}

#[test]
fn hidden_datasets_leave_a_time_x_scale_built_from_object_data() {
    let with_hidden = render_800x400(
        r#"{"type":"line","data":{"datasets":[
          {"label":"A","data":[{"x":"2024-01-01","y":3},{"x":"2024-01-05","y":1},{"x":"2024-02-01","y":5}]},
          {"label":"H","hidden":true,"data":[{"x":"2025-06-01","y":2}]}]},
          "options":{"scales":{"x":{"type":"time"}}}}"#,
    );
    let without = render_800x400(
        r#"{"type":"line","data":{"datasets":[
          {"label":"A","data":[{"x":"2024-01-01","y":3},{"x":"2024-01-05","y":1},{"x":"2024-02-01","y":5}]}]},
          "options":{"scales":{"x":{"type":"time"}}}}"#,
    );
    assert_eq!(polylines(&with_hidden), polylines(&without));
}

#[test]
fn lines_join_out_of_order_and_repeated_categories_in_data_order() {
    // Chart.js 4.6.2: A runs Mar → Jan → Feb, B Jan → Feb → Jan again.
    let svg = render_800x400(
        r#"{"type":"line","data":{"labels":["Jan","Feb","Mar"],"datasets":[
          {"label":"A","data":[{"x":"Mar","y":3},{"x":"Jan","y":1},{"x":"Feb","y":5}]},
          {"label":"B","data":[{"x":"Jan","y":2},{"x":"Feb","y":4},{"x":"Jan","y":4.5}]}]}}"#,
    );
    assert_eq!(
        polylines(&svg),
        [
            "786.42,201.8 30.66,371.6 408.54,32",
            "30.66,286.7 408.54,116.9 30.66,74.45"
        ]
    );
}

#[test]
fn linear_x_lines_keep_data_order_and_repeated_x() {
    // The two points at x = 2 are joined vertically, through Chart.js' fast path.
    let svg = render_800x400(
        r#"{"type":"line","data":{"datasets":[{"label":"A","data":[
          {"x":3,"y":1},{"x":1,"y":2},{"x":2,"y":3},{"x":2,"y":1.5}]}]},
          "options":{"scales":{"x":{"type":"linear"}}}}"#,
    );
    assert_eq!(
        polylines(&svg),
        ["788.67,371.6 30.66,201.8 409.66,32 409.66,286.7 409.66,32 409.66,286.7"]
    );
}

#[test]
fn stacked_filled_or_windowed_lines_keep_one_value_per_category() {
    for options in [
        r#""options":{"scales":{"y":{"stacked":true}}}"#,
        r#""options":{"scales":{"x":{"min":"Jan"}}}"#,
    ] {
        let spec = parse(&format!(
            r#"{{"type":"line","data":{{"labels":["Jan","Feb"],"datasets":[
              {{"data":[{{"x":"Feb","y":2}},{{"x":"Jan","y":1}}]}}]}},{options}}}"#
        ));
        assert_eq!(spec.series[0].row_categories(), None, "{options}");
    }
    let filled = parse(
        r#"{"type":"line","data":{"labels":["Jan","Feb"],"datasets":[
          {"fill":true,"data":[{"x":"Feb","y":2},{"x":"Jan","y":1}]}]}}"#,
    );
    assert_eq!(filled.series[0].row_categories(), None);
    // A fill target is read by category too.
    let target = parse(
        r#"{"type":"line","data":{"labels":["Jan","Feb"],"datasets":[
          {"data":[{"x":"Feb","y":2},{"x":"Jan","y":1}]},
          {"fill":"-1","data":[{"x":"Jan","y":3},{"x":"Feb","y":4}]}]}}"#,
    );
    assert_eq!(target.series[0].row_categories(), None);
}

#[test]
fn string_values_are_read_with_plus_raw_on_linear_scales() {
    // Chart.js `LinearScale.parse` returns `+raw`: numeric text (padded, exponent, hex,
    // empty) is a number, other text has no value.
    let bar = parse(
        r#"{"type":"bar","data":{"labels":["a","b","c","d","e","f","g"],"datasets":[
          {"data":["10"," 20 ","3e1","0x10","",null,"abc"]}]}}"#,
    );
    assert_eq!(
        values(&bar, 0),
        [
            Some(10.0),
            Some(20.0),
            Some(30.0),
            Some(16.0),
            Some(0.0),
            None,
            None
        ]
    );
    let scatter = parse(
        r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":"1","y":"2"},{"x":"3","y":"0x4"}]}]}}"#,
    );
    let points: Vec<(f64, f64)> = scatter.series[0]
        .points
        .iter()
        .map(|point| (point.x, point.y))
        .collect();
    assert_eq!(points, [(1.0, 2.0), (3.0, 4.0)]);
    let pie =
        parse(r#"{"type":"pie","data":{"labels":["a","b"],"datasets":[{"data":["10","5"]}]}}"#);
    assert_eq!(values(&pie, 0), [Some(10.0), Some(5.0)]);
    // Charts that take no null take no text without a number either.
    assert!(
        chartjs::parse(
            r#"{"type":"sparkline","data":{"datasets":[{"data":[1,"abc",3]}]}}"#,
            false
        )
        .is_err()
    );
}

#[test]
fn flex_bars_of_sparse_object_data_reach_halfway_to_their_neighbours() {
    use fulgur_chart::ir::FlexSpan::{self, Between, Whole};
    let spans = |spec: &ChartSpec, series: usize| -> Vec<Option<FlexSpan>> {
        spec.series[series].flex_spans.as_deref().cloned().unwrap()
    };
    // Chart.js `computeFlexCategoryTraits` measures from the pixels of the data before and
    // after each datum, so a gap between data widens the bars beside it.
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a","b","c","d","e"],"datasets":[
          {"barThickness":"flex","data":[{"x":"a","y":1},{"x":"e","y":2}]},
          {"barThickness":"flex","data":[{"x":"b","y":3},{"x":"c","y":2},{"x":"e","y":1}]},
          {"data":[{"x":"a","y":1},{"x":"e","y":2}]}]}}"#,
    );
    let wide = Some(Between {
        start: -2.0,
        size: 4.0,
    });
    assert_eq!(spans(&spec, 0), [wide, None, None, None, wide]);
    assert_eq!(
        spans(&spec, 1),
        [
            None,
            Some(Between {
                start: -0.5,
                size: 1.0
            }),
            Some(Between {
                start: -0.5,
                size: 1.5
            }),
            None,
            Some(Between {
                start: -1.0,
                size: 2.0
            }),
        ]
    );
    assert!(spec.series[2].flex_spans.is_none());
    let geometry = spec.series[0].bar_geometry_at(4, 5).unwrap();
    assert_eq!(geometry.flex_span, Some((-2.0, 4.0)));
    // A lone datum spans the whole axis; a reversed axis turns the neighbours around.
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a","b","c","d","e"],"datasets":[
          {"barThickness":"flex","data":[{"x":"c","y":1}]},
          {"barThickness":"flex","data":[{"x":"d","y":3},{"x":"a","y":2}]}]},
          "options":{"scales":{"x":{"reverse":true}}}}"#,
    );
    assert_eq!(spans(&spec, 0)[2], Some(Whole));
    assert_eq!(
        spec.series[0].bar_geometry_at(2, 5).unwrap().flex_span,
        Some((-2.5, 5.0))
    );
    let far = Some(Between {
        start: -1.5,
        size: 3.0,
    });
    assert_eq!(spans(&spec, 1), [far, None, None, far, None]);
}

#[test]
fn flex_bar_widths_follow_the_gaps_between_data() {
    // (x, width) of the bars filled with `color`, legend boxes left out.
    let bars = |svg: &str, color: &str| -> Vec<(f64, f64)> {
        svg.split("<rect ")
            .skip(1)
            .filter(|rect| rect.contains(&format!(r#"fill="{color}""#)))
            .filter_map(|rect| {
                let attr = |name: &str| -> f64 {
                    rect.split(&format!(r#" {name}=""#))
                        .nth(1)
                        .or_else(|| rect.strip_prefix(&format!(r#"{name}=""#)))
                        .and_then(|rest| rest.split('"').next())
                        .and_then(|value| value.parse().ok())
                        .unwrap()
                };
                (attr("height") > 20.0).then(|| (attr("x"), attr("width")))
            })
            .collect()
    };
    let svg = render_800x400(
        r##"{"type":"bar","data":{"labels":["a","b","c","d","e"],"datasets":[
          {"backgroundColor":"#123456","barThickness":"flex","data":[{"x":"b","y":3},{"x":"c","y":2},{"x":"e","y":1}]}]}}"##,
    );
    let widths: Vec<f64> = bars(&svg, "#123456").iter().map(|bar| bar.1).collect();
    assert_eq!(widths.len(), 3);
    // Halfway to c on both sides of b, from b to e around c, and two categories at e.
    assert!((widths[1] / widths[0] - 1.5).abs() < 0.02, "{widths:?}");
    assert!((widths[2] / widths[0] - 2.0).abs() < 0.02, "{widths:?}");
    // On a time index axis the gaps are timestamps, not categories: widths stay as they were.
    let time = parse(
        r#"{"type":"bar","data":{"datasets":[
          {"barThickness":"flex","data":[{"x":0,"y":1},{"x":100000,"y":2}]},
          {"barThickness":"flex","data":[{"x":10000,"y":1}]}]},
          "options":{"scales":{"x":{"type":"time"}}}}"#,
    );
    assert!(time.series.iter().all(|series| series.flex_spans.is_none()));
}
