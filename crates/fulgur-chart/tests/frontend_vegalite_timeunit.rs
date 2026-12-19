//! `encoding.<channel>.timeUnit` on Vega-Lite channels.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartSpec, XPositions};

const DATA: &str = r#"{"values":[
  {"date":"2021-03-05T10:00:00Z","v":1},{"date":"2021-01-20","v":2},
  {"date":"2020-12-24","v":4},{"date":"2021-03-28","v":8}]}"#;

fn parse(mark: &str, x: &str) -> ChartSpec {
    let json = format!(
        r#"{{"mark":"{mark}","data":{DATA},"encoding":{{
          "x":{x},"y":{{"field":"v","type":"quantitative"}}}}}}"#
    );
    let lenient = vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn x_title(spec: &ChartSpec) -> Option<&str> {
    spec.x_axis.title.as_ref().map(|title| title.text.as_str())
}

#[test]
fn ordinal_month_bars_group_and_sort_chronologically() {
    let spec = parse(
        "bar",
        r#"{"field":"date","timeUnit":"month","type":"ordinal"}"#,
    );
    // Months of every year fall together and sort by month, not alphabetically.
    assert_eq!(spec.categories, ["Jan", "Mar", "Dec"]);
    assert_eq!(spec.series[0].values, [2.0, 9.0, 4.0]);
}

#[test]
fn explicit_sort_wins_over_chronological_order() {
    let spec = parse(
        "bar",
        r#"{"field":"date","timeUnit":"yearmonth","type":"ordinal","sort":"descending"}"#,
    );
    assert_eq!(spec.categories, ["Mar 2021", "Jan 2021", "Dec 2020"]);
}

#[test]
fn temporal_line_uses_truncated_timestamps_and_a_unit_title() {
    let spec = parse(
        "line",
        r#"{"field":"date","timeUnit":"yearmonth","type":"temporal"}"#,
    );
    let XPositions::Temporal { unix_millis } = &spec.x_positions else {
        panic!("expected temporal x positions: {:?}", spec.x_positions);
    };
    // 2020-12-01, 2021-01-01, 2021-03-01 (UTC).
    assert_eq!(
        unix_millis,
        &[1_606_780_800_000, 1_609_459_200_000, 1_614_556_800_000]
    );
    assert_eq!(x_title(&spec), Some("date (year-month)"));
}

#[test]
fn time_unit_defaults_to_a_temporal_channel() {
    let spec = parse("line", r#"{"field":"date","timeUnit":"utcyear"}"#);
    let XPositions::Temporal { unix_millis } = &spec.x_positions else {
        panic!("expected temporal x positions: {:?}", spec.x_positions);
    };
    assert_eq!(unix_millis, &[1_577_836_800_000, 1_609_459_200_000]);
}

#[test]
fn layered_specs_share_derived_fields() {
    let json = format!(
        r#"{{"data":{DATA},"layer":[
          {{"mark":"bar","encoding":{{
            "x":{{"field":"date","timeUnit":"month","type":"ordinal"}},
            "y":{{"field":"v","type":"quantitative"}}}}}},
          {{"mark":"line","encoding":{{
            "x":{{"field":"date","timeUnit":"month","type":"ordinal"}},
            "y":{{"field":"v","type":"quantitative"}}}}}}]}}"#
    );
    let spec = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{error}"));
    // Both layers see the derived field and its chronological domain.
    let debug = format!("{spec:?}");
    let position = |label: &str| {
        debug
            .find(&format!("{label:?}"))
            .unwrap_or_else(|| panic!("{label} missing"))
    };
    assert!(position("Jan") < position("Mar") && position("Mar") < position("Dec"));
}

#[test]
fn invalid_time_units_are_rejected() {
    for x in [
        r#"{"field":"date","timeUnit":"fortnight"}"#,
        r#"{"field":"date","timeUnit":"monthyear"}"#,
        // Part combinations Vega-Lite does not define.
        r#"{"field":"date","timeUnit":"monthday"}"#,
        r#"{"field":"date","timeUnit":"yearday"}"#,
        r#"{"field":"date","timeUnit":"quarterday"}"#,
        r#"{"field":"date","timeUnit":"datehours"}"#,
        r#"{"field":"date","timeUnit":{"unit":"month","step":2}}"#,
        r#"{"timeUnit":"month","type":"ordinal"}"#,
    ] {
        let json = format!(
            r#"{{"mark":"bar","data":{DATA},"encoding":{{
              "x":{x},"y":{{"field":"v","type":"quantitative"}}}}}}"#
        );
        let error = vegalite::parse(&json, false).expect_err(x);
        assert!(error.contains("timeUnit"), "{x}: {error}");
    }
}

