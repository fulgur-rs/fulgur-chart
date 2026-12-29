//! Chart.js `ticks.major.enabled`: on a time axis, a tick on the start of the next larger
//! common unit (Chart.js `determineMajorUnit`) takes that unit's display format. Expected
//! labels follow Chart.js 4.6.2 with chartjs-adapter-date-fns on the same specs.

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

fn time_chart(labels: &str, unit: &str, formats: &str, ticks: &str) -> Scene {
    scene(&format!(
        r#"{{"type":"line","width":800,"height":450,
            "data":{{"labels":{labels},"datasets":[{{"label":"A","data":[1,2,4,3]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{
              "x":{{"type":"time","time":{{"unit":"{unit}","displayFormats":{formats}}},
                   "ticks":{ticks}}}}}}}}}"#
    ))
}

const DAYS: &str = r#"["2024-01-25","2024-01-28","2024-02-01","2024-02-06"]"#;
const DAY_FORMATS: &str = r#"{"day":"%b %d","month":"%b %Y"}"#;

#[test]
fn month_start_takes_the_month_format_on_a_day_axis() {
    let scene = time_chart(DAYS, "day", DAY_FORMATS, r#"{"major":{"enabled":true}}"#);
    let labels = texts(&scene);
    assert!(labels.iter().any(|text| text == "Feb 2024"), "{labels:?}");
    assert!(!labels.iter().any(|text| text == "Feb 01"), "{labels:?}");
    assert!(labels.iter().any(|text| text == "Jan 28"), "{labels:?}");
}

#[test]
fn major_ticks_are_off_by_default() {
    for ticks in ["{}", r#"{"major":{}}"#, r#"{"major":{"enabled":false}}"#] {
        let scene = time_chart(DAYS, "day", DAY_FORMATS, ticks);
        let labels = texts(&scene);
        assert!(
            !labels.iter().any(|text| text == "Feb 2024"),
            "{ticks}: {labels:?}"
        );
    }
}

#[test]
fn major_ticks_without_a_major_format_take_the_adapter_default() {
    // Chart.js merges the date adapter's formats into `displayFormats`, so the month
    // start uses `MMM yyyy`.
    let scene = time_chart(
        DAYS,
        "day",
        r#"{"day":"%b %d"}"#,
        r#"{"major":{"enabled":true}}"#,
    );
    let labels = texts(&scene);
    assert!(labels.iter().any(|text| text == "Feb 2024"), "{labels:?}");
}

#[test]
fn month_axis_marks_year_starts() {
    let scene = time_chart(
        r#"["2023-10-01","2023-12-01","2024-02-01","2024-03-01"]"#,
        "month",
        r#"{"month":"%b","year":"%Y"}"#,
        r#"{"major":{"enabled":true}}"#,
    );
    let labels = texts(&scene);
    assert!(labels.iter().any(|text| text == "2024"), "{labels:?}");
    assert!(!labels.iter().any(|text| text == "Jan"), "{labels:?}");
    assert!(labels.iter().any(|text| text == "Dec"), "{labels:?}");
}

#[test]
fn strict_mode_checks_major_options() {
    for ticks in [r#"{"major":{"enabled":"yes"}}"#, r#"{"major":{"font":{}}}"#] {
        let json = format!(
            r#"{{"type":"line","data":{{"labels":{DAYS},"datasets":[{{"label":"A","data":[1,2,4,3]}}]}},
                "options":{{"scales":{{"x":{{"type":"time","ticks":{ticks}}}}}}}}}"#
        );
        assert!(chartjs::parse(&json, true).is_err(), "{ticks}");
    }
}

#[test]
fn a_single_timestamp_on_a_major_boundary_takes_the_major_format() {
    let scene = scene(&format!(
        r#"{{"type":"line","width":800,"height":450,
            "data":{{"labels":["2024-02-01"],"datasets":[{{"label":"A","data":[1]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{
              "x":{{"type":"time","time":{{"unit":"day","displayFormats":{DAY_FORMATS}}},
                   "ticks":{{"major":{{"enabled":true}}}}}}}}}}}}"#
    ));
    let labels = texts(&scene);
    assert!(labels.iter().any(|text| text == "Feb 2024"), "{labels:?}");
}
