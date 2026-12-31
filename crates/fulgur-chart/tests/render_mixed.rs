use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::render::render_chart;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

/// Parses and renders one Chart.js-compatible JSON spec as SVG.
fn render(json: &str) -> String {
    render_chart(&chartjs::parse(json, false).unwrap())
}

/// 棒(bar) + 折れ線(line) の混合。3 カテゴリ、片方の dataset に type:"line"。
const MIXED_JSON: &str = r#"{
  "type": "bar",
  "data": {
    "labels": ["1月", "2月", "3月"],
    "datasets": [
      { "label": "売上", "data": [120, 200, 150] },
      { "type": "line", "label": "目標", "data": [140, 180, 170] }
    ]
  },
  "options": { "plugins": { "title": { "display": true, "text": "売上と目標" } } }
}"#;

#[test]
fn mixed_has_bars_line_and_markers() {
    let svg = render(MIXED_JSON);
    // 棒は <rect>。3 カテゴリの棒(+凡例 swatch 2 つ)があるので少なくとも 3 本。
    assert!(svg.matches("<rect").count() >= 3, "棒(rect)が足りない");
    // 折れ線は <polyline>(tension=0)または曲線 <path>。
    assert!(
        svg.contains("<polyline") || svg.contains("<path"),
        "折れ線(polyline/path)が無い"
    );
    // 折れ線のマーカー(circle)を各点に。
    assert!(
        svg.matches("<circle").count() >= 3,
        "マーカー(circle)が足りない"
    );
    // カテゴリラベル。
    assert!(
        svg.contains("1月") && svg.contains("3月"),
        "カテゴリラベルが無い"
    );
    // 凡例(系列名)。
    assert!(svg.contains("売上") && svg.contains("目標"), "凡例が無い");
    // 健全性。
    assert!(!svg.contains("NaN") && !svg.contains("inf"));
    assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
}

#[test]
fn mixed_line_cubic_interpolation_mode_uses_monotone_geometry() {
    let monotone_spec = chartjs::parse(
        r##"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[
          {"type":"line","data":[0,2,7],"tension":0.8,"cubicInterpolationMode":"monotone","borderColor":"#0000ff"},
          {"data":[1,2,3]}
        ]}}"##,
        false,
    )
    .unwrap();
    let catmull_spec = chartjs::parse(
        r##"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[
          {"type":"line","data":[0,2,7],"tension":0.8,"borderColor":"#0000ff"},
          {"data":[1,2,3]}
        ]}}"##,
        false,
    )
    .unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    // A curve is cut at its dataset clip, so it may sit in a clip group.
    fn find_stroke(items: &[Prim]) -> Option<String> {
        items.iter().find_map(|item| match item {
            Prim::Path {
                d,
                fill: None,
                stroke: Some(stroke),
                ..
            } if (stroke.r, stroke.g, stroke.b) == (0, 0, 255) => Some(d.clone()),
            Prim::Group { children, .. } | Prim::StrokeStyle { children, .. } => {
                find_stroke(children)
            }
            _ => None,
        })
    }
    let stroke_path = |scene: &fulgur_chart::scene::Scene| {
        find_stroke(&scene.items).expect("mixed line cubic interpolation must create a stroke path")
    };
    let monotone_path = stroke_path(&build_scene(&monotone_spec, &measurer));
    let catmull_path = stroke_path(&build_scene(&catmull_spec, &measurer));

    assert!(monotone_path.contains(" C "));
    assert_ne!(monotone_path, catmull_path);
}

#[test]
fn mixed_deterministic() {
    assert_eq!(render(MIXED_JSON), render(MIXED_JSON));
}

#[test]
fn mixed_snapshot() {
    let svg = render(MIXED_JSON);
    insta::assert_snapshot!(svg);
}

/// Higher order datasets paint behind lower order datasets across bar and line layers.
#[test]
fn mixed_dataset_order_controls_front_to_back_painting() {
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let high_order_line_json = r##"{"type":"bar","data":{"labels":["x"],"datasets":[
      {"label":"bar","order":1,"data":[1],"backgroundColor":"#ff0000"},
      {"label":"line","type":"line","order":2.5,"data":[2],"borderColor":"#0000ff"}
    ]}}"##;
    let high_order_line = chartjs::parse(high_order_line_json, false).unwrap();
    let scene = build_scene(&high_order_line, &m);
    let line_index = scene
        .items
        .iter()
        .position(|prim| {
            matches!(prim, Prim::Circle { r: 3.0, stroke, .. } if stroke.r == 0 && stroke.g == 0 && stroke.b == 255)
        })
        .expect("line data marker");
    let bar_index = scene
        .items
        .iter()
        .position(|prim| {
            matches!(prim, Prim::Rect { y, w, h, fill, .. } if *y > 40.0 && *w > 15.0 && *h > 0.0 && fill.r == 255 && fill.g == 0 && fill.b == 0)
        })
        .expect("bar data rectangle");
    assert!(
        line_index < bar_index,
        "higher order line should paint behind lower order bar"
    );

    let high_order_bar_json = r##"{"type":"bar","data":{"labels":["x"],"datasets":[
      {"label":"bar","order":2.5,"data":[1],"backgroundColor":"#ff0000"},
      {"label":"line","type":"line","order":1.5,"data":[2],"borderColor":"#0000ff"}
    ]}}"##;
    let high_order_bar = chartjs::parse(high_order_bar_json, false).unwrap();
    let scene = build_scene(&high_order_bar, &m);
    let line_index = scene
        .items
        .iter()
        .position(|prim| {
            matches!(prim, Prim::Circle { r: 3.0, stroke, .. } if stroke.r == 0 && stroke.g == 0 && stroke.b == 255)
        })
        .expect("line data marker");
    let bar_index = scene
        .items
        .iter()
        .position(|prim| {
            matches!(prim, Prim::Rect { y, w, h, fill, .. } if *y > 40.0 && *w > 15.0 && *h > 0.0 && fill.r == 255 && fill.g == 0 && fill.b == 0)
        })
        .expect("bar data rectangle");
    assert!(
        bar_index < line_index,
        "higher order bar should paint behind lower order line"
    );
}

