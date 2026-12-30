//! Chart.js `ticks.includeBounds`: an explicit `min` / `max` off the tick step is a tick of
//! its own by default, and stays off the tick list with `includeBounds: false`. Expected
//! ticks follow Chart.js 4.6.2 (`generateTicks$1`) on the same specs.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn scene(json: &str) -> Scene {
    let spec = chartjs::parse(json, true).unwrap();
    build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

fn texts(scene: &Scene) -> Vec<String> {
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text { content, .. } => Some(content.clone()),
            _ => None,
        })
        .collect()
}

fn has(scene: &Scene, label: &str) -> bool {
    texts(scene).iter().any(|text| text == label)
}

fn chart(kind: &str, index_axis: &str, scales: &str) -> Scene {
    scene(&format!(
        r#"{{"type":"{kind}","width":800,"height":450,
            "data":{{"labels":["a","b","c","d"],
              "datasets":[{{"label":"A","data":[5,40,80,95]}}]}},
            "options":{{"indexAxis":"{index_axis}","plugins":{{"legend":{{"display":false}}}},
              "scales":{scales}}}}}"#
    ))
}

#[test]
fn vertical_value_axis_drops_off_step_bounds() {
    let scales = |include: bool| {
        format!(r#"{{"y":{{"min":3,"max":97,"ticks":{{"includeBounds":{include}}}}}}}"#)
    };
    for kind in ["line", "bar"] {
        let shown = chart(kind, "x", &scales(true));
        assert!(
            has(&shown, "3") && has(&shown, "97"),
            "{kind}: {:?}",
            texts(&shown)
        );
        let hidden = chart(kind, "x", &scales(false));
        assert!(
            !has(&hidden, "3") && !has(&hidden, "97"),
            "{kind}: {:?}",
            texts(&hidden)
        );
        // Ticks on the step remain.
        assert!(
            has(&hidden, "10") && has(&hidden, "90"),
            "{kind}: {:?}",
            texts(&hidden)
        );
    }
}

#[test]
fn horizontal_bar_value_axis_drops_off_step_bounds() {
    let scene = chart(
        "bar",
        "y",
        r#"{"x":{"min":3,"max":97,"ticks":{"includeBounds":false}}}"#,
    );
    assert!(
        !has(&scene, "3") && !has(&scene, "97"),
        "{:?}",
        texts(&scene)
    );
    assert!(
        has(&scene, "10") && has(&scene, "90"),
        "{:?}",
        texts(&scene)
    );
}

#[test]
fn bounds_on_the_tick_step_stay() {
    // Chart.js only skips a bound that is off the step; one on it is an ordinary tick.
    let scene = chart(
        "line",
        "x",
        r#"{"y":{"min":0,"max":100,"ticks":{"includeBounds":false}}}"#,
    );
    assert!(
        has(&scene, "0") && has(&scene, "100"),
        "{:?}",
        texts(&scene)
    );
}

#[test]
fn scatter_axes_drop_off_step_bounds() {
    let scene = scene(
        r#"{"type":"scatter","width":800,"height":450,
            "data":{"datasets":[{"label":"A","data":[{"x":5,"y":5},{"x":95,"y":95}]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "x":{"min":3,"max":97,"ticks":{"includeBounds":false}},
              "y":{"min":3,"max":97}}}}"#,
    );
    let labels = texts(&scene);
    // x drops its bounds; y keeps them (the default).
    assert_eq!(
        labels.iter().filter(|text| *text == "3").count(),
        1,
        "{labels:?}"
    );
    assert_eq!(
        labels.iter().filter(|text| *text == "97").count(),
        1,
        "{labels:?}"
    );
}

#[test]
fn second_value_axis_drops_off_step_bounds() {
    let scene = scene(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b","c"],"datasets":[
              {"label":"A","data":[1000,2000,4000],"yAxisID":"y"},
              {"label":"B","data":[5,50,95],"yAxisID":"y1"}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y":{"position":"left"},
              "y1":{"position":"right","min":3,"max":97,"ticks":{"includeBounds":false}}}}}"#,
    );
    assert!(
        !has(&scene, "3") && !has(&scene, "97"),
        "{:?}",
        texts(&scene)
    );
    assert!(has(&scene, "90"), "{:?}", texts(&scene));
}

