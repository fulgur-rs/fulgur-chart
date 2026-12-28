//! Legends of Vega-Lite `layer` and `concat` views, as Vega-Lite 6 merges and places them.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{
    ChartKind, ChartSpec, Color, DatasetPointStyle, LegendPos, VegaCompositionNode, VegaLegend,
    VegaLegendEntry, VegaLegendShape,
};
use fulgur_chart::layout;
use fulgur_chart::palette::VEGALITE_PALETTE;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

const DATA: &str = r#"{"values":[{"x":"A","c":"a","d":"a2","y":3},{"x":"A","c":"b","d":"b2","y":5},{"x":"B","c":"a","d":"a2","y":5},{"x":"B","c":"b","d":"b2","y":7}]}"#;

fn parse(json: &str) -> ChartSpec {
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn view(mark: &str, extra: &str) -> String {
    format!(
        r#"{{"mark":"{mark}","encoding":{{"x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}}{extra}}}}}"#
    )
}

fn color(field: &str, extra: &str) -> String {
    format!(r#","color":{{"field":"{field}","type":"nominal"{extra}}}"#)
}

fn compose(operator: &str, views: &[String], extra: &str) -> ChartSpec {
    parse(&format!(
        r#"{{"data":{DATA},"{operator}":[{}]{extra}}}"#,
        views.join(",")
    ))
}

fn root(spec: &ChartSpec) -> &VegaCompositionNode {
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition root expected")
    };
    root
}

fn legends(spec: &ChartSpec) -> &[VegaLegend] {
    &root(spec).legends().legends
}

fn titles(spec: &ChartSpec) -> Vec<&str> {
    legends(spec)
        .iter()
        .map(|legend| legend.title.as_deref().unwrap_or("-"))
        .collect()
}

fn labels(legend: &VegaLegend) -> Vec<&str> {
    legend
        .entries
        .iter()
        .map(|entry| entry.label.as_str())
        .collect()
}

fn scene(spec: &ChartSpec) -> Scene {
    layout::build_scene(spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

/// Every text of the scene with its position on the canvas.
fn texts(items: &[Prim]) -> Vec<(f64, f64, String)> {
    items
        .iter()
        .flat_map(|item| match item {
            Prim::Text { x, y, content, .. } => vec![(*x, *y, content.clone())],
            Prim::StyledText(text) => vec![(text.x, text.y, text.content.clone())],
            Prim::Group {
                children,
                translate_x,
                translate_y,
                ..
            } => texts(children)
                .into_iter()
                .map(|(x, y, content)| (x + translate_x, y + translate_y, content))
                .collect(),
            _ => Vec::new(),
        })
        .collect()
}

fn position(scene: &Scene, content: &str) -> (f64, f64) {
    let texts = texts(&scene.items);
    let mut found = texts.iter().filter(|(_, _, text)| text == content);
    let (x, y, _) = found
        .next()
        .unwrap_or_else(|| panic!("{content}: {texts:?}"));
    assert!(found.next().is_none(), "{content} is drawn once");
    (*x, *y)
}

#[test]
fn views_without_a_color_field_add_no_legend() {
    let spec = compose("layer", &[view("bar", ""), view("rule", "")], "");
    assert!(legends(&spec).is_empty());
    let constant = r#","color":{"value":"red"}"#;
    let spec = compose("layer", &[view("line", constant), view("point", "")], "");
    assert!(legends(&spec).is_empty());
}

#[test]
fn layers_share_one_legend_with_merged_symbols() {
    let c = color("c", "");
    let spec = compose("layer", &[view("bar", &c), view("line", &c)], "");
    assert_eq!(titles(&spec), ["c"]);
    let legend = &legends(&spec)[0];
    assert_eq!(labels(legend), ["a", "b"]);
    let symbol = &legend.entries[0].symbol;
    assert!(
        symbol.fill.is_some() && symbol.stroke.is_some(),
        "filled by the bars and outlined by the lines: {symbol:?}"
    );

    let spec = compose("layer", &[view("line", &c), view("circle", &c)], "");
    let symbol = &legends(&spec)[0].entries[0].symbol;
    assert_eq!(
        symbol.shape,
        VegaLegendShape::Point(DatasetPointStyle::Circle)
    );
}

#[test]
fn default_titles_join_and_explicit_ones_win() {
    let two = |second: &str| {
        compose(
            "layer",
            &[
                view("bar", &color("c", "")),
                view("line", &color("d", second)),
            ],
            "",
        )
    };
    let spec = two("");
    assert_eq!(titles(&spec), ["c, d"]);
    assert_eq!(labels(&legends(&spec)[0]), ["a", "b", "a2", "b2"]);
    assert_eq!(titles(&two(r#","legend":{"title":"Kind"}"#)), ["Kind"]);
    assert_eq!(titles(&two(r#","legend":{"title":null}"#)), ["-"]);
}

#[test]
fn an_explicit_side_applies_to_the_shared_legend() {
    let spec = compose(
        "layer",
        &[
            view("bar", &color("c", "")),
            view("line", &color("c", r#","legend":{"orient":"top"}"#)),
        ],
        "",
    );
    assert_eq!(legends(&spec).len(), 1);
    assert_eq!(legends(&spec)[0].orient, LegendPos::Top);
}

#[test]
fn independent_legends_of_layers_stack_beside_the_shared_plot() {
    let spec = compose(
        "layer",
        &[view("bar", &color("c", "")), view("line", &color("d", ""))],
        r#","resolve":{"scale":{"color":"independent"}}"#,
    );
    assert_eq!(titles(&spec), ["c", "d"]);
    let scene = scene(&spec);
    let (first, second) = (position(&scene, "c"), position(&scene, "d"));
    assert_eq!(first.0, second.0);
    assert!(position(&scene, "b").1 < second.1);
}

#[test]
fn a_concat_draws_one_legend_right_of_every_view() {
    let c = color("c", "");
    let spec = compose("hconcat", &[view("bar", &c), view("circle", &c)], "");
    assert_eq!(titles(&spec), ["c"]);
    let plain = compose("hconcat", &[view("bar", ""), view("circle", "")], "");
    let (scene, plain) = (scene(&spec), scene(&plain));
    let title = position(&scene, "c");
    assert_eq!(title.0, plain.width.ceil() + 10.0);
    for label in ["a", "b"] {
        assert_eq!(position(&scene, label).0, title.0 + 16.0);
    }
}

#[test]
fn independent_concat_legends_stay_with_their_views() {
    let views = [
        view("bar", &color("c", "")),
        view("circle", &color("d", "")),
    ];
    let resolve =
        r#","resolve":{"legend":{"color":"independent"},"scale":{"color":"independent"}}"#;
    let spec = compose("hconcat", &views, resolve);
    assert!(legends(&spec).is_empty());
    let VegaCompositionNode::HConcat(concat) = root(&spec) else {
        panic!("hconcat expected")
    };
    let owned: Vec<_> = concat
        .children
        .iter()
        .map(|child| child.legends().legends[0].title.as_deref().unwrap())
        .collect();
    assert_eq!(owned, ["c", "d"]);
    let scene = scene(&spec);
    assert!(position(&scene, "c").0 < position(&scene, "d").0);
}

#[test]
fn an_overridden_output_size_keeps_the_legend_on_the_canvas() {
    let c = color("c", "");
    let mut spec = compose("layer", &[view("bar", &c), view("line", &c)], "");
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    layout::override_output_size(&mut spec, Some(400.0), Some(240.0));
    let scene = layout::build_scene(&spec, &m);
    assert_eq!((scene.width, scene.height), (400.0, 240.0));
    let title = position(&scene, "c");
    assert!(title.0 > 300.0 && title.0 < 395.0, "{title:?}");
}

#[test]
fn the_first_explicit_visibility_decides_for_a_shared_legend() {
    let shown = |first: &str, second: &str| {
        let with = |legend: &str| match legend {
            "" => color("c", ""),
            legend => color("c", &format!(r#","legend":{legend}"#)),
        };
        let views = [view("bar", &with(first)), view("bar", &with(second))];
        legends(&compose("layer", &views, "")).len()
    };
    let top = r#"{"orient":"top"}"#;
    for (first, second, expected) in [
        ("null", top, 0),
        (top, "null", 1),
        ("null", "{}", 0),
        ("{}", "null", 1),
        ("null", "", 0),
        ("", "null", 0),
        (r#"{"orient":"none"}"#, "", 0),
        (r#"{"orient":"none"}"#, top, 1),
    ] {
        assert_eq!(shown(first, second), expected, "{first} then {second}");
    }
}

#[test]
fn a_filling_layer_fills_the_symbols_of_hollow_points() {
    let c = color("c", "");
    for marks in [["bar", "point"], ["point", "bar"], ["point", "circle"]] {
        let spec = compose("layer", &marks.map(|mark| view(mark, &c)), "");
        let symbol = &legends(&spec)[0].entries[0].symbol;
        let paint = |color: Option<fulgur_chart::ir::Color>| {
            let color = color.unwrap();
            (color.r, color.g, color.b, color.a)
        };
        assert_eq!(paint(symbol.fill), (76, 120, 168, 0.7), "{marks:?}");
        assert_eq!(paint(symbol.stroke), (76, 120, 168, 0.7), "{marks:?}");
    }
    let spec = compose("layer", &[view("point", &c), view("point", &c)], "");
    let fill = legends(&spec)[0].entries[0].symbol.fill;
    assert!(fill.is_none_or(|fill| fill.a == 0.0), "{fill:?}");
}

#[test]
fn circles_of_a_shared_size_legend_have_the_sizes_of_the_points() {
    let radii = |marks: [&str; 2]| -> Vec<f64> {
        let size = r#","size":{"field":"y","type":"quantitative"}"#;
        let spec = compose("layer", &marks.map(|mark| view(mark, size)), "");
        let entries = &legends(&spec)[0].entries;
        entries.iter().map(|entry| entry.symbol.radius).collect()
    };
    let points = radii(["point", "point"]);
    assert!(points.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(radii(["trail", "point"]), points);
}

#[test]
fn empty_categories_keep_their_entry() {
    let data = r#"{"values":[{"x":"p","y":1,"c":""}]}"#;
    let bar = view("bar", &color("c", ""));
    let layer = parse(&format!(r#"{{"data":{data},"layer":[{bar}]}}"#));
    assert_eq!(labels(&legends(&layer)[0]), [""]);
    let unit = parse(&bar.replacen('{', &format!(r#"{{"data":{data},"#), 1));
    assert_eq!(labels(&unit.legend_options.vega_legends[0]), [""]);
}

#[test]
fn independent_legends_of_a_shared_scale_show_its_whole_domain() {
    let of = |mark: &str, group: &str| {
        let rows: Vec<_> = (1..5)
            .map(|y| format!(r#"{{"x":"p","y":{y},"c":"{group}"}}"#))
            .collect();
        let data = format!(r#"{{"data":{{"values":[{}]}},"#, rows.join(","));
        view(mark, &color("c", "")).replacen('{', &data, 1)
    };
    for mark in ["bar", "boxplot"] {
        let children = |resolve: &str| -> Vec<Vec<(String, Option<Color>)>> {
            let views = [of(mark, "N"), of(mark, "S")];
            let spec = compose("hconcat", &views, &format!(r#","resolve":{resolve}"#));
            let VegaCompositionNode::HConcat(concat) = root(&spec) else {
                panic!("hconcat expected")
            };
            let own = |child: &VegaCompositionNode| {
                let legend = &child.legends().legends[0];
                let entry = |entry: &VegaLegendEntry| {
                    let fill = entry.symbol.fill.map(|fill| Color { a: 1.0, ..fill });
                    (entry.label.clone(), fill)
                };
                legend.entries.iter().map(entry).collect()
            };
            concat.children.iter().map(own).collect()
        };
        let shared = children(r#"{"legend":{"color":"independent"}}"#);
        let [first, second] = [0, 1].map(|index| Some(VEGALITE_PALETTE[index]));
        let whole = [("N".to_owned(), first), ("S".to_owned(), second)];
        assert_eq!(shared, [whole.clone(), whole], "{mark}");
        let apart = children(r#"{"scale":{"color":"independent"}}"#);
        let own = [[("N".to_owned(), first)], [("S".to_owned(), first)]];
        assert_eq!(apart, own, "{mark}");
    }
}
