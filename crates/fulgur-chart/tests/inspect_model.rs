use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
#[cfg(feature = "vegalite")]
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{LegendPos, ScaleKind, SizeMode, XPositions};
use fulgur_chart::layout::common;
#[cfg(feature = "vegalite")]
use fulgur_chart::layout::{ChartSize, chart_size};
use fulgur_chart::model::{build_model, build_model_core};
use fulgur_chart::temporal::parse_rfc3339_millis;
use fulgur_chart::text::TextMeasurer;

fn model_yaml(name: &str) -> fulgur_chart::model::ChartModel {
    let path = format!(
        "{}/../../examples/specs/{}.json",
        env!("CARGO_MANIFEST_DIR"),
        name
    );
    let json = std::fs::read_to_string(path).unwrap();
    let spec = chartjs::parse(&json, false).unwrap();
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    build_model(&spec, &m)
}

#[test]
fn snapshot_bar_model() {
    insta::assert_yaml_snapshot!(model_yaml("bar"));
}

#[test]
fn snapshot_pie_model() {
    insta::assert_yaml_snapshot!(model_yaml("pie"));
}

#[test]
fn snapshot_line_model() {
    insta::assert_yaml_snapshot!(model_yaml("line"));
}

#[test]
fn snapshot_scatter_model() {
    insta::assert_yaml_snapshot!(model_yaml("scatter"));
}

#[test]
fn snapshot_bar_horizontal_model() {
    insta::assert_yaml_snapshot!(model_yaml("bar-horizontal"));
}

#[cfg(feature = "vegalite")]
#[test]
fn error_mark_model_reports_type_series_and_range_centers() {
    let json = r##"{
        "mark":"errorbar",
        "data":{"values":[
            {"x":"a","low":2,"high":8,"color":"red"},
            {"x":"b","low":4,"high":10,"color":"blue"}
        ]},
        "encoding":{
            "x":{"field":"x","type":"nominal"},
            "y":{"field":"low","type":"quantitative"},
            "y2":{"field":"high","type":"quantitative"},
            "color":{"field":"color","type":"nominal"}
        }
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let model = build_model_core(&spec);

    assert_eq!(model.meta.r#type, "errorbar");
    assert_eq!(model.counts.datasets, 2);
    assert_eq!(model.counts.legend_items, 2);
    assert_eq!(model.series[0].label, "blue");
    assert_eq!(model.series[0].values, vec![Some(7.0)]);
    assert_eq!(model.series[1].label, "red");
    assert_eq!(model.series[1].values, vec![Some(5.0)]);
}

#[test]
fn plot_area_categorical_line_model_uses_scene_dimensions() {
    let json = r#"{
        "type":"line",
        "data":{"labels":["A","B","C"],"datasets":[{"data":[1,2,3]}]}
    }"#;
    let mut spec = chartjs::parse(json, false).unwrap();
    spec.size_mode = SizeMode::PlotArea;
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let frame = common::compute(&spec, &m);
    let model = build_model(&spec, &m);
    let geometry = model.geometry.as_ref().unwrap();
    let plot_width = frame.plot_right - frame.plot_left;
    let plot_height = frame.plot_bottom - frame.plot_top;

    assert!(matches!(spec.x_positions, XPositions::Category));
    assert_eq!(
        (model.meta.width, model.meta.height),
        (frame.scene_width, frame.scene_height)
    );
    assert_eq!(geometry.plot_area.x, frame.plot_left / frame.scene_width);
    assert_eq!(geometry.plot_area.y, frame.plot_top / frame.scene_height);
    assert_eq!(geometry.plot_area.w, plot_width / frame.scene_width);
    assert_eq!(geometry.plot_area.h, plot_height / frame.scene_height);
}

#[test]
fn categorical_canvas_unsupported_title_does_not_change_model_counts() {
    let json = r#"{
        "type":"bar",
        "data":{"labels":["a"],"datasets":[{"data":[1]}]}
    }"#;
    let mut baseline = chartjs::parse(json, false).unwrap();
    baseline.legend = LegendPos::Right;
    assert!(matches!(baseline.x_positions, XPositions::Category));
    assert_eq!(baseline.size_mode, SizeMode::Canvas);
    assert!(baseline.series.iter().all(|series| series.name.is_empty()));

    let baseline_counts = build_model_core(&baseline).counts;
    assert_eq!(baseline_counts.legend_items, 0);

    let mut titled = baseline.clone();
    titled.legend_title = Some("unsupported title".into());
    assert_eq!(build_model_core(&titled).counts, baseline_counts);
}