#[test]
fn mixed_fill_index_uses_original_dataset_order_after_order_sorting() {
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let json = r##"{"type":"bar","data":{"labels":["A","B"],"datasets":[
      {"type":"line","label":"target","order":5,"data":[1,3],"borderColor":"#0000ff","fill":false},
      {"type":"bar","label":"bar","order":0,"data":[2,2]},
      {"type":"line","label":"source","order":1,"data":[3,1],"borderColor":"#ff0000","fill":"-2"}
    ]}}"##;
    let spec = chartjs::parse(json, false).unwrap();
    let scene = build_scene(&spec, &m);
    let target = scene
        .items
        .iter()
        .find_map(|item| match item {
            Prim::Polyline { points, stroke, .. }
                if (stroke.r, stroke.g, stroke.b) == (0, 0, 255) =>
            {
                Some(points)
            }
            _ => None,
        })
        .expect("referenced mixed line");
    let area = scene
        .items
        .iter()
        .find_map(|item| match item {
            Prim::Path {
                d, fill: Some(_), ..
            } => Some(d),
            _ => None,
        })
        .expect("source area polygon");
    let target_edge = target
        .iter()
        .rev()
        .map(|(x, y)| {
            format!(
                "L {} {}",
                fulgur_chart::num::fmt_num(*x),
                fulgur_chart::num::fmt_num(*y)
            )
        })
        .collect::<Vec<_>>()
        .join(" ");

    assert!(
        area.contains(&target_edge),
        "fill index was shifted by mixed order sorting: {area}"
    );
}

#[test]
fn mixed_stack_fill_targets_the_nearest_lower_order_line() {
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let json = r##"{"type":"bar","data":{"labels":["A","B"],"datasets":[
      {"type":"bar","order":0,"data":[1,1]},
      {"type":"line","order":1,"data":[2,4],"borderColor":"#0000ff","fill":false},
      {"type":"line","order":2,"data":[5,3],"borderColor":"#ff0000","fill":"stack"},
      {"type":"line","order":3,"data":[7,8],"borderColor":"#00aa00","fill":false}
    ]}}"##;
    let spec = chartjs::parse(json, false).unwrap();
    let scene = build_scene(&spec, &m);
    let points_for = |rgb| {
        scene
            .items
            .iter()
            .find_map(|item| match item {
                Prim::Polyline { points, stroke, .. } if (stroke.r, stroke.g, stroke.b) == rgb => {
                    Some(points)
                }
                _ => None,
            })
            .expect("line dataset")
    };
    let area = scene
        .items
        .iter()
        .find_map(|item| match item {
            Prim::Path {
                d, fill: Some(_), ..
            } => Some(d),
            _ => None,
        })
        .expect("source area polygon");
    let target_edge = |points: &[(f64, f64)]| {
        points
            .iter()
            .rev()
            .map(|(x, y)| {
                format!(
                    "L {} {}",
                    fulgur_chart::num::fmt_num(*x),
                    fulgur_chart::num::fmt_num(*y)
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
    };

    assert!(
        area.contains(&target_edge(points_for((0, 0, 255)))),
        "stack fill missed the nearest lower-order line: {area}; blue={:?}; red={:?}; green={:?}",
        points_for((0, 0, 255)),
        points_for((255, 0, 0)),
        points_for((0, 170, 0))
    );
    assert!(
        !area.contains(&target_edge(points_for((0, 170, 0)))),
        "stack fill incorrectly targets the higher-order line: {area}"
    );
}

/// `(cx, cy, r)` of every `<circle>` in document order.
fn circles(svg: &str) -> Vec<(f64, f64, f64)> {
    let attr = |tag: &str, name: &str| -> f64 {
        let start = tag.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
        let end = start + tag[start..].find('"').unwrap();
        tag[start..end].parse().unwrap()
    };
    svg.match_indices("<circle")
        .map(|(i, _)| {
            let tag = &svg[i..i + svg[i..].find('>').unwrap()];
            (attr(tag, "cx"), attr(tag, "cy"), attr(tag, "r"))
        })
        .collect()
}

/// x of the text element whose content is exactly `content`.
fn text_x(svg: &str, content: &str) -> Option<f64> {
    let needle = format!(">{content}</text>");
    let end = svg.find(&needle)?;
    let start = svg[..end].rfind("<text")?;
    let tag = &svg[start..end];
    let x = tag.find(" x=\"")? + 4;
    tag[x..x + tag[x..].find('"')?].parse().ok()
}

#[test]
fn bar_chart_scatter_dataset_sits_at_category_positions() {
    // Chart.js parses a scatter dataset's x through the category scale: a label string
    // names its category, a number falls back to the data index.
    let svg = render(
        r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
            {"label":"bar","data":[3,5,2]},
            {"type":"scatter","label":"pts","pointRadius":6,
             "data":[{"x":"a","y":4},{"x":"c","y":1},{"x":1,"y":6}]}
        ]}}"#,
    );
    let points = circles(&svg);
    assert_eq!(points.len(), 3, "{svg}");
    let a = text_x(&svg, "a").unwrap();
    let c = text_x(&svg, "c").unwrap();
    assert!((points[0].0 - a).abs() < 0.01, "{points:?}");
    assert!((points[1].0 - c).abs() < 0.01, "{points:?}");
    // `{x: 1}` is the third point, so it takes data index 2 ("c").
    assert!((points[2].0 - c).abs() < 0.01, "{points:?}");
    assert!(points.iter().all(|p| p.2 == 6.0));
    // The y scale reaches the scatter maximum (6).
    assert!(points[2].1 < points[0].1);
    // Datasets paint last to first: the scatter points lie under the bars.
    let first_circle = svg.find("<circle").unwrap();
    let last_bar = svg.rfind("<rect").unwrap();
    assert!(first_circle < last_bar);
}

