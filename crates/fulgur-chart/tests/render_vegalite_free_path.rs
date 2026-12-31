//! Vega-Lite lines on a `y` that is not a measure.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

const ROWS: &str = r#"[{"day":2,"rank":1,"team":"a","at":"2024-01-03"},
    {"day":1,"rank":2,"team":"a","at":"2024-01-01"},
    {"day":1,"rank":1,"team":"b","at":"2024-01-02"},
    {"day":2,"rank":2,"team":"b","at":"2024-01-05"},
    {"day":3,"rank":2,"team":"a","at":"2024-01-04"}]"#;

fn spec(mark: &str, x: &str, y: &str, rest: &str) -> String {
    format!(
        r#"{{"data":{{"values":{ROWS}}},"width":100,"height":100,"mark":{mark},"encoding":{{
            "x":{x},"y":{y}{rest}}}}}"#
    )
}

fn svg(json: &str) -> String {
    serde_json::from_str::<VegaLiteSpec>(json)
        .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let svg = render_chart(&strict);
    assert_eq!(svg, render_chart(&lenient));
    svg
}

/// The vertices of each straight line, from the first one of the first line.
fn lines(json: &str) -> Vec<Vec<(i64, i64)>> {
    let svg = svg(json);
    let mut lines: Vec<Vec<(f64, f64)>> = Vec::new();
    for line in svg.split("<polyline points=\"").skip(1) {
        let points = line.split('"').next().unwrap_or_default();
        lines.push(
            points
                .split(' ')
                .filter_map(|point| {
                    let (x, y) = point.split_once(',')?;
                    Some((x.parse().ok()?, y.parse().ok()?))
                })
                .collect(),
        );
    }
    let (x0, y0) = lines[0][0];
    let round = |(x, y): &(f64, f64)| ((x - x0).round() as i64, (y - y0).round() as i64);
    lines
        .iter()
        .map(|line| line.iter().map(round).collect())
        .collect()
}

const DAY: &str = r#"{"field":"day","type":"ordinal"}"#;
const DAYS: &str = r#"{"field":"day","type":"quantitative"}"#;
const RANK: &str = r#"{"field":"rank","type":"ordinal"}"#;
const TEAM: &str = r#","color":{"field":"team","type":"nominal"}"#;

