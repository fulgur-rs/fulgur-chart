use fulgur_chart::frontend::chartjs;
use fulgur_chart::render::render_chart;

fn render(json: &str) -> String {
    render_chart(&chartjs::parse(json, false).unwrap())
}

#[test]
fn vertical_bar_datalabels_render_values() {
    let json = r#"{
      "type":"bar",
      "data":{"labels":["1月","2月","3月"],"datasets":[{"data":[123,87,151]}]},
      "options":{"plugins":{"datalabels":{"display":true}}}
    }"#;
    let svg = render(json);
    // 123/87 は奇数・非5倍数。nice_ticks の目盛り(丸い値)にもカテゴリ名にも
    // 一致しないため、この部分文字列はデータラベル由来とのみ判定できる。
    assert!(
        svg.contains(">123</text>"),
        "datalabel 123 が描画されること"
    );
    assert!(svg.contains(">87</text>"));
}

#[test]
fn vertical_bar_datalabels_render_negative_value() {
    let json = r#"{
      "type":"bar",
      "data":{"labels":["a"],"datasets":[{"data":[-87]}]},
      "options":{"plugins":{"datalabels":{"display":true}}}
    }"#;
    // 負値分岐(棒下端の下にラベル)の検証。-87 は nice_ticks 目盛りにならない番兵。
    assert!(render(json).contains(">-87</text>"));
}

#[test]
fn vertical_bar_without_datalabels_has_no_value_text() {
    let json = r#"{
      "type":"bar",
      "data":{"labels":["1月"],"datasets":[{"data":[123]}]}
    }"#;
    // 123 はどの nice_ticks 目盛りにも出ない値なので、無効時は SVG に現れない。
    assert!(
        !render(json).contains(">123</text>"),
        "無効時は値ラベルを描かない"
    );
}

#[test]
fn horizontal_bar_datalabels_render_values() {
    let json = r#"{
      "type":"bar",
      "data":{"labels":["a","b"],"datasets":[{"data":[123,87]}]},
      "options":{"indexAxis":"y","plugins":{"datalabels":{"display":true}}}
    }"#;
    let svg = render(json);
    assert!(svg.contains(">123</text>"));
    assert!(svg.contains(">87</text>"));
}

#[test]
fn line_datalabels_render_values() {
    let json = r#"{
      "type":"line",
      "data":{"labels":["a","b","c"],"datasets":[{"data":[123,87,151]}]},
      "options":{"plugins":{"datalabels":{"display":true}}}
    }"#;
    let svg = render(json);
    assert!(svg.contains(">123</text>"));
    assert!(svg.contains(">87</text>"));
}

#[test]
fn pie_datalabels_render_values() {
    let json = r#"{
      "type":"pie",
      "data":{"labels":["a","b","c"],"datasets":[{"data":[30,50,20]}]},
      "options":{"plugins":{"datalabels":{"display":true}}}
    }"#;
    let svg = render(json);
    assert!(svg.contains(">30</text>"));
    assert!(svg.contains(">50</text>"));
    assert!(svg.contains(">20</text>"));
}

#[test]
fn bar_datalabels_skip_missing_values() {
    // categories(3) > values(1): 欠損カテゴリに spurious な "0" ラベルを描かない。
    let json = r#"{
      "type":"bar",
      "data":{"labels":["a","b","c"],"datasets":[{"data":[123]}]},
      "options":{"plugins":{"datalabels":{"display":true}}}
    }"#;
    let svg = render(json);
    // ">0</text>" は y 軸の 0 目盛り 1 個のみ。欠損カテゴリの 0 ラベルは出ない。
    let zero_labels = svg.matches(">0</text>").count();
    assert_eq!(
        zero_labels, 1,
        "欠損値にはデータラベルを描かない(0目盛りのみ)"
    );
    assert!(svg.contains(">123</text>"));
}

#[test]
fn doughnut_datalabels_render_values() {
    // A doughnut labels each arc half way between its inner and outer radius.
    let json = r#"{
      "type":"doughnut",
      "data":{"labels":["a","b","c"],"datasets":[{"data":[30,50,20]}]},
      "options":{"plugins":{"datalabels":{"display":true}}}
    }"#;
    let svg = render(json);
    assert!(svg.contains(">30</text>"));
    assert!(svg.contains(">50</text>"));
    assert!(svg.contains(">20</text>"));
}

