//! スタイル値経由の資源増幅を入力 guard が拒否することの回帰テスト。

use fulgur_chart::frontend::chartjs;
use fulgur_chart::guard::{InputLimits, validate_spec};
use fulgur_chart::ir::{ChartKind, ChartSpec, VegaCompositionNode};

fn check(json: &str) -> Result<(), String> {
    let spec = chartjs::parse(json, false).expect("parse");
    validate_spec(&spec, &InputLimits::default())
}

#[test]
fn small_baseline_specs_still_pass() {
    check(r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
        "options":{"scales":{"x":{"border":{"dash":[4,2]},"grid":{"drawTicks":true,"tickLength":12}}},
        "plugins":{"legend":{"labels":{"font":{"family":"Noto Sans JP","weight":"bold"}}}}}}"#)
    .unwrap();
    check(r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"pointRadius":40}]}}"#)
        .unwrap();
}

// FCHART-23
#[test]
fn rejects_oversized_axis_border_dash() {
    let dash = vec!["1"; 65].join(",");
    let json = format!(
        r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[{{"data":[1]}}]}},
        "options":{{"scales":{{"x":{{"border":{{"dash":[{dash}]}}}}}}}}}}"#
    );
    let err = check(&json).unwrap_err();
    assert!(err.contains("border.dash"), "{err}");
}

// FCHART-18
#[test]
fn rejects_huge_tick_length() {
    let err = check(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]}]},
        "options":{"scales":{"y":{"grid":{"drawTicks":true,"tickLength":10000000}}}}}"#,
    )
    .unwrap_err();
    assert!(err.contains("tickLength"), "{err}");
}

// FCHART-14
#[test]
fn rejects_legend_font_amplified_by_entries() {
    let labels = vec!["\"a\""; 10_000].join(",");
    let data = vec!["1"; 10_000].join(",");
    let family = "f".repeat(4_000);
    let json = format!(
        r#"{{"type":"pie","data":{{"labels":[{labels}],"datasets":[{{"data":[{data}]}}]}},
        "options":{{"plugins":{{"legend":{{"labels":{{"font":{{"family":"{family}"}}}}}}}}}}}}"#
    );
    let err = check(&json).unwrap_err();
    assert!(err.contains("legend label font"), "{err}");
}

#[test]
fn rejects_overlong_legend_font_string() {
    let family = "f".repeat(5_000);
    let json = format!(
        r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[{{"data":[1]}}]}},
        "options":{{"plugins":{{"legend":{{"labels":{{"font":{{"family":"{family}"}}}}}}}}}}}}"#
    );
    let err = check(&json).unwrap_err();
    assert!(err.contains("labels.font.family"), "{err}");
}

// FCHART-22
#[test]
fn rejects_huge_total_marker_area() {
    let labels = vec!["\"a\""; 2_000].join(",");
    let data = vec!["1"; 2_000].join(",");
    let json = format!(
        r#"{{"type":"line","width":8000,"height":8000,"data":{{"labels":[{labels}],
        "datasets":[{{"data":[{data}],"pointRadius":30000}}]}}}}"#
    );
    let err = check(&json).unwrap_err();
    assert!(err.contains("marker area"), "{err}");
}

// FCHART-54
#[test]
fn rejects_oversized_marker_radius_in_mixed_chart() {
    let err = check(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[
            {"type":"bar","data":[1]},
            {"type":"line","data":[1],"pointRadius":10000000,"pointStyle":"crossRot"}]},
        "options":{"plugins":{"decimation":{"enabled":true,"threshold":-1}}}}"#,
    )
    .unwrap_err();
    assert!(err.contains("pointRadius"), "{err}");
    let spec = chartjs::parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"type":"bar","data":[1]},{"type":"line","data":[1]}]}}"#,
        false,
    )
    .unwrap();
    assert!(matches!(
        spec.kind,
        fulgur_chart::ir::ChartKind::Mixed { .. }
    ));
}

// FCHART-40
#[test]
fn rejects_color_arrays_far_larger_than_data() {
    let colors = vec!["\"#fff\""; 2_000_001].join(",");
    let json = format!(
        r#"{{"type":"scatter","data":{{"datasets":[{{"data":[{{"x":1,"y":1}}],"backgroundColor":[{colors}]}}]}}}}"#
    );
    let err = check(&json).unwrap_err();
    assert!(err.contains("color entries"), "{err}");
}

