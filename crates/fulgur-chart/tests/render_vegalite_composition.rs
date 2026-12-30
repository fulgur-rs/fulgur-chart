use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, VegaCompositionNode};
use fulgur_chart::scene::{Prim, Scene};

/// Parse a composition and fit its Vega-Lite views to the canvas cells it renders.
fn parsed(json: &str) -> fulgur_chart::ir::ChartSpec {
    let mut spec = vegalite::parse(json, false).expect("composition parses");
    fulgur_chart::layout::resolve_view_size(&mut spec);
    spec
}

fn parsed_example(path: &str) -> fulgur_chart::ir::ChartSpec {
    let mut spec = vegalite::parse(path, true).expect("composition example parses");
    fulgur_chart::layout::resolve_view_size(&mut spec);
    spec
}

fn collect_groups(items: &[Prim], output: &mut Vec<(f64, f64, bool)>) {
    for item in items {
        if let Prim::Group {
            translate_x,
            translate_y,
            clip,
            children,
        } = item
        {
            output.push((*translate_x, *translate_y, clip.is_some()));
            collect_groups(children, output);
        }
    }
}

/// The groups of a root layer, or the views of a root concatenation, inside the groups that
/// place the root on the image.
fn layer_items(scene: &Scene) -> &[Prim] {
    let mut items = scene.items.as_slice();
    loop {
        let group = items.iter().find_map(|item| match item {
            Prim::Group { children, .. } => Some(children),
            _ => None,
        });
        let groups = items
            .iter()
            .filter(|item| matches!(item, Prim::Group { .. }))
            .count();
        match group {
            Some(children) if groups == 1 => items = children,
            _ => return items,
        }
    }
}

fn count_text(items: &[Prim], content: &str) -> usize {
    items
        .iter()
        .map(|item| match item {
            Prim::Text { content: text, .. } if text == content => 1,
            Prim::StyledText(text) if text.content == content => 1,
            Prim::Group { children, .. } => count_text(children, content),
            _ => 0,
        })
        .sum()
}

fn count_filled_rects(items: &[Prim], fill: fulgur_chart::ir::Color) -> usize {
    items
        .iter()
        .map(|item| match item {
            Prim::Rect { fill: color, .. } if *color == fill => 1,
            Prim::Group { children, .. } => count_filled_rects(children, fill),
            _ => 0,
        })
        .sum()
}

fn rect_centers(
    items: &[Prim],
    fill: fulgur_chart::ir::Color,
    parent_x: f64,
    parent_y: f64,
    output: &mut Vec<(f64, f64)>,
) {
    for item in items {
        match item {
            Prim::Rect {
                x,
                y,
                w,
                h,
                fill: item_fill,
            } if *item_fill == fill => {
                output.push((parent_x + x + w / 2.0, parent_y + y + h / 2.0))
            }
            Prim::Group {
                translate_x,
                translate_y,
                children,
                ..
            } => rect_centers(
                children,
                fill,
                parent_x + translate_x,
                parent_y + translate_y,
                output,
            ),
            _ => {}
        }
    }
}

fn count_lines_with_stroke(items: &[Prim], stroke: fulgur_chart::ir::Color) -> usize {
    items
        .iter()
        .map(|item| match item {
            Prim::Line { stroke: color, .. } if *color == stroke => 1,
            Prim::Group { children, .. } => count_lines_with_stroke(children, stroke),
            _ => 0,
        })
        .sum()
}

fn collect_line_strokes(items: &[Prim], output: &mut Vec<fulgur_chart::ir::Color>) {
    for item in items {
        match item {
            Prim::Line { stroke, .. } => output.push(*stroke),
            Prim::Group { children, .. } => collect_line_strokes(children, output),
            _ => {}
        }
    }
}

fn count_circles(items: &[Prim]) -> usize {
    items
        .iter()
        .map(|item| match item {
            Prim::Circle { .. } | Prim::ClippedCircle { .. } => 1,
            Prim::Group { children, .. } => count_circles(children),
            _ => 0,
        })
        .sum()
}

fn collect_text_and_point_marks(
    items: &[Prim],
    parent_x: f64,
    parent_y: f64,
    texts: &mut Vec<(String, f64, f64, fulgur_chart::ir::Color, f64)>,
    points: &mut Vec<(f64, f64, fulgur_chart::ir::Color)>,
) {
    for item in items {
        match item {
            Prim::Group {
                translate_x,
                translate_y,
                children,
                ..
            } => collect_text_and_point_marks(
                children,
                parent_x + translate_x,
                parent_y + translate_y,
                texts,
                points,
            ),
            Prim::StyledText(text) => texts.push((
                text.content.clone(),
                parent_x + text.x,
                parent_y + text.y,
                text.fill,
                text.size,
            )),
            // Points are hollow by default: the outline carries their color.
            Prim::Circle { cx, cy, stroke, .. } | Prim::ClippedCircle { cx, cy, stroke, .. } => {
                points.push((parent_x + cx, parent_y + cy, *stroke));
            }
            _ => {}
        }
    }
}

fn collect_circle_centers(items: &[Prim], output: &mut Vec<(f64, f64)>) {
    for item in items {
        match item {
            Prim::Circle { cx, cy, .. } | Prim::ClippedCircle { cx, cy, .. } => {
                output.push((*cx, *cy));
            }
            Prim::Group { children, .. } => collect_circle_centers(children, output),
            _ => {}
        }
    }
}