#[test]
fn bar_chart_scatter_dataset_adds_unknown_labels() {
    let svg = render(
        r#"{"type":"line","data":{"labels":["a","b"],"datasets":[
            {"label":"ln","data":[1,3]},
            {"type":"scatter","label":"pts","data":[{"x":"z","y":2}]}
        ]}}"#,
    );
    let z = text_x(&svg, "z").expect("added label is drawn");
    // Datasets paint last to first, so the scatter point comes first.
    let point = circles(&svg)[0];
    assert!((point.0 - z).abs() < 0.01, "{svg}");
}

#[test]
fn bar_chart_bubble_dataset_uses_r() {
    let svg = render(
        r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
            {"label":"bar","data":[3,5,2]},
            {"type":"bubble","label":"bub","data":[{"x":"b","y":4,"r":10},{"x":"c","y":2,"r":5}]}
        ]}}"#,
    );
    let radii: Vec<f64> = circles(&svg).iter().map(|p| p.2).collect();
    assert_eq!(radii, vec![10.0, 5.0]);
}

#[test]
fn line_chart_with_scatter_dataset_keeps_line_scale_defaults() {
    // Without bar datasets the category scale stays edge to edge and the value scale
    // does not begin at zero, as on a plain line chart.
    let svg = render(
        r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
            {"label":"ln","data":[1,3,2]},
            {"type":"scatter","label":"pts","showLine":true,"data":[{"x":"a","y":0.5},{"x":"c","y":4}]}
        ]}}"#,
    );
    let line = render(
        r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[{"label":"ln","data":[1,3,2]}]}}"#,
    );
    assert_eq!(text_x(&svg, "a"), text_x(&line, "a"));
    assert!(
        text_x(&svg, "0.5").is_some(),
        "y starts at the data minimum: {svg}"
    );
    assert!(
        svg.contains(r#"stroke-width="3""#),
        "showLine draws a 3px line: {svg}"
    );
}

