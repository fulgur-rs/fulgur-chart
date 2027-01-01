use fulgur_chart::frontend::chartjs;
use fulgur_chart::render::render_chart;

fn render(json: &str) -> String {
    render_chart(&chartjs::parse(json, false).unwrap())
}

#[test]
fn matrix_renders_correct_rect_count() {
    // 2 列 × 2 行 = 4 セル
    let svg = render(
        r#"{"type":"matrix","data":{"datasets":[{"data":[
        {"x":"A","y":"X","v":1},{"x":"B","y":"X","v":2},
        {"x":"A","y":"Y","v":3},{"x":"B","y":"Y","v":4}
    ]}]}}"#,
    );
    let rect_count = svg.matches("<rect").count();
    assert_eq!(
        rect_count, 4,
        "2x2 matrix should have 4 rects, got: {rect_count}\n{svg}"
    );
    assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
    assert!(!svg.contains("NaN") && !svg.contains("inf"));
}

#[test]
fn matrix_nan_cell_uses_nan_color() {
    // (B, Y) が欠損 → NaN セルは #e0e0e0
    let svg = render(
        r#"{"type":"matrix","data":{"datasets":[{"data":[
        {"x":"A","y":"X","v":1},{"x":"B","y":"X","v":2},
        {"x":"A","y":"Y","v":3}
    ]}]}}"#,
    );
    assert_eq!(
        svg.matches("<rect").count(),
        4,
        "4 rects including NaN cell: {svg}"
    );
    assert!(
        svg.contains("#e0e0e0"),
        "NaN cell should use #e0e0e0: {svg}"
    );
}

#[test]
fn matrix_min_cell_is_white() {
    // min 値(0.0)のセルは白(#ffffff)
    let svg = render(
        r##"{"type":"matrix","data":{"datasets":[{"data":[
        {"x":"A","y":"X","v":0},{"x":"B","y":"X","v":10}
    ],"backgroundColor":"#0000ff"}]}}"##,
    );
    assert!(svg.contains("#ffffff"), "min cell should be white: {svg}");
}

#[test]
fn matrix_max_cell_matches_background_color() {
    // max 値のセルは backgroundColor (#0000ff)
    let svg = render(
        r##"{"type":"matrix","data":{"datasets":[{"data":[
        {"x":"A","y":"X","v":0},{"x":"B","y":"X","v":10}
    ],"backgroundColor":"#0000ff"}]}}"##,
    );
    assert!(
        svg.contains("#0000ff"),
        "max cell should match backgroundColor: {svg}"
    );
}

#[test]
fn matrix_renders_axis_labels() {
    let svg = render(
        r#"{"type":"matrix","data":{"datasets":[{"data":[
        {"x":"Mon","y":"Morning","v":5},{"x":"Tue","y":"Morning","v":8}
    ]}]}}"#,
    );
    assert!(svg.contains(">Mon<"), "x label Mon missing: {svg}");
    assert!(svg.contains(">Tue<"), "x label Tue missing: {svg}");
    assert!(svg.contains(">Morning<"), "y label Morning missing: {svg}");
}

#[test]
fn matrix_renders_title() {
    let svg = render(
        r#"{"type":"matrix","data":{"datasets":[{"data":[
        {"x":"A","y":"X","v":1}
    ]}]},"options":{"plugins":{"title":{"display":true,"text":"Weekly Heatmap"}}}}"#,
    );
    assert!(svg.contains("Weekly Heatmap"), "title missing: {svg}");
}

#[test]
fn matrix_deterministic() {
    let j = r##"{"type":"matrix","data":{"datasets":[{"data":[
        {"x":"Mon","y":"Morning","v":5},{"x":"Tue","y":"Morning","v":8},
        {"x":"Mon","y":"Evening","v":3},{"x":"Tue","y":"Evening","v":9}
    ],"backgroundColor":"rgba(54,162,235,1.0)"}]}}"##;
    assert_eq!(render(j), render(j));
}

#[test]
fn matrix_snapshot() {
    let svg = render(
        r##"{"type":"matrix","data":{"datasets":[{"label":"Sales","data":[
        {"x":"Mon","y":"Morning","v":5},{"x":"Tue","y":"Morning","v":8},{"x":"Wed","y":"Morning","v":3},
        {"x":"Mon","y":"Evening","v":9},{"x":"Tue","y":"Evening","v":2},{"x":"Wed","y":"Evening","v":7}
    ],"backgroundColor":"rgba(54,162,235,1.0)"}]},"options":{"plugins":{"title":{"display":true,"text":"Weekly Heatmap"}}}}"##,
    );
    insta::assert_snapshot!(svg);
}