#[test]
fn include_bounds_must_be_a_boolean() {
    let json = r#"{"type":"line","data":{"labels":["a"],"datasets":[{"data":[1]}]},
        "options":{"scales":{"y":{"ticks":{"includeBounds":"no"}}}}}"#;
    assert!(chartjs::parse(json, true).is_err());
}

#[test]
fn decimal_bounds_on_the_step_stay_despite_float_error() {
    // 0.1 * 3 is 0.30000000000000004 in floating point; Chart.js still labels 0.3.
    let scene = scene(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[0.05,0.25]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y":{"min":0,"max":0.3,"ticks":{"stepSize":0.1,"includeBounds":false}}}}}"#,
    );
    assert!(
        has(&scene, "0") && has(&scene, "0.3"),
        "{:?}",
        texts(&scene)
    );
}

#[test]
fn large_decimal_bounds_on_the_step_stay() {
    // Next to 1e6 the float error of a 0.1 step exceeds a share of the step alone.
    let scene = scene(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[1000000.35,1000000.55]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y":{"min":1000000.3,"max":1000000.6,
                "ticks":{"stepSize":0.1,"includeBounds":false}}}}}"#,
    );
    let labels = texts(&scene);
    assert!(
        labels.iter().any(|text| text.ends_with(".30"))
            && labels.iter().any(|text| text.ends_with(".60")),
        "{labels:?}"
    );
}

#[test]
fn a_tick_on_one_bound_does_not_snap_to_the_other() {
    // A step far wider than the range leaves one tick on `min`; it must not move to `max`.
    let scene = scene(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[0.2,0.8]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y":{"min":0,"max":1,"ticks":{"stepSize":1e12,"includeBounds":false}}}}}"#,
    );
    let labels = texts(&scene);
    assert!(has(&scene, "0"), "{labels:?}");
}

#[test]
fn bound_snapping_never_reaches_a_neighbouring_tick() {
    // Next to 1e15 a few ulps exceed the step of 1; every integer tick must survive.
    for include in [true, false] {
        let scene = scene(&format!(
            r#"{{"type":"line","width":800,"height":450,
                "data":{{"labels":["a","b"],
                  "datasets":[{{"label":"A","data":[1000000000000002,1000000000000008]}}]}},
                "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{
                  "y":{{"min":1000000000000000,"max":1000000000000010,
                    "ticks":{{"stepSize":1,"includeBounds":{include}}}}}}}}}}}"#
        ));
        let labels = texts(&scene);
        // Chart.js labels each of them "1E15" (scientific past 1e15).
        let ticks = labels.iter().filter(|text| *text == "1E15").count();
        assert_eq!(ticks, 11, "includeBounds {include}: {labels:?}");
    }
}

#[test]
fn an_off_step_bound_next_to_a_tick_stays_off_the_list() {
    // The integer ticks carry no float error; a `max` 0.0005 short of the next one is off
    // the step, so `includeBounds: false` leaves it out, as Chart.js does.
    let scene = scene(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[1000000000000,1000000000009]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y":{"max":1000000000009.9995,"ticks":{"stepSize":1,"includeBounds":false}}}}}"#,
    );
    let labels = texts(&scene);
    assert!(
        !labels
            .iter()
            .any(|text| text.starts_with("1,000,000,000,010")),
        "{labels:?}"
    );
    assert!(has(&scene, "1,000,000,000,009"), "{labels:?}");
}

#[test]
fn tiny_steps_keep_every_tick() {
    // A step past the decimal-rounding cap must not merge its ticks.
    let scene = scene(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[1e-22,9e-22]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y":{"min":0,"max":1e-21,"ticks":{"stepSize":1e-22,"includeBounds":false}}}}}"#,
    );
    // min, max and the nine steps between them; every label reads "0".
    assert_eq!(y_tick_count(&scene), 11, "{:?}", texts(&scene));
}