#[test]
fn mixed_bar_line_offset_false_clips_edge_bars() {
    let svg = render(
        r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
            {"label":"bar","data":[3,5,2]},{"type":"line","label":"ln","data":[1,4,3]}
        ]},"options":{"scales":{"x":{"offset":false}}}}"#,
    );
    let a = text_x(&svg, "a").unwrap();
    let ticks =
        render(r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[{"data":[1,4,3]}]}}"#);
    assert_eq!(Some(a), text_x(&ticks, "a"), "categories sit edge to edge");
    // The edge bars overhang the plot by half a bar and are clipped to it: the clip
    // rectangle starts at the plot's left edge (the first category).
    let clip = format!(
        "<clipPath id=\"clip0\" clipPathUnits=\"userSpaceOnUse\"><rect x=\"{}\" ",
        fulgur_chart::num::fmt_num(a)
    );
    assert!(svg.contains(&clip), "{svg}");
    // ...and ends at its right edge (the last category).
    let c = text_x(&svg, "c").unwrap();
    let width = svg
        .split(&clip)
        .nth(1)
        .and_then(|rest| rest.split("width=\"").nth(1))
        .and_then(|rest| rest.split('"').next())
        .and_then(|width| width.parse::<f64>().ok())
        .unwrap();
    assert!((a + width - c).abs() < 0.01, "clip spans the plot: {svg}");
    let clipped_bars = svg
        .split('<')
        .filter(|tag| {
            tag.starts_with("path ")
                && tag.contains(r##"fill="#36a2eb""##)
                && tag.contains(r#"clip-path="url(#clip0)""#)
        })
        .collect::<Vec<_>>();
    assert_eq!(clipped_bars.len(), 2, "both edge bars are clipped: {svg}");
    let left = clipped_bars[0]
        .strip_prefix("path d=\"M ")
        .and_then(|d| d.split(' ').next())
        .and_then(|x| x.parse::<f64>().ok())
        .unwrap();
    assert!(left < a, "the left bar overhangs the plot edge: {svg}");
}

#[test]
fn category_point_datasets_reject_unsupported_layouts() {
    for (json, needle) in [
        (
            r#"{"type":"bar","options":{"indexAxis":"y"},"data":{"labels":["a"],"datasets":[{"data":[1]},{"type":"scatter","data":[{"x":"a","y":1}]}]}}"#,
            "indexAxis",
        ),
        (
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"type":"scatter","data":[{"x":"a","y":1}]},{"data":[1]}]}}"#,
            "options.scales.x",
        ),
        (
            r#"{"type":"line","options":{"scales":{"y":{"type":"logarithmic"}}},"data":{"labels":["a"],"datasets":[{"data":[1]},{"type":"scatter","data":[{"x":"a","y":1}]}]}}"#,
            "対数",
        ),
        (
            r#"{"type":"bar","options":{"scales":{"x":{"type":"linear"}}},"data":{"labels":["a"],"datasets":[{"data":[1]},{"type":"scatter","data":[{"x":100,"y":1}]}]}}"#,
            "category",
        ),
        // Log scales are read from the point dataset's own value scale.
        (
            r#"{"type":"line","options":{"scales":{"y":{},"y1":{"type":"logarithmic","position":"right"}}},"data":{"labels":["a"],"datasets":[{"data":[1]},{"type":"scatter","yAxisID":"y1","data":[{"x":"a","y":1}]}]}}"#,
            "対数",
        ),
        // Chart.js throws on a null among point objects.
        (
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[1,1]},{"type":"scatter","data":[{"x":"a","y":1},null,{"x":"b","y":2}]}]}}"#,
            "null",
        ),
    ] {
        let err = chartjs::parse(json, false).unwrap_err().to_string();
        assert!(err.contains(needle), "{err}");
    }
    // Configuring scales.x keeps the category scale even with the scatter dataset first.
    chartjs::parse(
        r#"{"type":"bar","options":{"scales":{"x":{}}},"data":{"labels":["a"],"datasets":[{"type":"scatter","data":[{"x":"a","y":1}]},{"data":[1]}]}}"#,
        false,
    )
    .unwrap();
    // With `stacked` unset, a scatter dataset without a stack id stands alone.
    chartjs::parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1],"stack":"s"},{"type":"scatter","data":[{"x":"a","y":1}]}]}}"#,
        false,
    )
    .unwrap();
}

#[test]
fn category_point_data_mixing_values_and_points_follows_its_first_item() {
    // Chart.js picks the parser from the first item: objects skip numbers, primitives skip
    // point objects (and nulls).
    let count = |data: &str| {
        let svg = render(&format!(
            r##"{{"type":"bar","data":{{"labels":["a","b"],"datasets":[{{"label":"bar","data":[1,1]}},{{"type":"scatter","label":"pts","backgroundColor":"#123456","data":{data}}}]}}}}"##
        ));
        svg.split('<')
            .filter(|tag| tag.starts_with("circle ") && tag.contains(r##"fill="#123456""##))
            .count()
    };
    assert_eq!(count(r#"[{"x":"a","y":1},5,{"x":"b","y":2}]"#), 2);
    assert_eq!(count(r#"[3,{"x":"b","y":2}]"#), 1);
    assert_eq!(count(r#"[null,{"x":"b","y":2}]"#), 0);
}

#[test]
fn bar_chart_point_dataset_accepts_point_radius_in_typed_schema() {
    use fulgur_chart::schema::chartjs::ChartJsSpec;
    serde_json::from_str::<ChartJsSpec>(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]},{"type":"scatter","pointRadius":6,"data":[{"x":"a","y":2}]}]}}"#,
    )
    .unwrap();
}

#[test]
fn scatter_dataset_with_duplicated_label_keeps_data_index() {
    // Chart.js `findOrAddLabel`: a label that appears twice resolves to the data index,
    // unless the label at the data index matches.
    let svg = render(
        r#"{"type":"bar","data":{"labels":["a","a","b"],"datasets":[
            {"label":"bar","data":[1,1,1]},
            {"type":"scatter","label":"pts","data":[{"x":"a","y":2},{"x":"b","y":2},{"x":"a","y":2}]}
        ]}}"#,
    );
    let xs: Vec<f64> = circles(&svg).iter().map(|p| p.0).collect();
    let b = text_x(&svg, "b").unwrap();
    // Point 0 names the label at its own index; point 1 names the unique "b"; point 2
    // names the duplicated "a" and falls back to index 2 ("b").
    assert!(xs[0] < xs[1], "{xs:?}");
    assert!(
        (xs[1] - b).abs() < 0.01 && (xs[2] - b).abs() < 0.01,
        "{xs:?}"
    );
}

