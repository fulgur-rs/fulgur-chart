//! Chart.js `options.aspectRatio` / `options.maintainAspectRatio`.
//!
//! A responsive Chart.js chart sizes its canvas inside its container
//! (`helpers.dom` `getMaximumSize`): the canvas is as wide as the container and
//! `width / aspectRatio` high, and where the container is lower than that, the canvas takes
//! the container height and `floor(height * aspectRatio)` as its width. The spec size and
//! the CLI / bindings `width` / `height` are that container. Sizes below were measured with
//! Chart.js 4.6.2 in a fixed-size `<div>`.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::ChartSpec;
use fulgur_chart::layout::{build_scene, chart_size, override_output_size};
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn chart(kind: &str, options: Value) -> Value {
    let data = match kind {
        "scatter" | "bubble" => json!({"datasets": [{"data": [{"x": 1, "y": 2, "r": 3}]}]}),
        "matrix" => json!({"datasets": [{"data": [{"x": "a", "y": "p", "v": 1}]}]}),
        "treemap" => json!({"datasets": [{"tree": [6, 4, 3]}]}),
        "sankey" => json!({"datasets": [{"data": [{"from": "a", "to": "b", "flow": 1}]}]}),
        "wordCloud" => json!({"labels": ["a", "b"], "datasets": [{"data": [10, 20]}]}),
        "gauge" => json!({"datasets": [{"value": 3, "data": [2, 4, 6]}]}),
        "radialGauge" => json!({"datasets": [{"data": [40]}]}),
        "boxplot" => json!({"labels": ["a"], "datasets": [{"data": [[1, 2, 3, 4, 5]]}]}),
        _ => json!({"labels": ["a", "b"], "datasets": [{"data": [1, 2]}]}),
    };
    json!({"type": kind, "data": data, "options": options})
}

fn parse(spec: &Value, strict: bool) -> ChartSpec {
    chartjs::parse(&spec.to_string(), strict).unwrap_or_else(|error| panic!("{error}\n{spec}"))
}

fn size(spec: &ChartSpec) -> (f64, f64) {
    (spec.width, spec.height)
}

#[test]
fn charts_keep_their_type_aspect_ratio_in_the_default_container() {
    // Doughnut, pie, polarArea and radar override `aspectRatio` to 1; the canvas default
    // gives every other chart 2. The default container is 800×450.
    for kind in [
        "pie",
        "doughnut",
        "polarArea",
        "radar",
        "gauge",
        "radialGauge",
    ] {
        assert_eq!(
            size(&parse(&chart(kind, json!({})), false)),
            (450.0, 450.0),
            "{kind}"
        );
    }
    for kind in [
        "bar", "line", "scatter", "bubble", "matrix", "treemap", "sankey", "boxplot",
    ] {
        assert_eq!(
            size(&parse(&chart(kind, json!({})), false)),
            (800.0, 400.0),
            "{kind}"
        );
    }
    // A word cloud's default container is 500×300. Its plugin turns `maintainAspectRatio`
    // off, so the chart fills it.
    assert_eq!(
        size(&parse(&chart("wordCloud", json!({})), false)),
        (500.0, 300.0)
    );
    assert_eq!(
        size(&parse(
            &chart("wordCloud", json!({"maintainAspectRatio": true})),
            false
        )),
        (500.0, 250.0)
    );
}

#[test]
fn aspect_ratio_sets_the_canvas_ratio() {
    let wide = parse(&chart("bar", json!({"aspectRatio": 3})), true);
    assert_eq!(size(&wide), (800.0, 266.7));
    // Too high for the container: the height is the container's, the width keeps 1:1.
    let square = parse(&chart("bar", json!({"aspectRatio": 1})), true);
    assert_eq!(size(&square), (450.0, 450.0));
    let pie = parse(&chart("pie", json!({"aspectRatio": 2})), true);
    assert_eq!(size(&pie), (800.0, 400.0));
    // 0 keeps no ratio (it is falsy in JS). An explicit null masks the chart type's
    // default, so Chart.js uses the initial 300×150 canvas ratio (pie 800×400, measured).
    let zero = parse(&chart("bar", json!({"aspectRatio": 0})), true);
    assert_eq!(size(&zero), (800.0, 450.0));
    let null = parse(&chart("pie", json!({"aspectRatio": null})), true);
    assert_eq!(size(&null), (800.0, 400.0));
    let omitted = parse(&chart("pie", json!({})), true);
    assert_eq!(size(&omitted), (450.0, 450.0));
    let bar_null = parse(&chart("bar", json!({"aspectRatio": null})), true);
    assert_eq!(size(&bar_null), (800.0, 400.0));
}

