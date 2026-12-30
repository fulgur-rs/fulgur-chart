//! What `encoding.<x|y>.axis` draws, in single views and in layers. The expected pixels are
//! those of the images Vega-Lite 6.5.0 / Vega 6 render for the same specs, with the widths of
//! our font.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout::build_scene_checked;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::text::TextMeasurer;

const DATA: &str = r#""data":{"values":[
    {"a":"Ant","b":28,"t":"2020-01-01"},{"a":"Bee","b":55,"t":"2020-04-01"},
    {"a":"Cat","b":43,"t":"2020-08-15"},{"a":"Dog","b":91,"t":"2021-01-01"}]}"#;

fn scene(members: &str) -> Scene {
    let spec = vegalite::parse(&format!("{{{members}}}"), true)
        .unwrap_or_else(|error| panic!("{members}: {error}"));
    build_scene_checked(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap()).unwrap()
}

/// A single view with the given axes.
fn unit(mark: &str, x: &str, y: &str) -> Scene {
    scene(&format!(
        r#"{DATA},"mark":"{mark}","encoding":{{
        "x":{{"field":"a","type":"nominal","axis":{x}}},
        "y":{{"field":"b","type":"quantitative","axis":{y}}}}}"#
    ))
}

/// A line over bars with the given y axes.
fn layered(bar: &str, line: &str, resolve: &str) -> Scene {
    let layer = |mark: &str, axis: &str| {
        format!(
            r#"{{"mark":"{mark}","encoding":{{"x":{{"field":"a","type":"nominal"}},
            "y":{{"field":"b","type":"quantitative","axis":{axis}}}}}}}"#
        )
    };
    scene(&format!(
        r#"{DATA},"layer":[{},{}],"resolve":{resolve}"#,
        layer("bar", bar),
        layer("line", line)
    ))
}

/// Texts as (content, x, y, degrees) and lines as (x1, y1, x2, y2) on the image.
#[derive(Default)]
struct Drawn {
    texts: Vec<(String, f64, f64, f64)>,
    lines: Vec<(f64, f64, f64, f64)>,
}

impl Drawn {
    fn of(scene: &Scene) -> Self {
        let mut drawn = Self::default();
        drawn.add(&scene.items, (0.0, 0.0));
        drawn
    }

    fn add(&mut self, items: &[Prim], (dx, dy): (f64, f64)) {
        for item in items {
            match item {
                Prim::Group {
                    translate_x,
                    translate_y,
                    children,
                    ..
                } => self.add(children, (dx + translate_x, dy + translate_y)),
                Prim::Text {
                    x,
                    y,
                    content,
                    rotate_deg,
                    ..
                } => {
                    let angle = rotate_deg.unwrap_or(0.0);
                    self.texts.push((content.clone(), x + dx, y + dy, angle));
                }
                Prim::StyledText(text) => {
                    let angle = text.rotate_deg.unwrap_or(0.0);
                    let content = text.content.clone();
                    self.texts.push((content, text.x + dx, text.y + dy, angle));
                }
                Prim::Line { x1, y1, x2, y2, .. } => {
                    self.lines.push((x1 + dx, y1 + dy, x2 + dx, y2 + dy));
                }
                _ => {}
            }
        }
    }

    #[track_caller]
    fn has(&self, content: &str, x: f64, y: f64, angle: f64) {
        assert!(
            self.texts.iter().any(|text| text.0 == content
                && (text.1 - x).abs() < 0.02
                && (text.2 - y).abs() < 0.02
                && (text.3 - angle).rem_euclid(360.0) < 1e-6),
            "{content} at {x}, {y}, {angle}: {:?}",
            self.texts
        );
    }

    fn count(&self, content: &str) -> usize {
        self.texts.iter().filter(|text| text.0 == content).count()
    }
}