#[test]
fn logarithmic_model_preserves_non_positive_series_values() {
    let json = r#"{
        "type":"bar",
        "data":{"labels":["negative","zero","positive"],"datasets":[{"data":[-5,0,10]}]},
        "options":{"scales":{"y":{"type":"logarithmic"}}}
    }"#;
    let spec = chartjs::parse(json, false).unwrap();
    let model = build_model_core(&spec);

    assert_eq!(
        model.series[0].values,
        vec![Some(-5.0), Some(0.0), Some(10.0)],
        "introspection must preserve input values even when log rendering skips them"
    );
}

#[cfg(feature = "vegalite")]
#[test]
fn temporal_line_model_uses_scene_dimensions_and_temporal_axis() {
    let json = include_str!("fixtures/vegalite-temporal-line.json");
    let mut spec = vegalite::parse(json, true).unwrap();
    // The chart title is drawn by the shared title wrapper around the frame; compare the
    // frame alone.
    spec.chartjs_title = None;
    spec.chartjs_subtitle = None;
    // The legend is drawn beside the frame.
    spec.legend = fulgur_chart::ir::LegendPos::None;
    spec.legend_options.vega_legends.clear();
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let frame = common::compute(&spec, &m);
    let model = build_model(&spec, &m);
    let axes = model.axes.as_ref().unwrap();
    let geometry = model.geometry.as_ref().unwrap();
    let XPositions::Temporal { unix_millis } = &spec.x_positions else {
        panic!("fixture must use temporal positions");
    };

    assert_eq!(
        ChartSize {
            width: model.meta.width,
            height: model.meta.height
        },
        chart_size(&spec, &m)
    );
    assert_eq!(axes.x.kind, "temporal");
    assert_eq!(
        axes.x.labels.as_ref().unwrap(),
        &frame
            .temporal_ticks
            .iter()
            .map(|tick| tick.label.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        (axes.x.min, axes.x.max),
        (
            unix_millis.first().map(|value| *value as f64),
            unix_millis.last().map(|value| *value as f64)
        )
    );
    assert_eq!(
        axes.x.step,
        frame.temporal_ticks.windows(2).next().and_then(|first| {
            let expected = i128::from(first[1].unix_millis) - i128::from(first[0].unix_millis);
            frame
                .temporal_ticks
                .windows(2)
                .all(|window| {
                    i128::from(window[1].unix_millis) - i128::from(window[0].unix_millis)
                        == expected
                })
                .then_some(expected as f64)
        })
    );
    assert_eq!(
        axes.x.ticks.as_ref().unwrap(),
        &frame
            .temporal_ticks
            .iter()
            .map(|tick| tick.unix_millis as f64)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        model.counts.x_ticks,
        frame.temporal_ticks.len(),
        "model tick count must describe rendered temporal ticks"
    );
    assert_eq!(geometry.plot_area.w, 720.0 / model.meta.width);
    assert_eq!(geometry.plot_area.h, 320.0 / model.meta.height);
    let x_positions = geometry
        .elements
        .iter()
        .take(3)
        .map(|element| element.nx)
        .collect::<Vec<_>>();
    assert_eq!((x_positions[0], x_positions[2]), (0.0, 1.0));
    assert!((x_positions[1] - 1.0 / 3.0).abs() < 1e-12);
    assert_eq!(
        unix_millis,
        &[
            parse_rfc3339_millis("timestamp", "2026-06-29T00:00:00Z").unwrap(),
            parse_rfc3339_millis("timestamp", "2026-07-01T00:00:00Z").unwrap(),
            parse_rfc3339_millis("timestamp", "2026-07-05T00:00:00Z").unwrap()
        ]
    );
}

#[test]
fn temporal_line_model_preserves_logarithmic_y_axis() {
    let json = r##"{
        "type":"line",
        "data":{"labels":["1970-01-01","1970-01-02","1970-01-03"],"datasets":[{"data":[1,10,100]}]},
        "options":{"scales":{"x":{"type":"time"},"y":{"type":"logarithmic"}}}
    }"##;
    let spec = chartjs::parse(json, false).expect("temporal line with log y axis should parse");
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let model = build_model(&spec, &m);
    let axes = model.axes.expect("line model should expose axes");

    assert!(matches!(spec.x_positions, XPositions::Temporal { .. }));
    assert_eq!(spec.y_axis.scale_kind, ScaleKind::Logarithmic);
    assert_eq!(axes.x.kind, "temporal");
    assert_eq!(axes.y.kind, "logarithmic");
}

