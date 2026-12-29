//! The default looks of error bars and error bands, which are those of Vega-Lite 6.5: the
//! expected values are read off its own SVG.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::Prim;
use fulgur_chart::schema::VegaLiteSpec;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

/// Color, opacity and width of a line, and how far it reaches right and down.
type Line = (String, f64, f64, (f64, f64));

/// The fill of a path, and the color and width of its outline.
type Path = (Option<String>, Option<(String, f64)>);

struct Drawn {
    lines: Vec<Line>,
    /// Fill, or stroke and its width, of each path.
    paths: Vec<Path>,
}

fn hex(color: fulgur_chart::ir::Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Draw `mark` alone, without axes or an outline.
fn draw(mark: Value, encoding: Value, config: Value) -> Drawn {
    let mut spec = json!({
        "data": {"values": [
            {"k": "a", "q": 1, "v": 1, "g": "u"}, {"k": "a", "q": 1, "v": 3, "g": "u"},
            {"k": "b", "q": 2, "v": 2, "g": "u"}, {"k": "b", "q": 2, "v": 5, "g": "u"}
        ]},
        "mark": mark, "encoding": encoding, "config": config
    });
    for channel in ["x", "y"] {
        if let Some(definition) = spec["encoding"].get_mut(channel) {
            definition["axis"] = Value::Null;
        }
    }
    spec["config"]["view"] = json!({"stroke": null});
    serde_json::from_value::<VegaLiteSpec>(spec.clone())
        .unwrap_or_else(|error| panic!("typed schema: {error}: {spec}"));
    let chart =
        vegalite::parse(&spec.to_string(), true).unwrap_or_else(|error| panic!("{error}: {spec}"));
    let measurer = TextMeasurer::new(DEFAULT_FONT).expect("bundled font");
    let mut drawn = Drawn {
        lines: Vec::new(),
        paths: Vec::new(),
    };
    let scene = build_scene(&chart, &measurer);
    let mut items: Vec<&Prim> = scene.items.iter().rev().collect();
    while let Some(item) = items.pop() {
        match item {
            Prim::Group { children, .. } | Prim::StrokeStyle { children, .. } => {
                items.extend(children.iter().rev());
            }
            // Ticks are filled.
            Prim::Rect { w, h, fill, .. } if hex(*fill) != "#ffffff" => {
                let (span, width) = match w >= h {
                    true => ((round(*w), 0.0), *h),
                    false => ((0.0, round(*h)), *w),
                };
                let opacity = round(f64::from(fill.a));
                drawn.lines.push((hex(*fill), opacity, round(width), span));
            }
            Prim::Line {
                x1,
                y1,
                x2,
                y2,
                stroke,
                stroke_width,
                ..
            } => {
                let span = (round((x2 - x1).abs()), round((y2 - y1).abs()));
                let look = (
                    hex(*stroke),
                    round(f64::from(stroke.a)),
                    *stroke_width,
                    span,
                );
                drawn.lines.push(look);
            }
            Prim::Path {
                fill,
                stroke,
                stroke_width,
                ..
            }
            | Prim::ClippedPath {
                fill,
                stroke,
                stroke_width,
                ..
            } => drawn.paths.push((
                fill.map(|fill| format!("{} {}", hex(fill), round(f64::from(fill.a)))),
                stroke.map(|stroke| {
                    let look = format!("{} {}", hex(stroke), round(f64::from(stroke.a)));
                    (look, *stroke_width)
                }),
            )),
            _ => {}
        }
    }
    drawn
}

fn category() -> Value {
    json!({"field": "k", "type": "nominal"})
}

fn number(field: &str) -> Value {
    json!({"field": field, "type": "quantitative"})
}

/// The rule and the ticks of the first bar.
fn bar(mark: Value, x: Value, config: Value) -> (Line, Line) {
    let mut encoding = json!({"y": number("v")});
    let mut mark = mark;
    mark["orient"] = "vertical".into();
    if !x.is_null() {
        encoding["x"] = x;
    }
    let mut lines = draw(mark, encoding, config).lines;
    let ticks = lines.iter().position(|line| line.3.1 == 0.0);
    let ticks = lines.remove(ticks.expect("ticks"));
    let rule = lines.iter().find(|line| line.3.0 == 0.0).expect("a rule");
    (rule.clone(), ticks)
}

fn look(line: &Line) -> (&str, f64, f64) {
    (&line.0, line.1, line.2)
}

#[test]
fn error_bars_are_black_rules_with_filled_ticks() {
    let mark = json!({"type": "errorbar", "ticks": true});
    let (rule, ticks) = bar(mark, category(), json!({}));
    assert_eq!(look(&rule), ("#000000", 1.0, 1.0));
    assert_eq!(look(&ticks), ("#4c78a8", 0.7, 1.0));
}

#[test]
fn ticks_are_as_long_as_a_band() {
    let length = |mark: Value, x: Value| bar(mark, x, json!({})).1.3.0;
    let mark = json!({"type": "errorbar", "ticks": true});
    assert_eq!(length(mark.clone(), category()), 15.0);
    assert_eq!(length(mark.clone(), Value::Null), 15.0);
    assert_eq!(length(mark.clone(), number("q")), 5.0);
    let mut half = category();
    half["scale"] = json!({"paddingInner": 0.5});
    assert_eq!(length(mark, half), 10.0);
    let sized = json!({"type": "errorbar", "ticks": {"size": 8}});
    assert_eq!(length(sized, category()), 8.0);
}

#[test]
fn parts_take_their_own_sizes_and_outlines() {
    let mark = json!({
        "type": "errorbar",
        "rule": {"size": 5},
        "ticks": {"thickness": 4, "strokeWidth": 2, "stroke": "red"}
    });
    let encoding = json!({"x": category(), "y": number("v")});
    let drawn = draw(mark, encoding.clone(), json!({}));
    assert_eq!(drawn.lines.iter().filter(|line| line.2 == 5.0).count(), 2);
    assert_eq!(drawn.lines.iter().filter(|line| line.2 == 4.0).count(), 4);
    let outline = (None, Some(("#ff0000 0.7".to_string(), 2.0)));
    assert_eq!(drawn.paths, vec![outline; 4]);
    // The width of a stroke alone draws none.
    let mark = json!({"type": "errorbar", "ticks": {"strokeWidth": 2}});
    let drawn = draw(mark, encoding, json!({}));
    assert!(drawn.paths.is_empty() && drawn.lines.iter().all(|line| line.2 == 1.0));
}

#[test]
fn encodings_win_over_parts_and_parts_over_the_mark() {
    let mark = |opacity: Value| {
        json!({
            "type": "errorbar", "color": "blue", "opacity": opacity,
            "rule": {"color": "red", "opacity": 0.6}, "ticks": true
        })
    };
    let (rule, ticks) = bar(mark(json!(0.5)), category(), json!({}));
    assert_eq!(look(&rule), ("#ff0000", 0.6, 1.0));
    assert_eq!(look(&ticks), ("#0000ff", 0.5, 1.0));
    let encoding = json!({
        "x": category(), "y": number("v"),
        "color": {"value": "#00ff00"}, "opacity": {"value": 0.4}
    });
    for line in draw(mark(json!(0.5)), encoding, json!({})).lines {
        assert_eq!(look(&line), ("#00ff00", 0.4, 1.0));
    }
}

#[test]
fn the_color_of_the_mark_wins_over_the_configuration_of_parts() {
    let config = json!({"errorbar": {
        "rule": {"color": "red", "opacity": 0.5},
        "ticks": {"thickness": 4, "opacity": 0.2, "color": "red"}
    }});
    let mark = json!({
        "type": "errorbar", "ticks": {"color": "green"}, "rule": true, "color": "blue"
    });
    let (rule, ticks) = bar(mark, category(), config.clone());
    assert_eq!(look(&rule), ("#0000ff", 0.5, 1.0));
    assert_eq!(look(&ticks), ("#008000", 0.2, 4.0));
    // Also for a part that only the configuration names.
    let mark = json!({"type": "errorbar", "ticks": true, "opacity": 0.8});
    let (rule, ticks) = bar(mark, category(), config);
    assert_eq!(look(&rule), ("#ff0000", 0.8, 1.0));
    assert_eq!(look(&ticks), ("#ff0000", 0.8, 4.0));
}

#[test]
fn bands_have_wide_borders_and_an_outline_only_by_stroke() {
    let encoding = json!({"x": category(), "y": number("v")});
    let paths = |mark: Value| draw(mark, encoding.clone(), json!({})).paths;
    let fill = |look: &str| (Some(look.to_string()), None);
    let stroke = |look: &str, width: f64| (None, Some((look.to_string(), width)));
    assert_eq!(paths(json!("errorband")), [fill("#4c78a8 0.3")]);
    let bordered = json!({"type": "errorband", "borders": true});
    let border = stroke("#4c78a8 1", 2.0);
    assert_eq!(
        paths(bordered),
        [fill("#4c78a8 0.3"), border.clone(), border]
    );
    let faint = json!({"type": "errorband", "opacity": 0.5});
    assert_eq!(paths(faint), [fill("#4c78a8 0.5")]);
    let colored = json!({"type": "errorband", "band": {"color": "red"}});
    assert_eq!(paths(colored), [fill("#ff0000 0.3")]);
    let outlined = json!({"type": "errorband", "band": {"stroke": "red"}});
    let outline = stroke("#ff0000 0.3", 1.0);
    assert_eq!(paths(outlined), [fill("#4c78a8 0.3"), outline]);
}

#[test]
fn the_borders_of_a_lone_band_are_black_rules() {
    let mark = json!({"type": "errorband", "borders": true});
    let paths = draw(mark, json!({"y": number("v")}), json!({})).paths;
    let border = (None, Some(("#000000 1".to_string(), 1.0)));
    assert_eq!(paths[1..], [border.clone(), border]);
}