#[test]
fn typed_schema_accepts_time_units() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    for unit in [r#""yearmonth""#, r#"{"unit":"month","utc":true}"#] {
        let json = format!(
            r#"{{"mark":"bar","data":{DATA},"encoding":{{
              "x":{{"field":"date","type":"ordinal","timeUnit":{unit}}},
              "y":{{"field":"v","type":"quantitative"}}}}}}"#
        );
        let typed: VegaLiteSpec =
            serde_json::from_str(&json).unwrap_or_else(|error| panic!("{unit}: {error}"));
        let round_trip = serde_json::to_value(&typed).unwrap();
        let expected: serde_json::Value = serde_json::from_str(unit).unwrap();
        assert_eq!(round_trip["encoding"]["x"]["timeUnit"], expected, "{unit}");
    }
}

#[test]
fn null_time_unit_settings_mean_omitted() {
    // `timeUnit: null` is no time unit at all.
    assert_eq!(
        parse(
            "bar",
            r#"{"field":"date","type":"ordinal","timeUnit":null}"#
        ),
        parse("bar", r#"{"field":"date","type":"ordinal"}"#),
    );
    // `type: null` falls back to the temporal default.
    assert_eq!(
        parse(
            "line",
            r#"{"field":"date","timeUnit":"yearmonth","type":null}"#
        ),
        parse("line", r#"{"field":"date","timeUnit":"yearmonth"}"#),
    );
    // `utc: null` is the default.
    assert_eq!(
        parse(
            "bar",
            r#"{"field":"date","type":"ordinal","timeUnit":{"unit":"month","utc":null}}"#
        ),
        parse(
            "bar",
            r#"{"field":"date","type":"ordinal","timeUnit":"month"}"#
        ),
    );
}

#[test]
fn typed_schema_accepts_time_units_on_ranged_bar_color() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    let json = format!(
        r#"{{"mark":"bar","data":{DATA},"encoding":{{
          "y":{{"field":"v","type":"nominal"}},
          "x":{{"field":"v","type":"quantitative"}},
          "x2":{{"field":"v"}},
          "color":{{"field":"date","type":"ordinal","timeUnit":"month"}}}}}}"#
    );
    let typed: VegaLiteSpec = serde_json::from_str(&json).unwrap_or_else(|error| panic!("{error}"));
    let round_trip = serde_json::to_value(&typed).unwrap();
    assert_eq!(round_trip["encoding"]["color"]["timeUnit"], "month");
    vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{error}"));

    // Without `type` the time unit would make the color temporal, which a ranged bar
    // cannot draw, so the typed schema asks for a discrete type.
    let untyped = json.replace(r#""type":"ordinal","timeUnit""#, r#""timeUnit""#);
    assert_ne!(untyped, json);
    assert!(serde_json::from_str::<VegaLiteSpec>(&untyped).is_err());
}

#[test]
fn quantitative_time_units_encode_epoch_milliseconds() {
    let json = format!(
        r#"{{"mark":"point","data":{DATA},"encoding":{{
          "x":{{"field":"v","type":"quantitative"}},
          "y":{{"field":"v","type":"quantitative"}},
          "size":{{"field":"date","timeUnit":"month","type":"quantitative"}}}}}}"#
    );
    let lenient = vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{error}"));
    let strict = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(lenient, strict);
}

#[test]
fn sort_directions_follow_the_dates_not_the_labels() {
    for (sort, expected) in [
        (r#""ascending""#, ["Jan", "Mar", "Dec"]),
        (r#""descending""#, ["Dec", "Mar", "Jan"]),
        (r#"{"order":"descending"}"#, ["Dec", "Mar", "Jan"]),
        // A custom order stays as written.
        (r#"["Mar","Dec","Jan"]"#, ["Mar", "Dec", "Jan"]),
    ] {
        let spec = parse(
            "bar",
            &format!(r#"{{"field":"date","timeUnit":"month","type":"ordinal","sort":{sort}}}"#),
        );
        assert_eq!(spec.categories, expected, "{sort}");
    }
}