#[test]
fn earlier_datasets_do_not_see_labels_appended_after_them() {
    // Chart.js parses datasets in order: the line's second value has no category when it
    // is parsed (only "a" exists), so it is skipped even though the scatter dataset later
    // appends "b". A line parsed after the scatter dataset does see "b".
    let svg = render(
        r##"{"type":"line","data":{"labels":["a"],"datasets":[
            {"label":"before","data":[1,1.5],"borderColor":"#111111"},
            {"type":"scatter","label":"pts","data":[{"x":"b","y":2}]},
            {"label":"after","data":[1,1.5],"borderColor":"#222222"}
        ]}}"##,
    );
    let b = text_x(&svg, "b").unwrap();
    let polyline_xs = |stroke: &str| -> Vec<f64> {
        svg.split("<polyline")
            .skip(1)
            // Only the polyline's own tag: the point markers drawn after it carry strokes too.
            .map(|el| &el[..el.find('>').unwrap()])
            .filter(|el| el.contains(&format!(r#"stroke="{stroke}""#)))
            .flat_map(|el| {
                let points = el.split(r#"points=""#).nth(1).unwrap();
                let points = &points[..points.find('"').unwrap()];
                points
                    .split_whitespace()
                    .map(|p| p.split(',').next().unwrap().parse::<f64>().unwrap())
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    assert!(
        polyline_xs("#111111").iter().all(|x| (x - b).abs() > 1.0),
        "{svg}"
    );
    assert!(
        polyline_xs("#222222").iter().any(|x| (x - b).abs() < 0.01),
        "{svg}"
    );
}

#[test]
fn line_chart_with_scatter_dataset_keeps_span_gaps_and_stepped() {
    // The line dataset keeps its line-chart options when a scatter dataset joins it.
    let json = r##"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
        {"label":"gaps","data":[1,null,3],"spanGaps":true,"borderColor":"#111111"},
        {"label":"steps","data":[1,2,3],"stepped":true,"borderColor":"#222222"},
        {"type":"scatter","label":"pts","data":[{"x":"b","y":2}]}
    ]}}"##;
    let svg = render(json);
    let polyline_points = |stroke: &str| -> usize {
        svg.split("<polyline")
            .skip(1)
            .filter(|el| el.contains(&format!(r#"stroke="{stroke}""#)))
            .map(|el| {
                let points = el.split(r#"points=""#).nth(1).unwrap();
                points[..points.find('"').unwrap()]
                    .split_whitespace()
                    .count()
            })
            .sum()
    };
    // spanGaps joins a and c in one segment; stepped adds a corner per step.
    assert_eq!(polyline_points("#111111"), 2, "{svg}");
    assert!(polyline_points("#222222") > 3, "{svg}");
}

#[test]
fn bubble_dataset_point_style_applies_on_category_charts() {
    for base in ["bar", "line"] {
        let svg = render(&format!(
            r#"{{"type":"{base}","data":{{"labels":["a"],"datasets":[
                {{"data":[1]}},
                {{"type":"bubble","pointStyle":"rect","data":[{{"x":"a","y":1,"r":8}}]}}
            ]}}}}"#
        ));
        // The r=8 bubble is a 16px square, not a circle.
        assert!(!svg.contains(r#" r="8""#), "{base}: {svg}");
        assert!(
            svg.matches(" Z\" fill=\"#ff6384\"").count() == 1,
            "{base}: {svg}"
        );
        // pointStyle: false hides the bubble.
        let hidden = render(&format!(
            r##"{{"type":"{base}","data":{{"labels":["a"],"datasets":[
                {{"data":[1]}},
                {{"type":"bubble","pointStyle":false,"backgroundColor":"#123456","data":[{{"x":"a","y":1,"r":8}}]}}
            ]}}}}"##
        ));
        assert!(!hidden.contains("#123456"), "{base}: {hidden}");
    }
}

#[test]
fn extra_value_scale_begins_at_zero_only_with_bar_defaults() {
    // Chart.js 4.6.2 `mergeScaleConfig`: an extra scale gets the bar `beginAtZero` default
    // from a `bar` base type when configured, or from a bar dataset on it.
    let has_zero_and_fifty = |json: &str| {
        let svg = render(json);
        (svg.matches(">0</text>").count(), svg.contains(">50</text>"))
    };
    // Undeclared y1 used only by a scatter dataset: 50..60.
    assert_eq!(
        has_zero_and_fifty(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"type":"line","data":[5,6]},{"type":"scatter","yAxisID":"y1","data":[{"x":"a","y":50},{"x":"b","y":60}]}]},"options":{"scales":{"y":{}}}}"#
        ),
        (1, true)
    );
    // Line base type, configured y1 used by a line dataset: 50..60.
    assert_eq!(
        has_zero_and_fifty(
            r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"type":"bar","data":[5,6]},{"type":"line","yAxisID":"y1","data":[50,60]}]},"options":{"scales":{"y":{},"y1":{"position":"right"}}}}"#
        ),
        (1, true)
    );
    // The first y scale's `beginAtZero` does not carry over to an undeclared y1.
    assert_eq!(
        has_zero_and_fifty(
            r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[5,6]},{"yAxisID":"y1","data":[50,60]}]},"options":{"scales":{"y":{"beginAtZero":true}}}}"#
        ),
        (1, true)
    );
    // Bar base type, configured y1: 0..60.
    assert_eq!(
        has_zero_and_fifty(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[5,6]},{"type":"line","yAxisID":"y1","data":[50,60]}]},"options":{"scales":{"y":{},"y1":{"position":"right"}}}}"#
        ),
        (2, true)
    );
}