/// The legends of the composition with their entry labels, from the root down.
fn legends(spec: &fulgur_chart::ir::ChartSpec) -> Vec<(String, Vec<String>)> {
    fn visit(node: &VegaCompositionNode, output: &mut Vec<(String, Vec<String>)>) {
        for legend in &node.legends().legends {
            let labels = legend.entries.iter().map(|entry| entry.label.clone());
            output.push((legend.title.clone().unwrap_or_default(), labels.collect()));
        }
        let children = match node {
            VegaCompositionNode::Unit(_) => return,
            VegaCompositionNode::Layer(layer) => &layer.children,
            VegaCompositionNode::Concat(concat) => &concat.children,
        };
        children.iter().for_each(|child| visit(child, output));
    }
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition root expected")
    };
    let mut output = Vec::new();
    visit(root, &mut output);
    output
}

fn collect_text_positions(items: &[Prim], content: &str, output: &mut Vec<(f64, f64)>) {
    for item in items {
        match item {
            Prim::Text {
                x,
                y,
                content: text,
                ..
            } if text == content => output.push((*x, *y)),
            Prim::StyledText(text) if text.content == content => output.push((text.x, text.y)),
            Prim::Group {
                translate_x,
                translate_y,
                children,
                ..
            } => {
                let mut nested = Vec::new();
                collect_text_positions(children, content, &mut nested);
                output.extend(
                    nested
                        .into_iter()
                        .map(|(x, y)| (x + translate_x, y + translate_y)),
                );
            }
            _ => {}
        }
    }
}

fn count_line_groups(items: &[Prim]) -> usize {
    items
        .iter()
        .map(|item| match item {
            Prim::Group { children, .. }
                if children.iter().any(|child| {
                    matches!(
                        child,
                        Prim::ClippedPath { .. }
                            | Prim::ClippedCircle { .. }
                            | Prim::Polyline { .. }
                            | Prim::StyledPolyline { .. }
                            | Prim::Circle { .. }
                    )
                }) =>
            {
                1
            }
            Prim::Group { children, .. } => count_line_groups(children),
            _ => 0,
        })
        .sum()
}

fn assert_scene_dimensions(spec: &fulgur_chart::ir::ChartSpec, scene: &Scene) {
    assert!((spec.width - scene.width).abs() < 0.001);
    assert!((spec.height - scene.height).abs() < 0.001);
}

#[test]
fn layer_bar_line_keeps_paint_order_and_shared_frame() {
    let spec = parsed(
        r##"{
          "data":{"values":[{"x":"A","bar":2,"line":4},{"x":"B","bar":5,"line":3}]},
          "encoding":{"x":{"field":"x","type":"nominal"}},
          "layer":[
            {"mark":"bar","encoding":{"y":{"field":"bar","type":"quantitative"}}},
            {"mark":{"type":"line","point":true},"encoding":{"y":{"field":"line","type":"quantitative"}}}
          ]
        }"##,
    );
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition chart kind expected");
    };
    let VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("layer node expected");
    };
    let VegaCompositionNode::Unit(bar) = &layer.children[0] else {
        panic!("first child must be a unit");
    };
    let VegaCompositionNode::Unit(line) = &layer.children[1] else {
        panic!("second child must be a unit");
    };
    assert!(matches!(&bar.spec.kind, ChartKind::Bar { .. }));
    assert!(matches!(&line.spec.kind, ChartKind::Line { .. }));

    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("layer scene builds");
    assert_scene_dimensions(&spec, &scene);
    let layers = layer_items(&scene);
    let bar = layers.iter().position(|item| matches!(
        item,
        Prim::Group { children, .. }
            if children.iter().any(|child| matches!(
                child,
                Prim::ClippedPath { fill: Some(_), .. } | Prim::Path { fill: Some(_), .. } | Prim::Rect { .. }
            ))
    )).expect("bar marks are a grouped layer contribution");
    let line = layers.iter().position(|item| matches!(
        item,
        Prim::Group { children, .. }
            if children.iter().any(|child| matches!(child, Prim::Polyline { .. } | Prim::StyledPolyline { .. }))
    )).expect("line marks are a grouped layer contribution");
    assert!(
        bar < line,
        "earlier layer mark must paint before later line mark"
    );
}