/// Pixel boxes of the rectangles filled with `#010203`.
fn boxes(svg: &str) -> Vec<[f64; 4]> {
    svg.split("<rect")
        .skip(1)
        .filter_map(|tag| {
            let tag = tag.split_once('>')?.0;
            let number = |key: &str| {
                let value = tag.split_once(&format!(" {key}=\""))?.1;
                value.split_once('"')?.0.parse::<f64>().ok()
            };
            tag.contains("#010203")
                .then(|| ["x", "y", "width", "height"].map(|key| number(key).expect(key)))
        })
        .collect()
}

#[test]
fn matrix_with_scales_places_cells_like_the_plugin() {
    let svg = render(
        r##"{"type":"matrix","data":{"datasets":[{"data":[
        {"x":"A","y":"X"},{"x":"B","y":"X"},{"x":"A","y":"Y"}
    ],"backgroundColor":"#010203","width":30,"height":10}]},
    "options":{"scales":{"x":{"type":"category"},"y":{"type":"category","labels":["X","Y"],"offset":true}}}}"##,
    );
    let cells = boxes(&svg);
    assert_eq!(cells.len(), 3, "{svg}");
    assert!(cells.iter().all(|cell| cell[2..] == [30.0, 10.0]));
    // Categories run left to right, and upwards on the reversed y scale.
    assert!(cells[1][0] > cells[0][0] && cells[1][1] == cells[0][1]);
    assert!(cells[2][1] < cells[0][1] && cells[2][0] == cells[0][0]);
}

#[test]
fn matrix_borders_are_rings_inside_the_cell() {
    let svg = render(
        r##"{"type":"matrix","data":{"datasets":[{"data":[{"x":1,"y":1}],
        "backgroundColor":"#010203","borderColor":"#0a0b0c","borderWidth":2,"borderRadius":4}]},
        "options":{"plugins":{"legend":{"display":false}}}}"##,
    );
    let ring = svg
        .split("<path")
        .find(|tag| tag.contains("#0a0b0c"))
        .expect("border");
    assert_eq!(ring.matches('Z').count(), 2, "{ring}");
}

#[test]
fn matrix_rounded_borders_fill_even_odd_as_on_the_canvas() {
    // The radius is past half the inside, so its arcs cross: the plugin fills the outline
    // and the inside together, the background nonzero and the border even-odd.
    let svg = render(
        r##"{"type":"matrix","data":{"datasets":[{"data":[{"x":1,"y":1}],
        "backgroundColor":"#010203","borderColor":"#0a0b0c","borderWidth":6,
        "borderRadius":40,"width":60,"height":60}]},
        "options":{"plugins":{"legend":{"display":false}}}}"##,
    );
    let path = |color: &str| {
        svg.split("<path")
            .find(|tag| tag.contains(color))
            .unwrap_or_else(|| panic!("{color}: {svg}"))
            .split("/>")
            .next()
            .unwrap()
            .to_owned()
    };
    let (fill, ring) = (path("#010203"), path("#0a0b0c"));
    assert!(ring.contains(r#"fill-rule="evenodd""#), "{ring}");
    assert!(!fill.contains("fill-rule"), "{fill}");
    let d = |tag: &str| {
        tag.split(r#"d=""#)
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_owned()
    };
    assert_eq!(d(&fill), d(&ring));
    assert_eq!(d(&ring).matches('Z').count(), 2, "{ring}");
}

#[test]
fn matrix_rejects_huge_cells() {
    let json = r#"{"type":"matrix","data":{"datasets":[{"data":[{"x":1,"y":1}],"width":1e300}]}}"#;
    let spec = chartjs::parse(json, false).unwrap();
    assert!(fulgur_chart::guard::validate_spec(&spec, &Default::default()).is_err());
    // Each cell is fine, but together they paint the canvas thousands of times.
    let data = vec![r#"{"x":1,"y":1}"#; 10_000].join(",");
    let json = format!(
        r#"{{"type":"matrix","data":{{"datasets":[{{"data":[{data}],"width":9000,"height":9000}}]}}}}"#
    );
    let spec = chartjs::parse(&json, false).unwrap();
    let error = fulgur_chart::guard::validate_spec(&spec, &Default::default()).unwrap_err();
    assert!(error.contains("matrix cell area"), "{error}");
    // Tiny cells whose corners reach across the canvas paint it as often.
    let json = format!(
        r#"{{"type":"matrix","data":{{"datasets":[{{"data":[{data}],"width":1,"height":1,"borderRadius":30000}}]}}}}"#
    );
    let spec = chartjs::parse(&json, false).unwrap();
    let error = fulgur_chart::guard::validate_spec(&spec, &Default::default()).unwrap_err();
    assert!(error.contains("matrix cell area"), "{error}");
}

#[test]
fn matrix_logarithmic_positions() {
    let svg = render(
        r##"{"type":"matrix","data":{"datasets":[{"data":[
        {"x":1,"y":1},{"x":-5,"y":1},{"x":100,"y":1}],"backgroundColor":"#010203"}]},
        "options":{"scales":{"x":{"type":"logarithmic","min":10}}}}"##,
    );
    let cells = boxes(&svg);
    // The negative value has no place; the one below the minimum keeps its own.
    assert_eq!(cells.len(), 2, "{svg}");
    assert!(cells[0][0] < 0.0 && cells[1][0] > 0.0, "{cells:?}");
}

