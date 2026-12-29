//! `config.legend`, and the legend properties that choose and paint the entries.
//! Expected results were read off the SVG Vega 6 renders for the same specs.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec, VegaLegend, VegaLegendOrient};
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

const DATA: &str = r#"{"values":[{"a":1,"b":2,"c":"x","q":10},{"a":2,"b":3,"c":"y","q":55},{"a":3,"b":1,"c":"z","q":90}]}"#;

/// A chart with `channels` such as `"color":{..}` next to `x` and `y`.
fn chart(mark: &str, channels: &str, config: &str) -> String {
    format!(
        r#"{{"data":{DATA},"mark":"{mark}","config":{config},"encoding":{{"x":{{"field":"a","type":"quantitative"}},"y":{{"field":"b","type":"quantitative"}},{channels}}}}}"#
    )
}

fn color(legend: &str) -> String {
    format!(r#""color":{{"field":"c","type":"nominal"{legend}}}"#)
}

fn ramp(legend: &str) -> String {
    format!(r#""color":{{"field":"q","type":"quantitative"{legend}}}"#)
}

fn size(legend: &str) -> String {
    format!(r#""size":{{"field":"q","type":"quantitative"{legend}}}"#)
}

/// Parse in both modes, which agree, and against the published types.
fn parse(json: &str) -> ChartSpec {
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    // As text: a bar that is absent is NaN, which never equals itself.
    assert_eq!(format!("{lenient:?}"), format!("{strict:?}"));
    if let Err(error) = serde_json::from_str::<VegaLiteSpec>(json) {
        panic!("{json}: {error}");
    }
    strict
}

fn legends(json: &str) -> Vec<VegaLegend> {
    let spec = parse(json);
    match &spec.kind {
        ChartKind::VegaComposition(root) => root.legends().legends.clone(),
        _ => spec.legend_options.vega_legends,
    }
}

fn only_legend(json: &str) -> VegaLegend {
    let mut legends = legends(json);
    assert_eq!(legends.len(), 1, "{json}");
    legends.remove(0)
}

fn labels(legend: &VegaLegend) -> Vec<&str> {
    legend
        .entries
        .iter()
        .map(|entry| entry.label.as_str())
        .collect()
}

/// The size-10 texts of the image that go away with its legends: their labels.
fn drawn_labels(json: &str) -> Vec<String> {
    let texts = |json: &str| -> Vec<String> {
        let svg = render_chart(&parse(json));
        svg.split("<text ")
            .skip(1)
            .filter(|text| text.contains(r#"font-size="10""#))
            .map(|text| {
                let content = text.split_once('>').unwrap().1;
                content.split_once('<').unwrap().0.to_string()
            })
            .collect()
    };
    let mut plain: serde_json::Value = serde_json::from_str(json).unwrap();
    for channel in ["color", "size"] {
        if let Some(channel) = plain["encoding"].get_mut(channel) {
            channel["legend"] = serde_json::Value::Null;
        }
    }
    let axes = texts(&plain.to_string());
    let mut all = texts(json);
    assert_eq!(all[..axes.len()], axes, "{json}");
    all.split_off(axes.len())
}

#[test]
fn config_sets_the_defaults_of_every_legend() {
    let config = r##"{"legend":{"orient":"bottom","titleFontSize":15,"symbolSize":49}}"##;
    let both = format!("{},{}", color(""), size(r#","legend":{"orient":"left"}"#));
    let legends = legends(&chart("point", &both, config));
    let orients: Vec<_> = legends.iter().map(|legend| legend.orient).collect();
    assert_eq!(orients, [VegaLegendOrient::Bottom, VegaLegendOrient::Left]);
    for legend in &legends {
        assert_eq!(legend.style.title_font_size, Some(15.0));
    }
    assert_eq!(legends[0].entries[0].symbol.radius, 3.5);
}

#[test]
fn config_reaches_every_kind_of_chart() {
    let config = r#""config":{"legend":{"orient":"top"}}"#;
    let xy = r#""x":{"field":"c","type":"nominal"},"y":{"field":"q","type":"quantitative"}"#;
    let color = color("");
    let unit = |mark: &str| {
        format!(r#"{{"data":{DATA},"mark":"{mark}","encoding":{{{xy},{color}}},{config}}}"#)
    };
    let view = format!(r#"{{"data":{DATA},"mark":"bar","encoding":{{{xy},{color}}}}}"#);
    for json in [
        unit("bar"),
        unit("circle"),
        unit("square"),
        unit("tick"),
        format!(
            r#"{{"data":{DATA},"mark":"arc","encoding":{{"theta":{{"field":"q","type":"quantitative"}},{color}}},{config}}}"#
        ),
        format!(r#"{{"layer":[{view}],{config}}}"#),
        format!(r#"{{"hconcat":[{view}],{config}}}"#),
        format!(r#"{{"vconcat":[{view}],{config}}}"#),
    ] {
        assert_eq!(only_legend(&json).orient, VegaLegendOrient::Top, "{json}");
    }
}

#[test]
fn disabled_legends_come_back_with_a_legend_object() {
    let config = r#"{"legend":{"disable":true}}"#;
    assert!(legends(&chart("point", &color(""), config)).is_empty());
    let shown = only_legend(&chart("point", &color(r#","legend":{}"#), config));
    assert_eq!(labels(&shown), ["x", "y", "z"]);
}

#[test]
fn an_orient_none_in_the_config_holds_for_legend_objects() {
    let config = r#"{"legend":{"orient":"none","legendX":40,"legendY":-9.5}}"#;
    let look = r##","legend":{"labelColor":"#ff0000"}"##;
    for channel in [color, ramp, size] {
        for legend in ["", r#","legend":{}"#, r#","legend":{"orient":null}"#, look] {
            let json = chart("point", &channel(legend), config);
            let legend = only_legend(&json);
            assert_eq!(legend.orient, VegaLegendOrient::Free, "{json}");
            assert_eq!(legend.style.position, (Some(40.0), Some(-9.5)), "{json}");
        }
        let json = chart("point", &channel(r#","legend":{"orient":"left"}"#), config);
        assert_eq!(only_legend(&json).orient, VegaLegendOrient::Left);
    }
    let unit = |legend: &str| {
        format!(
            r#"{{"mark":"point","encoding":{{"x":{{"field":"a","type":"quantitative"}},"y":{{"field":"b","type":"quantitative"}},{}}}}}"#,
            color(legend)
        )
    };
    for views in ["layer", "hconcat"] {
        let json = format!(
            r#"{{"data":{DATA},"config":{config},"{views}":[{},{}]}}"#,
            unit(look),
            unit(look)
        );
        assert_eq!(only_legend(&json).orient, VegaLegendOrient::Free, "{json}");
    }
    // The config is no side of its own, so a view that sets one moves the shared legend.
    let left = r#","legend":{"orient":"left"}"#;
    for (first, second) in [(look, left), (left, look), ("", left), (left, "")] {
        let json = format!(
            r#"{{"data":{DATA},"config":{config},"layer":[{},{}]}}"#,
            unit(first),
            unit(second)
        );
        let legend = only_legend(&json);
        assert_eq!(legend.orient, VegaLegendOrient::Left);
        assert_eq!(labels(&legend), ["x", "y", "z"]);
        assert_eq!(
            legend.style.label_color.is_some(),
            [first, second].contains(&look),
            "{json}"
        );
    }
}

#[test]
fn a_null_title_in_the_config_only_removes_field_titles() {
    let config = r#"{"legend":{"title":null}}"#;
    let title = |legend: &str| only_legend(&chart("point", &color(legend), config)).title;
    assert_eq!(title(""), None);
    assert_eq!(title(r#","legend":{"title":"T"}"#).as_deref(), Some("T"));
}

#[test]
fn gradient_direction_turns_legends_of_symbols_too() {
    let config = r#"{"legend":{"gradientDirection":"horizontal"}}"#;
    for channel in [color(""), ramp("")] {
        let legend = only_legend(&chart("point", &channel, config));
        assert_eq!(legend.style.horizontal, Some(true), "{channel}");
    }
}

#[test]
fn values_choose_the_entries_and_their_order() {
    let legend = only_legend(&chart(
        "point",
        &color(r#","legend":{"values":["z","nope","x"]}"#),
        "{}",
    ));
    assert_eq!(labels(&legend), ["z", "nope", "x"]);
    let strokes: Vec<_> = legend
        .entries
        .iter()
        .map(|entry| entry.symbol.stroke.map(|c| (c.r, c.g, c.b)))
        .collect();
    // A value outside the scale has a label but no color of the scale.
    assert_eq!(strokes, [Some((228, 87, 86)), None, Some((76, 120, 168))]);

    let empty = only_legend(&chart("point", &color(r#","legend":{"values":[]}"#), "{}"));
    assert_eq!(
        (empty.title.as_deref(), labels(&empty)),
        (Some("c"), vec![])
    );
}

#[test]
fn values_of_numbers_are_labeled_like_ticks() {
    let values = r#","legend":{"values":[7,33.5]}"#;
    assert_eq!(
        drawn_labels(&chart("point", &size(values), "{}")),
        ["7", "34"]
    );
    assert_eq!(
        drawn_labels(&chart(
            "point",
            &ramp(r#","legend":{"values":[20,70]}"#),
            "{}"
        )),
        ["20", "70"]
    );
}

#[test]
fn tick_count_sets_how_many_values_are_labeled() {
    let labeled = |channel: String| drawn_labels(&chart("point", &channel, "{}"));
    let with = |count: u32| format!(r#","legend":{{"tickCount":{count}}}"#);
    assert_eq!(labeled(size(&with(2))), ["0", "50"]);
    assert!(labeled(size(&with(0))).is_empty());
    // A bar with fewer than three ticks shows the ends of its domain.
    assert_eq!(labeled(ramp(&with(1))), ["10", "90"]);
    let mut from_config = drawn_labels(&chart("point", &ramp(""), r#"{"legend":{"tickCount":8}}"#));
    from_config.sort();
    assert_eq!(
        from_config,
        ["10", "20", "30", "40", "50", "60", "70", "80", "90"]
    );
}

#[test]
fn symbols_take_colors_the_scale_does_not_set() {
    let paint = r##","legend":{"symbolFillColor":"#ff0000","symbolStrokeColor":"#00ff00","symbolOpacity":0.5}"##;
    let first = |mark: &str, channels: &str, at: usize| {
        let legend = legends(&chart(mark, channels, "{}")).remove(at);
        let symbol = legend.entries[0].symbol.clone();
        let hex = |c: fulgur_chart::ir::Color| format!("{:02x}{:02x}{:02x}/{}", c.r, c.g, c.b, c.a);
        (symbol.fill.map(hex), symbol.stroke.map(hex))
    };
    let some = |text: &str| Some(text.to_string());
    // The scale fills the squares, so the option only outlines them.
    assert_eq!(
        first("square", &color(paint), 0),
        (some("4c78a8/0.5"), some("00ff00/0.5"))
    );
    // A size legend next to a color scale takes both.
    let beside_color =
        |mark: &str, legend: &str| first(mark, &format!("{},{}", color(""), size(legend)), 1);
    assert_eq!(
        beside_color("square", paint),
        (some("ff0000/0.5"), some("00ff00/0.5"))
    );
    // The black fill comes without an outline, and any other with Vega's gray one.
    let fill = r##","legend":{"symbolFillColor":"#ff0000","symbolOpacity":1}"##;
    assert_eq!(
        beside_color("square", fill),
        (some("ff0000/1"), some("888888/1"))
    );
    let stroke = r##","legend":{"symbolStrokeColor":"#00ff00","symbolOpacity":1}"##;
    assert_eq!(beside_color("square", stroke), (some("000000/1"), None));
    // Without a color field, filled marks keep their color and have no outline.
    assert_eq!(first("square", &size(paint), 0), (some("4c78a8/0.5"), None));
    assert_eq!(first("point", &size(paint), 0).1, some("00ff00/0.5"));
}

#[test]
fn gradient_opacity_fades_the_bar() {
    let legend = only_legend(&chart(
        "point",
        &ramp(r#","legend":{"gradientOpacity":0.25}"#),
        "{}",
    ));
    assert_eq!(legend.gradient.unwrap().opacity, 0.25);
}

#[test]
fn unusable_values_are_rejected_in_both_modes() {
    for (channels, message) in [
        (
            ramp(r#","legend":{"values":["x"]}"#),
            "encoding.color.legend.values must be numbers",
        ),
        (
            color(r#","legend":{"values":3}"#),
            "encoding.color.legend.values must be an array",
        ),
        (
            color(r#","legend":{"symbolOpacity":2}"#),
            "encoding.color.legend.symbolOpacity must be between 0 and 1",
        ),
    ] {
        let json = chart("point", &channels, "{}");
        for strict in [false, true] {
            assert_eq!(
                vegalite::parse(&json, strict).unwrap_err(),
                message,
                "{json}"
            );
        }
    }
}

#[test]
fn texts_are_rejected_on_numbers_without_a_type() {
    let cell = |values: &str| {
        format!(
            r#""mark":"rect","encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"nominal"}},"color":{{"field":"q","legend":{{"values":{values}}}}}}}"#
        )
    };
    let specs = |values: &str| {
        let cell = cell(values);
        [
            format!(r#"{{"data":{DATA},{cell}}}"#),
            format!(r#"{{"data":{DATA},"layer":[{{{cell}}}]}}"#),
        ]
    };
    for json in specs(r#"["a",50]"#) {
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).unwrap_err();
            let message = "encoding.color.legend.values must be numbers";
            assert!(error.contains(message), "{error}");
        }
    }
    for json in specs("[20,50]") {
        assert_eq!(
            only_legend(&json).gradient.unwrap().values,
            Some(vec![20.0, 50.0])
        );
    }
}

#[test]
fn published_types_take_autosize_beside_the_legend_config() {
    let config = r#"{"autosize":"pad","legend":{"orient":"left"}}"#;
    for mark in ["point", "rule"] {
        parse(&chart(mark, &color(""), config));
    }
}

#[test]
fn only_strict_mode_rejects_unsupported_config() {
    for (legend, message) in [
        (
            r#"{"titleFont":"serif"}"#,
            "config.legend.titleFont is not supported yet",
        ),
        (
            r#"{"direction":"horizontal"}"#,
            "config.legend.direction is not a config property",
        ),
        (r#"{"title":"T"}"#, "config.legend.title must be null"),
    ] {
        let config = format!(r#"{{"legend":{legend}}}"#);
        let json = chart("point", &color(""), &config);
        assert_eq!(vegalite::parse(&json, true).unwrap_err(), message);
        assert_eq!(
            vegalite::parse(&json, false).unwrap(),
            vegalite::parse(&chart("point", &color(""), "{}"), false).unwrap()
        );
        assert!(serde_json::from_str::<VegaLiteSpec>(&json).is_err());
    }
}

#[test]
fn legend_defaults_and_padding_share_the_config() {
    let xy = r#""x":{"field":"c","type":"nominal"},"y":{"field":"q","type":"quantitative"}"#;
    for mark in ["bar", "tick", "point"] {
        let color = color("");
        let json = format!(
            r#"{{"data":{DATA},"mark":"{mark}","encoding":{{{xy},{color}}},
                "config":{{"padding":12,"legend":{{"orient":"top"}}}}}}"#
        );
        assert_eq!(only_legend(&json).orient, VegaLegendOrient::Top, "{mark}");
    }
}

#[test]
fn values_outside_the_scale_extend_it() {
    let values = |values: &str| format!(r#","legend":{{"values":{values}}}"#);
    let radii = |list: &str| -> Vec<f64> {
        only_legend(&chart("point", &size(&values(list)), "{}"))
            .entries
            .iter()
            .map(|entry| entry.symbol.radius)
            .collect()
    };
    let radii = radii("[-50,0,90,900]");
    assert_eq!(radii[0], 0.0, "a negative size has no symbol");
    assert!(radii[3] > 3.0 * radii[2], "{radii:?}");
    assert_eq!(
        drawn_labels(&chart("point", &ramp(&values("[95,20,20]")), "{}")),
        ["95", "20"]
    );
    let far = chart("point", &ramp(&values("[1e300]")), "{}");
    assert_eq!(
        vegalite::parse(&far, false)
            .and_then(|spec| fulgur_chart::guard::validate_spec(&spec, &Default::default()))
            .unwrap_err(),
        "legend values are too far outside the color scale"
    );
}

#[test]
fn constants_of_the_marks_paint_values_outside_the_scale() {
    let shape = r#""shape":{"field":"c","type":"nominal","legend":{"values":["nope"]}}"#;
    let symbol = only_legend(&chart("point", shape, "{}")).entries[0]
        .symbol
        .clone();
    assert_eq!(symbol.stroke.map(|c| (c.r, c.g, c.b)), Some((76, 120, 168)));

    let outlined = color(r##","legend":{"values":["nope"],"symbolStrokeColor":"#00ff00"}"##);
    let symbol = only_legend(&chart("square", &outlined, "{}")).entries[0]
        .symbol
        .clone();
    assert_eq!(symbol.fill, None);
    assert_eq!(symbol.stroke.map(|c| (c.r, c.g, c.b)), Some((0, 255, 0)));
}

#[test]
fn numbers_find_their_category() {
    let numbers = "[0.000001,9007199254740993,2.0]";
    let color =
        format!(r#""color":{{"field":"n","type":"nominal","legend":{{"values":{numbers}}}}}"#);
    let mut json = chart("point", &color, "{}");
    for (from, to) in [
        (r#""q":10"#, r#""n":0.000001"#),
        (r#""q":55"#, r#""n":9007199254740993"#),
        (r#""q":90"#, r#""n":2"#),
    ] {
        json = json.replace(from, to);
    }
    let legend = only_legend(&json);
    assert_eq!(legend.entries.len(), 3);
    for entry in &legend.entries {
        assert!(entry.symbol.stroke.is_some(), "{}", entry.label);
    }
}

#[test]
fn dashed_symbols_can_be_filled() {
    let dash = r##""strokeDash":{"field":"c","type":"nominal","legend":{"symbolType":"square","symbolFillColor":"#00ff00"}}"##;
    let json = chart("line", dash, "{}").replacen("quantitative", "ordinal", 1);
    let svg = render_chart(&vegalite::parse(&json, true).unwrap());
    assert_eq!(svg.matches(r##"fill="#00ff00""##).count(), 3, "{svg}");
}

#[test]
fn config_labels_leave_color_bars_alone() {
    let config = r#"{"legend":{"labelOffset":30,"labelLimit":5}}"#;
    let bar = only_legend(&chart("point", &ramp(""), config)).style;
    assert_eq!((bar.label_offset, bar.label_limit), (None, None));
    let own = ramp(r#","legend":{"labelOffset":7}"#);
    let bar = only_legend(&chart("point", &own, config)).style;
    assert_eq!((bar.label_offset, bar.label_limit), (Some(7.0), None));
    let symbols = only_legend(&chart("point", &color(""), config)).style;
    assert_eq!(symbols.label_offset, Some(30.0));
}

#[test]
fn explicit_titles_of_shapes_outlive_the_config() {
    let config = r#"{"legend":{"title":null}}"#;
    let shape = |title: &str| format!(r#""shape":{{"field":"c","type":"nominal"{title}}}"#);
    let title = |title: &str| {
        let spec = vegalite::parse(&chart("point", &shape(title), config), false).unwrap();
        spec.legend_options.vega_legends[0].title.clone()
    };
    assert_eq!(title(r#","title":"T""#).as_deref(), Some("T"));
    assert_eq!(title(""), None);
}

#[test]
fn lenient_mode_ignores_unusable_config_values() {
    let config = r#"{"legend":{"offset":-5,"symbolType":"wedge","disable":3,"orient":"left"}}"#;
    let json = chart("point", &color(""), config);
    let spec = vegalite::parse(&json, false).unwrap();
    let legend = &spec.legend_options.vega_legends[0];
    assert_eq!(legend.orient, VegaLegendOrient::Left);
    assert!(vegalite::parse(&json, true).is_err());
}

#[test]
fn an_empty_choice_keeps_the_title_of_a_shape_legend_beside_a_gradient() {
    let shape = r#","shape":{"field":"q","type":"nominal","legend":{"title":"S","values":[]}}"#;
    let legends = legends(&chart("point", &(ramp("") + shape), "{}"));
    let titled = legends.iter().find(|legend| legend.gradient.is_none());
    let titled = titled.expect("the shape legend");
    assert_eq!(titled.title.as_deref(), Some("S"));
    assert!(titled.entries.is_empty());
}

#[test]
fn a_free_legend_stands_where_it_is_told_to() {
    let render = |legend: &str| {
        let json = chart("point", &color(&format!(r#","legend":{legend}"#)), "{}");
        let json = json.replacen('{', r#"{"width":100,"height":100,"#, 1);
        render_chart(&parse(&json))
    };
    let title = |svg: &str| {
        let end = svg.find(">c</text>").expect(svg);
        let text = &svg[svg[..end].rfind("<text").unwrap()..end];
        ["x", "y"].map(|key| {
            let value = text.split_once(&format!(" {key}=\"")).unwrap().1;
            value.split_once('"').unwrap().0.parse::<f64>().unwrap()
        })
    };
    let origin = title(&render(r#"{"orient":"none"}"#));
    // The sizes are Vega's. It makes no room along an axis without a position.
    for (position, size) in [
        ((None, None), (145, 149)),
        ((Some(0), Some(0)), (145, 149)),
        ((Some(130), None), (190, 149)),
        ((Some(130), Some(20)), (190, 149)),
        ((Some(0), Some(150)), (145, 233)),
        ((Some(-60), Some(-30)), (177, 172)),
    ] {
        let (x, y) = position;
        let value = |place: Option<i32>| place.map_or("null".to_owned(), |v| v.to_string());
        let (left, top) = (value(x), value(y));
        let svg = render(&format!(
            r#"{{"orient":"none","legendX":{left},"legendY":{top}}}"#
        ));
        let (width, height) = size;
        assert!(
            svg.contains(&format!(r#"width="{width}" height="{height}""#)),
            "{position:?}: {}",
            &svg[..200]
        );
        if x.unwrap_or(0) >= 0 {
            let moved = [x, y].map(|place| f64::from(place.unwrap_or(0)));
            let expected = [origin[0] + moved[0], origin[1] + moved[1]];
            assert_eq!(title(&svg), expected, "{position:?}");
        }
    }
    for legend in [r#"{"legendX":"3"}"#, r#"{"legendY":10001}"#] {
        let json = chart("point", &color(&format!(r#","legend":{legend}"#)), "{}");
        let error = vegalite::parse(&json, false).expect_err(&json);
        assert!(
            error.contains("must be a number between -10000 and 10000"),
            "{error}"
        );
    }
}

/// The height of the text `line` in the chart, and its distance from the left.
fn place(json: &str, line: &str) -> (f64, f64) {
    let svg = render_chart(&parse(json));
    let end = svg
        .find(&format!(">{line}</text>"))
        .unwrap_or_else(|| panic!("no {line} in {svg}"));
    let text = &svg[svg[..end].rfind("<text").unwrap()..end];
    let number = |name: &str| -> f64 {
        let value = text.split(&format!(" {name}=\"")).nth(1).unwrap();
        value.split('"').next().unwrap().parse().unwrap()
    };
    (number("y"), number("x"))
}

#[test]
fn a_title_can_have_several_lines() {
    let lines = r#","title":["One","Two"]"#;
    for channels in [color(lines), ramp(lines), size(lines)] {
        let json = chart("point", &channels, "{}");
        let ((first, left), (second, below)) = (place(&json, "One"), place(&json, "Two"));
        // The font size and 2 more pixels.
        assert_eq!((second - first, below - left), (13.0, 0.0), "{json}");
        if channels.contains(r#""c""#) {
            // The entries stand as far below the last line as below a single one.
            let single = channels.replace(r#"["One","Two"]"#, r#""Two""#);
            let gap = |json: &str| place(json, "x").0 - place(json, "Two").0;
            assert_eq!(gap(&json), gap(&chart("point", &single, "{}")));
        }
    }
    let legend = r#","legend":{"title":["One","Two"],"titleFontSize":20}"#;
    let json = chart("point", &color(legend), "{}");
    assert_eq!(place(&json, "Two").0 - place(&json, "One").0, 22.0);
    // Beside a bar, the lines run with the turned text.
    let turned = r#","title":["One","Two"],"legend":{"titleOrient":"left"}"#;
    let json = chart("point", &ramp(turned), "{}");
    assert_eq!(place(&json, "Two").1 - place(&json, "One").1, 13.0);
    // A line break in a string starts no line.
    let json = chart("point", &color(r#","title":"One\nTwo""#), "{}");
    assert!(place(&json, "One Two").0 > 0.0);
    // Nor does one in a default title.
    let count = r#""size":{"aggregate":"count"}"#;
    let json = chart("point", count, r#"{"countTitle":"One\nTwo"}"#);
    assert!(place(&json, "One Two").0 > 0.0);
    let json = r#"{"data":{"values":[{"One\nTwo":"p","b":1}]},"mark":"point","encoding":{"x":{"field":"b","type":"quantitative"},"row":{"field":"One\nTwo"},"color":{"field":"One\nTwo","type":"nominal"}}}"#;
    let svg = render_chart(&parse(json));
    assert_eq!(svg.matches(">One Two</text>").count(), 2, "{svg}");
}

#[test]
fn different_titles_of_a_shared_legend_take_one_line() {
    let view = |title: &str| {
        format!(
            r#"{{"mark":"point","encoding":{{"x":{{"field":"a","type":"quantitative"}},{}}}}}"#,
            color(&format!(r#","title":{title}"#))
        )
    };
    let title = |first: &str, second: &str| {
        let json = format!(
            r#"{{"data":{DATA},"hconcat":[{},{}]}}"#,
            view(first),
            view(second)
        );
        only_legend(&json).title.unwrap()
    };
    assert_eq!(title(r#"["A","B"]"#, r#"["A","B"]"#), "A\nB");
    assert_eq!(title(r#"["A","B"]"#, r#""C""#), "A, B, C");
}

#[test]
fn titles_of_facets_can_have_several_lines() {
    let facet = |channel: &str, header: &str| {
        chart(
            "point",
            &format!(r#""{channel}":{{"field":"c","title":["One","Two"]{header}}}"#),
            "{}",
        )
    };
    let json = facet("column", "");
    let ((first, left), (second, below)) = (place(&json, "One"), place(&json, "Two"));
    assert_eq!((second - first, below - left), (13.0, 0.0));
    let json = facet("column", r#","header":{"titleLineHeight":30}"#);
    assert_eq!(place(&json, "Two").0 - place(&json, "One").0, 30.0);
    // The title of the rows runs up, with its lines from left to right.
    let json = facet("row", "");
    let ((first, left), (second, below)) = (place(&json, "One"), place(&json, "Two"));
    assert_eq!((second - first, below - left), (0.0, 13.0));
}
