//! Chart.js dataset `hidden`: hidden datasets are left out of the chart (scales, bar slots,
//! stacks and drawing) and keep nothing but their place in the color order.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::{AreaFillTarget, ChartKind, ChartSpec};
use fulgur_chart::layout::build_scene;
use fulgur_chart::text::TextMeasurer;

fn parse(json: &str, strict: bool) -> ChartSpec {
    chartjs::parse(json, strict).unwrap()
}

fn names(spec: &ChartSpec) -> Vec<&str> {
    spec.series
        .iter()
        .map(|series| series.name.as_str())
        .collect()
}

fn bar(hidden: &str) -> String {
    format!(
        r#"{{"type":"bar","data":{{"labels":["a","b","c"],"datasets":[
          {{"label":"A","data":[1,2,3]}},
          {{"label":"B","data":[10,20,30]{hidden}}},
          {{"label":"C","data":[3,2,1]}}]}},
          "options":{{"scales":{{"x":{{"stacked":true}},"y":{{"stacked":true}}}}}}}}"#
    )
}

#[test]
fn hidden_datasets_are_dropped_and_keep_the_color_order() {
    let shown = parse(&bar(""), true);
    let hidden = parse(&bar(r#","hidden":true"#), true);
    assert_eq!(names(&hidden), ["A", "C"]);
    // C keeps the third default color, as Chart.js colors datasets by their index.
    assert_eq!(hidden.series[1].fill, shown.series[2].fill);
    assert_eq!(parse(&bar(r#","hidden":false"#), true).series.len(), 3);
}

#[test]
fn hidden_datasets_leave_the_value_scale() {
    // With B stacked in, the axis would reach 36; without it, it tops out at 4.
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&parse(&bar(r#","hidden":true"#), true), &measurer);
    let svg_labels: Vec<String> = scene
        .items
        .iter()
        .filter_map(|item| match item {
            fulgur_chart::scene::Prim::Text { content, .. } => Some(content.clone()),
            fulgur_chart::scene::Prim::StyledText(text) => Some(text.content.clone()),
            _ => None,
        })
        .collect();
    assert!(
        svg_labels.iter().any(|label| label == "4.0"),
        "{svg_labels:?}"
    );
    assert!(
        !svg_labels.iter().any(|label| label == "35"),
        "{svg_labels:?}"
    );
}

#[test]
fn lenient_mode_reads_hidden_as_javascript_truthiness() {
    assert_eq!(
        names(&parse(&bar(r#","hidden":1"#), false)),
        ["A", "C"],
        "1 is truthy"
    );
    assert_eq!(names(&parse(&bar(r##","hidden":"""##), false)).len(), 3);
    assert!(chartjs::parse(&bar(r#","hidden":1"#), true).is_err());
}

fn fills(b_fill: &str, c_fill: &str) -> ChartSpec {
    parse(
        &format!(
            r#"{{"type":"line","data":{{"labels":["a","b"],"datasets":[
              {{"label":"A","data":[1,2]}},
              {{"label":"B","data":[3,4],"hidden":true,"fill":{b_fill}}},
              {{"label":"C","data":[5,6],"fill":{c_fill}}}]}}}}"#
        ),
        true,
    )
}

#[test]
fn fills_aimed_at_hidden_datasets_follow_their_fill() {
    // Chart.js filler `_resolveTarget`: B is hidden, so C takes B's own fill.
    let origin = fills(r#""origin""#, r#""-1""#);
    assert_eq!(names(&origin), ["A", "C"]);
    let target = origin.series[1].area_fill.as_ref().unwrap().target;
    assert_eq!(target, AreaFillTarget::Origin);

    let to_a = fills("0", "1");
    let target = to_a.series[1].area_fill.as_ref().unwrap().target;
    assert_eq!(target, AreaFillTarget::Dataset(0));

    // B does not fill, so neither does C.
    let none = fills("false", "1");
    assert!(none.series[1].area_fill.is_none());
    assert!(!none.series[1].area);

    // A loop back to C gives no fill.
    let looped = fills("2", "1");
    assert!(looped.series[1].area_fill.is_none());
}

#[test]
fn fill_chains_through_several_hidden_datasets_share_their_end() {
    // 0 and 1 are shown. 2 -> 3 -> 1 ends at a shown dataset, 4 -> 5 -> 4 is a loop, and 6
    // aims outside the datasets.
    let spec = |first: &str, second: &str| {
        parse(
            &format!(
                r#"{{"type":"line","data":{{"labels":["a","b"],"datasets":[
                  {{"label":"A","data":[1,2],"fill":{first}}},
                  {{"label":"B","data":[3,4],"fill":{second}}},
                  {{"label":"C","data":[1,1],"hidden":true,"fill":3}},
                  {{"label":"D","data":[1,1],"hidden":true,"fill":1}},
                  {{"label":"E","data":[1,1],"hidden":true,"fill":5}},
                  {{"label":"F","data":[1,1],"hidden":true,"fill":4}},
                  {{"label":"G","data":[1,1],"hidden":true,"fill":9}}]}}}}"#
            ),
            false,
        )
    };
    let target = |spec: &ChartSpec, index: usize| {
        spec.series[index]
            .area_fill
            .as_ref()
            .map(|fill| fill.target)
    };
    let shared = spec("2", "2");
    assert_eq!(target(&shared, 0), Some(AreaFillTarget::Dataset(1)));
    // The same chain leads B back to itself.
    assert_eq!(target(&shared, 1), None);
    let joined = spec("3", "0");
    assert_eq!(target(&joined, 0), Some(AreaFillTarget::Dataset(1)));
    assert_eq!(target(&joined, 1), Some(AreaFillTarget::Dataset(0)));
    let ends = spec("4", "6");
    assert_eq!(target(&ends, 0), None);
    assert_eq!(target(&ends, 1), None);
    assert_eq!(target(&spec("9", "5"), 0), None);
}

#[test]
fn hidden_flags_follow_the_dataset_order() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[
          {"label":"X","data":[1],"order":2},
          {"label":"Y","data":[2],"order":1,"hidden":true},
          {"label":"Z","type":"line","data":[3],"order":0}]}}"#,
        true,
    );
    assert_eq!(names(&spec), ["Z", "X"]);
}

#[test]
fn hidden_rings_leave_doughnuts() {
    let spec = parse(
        r#"{"type":"doughnut","data":{"labels":["a","b"],"datasets":[
          {"label":"A","data":[1,2]},{"label":"B","data":[3,4],"hidden":true}]}}"#,
        true,
    );
    assert_eq!(names(&spec), ["A"]);
}

#[test]
fn charts_with_every_dataset_hidden_still_render() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for json in [
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"label":"A","data":[1],"hidden":true}]}}"#,
        r#"{"type":"line","data":{"labels":["a"],"datasets":[{"label":"A","data":[1],"hidden":true}]}}"#,
        r#"{"type":"pie","data":{"labels":["a"],"datasets":[{"label":"A","data":[1],"hidden":true}]}}"#,
        r#"{"type":"scatter","data":{"datasets":[{"label":"A","data":[{"x":1,"y":1}],"hidden":true}]}}"#,
    ] {
        let spec = parse(json, true);
        assert!(spec.series.is_empty(), "{json}");
        build_scene(&spec, &measurer);
    }
}