#[test]
fn maintain_aspect_ratio_false_fills_the_container() {
    for kind in ["bar", "pie", "matrix", "sankey"] {
        let spec = parse(&chart(kind, json!({"maintainAspectRatio": false})), true);
        assert_eq!(size(&spec), (800.0, 450.0), "{kind}");
        // The ratio is not kept, whatever it is.
        let spec = parse(
            &chart(
                kind,
                json!({"maintainAspectRatio": false, "aspectRatio": 4}),
            ),
            true,
        );
        assert_eq!(size(&spec), (800.0, 450.0), "{kind}");
    }
}

#[test]
fn the_spec_size_is_the_container() {
    let mut spec = chart("bar", json!({}));
    spec["width"] = json!(640);
    spec["height"] = json!(240);
    // 640 / 2 = 320 is higher than the container: 240 high and 480 wide.
    assert_eq!(size(&parse(&spec, true)), (480.0, 240.0));
}

#[test]
fn size_overrides_resize_the_container() {
    let spec = parse(&chart("bar", json!({})), false);
    let mut wide = spec.clone();
    override_output_size(&mut wide, Some(1200.0), None);
    // A 1200×450 container: 900 is the widest 2:1 canvas 450 high.
    assert_eq!(size(&wide), (900.0, 450.0));
    let mut tall = spec.clone();
    override_output_size(&mut tall, None, Some(1000.0));
    assert_eq!(size(&tall), (800.0, 400.0));
    let mut both = spec.clone();
    override_output_size(&mut both, Some(600.0), Some(600.0));
    assert_eq!(size(&both), (600.0, 300.0));
    // A later override keeps the side it leaves out from the container, not the canvas.
    override_output_size(&mut both, Some(2000.0), None);
    assert_eq!(size(&both), (1200.0, 600.0));

    let mut fill = parse(&chart("bar", json!({"maintainAspectRatio": false})), false);
    override_output_size(&mut fill, Some(1200.0), None);
    assert_eq!(size(&fill), (1200.0, 450.0));
}

#[test]
fn the_requested_size_must_be_in_range() {
    use fulgur_chart::guard::{InputLimits, validate_spec};
    let limits = InputLimits::default();
    // The fitted canvas (900×450) is fine, but the requested container is not.
    let mut huge = parse(&chart("bar", json!({})), false);
    override_output_size(&mut huge, Some(40_000.0), None);
    assert_eq!(size(&huge), (900.0, 450.0));
    let error = validate_spec(&huge, &limits).unwrap_err();
    assert!(error.contains("width 40000"), "{error}");
    let mut tiny = parse(&chart("bar", json!({})), false);
    override_output_size(&mut tiny, None, Some(0.5));
    assert!(validate_spec(&tiny, &limits).is_err());
    let mut fine = parse(&chart("bar", json!({})), false);
    override_output_size(&mut fine, Some(1200.0), None);
    validate_spec(&fine, &limits).unwrap();
}

#[test]
fn the_scene_is_the_fitted_canvas() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for (kind, expected) in [("bar", (800.0, 400.0)), ("pie", (450.0, 450.0))] {
        let spec = parse(&chart(kind, json!({})), false);
        let scene = build_scene(&spec, &measurer);
        assert_eq!((scene.width, scene.height), expected, "{kind}");
        let natural = chart_size(&spec, &measurer);
        assert_eq!((natural.width, natural.height), expected, "{kind}");
    }
    // Padding lies inside the fitted canvas.
    let spec = parse(&chart("bar", json!({"layout": {"padding": 20}})), false);
    let scene = build_scene(&spec, &measurer);
    assert_eq!((scene.width, scene.height), (800.0, 400.0));
}

