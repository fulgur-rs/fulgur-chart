//! Chart.js category index scales: `min` / `max` (a label or a label index) keep only that
//! range of categories (`CategoryScale.parse` / `buildTicks`), the value scales are fitted
//! to the values inside it (`getMinMax` skips values outside the index scale's user
//! bounds), and `labels` / `data.xLabels` / `data.yLabels` replace `data.labels`
//! (`getLabels`).

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::{ChartSpec, Color};
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

fn parse(json: &str) -> ChartSpec {
    chartjs::parse(json, true).unwrap()
}

/// A chart of `chart_type` over Jan..May with the values 3, 5, 2, 6, 4; `scales` is the
/// `options.scales` object.
fn months(chart_type: &str, scales: &str) -> String {
    format!(
        r#"{{"type":"{chart_type}","data":{{"labels":["Jan","Feb","Mar","Apr","May"],
            "datasets":[{{"label":"A","data":[3,5,2,6,4]}}]}},
            "options":{{"scales":{scales}}}}}"#
    )
}

fn categories(spec: &ChartSpec) -> Vec<&str> {
    spec.categories.iter().map(String::as_str).collect()
}

/// Every text drawn in the chart.
fn texts(spec: &ChartSpec) -> Vec<String> {
    let scene = build_scene(spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text { content, .. } => Some(content.clone()),
            Prim::StyledText(text) => Some(text.content.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn label_indices_keep_that_range_of_a_bar_chart() {
    let spec = parse(&months("bar", r#"{"x":{"min":1,"max":3}}"#));
    assert_eq!(categories(&spec), ["Feb", "Mar", "Apr"]);
    assert_eq!(spec.series[0].values, [5.0, 2.0, 6.0]);
}

#[test]
fn labels_keep_that_range_and_the_value_scale_fits_its_values() {
    // Jan and May sit far outside Feb..Apr, so a value scale fitted to every value would show them.
    let spec = parse(
        r#"{"type":"line","data":{"labels":["Jan","Feb","Mar","Apr","May"],
        "datasets":[{"data":[-100,5,2,6,100]}]},
        "options":{"scales":{"x":{"min":"Feb","max":"Apr"}}}}"#,
    );
    assert_eq!(categories(&spec), ["Feb", "Mar", "Apr"]);
    assert_eq!(spec.series[0].values, [5.0, 2.0, 6.0]);
    // Chart.js fits the y scale to 2..6, the values from Feb to Apr.
    let texts = texts(&spec);
    assert!(texts.iter().any(|t| t == "2.0"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "6.0"), "{texts:?}");
    assert!(
        !texts
            .iter()
            .any(|t| t == "Jan" || t == "May" || t.contains("100") || t == "1"),
        "{texts:?}"
    );
}

#[test]
fn one_bound_keeps_the_categories_up_to_the_end() {
    let spec = parse(&months("bar", r#"{"x":{"min":"Mar"}}"#));
    assert_eq!(categories(&spec), ["Mar", "Apr", "May"]);
    assert_eq!(spec.series[0].values, [2.0, 6.0, 4.0]);
    let spec = parse(&months("bar", r#"{"x":{"max":1}}"#));
    assert_eq!(categories(&spec), ["Jan", "Feb"]);
    assert_eq!(spec.series[0].values, [3.0, 5.0]);
}

#[test]
fn an_index_is_rounded_and_clamped_to_the_labels() {
    let spec = parse(&months("bar", r#"{"x":{"min":0.5,"max":99}}"#));
    assert_eq!(categories(&spec), ["Feb", "Mar", "Apr", "May"]);
    let spec = parse(&months("bar", r#"{"x":{"min":-4,"max":2.4}}"#));
    assert_eq!(categories(&spec), ["Jan", "Feb", "Mar"]);
}

#[test]
fn an_unknown_label_is_added_to_the_end() {
    // `findOrAddLabel` appends the label, so the scale runs up to a new empty category.
    let spec = parse(&months("bar", r#"{"x":{"min":"Apr","max":"Jun"}}"#));
    assert_eq!(categories(&spec), ["Apr", "May", "Jun"]);
    assert_eq!(spec.series[0].values, [6.0, 4.0]);
}

#[test]
fn a_min_past_the_max_leaves_an_empty_scale() {
    let spec = parse(&months("bar", r#"{"x":{"min":3,"max":1}}"#));
    assert!(spec.categories.is_empty());
    assert!(spec.series[0].values.is_empty());
}

#[test]
fn a_horizontal_bar_chart_takes_the_bounds_of_its_y_scale() {
    let json = r#"{"type":"bar","data":{"labels":["Jan","Feb","Mar","Apr"],
        "datasets":[{"label":"A","data":[3,5,2,9]}]},
        "options":{"indexAxis":"y","scales":{"y":{"min":1,"max":2}}}}"#;
    let spec = parse(json);
    assert_eq!(categories(&spec), ["Feb", "Mar"]);
    assert_eq!(spec.series[0].values, [5.0, 2.0]);
}

#[test]
fn per_point_colors_stay_with_their_values() {
    let json = r##"{"type":"bar","data":{"labels":["Jan","Feb","Mar","Apr"],
        "datasets":[{"label":"A","data":[3,5,2,9],
            "backgroundColor":["#ff0000","#00ff00","#0000ff"]}]},
        "options":{"scales":{"x":{"min":1,"max":3}}}}"##;
    let spec = parse(json);
    let rgb = |c: Color| (c.r, c.g, c.b);
    let fills: Vec<_> = (0..3)
        .map(|i| rgb(spec.series[0].point_fill_at(i)))
        .collect();
    // Feb, Mar and Apr take colors 1, 2 and 0 (the array repeats).
    assert_eq!(fills, [(0, 255, 0), (0, 0, 255), (255, 0, 0)]);
    // The dataset-level color (legend swatch) stays the first one.
    assert_eq!(rgb(spec.series[0].fill_at(0)), (255, 0, 0));
}

#[test]
fn a_line_keeps_its_dataset_color() {
    let json = r##"{"type":"line","data":{"labels":["Jan","Feb","Mar"],
        "datasets":[{"label":"A","data":[3,5,2],
            "borderColor":["#ff0000","#00ff00","#0000ff"]}]},
        "options":{"scales":{"x":{"min":1}}}}"##;
    let s = &parse(json).series[0];
    let rgb = |c: Color| (c.r, c.g, c.b);
    assert_eq!(rgb(s.stroke_at(0)), (255, 0, 0));
    assert_eq!(rgb(s.point_stroke_at(0)), (0, 255, 0));
}

#[test]
fn scatter_point_colors_stay_with_their_points() {
    let json = r##"{"type":"bar","data":{"labels":["Jan","Feb","Mar"],
        "datasets":[{"label":"A","data":[3,5,2]},
            {"type":"scatter","label":"S","data":[{"x":"Jan","y":1},{"x":"Mar","y":4}],
             "backgroundColor":["#ff0000","#00ff00"]}]},
        "options":{"scales":{"x":{"min":"Feb"}}}}"##;
    let s = &parse(json).series[1];
    let rgb = |c: Color| (c.r, c.g, c.b);
    assert_eq!(s.points.len(), 1);
    assert_eq!(rgb(s.point_fill_at(0)), (0, 255, 0));
    assert_eq!(rgb(s.fill_at(0)), (255, 0, 0));
}

#[test]
fn scatter_points_on_categories_move_with_the_range() {
    let json = r#"{"type":"bar","data":{"labels":["Jan","Feb","Mar","Apr"],
        "datasets":[{"label":"A","data":[3,5,2,9]},
            {"type":"scatter","label":"S","data":[{"x":"Jan","y":1},{"x":"Mar","y":4},{"x":"Apr","y":7}]}]},
        "options":{"scales":{"x":{"min":"Feb","max":"Mar"}}}}"#;
    let spec = parse(json);
    assert_eq!(categories(&spec), ["Feb", "Mar"]);
    let points: Vec<_> = spec.series[1].points.iter().map(|p| (p.x, p.y)).collect();
    assert_eq!(points, [(1.0, 4.0)]);
}

#[test]
fn scale_labels_replace_the_data_labels() {
    let json = r#"{"type":"bar","data":{"labels":["Jan","Feb","Mar"],
        "datasets":[{"label":"A","data":[3,5,2]}]},
        "options":{"scales":{"x":{"labels":["X1","X2","X3"]}}}}"#;
    let spec = parse(json);
    assert_eq!(categories(&spec), ["X1", "X2", "X3"]);
    let texts = texts(&spec);
    assert!(texts.iter().any(|t| t == "X2") && !texts.iter().any(|t| t == "Feb"));
}

#[test]
fn fewer_scale_labels_than_values_draw_only_those_categories() {
    let json = r#"{"type":"bar","data":{"labels":["Jan","Feb","Mar"],
        "datasets":[{"label":"A","data":[3,5,2,7]}]},
        "options":{"scales":{"x":{"labels":["X1","X2"]}}}}"#;
    let spec = parse(json);
    assert_eq!(categories(&spec), ["X1", "X2"]);
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    let bars = scene
        .items
        .iter()
        .filter(|prim| matches!(prim, Prim::Rect { w, .. } if *w > 100.0))
        .count();
    assert_eq!(bars, 2);
}

#[test]
fn data_x_labels_and_y_labels_name_the_index_scale() {
    let json = r#"{"type":"bar","data":{"labels":["Jan","Feb","Mar"],"xLabels":["P","Q","R"],
        "yLabels":["U","V","W"],"datasets":[{"label":"A","data":[3,5,2]}]}}"#;
    assert_eq!(categories(&parse(json)), ["P", "Q", "R"]);
    let json = r#"{"type":"bar","data":{"labels":["Jan","Feb","Mar"],"xLabels":["P","Q","R"],
        "yLabels":["U","V","W"],"datasets":[{"label":"A","data":[3,5,2]}]},
        "options":{"indexAxis":"y"}}"#;
    assert_eq!(categories(&parse(json)), ["U", "V", "W"]);
    // The scale's own labels come first.
    let json = r#"{"type":"line","data":{"labels":["Jan","Feb","Mar"],"xLabels":["P","Q","R"],
        "datasets":[{"label":"A","data":[3,5,2]}]},
        "options":{"scales":{"x":{"labels":["X1","X2","X3"]}}}}"#;
    assert_eq!(categories(&parse(json)), ["X1", "X2", "X3"]);
}