// FCHART-22: mixed chart の bar dataset はマーカーを描かないので、未使用の pointRadius で
// 拒否しない。
#[test]
fn mixed_bar_dataset_point_radius_does_not_count_as_markers() {
    let labels = vec!["\"a\""; 2_000].join(",");
    let data = vec!["1"; 2_000].join(",");
    let json = format!(
        r#"{{"type":"bar","width":8000,"height":8000,"data":{{"labels":[{labels}],"datasets":[
            {{"type":"bar","data":[{data}],"pointRadius":1000}},
            {{"type":"line","data":[1]}}]}}}}"#
    );
    check(&json).unwrap();
}

fn square_values(n: usize) -> String {
    (0..n)
        .map(|i| format!(r#"{{"a":{i},"b":{i}}}"#))
        .collect::<Vec<_>>()
        .join(",")
}

fn square_leaf(n: usize) -> String {
    format!(
        r#"{{"mark":"square","data":{{"values":[{}]}},
        "encoding":{{"x":{{"field":"a","type":"quantitative"}},"y":{{"field":"b","type":"quantitative"}},
        "size":{{"field":"a","type":"quantitative"}}}}}}"#,
        square_values(n)
    )
}

/// Vega-Lite frontend は square の size を既定レンジに収めるため、IR を直接組む呼び出し側を
/// 想定して `point.r`(半辺長)を巨大値に書き換える。
fn inflate_square_half_sides(spec: &mut ChartSpec, half_side: f64) {
    fn visit(node: &mut VegaCompositionNode, half_side: f64) {
        match node {
            VegaCompositionNode::Unit(leaf) => inflate_square_half_sides(&mut leaf.spec, half_side),
            VegaCompositionNode::Layer(layer) => {
                for child in &mut layer.children {
                    visit(child, half_side);
                }
            }
            VegaCompositionNode::HConcat(_) | VegaCompositionNode::VConcat(_) => {}
        }
    }
    if let ChartKind::VegaComposition(root) = &mut spec.kind {
        visit(root, half_side);
    }
    for series in &mut spec.series {
        for point in &mut series.points {
            point.r = Some(half_side);
        }
    }
}

fn parse_vegalite(json: &str) -> ChartSpec {
    fulgur_chart::frontend::vegalite::parse(json, false).expect("parse")
}

// FCHART-22: square マーカーも合計面積の上限に含める。
#[test]
fn rejects_huge_total_square_marker_area() {
    let mut spec = parse_vegalite(&format!(
        r#"{{"width":8000,"height":8000,{}"#,
        &square_leaf(2_000)[1..]
    ));
    assert!(matches!(spec.kind, ChartKind::Square));
    validate_spec(&spec, &InputLimits::default()).unwrap();
    inflate_square_half_sides(&mut spec, 30_000.0);
    let err = validate_spec(&spec, &InputLimits::default()).unwrap_err();
    assert!(err.contains("marker area"), "{err}");
}

// FCHART-22: composition の各 leaf が単体で上限内でも、合計マーカー面積で制限する。
#[test]
fn rejects_total_marker_area_across_composition() {
    let mut single = parse_vegalite(&format!(
        r#"{{"width":8000,"height":8000,"layer":[{}]}}"#,
        square_leaf(10)
    ));
    // 1 leaf: 10 個 × キャンバス面積 6.4e7 = 6.4e8 < 1e9 なので単体では通る。
    inflate_square_half_sides(&mut single, 30_000.0);
    validate_spec(&single, &InputLimits::default()).unwrap();

    let mut doubled = parse_vegalite(&format!(
        r#"{{"width":8000,"height":8000,"layer":[{},{}]}}"#,
        square_leaf(10),
        square_leaf(10)
    ));
    inflate_square_half_sides(&mut doubled, 30_000.0);
    let err = validate_spec(&doubled, &InputLimits::default()).unwrap_err();
    assert!(err.contains("marker area"), "{err}");
}