#[test]
fn strict_mode_rejects_hidden_where_it_is_not_supported() {
    let radar = r#"{"type":"radar","data":{"labels":["a","b","c"],"datasets":[
        {"label":"A","data":[1,2,3],"hidden":true}]}}"#;
    let error = chartjs::parse(radar, true).unwrap_err().to_string();
    assert!(error.contains("hidden"), "{error}");
    assert_eq!(parse(radar, false).series.len(), 1);
}

/// Legend labels in paint order, each with whether a 2px strike line follows it.
fn legend_labels(json: &str) -> Vec<(String, bool)> {
    use fulgur_chart::scene::Prim;
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&parse(json, true), &measurer);
    let mut labels: Vec<(String, bool)> = Vec::new();
    for item in &scene.items {
        match item {
            Prim::Text { content, .. } if ["A", "B", "C"].contains(&content.as_str()) => {
                labels.push((content.clone(), false));
            }
            Prim::Line {
                stroke_width,
                y1,
                y2,
                ..
            } if *stroke_width == 2.0 && y1 == y2 => {
                if let Some(last) = labels.last_mut() {
                    last.1 = true;
                }
            }
            _ => {}
        }
    }
    labels
}

#[test]
fn hidden_datasets_keep_a_struck_through_legend_entry() {
    let expected = vec![
        ("A".to_string(), false),
        ("B".to_string(), true),
        ("C".to_string(), false),
    ];
    assert_eq!(legend_labels(&bar(r#","hidden":true"#)), expected);
    let right = bar(r#","hidden":true"#).replace(
        r#""options":{"#,
        r#""options":{"plugins":{"legend":{"position":"right"}},"#,
    );
    assert_eq!(legend_labels(&right), expected);
    let line = r#"{"type":"line","data":{"labels":["a"],"datasets":[
        {"label":"A","data":[1],"hidden":true},{"label":"B","data":[2]}]}}"#;
    assert_eq!(
        legend_labels(line),
        vec![("A".to_string(), true), ("B".to_string(), false)]
    );
}