#[test]
fn strict_mode_types_the_options() {
    for kind in [
        "bar",
        "pie",
        "matrix",
        "treemap",
        "sankey",
        "wordCloud",
        "gauge",
    ] {
        parse(
            &chart(
                kind,
                json!({"aspectRatio": 1.5, "maintainAspectRatio": true}),
            ),
            true,
        );
    }
    for options in [
        json!({"aspectRatio": "2"}),
        json!({"aspectRatio": true}),
        json!({"maintainAspectRatio": 1}),
        json!({"maintainAspectRatio": "false"}),
    ] {
        let spec = chart("bar", options);
        assert!(chartjs::parse(&spec.to_string(), true).is_err(), "{spec}");
        // Outside strict mode an unreadable ratio keeps the default.
        assert!(chartjs::parse(&spec.to_string(), false).is_ok(), "{spec}");
    }
}

#[test]
fn lenient_mode_reads_maintain_aspect_ratio_as_js_truthiness() {
    for (value, expected) in [
        (json!(null), (800.0, 450.0)),
        (json!(0), (800.0, 450.0)),
        (json!(""), (800.0, 450.0)),
        (json!(1), (800.0, 400.0)),
        (json!("no"), (800.0, 400.0)),
    ] {
        let spec = parse(&chart("bar", json!({"maintainAspectRatio": value})), false);
        assert_eq!(size(&spec), expected, "{value}");
    }
}

#[test]
fn the_schema_accepts_the_options() {
    for kind in ["bar", "line", "pie", "radar", "matrix", "treemap", "sankey"] {
        let spec = chart(
            kind,
            json!({"aspectRatio": 1.5, "maintainAspectRatio": false}),
        );
        assert!(
            serde_json::from_value::<fulgur_chart::schema::ChartJsSpec>(spec.clone()).is_ok(),
            "{spec}"
        );
    }
    let bad = chart("bar", json!({"maintainAspectRatio": "no"}));
    assert!(serde_json::from_value::<fulgur_chart::schema::ChartJsSpec>(bad).is_err());
}

#[test]
fn an_override_keeps_a_titled_plot_area_chart_inside_its_container() {
    // A plot-area size (as the model API sets) becomes a canvas size once the container
    // is overridden, so a title stays inside the requested container.
    let mut spec = parse(
        &chart(
            "bar",
            json!({"plugins": {"title": {"display": true, "text": "T"}}}),
        ),
        false,
    );
    spec.size_mode = fulgur_chart::ir::SizeMode::PlotArea;
    override_output_size(&mut spec, Some(1200.0), Some(450.0));
    assert_eq!(spec.size_mode, fulgur_chart::ir::SizeMode::Canvas);
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    assert_eq!((scene.width, scene.height), (900.0, 450.0));
}