#[cfg(feature = "vegalite")]
#[test]
fn temporal_line_model_omits_explicitly_hidden_point_markers() {
    let json = include_str!("fixtures/vegalite-temporal-line.json")
        .replace("\"point\": true", "\"point\": false");
    let spec = vegalite::parse(&json, true).unwrap();
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let model = build_model(&spec, &m);

    assert!(
        model.geometry.unwrap().elements.is_empty(),
        "model geometry must not report markers omitted by the renderer"
    );
}

#[cfg(feature = "vegalite")]
#[test]
fn geoshape_model_reports_type_and_feature_count() {
    let json = r##"{
        "mark":"geoshape",
        "data":{"values":[
            {"type":"Feature","properties":{"name":"one"},"geometry":{"type":"Point","coordinates":[0,0]}},
            {"type":"Feature","properties":{"name":"two"},"geometry":{"type":"Point","coordinates":[1,1]}}
        ]}
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let model = build_model(&spec, &m);

    assert_eq!(model.meta.r#type, "geoshape");
    assert_eq!(model.counts.datasets, 2);
    assert_eq!(model.axes, None);
}

#[test]
fn chartjs_title_model_geometry_matches_translated_viewport() {
    let cases = [
        (
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[1,3]}]}}"#,
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[1,3]}]},"options":{"plugins":{"title":{"display":true,"text":"Title","font":{"size":30,"lineHeight":1.2},"padding":0}}}}"#,
        ),
        (
            r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":2},{"x":3,"y":4}]}]}}"#,
            r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":2},{"x":3,"y":4}]}]},"options":{"plugins":{"title":{"display":true,"text":"Title","font":{"size":30,"lineHeight":1.2},"padding":0}}}}"#,
        ),
    ];
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();

    for (plain_json, titled_json) in cases {
        let plain = chartjs::parse(plain_json, false).unwrap();
        let titled = chartjs::parse(titled_json, false).unwrap();
        let plain_geometry = build_model(&plain, &measurer).geometry.unwrap();
        let titled_model = build_model(&titled, &measurer);
        let titled_geometry = titled_model.geometry.unwrap();

        assert_eq!(titled_model.meta.width, plain.width);
        assert_eq!(titled_model.meta.height, plain.height);
        assert!(titled_geometry.plot_area.y > plain_geometry.plot_area.y);
        assert!(titled_geometry.plot_area.h < plain_geometry.plot_area.h);
        assert_eq!(titled_geometry.plot_area.x, plain_geometry.plot_area.x);
        assert_eq!(titled_geometry.plot_area.w, plain_geometry.plot_area.w);
    }
}

#[test]
fn horizontal_line_model_keeps_point_geometry() {
    // A `type: "line"` chart with `indexAxis: "y"` puts categories top to bottom, edge to
    // edge, and values left to right.
    let json = r#"{
        "type":"line",
        "data":{"labels":["A","B","C"],"datasets":[{"data":[1,3,2]}]},
        "options":{"indexAxis":"y","scales":{"x":{"min":0,"max":4}}}
    }"#;
    let spec = chartjs::parse(json, false).unwrap();
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let model = build_model(&spec, &m);
    let geometry = model.geometry.as_ref().expect("horizontal line geometry");
    let points: Vec<(usize, f64, f64)> = geometry
        .elements
        .iter()
        .map(|e| {
            assert_eq!((e.series, e.kind), (0, "line"));
            (e.index, e.nx, e.ny)
        })
        .collect();
    let expected = [(0, 0.25, 0.0), (1, 0.75, 0.5), (2, 0.5, 1.0)];
    assert_eq!(points.len(), expected.len());
    for ((index, nx, ny), (ei, ex, ey)) in points.into_iter().zip(expected) {
        assert_eq!(index, ei);
        assert!(
            (nx - ex).abs() < 1e-9 && (ny - ey).abs() < 1e-9,
            "{nx},{ny}"
        );
    }
}

