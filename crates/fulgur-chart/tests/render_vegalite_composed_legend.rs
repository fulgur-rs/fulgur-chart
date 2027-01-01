//! Legends of Vega-Lite `layer` and `concat` views, as Vega-Lite 6 merges and places them.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::guard::{InputLimits, validate_spec};
use fulgur_chart::ir::{
    ChartKind, ChartSpec, Color, DatasetPointStyle, SizeMode, VegaCompositionNode, VegaLegend,
    VegaLegendEntry, VegaLegendOrient, VegaLegendShape,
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
    assert_eq!(labels(&legends(&spec)[0]), ["a", "a2", "b", "b2"]);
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
    assert_eq!(legends(&spec)[0].orient, VegaLegendOrient::Top);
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
    // 18 px right of everything drawn, whose image ends with 5 px of padding.
    assert_eq!(title.0, plain.width + 13.0);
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
    let VegaCompositionNode::Concat(concat) = root(&spec) else {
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
        (r#"{"orient":"none"}"#, "", 1),
        // Two sides, so each view keeps its own.
        (r#"{"orient":"none"}"#, top, 2),
    ] {
        assert_eq!(shown(first, second), expected, "{first} then {second}");
    }

    let shown = |first: &str, second: &str| {
        let with = |legend: &str| {
            let size =
                format!(r#","size":{{"field":"y","type":"quantitative","legend":{legend}}}"#);
            view("point", &size)
        };
        let views = [with(first), with(second)].join(",");
        let json = format!(r#"{{"data":{DATA},"layer":[{views}]}}"#);
        legends(&vegalite::parse(&json, false).unwrap()).len()
    };
    assert_eq!(shown("{}", "null"), 1);
    assert_eq!(shown("null", "{}"), 0);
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
fn the_opacity_of_the_first_view_stays_on_shared_symbols() {
    let c = color("c", "");
    let point = view("point", &c);
    // Values from Vega-Lite 6.5: the points over a line are opaque unless the line is not.
    for (mark, opacity) in [
        (r#"{"type":"line","point":true}"#, 1.0),
        (r#"{"type":"line","point":true,"opacity":0.3}"#, 0.3),
        (r#"{"type":"line","opacity":1}"#, 1.0),
        (r#"{"type":"line"}"#, 0.7),
    ] {
        let line = view("line", &c).replacen(r#""line""#, mark, 1);
        let spec = compose("layer", &[line, point.clone()], "");
        let stroke = legends(&spec)[0].entries[0].symbol.stroke.unwrap();
        assert_eq!(stroke.a, opacity, "{mark}");
    }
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
            let VegaCompositionNode::Concat(concat) = root(&spec) else {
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

/// Two bar charts with a legend each, of twelve entries.
fn two_long_legends(operator: &str) -> ChartSpec {
    let rows: Vec<_> = (0..12)
        .map(|index| format!(r#"{{"x":"A","y":1,"c":"c{index}","d":"d{index}"}}"#))
        .collect();
    let views = [view("bar", &color("c", "")), view("bar", &color("d", ""))];
    parse(&format!(
        r#"{{"data":{{"values":[{}]}},"{operator}":[{}],
            "resolve":{{"scale":{{"color":"independent"}}}}}}"#,
        rows.join(","),
        views.join(",")
    ))
}

#[test]
fn legends_never_run_into_the_next_view() {
    let mut spec = two_long_legends("vconcat");
    layout::override_output_size(&mut spec, Some(300.0), Some(600.0));
    let scene = scene(&spec);
    assert_eq!((scene.width, scene.height), (300.0, 600.0));
    assert!(position(&scene, "c11").1 < position(&scene, "d").1);

    // The rows of both legends do not fit: an error, not two legends on top of each other.
    let mut spec = two_long_legends("vconcat");
    layout::override_output_size(&mut spec, Some(300.0), Some(200.0));
    let error = validate_spec(&spec, &InputLimits::default()).unwrap_err();
    assert!(error.contains("cannot be sized 300×200"), "{error}");

    // Side by side they leave the image its size, like the legend of a single chart.
    let mut spec = two_long_legends("hconcat");
    layout::override_output_size(&mut spec, Some(400.0), Some(120.0));
    validate_spec(&spec, &InputLimits::default()).unwrap();
}

#[test]
fn views_of_a_fixed_size_make_room_for_their_legends() {
    // Parsed views have a view size; charts put together in code may have a fixed one.
    let mut spec = two_long_legends("hconcat");
    let ChartKind::VegaComposition(root) = &mut spec.kind else {
        panic!("composition root expected")
    };
    let VegaCompositionNode::Concat(concat) = &mut **root else {
        panic!("hconcat expected")
    };
    for child in &mut concat.children {
        let VegaCompositionNode::Unit(leaf) = child else {
            panic!("unit expected")
        };
        leaf.spec.size_mode = SizeMode::Canvas;
        (leaf.spec.width, leaf.spec.height) = (200.0, 150.0);
    }
    let scene = scene(&spec);
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let last = position(&scene, "d11");
    assert!(last.0 + measurer.width("d11", 10.0) as f64 <= scene.width);
    assert!(last.1 <= scene.height, "{last:?} {}", scene.height);
    assert!(position(&scene, "c").0 < 400.0 && last.0 > 400.0);
}

#[test]
fn deeply_nested_legends_are_placed_once_per_level() {
    let mut spec = two_long_legends("hconcat");
    let ChartKind::VegaComposition(root) = &mut spec.kind else {
        panic!("composition root expected")
    };
    let template = (**root).clone();
    let VegaCompositionNode::Concat(concat) = &template else {
        panic!("hconcat expected")
    };
    let own = concat.children[0].legends().legends.clone();
    let mut node = concat.children[0].clone();
    for _ in 0..30 {
        let mut outer = concat.clone();
        outer.children = vec![node];
        outer.legends.legends = own.clone();
        node = VegaCompositionNode::Concat(outer);
    }
    **root = node;
    // Neither the natural size nor a requested one grows with two to the depth.
    let started = std::time::Instant::now();
    let _ = layout::chart_size(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    layout::override_output_size(&mut spec, Some(5000.0), Some(800.0));
    let _ = validate_spec(&spec, &InputLimits::default());
    assert!(started.elapsed().as_secs() < 20);
}

/// Two views of a given size with a legend in a corner.
fn cornered(operator: &str, orient: &str, sizes: [(f64, f64); 2]) -> ChartSpec {
    let extra = color("c", &format!(r#","legend":{{"orient":"{orient}"}}"#));
    let views = sizes.map(|(width, height)| {
        view("point", &extra).replacen('{', &format!(r#"{{"width":{width},"height":{height},"#), 1)
    });
    compose(operator, &views, "")
}

/// Where the legend title stands, seen from the first view.
fn title_from_view(spec: &ChartSpec) -> (f64, f64) {
    let scene = scene(spec);
    let texts = texts(&scene.items);
    let axis = texts.iter().find(|text| text.2 == "0").expect("an axis");
    let title = position(&scene, "c");
    (title.0 - axis.0, title.1 - axis.1)
}

#[test]
fn shared_corner_legends_stand_in_the_side_all_views_have() {
    const EQUAL: [(f64, f64); 2] = [(120.0, 90.0), (120.0, 90.0)];
    const UNEQUAL: [(f64, f64); 2] = [(120.0, 90.0), (100.0, 80.0)];
    let title = |operator, orient, sizes| title_from_view(&cornered(operator, orient, sizes));
    // A row is as high as its views, but has no width of its own.
    let top = title("hconcat", "top-left", EQUAL);
    let below = title("hconcat", "bottom-left", EQUAL);
    assert!(below.1 > top.1 && below.1 < 0.0, "{top:?} {below:?}");
    assert!(title("hconcat", "top-right", EQUAL).0 < 0.0);
    // A column is as wide as its views, but has no height.
    let right = title("vconcat", "top-right", EQUAL);
    assert!(right.0 > top.0 && right.0 < 120.0, "{right:?}");
    assert!(title("vconcat", "bottom-left", EQUAL).1 < -90.0);
    // Views of different sizes give it neither.
    assert!(title("hconcat", "bottom-left", UNEQUAL).1 < -90.0);
    assert!(title("vconcat", "top-right", UNEQUAL).0 < 0.0);
}

#[test]
fn an_image_of_a_given_size_shows_the_corner_legends_of_a_concat() {
    const EQUAL: [(f64, f64); 2] = [(120.0, 90.0), (120.0, 90.0)];
    // The legend is longer than these views together.
    const SHORT: [(f64, f64); 2] = [(120.0, 20.0), (120.0, 20.0)];
    for (operator, orient, sizes) in [
        ("vconcat", "bottom-left", EQUAL),
        ("vconcat", "bottom-right", EQUAL),
        ("vconcat", "bottom-right", SHORT),
        ("hconcat", "top-right", EQUAL),
        ("hconcat", "bottom-right", EQUAL),
    ] {
        let natural = cornered(operator, orient, sizes);
        let sized = |(width, height): (f64, f64)| {
            let mut spec = natural.clone();
            spec.size_mode = fulgur_chart::ir::SizeMode::Canvas;
            (spec.width, spec.height) = (width, height);
            scene(&spec)
        };
        let title = |scene: &Scene| position(scene, "c");
        let own = scene(&natural);
        let same = sized((own.width, own.height));
        let (expected, placed) = (title(&own), title(&same));
        assert!(
            (expected.0 - placed.0).abs() < 1.0 && (expected.1 - placed.1).abs() < 1.0,
            "{operator} {orient}: {expected:?} {placed:?}"
        );
        for size in [(600.0, 900.0), (900.0, 500.0), (own.width, 900.0)] {
            let (x, y) = title(&sized(size));
            assert!(
                (0.0..size.0).contains(&x) && (0.0..size.1).contains(&y),
                "{operator} {orient} {size:?}: {x} {y}"
            );
        }
    }
}

#[test]
fn symbols_of_a_color_bar_run_like_the_bar_and_take_no_options() {
    let ramp = |legend: &str| format!(r#","color":{{"field":"y","type":"quantitative"{legend}}}"#);
    let spec = compose(
        "layer",
        &[
            view(
                "point",
                &ramp(r#","legend":{"orient":"top-left","symbolLimit":2,"symbolSize":400}"#),
            ),
            view("square", &ramp("")),
        ],
        "",
    );
    let [legend] = legends(&spec) else {
        panic!("one legend expected")
    };
    assert!(legend.gradient.is_none());
    assert_eq!(legend.style.horizontal, Some(true));
    assert!(legend.entries.len() > 2);
    assert!(
        legend
            .entries
            .iter()
            .all(|entry| !entry.is_rest && entry.symbol.radius == 5.0)
    );
}

#[test]
fn size_legends_without_entries_keep_their_title() {
    let sized = r#","size":{"field":"y","type":"quantitative","legend":{"tickCount":0}}"#;
    let spec = compose("layer", &[view("point", sized), view("line", "")], "");
    assert_eq!(titles(&spec), ["y"]);
    assert!(legends(&spec)[0].entries.is_empty());
}

#[test]
fn the_first_marks_that_set_the_symbols_win_over_later_options() {
    let faded = color("c", r##","legend":{"symbolOpacity":0.2}"##);
    let opacity = |views: &[String], config: &str| {
        let spec = compose("layer", views, config);
        legends(&spec)[0].entries[0].symbol.stroke.unwrap().a
    };
    let plain = view("point", &color("c", ""));
    // Points are 0.7 opaque, unless their own legend says otherwise.
    assert_eq!(opacity(&[plain.clone(), view("line", &faded)], ""), 0.7);
    assert_eq!(
        opacity(&[view("point", &faded), view("line", &faded)], ""),
        0.2
    );
    // The config holds for all layers.
    let config = r#","config":{"legend":{"symbolOpacity":0.3}}"#;
    assert_eq!(
        opacity(&[plain, view("line", &color("c", ""))], config),
        0.3
    );
}

#[test]
fn a_removed_title_is_removed_for_all_layers() {
    let titled = |title: &str| color("c", &format!(r#","legend":{{"title":{title}}}"#));
    for order in [[r#""T""#, "null"], ["null", r#""T""#]] {
        let views = order.map(|title| view("point", &titled(title)));
        assert_eq!(titles(&compose("layer", &views, "")), ["-"], "{order:?}");
    }
    // An empty title yields to another one.
    for order in [[r#""T""#, r#""""#], [r#""""#, r#""T""#]] {
        let views = order.map(|title| view("point", &titled(title)));
        for operator in ["layer", "vconcat"] {
            let shared = r#","resolve":{"legend":{"color":"shared"}}"#;
            assert_eq!(
                titles(&compose(operator, &views, shared)),
                ["T"],
                "{order:?}"
            );
        }
    }
}

#[test]
fn views_without_a_legend_say_nothing_about_the_shared_one() {
    let faded = |legend: &str| {
        let view = view("square", &color("c", legend));
        view.replace(r#""square""#, r#"{"type":"square","opacity":0.2}"#)
    };
    // The symbols are still filled as well as outlined, but not faded.
    let is_shown = |spec: &ChartSpec| {
        assert_eq!(titles(spec), ["c"]);
        let symbol = &legends(spec)[0].entries[0].symbol;
        let alphas = (symbol.fill.unwrap().a, symbol.stroke.unwrap().a);
        assert_eq!(alphas, (0.7, 0.7));
    };
    let shown = view("point", &color("c", r#","legend":{}"#));
    let hidden = faded(r#","legend":null"#);
    is_shown(&compose("layer", &[shown.clone(), hidden], ""));
    // The same goes for legends the config disables.
    let config = r#","config":{"legend":{"disable":true}}"#;
    is_shown(&compose("layer", &[faded(""), shown], config));
}
