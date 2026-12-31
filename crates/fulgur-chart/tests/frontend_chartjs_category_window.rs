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

/// The dataset lines of a chart with the clip rectangle around each (`None` when unclipped):
/// a polyline's points, or a path's data.
fn lines(spec: &ChartSpec) -> Vec<(Option<fulgur_chart::scene::ClipRect>, LineShape)> {
    fn walk(
        items: &[Prim],
        clip: Option<fulgur_chart::scene::ClipRect>,
        out: &mut Vec<(Option<fulgur_chart::scene::ClipRect>, LineShape)>,
    ) {
        for prim in items {
            match prim {
                Prim::Group {
                    clip: inner,
                    children,
                    ..
                } => walk(children, inner.as_deref().copied().or(clip), out),
                Prim::Polyline { points, .. } | Prim::StyledPolyline { points, .. } => {
                    out.push((clip, LineShape::Points(points.clone())))
                }
                Prim::Path {
                    d,
                    stroke: Some(_),
                    fill: None,
                    ..
                } => out.push((clip, LineShape::Path(d.clone()))),
                _ => {}
            }
        }
    }
    let scene = build_scene(spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    let mut out = Vec::new();
    walk(&scene.items, None, &mut out);
    // The grid lines come first, as one unclipped path.
    out.remove(0);
    out
}

#[derive(Debug, PartialEq)]
enum LineShape {
    Points(Vec<(f64, f64)>),
    Path(String),
}

fn window_line(dataset: &str, x: &str) -> ChartSpec {
    parse(&format!(
        r#"{{"type":"line","data":{{"labels":["A","B","C","D","E"],"datasets":[{dataset}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},
              "scales":{{"x":{x},"y":{{"min":0,"max":14}}}}}}}}"#
    ))
}

#[test]
fn a_line_runs_on_to_the_point_before_min_but_stops_at_max() {
    // Chart.js `_getStartAndCountOfVisiblePoints`: the line starts at A (before `min` B)
    // and ends at D (`max`), so on an offset scale the half band left of B shows the line
    // coming in from A, and the right half band stays empty although E has a value.
    let spec = window_line(
        r#"{"data":[10,2,8,3,12]}"#,
        r#"{"min":"B","max":"D","offset":true}"#,
    );
    let found = lines(&spec);
    assert_eq!(found.len(), 1, "{found:?}");
    let (clip, LineShape::Points(points)) = &found[0] else {
        panic!("{found:?}")
    };
    let clip = clip.expect("the line is cut at the chart area");
    assert_eq!(points.len(), 4, "A, B, C, D: {points:?}");
    let step = points[2].0 - points[1].0;
    assert!(
        (points[1].0 - step / 2.0 - clip.x).abs() < 1e-6,
        "{points:?} {clip:?}"
    );
    assert!(
        (points[0].0 - (points[1].0 - step)).abs() < 1e-6,
        "{points:?}"
    );
    // A sits at 10, above B at 2.
    assert!(points[0].1 < points[1].1, "{points:?}");
}

