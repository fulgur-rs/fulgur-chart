//! `autosize` and `"container"` sizes of Vega-Lite unit views. The image sizes, and what
//! the view loses to the surroundings, are those of Vega-Lite 6.5.0 / Vega 6.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout::{chart_size, override_output_size};
use fulgur_chart::model::build_model;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

/// The spec of three bars with the members of `extra`. The widest y label is `300`,
/// however many ticks the height leaves.
fn bars(extra: Value) -> Value {
    let mut spec = json!({
        "data": {"values": [{"a": "x", "v": 100}, {"a": "y", "v": 200}, {"a": "z", "v": 300}]},
        "mark": "bar",
        "encoding": {
            "x": {"field": "a", "type": "nominal"},
            "y": {"field": "v", "type": "quantitative"}
        }
    });
    for (key, value) in extra.as_object().unwrap() {
        spec[key] = value.clone();
    }
    spec
}

fn square(autosize: Value) -> Value {
    bars(json!({"width": 200, "height": 200, "autosize": autosize}))
}

/// `(image, view)` sizes. The model does not place the view of every mark; it is empty then.
fn sizes(spec: &Value) -> ((f64, f64), (f64, f64)) {
    let spec = vegalite::parse(&spec.to_string(), true).unwrap_or_else(|e| panic!("{spec}: {e}"));
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let size = chart_size(&spec, &m);
    let area = build_model(&spec, &m)
        .geometry
        .map_or((0.0, 0.0), |geometry| {
            (geometry.plot_area.w, geometry.plot_area.h)
        });
    let round = |value: f64| (value * 1e3).round() / 1e3;
    (
        (round(size.width), round(size.height)),
        (round(area.0 * size.width), round(area.1 * size.height)),
    )
}

/// What the axes take beside the view, without padding.
fn surroundings() -> (f64, f64) {
    let ((width, height), view) = sizes(&square(Value::Null));
    assert_eq!(view, (200.0, 200.0));
    let around = (width - 210.0, height - 210.0);
    assert!(around.0 > 0.0 && around.1 > 0.0, "{around:?}");
    around
}

#[test]
fn fit_shrinks_the_view_into_the_given_size() {
    let (x, y) = surroundings();
    for (autosize, image, view) in [
        (json!("fit"), (210.0, 210.0), (200.0 - x, 200.0 - y)),
        (
            json!({"type": "fit", "contains": "padding"}),
            (200.0, 200.0),
            (190.0 - x, 190.0 - y),
        ),
        (
            json!({"type": "fit", "resize": true}),
            (210.0, 210.0),
            (200.0 - x, 200.0 - y),
        ),
        (json!("fit-x"), (210.0, 210.0 + y), (200.0 - x, 200.0)),
        (
            json!({"type": "fit-y", "contains": "padding"}),
            (210.0 + x, 200.0),
            (200.0, 190.0 - y),
        ),
        (
            json!({"type": "pad", "contains": "padding"}),
            (210.0 + x, 210.0 + y),
            (200.0, 200.0),
        ),
    ] {
        assert_eq!(
            sizes(&square(autosize.clone())),
            (image, view),
            "{autosize}"
        );
    }
}

#[test]
fn none_makes_no_room_around_the_view() {
    assert_eq!(
        sizes(&square(json!("none"))),
        ((210.0, 210.0), (200.0, 200.0))
    );
    assert_eq!(
        sizes(&square(json!({"type": "none", "contains": "padding"}))),
        ((200.0, 200.0), (190.0, 190.0))
    );
}

#[test]
fn a_stepped_side_is_not_fitted() {
    let (x, y) = surroundings();
    let ((width, height), view) = sizes(&bars(json!({"autosize": "fit"})));
    assert_eq!((width, height), (70.0 + x, 310.0));
    assert_eq!(view, (60.0, 300.0 - y));
    // Fitting only the stepped side fits the other one instead.
    let ((_, height), _) = sizes(&bars(json!({"autosize": "fit-x"})));
    assert_eq!(height, 310.0);
}