// FCHART-14: 系列ベースの凡例はカテゴリ数ではなく系列数だけ font を複製する。
#[test]
fn series_legend_font_bound_ignores_category_count() {
    let labels = vec!["\"a\""; 30_000].join(",");
    let data = vec!["1"; 30_000].join(",");
    let family = "f".repeat(4_000);
    let json = format!(
        r#"{{"type":"line","data":{{"labels":[{labels}],"datasets":[{{"label":"s","data":[{data}]}}]}},
        "options":{{"plugins":{{"legend":{{"labels":{{"font":{{"family":"{family}"}}}}}}}}}}}}"#
    );
    check(&json).unwrap();
}

// FCHART-22: カテゴリ数を超える末尾の値は描画されないので、マーカー面積に数えない。
#[test]
fn values_beyond_categories_do_not_count_as_markers() {
    let data = vec!["1"; 2_000].join(",");
    let json = format!(
        r#"{{"type":"line","width":8000,"height":8000,"data":{{"labels":["a"],
        "datasets":[{{"data":[{data}],"pointRadius":1000}}]}}}}"#
    );
    check(&json).unwrap();
}

// FCHART-14: 凡例非表示なら font は複製されないので展開量で拒否しない。
#[test]
fn hidden_legend_skips_font_expansion_budget() {
    let labels = vec!["\"a\""; 10_000].join(",");
    let data = vec!["1"; 10_000].join(",");
    let family = "f".repeat(4_000);
    let json = format!(
        r#"{{"type":"pie","data":{{"labels":[{labels}],"datasets":[{{"data":[{data}]}}]}},
        "options":{{"plugins":{{"legend":{{"display":false,"labels":{{"font":{{"family":"{family}"}}}}}}}}}}}}"#
    );
    check(&json).unwrap();
}

// FCHART-14: composition の各 leaf の凡例 font 展開量も合算して制限する。
#[test]
fn rejects_legend_font_expansion_across_composition() {
    fn set_legend_font(node: &mut VegaCompositionNode, family: &str) {
        match node {
            VegaCompositionNode::Unit(leaf) => {
                leaf.spec.legend = fulgur_chart::ir::LegendPos::Right;
                leaf.spec.legend_options.labels_font_family = Some(family.to_string());
                // 凡例は名前付き系列があるときだけ描かれる。
                for series in &mut leaf.spec.series {
                    series.name = "s".to_string();
                }
            }
            VegaCompositionNode::Layer(layer) => {
                for child in &mut layer.children {
                    set_legend_font(child, family);
                }
            }
            VegaCompositionNode::HConcat(_) | VegaCompositionNode::VConcat(_) => {}
        }
    }
    let family = "f".repeat(3_000);
    let limits = InputLimits {
        max_total_text_bytes: 5_000,
        ..InputLimits::default()
    };
    let build = |leaves: usize| {
        let layer = vec![square_leaf(3); leaves].join(",");
        let mut spec = parse_vegalite(&format!(r#"{{"layer":[{layer}]}}"#));
        if let ChartKind::VegaComposition(root) = &mut spec.kind {
            set_legend_font(root, &family);
        }
        spec
    };
    validate_spec(&build(1), &limits).unwrap();
    let err = validate_spec(&build(2), &limits).unwrap_err();
    assert!(err.contains("legend label font"), "{err}");
}

// FCHART-22: `pointStyle: false` はマーカーを描かないのでマーカー面積に数えない。
#[test]
fn hidden_point_style_does_not_count_as_markers() {
    let labels = vec!["\"a\""; 2_000].join(",");
    let data = vec!["1"; 2_000].join(",");
    let json = format!(
        r#"{{"type":"line","width":8000,"height":8000,"data":{{"labels":[{labels}],
        "datasets":[{{"data":[{data}],"pointRadius":1000,"pointStyle":false}}]}}}}"#
    );
    check(&json).unwrap();
}

// FCHART-22: Square は layout が pointStyle を無視して常に Rect で描くので、
// `Hidden` を指定してもマーカー面積の予算から外さない。
#[test]
fn square_hidden_point_style_still_counts_as_markers() {
    let mut spec = parse_vegalite(&format!(
        r#"{{"width":8000,"height":8000,{}"#,
        &square_leaf(2_000)[1..]
    ));
    inflate_square_half_sides(&mut spec, 30_000.0);
    for series in &mut spec.series {
        series.line_style = Some(Box::new(fulgur_chart::ir::DatasetLineStyle {
            show_line: false,
            point_style: Some(fulgur_chart::ir::DatasetPointStyle::Hidden),
            border_dash: Vec::new(),
            border_dash_offset: 0.0,
            chartjs: true,
            line_width: None,
            absent_categories: Vec::new(),
            points: Default::default(),
            cap: Default::default(),
            join: Default::default(),
            clip: None,
        }));
    }
    let err = validate_spec(&spec, &InputLimits::default()).unwrap_err();
    assert!(err.contains("marker area"), "{err}");
}