#[test]
fn vegalite_layer_shares_text_color_size_scales_and_plot_frame() {
    let spec = parsed(
        r##"{
          "data":{"values":[
            {"x":0,"y":0,"label":"Low","group":"A","size":10},
            {"x":10,"y":10,"label":"Middle","group":"B","size":30}
          ]},
          "encoding":{
            "x":{"field":"x","type":"quantitative"},
            "y":{"field":"y","type":"quantitative"},
            "color":{"field":"group","type":"nominal"},
            "size":{"field":"size","type":"quantitative"}
          },
          "resolve":{"scale":{"x":"shared","y":"shared","color":"shared","size":"shared"}},
          "layer":[
            {"mark":"point"},
            {"mark":"text","data":{"values":[
              {"x":0,"y":0,"label":"Low","group":"A","size":10},
              {"x":20,"y":20,"label":"Extra","group":"C","size":50}
            ]},"encoding":{"text":{"field":"label"}}}
          ]
        }"##,
    );
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition chart kind expected");
    };
    let VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("layer node expected");
    };
    let VegaCompositionNode::Unit(point) = &layer.children[0] else {
        panic!("first child should be a point unit");
    };
    let VegaCompositionNode::Unit(text) = &layer.children[1] else {
        panic!("second child should be a text unit");
    };
    let expected_color = Some(fulgur_chart::ir::VegaScaleDomain::Categories(vec![
        "A".into(),
        "B".into(),
        "C".into(),
    ]));
    let expected_x = Some(fulgur_chart::ir::VegaScaleDomain::Numeric {
        min: 0.0,
        max: 20.0,
    });
    let expected_y = expected_x.clone();
    let expected_size = Some(fulgur_chart::ir::VegaScaleDomain::Numeric {
        min: 10.0,
        max: 50.0,
    });
    for leaf in [point, text] {
        assert_eq!(leaf.scales.x, expected_x);
        assert_eq!(leaf.scales.y, expected_y);
        assert_eq!(leaf.scales.color, expected_color);
        assert_eq!(leaf.scales.size, expected_size);
    }
    let ChartKind::VegaText(data) = &text.spec.kind else {
        panic!("text leaf should retain text marks")
    };
    // The shared 10..50 domain extends to zero for the size scale.
    assert!((data.marks[0].size - 14.4).abs() < 1e-9);
    assert_eq!(data.marks[1].size, 40.0);

    let measurer = fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene_checked(&spec, &measurer)
        .expect("text and point marks share the layer frame");
    let mut texts = Vec::new();
    let mut points = Vec::new();
    collect_text_and_point_marks(&scene.items, 0.0, 0.0, &mut texts, &mut points);
    let low = texts.iter().find(|(content, ..)| content == "Low").unwrap();
    let matching_point = points
        .iter()
        .min_by(|left, right| {
            (left.0 - low.1)
                .hypot(left.1 - low.2)
                .total_cmp(&(right.0 - low.1).hypot(right.1 - low.2))
        })
        .expect("point mark should render");
    assert!((low.1 - matching_point.0).abs() < 1e-6);
    assert!((low.2 - matching_point.1).abs() < 1e-6);
    assert_eq!(
        low.3,
        fulgur_chart::ir::Color {
            a: 1.0,
            ..matching_point.2
        },
        "shared color category uses one palette slot"
    );
}