#[test]
fn a_container_fits_the_default_size() {
    let (x, y) = surroundings();
    let container = |extra: Value| {
        let mut spec = bars(json!({"width": "container", "height": 200}));
        for (key, value) in extra.as_object().unwrap() {
            spec[key] = value.clone();
        }
        sizes(&spec)
    };
    assert_eq!(
        container(json!({})),
        ((300.0, 210.0 + y), (290.0 - x, 200.0))
    );
    assert_eq!(
        container(json!({"height": "container"})),
        ((300.0, 300.0), (290.0 - x, 290.0 - y))
    );
    assert_eq!(
        container(json!({"autosize": "pad"})),
        ((310.0 + x, 210.0 + y), (300.0, 200.0))
    );
    assert_eq!(
        container(json!({"autosize": "fit"})),
        ((300.0, 200.0), (290.0 - x, 190.0 - y))
    );
    // A container is sized like a continuous side, even with categories along it.
    assert_eq!(
        container(json!({"config": {"view": {"continuousWidth": 150, "discreteWidth": 70}}})),
        ((150.0, 210.0 + y), (140.0 - x, 200.0))
    );
}

#[test]
fn config_autosize_is_the_default() {
    let mut spec = square(Value::Null);
    spec["config"] = json!({"autosize": "fit"});
    assert_eq!(sizes(&spec).0, (210.0, 210.0));
    // Each part of it stands until the spec sets that part.
    spec["config"] = json!({"autosize": {"type": "none", "contains": "padding"}});
    spec["autosize"] = json!({"type": "fit"});
    assert_eq!(sizes(&spec).0, (200.0, 200.0));
}

#[test]
fn every_mark_fits() {
    let point = json!({"field": "v", "type": "quantitative"});
    for mark in ["line", "area", "point", "tick", "rule", "trail", "text"] {
        let mut spec = square(json!("fit"));
        spec["mark"] = json!(mark);
        if mark == "text" {
            spec["encoding"]["text"] = point.clone();
        }
        let (image, view) = sizes(&spec);
        assert_eq!(image, (210.0, 210.0), "{mark}");
        assert!(view.0 < 200.0 && view.1 <= 200.0, "{mark}: {view:?}");
    }
    // A pie, alone and with labels.
    let arc = json!({"mark": "arc", "encoding": {
        "theta": point, "color": {"field": "a", "type": "nominal"}}});
    let mut alone = square(json!("fit"));
    alone["mark"] = arc["mark"].clone();
    alone["encoding"] = arc["encoding"].clone();
    let mut labelled = alone.clone();
    labelled.as_object_mut().unwrap().remove("mark");
    labelled["layer"] = json!([
        {"mark": "arc"},
        {"mark": {"type": "text", "radius": 50}, "encoding": {"text": point}}
    ]);
    labelled["config"] = json!({"padding": 10});
    assert_eq!(sizes(&alone).0, (210.0, 210.0));
    assert_eq!(sizes(&labelled).0, (220.0, 220.0));
}

#[test]
fn an_output_size_wins_over_autosize() {
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for autosize in ["fit", "none", "pad"] {
        let mut spec = vegalite::parse(&square(json!(autosize)).to_string(), true).unwrap();
        override_output_size(&mut spec, Some(400.0), None);
        let natural = if autosize == "pad" {
            210.0 + surroundings().1
        } else {
            210.0
        };
        let size = chart_size(&spec, &m);
        assert_eq!((size.width, size.height), (400.0, natural), "{autosize}");
    }
}

#[test]
fn invalid_autosizes_are_rejected() {
    for autosize in [
        json!("grow"),
        json!(5),
        json!({"type": "fill"}),
        json!({"contains": "axes"}),
        json!({"resize": 1}),
        json!({"fit": true}),
    ] {
        let error = vegalite::parse(&square(autosize.clone()).to_string(), true).unwrap_err();
        assert!(error.starts_with("autosize"), "{autosize}: {error}");
    }
}