#[test]
fn horizontal_line_time_axis_model_has_no_offset_padding() {
    // A horizontal line chart puts its time categories edge to edge, so the model's index
    // domain runs from the first label to the last, like the rendered axis.
    let json = r#"{
        "type":"line",
        "data":{"labels":["2024-01-01","2024-01-02","2024-01-03"],"datasets":[{"data":[1,3,2]}]},
        "options":{"indexAxis":"y","scales":{"y":{"type":"time"}}}
    }"#;
    let spec = chartjs::parse(json, false).unwrap();
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let model = build_model(&spec, &m);
    let axes = model.axes.as_ref().unwrap();
    let index = [&axes.x, &axes.y]
        .into_iter()
        .find(|axis| axis.kind == "temporal")
        .expect("temporal index axis");
    let first = parse_rfc3339_millis("timestamp", "2024-01-01T00:00:00Z").unwrap() as f64;
    let last = parse_rfc3339_millis("timestamp", "2024-01-03T00:00:00Z").unwrap() as f64;
    assert_eq!((index.min, index.max), (Some(first), Some(last)));
}

#[cfg(feature = "vegalite")]
#[test]
fn vega_lite_view_geometry_is_measured_on_the_resolved_canvas() {
    let spec = vegalite::parse(
        r#"{"mark":"bar","data":{"values":[{"x":"A","y":1},{"x":"B","y":2}]},
          "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}"#,
        false,
    )
    .unwrap();
    assert_eq!(spec.size_mode, SizeMode::VegaView);
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let model = build_model(&spec, &m);
    let plot = model.geometry.expect("bar geometry").plot_area;
    // The 40 px view, as a share of the whole image.
    let plot_width = plot.w * model.meta.width;
    assert!((plot_width - 40.0).abs() < 0.5, "plot width {plot_width}");
}

#[cfg(feature = "vegalite")]
#[test]
fn titled_vega_lite_views_report_the_rendered_image_size() {
    let spec = vegalite::parse(
        r#"{"mark":"point","width":200,"height":120,"title":"Points",
          "data":{"values":[{"x":1,"y":1}]},
          "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}"#,
        false,
    )
    .unwrap();
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let model = build_model(&spec, &m);
    let size = fulgur_chart::layout::chart_size(&spec, &m);
    assert_eq!(
        (model.meta.width, model.meta.height),
        (size.width, size.height)
    );
}

#[test]
fn matrix_cells_keep_the_index_of_their_datum() {
    // The first datum has no position and draws nothing.
    let json =
        r#"{"type":"matrix","data":{"datasets":[{"data":[{"x":null,"y":1},{"x":2,"y":1}]}]}}"#;
    let spec = chartjs::parse(json, true).unwrap();
    let model = build_model(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    let elements = model.geometry.unwrap().elements;
    assert_eq!(elements.len(), 1);
    assert_eq!((elements[0].kind, elements[0].index), ("cell", 1));
}

#[test]
fn matrix_model_reports_the_color_of_each_cell() {
    let json = r##"{"type":"matrix","data":{"datasets":[{"data":[{"x":1,"y":1},{"x":2,"y":1}],
        "backgroundColor":["#ff0000","#0000ff"],"borderColor":["#00ff00","#000000"],
        "borderWidth":1}]}}"##;
    let spec = chartjs::parse(json, true).unwrap();
    let model = build_model(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    assert_eq!(model.series[0].fill, ["rgba(255,0,0,1)", "rgba(0,0,255,1)"]);
    assert_eq!(model.series[0].stroke, ["rgba(0,255,0,1)", "rgba(0,0,0,1)"]);
}

#[test]
fn matrix_model_colors_follow_the_data_index() {
    // The middle datum has no position, so it draws no cell and its color is clear; the
    // color lists still line up with `elements[].index`.
    let json = r##"{"type":"matrix","data":{"datasets":[{"label":"m","width":10,"height":10,
        "backgroundColor":["#ff0000","#00ff00","#0000ff"],
        "data":[{"x":1,"y":1},{"x":null,"y":2},{"x":3,"y":3}]}]},
        "options":{"scales":{"x":{"type":"linear"},"y":{"type":"linear"}}}}"##;
    let spec = chartjs::parse(json, false).unwrap();
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let model = build_model(&spec, &m);
    assert_eq!(
        model.series[0].fill,
        ["rgba(255,0,0,1)", "rgba(0,0,0,0)", "rgba(0,0,255,1)"]
    );
    let indices: Vec<usize> = model
        .geometry
        .as_ref()
        .unwrap()
        .elements
        .iter()
        .map(|element| element.index)
        .collect();
    assert_eq!(indices, [0, 2]);
}