#[test]
fn bounds_are_found_among_the_scale_labels() {
    let json = r#"{"type":"bar","data":{"labels":["Jan","Feb","Mar"],
        "datasets":[{"label":"A","data":[3,5,2]}]},
        "options":{"scales":{"x":{"labels":["X1","X2","X3"],"min":"X2"}}}}"#;
    let spec = parse(json);
    assert_eq!(categories(&spec), ["X2", "X3"]);
    assert_eq!(spec.series[0].values, [5.0, 2.0]);
}

#[test]
fn a_value_scale_reads_a_string_bound_as_a_number() {
    let spec = parse(&months("bar", r#"{"y":{"min":"1","max":" 8 "}}"#));
    assert_eq!((spec.y_axis.min, spec.y_axis.max), (Some(1.0), Some(8.0)));
    // `+"abc"` is NaN, so Chart.js leaves the bound unset.
    let spec = parse(&months("bar", r#"{"y":{"max":"abc"}}"#));
    assert_eq!(spec.y_axis.max, None);
}

#[test]
fn violin_samples_follow_the_range() {
    let json = r#"{"type":"violin","data":{"labels":["A","B","C"],
        "datasets":[{"label":"s","data":[[1,2,3],[10,11,12],[20,21,22]]}]},
        "options":{"scales":{"x":{"min":1,"max":2}}}}"#;
    let spec = parse(json);
    assert_eq!(categories(&spec), ["B", "C"]);
    let firsts: Vec<_> = spec.series[0]
        .violin_samples
        .iter()
        .map(|samples| samples[0])
        .collect();
    assert_eq!(firsts, [Some(10.0), Some(20.0)]);
    let json = r#"{"type":"violin","data":{"labels":["A","B","C"],
        "datasets":[{"label":"s","data":[[1,2,3],[10,11,12],[20,21,22]]}]},
        "options":{"scales":{"x":{"min":2,"max":0}}}}"#;
    assert!(parse(json).series[0].violin_samples.is_empty());
}