#[test]
fn pie_datalabels_label_zero_slices_but_not_negative_ones() {
    // Chart.js keeps a zero-width arc for a zero value, and the plugin labels it at the
    // slice's start angle. Negative values are not drawn as slices yet, so they get no
    // label either.
    let json = r#"{
      "type":"pie",
      "data":{"labels":["a","b","c","d"],"datasets":[{"data":[123,0,-5,87]}]},
      "options":{"plugins":{"datalabels":{"display":true}}}
    }"#;
    let svg = render(json);
    assert!(svg.contains(">123</text>"));
    assert!(svg.contains(">87</text>"));
    assert!(svg.contains(">0</text>"), "the zero slice keeps its label");
    assert!(!svg.contains(">-5</text>"));
}

#[test]
fn pie_datalabels_label_slices_of_a_zero_circumference() {
    // With `circumference: 0` every arc has zero width, but the plugin still labels each
    // one at the start angle (chartjs-plugin-datalabels 2.2.0).
    let json = r#"{
      "type":"pie",
      "data":{"labels":["a","b"],"datasets":[{"data":[123,87]}]},
      "options":{"circumference":0,"plugins":{"datalabels":{"display":true}}}
    }"#;
    let svg = render(json);
    assert!(svg.contains(">123</text>"));
    assert!(svg.contains(">87</text>"));
}

#[test]
fn horizontal_bar_datalabels_render_negative_value() {
    // 横棒の負値は左端に Anchor::End で描く分岐の検証。
    let json = r#"{
      "type":"bar",
      "data":{"labels":["a"],"datasets":[{"data":[-87]}]},
      "options":{"indexAxis":"y","plugins":{"datalabels":{"display":true}}}
    }"#;
    assert!(render(json).contains(">-87</text>"));
}

#[test]
fn line_datalabels_skip_missing_values() {
    // categories(3) > values(1): 欠損カテゴリに spurious な "0" ラベルを描かない。
    // line は begin_at_zero=false のため Y 軸に 0 目盛りも現れない。
    let json = r#"{
      "type":"line",
      "data":{"labels":["a","b","c"],"datasets":[{"data":[123]}]},
      "options":{"plugins":{"datalabels":{"display":true}}}
    }"#;
    let svg = render(json);
    let zero_labels = svg.matches(">0</text>").count();
    assert_eq!(
        zero_labels, 0,
        "欠損カテゴリにラベルを描かない(spurious 0 ラベル不在)"
    );
    assert!(svg.contains(">123</text>"));
}

#[test]
fn display_auto_and_named_labels_match_the_published_schema() {
    let ok = r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1],
        "datalabels":{"display":"auto","labels":{"b":false,"c":null}}}]},
      "options":{"plugins":{"datalabels":{"display":true,"labels":{
        "a":{"anchor":"end","display":"auto"},"b":{},"d":true}}}}}"#;
    serde_json::from_str::<fulgur_chart::schema::ChartJsSpec>(ok).unwrap();
    assert!(chartjs::parse(ok, true).is_ok());
    for bad in [
        r#"{"display":"yes"}"#,
        r#"{"labels":{"a":{"anchor":"top"}}}"#,
    ] {
        let json = format!(
            r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[{{"data":[1]}}]}},
              "options":{{"plugins":{{"datalabels":{bad}}}}}}}"#
        );
        assert!(
            serde_json::from_str::<fulgur_chart::schema::ChartJsSpec>(&json).is_err(),
            "{bad}"
        );
        assert!(chartjs::parse(&json, true).is_err(), "{bad}");
    }
}

#[test]
fn text_stroke_options_match_the_published_schema() {
    let ok = r##"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]}]},
      "options":{"plugins":{"datalabels":{"textStrokeColor":"#fff","textStrokeWidth":2}}}}"##;
    serde_json::from_str::<fulgur_chart::schema::ChartJsSpec>(ok).unwrap();
    assert!(chartjs::parse(ok, true).is_ok());
    let svg = render(ok);
    assert!(svg.contains(r#"stroke-width="2" stroke-linejoin="round" paint-order="stroke""#));
}

#[test]
fn text_shadow_options_match_the_published_schema() {
    let ok = r##"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]}]},
      "options":{"plugins":{"datalabels":{"textShadowColor":"#f00","textShadowBlur":4}}}}"##;
    serde_json::from_str::<fulgur_chart::schema::ChartJsSpec>(ok).unwrap();
    assert!(chartjs::parse(ok, true).is_ok());
    let svg = render(ok);
    assert!(
        svg.contains(r#"<feGaussianBlur stdDeviation="2"/>"#),
        "{svg}"
    );
}