#[test]
fn labels_turn_and_axes_change_sides() {
    let turned = unit("bar", r#"{"labelAngle":45}"#, "{}");
    assert_eq!((turned.width, turned.height), (132.0, 358.0));
    let drawn = Drawn::of(&turned);
    drawn.has("Ant", 48.34, 323.16, 45.0);
    drawn.has("a", 84.5, 350.71, 0.0);
    drawn.has("90", 37.5, 43.5, 0.0);

    let opposite = unit(
        "bar",
        r#"{"orient":"top","labelAngle":45}"#,
        r#"{"orient":"right","labelAngle":45}"#,
    );
    assert_eq!((opposite.width, opposite.height), (130.0, 361.0));
    let drawn = Drawn::of(&opposite);
    drawn.has("Ant", 18.41, 40.09, 45.0);
    drawn.has("a", 47.5, 15.29, 0.0);
    drawn.has("90", 92.38, 80.62, 45.0);
    drawn.has("b", 115.8, 198.5, 90.0);
}

#[test]
fn a_disabled_axis_draws_nothing() {
    for mark in ["bar", "line", "point", "tick", "boxplot"] {
        let scene = unit(mark, "null", "null");
        let drawn = Drawn::of(&scene);
        assert_eq!(drawn.texts, [], "{mark}");
        // 5 px of padding on each side of the view.
        assert_eq!(scene.height, 310.0, "{mark}");
        assert_eq!(scene.width, 90.0, "{mark}");
    }
}

#[test]
fn ticks_can_mark_the_ends_of_the_bands() {
    let drawn = Drawn::of(&unit("bar", r#"{"tickBand":"extent"}"#, "{}"));
    let ticks: Vec<f64> = drawn
        .lines
        .iter()
        .filter(|(x1, y1, x2, y2)| x1 == x2 && (*y1, *y2) == (310.5, 315.5))
        .map(|line| line.0)
        .collect();
    assert_eq!(ticks, [45.5, 63.5, 83.5, 103.5, 123.5]);
    drawn.has("Ant", 57.5, 317.5, -90.0);
}

#[test]
fn layers_merge_the_properties_of_a_shared_axis() {
    // The first layer that sets a property wins.
    let scene = layered(
        r#"{"grid":false,"title":"One"}"#,
        r#"{"grid":true,"ticks":false,"title":"Two","tickCount":3}"#,
        "{}",
    );
    assert_eq!((scene.width, scene.height), (125.0, 356.0));
    let drawn = Drawn::of(&scene);
    drawn.has("100", 37.5, 13.5, 0.0);
    drawn.has("50", 37.5, 163.5, 0.0);
    assert_eq!(drawn.count("20"), 0);
    // `ticks: false` leaves no tick marks and `grid: false` no grid lines: only the axis lines
    // and the tick marks of x.
    let level = |line: &&(f64, f64, f64, f64)| line.1 == line.3;
    assert_eq!(drawn.lines.iter().filter(level).count(), 1);

    // Turning the axis off is one of these properties.
    let half = Drawn::of(&layered("null", "{}", "{}"));
    let whole = Drawn::of(&layered("null", "null", "{}"));
    assert_eq!((half.count("90"), whole.count("90")), (0, 0));
}

#[test]
fn independent_axes_of_layers_have_their_own_sides() {
    let independent = r#"{"scale":{"y":"independent"}}"#;
    let swapped = layered(r#"{"orient":"right"}"#, "{}", independent);
    assert_eq!((swapped.width, swapped.height), (168.0, 356.0));
    let drawn = Drawn::of(&swapped);
    drawn.has("90", 131.5, 43.5, 0.0);
    drawn.has("90", 37.5, 43.5, 0.0);
    drawn.has("b", 154.14, 160.5, 90.0);

    let one = layered("null", "{}", independent);
    assert_eq!((one.width, one.height), (130.0, 356.0));
    let drawn = Drawn::of(&one);
    assert_eq!(drawn.count("90"), 1);
    drawn.has("90", 37.5, 43.5, 0.0);
}

#[test]
fn legends_stand_beyond_the_axes_on_their_side() {
    let with_legend = |orient: &str| {
        scene(&format!(
            r#""mark":"point","width":80,"height":100,
            "data":{{"values":[{{"k":"a","v":1000}},{{"k":"b","v":4000}}]}},"encoding":{{
            "x":{{"field":"v","type":"quantitative"}},"y":{{"field":"v","type":"quantitative"}},
            "color":{{"field":"k","type":"nominal","legend":{{"orient":"{orient}"}}}}}}"#
        ))
    };
    let bottom = with_legend("bottom");
    assert_eq!((bottom.width, bottom.height), (144.0, 197.0));
    let drawn = Drawn::of(&bottom);
    drawn.has("a", 68.0, 187.0, 0.0);
    drawn.has("0", 52.5, 127.5, 0.0);

    let left = with_legend("left");
    assert_eq!((left.width, left.height), (185.0, 149.0));
    let drawn = Drawn::of(&left);
    drawn.has("a", 21.0, 37.0, 0.0);
    drawn.has("0", 93.5, 127.5, 0.0);
}

/// A value for every property of an axis.
const EVERY_PROPERTY: &str = r##"{
    "aria":false,"bandPosition":0.5,"description":"d","domain":true,"domainColor":"red",
    "domainDash":[2,1],"domainOpacity":0.5,"domainWidth":2,"format":"d","formatType":"number",
    "grid":true,"gridColor":"#ccc","gridDash":[1],"gridOpacity":0.5,"gridWidth":0.5,
    "labelAlign":"right","labelAngle":-30,"labelBaseline":"middle","labelBound":2,
    "labelColor":"blue","labelFlush":true,"labelFlushOffset":1,"labelFont":"serif",
    "labelFontSize":9,"labelFontStyle":"italic","labelFontWeight":"bold","labelLimit":50,
    "labelOffset":1,"labelOpacity":0.9,"labelOverlap":"greedy","labelPadding":3,
    "labelSeparation":1,"labels":true,"maxExtent":60,"minExtent":10,"offset":4,"orient":"right","position":1,
    "tickBand":"center","tickColor":"green","tickCount":4,"tickDash":[1,1],"tickMinStep":2,
    "tickOffset":1,"tickOpacity":0.8,"tickSize":7,"tickWidth":2,"ticks":true,"title":"T",
    "titleAlign":"left","titleAnchor":"start","titleAngle":0,"titleBaseline":"top",
    "titleColor":"#333","titleFont":"serif","titleFontSize":13,"titleFontStyle":"italic",
    "titleFontWeight":600,"titleLimit":80,"titleOpacity":0.7,"titlePadding":6,"titleX":3,
    "titleY":-4,"values":[20,40],"zindex":1}"##;

/// The renderer and the published schema take the same properties on every mark.
#[test]
fn every_mark_takes_every_property_in_the_renderer_and_the_schema() {
    let every: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(EVERY_PROPERTY).unwrap();
    let schema = serde_json::to_value(schemars::schema_for!(VegaLiteSpec)).unwrap();
    let published = schema["$defs"]["VlPositionAxis"]["properties"]
        .as_object()
        .unwrap();
    let missing = |key: &&String| !every.contains_key(*key);
    assert_eq!(published.keys().find(missing), None);
    assert_eq!(published.len(), every.len());

    let text = r#","text":{"field":"a"}"#;
    for (mark, more) in [
        ("bar", ""),
        ("line", ""),
        ("area", ""),
        ("trail", ""),
        ("point", ""),
        ("circle", ""),
        ("square", ""),
        ("tick", ""),
        ("rule", ""),
        ("boxplot", ""),
        ("errorbar", ""),
        ("errorband", ""),
        ("text", text),
    ] {
        for axis in [EVERY_PROPERTY, "null"] {
            let spec = format!(
                r#"{{{DATA},"mark":"{mark}","encoding":{{
                "x":{{"field":"a","type":"nominal","axis":{{"labelAngle":10}}}},
                "y":{{"field":"b","type":"quantitative","axis":{axis}}}{more}}}}}"#
            );
            // One sample per category gives error marks no range, which is no matter here.
            vegalite::parse(&spec, true)
                .map(drop)
                .or_else(|error| {
                    if mark.starts_with("error") && !error.contains("axis") {
                        Ok(())
                    } else {
                        Err(error)
                    }
                })
                .unwrap_or_else(|error| panic!("{mark}: {error}"));
            serde_json::from_str::<VegaLiteSpec>(&spec)
                .unwrap_or_else(|error| panic!("{mark} {axis}: {error}"));
        }
    }
}