/// Left-axis (`Anchor::End`) tick labels of a scene, in drawing order.
fn left_tick_labels(json: &str) -> Vec<String> {
    let spec = chartjs::parse(json, true).unwrap();
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text {
                anchor: fulgur_chart::scene::Anchor::End,
                content,
                ..
            } => Some(content.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn bar_dataset_on_y1_leaves_a_line_y_scale_fitted_to_its_data() {
    // Chart.js 4.6.2: the line-only `y` scale spans 42–62 (no beginAtZero), while the
    // bar dataset's `y1` starts at zero.
    let json = r#"{"type":"line","data":{"labels":["a","b","c","d","e"],"datasets":[
        {"label":"l","data":[42,55,48,61,58]},
        {"label":"b","type":"bar","data":[120,180,150,210,190],"yAxisID":"y1"}]},
        "options":{"plugins":{"legend":{"display":false}},
        "scales":{"y":{"position":"left"},"y1":{"position":"right","grid":{"drawOnChartArea":false}}}}}"#;
    let mut got: Vec<f64> = left_tick_labels(json)
        .iter()
        .map(|label| label.parse().unwrap())
        .collect();
    got.sort_by(f64::total_cmp);
    assert_eq!(got.first(), Some(&42.0), "{got:?}");
    assert_eq!(got.last(), Some(&62.0));
}

#[test]
fn bar_dataset_on_y_still_begins_y_at_zero() {
    let json = r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
        {"label":"b","type":"bar","data":[42,55,48]},
        {"label":"l","data":[120,180,150],"yAxisID":"y1"}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"position":"left"},"y1":{"position":"right"}}}}"#;
    let got: Vec<f64> = left_tick_labels(json)
        .iter()
        .map(|label| label.parse().unwrap())
        .collect();
    assert!(got.contains(&0.0), "y must begin at zero, got {got:?}");
}

/// The `d` of the first filled path drawn in `fill`.
fn fill_path<'a>(svg: &'a str, fill: &str) -> &'a str {
    let marker = format!(r#"" fill="{fill}" stroke="none""#);
    let end = svg.find(&marker).expect("filled path");
    let start = svg[..end].rfind(r#"<path d=""#).expect("path start") + r#"<path d=""#.len();
    &svg[start..end]
}

#[test]
fn stepped_line_fill_in_a_bar_chart_steps_like_its_stroke() {
    // Chart.js fills a stepped line with `_steppedLineTo` too: every corner of the stroke is
    // a corner of the fill, the gap at b bridged by spanGaps.
    let svg = render(
        r#"{"type":"bar","data":{"labels":["a","b","c","d"],"datasets":[
            {"label":"B","data":[3,5,2,4]},
            {"label":"L","type":"line","data":[4,null,6,3],"spanGaps":true,"stepped":true,
             "fill":"origin"}]}}"#,
    );
    let start =
        svg.find(r#"<polyline points=""#).expect("line stroke") + r#"<polyline points=""#.len();
    let end = start + svg[start..].find('"').unwrap();
    let fill = fill_path(&svg, "#ff6384");
    let corners: Vec<&str> = svg[start..end].split(' ').collect();
    assert_eq!(corners.len(), 5, "{corners:?}");
    for corner in corners {
        assert!(
            fill.contains(&corner.replace(',', " ")),
            "{corner} not on {fill}"
        );
    }
}

#[test]
fn curved_line_fill_in_a_bar_chart_follows_its_curve() {
    let svg = render(
        r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
            {"label":"B","data":[3,5,2]},
            {"label":"L","type":"line","data":[4,1,6],"cubicInterpolationMode":"monotone",
             "fill":"origin"}]}}"#,
    );
    // A straight fill would have 3 top points and 2 base corners; the curve is flattened
    // into many more.
    let fill = fill_path(&svg, "#ff6384");
    assert!(fill.matches(" L ").count() > 10, "{fill}");
}

/// The `points` of every `<polyline>` stroked in `stroke`, as "x y" pairs.
fn polyline_points(svg: &str, stroke: &str) -> Vec<String> {
    let stroke = format!(r#"stroke="{stroke}""#);
    let line = svg
        .split("<polyline ")
        .skip(1)
        .find(|element| element[..element.find('>').unwrap()].contains(&stroke))
        .expect("polyline");
    let start = line.find(r#"points=""#).expect("points") + r#"points=""#.len();
    let end = start + line[start..].find('"').unwrap();
    line[start..end]
        .split(' ')
        .map(|point| point.replace(',', " "))
        .collect()
}

#[test]
fn stack_fill_in_a_bar_chart_keeps_a_straight_lower_edge() {
    // Chart.js `_buildStackLine` is a plain LineElement: the lower edge runs straight
    // through the line below even when the filled line steps.
    let svg = render(
        r##"{"type":"bar","data":{"labels":["a","b","c","d","e"],"datasets":[
            {"label":"B","data":[3,5,2,4,6]},
            {"label":"L1","type":"line","data":[2,6,1,5,3],"borderColor":"#00aa00"},
            {"label":"L2","type":"line","data":[7,9,8,9,10],"stepped":true,"fill":"stack",
             "borderColor":"#ff0000","backgroundColor":"#ff0000"}]}}"##,
    );
    let top = polyline_points(&svg, "#ff0000");
    let mut bottom = polyline_points(&svg, "#00aa00");
    bottom.reverse();
    let expected = format!("M {} L {} Z", top.join(" L "), bottom.join(" L "));
    assert_eq!(fill_path(&svg, "#ff0000"), expected);
}