// FCHART-22: Chart.js draws `pointStyle: "rect"` inscribed in the point circle
// (half side r·√½), so it counts like a circle; only a larger radius trips the budget.
#[test]
fn chartjs_rect_point_style_counts_inscribed_marker_area() {
    let spec = |style: &str, radius: u32| {
        let labels = vec!["\"a\""; 300].join(",");
        let data = vec!["1"; 300].join(",");
        format!(
            r#"{{"type":"line","width":8000,"height":8000,"data":{{"labels":[{labels}],
            "datasets":[{{"data":[{data}],"pointRadius":{radius},"pointStyle":"{style}"}}]}}}}"#
        )
    };
    // 300 × π × 1000² ≈ 9.4e8 < 1e9 for both; 300 × π × 1100² ≈ 1.14e9 > 1e9.
    check(&spec("circle", 1000)).unwrap();
    check(&spec("rect", 1000)).unwrap();
    check(&spec("rectRounded", 1000)).unwrap();
    let err = check(&spec("rect", 1100)).unwrap_err();
    assert!(err.contains("marker area"), "{err}");
}

// FCHART-18: 名前付き系列も凡例タイトルもなければ凡例は描かれないので、
// フォント属性の展開量に数えない。
#[test]
fn unnamed_series_skip_legend_font_expansion_budget() {
    let family = "f".repeat(3_000);
    let limits = InputLimits {
        max_total_text_bytes: 5_000,
        ..InputLimits::default()
    };
    let json = format!(
        r#"{{"type":"line","data":{{"labels":["a"],"datasets":[{{"data":[1]}},{{"data":[2]}}]}},
        "options":{{"plugins":{{"legend":{{"labels":{{"font":{{"family":"{family}"}}}}}}}}}}}}"#
    );
    let mut spec = chartjs::parse(&json, false).expect("parse");
    for series in &mut spec.series {
        series.name.clear();
    }
    validate_spec(&spec, &limits).unwrap();
    spec.series[0].name = "s".to_string();
    let err = validate_spec(&spec, &limits).unwrap_err();
    assert!(err.contains("legend label font"), "{err}");
}

// FCHART-54: Mixed の line dataset でも、カテゴリ範囲外の値しかなければマーカーを描かない。
#[test]
fn mixed_values_beyond_categories_skip_point_radius_check() {
    check(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"type":"bar","data":[1]},
        {"type":"line","data":[null,1],"pointRadius":40000}]}}"#,
    )
    .unwrap();
}

// FCHART-18: pie のカテゴリがすべて空でタイトルもなければ凡例は描かれないので数えない。
#[test]
fn empty_pie_categories_skip_legend_font_expansion_budget() {
    let labels = vec!["\"\""; 10_000].join(",");
    let data = vec!["1"; 10_000].join(",");
    let family = "f".repeat(4_000);
    let json = format!(
        r#"{{"type":"pie","data":{{"labels":[{labels}],"datasets":[{{"data":[{data}]}}]}},
        "options":{{"plugins":{{"legend":{{"labels":{{"font":{{"family":"{family}"}}}}}}}}}}}}"#
    );
    check(&json).unwrap();
}

// FCHART-22: bubble の負の `r` は layout で既定半径 5 に置き換わるので、その面積で数える。
#[test]
fn negative_bubble_radius_counts_default_marker_area() {
    let mut spec = chartjs::parse(
        r#"{"type":"bubble","width":8000,"height":8000,"options":{"maintainAspectRatio":false},
        "data":{"datasets":[{"data":[{"x":1,"y":1,"r":1}]}]}}"#,
        false,
    )
    .expect("parse");
    let point = |r: f64| fulgur_chart::ir::Point {
        x: 1.0,
        y: 1.0,
        r: Some(r),
    };
    // 15 × キャンバス面積 6.4e7 = 9.6e8。残り 4e7 を半径 5 の点 600,000 個(≈4.7e7)で超える。
    let mut points = vec![point(30_000.0); 15];
    points.extend(std::iter::repeat_n(point(0.0), 600_000));
    spec.series[0].points = points.clone();
    validate_spec(&spec, &InputLimits::default()).unwrap();
    for p in points.iter_mut().skip(15) {
        p.r = Some(-1.0);
    }
    spec.series[0].points = points;
    let err = validate_spec(&spec, &InputLimits::default()).unwrap_err();
    assert!(err.contains("marker area"), "{err}");
}