#[test]
fn a_repeated_label_leaves_its_bound_unset() {
    let json = r#"{"type":"bar","data":{"labels":["Mon","Tue","Mon","Wed"],
        "datasets":[{"label":"A","data":[1,2,3,4]}]},
        "options":{"scales":{"x":{"min":"Tue","max":"Mon"}}}}"#;
    let spec = parse(json);
    assert_eq!(categories(&spec), ["Tue", "Mon", "Wed"]);
    assert_eq!(spec.series[0].values, [2.0, 3.0, 4.0]);
}

#[test]
fn a_bound_label_is_added_before_the_datasets_are_read() {
    // `Scale.init` appends "C" before dataset parsing, so the bar's third value has a
    // category to sit on, even though a scatter dataset makes the chart parse values
    // against the labels it knows.
    let json = r#"{"type":"bar","data":{"labels":["A","B"],
        "datasets":[{"label":"bars","data":[1,2,100]},
            {"type":"scatter","label":"S","data":[{"x":"B","y":3}]}]},
        "options":{"scales":{"x":{"max":"C"}}}}"#;
    let spec = parse(json);
    assert_eq!(categories(&spec), ["A", "B", "C"]);
    assert_eq!(spec.series[0].values, [1.0, 2.0, 100.0]);
}

#[test]
fn a_repeated_numeric_label_is_read_as_an_index() {
    // Chart.js turns the repeated label "1" into index 1, so the scale runs over "1" and "A".
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["1","A","1","B"],"datasets":[{"data":[1,2,3,4]}]},
        "options":{"scales":{"x":{"max":"1"}}}}"#,
    );
    assert_eq!(categories(&spec), ["1", "A"]);
    assert_eq!(spec.series[0].values, [1.0, 2.0]);
}

#[test]
fn the_semantic_model_reports_the_colors_drawn() {
    let json = r##"{"type":"bar","data":{"labels":["Jan","Feb","Mar"],
        "datasets":[{"label":"A","data":[1,2,3],
            "backgroundColor":["#ff0000","#00ff00","#0000ff"]},
            {"type":"scatter","label":"S","data":[{"x":"Jan","y":1},{"x":"Mar","y":4}],
             "backgroundColor":["#ff0000","#00ff00"]}]},
        "options":{"scales":{"x":{"min":1}}}}"##;
    let model = fulgur_chart::model::build_model_core(&parse(json));
    assert_eq!(model.series[0].fill, ["rgba(0,255,0,1)", "rgba(0,0,255,1)"]);
    assert_eq!(model.series[1].fill, ["rgba(0,255,0,1)"]);
}
