//! The scale of Vega-Lite's `shape`: custom symbols, conditions, layers and the legends that
//! the shapes share with the colors. Expected values are those of Vega-Lite 6.5 and Vega 6.4.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{
    ChartKind, ChartSpec, Color, DatasetPointStyle, VegaCompositionNode, VegaLegend,
    VegaLegendShape,
};
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

const DATA: &str = r#""data":{"values":[
    {"x":1,"y":2,"s":"a","t":"u","p":"square"},
    {"x":2,"y":3,"s":"b","t":"v","p":"M0 -1L1 1H-1Z"},
    {"x":3,"y":1,"s":"c","t":"u","p":"cross"}]}"#;

const CIRCLE: DatasetPointStyle = DatasetPointStyle::Circle;
const SQUARE: DatasetPointStyle = DatasetPointStyle::Rect;
const TRIANGLE: DatasetPointStyle = DatasetPointStyle::VegaTriangleUp;
const CROSS: DatasetPointStyle = DatasetPointStyle::VegaCross;
const DIAMOND: DatasetPointStyle = DatasetPointStyle::RectRot;

/// A view of points with the channels `extra`.
fn view(mark: &str, extra: &str) -> String {
    format!(
        r#""mark":{mark},"encoding":{{"x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}}{extra}}}"#
    )
}