#[test]
fn vegalite_layer_shares_text_opacity_domain() {
    let spec = parsed(
        r#"{
          "layer":[
            {"mark":"text","data":{"values":[{"x":0,"y":0,"label":"first","opacity":10},{"x":1,"y":1,"label":"low","opacity":0}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"},"opacity":{"field":"opacity","type":"quantitative"}}},
            {"mark":"text","data":{"values":[{"x":0,"y":0,"label":"second","opacity":10},{"x":1,"y":1,"label":"high","opacity":100}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"},"opacity":{"field":"opacity","type":"quantitative"}}}
          ]
        }"#,
    );
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition chart kind expected");
    };
    let VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("layer node expected");
    };
    let alpha_for = |node: &VegaCompositionNode, content: &str| {
        let VegaCompositionNode::Unit(leaf) = node else {
            panic!("unit text leaf expected");
        };
        let ChartKind::VegaText(data) = &leaf.spec.kind else {
            panic!("text mark expected");
        };
        data.marks
            .iter()
            .find(|mark| mark.text == content)
            .expect("text label exists")
            .fill
            .a
    };
    let first = alpha_for(&layer.children[0], "first");
    let second = alpha_for(&layer.children[1], "second");
    assert!(
        (first - second).abs() < 1e-6,
        "shared opacity value mapped to {first} and {second}"
    );
}

#[test]
fn a_layer_shows_the_title_of_its_first_view() {
    let spec = parsed(
        r##"{
          "layer":[
            {"mark":"bar","title":"First unit","data":{"values":[{"x":"A","y":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}},
            {"mark":"line","title":"Second unit","data":{"values":[{"x":"A","y":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}
          ]
        }"##,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("layer titles render");

    assert_eq!(count_text(&scene.items, "First unit"), 1);
    assert_eq!(count_text(&scene.items, "Second unit"), 0);
}

#[test]
fn layer_independent_axes_get_separate_gutters() {
    let json = r#"{
          "data":{"values":[{"x":"A","left":2,"right":8},{"x":"B","left":5,"right":3}]},
          "layer":[
            {"mark":"line","encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"left","type":"quantitative"}}},
            {"mark":"line","encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"right","type":"quantitative"}}}
          ],
          "resolve":{"scale":{"x":"independent","y":"independent"},"axis":{"x":"independent","y":"independent"}}
        }"#;
    let spec = parsed(json);
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition root expected")
    };
    let VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("layer expected")
    };
    let measurer = fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene_checked(&spec, &measurer).expect("layout builds");
    assert_eq!(scene.width, spec.width);
    let shared = parsed(&json.replace("\"independent\"", "\"shared\""));
    assert!(
        scene.width > shared.width + 5.0,
        "the second y axis takes room beside the view"
    );
    assert!(
        scene.height > shared.height + 5.0,
        "the second x axis takes room above the view"
    );
    assert_eq!(layer.width, 40.0);
    let mut groups = Vec::new();
    collect_groups(&scene.items, &mut groups);
    assert_eq!(
        count_line_groups(&scene.items),
        2,
        "each independently scaled layer keeps its mark: {groups:?}"
    );
    let mut y_titles = Vec::new();
    collect_text_positions(&scene.items, "right", &mut y_titles);
    assert!(
        y_titles.iter().any(|(x, _)| *x > layer.width - 8.0),
        "the second y axis lies right of the view: {y_titles:?}"
    );
    let mut x_labels = Vec::new();
    collect_text_positions(&scene.items, "A", &mut x_labels);
    assert_eq!(
        x_labels.len(),
        2,
        "each independent x axis contributes labels"
    );
    assert!(
        x_labels[1].1 < 80.0,
        "second independent x axis moves above the plot: {x_labels:?}"
    );
}

#[test]
fn layer_shared_domains_align_child_marks_on_the_same_frame() {
    let spec = parsed(
        r#"{
          "layer":[
            {"mark":"bar","data":{"values":[{"x":"A","y":2},{"x":"B","y":10}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}},
            {"mark":{"type":"line","point":true},"data":{"values":[{"x":"B","y":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}
          ]
        }"#,
    );
    let VegaCompositionNode::Layer(layer) = (match &spec.kind {
        ChartKind::VegaComposition(root) => root.as_ref(),
        _ => panic!("composition root expected"),
    }) else {
        panic!("layer node expected");
    };
    let VegaCompositionNode::Unit(line) = &layer.children[1] else {
        panic!("line leaf expected");
    };
    let measurer = fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
    let mut resolved_line = (*line.spec).clone();
    resolved_line.size_mode = fulgur_chart::ir::SizeMode::Canvas;
    resolved_line.categories = vec!["A".into(), "B".into()];
    resolved_line.series[0].values = vec![f64::NAN, 2.0];
    resolved_line.y_axis.min = Some(2.0);
    resolved_line.y_axis.max = Some(10.0);
    let frame = fulgur_chart::layout::common::compute(&resolved_line, &measurer);
    let scene = fulgur_chart::layout::build_scene_checked(&spec, &measurer).expect("layer builds");
    let mut circles = Vec::new();
    fn collect_circles(items: &[Prim], circles: &mut Vec<(f64, f64)>) {
        for item in items {
            match item {
                Prim::Circle { cx, cy, .. } | Prim::ClippedCircle { cx, cy, .. } => {
                    circles.push((*cx, *cy))
                }
                Prim::Group { children, .. } => collect_circles(children, circles),
                _ => {}
            }
        }
    }
    collect_circles(&scene.items, &mut circles);
    assert_eq!(
        circles.len(),
        1,
        "the line's single data point remains at category B"
    );
    assert!(
        circles[0].0 > frame.plot_left + (frame.plot_right - frame.plot_left) * 0.6,
        "shared categorical x domain places B in the second slot: {:?}",
        circles[0]
    );
    assert!(
        circles[0].1 > frame.plot_top + (frame.plot_bottom - frame.plot_top) * 0.75,
        "shared numeric y domain places value 2 near the lower end: {:?}",
        circles[0]
    );
}

#[test]
fn concat_nodes_report_derived_dimensions_and_order() {
    let spec = parsed(
        r#"{
          "width":999,"height":999,"spacing":12,
          "hconcat":[
            {"width":160,"height":100,"mark":"bar","data":{"values":[{"x":"A","y":1}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}},
            {"width":160,"height":100,"mark":"line","data":{"values":[{"x":"B","y":2}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}}
          ]
        }"#,
    );
    // Vega-Lite gives a concatenation no size of its own.
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition root expected")
    };
    let VegaCompositionNode::Concat(concat) = root.as_ref() else {
        panic!("hconcat expected")
    };
    let cells: Vec<(f64, f64)> = concat
        .children
        .iter()
        .map(|child| match child {
            VegaCompositionNode::Unit(leaf) => (leaf.spec.width, leaf.spec.height),
            _ => panic!("units expected"),
        })
        .collect();
    assert_eq!(cells, [(160.0, 100.0), (160.0, 100.0)]);
    assert_eq!(concat.layout.spacing.row, 12.0);
    assert_eq!((concat.width, concat.height), (332.0, 100.0));
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("concat scene builds");
    let mut groups = Vec::new();
    collect_groups(&scene.items, &mut groups);
    // The first view with half its x axis line, the gap, and the whole pixels of the axis
    // labels ("0.0" to "2.0") left of the second view.
    let second = groups
        .iter()
        .map(|(x, _, _)| *x)
        .find(|x| *x > 160.0)
        .expect("second view");
    let labels = second - (160.5 + 12.0);
    assert!(labels > 10.0 && labels.fract() == 0.0, "{groups:?}");
}

#[test]
fn concat_shared_legends_render_once() {
    let spec = parsed(
        r#"{
          "hconcat":[
            {"mark":{"type":"line","point":true},"data":{"values":[{"x":"A","y":1,"group":"north"},{"x":"B","y":3,"group":"north"}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}},
            {"mark":{"type":"line","point":true},"data":{"values":[{"x":"A","y":4,"group":"north"},{"x":"B","y":2,"group":"north"}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}}
          ]
        }"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("concat scene builds");
    assert_eq!(
        count_text(&scene.items, "north"),
        1,
        "shared color legend is emitted once"
    );
    let child_groups = layer_items(&scene)
        .iter()
        .filter_map(|item| match item {
            Prim::Group { children, .. } => Some(children.as_slice()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(child_groups.len(), 2);
    assert_eq!(
        count_circles(child_groups[1]),
        2,
        "legend merging keeps both data point markers"
    );

    let nested = parsed(
        r#"{
          "hconcat":[
            {"mark":"line","data":{"values":[{"x":"A","y":1,"group":"North"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"color":{"field":"group"}}},
            {"layer":[{"mark":"bar","encoding":{"y":{"field":"bar"}}},{"mark":"line","encoding":{"y":{"field":"line"}}}],"data":{"values":[{"x":"A","bar":2,"line":3,"group":"North"}]},"encoding":{"x":{"field":"x"},"color":{"field":"group"}}}
          ]
        }"#,
    );
    let nested_scene = fulgur_chart::layout::build_scene_checked(
        &nested,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("nested concat scene builds");
    assert_eq!(
        count_text(&nested_scene.items, "North"),
        1,
        "a nested layer's shared legend is merged into its parent concat"
    );
}

#[test]
fn concat_shared_legends_keep_the_first_child_that_has_each_guide() {
    let spec = parsed(
        r#"{
          "hconcat":[
            {"mark":"point","data":{"values":[{"x":1,"y":2}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}},
            {"mark":"point","data":{"values":[{"x":3,"y":4,"group":"north","amount":12}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"},"size":{"field":"amount","type":"quantitative"}}}
          ]
        }"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("concat scene builds");

    assert_eq!(count_text(&scene.items, "north"), 1);
    assert_eq!(count_text(&scene.items, "amount"), 1);
}

#[test]
fn layer_shared_legends_keep_the_first_child_that_has_each_guide() {
    let spec = parsed(
        r#"{
          "data":{"values":[{"x":1,"y":2,"group":"north","amount":12}]},
          "layer":[
            {"mark":"point","encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}},
            {"mark":"point","encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"},"size":{"field":"amount","type":"quantitative"}}}
          ]
        }"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("layer scene builds");

    assert_eq!(count_text(&scene.items, "north"), 1);
    assert_eq!(count_text(&scene.items, "amount"), 1);
}

#[test]
fn layer_keeps_errorbar_marks_from_later_units() {
    let spec = parsed(
        r#"{
          "layer":[
            {"mark":"bar","data":{"values":[{"x":"A","y":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}},
            {"mark":{"type":"errorbar","color":"red"},"data":{"values":[{"x":"A","lo":2,"hi":8}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"}}}
          ]
        }"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("layer scene builds");
    let red = fulgur_chart::color::parse_color("red").unwrap();
    assert!(
        count_lines_with_stroke(&scene.items, red) > 0,
        "the later errorbar rule must remain in the composed scene"
    );
}

#[test]
fn layer_renders_x_range_rule_without_y_encoding() {
    let json = r##"{
      "layer":[
        {"mark":"bar","data":{"values":[{"x":"A","y":2},{"x":"B","y":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}},
        {"mark":{"type":"rule","color":"red"},"data":{"values":[{"start":"A","end":"B"}]},"encoding":{"x":{"field":"start","type":"nominal"},"x2":{"field":"end"}}}
      ]
    }"##;
    let spec = vegalite::parse(json, true).expect("ranged rule layer parses strictly");
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("ranged rule composes with shared categorical x scale");
    let red = fulgur_chart::color::parse_color("red").unwrap();

    assert_eq!(count_lines_with_stroke(&scene.items, red), 1);
}

#[test]
fn layer_keeps_tick_marks_and_merges_their_categorical_domain() {
    let spec = vegalite::parse(
        r##"{
          "layer":[
            {"mark":{"type":"tick","color":"red","size":8,"opacity":1},"data":{"values":[{"x":1,"group":"A"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"group","type":"nominal"}}},
            {"mark":{"type":"tick","color":"blue","size":8,"opacity":1},"data":{"values":[{"x":9,"group":"B"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"group","type":"nominal"}}}
          ]
        }"##,
        true,
    )
    .expect("tick layer should parse");
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("tick layer should share the Cartesian frame");
    let red = fulgur_chart::color::parse_color("red").unwrap();
    let blue = fulgur_chart::color::parse_color("blue").unwrap();

    assert_eq!(count_filled_rects(&scene.items, red), 1);
    assert_eq!(count_filled_rects(&scene.items, blue), 1);
    let mut red_centers = Vec::new();
    let mut blue_centers = Vec::new();
    rect_centers(&scene.items, red, 0.0, 0.0, &mut red_centers);
    rect_centers(&scene.items, blue, 0.0, 0.0, &mut blue_centers);
    assert_ne!(
        red_centers[0].1, blue_centers[0].1,
        "shared y categories should remap to distinct positions"
    );
}

#[test]
fn layer_keeps_boxplot_marks_from_later_units() {
    let boxplot = parsed(
        r#"{"mark":{"type":"boxplot","color":"red"},"data":{"values":[{"x":"A","y":1},{"x":"A","y":3},{"x":"A","y":5},{"x":"A","y":7},{"x":"A","y":9}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}"#,
    );
    let spec = parsed(
        r#"{
          "layer":[
            {"mark":"bar","data":{"values":[{"x":"A","y":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}},
            {"mark":{"type":"boxplot","color":"red"},"data":{"values":[{"x":"A","y":1},{"x":"A","y":3},{"x":"A","y":5},{"x":"A","y":7},{"x":"A","y":9}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}
          ]
        }"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("layer scene builds");
    let boxplot_scene = fulgur_chart::layout::build_scene_checked(
        &boxplot,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("standalone boxplot scene builds");
    let red = fulgur_chart::color::parse_color("red").unwrap();

    assert!(
        count_filled_rects(&boxplot_scene.items, red) > 0,
        "standalone boxplot produces a red box"
    );
    assert_eq!(
        count_filled_rects(&scene.items, red),
        count_filled_rects(&boxplot_scene.items, red),
        "the later boxplot box must remain in the composed scene"
    );
}

#[test]
fn layer_aligns_marks_when_children_have_different_legend_gutters() {
    let spec = parsed(
        r#"{
          "layer":[
            {"mark":"point","data":{"values":[{"x":1,"y":1},{"x":2,"y":2}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}},
            {"mark":"point","data":{"values":[{"x":1,"y":1,"group":"north"},{"x":2,"y":2,"group":"north"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}}
          ]
        }"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("different legend gutters share a common plot frame");

    let mut centers = Vec::new();
    collect_circle_centers(&scene.items, &mut centers);
    centers.sort_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| left.1.total_cmp(&right.1))
    });
    // The two points of each layer; the legend symbol is right of them.
    assert_eq!(centers.len(), 5);
    centers.pop();
    for pair in centers.as_chunks::<2>().0 {
        assert!((pair[0].0 - pair[1].0).abs() < 1e-6);
        assert!((pair[0].1 - pair[1].1).abs() < 1e-6);
    }
}

#[test]
fn shared_boxplot_color_legend_uses_the_union_once_in_concat_and_layer() {
    let north = r#"{"mark":"boxplot","data":{"values":[{"x":"A","y":1,"group":"north"},{"x":"A","y":2,"group":"north"},{"x":"A","y":3,"group":"north"},{"x":"A","y":4,"group":"north"},{"x":"A","y":5,"group":"north"}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}}"#;
    let south = r#"{"mark":"boxplot","data":{"values":[{"x":"A","y":1,"group":"south"},{"x":"A","y":2,"group":"south"},{"x":"A","y":3,"group":"south"},{"x":"A","y":4,"group":"south"},{"x":"A","y":5,"group":"south"}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}}"#;
    let hconcat = parsed(&format!(r#"{{"hconcat":[{north},{south},{north}]}}"#));
    let concat_scene = fulgur_chart::layout::build_scene_checked(
        &hconcat,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("concat scene builds");
    assert_eq!(count_text(&concat_scene.items, "north"), 1);
    assert_eq!(count_text(&concat_scene.items, "south"), 1);
    assert_eq!(
        count_filled_rects(
            &concat_scene.items,
            fulgur_chart::palette::VEGALITE_PALETTE[0]
        ),
        2,
        "two north box bodies; the legend symbols are circles"
    );
    assert_eq!(
        count_filled_rects(
            &concat_scene.items,
            fulgur_chart::palette::VEGALITE_PALETTE[1]
        ),
        1,
        "one south box body"
    );

    let layer = parsed(&format!(r#"{{"layer":[{north},{south}]}}"#));
    let layer_scene = fulgur_chart::layout::build_scene_checked(
        &layer,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("layer scene builds");
    assert_eq!(count_text(&layer_scene.items, "north"), 1);
    assert_eq!(count_text(&layer_scene.items, "south"), 1);
    assert_eq!(
        count_filled_rects(
            &layer_scene.items,
            fulgur_chart::palette::VEGALITE_PALETTE[0]
        ),
        1,
        "north box body"
    );
    assert_eq!(
        count_filled_rects(
            &layer_scene.items,
            fulgur_chart::palette::VEGALITE_PALETTE[1]
        ),
        1,
        "south box body"
    );
    let layer_groups = layer_items(&layer_scene)
        .iter()
        .filter_map(|item| match item {
            // The parts of the axes, half a pixel beside the marks.
            Prim::Group {
                translate_x: 0.5, ..
            } => None,
            Prim::Group { children, .. } => Some(children.as_slice()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(layer_groups.len(), 2);
    assert_eq!(
        count_filled_rects(layer_groups[0], fulgur_chart::palette::VEGALITE_PALETTE[0]),
        1,
        "the first box body"
    );
    assert_eq!(
        count_filled_rects(layer_groups[1], fulgur_chart::palette::VEGALITE_PALETTE[1]),
        1,
        "the later box body"
    );
}

#[test]
fn layer_later_errorbar_mark_group_excludes_axis_lines() {
    let spec = parsed(
        r#"{"layer":[
          {"mark":"bar","data":{"values":[{"x":"A","y":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}},
          {"mark":{"type":"errorbar","color":"red"},"data":{"values":[{"x":"A","lo":2,"hi":8}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"}}}
        ]}"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("layer scene builds");
    let layer_groups = layer_items(&scene)
        .iter()
        .filter_map(|item| match item {
            // The parts of the axes, half a pixel beside the marks.
            Prim::Group {
                translate_x: 0.5, ..
            } => None,
            Prim::Group { children, .. } => Some(children.as_slice()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(layer_groups.len(), 2);
    let mut strokes = Vec::new();
    collect_line_strokes(layer_groups[1], &mut strokes);
    let red = fulgur_chart::color::parse_color("red").unwrap();
    assert!(!strokes.is_empty(), "errorbar data rules are retained");
    assert!(
        strokes.iter().all(|stroke| *stroke == red),
        "axis/grid strokes stay out of the marks: {strokes:?}"
    );
}

#[test]
fn concat_resolves_color_and_size_legends_independently() {
    let spec = parsed(
        r#"{
          "hconcat":[
            {"mark":"point","data":{"values":[{"x":1,"y":2,"group":"north","size":2}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"},"size":{"field":"size","type":"quantitative"}}},
            {"mark":"point","data":{"values":[{"x":3,"y":4,"group":"south","size":20}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"},"size":{"field":"size","type":"quantitative"}}}
          ],
          "resolve":{"legend":{"color":"independent","size":"shared"}}
        }"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("independent color and shared size guides build");

    // Both legends show the whole domain of the shared scale.
    assert_eq!(count_text(&scene.items, "north"), 2);
    assert_eq!(count_text(&scene.items, "south"), 2);
    assert_eq!(count_text(&scene.items, "size"), 1);
    let legends = legends(&spec);
    let size = legends.iter().find(|(title, _)| title == "size").unwrap();
    assert_eq!(size.1, ["0", "5", "10", "15", "20"], "the shared domain");
}

#[test]
fn layer_keeps_independent_color_legends_from_each_unit() {
    let spec = parsed(
        r#"{
          "layer":[
            {"mark":"point","data":{"values":[{"x":1,"y":2,"group":"north"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}},
            {"mark":"point","data":{"values":[{"x":3,"y":4,"group":"south"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}}
          ],
          "resolve":{"legend":{"color":"independent"}}
        }"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("independent layer legends build");

    // Both legends show the whole domain of the shared scale.
    assert_eq!(count_text(&scene.items, "north"), 2);
    assert_eq!(count_text(&scene.items, "south"), 2);
}

#[test]
fn layer_resolves_legends_from_nested_layer_children() {
    let spec = parsed(
        r#"{
          "layer":[
            {"layer":[{"mark":"point","data":{"values":[{"x":1,"y":2,"group":"north"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}}]},
            {"layer":[{"mark":"point","data":{"values":[{"x":3,"y":4,"group":"south"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}}]}
          ]
        }"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("nested layer children build");

    assert_eq!(count_text(&scene.items, "north"), 1);
    assert_eq!(count_text(&scene.items, "south"), 1);
    assert_eq!(count_text(&scene.items, "group"), 1);
}

#[test]
fn layer_keeps_independent_size_legends_from_each_unit() {
    let spec = parsed(
        r#"{
          "data":{"values":[{"x":1,"y":2,"first":2,"second":8},{"x":3,"y":4,"first":4,"second":10}]},
          "layer":[
            {"mark":"point","encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"size":{"field":"first","type":"quantitative","title":"first size"}}},
            {"mark":"point","encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"size":{"field":"second","type":"quantitative","title":"second size"}}}
          ],
          "resolve":{"scale":{"size":"independent"},"legend":{"size":"independent"}}
        }"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("independent layer size guides build");

    assert_eq!(count_text(&scene.items, "first size"), 1);
    assert_eq!(count_text(&scene.items, "second size"), 1);
}

#[test]
fn concat_resolves_shared_color_and_independent_size_legends() {
    let spec = parsed(
        r#"{
          "hconcat":[
            {"mark":"point","data":{"values":[{"x":1,"y":2,"group":"shared","size":2},{"x":2,"y":3,"group":"shared","size":4}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"},"size":{"field":"size","type":"quantitative"}}},
            {"mark":"point","data":{"values":[{"x":3,"y":4,"group":"shared","size":6},{"x":4,"y":5,"group":"shared","size":8}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"},"size":{"field":"size","type":"quantitative"}}}
          ],
          "resolve":{"scale":{"size":"independent"},"legend":{"color":"shared","size":"independent"}}
        }"#,
    );
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("shared color and independent size guides build");

    assert_eq!(count_text(&scene.items, "shared"), 1);
    let legends = legends(&spec);
    let sizes: Vec<_> = legends
        .iter()
        .filter(|(title, _)| title == "size")
        .map(|(_, labels)| labels.last().unwrap().as_str())
        .collect();
    assert_eq!(sizes, ["4", "8"], "each view keeps its own size domain");
}

#[test]
fn nested_concat_contains_layer_and_vconcat_groups() {
    let spec = parsed(
        r#"{
          "vconcat":[
            {"layer":[{"mark":"bar","encoding":{"x":{"field":"x"},"y":{"field":"y"}}},{"mark":"line","encoding":{"x":{"field":"x"},"y":{"field":"y"}}}],"data":{"values":[{"x":"A","y":2}]}},
            {"hconcat":[{"mark":"point","data":{"values":[{"x":1,"y":2}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}]}
          ]
        }"#,
    );
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition root expected")
    };
    let VegaCompositionNode::Concat(vconcat) = root.as_ref() else {
        panic!("vconcat expected")
    };
    assert!(vconcat.layout.is_column());
    assert!(matches!(vconcat.children[0], VegaCompositionNode::Layer(_)));
    assert!(matches!(
        &vconcat.children[1],
        VegaCompositionNode::Concat(row) if row.layout.is_row()
    ));
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("nested scene builds");
    let mut groups = Vec::new();
    collect_groups(&scene.items, &mut groups);
    assert!(
        groups.len() >= 4,
        "nested nodes retain translated groups: {groups:?}"
    );
}

#[test]
fn composition_titles_and_background_render_once() {
    let spec_json = r##"{
          "title":"Composition title","background":"#fafafa","spacing":8,
          "hconcat":[
            {"title":"First view","mark":"bar","data":{"values":[{"x":"A","y":1}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}},
            {"title":"Second view","mark":"bar","data":{"values":[{"x":"B","y":2}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}}
          ]
        }"##;
    let spec = parsed(spec_json);
    let scene = fulgur_chart::layout::build_scene_checked(
        &spec,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("titled scene builds");
    assert_eq!(count_text(&scene.items, "Composition title"), 1);
    assert_eq!(count_text(&scene.items, "First view"), 1);
    assert_eq!(count_text(&scene.items, "Second view"), 1);
    let background = fulgur_chart::color::parse_color("#fafafa").unwrap();
    assert_eq!(count_filled_rects(&scene.items, background), 1);
    assert_eq!(scene.height, spec.height);
    // The title band sits above the views and does not shrink them.
    let untitled = parsed(&spec_json.replace(r#""title":"Composition title","#, ""));
    assert_eq!(
        scene.height,
        untitled.height + 17.0,
        "a 13 px line and its 4 px offset go above the views"
    );
    let mut category_labels = Vec::new();
    collect_text_positions(&scene.items, "A", &mut category_labels);
    assert_eq!(category_labels.len(), 1);
    assert!(
        category_labels[0].1 < scene.height && category_labels[0].1 > scene.height - 30.0,
        "root title must not clip the child's bottom axis labels: {category_labels:?}"
    );

    let layer = parsed(
        r#"{
          "title":"Layer title",
          "layer":[
            {"mark":"bar","data":{"values":[{"x":"A","y":1}]}},
            {"mark":"line","data":{"values":[{"x":"A","y":2}]}}
          ],
          "encoding":{"x":{"field":"x"},"y":{"field":"y"}}
        }"#,
    );
    let layer_scene = fulgur_chart::layout::build_scene_checked(
        &layer,
        &fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap(),
    )
    .expect("titled layer builds");
    assert_eq!(layer_scene.height, layer.height);
    let mut layer_labels = Vec::new();
    collect_text_positions(&layer_scene.items, "A", &mut layer_labels);
    assert_eq!(layer_labels.len(), 1);
    assert!(layer_labels[0].1 < layer_scene.height);
}

#[test]
fn strict_composition_rule_accepts_background_and_config() {
    let json = r##"{
      "layer":[
        {
          "mark":{"type":"rule","color":"red"},
          "data":{"values":[{"x":1}]},
          "encoding":{"x":{"field":"x","type":"quantitative"}},
          "background":"#fafafa",
          "config":{"view":{"stroke":null}}
        }
      ]
    }"##;

    vegalite::parse(json, true)
        .expect("strict composition should validate rule keys with the rule parser");
}

#[test]
fn composition_with_image_keeps_svg_reference_and_rejects_raster() {
    let spec = parsed(
        r#"{
          "hconcat":[
            {"mark":{"type":"image","width":12,"height":8},"data":{"values":[{"x":1,"y":2,"src":"https://example.test/a.png"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"url":{"field":"src"}}},
            {"mark":"bar","data":{"values":[{"x":"A","y":1}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}}
          ]
        }"#,
    );
    let svg = fulgur_chart::render::render_chart(&spec);
    assert!(
        svg.contains("<image"),
        "SVG retains nested external image: {svg}"
    );
    let png_error =
        fulgur_chart::raster_direct::render_chart_to_png(&spec, 1.0, DEFAULT_FONT).unwrap_err();
    assert!(
        png_error.contains("image marks") && png_error.contains("SVG"),
        "{png_error}"
    );
    let webp_error =
        fulgur_chart::raster_direct::render_chart_to_webp(&spec, 1.0, DEFAULT_FONT).unwrap_err();
    assert!(
        webp_error.contains("image marks") && webp_error.contains("SVG"),
        "{webp_error}"
    );
}

#[test]
fn vegalite_layer_example_snapshot() {
    let spec = parsed_example(include_str!("../../../examples/specs/vegalite-layer.json"));
    insta::assert_snapshot!(fulgur_chart::render::render_chart(&spec));
}

#[test]
fn vegalite_nested_concat_example_snapshot() {
    let spec = parsed_example(include_str!(
        "../../../examples/specs/vegalite-nested-concat.json"
    ));
    insta::assert_snapshot!(fulgur_chart::render::render_chart(&spec));
}

#[test]
fn bar_band_padding_does_not_cross_independent_x_scales() {
    let spec = parsed(
        r#"{
          "resolve":{"scale":{"x":"shared"}},
          "hconcat":[
            {"mark":"bar","data":{"values":[{"x":"A","g":"p","y":2},{"x":"B","g":"q","y":3}]},"encoding":{"xOffset":{"field":"g"},"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}},
            {"resolve":{"scale":{"x":"independent"}},"layer":[
              {"mark":"line","data":{"values":[{"x":"A","y":1},{"x":"B","y":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}
            ]},
            {"mark":"line","data":{"values":[{"x":"A","y":1},{"x":"B","y":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}
          ]
        }"#,
    );
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition root expected");
    };
    let VegaCompositionNode::Concat(concat) = root.as_ref() else {
        panic!("hconcat expected");
    };
    let VegaCompositionNode::Layer(independent) = &concat.children[1] else {
        panic!("independent layer expected");
    };
    let VegaCompositionNode::Unit(inner_line) = &independent.children[0] else {
        panic!("line leaf expected");
    };
    assert_eq!(
        inner_line.spec.x_axis.band_padding,
        fulgur_chart::ir::BandPadding::POINT,
        "independent x subtree keeps its own point placement"
    );
    let VegaCompositionNode::Unit(shared_line) = &concat.children[2] else {
        panic!("line leaf expected");
    };
    assert_eq!(
        shared_line.spec.x_axis.band_padding,
        fulgur_chart::ir::BandPadding {
            inner: 0.2,
            outer: 0.2
        },
        "shared x sibling follows the bar band"
    );
}

#[test]
fn titled_nested_layers_render() {
    let spec = fulgur_chart::frontend::vegalite::parse(
        r#"{"width":300,"height":200,"data":{"values":[{"a":"A","b":1},{"a":"B","b":3}]},
          "layer":[
            {"title":"Inner","layer":[{"mark":"bar","encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}}}]},
            {"mark":"line","encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}}}
          ]}"#,
        false,
    )
    .unwrap();
    let font = include_bytes!("../assets/fonts/NotoSansJP-Regular.otf");
    fulgur_chart::render::render_chart_with_font(&spec, font).expect("nested titled layer renders");
}
