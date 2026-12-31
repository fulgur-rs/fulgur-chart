use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::raster_direct::{render_chart_to_png, render_chart_to_webp};
use fulgur_chart::render::{render_chart, render_chart_with_font};

fn render(json: &str) -> String {
    render_chart(&chartjs::parse(json, false).unwrap())
}

/// SVG 中の全 `<circle ... r="..."/>` の半径文字列を出現順に集める。
fn circle_radii(svg: &str) -> Vec<String> {
    svg.match_indices("<circle")
        .map(|(start, _)| {
            let rest = &svg[start..];
            let r_at = rest.find(" r=\"").expect("circle に r 属性が無い") + 4;
            let after = &rest[r_at..];
            let end = after.find('"').expect("r 属性が閉じていない");
            after[..end].to_string()
        })
        .collect()
}

#[test]
fn bubble_radii_reflect_point_r() {
    // r:5 と r:20 の 2 点。半径はデータ駆動で異なり、r が大きい点ほど円が大きい。
    let svg = render(
        r#"{"type":"bubble","data":{"datasets":[{"data":[{"x":1,"y":2,"r":5},{"x":3,"y":4,"r":20}]}]}}"#,
    );
    // フレームは円を描かない(凡例 swatch は Rect)。円数 == 点数。
    assert_eq!(svg.matches("<circle").count(), 2);

    let radii = circle_radii(&svg);
    assert_eq!(radii.len(), 2);
    // 2 つの半径はデータ由来で異なる。
    assert_ne!(radii[0], radii[1]);
    // データの r がそのまま半径になる(入力順: 5 → 20)。
    assert_eq!(radii[0], "5");
    assert_eq!(radii[1], "20");
    // r が大きいデータ点ほど大きい円。
    let r0: f64 = radii[0].parse().unwrap();
    let r1: f64 = radii[1].parse().unwrap();
    assert!(r1 > r0);

    assert!(!svg.contains("NaN") && !svg.contains("inf"));
    assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
}

// Chart.js reads `item.r && +item.r`, else the point `radius` option (3 by default): a bubble
// without `r` is 3 px, `r: 0` stays 0 (drawn as nothing), and the dataset radius wins over 3.
#[test]
fn bubble_without_r_uses_the_point_radius_option() {
    let svg = render(
        r#"{"type":"bubble","data":{"datasets":[{"data":[{"x":1,"y":1},{"x":2,"y":2,"r":10},{"x":3,"y":1,"r":0}]}]}}"#,
    );
    assert_eq!(circle_radii(&svg), ["3", "10"]);
    let svg = render(
        r#"{"type":"bubble","data":{"datasets":[{"pointRadius":7,"data":[{"x":1,"y":1},{"x":2,"y":2,"r":10}]}]}}"#,
    );
    assert_eq!(circle_radii(&svg), ["7", "10"]);
}

// A negative radius draws nothing, as Chart.js skips a point whose radius is under 0.1.
#[test]
fn negative_bubble_radius_draws_nothing() {
    let svg = render(
        r#"{"type":"bubble","data":{"datasets":[{"data":[{"x":1,"y":1,"r":-4},{"x":2,"y":2,"r":10}]}]}}"#,
    );
    assert_eq!(circle_radii(&svg), ["10"]);
}

#[test]
fn bubble_deterministic() {
    let j = r#"{"type":"bubble","data":{"datasets":[{"data":[{"x":1,"y":2,"r":5},{"x":3,"y":4,"r":20}]}]}}"#;
    assert_eq!(render(j), render(j));
}

#[test]
fn bubble_snapshot() {
    let svg = render(
        r#"{"type":"bubble","data":{"datasets":[{"label":"観測","data":[{"x":1,"y":2,"r":5},{"x":3,"y":5,"r":20},{"x":4,"y":3,"r":12}]}]},"options":{"plugins":{"title":{"display":true,"text":"バブルチャート"}}}}"#,
    );
    insta::assert_snapshot!(svg);
}

#[test]
fn unsupported_point_r_returns_same_error_for_fallible_svg_png_webp_apis() {
    const ERROR: &str = "point.r must be finite and no greater than 32768";
    let spec = chartjs::parse(
        r#"{"type":"bubble","data":{"datasets":[{"data":[{"x":1,"y":2,"r":1e40}]}]}}"#,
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

#[test]
fn unsupported_fallback_point_radius_returns_same_error_for_fallible_apis() {
    const ERROR: &str = "pointRadius must be finite and no greater than 32768";
    let spec = chartjs::parse(
        r#"{"type":"bubble","data":{"datasets":[{"pointRadius":1e40,"data":[{"x":1,"y":2}]}]}}"#,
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