// FCHART-22: Mixed の line dataset は `points` を描かないので、マーカー面積に数えない。
#[test]
fn mixed_points_do_not_count_as_markers() {
    let mut spec = chartjs::parse(
        r#"{"type":"bar","width":8000,"height":8000,"data":{"labels":["a"],"datasets":[
        {"type":"bar","data":[1]},{"type":"line","data":[null],"pointRadius":30000}]}}"#,
        false,
    )
    .expect("parse");
    spec.series[1].points = vec![
        fulgur_chart::ir::Point {
            x: 1.0,
            y: 1.0,
            r: None,
        };
        16
    ];
    validate_spec(&spec, &InputLimits::default()).unwrap();
}

// A bubble dataset mixed into a scatter chart is sized by its `r`, so the radius limit and
// the marker area budget follow each dataset's type, not the chart's.
#[test]
fn bubble_dataset_on_scatter_chart_is_guarded_by_r() {
    let err = check(
        r#"{"type":"scatter","data":{"datasets":[
        {"type":"bubble","data":[{"x":1,"y":1,"r":40000}]}]}}"#,
    )
    .unwrap_err();
    assert!(err.contains("point.r"), "{err}");

    let mut spec = chartjs::parse(
        r#"{"type":"scatter","width":8000,"height":8000,"options":{"maintainAspectRatio":false},
        "data":{"datasets":[{"type":"bubble","data":[{"x":1,"y":1,"r":1}]}]}}"#,
        false,
    )
    .expect("parse");
    // 16 canvas-sized bubbles (16 × 6.4e7) exceed the 1e9 budget.
    spec.series[0].points = vec![
        fulgur_chart::ir::Point {
            x: 1.0,
            y: 1.0,
            r: Some(30_000.0),
        };
        16
    ];
    let err = validate_spec(&spec, &InputLimits::default()).unwrap_err();
    assert!(err.contains("marker area"), "{err}");
}

// Conversely a scatter dataset on a bubble chart ignores `r` and uses `pointRadius`.
#[test]
fn scatter_dataset_on_bubble_chart_is_guarded_by_point_radius() {
    let err = check(
        r#"{"type":"bubble","data":{"datasets":[
        {"type":"scatter","pointRadius":40000,"data":[{"x":1,"y":1,"r":1}]}]}}"#,
    )
    .unwrap_err();
    assert!(err.contains("pointRadius"), "{err}");
}

// Scatter / bubble datasets on a bar chart draw their points, so they are guarded too.
#[test]
fn category_point_datasets_are_guarded() {
    let err = check(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]},
        {"type":"bubble","data":[{"x":"a","y":1,"r":40000}]}]}}"#,
    )
    .unwrap_err();
    assert!(err.contains("point.r"), "{err}");
    let err = check(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]},
        {"type":"scatter","pointRadius":40000,"data":[{"x":"a","y":1}]}]}}"#,
    )
    .unwrap_err();
    assert!(err.contains("pointRadius"), "{err}");

    let mut spec = chartjs::parse(
        r#"{"type":"bar","width":8000,"height":8000,"options":{"maintainAspectRatio":false},"data":{"labels":["a"],"datasets":[
        {"data":[1]},{"type":"bubble","data":[{"x":"a","y":1,"r":1}]}]}}"#,
        false,
    )
    .expect("parse");
    spec.series[1].points = vec![
        fulgur_chart::ir::Point {
            x: 0.0,
            y: 1.0,
            r: Some(30_000.0),
        };
        16
    ];
    let err = validate_spec(&spec, &InputLimits::default()).unwrap_err();
    assert!(err.contains("marker area"), "{err}");
}

