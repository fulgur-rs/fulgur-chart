//! Vega-Lite `strokeDash` and `strokeWidth` on line marks.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartSpec, Color, LegendPos};
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

const ROWS: &str = r#"[{"x":"A","y":1,"s":"p"},{"x":"B","y":3,"s":"p"},
    {"x":"A","y":2,"s":"q"},{"x":"B","y":1,"s":"q"},
    {"x":"A","y":3,"s":"r"},{"x":"B","y":2,"s":"r"},
    {"x":"A","y":4,"s":"t"},{"x":"B","y":4,"s":"t"},
    {"x":"A","y":0,"s":"u"},{"x":"B","y":2,"s":"u"},
    {"x":"A","y":1,"s":"w"},{"x":"B","y":0,"s":"w"}]"#;

const BLUE: Color = Color {
    r: 0x4c,
    g: 0x78,
    b: 0xa8,
    a: 1.0,
};

fn spec(mark: &str, x_type: &str, extra: &str) -> String {
    format!(
        r#"{{"data":{{"values":{ROWS}}},"mark":{mark},"encoding":{{
            "x":{{"field":"x","type":"{x_type}"}},"y":{{"field":"y","type":"quantitative"}}{extra}}}}}"#
    )
}

const DASH: &str = r#","strokeDash":{"field":"s","type":"nominal"}"#;