fn single(extra: &str) -> String {
    format!("{{{DATA},{}}}", view(r#""point""#, extra))
}

fn layers(views: &[&str]) -> String {
    let views: Vec<String> = views
        .iter()
        .map(|extra| format!("{{{}}}", view(r#""point""#, extra)))
        .collect();
    format!(r#"{{{DATA},"layer":[{}]}}"#, views.join(","))
}

fn parse(json: &str) -> ChartSpec {
    serde_json::from_str::<VegaLiteSpec>(json).unwrap_or_else(|error| panic!("{json}: {error}"));
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn leaves(spec: &ChartSpec) -> Vec<&ChartSpec> {
    fn walk<'a>(node: &'a VegaCompositionNode, found: &mut Vec<&'a ChartSpec>) {
        let children = match node {
            VegaCompositionNode::Unit(leaf) => return found.push(&leaf.spec),
            VegaCompositionNode::Layer(layer) => &layer.children,
            VegaCompositionNode::Concat(concat) => &concat.children,
        };
        children.iter().for_each(|child| walk(child, found));
    }
    let mut found = Vec::new();
    match &spec.kind {
        ChartKind::VegaComposition(root) => walk(root, &mut found),
        _ => found.push(spec),
    }
    found
}

/// The symbols of the points of a view, in the order of their x.
fn symbols(spec: &ChartSpec) -> Vec<DatasetPointStyle> {
    let mut symbols: Vec<_> = spec
        .series
        .iter()
        .flat_map(|series| {
            series.points.iter().enumerate().map(|(index, point)| {
                let style = series.marker_style_at(index);
                (point.x, style.unwrap_or(CIRCLE))
            })
        })
        .collect();
    symbols.sort_by(|a, b| a.0.total_cmp(&b.0));
    symbols.into_iter().map(|(_, symbol)| symbol).collect()
}

fn legends(spec: &ChartSpec) -> &[VegaLegend] {
    match &spec.kind {
        ChartKind::VegaComposition(root) => &root.legends().legends,
        _ => &spec.legend_options.vega_legends,
    }
}

type Entry<'a> = (&'a str, DatasetPointStyle, Option<&'static str>);

/// The entries of a legend with the name of the color they are painted in.
fn entries(legend: &VegaLegend) -> Vec<Entry<'_>> {
    let name = |color: Color| match (color.r, color.g, color.b) {
        (0x4c, 0x78, 0xa8) => "blue",
        (0xf5, 0x85, 0x18) => "orange",
        (0xe4, 0x57, 0x56) => "red",
        (0x88, 0x88, 0x88) => "gray",
        _ => "other",
    };
    legend
        .entries
        .iter()
        .map(|entry| {
            let VegaLegendShape::Point(shape) = &entry.symbol.shape else {
                panic!("a point symbol expected");
            };
            let paint = entry.symbol.stroke.or(entry.symbol.fill);
            (entry.label.as_str(), shape.clone(), paint.map(name))
        })
        .collect()
}

fn title(legend: &VegaLegend) -> &str {
    legend.title.as_deref().unwrap_or("-")
}

const SHAPE: &str = r#","shape":{"field":"s"}"#;
const COLOR: &str = r#","color":{"field":"s"}"#;

#[test]
fn a_scale_gives_values_their_symbols() {
    let of = |scale: &str| {
        let json = single(&format!(r#","shape":{{"field":"s","scale":{scale}}}"#));
        symbols(&parse(&json))
    };
    assert_eq!(
        of(r#"{"range":["cross","diamond"]}"#),
        [CROSS, DIAMOND, CROSS]
    );
    assert_eq!(
        of(r#"{"domain":["c","b","a"]}"#),
        [TRIANGLE, SQUARE, CIRCLE]
    );
    assert_eq!(
        of(r#"{"domain":["c","b"],"range":["cross","square"]}"#),
        [CIRCLE, SQUARE, CROSS],
        "a value outside the domain is a circle"
    );
}

#[test]
fn values_without_a_scale_name_the_symbols() {
    let spec = parse(&single(
        r#","shape":{"field":"p","type":"nominal","scale":null}"#,
    ));
    let drawn = symbols(&spec);
    assert_eq!((&drawn[0], &drawn[2]), (&SQUARE, &CROSS));
    assert!(matches!(drawn[1], DatasetPointStyle::VegaPath(_)));
    assert!(legends(&spec).is_empty());
}

#[test]
fn a_path_is_scaled_to_the_size() {
    // Half the root of the size is one unit of the path.
    let spec = parse(&single(
        r#","size":{"value":400},"shape":{"value":"M-1,-1H1V1H-1Z"}"#,
    ));
    let svg = render_chart(&spec);
    // The outline of the view comes first.
    let path = svg.split("<path d=\"M ").nth(2).unwrap();
    let numbers: Vec<f64> = path.split(' ').filter_map(|n| n.parse().ok()).collect();
    assert!((numbers[2] - numbers[0] - 20.0).abs() < 0.02, "{path:.80}");
    // The names that Vega draws with other shapes.
    for name in ["arrow", "wedge", "triangle", "stroke"] {
        parse(&single(&format!(r#","shape":{{"value":"{name}"}}"#)));
    }
}

#[test]
fn conditions_choose_symbols_point_by_point() {
    let test = r#""condition":{"test":"datum.x > 1","value":"cross"}"#;
    let of = |extra: &str| symbols(&parse(&single(extra)));
    assert_eq!(
        of(&format!(r#","shape":{{{test},"value":"square"}}"#)),
        [SQUARE, CROSS, CROSS]
    );
    assert_eq!(
        of(&format!(r#","shape":{{{test}}}"#)),
        [CIRCLE, CROSS, CROSS]
    );
    let by_field = parse(&single(&format!(r#","shape":{{"field":"s",{test}}}"#)));
    assert_eq!(symbols(&by_field), [CIRCLE, CROSS, CROSS]);
    assert_eq!(
        entries(&legends(&by_field)[0]).len(),
        3,
        "the legend keeps the scale"
    );
}

#[test]
fn colors_and_shapes_of_one_field_share_a_legend() {
    let spec = parse(&single(&format!("{SHAPE}{COLOR}")));
    let [legend] = legends(&spec) else {
        panic!("one legend expected")
    };
    assert_eq!(
        entries(legend),
        [
            ("a", CIRCLE, Some("blue")),
            ("b", SQUARE, Some("orange")),
            ("c", TRIANGLE, Some("red")),
        ]
    );
    // The legend lists the shape scale.
    let sorted = format!(r#"{SHAPE},"color":{{"field":"s","sort":"descending"}}"#);
    let spec = parse(&single(&sorted));
    assert_eq!(
        entries(&legends(&spec)[0])[0],
        ("a", CIRCLE, Some("red")),
        "the order of the colors does not count"
    );
    // A value that has no color stays blank.
    let listed = format!(r#"{SHAPE},"color":{{"field":"s","scale":{{"domain":["b","c"]}}}}"#);
    let spec = parse(&single(&listed));
    assert_eq!(entries(&legends(&spec)[0])[0], ("a", CIRCLE, None));
}

#[test]
fn two_listed_domains_are_both_shown() {
    let spec = parse(&single(
        r#","shape":{"field":"s","scale":{"domain":["c","b"]}},"color":{"field":"s","scale":{"domain":["a","b"]}}"#,
    ));
    assert_eq!(
        entries(&legends(&spec)[0]),
        [
            ("a", CIRCLE, Some("blue")),
            ("b", SQUARE, Some("orange")),
            ("c", CIRCLE, None),
        ]
    );
}

#[test]
fn legends_of_other_fields_and_sides_stay_apart() {
    let titles = |extra: &str| -> Vec<String> {
        let spec = parse(&single(extra));
        legends(&spec).iter().map(|l| title(l).to_owned()).collect()
    };
    assert_eq!(
        titles(&format!(r#"{SHAPE},"color":{{"field":"t"}}"#)),
        ["t", "s"]
    );
    let sides = r#","shape":{"field":"s","legend":{"orient":"left"}},
        "color":{"field":"s","legend":{"orient":"right"}}"#;
    assert_eq!(titles(sides).len(), 2);
    let both = r#","shape":{"field":"s","legend":{"title":"B"}},"color":{"field":"s","title":"A"}"#;
    assert_eq!(titles(both), ["A, B"]);
}

#[test]
fn hiding_one_of_two_legends_follows_vega_lite() {
    let count = |extra: &str| legends(&parse(&single(extra))).len();
    let shape_null = r#","shape":{"field":"s","legend":null}"#;
    let color_null = r#","color":{"field":"s","legend":null}"#;
    assert_eq!(count(&format!("{shape_null}{COLOR}")), 0);
    assert_eq!(count(&format!("{SHAPE}{color_null}")), 0);
    let color_set = r#","color":{"field":"s","legend":{}}"#;
    assert_eq!(count(&format!("{shape_null}{color_set}")), 1);
}

#[test]
fn layers_share_the_shape_scale() {
    let spec = parse(&layers(&[
        r#","shape":{"field":"t"}"#,
        SHAPE,
        r#","color":{"field":"s"}"#,
    ]));
    let views = leaves(&spec);
    // The scale holds a, b, c, u and v.
    assert_eq!(symbols(views[0]), [CROSS, DIAMOND, CROSS]);
    assert_eq!(symbols(views[1]), [CIRCLE, SQUARE, TRIANGLE]);
    let found: Vec<_> = legends(&spec).iter().map(title).collect();
    assert_eq!(found, ["t, s", "s"], "two fields join no colors");
}

#[test]
fn a_layer_of_shapes_joins_a_layer_of_colors() {
    let filled = view(r#"{"type":"point","filled":true}"#, COLOR);
    let json = format!(
        r#"{{{DATA},"layer":[{{{}}},{{{filled}}}]}}"#,
        view(r#""point""#, SHAPE)
    );
    let spec = parse(&json);
    let [legend] = legends(&spec) else {
        panic!("one legend expected")
    };
    let symbol = &legend.entries[1].symbol;
    assert_eq!(symbol.shape, VegaLegendShape::Point(SQUARE));
    let (fill, stroke) = (symbol.fill.unwrap(), symbol.stroke.unwrap());
    assert_eq!((fill.r, stroke.r), (0xf5, 0x4c), "the outline stays");
}

#[test]
fn a_view_without_the_scale_adds_its_title() {
    let spec = parse(&layers(&[
        SHAPE,
        r#","shape":{"field":"p","type":"nominal","scale":null}"#,
    ]));
    let [legend] = legends(&spec) else {
        panic!("one legend expected")
    };
    assert_eq!(title(legend), "s, p");
    assert_eq!(legend.entries.len(), 3);
}

#[test]
fn chosen_values_may_come_from_either_scale() {
    let values = r#""legend":{"values":["a","b","zz"]}"#;
    let spec = parse(&single(&format!(
        r#","shape":{{"field":"s","scale":{{"domain":["a","c"]}},{values}}},"color":{{"field":"s"}}"#
    )));
    assert_eq!(
        entries(&legends(&spec)[0]),
        [
            ("a", CIRCLE, Some("blue")),
            ("b", CIRCLE, Some("orange")),
            ("zz", CIRCLE, None),
        ]
    );
}

#[test]
fn facets_and_concatenated_views_share_one_shape_legend() {
    let unit = view(r#""point""#, SHAPE);
    let facet = format!(r#"{{{DATA},"facet":{{"field":"t"}},"spec":{{{unit}}}}}"#);
    let concat = format!(r#"{{{DATA},"hconcat":[{{{unit}}},{{{unit}}}]}}"#);
    for json in [facet, concat] {
        let spec = parse(&json);
        assert_eq!(legends(&spec).len(), 1, "{json}");
        assert_eq!(leaves(&spec).len(), 2);
    }
    // c keeps its symbol in the view that holds a and c alone.
    let facet = format!(r#"{{{DATA},"facet":{{"field":"t"}},"spec":{{{unit}}}}}"#);
    assert_eq!(symbols(leaves(&parse(&facet))[0]), [CIRCLE, TRIANGLE]);
}

#[test]
fn views_with_different_scales_are_an_error() {
    let json = layers(&[
        r#","shape":{"field":"s","scale":{"range":["cross"]}}"#,
        r#","shape":{"field":"s","scale":{"range":["square"]}}"#,
    ]);
    let error = vegalite::parse(&json, false).unwrap_err();
    assert!(
        error.contains("encoding.shape.scale.range differs between views"),
        "{error}"
    );
}

#[test]
fn both_readers_reject_the_same_names() {
    for name in ["star", "", "L1 1", "Circle"] {
        let json = single(&format!(r#","shape":{{"value":"{name}"}}"#));
        assert!(vegalite::parse(&json, true).is_err(), "{name}");
        assert!(
            serde_json::from_str::<VegaLiteSpec>(&json).is_err(),
            "{name}"
        );
    }
}

#[test]
fn long_paths_on_many_points_are_refused() {
    let path = format!("M0 0{}", "l1 0-1 0".repeat(1_500));
    let rows: Vec<String> = (0..1_000)
        .map(|x| format!(r#"{{"x":{x},"y":{x}}}"#))
        .collect();
    let json = |rows: &[String]| {
        format!(
            r#"{{"data":{{"values":[{}]}},{}}}"#,
            rows.join(","),
            view(r#""point""#, &format!(r#","shape":{{"value":"{path}"}}"#))
        )
    };
    parse(&json(&rows[..10]));
    let refused = vegalite::parse(&json(&rows), false).and_then(|spec| {
        fulgur_chart::guard::validate_spec(&spec, &fulgur_chart::guard::InputLimits::default())
    });
    assert!(refused.unwrap_err().contains("symbol"));
}

#[test]
fn many_views_of_long_paths_are_refused() {
    let path = format!("M0 0{}", "h1".repeat(8_000));
    let rows: Vec<String> = (0..60)
        .map(|x| format!(r#"{{"x":{x},"y":{x},"p":"{path}"}}"#))
        .collect();
    let unit = view(r#""point""#, r#","shape":{"field":"p","scale":null}"#);
    let json = format!(
        r#"{{"data":{{"values":[{}]}},"layer":[{}]}}"#,
        rows.join(","),
        vec![format!("{{{unit}}}"); 100].join(",")
    );
    let error = vegalite::parse(&json, false).unwrap_err();
    assert!(error.contains("lines and curves"), "{error}");
}

#[test]
fn symbols_of_conditions_are_read_once() {
    let steps = "h1".repeat(6_000);
    let conditions: Vec<String> = (0..45)
        .map(|x| {
            format!(
                r#"{{"test":"datum.x > {}","value":"M0 {x}{steps}"}}"#,
                x + 9
            )
        })
        .collect();
    let json = |count: usize| {
        format!(
            r#"{{{DATA},"encoding":{{"x":{{"field":"x","type":"quantitative"}},
                "shape":{{"condition":[{}],"value":"circle"}}}},"layer":[{}]}}"#,
            conditions[..count].join(","),
            vec![r#"{"mark":"point"}"#; 200].join(",")
        )
    };
    let started = std::time::Instant::now();
    assert!(vegalite::parse(&json(20), false).is_ok());
    assert!(started.elapsed().as_secs() < 10);
    // Symbols that no point has take memory as well.
    let error = vegalite::parse(&json(45), false).unwrap_err();
    assert!(error.contains("lines and curves"), "{error}");
}

#[test]
fn shapes_group_aggregates() {
    let of = |y: &str, extra: &str| {
        let json = format!(
            r#"{{{DATA},"mark":"point","encoding":{{"x":{{"field":"t","type":"nominal"}},"y":{y}{extra}}}}}"#
        );
        let spec = parse(&json);
        let mut drawn: Vec<_> = spec
            .series
            .iter()
            .flat_map(|series| {
                (0..series.points.len()).map(|i| {
                    let style = series.marker_style_at(i).unwrap_or(CIRCLE);
                    (series.points[i].y, style)
                })
            })
            .collect();
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
        drawn
    };
    let mean = r#"{"aggregate":"mean","field":"y"}"#;
    // a and c stand in one category, and stay apart.
    let expected = [(1.0, TRIANGLE), (2.0, CIRCLE), (3.0, SQUARE)];
    assert_eq!(of(mean, SHAPE), expected);
    assert_eq!(of(mean, &format!("{SHAPE}{COLOR}")), expected);
    let other = format!(r#"{SHAPE},"color":{{"field":"t"}}"#);
    assert_eq!(of(mean, &other), expected);
    let count = of(r#"{"aggregate":"count"}"#, SHAPE);
    assert_eq!(count.len(), 3);
    assert!(count.iter().all(|(y, _)| *y == 1.0));
    let unscaled = r#","shape":{"field":"p","scale":null}"#;
    assert_eq!(of(mean, unscaled).len(), 3);

    // A missing value is a category of its own, the first one.
    let json = format!(
        r#"{{{DATA},"mark":"point","encoding":{{"x":{{"field":"t","type":"nominal"}},"y":{mean}{SHAPE}}}}}"#
    );
    let spec = parse(&json.replace(r#""s":"c","#, ""));
    let labels: Vec<_> = entries(&legends(&spec)[0]).iter().map(|e| e.0).collect();
    assert_eq!(labels, ["undefined", "a", "b"]);
}

#[test]
fn a_field_that_no_record_has_is_an_error() {
    for scale in ["", r#","scale":null"#] {
        let shape = format!(r#","shape":{{"field":"nope"{scale}}}"#);
        for json in [single(&shape), layers(&["", &shape])] {
            let error = vegalite::parse(&json, false).unwrap_err();
            assert!(error.contains("nope"), "{error}");
        }
    }
}

#[test]
fn a_conditional_field_takes_a_scale() {
    let spec = parse(&single(
        r#","shape":{"condition":{"test":"datum.x > 1","field":"s","type":"nominal",
            "scale":{"range":["cross","diamond"]}},"value":"square"}"#,
    ));
    assert_eq!(symbols(&spec), [SQUARE, DIAMOND, CROSS]);
}

#[test]
fn values_that_share_a_label_are_refused_with_a_domain_too() {
    let json = single(r#","shape":{"field":"s","scale":{"domain":[2]}}"#)
        .replace(r#""s":"a""#, r#""s":2"#)
        .replace(r#""s":"b""#, r#""s":"2""#);
    let error = vegalite::parse(&json, false).unwrap_err();
    assert!(
        error.contains("different types with the same label"),
        "{error}"
    );
}

#[test]
fn legends_do_not_take_the_shape_of_the_configuration() {
    let size = r#","size":{"field":"y","type":"quantitative"}"#;
    let with = |config: &str, extra: &str| {
        let json = single(extra).replacen('{', &format!(r#"{{"config":{config},"#), 1);
        let spec = parse(&json);
        let entry = entries(&legends(&spec)[0])[0].1.clone();
        (symbols(&spec)[0].clone(), entry)
    };
    let config = r#"{"point":{"shape":"cross"}}"#;
    assert_eq!(with(config, size), (CROSS, CIRCLE));
    let constant = format!(r#"{size},"shape":{{"value":"square"}}"#);
    assert_eq!(with(config, &constant), (SQUARE, SQUARE));
}

#[test]
fn legends_and_points_share_the_limit_of_commands() {
    let path = format!("M0 0{}", "h1".repeat(7_000));
    let rows: Vec<String> = (0..20)
        .map(|x| format!(r#"{{"x":{x},"y":{x},"s":"k{x}"}}"#))
        .collect();
    let json = |legend: &str| {
        let shape = format!(r#","shape":{{"field":"s"{legend},"scale":{{"range":["{path}"]}}}}"#);
        format!(
            r#"{{"data":{{"values":[{}]}},{}}}"#,
            rows.join(","),
            view(r#""point""#, &shape)
        )
    };
    let check = |json: &str| {
        let limits = fulgur_chart::guard::InputLimits::default();
        vegalite::parse(json, false)
            .and_then(|spec| fulgur_chart::guard::validate_spec(&spec, &limits))
    };
    assert!(check(&json(r#","legend":null"#)).is_ok());
    assert!(check(&json("")).unwrap_err().contains("lines and curves"));
}
