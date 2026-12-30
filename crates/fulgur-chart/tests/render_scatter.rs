use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::raster_direct::{render_chart_to_png, render_chart_to_webp};
use fulgur_chart::render::{render_chart, render_chart_with_font};

fn render(json: &str) -> String {
    render_chart(&chartjs::parse(json, false).unwrap())
}

#[test]
fn scatter_honors_point_radius() {
    // dataset の pointRadius が scatter のマーカー半径に反映される(既定 3 ではなく)。
    let svg = render(
        r#"{"type":"scatter","data":{"datasets":[{"pointRadius":10,"data":[{"x":1,"y":2}]}]}}"#,
    );
    assert!(
        svg.contains(r#"r="10""#),
        "pointRadius=10 が反映される: {svg}"
    );
}

#[test]
fn scatter_draws_one_circle_per_point() {
    let svg = render(
        r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":2},{"x":3,"y":4},{"x":5,"y":1}]}]}}"#,
    );
    // フレームは円を一切描かない(凡例 swatch は Rect)。円数 == 点数。
    assert_eq!(svg.matches("<circle").count(), 3);
    assert!(!svg.contains("NaN") && !svg.contains("inf"));
    assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
}

#[test]
fn scatter_has_numeric_ticks_on_both_axes() {
    // x ドメインを 0..10、y を 0..20 にして、両軸の目盛りラベルが出ることを確認。
    let svg = render(
        r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":0,"y":0},{"x":10,"y":20}]}]}}"#,
    );
    // y 軸の代表目盛り(右寄せ End)と x 軸の代表目盛り(Middle)が出る。
    // text-anchor="end" は y 軸ラベル、"middle" は x 軸ラベル(+タイトル無し)。
    assert!(svg.contains("text-anchor=\"end\""));
    assert!(svg.contains("text-anchor=\"middle\""));
    // 数値ラベルそのもの。両軸の上限が描かれる。
    assert!(svg.contains(">10<"));
    assert!(svg.contains(">20<"));
}

#[test]
fn scatter_deterministic() {
    let j = r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":2},{"x":3,"y":4}]}]}}"#;
    assert_eq!(render(j), render(j));
}

#[test]
fn scatter_snapshot() {
    let svg = render(
        r#"{"type":"scatter","data":{"datasets":[{"label":"観測","data":[{"x":1,"y":2},{"x":3,"y":5},{"x":4,"y":3}]}]},"options":{"plugins":{"title":{"display":true,"text":"散布図"}}}}"#,
    );
    insta::assert_snapshot!(svg);
}

#[test]
fn unsupported_point_radius_returns_same_error_for_fallible_svg_png_webp_apis() {
    const ERROR: &str = "pointRadius must be finite and no greater than 32768";
    let spec = chartjs::parse(
        r#"{"type":"scatter","data":{"datasets":[{"pointRadius":1e40,"data":[{"x":1,"y":2}]}]}}"#,
        false,
    )
    .unwrap();

    let errors = [
        render_chart_with_font(&spec, DEFAULT_FONT).unwrap_err(),
        render_chart_to_png(&spec, 1.0, DEFAULT_FONT).unwrap_err(),
        render_chart_to_webp(&spec, 1.0, DEFAULT_FONT).unwrap_err(),
    ];
    assert_eq!(errors, [ERROR, ERROR, ERROR]);
}

/// `stroke-width` of every `<tag>` element whose stroke is `stroke`.
fn stroke_widths(svg: &str, tag: &str, stroke: &str) -> Vec<f64> {
    svg.match_indices(&format!("<{tag} "))
        .filter_map(|(i, _)| {
            let el = &svg[i..i + svg[i..].find('>').unwrap()];
            if !el.contains(&format!(r#"stroke="{stroke}""#)) {
                return None;
            }
            let start = el.find(r#"stroke-width=""#)? + 14;
            el[start..start + el[start..].find('"')?].parse().ok()
        })
        .collect()
}

#[test]
fn scatter_chart_line_dataset_draws_a_3px_line_with_1px_point_rings() {
    // Chart.js: a `type: "line"` dataset on a scatter chart shows its line (borderWidth 3 from
    // elements.line) while its points keep elements.point.borderWidth 1.
    let svg = render(
        r#"{"type":"scatter","data":{"datasets":[
            {"label":"pts","data":[{"x":1,"y":4},{"x":3,"y":1}],"backgroundColor":"blue"},
            {"type":"line","label":"ln","data":[{"x":0,"y":0},{"x":4,"y":5}],"borderColor":"red"}
        ]}}"#,
    );
    assert_eq!(
        stroke_widths(&svg, "polyline", "#ff0000"),
        vec![3.0],
        "{svg}"
    );
    assert_eq!(
        stroke_widths(&svg, "circle", "#ff0000"),
        vec![1.0, 1.0],
        "{svg}"
    );
}

