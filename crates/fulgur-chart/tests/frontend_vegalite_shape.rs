//! Vega-Lite `shape` on point marks.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{
    ChartSpec, Color, DatasetPointStyle, LegendPos, VegaLegendShape, VegaLegendSymbol,
};
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

const ROWS: &str = r#"[{"x":1,"y":2,"s":"a"},{"x":2,"y":3,"s":"b"},{"x":3,"y":1,"s":"c"},
    {"x":4,"y":4,"s":"d"},{"x":5,"y":2,"s":"e"},{"x":6,"y":3,"s":"f"},
    {"x":7,"y":1,"s":"g"},{"x":8,"y":4,"s":"h"},{"x":9,"y":2,"s":"i"}]"#;

const BLUE: Color = Color {
    r: 0x4c,
    g: 0x78,
    b: 0xa8,
    a: 1.0,
};

const SHAPE: &str = r#","shape":{"field":"s","type":"nominal"}"#;

fn spec(mark: &str, extra: &str) -> String {
    format!(
        r#"{{"data":{{"values":{ROWS}}},"config":{{"view":{{"stroke":null}}}},"mark":{mark},"encoding":{{
            "x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}}{extra}}}}}"#
    )
}

fn parse_both(json: &str) -> ChartSpec {
    serde_json::from_str::<VegaLiteSpec>(json)
        .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn symbols(spec: &ChartSpec) -> Vec<Option<DatasetPointStyle>> {
    spec.series
        .iter()
        .map(|series| {
            series
                .line_style
                .as_ref()
                .and_then(|style| style.point_style)
        })
        .collect()
}

fn rgb(color: Color) -> (u8, u8, u8) {
    (color.r, color.g, color.b)
}

/// Vega's default symbol range in sorted field order, repeating after eight values.
fn default_symbols() -> Vec<Option<DatasetPointStyle>> {
    [
        DatasetPointStyle::Circle,
        DatasetPointStyle::Rect,
        DatasetPointStyle::VegaTriangleUp,
        DatasetPointStyle::VegaCross,
        DatasetPointStyle::RectRot,
        DatasetPointStyle::VegaTriangleRight,
        DatasetPointStyle::VegaTriangleDown,
        DatasetPointStyle::VegaTriangleLeft,
        DatasetPointStyle::Circle,
    ]
    .map(Some)
    .to_vec()
}

/// The symbols of the only legend.
fn legend_symbols(spec: &ChartSpec) -> Vec<&VegaLegendSymbol> {
    let [legend] = spec.legend_options.vega_legends.as_slice() else {
        panic!("one legend expected");
    };
    legend.entries.iter().map(|entry| &entry.symbol).collect()
}

fn point_shape(symbol: &VegaLegendSymbol) -> Option<DatasetPointStyle> {
    match symbol.shape {
        VegaLegendShape::Point(style) => Some(style),
        VegaLegendShape::Stroke => None,
    }
}

#[test]
fn field_splits_points_with_default_symbols_in_one_color() {
    let parsed = parse_both(&spec(r#""point""#, SHAPE));
    assert_eq!(symbols(&parsed), default_symbols());
    assert_ne!(parsed.legend, LegendPos::None);
    let legend = legend_symbols(&parsed);
    assert_eq!(
        legend
            .iter()
            .map(|symbol| point_shape(symbol))
            .collect::<Vec<_>>(),
        default_symbols()
    );
    for series in &parsed.series {
        assert!(
            series
                .line_style
                .as_ref()
                .is_some_and(|style| !style.show_line)
        );
        for color in series.fill.iter().chain(&series.stroke) {
            assert_eq!(rgb(*color), rgb(BLUE));
        }
    }
}

#[test]
fn legend_draws_symbols() {
    let parsed = parse_both(&spec(r#""point""#, SHAPE));
    let svg = render_chart(&parsed);
    // Legend symbols have radius 5 (Vega-Lite's symbolSize 100) and stroke width 1.5, and
    // are outlined at the points' default opacity.
    assert!(
        svg.contains(
            r##"r="5" fill="#000000" stroke="#4c78a8" stroke-width="1.5" fill-opacity="0" stroke-opacity="0.7""##
        ),
        "{svg}"
    );
    let paths = |vertices: usize| {
        svg.split("<path ")
            .filter(|path| path.matches(" L ").count() == vertices - 1)
            .count()
    };
    // One plotted and one legend symbol each: a 12-point cross, and five triangles.
    assert_eq!(paths(12), 2);
    assert_eq!(paths(3), 8);
}

#[test]
fn same_field_color_keeps_colors_and_one_legend() {
    let extra = format!(r#"{SHAPE},"color":{{"field":"s","type":"nominal"}}"#);
    let parsed = parse_both(&spec(r#""point""#, &extra));
    assert_eq!(symbols(&parsed), default_symbols());
    assert_eq!(rgb(parsed.series[0].fill[0]), rgb(BLUE));
    assert_ne!(rgb(parsed.series[1].fill[0]), rgb(BLUE));
    let legend = legend_symbols(&parsed);
    assert_eq!(
        rgb(legend[1].stroke.unwrap()),
        rgb(parsed.series[1].fill[0])
    );
}

#[test]
fn mark_style_and_legend_properties_apply() {
    let extra = r#","shape":{"field":"s","type":"nominal","legend":{"title":"S","orient":"left"}}"#;
    let parsed = parse_both(&spec(
        r#"{"type":"point","color":"red","filled":false}"#,
        extra,
    ));
    assert_eq!(parsed.legend, LegendPos::Left);
    assert_eq!(parsed.legend_title.as_deref(), Some("S"));
    let legend = legend_symbols(&parsed);
    for (series, symbol) in parsed.series.iter().zip(legend) {
        assert_eq!(rgb(series.stroke[0]), (255, 0, 0));
        // Hollow points keep hollow legend symbols.
        assert_eq!(symbol.fill, None);
        assert_eq!(rgb(symbol.stroke.unwrap()), rgb(series.stroke_at(0)));
    }
    let hidden = parse_both(&spec(
        r#""point""#,
        r#","shape":{"field":"s","type":"nominal","legend":null}"#,
    ));
    assert_eq!(hidden.legend, LegendPos::None);
    assert_eq!(symbols(&hidden), default_symbols());
}

#[test]
fn constant_value_and_mark_property_set_every_symbol() {
    let color = r#","color":{"field":"s","type":"nominal"}"#;
    let value = format!(r#"{color},"shape":{{"value":"diamond"}}"#);
    let parsed = parse_both(&spec(r#""point""#, &value));
    assert!(
        symbols(&parsed)
            .iter()
            .all(|symbol| *symbol == Some(DatasetPointStyle::RectRot))
    );
    assert!(
        legend_symbols(&parsed)
            .iter()
            .all(|symbol| point_shape(symbol) == Some(DatasetPointStyle::RectRot))
    );

    let mark = spec(r#"{"type":"point","shape":"triangle-down"}"#, "");
    assert!(
        symbols(&parse_both(&mark))
            .iter()
            .all(|symbol| *symbol == Some(DatasetPointStyle::VegaTriangleDown))
    );

    let both = spec(r#"{"type":"point","shape":"triangle-down"}"#, &value);
    assert!(
        symbols(&parse_both(&both))
            .iter()
            .all(|symbol| *symbol == Some(DatasetPointStyle::RectRot))
    );
}

#[test]
fn unsupported_forms_are_rejected() {
    let cases = [
        (
            r#","shape":{"field":"s","type":"nominal"},"color":{"field":"x","type":"nominal"}"#,
            "another field",
        ),
        (
            r#","shape":{"field":"s","type":"quantitative"}"#,
            "nominal or ordinal",
        ),
        (
            r#","shape":{"field":"s","scale":{"range":["circle"]}}"#,
            "shape.scale",
        ),
        (r#","shape":{"value":"wedge"}"#, "not supported yet"),
        (r#","shape":{"value":"M0,0L1,1"}"#, "not supported yet"),
        (r#","shape":{"value":3}"#, "must be a string"),
        (r#","shape":{"type":"nominal"}"#, "field or a value"),
        (
            r#","shape":{"field":"s"},"color":{"field":"s","scale":{"domain":["a"]}}"#,
            "color.scale.domain with a shape",
        ),
        (
            r#","shape":{"field":"s","legend":{"title":"A"}},"color":{"field":"s","legend":{"title":"B"}}"#,
            "same field",
        ),
        (
            r#","shape":{"value":"circle","legend":null}"#,
            "needs a field",
        ),
        (
            r#","shape":{"field":"s","timeUnit":"month"}"#,
            "shape.timeUnit",
        ),
    ];
    for (extra, message) in cases {
        let json = spec(r#""point""#, extra);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).unwrap_err();
            assert!(error.contains(message), "{extra}: {error}");
        }
    }
    // Values of different types sharing a label would share a symbol.
    let json = spec(r#""point""#, SHAPE)
        .replace(r#""s":"a""#, r#""s":2"#)
        .replace(r#""s":"b""#, r#""s":"2""#);
    let error = vegalite::parse(&json, true).unwrap_err();
    assert!(
        error.contains("different types with the same label"),
        "{error}"
    );
}

#[test]
fn symbols_follow_sorted_values_whatever_the_color_sort() {
    for sort in [r#""descending""#, "null"] {
        let extra = format!(r#"{SHAPE},"color":{{"field":"s","sort":{sort}}}"#);
        let parsed = parse_both(&spec(r#""point""#, &extra));
        let mut pairs: Vec<_> = parsed
            .series
            .iter()
            .map(|s| s.name.clone())
            .zip(symbols(&parsed))
            .collect();
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        let sorted: Vec<_> = pairs.into_iter().map(|(_, symbol)| symbol).collect();
        assert_eq!(sorted, default_symbols(), "sort {sort}");
    }
}

#[test]
fn numeric_values_rank_numerically() {
    let rows = r#"[{"x":1,"y":2,"s":10},{"x":2,"y":3,"s":2},{"x":3,"y":1,"s":3}]"#;
    let parsed = parse_both(&spec(r#""point""#, SHAPE).replace(ROWS, rows));
    let mut pairs: Vec<_> = parsed
        .series
        .iter()
        .map(|s| s.name.parse::<f64>().unwrap())
        .zip(symbols(&parsed))
        .collect();
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let sorted: Vec<_> = pairs.into_iter().map(|(_, symbol)| symbol).collect();
    assert_eq!(sorted, default_symbols()[..3]);
}

#[test]
fn same_field_shape_legend_styles_the_shared_legend() {
    let extra =
        r#","shape":{"field":"s","legend":{"title":"Both","orient":"left"}},"color":{"field":"s"}"#;
    let parsed = parse_both(&spec(r#""point""#, extra));
    assert_eq!(parsed.legend, LegendPos::Left);
    assert_eq!(parsed.legend_title.as_deref(), Some("Both"));
}

#[test]
fn composed_views_reject_shape() {
    let json = format!(
        r#"{{"data":{{"values":{ROWS}}},"layer":[{{"mark":"point","encoding":{{
            "x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}}{SHAPE}}}}}]}}"#
    );
    let error = vegalite::parse(&json, true).unwrap_err();
    assert!(error.contains("shape"), "{error}");
}

#[test]
fn sized_squares_match_the_square_mark() {
    let size = r#","size":{"field":"y","type":"quantitative"}"#;
    let square = parse_both(&spec(r#""square""#, size));
    let shaped = parse_both(&spec(
        r#""point""#,
        &format!(r#"{size},"shape":{{"value":"square"}}"#),
    ));
    let radii = |spec: &ChartSpec| -> Vec<Option<f64>> {
        spec.series
            .iter()
            .flat_map(|series| series.points.iter().map(|point| point.r))
            .collect()
    };
    let expected = radii(&square);
    assert!(expected.iter().all(Option::is_some));
    for (got, want) in radii(&shaped).iter().zip(&expected) {
        assert!(
            (got.unwrap() - want.unwrap()).abs() < 1e-9,
            "{got:?} {want:?}"
        );
    }
    let circles = parse_both(&spec(
        r#""point""#,
        &format!(r#"{size},"shape":{{"value":"circle"}}"#),
    ));
    let plain = parse_both(&spec(r#""point""#, size));
    assert_eq!(radii(&circles), radii(&plain));
}

#[test]
fn unsized_symbols_take_the_default_size() {
    for extra in [r#","shape":{"value":"square"}"#, SHAPE] {
        let parsed = parse_both(&spec(r#""point""#, extra));
        for series in &parsed.series {
            assert_eq!(series.point_radius, Some(30f64.sqrt() / 2.0));
        }
    }
    let svg = render_chart(&parse_both(&spec(
        r#""point""#,
        r#","shape":{"value":"square"}"#,
    )));
    let square = render_chart(&parse_both(&spec(r#""square""#, "")));
    let side = |svg: &str| -> f64 {
        let path = svg.split(r#"<path d="M "#).nth(1).unwrap();
        let numbers: Vec<f64> = path
            .split(' ')
            .take(5)
            .filter_map(|token| token.parse().ok())
            .collect();
        numbers[2] - numbers[0]
    };
    assert!((side(&svg) - 30f64.sqrt()).abs() < 0.02, "{svg}");
    assert!((side(&square) - side(&svg)).abs() < 1e-9);
}

#[test]
fn size_legend_shows_the_constant_symbol() {
    let size = r#","size":{"field":"y","type":"quantitative"}"#;
    let parsed = parse_both(&spec(
        r#""point""#,
        &format!(r#"{size},"shape":{{"value":"triangle-up"}}"#),
    ));
    let shapes = |spec: &ChartSpec| -> Vec<_> {
        legend_symbols(spec)
            .iter()
            .map(|s| point_shape(s))
            .collect()
    };
    let triangle = Some(DatasetPointStyle::VegaTriangleUp);
    assert!(shapes(&parsed).iter().all(|shape| *shape == triangle));
    let svg = render_chart(&parsed);
    // Nine plotted triangles plus the legend's.
    let triangles = svg.matches("<path d=\"M ").count();
    assert!(triangles > 9, "{triangles}");
    let plain = parse_both(&spec(r#""point""#, size));
    let circle = Some(DatasetPointStyle::Circle);
    assert!(shapes(&plain).iter().all(|shape| *shape == circle));
}

#[test]
fn hidden_color_legend_keeps_symbols_on_their_values() {
    let extra = r#","size":{"field":"y","type":"quantitative"},"shape":{"field":"s"},
        "color":{"field":"s","type":"nominal","sort":"descending","legend":null}"#;
    let hidden = parse_both(&spec(r#""point""#, extra));
    let shown = parse_both(&spec(r#""point""#, &extra.replace(r#","legend":null"#, "")));
    assert_eq!(symbols(&hidden), symbols(&shown));
    for (series, symbol) in shown.series.iter().zip(symbols(&shown)) {
        let rank = (series.name.as_bytes()[0] - b'a') as usize;
        assert_eq!(symbol, default_symbols()[rank], "{}", series.name);
    }
}