// A Chart.js point outline straddles the marker edge, so it widens the counted area.
#[test]
fn point_border_width_counts_toward_marker_area() {
    let spec = |width: &str| {
        let labels = vec!["\"a\""; 300].join(",");
        let data = vec!["1"; 300].join(",");
        format!(
            r#"{{"type":"line","width":8000,"height":8000,"data":{{"labels":[{labels}],
            "datasets":[{{"data":[{data}],"pointRadius":1000,"pointBorderWidth":{width}}}]}}}}"#
        )
    };
    // 300 × π × 1000² ≈ 9.4e8 < 1e9; with a 200px outline 300 × π × 1100² ≈ 1.14e9.
    check(&spec("1")).unwrap();
    let err = check(&spec("200")).unwrap_err();
    assert!(err.contains("marker area"), "{err}");
}

// Each marker is charged its own indexed outline, not the dataset's widest one.
#[test]
fn point_border_width_arrays_charge_each_marker_its_own_outline() {
    let labels = vec!["\"a\""; 300].join(",");
    let data = vec!["1"; 300].join(",");
    let mut widths = vec!["1"; 300];
    widths[0] = "200";
    let widths = widths.join(",");
    let json = format!(
        r#"{{"type":"line","width":8000,"height":8000,"data":{{"labels":[{labels}],
        "datasets":[{{"data":[{data}],"pointRadius":1000,"pointBorderWidth":[{widths}]}}]}}}}"#
    );
    // ≈ 299 × π × 1000.5² + π × 1100² ≈ 9.45e8 < 1e9.
    check(&json).unwrap();
}

// Zero-radius markers are not drawn, so a wide outline on them costs nothing.
#[test]
fn zero_radius_markers_skip_the_outline_budget() {
    let labels = vec!["\"a\""; 20].join(",");
    let data = vec!["1"; 20].join(",");
    let json = format!(
        r#"{{"type":"line","width":8000,"height":8000,"data":{{"labels":[{labels}],
        "datasets":[{{"data":[{data}],"pointRadius":0,"pointBorderWidth":30000}}]}}}}"#
    );
    check(&json).unwrap();
}

#[test]
fn hidden_datasets_count_toward_series_and_label_limits() {
    let long = "x".repeat(4_097);
    let json = format!(
        r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[{{"data":[1]}},
        {{"label":"{long}","data":[2],"hidden":true}}]}}}}"#
    );
    assert!(check(&json).is_err());

    let hidden = (0..1_001)
        .map(|i| format!(r#"{{"label":"d{i}","data":[1],"hidden":true}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[{hidden}]}}}}"#);
    assert!(check(&json).is_err());
}

#[test]
fn radar_point_radii_are_bounded() {
    let json = r#"{"type":"radar","data":{"labels":["a","b","c"],
        "datasets":[{"data":[1,2,3],"pointRadius":32769}]}}"#;
    assert!(check(json).is_err());
    let values = vec!["1"; 4_000].join(",");
    let labels = (0..4_000)
        .map(|i| format!("\"{i}\""))
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(
        r#"{{"type":"radar","options":{{"maintainAspectRatio":false}},"data":{{"labels":[{labels}],
        "datasets":[{{"data":[{values}],"pointRadius":1000}}]}}}}"#
    );
    assert!(check(&json).is_err());
    check(
        r#"{"type":"radar","data":{"labels":["a","b","c"],
        "datasets":[{"data":[1,2,3],"pointRadius":6}]}}"#,
    )
    .unwrap();
}

#[test]
fn hidden_pie_rings_count_toward_the_series_limit() {
    let hidden = (0..1_001)
        .map(|_| r#"{"data":[1],"hidden":true}"#)
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(
        r#"{{"type":"doughnut","data":{{"labels":["a"],"datasets":[{{"data":[1]}},{hidden}]}}}}"#
    );
    assert!(check(&json).is_err());
}

#[test]
fn a_hidden_first_rings_colors_count_toward_the_color_limit() {
    let spec = chartjs::parse(
        r##"{"type":"doughnut","data":{"labels":["a"],"datasets":[
          {"data":[1],"backgroundColor":["#f00","#0f0","#00f"],"hidden":true},
          {"data":[1],"backgroundColor":["#f00"],"borderColor":["#000"]}]}}"##,
        true,
    )
    .unwrap();
    let limits = InputLimits {
        max_total_data_points: 2,
        ..InputLimits::default()
    };
    assert!(validate_spec(&spec, &limits).is_err());
}