#[test]
fn pie_legends_list_labels_not_hidden_rings() {
    let spec = parse(
        r#"{"type":"doughnut","data":{"labels":["a","b"],"datasets":[
          {"label":"A","data":[1,2]},{"label":"B","data":[3,4],"hidden":true}]}}"#,
        true,
    );
    assert!(spec.legend_options.hidden_entries.is_empty());
}

#[test]
fn hidden_rings_take_their_geometry_options_with_them() {
    let spec = parse(
        r#"{"type":"doughnut","data":{"labels":["a","b"],"datasets":[
            {"label":"A","data":[1,2],"spacing":40,"hidden":true},
            {"label":"B","data":[3,4],"spacing":2}]}}"#,
        true,
    );
    match &spec.kind {
        ChartKind::Pie {
            dataset_options, ..
        } => {
            assert_eq!(dataset_options.len(), 1);
            assert_eq!(dataset_options[0].spacing, 2.0);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn hidden_only_legends_survive_on_scatter_and_horizontal_bars() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for json in [
        r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":2}]},
            {"label":"Hidden","data":[{"x":2,"y":3}],"hidden":true}]}}"#,
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]},
            {"label":"Hidden","data":[2],"hidden":true}]},"options":{"indexAxis":"y"}}"#,
    ] {
        let scene = build_scene(&parse(json, true), &measurer);
        let has_label = scene.items.iter().any(|item| match item {
            fulgur_chart::scene::Prim::Text { content, .. } => content == "Hidden",
            fulgur_chart::scene::Prim::StyledText(text) => text.content == "Hidden",
            _ => false,
        });
        assert!(has_label, "{json}");
    }
}

#[test]
fn pie_legends_keep_the_colors_of_a_hidden_first_ring() {
    // Chart.js colors pie legend labels from dataset 0 (`getDatasetMeta(0)`), hidden or not.
    let spec = parse(
        r##"{"type":"doughnut","data":{"labels":["a","b"],"datasets":[
          {"data":[1,2],"backgroundColor":["#ff0000","#00ff00"],"hidden":true},
          {"data":[3,4],"backgroundColor":["#0000ff","#ffff00"]}]}}"##,
        true,
    );
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let svg = fulgur_chart::svg::render_svg(&build_scene(&spec, &measurer), "sans-serif");
    for color in ["#ff0000", "#00ff00", "#0000ff", "#ffff00"] {
        assert_eq!(
            svg.matches(&format!("fill=\"{color}\"")).count(),
            1,
            "{color}: {svg}"
        );
    }
}