#[test]
fn a_null_before_min_starts_the_line_inside_the_window() {
    for span in ["false", "true"] {
        let spec = window_line(
            &format!(r#"{{"data":[10,null,2,8,3],"spanGaps":{span}}}"#),
            r#"{"min":"C","offset":true}"#,
        );
        let found = lines(&spec);
        let LineShape::Points(points) = &found[0].1 else {
            panic!("{found:?}")
        };
        assert_eq!(points.len(), 3, "spanGaps {span}: {points:?}");
    }
}

#[test]
fn a_curve_bends_with_the_neighbors_past_both_ends() {
    // `_updateBezierControlPoints` sees every point: the curve starts at A and its last
    // segment, into D, already bends toward E.
    let x = r#"{"min":"B","max":"D","offset":true}"#;
    let path = |data: &str| {
        let spec = window_line(&format!(r#"{{"data":{data},"tension":0.4}}"#), x);
        match lines(&spec).remove(0).1 {
            LineShape::Path(d) => d,
            other => panic!("{other:?}"),
        }
    };
    let curve = path("[10,2,8,3,12]");
    let segments = curve.matches('C').count();
    assert_eq!(segments, 3, "A→B, B→C, C→D: {curve}");
    // Only E differs, so only the control point into D moves.
    let flat = path("[10,2,8,3,3]");
    assert_ne!(curve, flat);
    // Everything up to the last segment (A→B and B→C) stays the same.
    let head = |d: &str| d[..d.rfind('C').unwrap()].to_string();
    assert_eq!(head(&curve), head(&flat));
}

#[test]
fn a_filled_curve_keeps_the_window_shape() {
    // The fill stays between B and D; its curve does not see the neighbors yet, so the
    // line keeps the same window-only shape to stay on the fill's edge.
    let spec = window_line(
        r#"{"data":[10,2,8,3,12],"tension":0.4,"fill":true}"#,
        r#"{"min":"B","max":"D","offset":true}"#,
    );
    let found = lines(&spec);
    let LineShape::Path(d) = &found[0].1 else {
        panic!("{found:?}")
    };
    assert_eq!(d.matches('C').count(), 2, "{d}");
}

#[test]
fn a_category_without_a_datum_neither_starts_nor_breaks_the_line() {
    // Object data that skips a category has no Chart.js point there. With `min` "D" the
    // curve comes in from C, and C's other neighbor is A (B has no point), so A's value
    // still shapes the segment into D.
    let x = r#"{"min":"D","offset":true}"#;
    let path = |a: u32| {
        let data = format!(
            r#"[{{"x":"A","y":{a}}},{{"x":"C","y":2}},{{"x":"D","y":8}},{{"x":"E","y":3}}]"#
        );
        let spec = window_line(&format!(r#"{{"data":{data},"tension":0.4}}"#), x);
        match lines(&spec).remove(0).1 {
            LineShape::Path(d) => d,
            other => panic!("{other:?}"),
        }
    };
    let curve = path(12);
    assert_eq!(curve.matches('C').count(), 2, "C→D, D→E: {curve}");
    assert_ne!(curve, path(1), "A bends the segment out of C");

    // A window that starts on a category without a datum still takes the line in from
    // the last point before it: A → C → D with `min` "B".
    let spec = window_line(
        r#"{"data":[{"x":"A","y":10},{"x":"C","y":2},{"x":"D","y":8}]}"#,
        r#"{"min":"B","offset":true}"#,
    );
    let found = lines(&spec);
    let LineShape::Points(points) = &found[0].1 else {
        panic!("{found:?}")
    };
    assert_eq!(points.len(), 3, "A, C, D: {points:?}");
}

#[test]
fn box_plots_keep_that_range_and_take_the_scale_labels() {
    // chartjs-chart-boxplot draws on the same category scale: `min`/`max` keep B..C, and
    // `getMinMax` (run per stat) fits the value scale to the boxes inside.
    let rows = r#"[[1,2,3,4,5],[2,3,4,5,6],[3,4,5,6,7],[10,20,30,40,50]]"#;
    let chart = |x: &str| {
        parse(&format!(
            r#"{{"type":"boxplot","data":{{"labels":["A","B","C","D"],
                "datasets":[{{"label":"s","data":{rows}}}]}},
                "options":{{"scales":{{"x":{x}}}}}}}"#
        ))
    };
    let spec = chart(r#"{"min":"B","max":"C"}"#);
    assert_eq!(categories(&spec), ["B", "C"]);
    let maxes: Vec<f64> = spec.series[0].box_points.iter().map(|b| b.max).collect();
    assert_eq!(maxes, [6.0, 7.0]);
    assert!(texts(&spec).iter().all(|text| text != "50"));
    let spec = chart(r#"{"labels":["P","Q","R"]}"#);
    assert_eq!(categories(&spec), ["P", "Q", "R"]);
    // A numeric index bound works too, and `min` past `max` leaves no box.
    assert_eq!(categories(&chart(r#"{"min":2}"#)), ["C", "D"]);
    assert!(
        chart(r#"{"min":3,"max":1}"#).series[0]
            .box_points
            .is_empty()
    );
}

#[test]
fn box_colors_stay_with_their_boxes() {
    // Element options are indexed by data index, so box B keeps the second color.
    let spec = parse(
        r##"{"type":"boxplot","data":{"labels":["A","B","C"],
            "datasets":[{"label":"s","data":[[1,2,3],[2,3,4],[3,4,5]],
              "backgroundColor":["#ff0000","#00ff00","#0000ff"]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{"x":{"min":"B"}}}}"##,
    );
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    let fills: Vec<(u8, u8, u8)> = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Rect { fill, .. } => Some((fill.r, fill.g, fill.b)),
            _ => None,
        })
        .filter(|&rgb| rgb != (255, 255, 255))
        .collect();
    assert_eq!(fills, [(0, 255, 0), (0, 0, 255)], "{fills:?}");
}