#[test]
fn scatter_chart_show_line_border_width_sets_line_and_rings() {
    let svg = render(
        r#"{"type":"scatter","data":{"datasets":[
            {"showLine":true,"borderWidth":5,"borderColor":"red","data":[{"x":0,"y":0},{"x":4,"y":5}]}
        ]}}"#,
    );
    assert_eq!(
        stroke_widths(&svg, "polyline", "#ff0000"),
        vec![5.0],
        "{svg}"
    );
    assert_eq!(
        stroke_widths(&svg, "circle", "#ff0000"),
        vec![5.0, 5.0],
        "{svg}"
    );
}

#[test]
fn bubble_dataset_draws_no_line_on_either_point_chart() {
    for base in ["scatter", "bubble"] {
        let svg = render(&format!(
            r#"{{"type":"{base}","data":{{"datasets":[
                {{"type":"bubble","showLine":true,"data":[{{"x":0,"y":0,"r":4}},{{"x":4,"y":5,"r":4}}]}}
            ]}}}}"#
        ));
        assert!(!svg.contains("<polyline"), "{base}: {svg}");
    }
}

#[test]
fn scatter_chart_without_show_line_keeps_points_only() {
    let svg = render(
        r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":0,"y":0},{"x":4,"y":5}]}]}}"#,
    );
    assert!(!svg.contains("<polyline"), "{svg}");
}

#[test]
fn bubble_chart_mixes_scatter_datasets_with_point_radius() {
    let svg = render(
        r#"{"type":"bubble","data":{"datasets":[
            {"label":"b","data":[{"x":1,"y":2,"r":12}]},
            {"type":"scatter","label":"s","data":[{"x":2,"y":3}]}
        ]}}"#,
    );
    assert!(svg.contains(r#"r="12""#), "bubble keeps r: {svg}");
    assert!(
        svg.contains(r#"r="3""#),
        "scatter dataset uses pointRadius 3: {svg}"
    );
}

#[test]
fn scatter_chart_mixes_bubble_datasets_sized_by_r() {
    let svg = render(
        r#"{"type":"scatter","data":{"datasets":[
            {"label":"s","data":[{"x":2,"y":3}]},
            {"type":"bubble","label":"b","data":[{"x":1,"y":2,"r":9}]}
        ]}}"#,
    );
    assert!(svg.contains(r#"r="9""#), "bubble dataset sized by r: {svg}");
    assert!(svg.contains(r#"r="3""#), "{svg}");
}

#[test]
fn point_charts_reject_bar_datasets() {
    for base in ["scatter", "bubble"] {
        let json = format!(
            r#"{{"type":"{base}","data":{{"datasets":[{{"type":"bar","data":[{{"x":1,"y":2}}]}}]}}}}"#
        );
        let err = chartjs::parse(&json, false).unwrap_err().to_string();
        assert!(err.contains("未対応の dataset type: bar"), "{base}: {err}");
    }
}

#[test]
fn strict_mode_accepts_point_chart_dataset_types() {
    for base in ["scatter", "bubble"] {
        let json = format!(
            r#"{{"type":"{base}","data":{{"datasets":[
                {{"type":"line","showLine":true,"pointRadius":2,"data":[{{"x":1,"y":2}},{{"x":2,"y":3}}]}},
                {{"type":"bubble","data":[{{"x":1,"y":2,"r":5}}]}},
                {{"type":"scatter","data":[{{"x":1,"y":2}}]}}
            ]}}}}"#
        );
        chartjs::parse(&json, true).unwrap_or_else(|err| panic!("{base}: {err}"));
    }
}

#[test]
fn bubble_dataset_point_style_applies_on_either_point_chart() {
    for base in ["scatter", "bubble"] {
        let svg = render(&format!(
            r#"{{"type":"{base}","data":{{"datasets":[
                {{"type":"bubble","pointStyle":"rect","data":[{{"x":1,"y":1,"r":8}}]}}
            ]}}}}"#
        ));
        assert!(!svg.contains("<circle"), "{base}: {svg}");
        // Chart.js inscribes an r=8 rect in the point circle: half side 8·√½ ≈ 5.66px.
        assert!(
            svg.contains(
                r##"M 39.66 357.94 L 50.97 357.94 L 50.97 369.26 L 39.66 369.26 Z" fill="#36a2eb""##
            ),
            "{base}: {svg}"
        );
    }
}

#[test]
fn bubble_dataset_ignores_line_options_outside_strict_mode() {
    // Bubbles draw no line, so malformed line options stay ignored, and an unsupported
    // pointStyle keeps the default circle outside strict mode.
    for base in ["scatter", "bubble"] {
        let json = format!(
            r#"{{"type":"{base}","data":{{"datasets":[
                {{"type":"bubble","showLine":"ignored","borderDash":"x","borderDashOffset":"y",
                  "pointStyle":"bogus","data":[{{"x":1,"y":1,"r":8}}]}}
            ]}}}}"#
        );
        let svg = render(&json);
        assert_eq!(svg.matches("<circle").count(), 1, "{base}: {svg}");
        assert!(chartjs::parse(&json, true).is_err(), "{base}");
    }
}