fn y_tick_count(scene: &Scene) -> usize {
    scene
        .items
        .iter()
        .filter(|prim| {
            matches!(
                prim,
                Prim::Text {
                    anchor: fulgur_chart::scene::Anchor::End,
                    ..
                }
            )
        })
        .count()
}

#[test]
fn large_bounds_with_many_decimals_end_on_max() {
    // 1000000.12345678901 + 0.1 lands one ulp past the explicit max; Chart.js ends the
    // ticks on max itself when both bounds sit on the step.
    let scene = scene(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[1000000.15,1000000.2]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y":{"min":1000000.12345678901,"max":1000000.22345678901,
                   "ticks":{"stepSize":0.1,"includeBounds":false}}}}}"#,
    );
    assert_eq!(y_tick_count(&scene), 2, "{:?}", texts(&scene));
}

#[test]
fn computed_min_float_error_does_not_drop_an_on_step_max() {
    // The computed min 0.30000000000000004 rounds to 0.3 first (Chart.js spacingFactor), so
    // the tick at 0.6 matches the explicit max instead of passing it.
    let scene = scene(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[0.35,0.55]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y":{"max":0.6,"beginAtZero":false,
                   "ticks":{"stepSize":0.1,"includeBounds":false}}}}}"#,
    );
    for label in ["0.3", "0.4", "0.5", "0.6"] {
        assert!(has(&scene, label), "missing {label}: {:?}", texts(&scene));
    }
}

#[test]
fn computed_max_with_float_error_keeps_its_top_tick() {
    // Data -0.75..-0.35 at step 0.1 gives a computed max of -0.30000000000000004; the
    // rounded top tick -0.3 is that same grid point and Chart.js draws it.
    let scene = scene(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[-0.75,-0.35]}]},
            "options":{"plugins":{"legend":{"display":false}},
              "scales":{"y":{"beginAtZero":false,"ticks":{"stepSize":0.1}}}}}"#,
    );
    for label in ["-0.8", "-0.5", "-0.3"] {
        assert!(has(&scene, label), "missing {label}: {:?}", texts(&scene));
    }
}

#[test]
fn rounded_bounds_do_not_add_a_float_error_interval() {
    // -8.8..-7.8 at step 0.1 is 10.000000000000009 spaces after rounding the bounds; the
    // count is still 10, so maxTicksLimit 11 keeps every tick (Chart.js almostEquals).
    let scene = scene(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[-8.75,-7.85]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y":{"beginAtZero":false,"ticks":{"stepSize":0.1,"maxTicksLimit":11}}}}}"#,
    );
    assert_eq!(y_tick_count(&scene), 11, "{:?}", texts(&scene));
    assert!(
        has(&scene, "-8.70") && has(&scene, "-7.80"),
        "{:?}",
        texts(&scene)
    );
}

#[test]
fn rounding_past_exact_integers_keeps_bounds_in_place() {
    // 1801439850948199 * 10 is past 2^53, so rounding to the step's decimals would move it
    // to 1801439850948199.25: the explicit min tick and the computed min must stay put.
    // A standard notation format keeps the digits Chart.js would print as "1.8E15".
    let hard = scene(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[1801439850948199,1801439850948200]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y":{"min":1801439850948199,"max":1801439850948200,
                   "ticks":{"stepSize":0.1,"includeBounds":false,"format":{"notation":"standard","minimumFractionDigits":0,"maximumFractionDigits":2}}}}}}"#,
    );
    assert!(has(&hard, "1,801,439,850,948,199"), "{:?}", texts(&hard));
    let auto = chartjs::parse(
        r#"{"type":"line","width":800,"height":450,
            "data":{"labels":["a","b"],"datasets":[{"label":"A","data":[1801439850948199,1801439850948200]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{
              "y":{"beginAtZero":false,"ticks":{"stepSize":0.1,"format":{"notation":"standard","minimumFractionDigits":0,"maximumFractionDigits":2}}}}}}"#,
        true,
    )
    .unwrap();
    let auto = build_scene(&auto, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    assert!(has(&auto, "1,801,439,850,948,199"), "{:?}", texts(&auto));
}