/// A scatter chart led by a line dataset, with `extra` JSON appended to its root object.
fn line_led_scatter(extra: &str) -> String {
    format!(
        r##"{{"type":"scatter","data":{{"labels":["a","b","c","d"],"datasets":[
        {{"label":"L","type":"line","data":[{{"x":1,"y":2}},{{"x":3,"y":5}},{{"x":6,"y":3}}]}},
        {{"label":"S","data":[{{"x":2,"y":4}},{{"x":5,"y":1}}]}}]}}{extra}}}"##
    )
}

#[test]
fn a_scatter_chart_led_by_a_line_dataset_draws_like_a_line_chart() {
    // Chart.js `mergeScaleConfig`: the first dataset's defaults win, so a line leading a
    // scatter / bubble chart makes `x` a category scale, as on a line chart.
    let scatter = line_led_scatter("");
    let line = scatter
        .replace(r#""type":"scatter""#, r#""type":"line""#)
        .replace(r#"{"label":"S","#, r#"{"label":"S","type":"scatter","#);
    let svg = render(&scatter);
    assert!(
        svg.contains(">a</text>") && svg.contains(">d</text>"),
        "category x"
    );
    assert_eq!(svg, render(&line));
    let bubble = scatter.replace(r#""type":"scatter""#, r#""type":"bubble""#);
    let bubble_line = line.replace(r#""type":"scatter","#, r#""type":"bubble","#);
    assert_eq!(render(&bubble), render(&bubble_line));
    // `xAxisID: "x"` names the same scale; a category `x` keeps the category.
    let same_id = scatter.replace(r#""type":"line","#, r#""type":"line","xAxisID":"x","#);
    assert_eq!(render(&same_id), svg);
    let category = line_led_scatter(r#","options":{"scales":{"x":{"type":"category"}}}"#);
    assert!(render(&category).contains(">a</text>"));
}

#[test]
fn a_configured_x_keeps_a_line_led_scatter_chart_linear() {
    // A configured `x` takes the scatter chart's linear default before the datasets'
    // defaults are merged in, whatever else it sets.
    for scales in [
        r#"{"x":{"type":"linear"}}"#,
        r##"{"x":{"grid":{"color":"#ff0000"}}}"##,
    ] {
        let svg = render(&line_led_scatter(&format!(
            r#","options":{{"scales":{scales}}}"#
        )));
        assert!(
            svg.contains(">6.0</text>"),
            "linear x ticks reach 6: {scales}"
        );
        assert!(!svg.contains(">a</text>"), "no category labels: {scales}");
    }
}

/// `cy` of the circles filled with `fill`, in paint order.
fn circle_ys(svg: &str, fill: &str) -> Vec<f64> {
    let needle = format!(r#"fill="{fill}""#);
    svg.split("<circle ")
        .skip(1)
        .filter(|tag| tag[..tag.find('>').unwrap()].contains(&needle))
        .map(|tag| {
            let start = tag.find(" cy=\"").unwrap() + 5;
            tag[start..start + tag[start..].find('"').unwrap()]
                .parse()
                .unwrap()
        })
        .collect()
}

/// The pixel y of a value, read off the horizontal grid lines: one per tick of `ticks`
/// (bottom to top), mapped linearly between the lowest and the highest.
fn value_y(svg: &str, ticks: &[String]) -> impl Fn(f64) -> f64 + use<> {
    let attr = |tag: &str, name: &str| -> f64 {
        let start = tag.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
        tag[start..start + tag[start..].find('"').unwrap()]
            .parse()
            .unwrap()
    };
    let mut ys: Vec<f64> = svg
        .split("<line ")
        .skip(1)
        .map(|tag| &tag[..tag.find('>').unwrap()])
        .filter(|tag| tag.contains(r##"stroke="#e0e0e0""##) && attr(tag, "y1") == attr(tag, "y2"))
        .map(|tag| attr(tag, "y1"))
        .collect();
    ys.sort_by(|a, b| b.total_cmp(a));
    ys.dedup();
    assert_eq!(ys.len(), ticks.len(), "{ys:?} {ticks:?}");
    let values: Vec<f64> = ticks.iter().map(|tick| tick.parse().unwrap()).collect();
    let (v_low, v_high) = (values[0], values[values.len() - 1]);
    let (y_low, y_high) = (ys[0], ys[ys.len() - 1]);
    move |v| y_low + (v - v_low) / (v_high - v_low) * (y_high - y_low)
}

#[test]
fn scatter_datasets_stack_on_a_stacked_bar_chart() {
    // Chart.js stacks a scatter dataset by the category each point parses to. Scatter
    // datasets share the "scatter" stack: pts2 starts from the last pts point in each
    // category, and the opposite-signed -3 in "c" does not lift it.
    let json = r##"{"type":"bar","options":{"scales":{"y":{"stacked":true}}},"data":{"labels":["a","b","c"],"datasets":[{"label":"bar","data":[3,5,-2]},{"type":"line","label":"line","data":[1,2,4]},{"type":"scatter","label":"pts","backgroundColor":"#123456","pointRadius":5,"data":[{"x":"a","y":2},{"x":"b","y":1},{"x":"b","y":4},{"x":"c","y":-3}]},{"type":"scatter","label":"pts2","backgroundColor":"#654321","pointRadius":5,"data":[{"x":"a","y":1},{"x":"b","y":1},{"x":"c","y":1}]}]}}"##;
    let ticks = left_tick_labels(json);
    assert_eq!(ticks.first().map(String::as_str), Some("-3"), "{ticks:?}");
    assert_eq!(ticks.last().map(String::as_str), Some("5"), "{ticks:?}");
    let svg = render(json);
    let y = value_y(&svg, &ticks);
    let near = |got: &[f64], want: &[f64]| {
        got.len() == want.len()
            && got
                .iter()
                .zip(want)
                .all(|(got, want)| (got - y(*want)).abs() < 0.6)
    };
    let pts = circle_ys(&svg, "#123456");
    assert!(near(&pts, &[2.0, 1.0, 4.0, -3.0]), "{pts:?}");
    let pts2 = circle_ys(&svg, "#654321");
    assert!(near(&pts2, &[3.0, 5.0, 1.0]), "{pts2:?}");
}

#[test]
fn a_stacked_bubble_lifts_later_datasets_but_draws_at_its_own_value() {
    // `BubbleController` places a bubble at its parsed value, yet the bubble still joins
    // its stack: bar2 starts above it, and the stacked total widens the value scale.
    let json = r##"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"label":"bar","data":[3,5],"stack":"s"},{"type":"bubble","label":"bub","stack":"s","backgroundColor":"#123456","data":[{"x":"a","y":2,"r":6},{"x":"b","y":-4,"r":6}]},{"label":"bar2","backgroundColor":"#abcdef","data":[2,2],"stack":"s"}]}}"##;
    let ticks = left_tick_labels(json);
    assert_eq!(ticks.first().map(String::as_str), Some("-4"), "{ticks:?}");
    assert_eq!(ticks.last().map(String::as_str), Some("8"), "{ticks:?}");
    let svg = render(json);
    let y = value_y(&svg, &ticks);
    let bubbles = circle_ys(&svg, "#123456");
    assert_eq!(bubbles.len(), 2, "{svg}");
    assert!((bubbles[0] - y(2.0)).abs() < 0.6, "{bubbles:?}");
    assert!((bubbles[1] - y(-4.0)).abs() < 0.6, "{bubbles:?}");
    // bar2 in "a" spans 5..7: bar (3) plus the bubble (2) below it.
    let bar2 = svg
        .split("<rect ")
        .find(|tag| tag.contains(r##"fill="#abcdef""##) && !tag.contains(r#"height="12""#))
        .unwrap();
    let attr = |name: &str| -> f64 {
        let start = bar2.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
        bar2[start..start + bar2[start..].find('"').unwrap()]
            .parse()
            .unwrap()
    };
    assert!((attr("y") - y(7.0)).abs() < 0.6, "{bar2}");
    assert!((attr("y") + attr("height") - y(5.0)).abs() < 0.6, "{bar2}");
}

#[test]
fn a_stacked_scatter_line_follows_its_stacked_points() {
    // A scatter dataset can join the line datasets' stack by naming it. Last in order, it
    // stacks on both lines, and its `showLine` line joins the stacked points.
    let spec = |order: &str| {
        format!(
            r##"{{"type":"bar","options":{{"scales":{{"y":{{"stacked":true}}}}}},"data":{{"labels":["a","b"],"datasets":[{{"type":"line","label":"l1","data":[2,3]}},{{"type":"line","label":"l2","borderColor":"#ff0000","data":[1,1]}},{{"type":"scatter","label":"pts","stack":"line"{order},"showLine":true,"borderColor":"#123456","backgroundColor":"#123456","data":[{{"x":"a","y":1}},{{"x":"b","y":2}}]}}]}}}}"##
        )
    };
    let line_ys = |svg: &str, stroke: &str| -> Vec<f64> {
        polyline_points(svg, stroke)
            .iter()
            .map(|point| point.split(' ').nth(1).unwrap().parse().unwrap())
            .collect()
    };
    let svg = render(&spec(""));
    let y = value_y(&svg, &left_tick_labels(&spec("")));
    let pts = circle_ys(&svg, "#123456");
    // 2 + 1 + 1 and 3 + 1 + 2.
    assert_eq!(pts.len(), 2, "{svg}");
    assert!((pts[0] - y(4.0)).abs() < 0.6, "{pts:?}");
    assert!((pts[1] - y(6.0)).abs() < 0.6, "{pts:?}");
    let line = line_ys(&svg, "#123456");
    assert_eq!(line.len(), 2, "{line:?}");
    assert!((line[0] - pts[0]).abs() < 0.01, "{line:?}");
    assert!((line[1] - pts[1]).abs() < 0.01, "{line:?}");
    // First by `order`, it sits at its own values and the lines stack on it.
    let svg = render(&spec(r#","order":-1"#));
    let y = value_y(&svg, &left_tick_labels(&spec(r#","order":-1"#)));
    let pts = circle_ys(&svg, "#123456");
    assert!((pts[0] - y(1.0)).abs() < 0.6, "{pts:?}");
    assert!((pts[1] - y(2.0)).abs() < 0.6, "{pts:?}");
    let top = line_ys(&svg, "#ff0000");
    assert!((top[0] - y(4.0)).abs() < 0.6, "{top:?}");
    assert!((top[1] - y(6.0)).abs() < 0.6, "{top:?}");
}