// `responsive: false` keeps the canvas at the size `initCanvas` gives the element (measured
// with Chart.js 4.6.2): the top-level `width` / `height` are the canvas attributes, a
// missing width is 300 and a missing height `width / (aspectRatio || 2)`, truncated, with
// the chart type's ratio. The container and `maintainAspectRatio` play no part.
#[test]
fn responsive_false_keeps_the_canvas_attribute_size() {
    let with_size = |mut spec: Value, width: Option<f64>, height: Option<f64>| {
        if let Some(width) = width {
            spec["width"] = json!(width);
        }
        if let Some(height) = height {
            spec["height"] = json!(height);
        }
        spec
    };
    for (kind, options, width, height, expected) in [
        ("line", json!({}), None, None, (300.0, 150.0)),
        ("pie", json!({}), None, None, (300.0, 300.0)),
        (
            "pie",
            json!({"maintainAspectRatio": false}),
            None,
            None,
            (300.0, 300.0),
        ),
        (
            "line",
            json!({"aspectRatio": 3}),
            None,
            None,
            (300.0, 100.0),
        ),
        (
            "line",
            json!({"aspectRatio": 1.2}),
            None,
            None,
            (300.0, 250.0),
        ),
        (
            "line",
            json!({"aspectRatio": 0}),
            None,
            None,
            (300.0, 150.0),
        ),
        (
            "line",
            json!({"aspectRatio": 3}),
            Some(800.0),
            None,
            (800.0, 266.0),
        ),
        ("line", json!({}), Some(640.0), Some(480.0), (640.0, 480.0)),
        ("radar", json!({}), None, Some(120.0), (300.0, 120.0)),
        (
            "pie",
            json!({"aspectRatio": null}),
            None,
            None,
            (300.0, 150.0),
        ),
        ("matrix", json!({}), None, None, (300.0, 150.0)),
        ("treemap", json!({}), Some(500.0), None, (500.0, 250.0)),
        ("gauge", json!({}), None, None, (300.0, 300.0)),
    ] {
        let mut options = options;
        options["responsive"] = json!(false);
        let spec = with_size(chart(kind, options), width, height);
        assert_eq!(size(&parse(&spec, false)), expected, "{spec}");
        assert_eq!(size(&parse(&spec, true)), expected, "{spec}");
    }
    // JS truthiness outside strict mode; strict mode takes a boolean.
    for (value, expected) in [
        (json!(null), (300.0, 150.0)),
        (json!(0), (300.0, 150.0)),
        (json!(1), (800.0, 400.0)),
        (json!(true), (800.0, 400.0)),
    ] {
        let spec = chart("line", json!({"responsive": value}));
        assert_eq!(size(&parse(&spec, false)), expected, "{value}");
    }
    let spec = chart("line", json!({"responsive": "no"}));
    assert!(chartjs::parse(&spec.to_string(), true).is_err());
    let spec = chart("bar", json!({"responsive": false}));
    assert!(serde_json::from_value::<fulgur_chart::schema::ChartJsSpec>(spec).is_ok());
}

// Outside strict mode `aspectRatio` is used as JS uses it (checked with Chart.js 4.6.2): a
// falsy value keeps no ratio, the division coerces like `Number()`, and a truthy value that
// is no number leaves a NaN height that Chart.js replaces with half the width.
#[test]
fn lenient_mode_coerces_aspect_ratio_like_js() {
    let sized = |ratio: Value| size(&parse(&chart("line", json!({"aspectRatio": ratio})), false));
    for (value, same_as) in [
        (json!("3"), json!(3)),
        (json!(" 2 "), json!(2)),
        (json!("\u{feff}\t3\u{2028}"), json!(3)),
        (json!("\u{85}3"), json!("abc")),
        (json!("0x3"), json!(3)),
        (json!(true), json!(1)),
        (json!([4]), json!(4)),
        (json!(["1.5"]), json!(1.5)),
        (json!([[4]]), json!(4)),
        (json!([null]), json!(0)),
        (json!("-2"), json!(-2)),
        (json!("abc"), json!(2)),
        (json!(false), json!(0)),
        (json!(""), json!(0)),
    ] {
        assert_eq!(sized(value.clone()), sized(same_as), "{value}");
    }
    assert_eq!(sized(json!(false)), (800.0, 450.0));
    // The canvas of a chart that is not responsive divides the same way.
    let unresponsive = |ratio: Value| {
        size(&parse(
            &chart("line", json!({"aspectRatio": ratio, "responsive": false})),
            false,
        ))
    };
    assert_eq!(unresponsive(json!("3")), (300.0, 100.0));
    assert_eq!(unresponsive(json!("")), (300.0, 150.0));
    // `300 / -2` set as the canvas height wraps past 2^31 - 1, so the element keeps 150.
    assert_eq!(unresponsive(json!("-2")), (300.0, 150.0));
    assert_eq!(unresponsive(json!(-2)), (300.0, 150.0));
    let tiny = unresponsive(json!(-1000));
    assert_eq!(tiny, (300.0, 0.0));
    assert!(tiny.1.is_sign_positive());
}
