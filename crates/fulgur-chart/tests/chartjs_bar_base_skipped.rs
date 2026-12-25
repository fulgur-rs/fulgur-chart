//! Chart.js bar dataset `base`, `borderSkipped`, `grouped` and `skipNull` options.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::{BarBorderSkipped, ChartSpec};

fn parse(json: &str, strict: bool) -> Result<ChartSpec, String> {
    chartjs::parse(json, strict).map_err(|error| error.to_string())
}

fn skipped(value: &str) -> Option<BarBorderSkipped> {
    let spec = parse(
        &format!(
            r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[{{"data":[1],"borderSkipped":{value}}}]}}}}"#
        ),
        true,
    )
    .unwrap_or_else(|error| panic!("{value}: {error}"));
    spec.series[0]
        .bar_geometry
        .and_then(|geometry| geometry.border_skipped)
}

#[test]
fn border_skipped_accepts_flags_and_edges() {
    assert_eq!(skipped("false"), Some(BarBorderSkipped::None));
    assert_eq!(skipped("true"), Some(BarBorderSkipped::All));
    assert_eq!(skipped(r#""start""#), Some(BarBorderSkipped::Start));
    assert_eq!(skipped(r#""end""#), Some(BarBorderSkipped::End));
    assert_eq!(skipped(r#""middle""#), Some(BarBorderSkipped::Middle));
    assert_eq!(skipped(r#""bottom""#), Some(BarBorderSkipped::Bottom));
    assert_eq!(skipped(r#""left""#), Some(BarBorderSkipped::Left));
    assert_eq!(skipped(r#""top""#), Some(BarBorderSkipped::Top));
    assert_eq!(skipped(r#""right""#), Some(BarBorderSkipped::Right));
}

#[test]
fn border_skipped_rejects_unknown_edges() {
    let error = parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1],"borderSkipped":"centre"}]}}"#,
        false,
    )
    .unwrap_err();
    assert!(error.contains("BorderSkipped"), "{error}");
}

#[test]
fn base_is_read_for_bar_datasets_in_strict_mode() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[
          {"data":[1],"base":2.5},
          {"type":"line","data":[1],"base":2}
        ]}}"#,
        true,
    )
    .unwrap();
    assert_eq!(
        spec.series[0]
            .bar_geometry
            .and_then(|geometry| geometry.base),
        Some(2.5)
    );
    // Only bar datasets draw from a base.
    assert_eq!(spec.series[1].bar_geometry, None);
}

#[test]
fn line_root_bar_datasets_accept_both_options() {
    let spec = parse(
        r#"{"type":"line","data":{"labels":["a"],"datasets":[
          {"type":"bar","data":[1],"base":1,"borderSkipped":"middle"},
          {"data":[2]}
        ]}}"#,
        true,
    )
    .unwrap();
    let geometry = spec.series[0].bar_geometry.unwrap();
    assert_eq!(geometry.base, Some(1.0));
    assert_eq!(geometry.border_skipped, Some(BarBorderSkipped::Middle));
}

#[test]
fn grouped_and_skip_null_are_read_for_bar_datasets() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[
          {"data":[1],"grouped":false,"skipNull":true},
          {"data":[1],"grouped":true,"skipNull":false}
        ]}}"#,
        true,
    )
    .unwrap();
    let geometry = spec.series[0].bar_geometry.unwrap();
    assert!(geometry.ungrouped && geometry.skip_null);
    // The defaults leave the dataset without geometry options.
    assert_eq!(spec.series[1].bar_geometry, None);
}