#[test]
fn matrix_single_value_sits_in_the_middle() {
    let svg = render(
        r##"{"type":"matrix","data":{"datasets":[{"data":[{"x":1,"y":1}],"backgroundColor":"#010203"}]},
        "options":{"plugins":{"legend":{"display":false}}}}"##,
    );
    let [x, y, ..] = boxes(&svg)[0];
    assert!(
        (300.0..500.0).contains(&x) && (120.0..280.0).contains(&y),
        "{x} {y}"
    );
}

#[test]
fn strict_matrix_checks_the_types_of_sizes_and_anchors() {
    for option in [
        r#""anchorX":5"#,
        r#""anchorY":true"#,
        r#""anchorX":["left","middle"]"#,
        r#""width":"abc""#,
        r#""height":[1,"x"]"#,
    ] {
        let json = format!(
            r#"{{"type":"matrix","data":{{"datasets":[{{"data":[{{"x":1,"y":1}}],{option}}}]}}}}"#
        );
        assert!(chartjs::parse(&json, true).is_err(), "{option}");
        assert!(chartjs::parse(&json, false).is_ok(), "{option}");
    }
    let json = r#"{"type":"matrix","data":{"datasets":[{"data":[{"x":1,"y":1}],
        "anchorX":["left","end"],"anchorY":"top","width":[10,12],"height":null}]}}"#;
    assert!(chartjs::parse(json, true).is_ok());
}

#[test]
fn matrix_category_y_axes_keep_at_most_max_ticks_limit_labels() {
    // chartjs-chart-matrix 3.1.0 on Chart.js 4.6.2: 12 rows with `maxTicksLimit: 3`
    // keep r0, r4 and r8.
    let svg = render(
        r#"{"type": "matrix", "width": 800, "height": 400, "data": {"datasets": [{"label": "m", "data": [{"x": "a", "y": "r0", "v": 0}, {"x": "a", "y": "r1", "v": 1}, {"x": "a", "y": "r2", "v": 2}, {"x": "a", "y": "r3", "v": 3}, {"x": "a", "y": "r4", "v": 4}, {"x": "a", "y": "r5", "v": 5}, {"x": "a", "y": "r6", "v": 6}, {"x": "a", "y": "r7", "v": 7}, {"x": "a", "y": "r8", "v": 8}, {"x": "a", "y": "r9", "v": 9}, {"x": "a", "y": "r10", "v": 10}, {"x": "a", "y": "r11", "v": 11}, {"x": "b", "y": "r0", "v": 0}, {"x": "b", "y": "r1", "v": 1}, {"x": "b", "y": "r2", "v": 2}, {"x": "b", "y": "r3", "v": 3}, {"x": "b", "y": "r4", "v": 4}, {"x": "b", "y": "r5", "v": 5}, {"x": "b", "y": "r6", "v": 6}, {"x": "b", "y": "r7", "v": 7}, {"x": "b", "y": "r8", "v": 8}, {"x": "b", "y": "r9", "v": 9}, {"x": "b", "y": "r10", "v": 10}, {"x": "b", "y": "r11", "v": 11}], "width": 20, "height": 10}]}, "options": {"plugins": {"legend": {"display": false}}, "scales": {"x": {"type": "category", "labels": ["a", "b"]}, "y": {"type": "category", "labels": ["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11"], "ticks": {"maxTicksLimit": 3}}}}}"#,
    );
    let rows: Vec<&str> = svg
        .split("</text>")
        .filter_map(|part| part.rsplit('>').next())
        .filter(|text| text.starts_with('r') && text[1..].parse::<u8>().is_ok())
        .collect();
    assert_eq!(rows, ["r0", "r4", "r8"]);
}