#[test]
fn ranks_connect_from_left_to_right() {
    // Point scales of three and two steps; the first rank is at the top.
    assert_eq!(
        lines(&spec(r#""line""#, DAY, RANK, TEAM)),
        [vec![(0, 0), (33, -50), (67, 0)], vec![(0, -50), (33, 0)]]
    );
}

#[test]
fn a_quantitative_x_connects_from_top_to_bottom() {
    // Rank 1 on the days 2 and 1, then rank 2 on the days 1, 2 and 3, in data order.
    let down = vec![(0, 0), (-33, 0), (-33, 50), (0, 50), (33, 50)];
    let line = lines(&spec(r#""line""#, DAYS, RANK, ""));
    assert_eq!(line.as_slice(), std::slice::from_ref(&down));
    let horizontal = r#"{"type":"line","orient":"horizontal"}"#;
    assert_eq!(lines(&spec(horizontal, DAYS, RANK, "")), [down]);
    let vertical = r#"{"type":"line","orient":"vertical"}"#;
    assert_eq!(
        lines(&spec(vertical, DAYS, RANK, "")),
        // Without zero on x, which starts at 1.
        [vec![(0, 0), (0, -50), (50, -50), (50, 0), (100, 0)]]
    );
}

#[test]
fn an_order_and_a_detail_decide_on_the_paths() {
    let order = r#","order":{"value":null}"#;
    assert_eq!(
        lines(&spec(r#""line""#, DAY, RANK, order)),
        [vec![(0, 0), (-33, 50), (-33, 0), (0, 50), (33, 50)]]
    );
    let detail = r#","detail":{"field":"team","type":"nominal"},"order":{"value":null}"#;
    assert_eq!(
        lines(&spec(r#""line""#, DAY, RANK, detail)),
        [vec![(0, 0), (-33, 50), (33, 50)], vec![(-33, 0), (0, 50)]]
    );
}

#[test]
fn a_reversed_axis_keeps_the_direction() {
    let x = r#"{"field":"day","type":"ordinal","scale":{"reverse":true}}"#;
    // Records that share a day stay in data order.
    assert_eq!(
        lines(&spec(r#""line""#, x, RANK, "")),
        [vec![(0, 0), (33, -50), (33, 0), (67, 0), (67, -50)]]
    );
}

#[test]
fn dates_on_y_connect_from_top_to_bottom() {
    let y = r#"{"field":"at","type":"temporal"}"#;
    // The latest date is at the top.
    assert_eq!(
        lines(&spec(r#""line""#, DAY, y, TEAM)),
        [
            vec![(0, 0), (-33, 25), (-67, 75)],
            vec![(-33, -25), (-67, 50)]
        ]
    );
}

#[test]
fn an_aggregate_on_x_gives_one_place_per_name() {
    let x = r#"{"field":"day","type":"quantitative","aggregate":"sum"}"#;
    let y = r#"{"field":"team","type":"nominal"}"#;
    // The days of a add up to 6, those of b to 3.
    assert_eq!(
        lines(&spec(r#""line""#, x, y, "")),
        [vec![(0, 0), (-50, 50)]]
    );
}

#[test]
fn points_over_a_line_have_its_own_default_color() {
    let mark = r#"{"type":"line","point":true,"color":"firebrick"}"#;
    let svg = svg(&spec(mark, DAY, RANK, ""));
    assert_eq!(svg.matches("<circle").count(), 5);
    assert_eq!(svg.matches("#b22222").count(), 1, "the line only");
    let bare = render_chart(&vegalite::parse(&spec(r#""line""#, DAY, RANK, ""), true).unwrap());
    assert_eq!(bare.matches("<circle").count(), 0);
}

#[test]
fn lines_share_their_scales_with_points() {
    let json = format!(
        r#"{{"data":{{"values":{ROWS}}},"width":100,"height":100,
            "encoding":{{"x":{DAYS},"y":{{"field":"team","type":"nominal"}}}},
            "layer":[{{"mark":"line","encoding":{{"detail":{{"field":"team","type":"nominal"}}}}}},
            {{"mark":{{"type":"point","filled":true}}}}]}}"#
    );
    assert_eq!(
        lines(&json),
        [vec![(0, 0), (-33, 0), (33, 0)], vec![(-33, 50), (0, 50)]]
    );
    assert_eq!(svg(&json).matches("<circle").count(), 5);
}

#[test]
fn what_these_lines_cannot_do_is_an_error() {
    let gap = r#"{"data":{"values":[{"a":null,"b":"p"},{"a":1,"b":"q"}]},
        "mark":{"type":"line","orient":"vertical"},
        "encoding":{"x":{"field":"a","type":"quantitative"},"y":{"field":"b","type":"nominal"}}}"#;
    let error = vegalite::parse(gap, false).expect_err("a missing number");
    assert!(error.contains("encoding.x: missing values"), "{error}");
    let y = r#"{"field":"rank","type":"quantitative"}"#;
    let error = vegalite::parse(
        &spec(r#"{"type":"line","orient":"horizontal"}"#, DAY, y, ""),
        false,
    )
    .expect_err("a horizontal line over a measure");
    assert!(error.contains("mark.orient"), "{error}");
    for mark in [r#""trail""#, r#""area""#] {
        let error = vegalite::parse(&spec(mark, DAY, RANK, ""), false).expect_err(mark);
        assert!(error.contains("encoding.y.type"), "{error}");
    }
}

#[test]
fn a_missing_number_breaks_the_line_and_keeps_its_name() {
    let json = r#"{"data":{"values":[{"a":1,"b":"p"},{"a":3,"b":"q"},{"a":null,"b":"r"},
        {"a":2,"b":"s"},{"a":4,"b":"t"}]},"width":100,"height":100,"mark":"line",
        "encoding":{"x":{"field":"a","type":"quantitative"},"y":{"field":"b","type":"nominal"}}}"#;
    assert_eq!(
        lines(json),
        [vec![(0, 0), (50, 20)], vec![(25, 60), (75, 80)]]
    );
    assert!(svg(json).contains(">r</text>"));
}

/// A line over `rows` with a quantitative `a` on x and a nominal `b` on y.
fn line_of(rows: &str, x: &str, y: &str, rest: &str) -> String {
    format!(
        r#"{{"data":{{"values":{rows}}},"width":120,"height":100,"mark":"line","encoding":{{
            "x":{{"field":"a"{x}}},"y":{{"field":"b","type":"nominal"{y}}}}}{rest}}}"#
    )
}

const THREE: &str = r#"[{"a":4,"b":"p"},{"a":1,"b":"q"},{"a":3,"b":"r"}]"#;
const GAP: &str = r#"[{"a":1,"b":"p"},{"a":null,"b":"r"},{"a":2,"b":"q"},{"a":3,"b":"r"}]"#;
const NUMBER: &str = r#","type":"quantitative""#;

#[test]
fn bins_and_categories_on_x_connect_from_left_to_right() {
    // The middles of six bins of 20 px.
    let bins = r#","type":"quantitative","bin":true"#;
    assert_eq!(
        lines(&line_of(THREE, bins, "", "")),
        [vec![(0, 0), (80, 33), (100, -33)]]
    );
    // Numbers without a type name categories.
    assert_eq!(
        lines(&line_of(THREE, "", "", "")),
        [vec![(0, 0), (40, 33), (80, -33)]]
    );
}

#[test]
fn the_configuration_tells_the_direction() {
    for place in ["mark", "line"] {
        let config = format!(r#","config":{{"{place}":{{"orient":"vertical"}}}}"#);
        assert_eq!(
            lines(&line_of(THREE, NUMBER, "", &config)),
            [vec![(0, 0), (80, 33), (120, -33)]]
        );
    }
}

#[test]
fn a_gap_is_no_zero_for_sorts_and_logarithms() {
    // p, q and r by their least number, which is not that of the gap.
    let by_x = r#","sort":"x""#;
    assert_eq!(
        lines(&line_of(GAP, NUMBER, by_x, "")),
        [vec![(0, 0), (40, 33)]]
    );
    let log = r#","type":"quantitative","scale":{"type":"log"}"#;
    assert_eq!(lines(&line_of(GAP, log, "", "")).len(), 1);
}

#[test]
fn a_count_on_x_needs_no_field() {
    let count = r#"{"aggregate":"count","type":"quantitative"}"#;
    let teams = r#"{"field":"team","type":"nominal"}"#;
    assert_eq!(
        lines(&spec(r#""line""#, count, teams, "")),
        [vec![(0, 0), (-33, 50)]]
    );
    // Groups in their own order.
    let days = r#"{"aggregate":"mean","field":"day","type":"quantitative"}"#;
    let order = r#","order":{"field":"team","type":"nominal","sort":"descending"}"#;
    assert_eq!(lines(&spec(r#""line""#, days, teams, order)).len(), 1);
}

#[test]
fn errors_name_what_is_missing() {
    let error = |json: &str| vegalite::parse(json, false).err().unwrap_or_default();
    let none = line_of(THREE, NUMBER, "", "").replace(r#""field":"b""#, r#""field":"z""#);
    assert!(error(&none).contains("encoding.y.field: no record has a value of z"));
    let no_x = line_of(THREE, NUMBER, "", "").replace(r#""field":"a","#, "");
    assert!(error(&no_x).starts_with("encoding.x: a line needs a field"));
    let diagonal = spec(
        r#"{"type":"line","orient":"diag"}"#,
        r#"{"field":"team","type":"nominal"}"#,
        r#"{"field":"day","type":"quantitative"}"#,
        "",
    );
    let error = vegalite::parse(&diagonal, true).err().unwrap_or_default();
    assert!(error.contains("mark.orient"), "{error}");
}

#[test]
fn names_rank_by_all_their_records() {
    // p sums up to 10 and q to 8, though each line of p starts lower.
    let rows = r#"[{"u":"p","t":"a","q":1},{"u":"p","t":"b","q":9},
        {"u":"q","t":"a","q":4},{"u":"q","t":"b","q":4}]"#;
    for (sort, down) in [
        (r#""x""#, -40),
        (r#"{"encoding":"x"}"#, -40),
        (r#""-x""#, 40),
    ] {
        for split in ["color", "detail"] {
            let json = format!(
                r#"{{"data":{{"values":{rows}}},"width":120,"height":100,"mark":"line","encoding":{{
                    "x":{{"field":"q","type":"quantitative","aggregate":"sum"}},
                    "y":{{"field":"u","type":"nominal","sort":{sort}}},
                    "{split}":{{"field":"t","type":"nominal"}}}}}}"#
            );
            assert_eq!(lines(&json)[0], [(0, 0), (down, 50)], "{sort} {split}");
        }
    }
}

#[test]
fn a_view_may_have_no_place_at_all() {
    let rows = r#"[{"a":1,"n":1,"t":"p"},{"a":2,"n":3,"t":"p"},{"a":null,"n":2,"t":"q"}]"#;
    let json = format!(
        r#"{{"data":{{"values":{rows}}},"width":120,"height":90,"mark":"line","encoding":{{
            "x":{{"field":"a","type":"quantitative"}},"y":{{"field":"n","type":"ordinal"}},
            "column":{{"field":"t","type":"nominal"}}}}}}"#
    );
    assert_eq!(lines(&json).len(), 1);
}

#[test]
fn colors_rank_by_all_their_records_and_their_own_field_splits_nothing() {
    // a sums up to 10 and b to 8.
    let rows = r#"[{"u":"p","t":"a","q":1},{"u":"p","t":"b","q":4},
        {"u":"r","t":"a","q":9},{"u":"r","t":"b","q":4}]"#;
    let chart = |op: &str, x: &str, y: &str, color: &str| {
        format!(
            r#"{{"data":{{"values":{rows}}},"mark":"line","encoding":{{
                "{x}":{{"field":"q","type":"quantitative","aggregate":"{op}"}},
                "{y}":{{"field":"u","type":"nominal","sort":"{x}"}},
                "color":{{"field":"{color}","type":"nominal","sort":"{x}"}}}}}}"#
        )
    };
    for (x, y) in [("x", "y"), ("y", "x")] {
        let spec = vegalite::parse(&chart("sum", x, y, "t"), true).unwrap();
        let names: Vec<_> = spec.series.iter().map(|series| &series.name).collect();
        assert_eq!(names, ["b", "a"]);
        // Each name has a color of its own.
        vegalite::parse(&chart("stdev", x, y, "u"), true).unwrap();
        let error = vegalite::parse(&chart("stdev", x, y, "t"), true)
            .err()
            .unwrap_or_default();
        assert!(error.contains(&format!("encoding.{y}.sort")), "{error}");
    }
}

#[test]
fn a_count_on_x_takes_any_field() {
    let count = r#","type":"quantitative","aggregate":"count""#;
    let json = line_of(GAP, count, "", "").replace(r#""field":"a""#, r#""field":"*""#);
    // r is there twice.
    assert_eq!(lines(&json), [vec![(0, 0), (0, 33), (60, 67)]]);
}

#[test]
fn an_unknown_field_on_x_is_an_error() {
    let json = line_of(THREE, NUMBER, "", "").replace(r#""field":"a""#, r#""field":"zz""#);
    let error = vegalite::parse(&json, false).err().unwrap_or_default();
    assert!(error.contains("encoding.x.field: no record has the field zz"));
}