/// The published schema takes the size members of `config` on marks without other config.
#[test]
fn typed_schema_accepts_size_config_on_a_bar() {
    for config in [
        serde_json::json!({"autosize": "fit"}),
        serde_json::json!({"view": {"continuousHeight": 100}}),
    ] {
        let json = serde_json::json!({
            "mark": "bar",
            "data": {"values": [{"x": "A", "y": 1}]},
            "encoding": {
                "x": {"field": "x", "type": "nominal"},
                "y": {"field": "y", "type": "quantitative"}
            },
            "config": config
        })
        .to_string();
        fulgur_chart::frontend::vegalite::parse(&json, true).unwrap();
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json).unwrap();
    }
}

#[test]
fn a_side_that_is_not_fitted_grows_with_its_title() {
    let title = "a title that is a good deal longer than the view it stands above";
    let titled = |autosize: &str| {
        sizes(&bars(json!({
            "width": 200, "height": 200, "autosize": autosize, "title": title
        })))
    };
    let (natural, _) = titled("pad");
    let (image, view) = titled("fit-y");
    assert!(natural.0 > 300.0, "{natural:?}");
    assert_eq!(image, (natural.0, 210.0));
    assert_eq!(view.0, 200.0);
}

#[test]
fn ticks_follow_the_fitted_view() {
    // Vega asks for ceil(height / 40) ticks: 60 px gives two steps, the 40 px or less that
    // are left of it only one.
    let ticks = |mark: &str, height: u32, autosize: Value| {
        let mut spec = bars(json!({"width": 200, "height": height, "autosize": autosize}));
        spec["mark"] = json!(mark);
        spec["data"]["values"] = json!([{"a": "x", "v": 0}, {"a": "y", "v": 10}]);
        let spec = vegalite::parse(&spec.to_string(), true).unwrap();
        let svg = fulgur_chart::render::render_chart(&spec);
        ["0", "5", "10"].map(|label| svg.contains(&format!(">{label}</text>")))
    };
    for mark in ["line", "area", "trail", "bar", "point"] {
        assert_eq!(ticks(mark, 60, json!("pad")), [true, true, true], "{mark}");
        assert_eq!(ticks(mark, 60, json!("fit")), [true, false, true], "{mark}");
        assert_eq!(
            ticks(mark, 60, json!("fit-y")),
            [true, false, true],
            "{mark}"
        );
        // The padding leaves 35 px of the 45.
        let fixed = json!({"type": "none", "contains": "padding"});
        assert_eq!(ticks(mark, 45, json!("none")), [true, true, true], "{mark}");
        assert_eq!(ticks(mark, 45, fixed), [true, false, true], "{mark}");
    }
}

#[test]
fn a_container_in_a_composition_has_the_default_size() {
    fn view(width: Value) -> Value {
        bars(json!({"width": width, "height": 100}))
    }
    fn layer(width: Value) -> Value {
        json!({"width": width, "layer": [view(Value::Null)]})
    }
    let size = |operator: &str, child: Value| {
        let mut spec = json!({});
        spec[operator] = json!([child]);
        sizes(&spec).0
    };
    for operator in ["layer", "hconcat", "vconcat"] {
        for child in [view, layer] as [fn(Value) -> Value; 2] {
            assert_eq!(
                size(operator, child(json!("container"))),
                size(operator, child(json!(300))),
                "{operator}"
            );
        }
        let error = vegalite::parse(&json!({operator: [view(json!("full"))]}).to_string(), true);
        assert!(error.unwrap_err().contains("width"));
    }
    // The typed schema and the parser agree on it.
    let spec = layer(json!("container")).to_string();
    vegalite::parse(&spec, true).unwrap();
    serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&spec).unwrap();
}