fn parse_both(json: &str) -> ChartSpec {
    serde_json::from_str::<VegaLiteSpec>(json)
        .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn dashes(spec: &ChartSpec) -> Vec<Vec<f64>> {
    spec.series
        .iter()
        .map(|series| {
            series
                .line_style
                .as_ref()
                .map(|style| style.border_dash.clone())
                .unwrap_or_default()
        })
        .collect()
}

fn legend_dashes(spec: &ChartSpec) -> Option<Vec<Vec<f64>>> {
    spec.legend_options
        .legend_strokes
        .as_ref()
        .map(|strokes| strokes.iter().map(|stroke| stroke.dash.clone()).collect())
}

fn widths(spec: &ChartSpec) -> Vec<f64> {
    spec.series
        .iter()
        .map(|series| series.stroke_width)
        .collect()
}

fn rgb(color: Color) -> (u8, u8, u8) {
    (color.r, color.g, color.b)
}

/// Vega-Lite's default range, in sorted field order, repeating after five values; `[1, 0]`
/// has no gap and is solid.
fn default_dashes() -> Vec<Vec<f64>> {
    vec![
        vec![],
        vec![4.0, 2.0],
        vec![2.0, 1.0],
        vec![1.0, 1.0],
        vec![1.0, 2.0, 4.0, 2.0],
        vec![],
    ]
}

#[test]
fn field_splits_lines_with_default_dashes_in_one_color() {
    let parsed = parse_both(&spec(r#""line""#, "nominal", DASH));
    let names: Vec<_> = parsed.series.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["p", "q", "r", "t", "u", "w"]);
    assert_eq!(dashes(&parsed), default_dashes());
    assert_ne!(parsed.legend, LegendPos::None);
    assert_eq!(legend_dashes(&parsed), Some(default_dashes()));
    for series in &parsed.series {
        for color in series.fill.iter().chain(&series.stroke) {
            assert_eq!(rgb(*color), rgb(BLUE));
        }
    }
}

#[test]
fn field_dashes_temporal_lines() {
    let rows = ROWS
        .replace(r#""x":"A""#, r#""x":"2020-01-01""#)
        .replace(r#""x":"B""#, r#""x":"2020-01-02""#);
    let json = spec(r#""line""#, "temporal", DASH).replace(ROWS, &rows);
    let parsed = parse_both(&json);
    assert_eq!(dashes(&parsed), default_dashes());
    assert!(parsed.legend_options.legend_strokes.is_some());
}

#[test]
fn legend_draws_dashed_strokes() {
    let parsed = parse_both(&spec(r#""line""#, "nominal", DASH));
    let svg = render_chart(&parsed);
    assert!(
        svg.contains(r#"stroke-width="1.5" stroke-dasharray="4 2""#),
        "{svg}"
    );
    assert!(
        svg.contains(r#"stroke-width="1.5" stroke-dasharray="1 2 4 2""#),
        "{svg}"
    );
    // The plotted lines carry the same dashes.
    assert!(svg.contains(r#"stroke-dasharray="2 1"/>"#), "{svg}");
}

#[test]
fn same_field_color_keeps_colors_and_one_legend() {
    let extra = format!(r#"{DASH},"color":{{"field":"s","type":"nominal"}}"#);
    let parsed = parse_both(&spec(r#""line""#, "nominal", &extra));
    assert_eq!(dashes(&parsed), default_dashes());
    assert_eq!(rgb(parsed.series[0].stroke[0]), rgb(BLUE));
    assert_ne!(rgb(parsed.series[1].stroke[0]), rgb(BLUE));
    assert_eq!(legend_dashes(&parsed), Some(default_dashes()));
}

#[test]
fn dashes_follow_sorted_values_whatever_the_color_sort() {
    for sort in [r#""descending""#, "null", r#"["t","p","w","q","u","r"]"#] {
        let extra = format!(r#"{DASH},"color":{{"field":"s","type":"nominal","sort":{sort}}}"#);
        let parsed = parse_both(&spec(r#""line""#, "nominal", &extra));
        let by_name: std::collections::BTreeMap<_, _> = parsed
            .series
            .iter()
            .map(|series| {
                (
                    series.name.clone(),
                    series
                        .line_style
                        .as_ref()
                        .map(|s| s.border_dash.clone())
                        .unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(
            by_name.into_values().collect::<Vec<_>>(),
            default_dashes(),
            "{sort}"
        );
    }
}

#[test]
fn numeric_values_sort_numerically() {
    let rows = ROWS
        .replace(r#""s":"p""#, r#""s":10"#)
        .replace(r#""s":"q""#, r#""s":9"#)
        .replace(r#""s":"r""#, r#""s":100"#)
        .replace(r#""s":"t""#, r#""s":1"#)
        .replace(r#""s":"u""#, r#""s":2"#)
        .replace(r#""s":"w""#, r#""s":3"#);
    let extra = format!(r#"{DASH},"color":{{"field":"s","type":"nominal","sort":"descending"}}"#);
    let parsed = parse_both(&spec(r#""line""#, "nominal", &extra).replace(ROWS, &rows));
    let dash_of = |name: &str| {
        parsed
            .series
            .iter()
            .find(|series| series.name == name)
            .and_then(|series| series.line_style.as_ref())
            .map(|style| style.border_dash.clone())
            .unwrap_or_default()
    };
    assert!(dash_of("1").is_empty());
    assert_eq!(dash_of("2"), [4.0, 2.0]);
    assert_eq!(dash_of("100"), Vec::<f64>::new()); // sixth value wraps to [1, 0]
    assert_eq!(dash_of("10"), [1.0, 2.0, 4.0, 2.0]);
}

#[test]
fn digit_strings_sort_as_strings() {
    // "10" < "2" < "3" as strings, unlike the numbers 2 < 3 < 10. Rows come in neither
    // order, and `sort: null` keeps that data order for the series.
    let rows = r#"[{"x":"A","y":1,"s":"3"},{"x":"B","y":2,"s":"3"},
        {"x":"A","y":2,"s":"10"},{"x":"B","y":1,"s":"10"},
        {"x":"A","y":3,"s":"2"},{"x":"B","y":3,"s":"2"}]"#;
    let extra = format!(r#"{DASH},"color":{{"field":"s","type":"nominal","sort":null}}"#);
    let parsed = parse_both(&spec(r#""line""#, "nominal", &extra).replace(ROWS, rows));
    let names: Vec<_> = parsed.series.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["3", "10", "2"]);
    assert_eq!(dashes(&parsed), [vec![2.0, 1.0], vec![], vec![4.0, 2.0]]);
}

#[test]
fn same_field_dash_legend_styles_the_shared_legend() {
    let extra = r#","strokeDash":{"field":"s","legend":{"title":"Both","orient":"left"}},"color":{"field":"s"}"#;
    let parsed = parse_both(&spec(r#""line""#, "nominal", extra));
    assert_eq!(parsed.legend, LegendPos::Left);
    assert_eq!(parsed.legend_title.as_deref(), Some("Both"));
}

#[test]
fn mark_color_and_dash_legend_properties_apply() {
    let extra = r#","strokeDash":{"field":"s","type":"nominal",
        "legend":{"title":"Series","orient":"bottom"}}"#;
    let parsed = parse_both(&spec(r#"{"type":"line","color":"red"}"#, "nominal", extra));
    assert_eq!(parsed.legend, LegendPos::Bottom);
    assert_eq!(parsed.legend_title.as_deref(), Some("Series"));
    for series in &parsed.series {
        assert_eq!(rgb(series.stroke[0]), (255, 0, 0));
    }
    let hidden = parse_both(&spec(
        r#""line""#,
        "nominal",
        r#","strokeDash":{"field":"s","type":"nominal","legend":null}"#,
    ));
    assert_eq!(hidden.legend, LegendPos::None);
    assert_eq!(dashes(&hidden), default_dashes());
}

#[test]
fn constant_value_and_mark_property_dash_every_line() {
    let color = r#","color":{"field":"s","type":"nominal"}"#;
    let value = format!(r#"{color},"strokeDash":{{"value":[6]}}"#);
    let parsed = parse_both(&spec(r#""line""#, "nominal", &value));
    // An odd-length pattern repeats, as in SVG.
    assert!(dashes(&parsed).iter().all(|dash| dash == &[6.0, 6.0]));
    assert!(parsed.legend_options.legend_strokes.is_none());

    let mark = spec(r#"{"type":"line","strokeDash":[3,1]}"#, "nominal", color);
    assert!(
        dashes(&parse_both(&mark))
            .iter()
            .all(|dash| dash == &[3.0, 1.0])
    );

    // The encoding wins over the mark property.
    let both = spec(r#"{"type":"line","strokeDash":[3,1]}"#, "nominal", &value);
    assert!(
        dashes(&parse_both(&both))
            .iter()
            .all(|dash| dash == &[6.0, 6.0])
    );

    // A pattern without gaps is solid.
    let solid = format!(r#"{color},"strokeDash":{{"value":[5,0]}}"#);
    assert!(
        parse_both(&spec(r#""line""#, "nominal", &solid))
            .series
            .iter()
            .all(|series| series.line_style.is_none())
    );
}

#[test]
fn unsupported_forms_are_rejected() {
    let cases = [
        (
            r#","strokeDash":{"field":"s","type":"nominal"},"color":{"field":"x","type":"nominal"}"#,
            "another field",
        ),
        (
            r#","strokeDash":{"field":"s","type":"quantitative"}"#,
            "nominal or ordinal",
        ),
        (
            r#","strokeDash":{"field":"s","scale":{"range":[[1,1]]}}"#,
            "strokeDash.scale",
        ),
        (r#","strokeDash":{"value":[-1]}"#, "non-negative"),
        (r#","strokeDash":{"value":"4 2"}"#, "non-negative"),
        (r#","strokeDash":{"type":"nominal"}"#, "field or a value"),
        (
            r#","strokeDash":{"field":"s"},"color":{"field":"s","scale":{"domain":["p"]}}"#,
            "color.scale",
        ),
        (
            r#","strokeDash":{"field":"s","legend":null},"color":{"field":"s","legend":null}"#,
            "together with encoding.color.legend",
        ),
        (
            r#","strokeDash":{"value":[4,2],"type":"nominal"}"#,
            "strokeDash.type needs a field",
        ),
        (
            r#","strokeDash":{"value":[4,2],"legend":null}"#,
            "strokeDash.legend needs a field",
        ),
        (
            r#","strokeDash":{"field":"s"},"detail":{"field":"s"}"#,
            "encoding.detail",
        ),
        (
            r#","strokeWidth":{"field":"y","type":"quantitative"}"#,
            "strokeWidth.type other than nominal or ordinal",
        ),
        (
            r#","strokeDash":{"field":"s"},"strokeWidth":{"field":"x"}"#,
            "different fields",
        ),
        (
            r#","strokeWidth":{"field":"s"},"color":{"field":"x"}"#,
            "encoding.strokeWidth with a color field on another field",
        ),
        (
            r#","strokeDash":{"field":"s","legend":null},"strokeWidth":{"field":"s","legend":null}"#,
            "legends on both",
        ),
        (
            r#","strokeWidth":{"field":"s","sort":"descending"}"#,
            "strokeWidth.sort",
        ),
        (
            r#","strokeWidth":{"field":"s"},"detail":{"field":"s"}"#,
            "encoding.strokeWidth with encoding.detail",
        ),
    ];
    for (extra, message) in cases {
        let json = spec(r#""line""#, "nominal", extra);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).unwrap_err();
            assert!(error.contains(message), "{extra}: {error}");
        }
    }
}

#[test]
fn odd_patterns_stay_within_the_dash_limit_once_repeated() {
    let ones = |count: usize| vec!["1"; count].join(",");
    let ok = spec(
        r#""line""#,
        "nominal",
        &format!(r#","strokeDash":{{"value":[{}]}}"#, ones(31)),
    );
    let parsed = parse_both(&ok);
    assert_eq!(dashes(&parsed)[0].len(), 62);
    fulgur_chart::guard::validate_spec(&parsed, &Default::default())
        .expect("repeated pattern within the limit");
    for count in [33, 63] {
        let json = spec(
            r#""line""#,
            "nominal",
            &format!(r#","strokeDash":{{"value":[{}]}}"#, ones(count)),
        );
        let error = vegalite::parse(&json, true).unwrap_err();
        assert!(error.contains("odd number"), "{count}: {error}");
    }
    let even = spec(
        r#""line""#,
        "nominal",
        &format!(r#","strokeDash":{{"value":[{}]}}"#, ones(64)),
    );
    assert_eq!(dashes(&parse_both(&even))[0].len(), 64);
}

/// Which categories each series has no record for.
fn absent(spec: &fulgur_chart::ir::ChartSpec) -> Vec<Vec<bool>> {
    let style = |series: &fulgur_chart::ir::Series| series.line_style.clone();
    spec.series
        .iter()
        .map(|series| style(series).map_or(Vec::new(), |style| style.absent_categories))
        .collect()
}

#[test]
fn sparse_groups_keep_their_dash() {
    let json = spec(r#""line""#, "nominal", DASH).replace(r#"{"x":"B","y":0,"s":"w"}"#, "");
    let json = json.replace(r#"{"x":"A","y":1,"s":"w"},"#, r#"{"x":"A","y":1,"s":"w"}"#);
    let spec = vegalite::parse(&json, true).unwrap();
    let mut expected = vec![Vec::new(); 6];
    expected[5] = vec![false, true];
    assert_eq!(absent(&spec), expected);
    assert!(!dashes(&spec)[1].is_empty());
}

#[test]
fn composed_views_reject_stroke_dash() {
    let json = format!(
        r#"{{"data":{{"values":{ROWS}}},"layer":[{{"mark":"line","encoding":{{
            "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}}{DASH}}}}}]}}"#
    );
    let error = vegalite::parse(&json, true).unwrap_err();
    assert!(error.contains("strokeDash"), "{error}");
}

#[test]
fn mixed_type_values_with_one_label_are_rejected() {
    for (left, right) in [
        ("2", r#""2""#),
        ("true", r#""true""#),
        ("9007199254740992", r#""9007199254740992""#),
    ] {
        let rows = format!(
            r#"[{{"x":"2024-01-01","y":1,"s":{left}}},{{"x":"2024-01-02","y":2,"s":{left}}},
            {{"x":"2024-01-01","y":2,"s":{right}}},{{"x":"2024-01-02","y":1,"s":{right}}}]"#
        );
        let json = spec(r#""line""#, "temporal", DASH).replace(ROWS, &rows);
        let error = vegalite::parse(&json, true).unwrap_err();
        assert!(
            error.contains("different types with the same label"),
            "{error}"
        );
    }
    // Numbers that only differ in spelling are one value.
    let rows = r#"[{"x":"A","y":1,"s":2},{"x":"B","y":2,"s":2.0},
        {"x":"A","y":2,"s":3},{"x":"B","y":1,"s":3}]"#;
    let parsed = parse_both(&spec(r#""line""#, "nominal", DASH).replace(ROWS, rows));
    assert_eq!(dashes(&parsed), [vec![], vec![4.0, 2.0]]);
}

#[test]
fn integers_a_double_cannot_hold_are_rejected() {
    let rows = r#"[{"x":"2024-01-01","y":1,"s":9007199254740992},{"x":"2024-01-02","y":2,"s":9007199254740993},
        {"x":"2024-01-01","y":2,"s":9007199254740994},{"x":"2024-01-02","y":1,"s":9007199254740994}]"#;
    let json = spec(r#""line""#, "temporal", DASH).replace(ROWS, rows);
    let error = vegalite::parse(&json, true).unwrap_err();
    assert!(error.contains("beyond 2^53"), "{error}");
    // 2^53 itself and other exactly representable large integers still rank normally.
    let rows = r#"[{"x":"2024-01-01","y":1,"s":9007199254740992},{"x":"2024-01-02","y":2,"s":9007199254740992},
        {"x":"2024-01-01","y":2,"s":5},{"x":"2024-01-02","y":1,"s":5}]"#;
    let parsed = parse_both(&spec(r#""line""#, "temporal", DASH).replace(ROWS, rows));
    let mut pairs: Vec<_> = parsed
        .series
        .iter()
        .map(|s| s.name.clone())
        .zip(dashes(&parsed))
        .collect();
    pairs.sort_by_key(|a| a.1.len());
    assert_eq!(pairs[0], ("5".to_string(), vec![]));
    assert_eq!(pairs[1].1, vec![4.0, 2.0]);
}

#[test]
fn dashes_keep_hidden_points_out_of_the_model() {
    use fulgur_chart::model::build_model;
    use fulgur_chart::text::TextMeasurer;
    let m = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let elements = |extra: &str| {
        let json = format!(
            r#"{{"data":{{"values":[{{"t":"2024-01-01","v":1}},{{"t":"2024-01-02","v":2}}]}},
            "mark":"line","encoding":{{"x":{{"field":"t","type":"temporal"}},
            "y":{{"field":"v","type":"quantitative"}}{extra}}}}}"#
        );
        let spec = vegalite::parse(&json, true).unwrap();
        build_model(&spec, &m).geometry.unwrap().elements.len()
    };
    assert_eq!(elements(r#","strokeDash":{"value":[4,2]}"#), elements(""));
}

#[test]
fn time_unit_dash_fields_are_rejected() {
    let rows = r#"[{"x":"A","y":1,"s":"2024-01-05"},{"x":"B","y":2,"s":"2024-01-05"},
        {"x":"A","y":2,"s":"2024-04-05"},{"x":"B","y":1,"s":"2024-04-05"}]"#;
    let dash = r#","strokeDash":{"field":"s","type":"ordinal","timeUnit":"month"}"#;
    let json = spec(r#""line""#, "nominal", dash).replace(ROWS, rows);
    for strict in [true, false] {
        let error = vegalite::parse(&json, strict).unwrap_err();
        assert!(error.contains("strokeDash.timeUnit"), "{error}");
    }
}

#[test]
fn hidden_color_legend_keeps_dashes_on_their_values() {
    let extra = r#","strokeDash":{"field":"s"},
        "color":{"field":"s","type":"nominal","sort":"descending","legend":null}"#;
    let hidden = parse_both(&spec(r#""line""#, "nominal", extra));
    let shown = parse_both(&spec(
        r#""line""#,
        "nominal",
        &extra.replace(r#","legend":null"#, ""),
    ));
    assert_eq!(dashes(&hidden), dashes(&shown));
    assert_eq!(dashes(&shown)[5], Vec::<f64>::new());
}

#[test]
fn width_field_spreads_widths_over_one_to_four() {
    let parsed = parse_both(&spec(
        r#""line""#,
        "nominal",
        r#","strokeWidth":{"field":"s","type":"ordinal"}"#,
    ));
    assert_eq!(widths(&parsed), [1.0, 1.6, 2.2, 2.8, 3.4, 4.0]);
    let legend = parsed.legend_options.legend_strokes.as_ref().unwrap();
    assert_eq!(
        legend.iter().map(|stroke| stroke.width).collect::<Vec<_>>(),
        widths(&parsed)
    );
    assert!(legend.iter().all(|stroke| stroke.dash.is_empty()));
    for series in &parsed.series {
        assert!(series.line_style.is_none());
        assert_eq!(rgb(series.stroke[0]), rgb(BLUE));
    }
    let svg = render_chart(&parsed);
    assert!(svg.contains(r#"stroke-width="3.4""#), "{svg}");
}

#[test]
fn width_field_wins_over_mark_width_and_single_value_is_the_middle() {
    let rows = r#"[{"x":"A","y":1,"s":"p"},{"x":"B","y":3,"s":"p"}]"#;
    let json = spec(
        r#"{"type":"line","strokeWidth":7}"#,
        "nominal",
        r#","strokeWidth":{"field":"s"}"#,
    )
    .replace(ROWS, rows);
    assert_eq!(widths(&parse_both(&json)), [2.5]);
}

#[test]
fn dash_legend_strokes_keep_the_default_width() {
    let parsed = parse_both(&spec(r#""line""#, "nominal", DASH));
    let legend = parsed.legend_options.legend_strokes.as_ref().unwrap();
    assert!(legend.iter().all(|stroke| stroke.width == 1.5));
}

#[test]
fn dash_and_width_on_one_field_merge_into_one_legend() {
    let parsed = parse_both(&spec(
        r#""line""#,
        "nominal",
        r#","strokeDash":{"field":"s"},"strokeWidth":{"field":"s","legend":{"title":"W"}}"#,
    ));
    assert_eq!(dashes(&parsed), default_dashes());
    assert_eq!(widths(&parsed)[5], 4.0);
    assert_eq!(parsed.legend_title.as_deref(), Some("W"));
    let legend = parsed.legend_options.legend_strokes.as_ref().unwrap();
    assert_eq!(legend[1].dash, [4.0, 2.0]);
    assert_eq!(legend[0].width, 1.0);
    let svg = render_chart(&parsed);
    assert!(
        svg.contains(r#"stroke-width="1.6" stroke-dasharray="4 2""#),
        "{svg}"
    );
}

#[test]
fn widths_follow_sorted_values_whatever_the_color_sort() {
    let extra = r#","strokeWidth":{"field":"s"},"color":{"field":"s","type":"nominal","sort":"descending"}"#;
    let parsed = parse_both(&spec(r#""line""#, "nominal", extra));
    let names: Vec<&str> = parsed
        .series
        .iter()
        .map(|series| series.name.as_str())
        .collect();
    assert_eq!(names, ["w", "u", "t", "r", "q", "p"]);
    assert_eq!(widths(&parsed), [4.0, 3.4, 2.8, 2.2, 1.6, 1.0]);
}

#[test]
fn width_fields_split_temporal_lines() {
    let parsed = parse_both(
        &spec(
            r#""line""#,
            "temporal",
            r#","strokeWidth":{"field":"s","type":"nominal"}"#,
        )
        .replace(r#""x":"A""#, r#""x":"2024-01-01""#)
        .replace(r#""x":"B""#, r#""x":"2024-02-01""#),
    );
    assert_eq!(widths(&parsed), [1.0, 1.6, 2.2, 2.8, 3.4, 4.0]);
}

#[test]
fn composed_views_reject_width_fields() {
    let json = format!(
        r#"{{"data":{{"values":{ROWS}}},"layer":[{{"mark":"line","encoding":{{
            "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}},
            "strokeWidth":{{"field":"s"}}}}}}]}}"#
    );
    let error = vegalite::parse(&json, true).unwrap_err();
    assert!(error.contains("strokeWidth field"), "{error}");
}

#[test]
fn sparse_groups_keep_their_width() {
    let width = r#","strokeWidth":{"field":"s","type":"nominal"}"#;
    let json = spec(r#""line""#, "nominal", width).replace(r#",{"x":"B","y":0,"s":"w"}"#, "");
    let spec = vegalite::parse(&json, true).unwrap();
    assert_ne!(spec.series[0].stroke_width, spec.series[1].stroke_width);
    let mut expected = vec![Vec::new(); 6];
    expected[5] = vec![false, true];
    assert_eq!(absent(&spec), expected);
}

#[test]
fn time_unit_width_fields_are_rejected() {
    let width = r#","strokeWidth":{"field":"s","type":"ordinal","timeUnit":"month"}"#;
    let json = spec(r#""line""#, "nominal", width);
    let error = vegalite::parse(&json, false).unwrap_err();
    assert!(error.contains("strokeWidth.timeUnit"), "{error}");
}
