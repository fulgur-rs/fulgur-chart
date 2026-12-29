//! The Chart.js Colors plugin (`options.plugins.colors`), checked against Chart.js 4.6.2.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::{ChartSpec, Color};

const BLUE: (u8, u8, u8) = (54, 162, 235);
const RED: (u8, u8, u8) = (255, 99, 132);
const ORANGE: (u8, u8, u8) = (255, 159, 64);
const YELLOW: (u8, u8, u8) = (255, 205, 86);
const GREEN: (u8, u8, u8) = (75, 192, 192);
const PURPLE: (u8, u8, u8) = (153, 102, 255);

fn parse(json: &str) -> ChartSpec {
    chartjs::parse(json, true).unwrap()
}

fn rgba(color: Color) -> (u8, u8, u8, f32) {
    (color.r, color.g, color.b, color.a)
}

fn with_alpha((r, g, b): (u8, u8, u8), a: f32) -> (u8, u8, u8, f32) {
    (r, g, b, a)
}

const GREY: (u8, u8, u8, f32) = (0, 0, 0, 0.1);

#[test]
fn pie_rings_continue_the_palette() {
    let spec = parse(
        r#"{"type":"doughnut","data":{"labels":["a","b","c"],"datasets":[{"data":[1,2,3]},{"data":[3,2,1]}]}}"#,
    );
    let fills = |i: usize| {
        spec.series[i]
            .fill
            .iter()
            .copied()
            .map(rgba)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        fills(0),
        [BLUE, RED, ORANGE].map(|c| with_alpha(c, 1.0)).to_vec()
    );
    assert_eq!(
        fills(1),
        [YELLOW, GREEN, PURPLE].map(|c| with_alpha(c, 1.0)).to_vec()
    );
}

#[test]
fn polar_area_slices_are_half_transparent() {
    let spec = parse(
        r#"{"type":"polarArea","data":{"labels":["a","b","c"],"datasets":[{"data":[1,2,3]}]}}"#,
    );
    let fills: Vec<_> = spec.series[0].fill.iter().copied().map(rgba).collect();
    assert_eq!(
        fills,
        [BLUE, RED, ORANGE].map(|c| with_alpha(c, 0.5)).to_vec()
    );
}

#[test]
fn a_colored_ring_leaves_the_other_rings_grey() {
    let spec = parse(
        r#"{"type":"pie","data":{"labels":["a","b"],"datasets":[{"data":[1,2]},{"data":[3,2],"backgroundColor":["red","blue"]}]}}"#,
    );
    assert!(spec.series[0].fill.iter().all(|c| rgba(*c) == GREY));
    assert_eq!(rgba(spec.series[1].fill[0]), (255, 0, 0, 1.0));
}

#[test]
fn an_empty_color_string_sets_no_color() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]},{"data":[2],"backgroundColor":""}]}}"#,
    );
    assert_eq!(rgba(spec.series[0].fill[0]), with_alpha(BLUE, 0.5));
    assert_eq!(rgba(spec.series[1].stroke[0]), with_alpha(RED, 1.0));
}

#[test]
fn disabled_plugin_leaves_every_color_grey() {
    for colors in [r#"{"enabled":false}"#, "false"] {
        let spec = parse(&format!(
            r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[{{"data":[1]}},{{"data":[2]}}]}},"options":{{"plugins":{{"colors":{colors}}}}}}}"#
        ));
        for series in &spec.series {
            assert_eq!(rgba(series.fill[0]), GREY, "{colors}");
            assert_eq!(rgba(series.stroke[0]), GREY, "{colors}");
        }
    }
    let pie = parse(
        r#"{"type":"pie","data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},"options":{"plugins":{"colors":{"enabled":false}}}}"#,
    );
    assert!(pie.series[0].fill.iter().all(|c| rgba(*c) == GREY));
    let nulls = parse(
        r#"{"type":"pie","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"backgroundColor":null}]},"options":{"plugins":{"colors":false}}}"#,
    );
    assert!(nulls.series[0].fill.iter().all(|c| rgba(*c) == GREY));
    for chart in ["boxplot", "violin", "horizontalViolin"] {
        let spec = parse(&format!(
            r#"{{"type":"{chart}","data":{{"labels":["a"],"datasets":[{{"data":[[1,2,3]]}}]}},"options":{{"plugins":{{"colors":false}}}}}}"#
        ));
        assert_eq!(rgba(spec.series[0].fill[0]), GREY, "{chart}");
        assert_eq!(rgba(spec.series[0].stroke[0]), GREY, "{chart}");
    }
    for chart in ["outlabeledPie", "outlabeledDoughnut"] {
        let spec = parse(&format!(
            r#"{{"type":"{chart}","data":{{"labels":["a","b"],"datasets":[{{"data":[1,2]}}]}},"options":{{"plugins":{{"colors":false}}}}}}"#
        ));
        assert!(
            spec.series[0].fill.iter().all(|c| rgba(*c) == GREY),
            "{chart}"
        );
    }
}

#[test]
fn force_override_replaces_the_dataset_colors() {
    let spec = parse(
        r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[1,2]},{"data":[3,2],"borderColor":"red","backgroundColor":"green"}]},"options":{"plugins":{"colors":{"forceOverride":true}}}}"#,
    );
    assert_eq!(rgba(spec.series[0].stroke[0]), with_alpha(BLUE, 1.0));
    assert_eq!(rgba(spec.series[1].stroke[0]), with_alpha(RED, 1.0));
    assert_eq!(rgba(spec.series[1].fill[0]), with_alpha(RED, 0.5));
}

#[test]
fn force_override_beats_element_colors_and_counts_across_rings() {
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]}]},"options":{"elements":{"bar":{"backgroundColor":"red"}},"plugins":{"colors":{"forceOverride":true}}}}"#,
    );
    assert_eq!(rgba(spec.series[0].fill[0]), with_alpha(BLUE, 0.5));
    let doughnut = parse(
        r#"{"type":"doughnut","data":{"labels":["a","b","c"],"datasets":[{"data":[1,2,3],"backgroundColor":"red"},{"data":[3,2,1]}]},"options":{"plugins":{"colors":{"forceOverride":true}}}}"#,
    );
    let fills: Vec<_> = doughnut.series[1].fill.iter().copied().map(rgba).collect();
    assert_eq!(
        fills,
        [YELLOW, GREEN, PURPLE].map(|c| with_alpha(c, 1.0)).to_vec()
    );
    let first: Vec<_> = doughnut.series[0].fill.iter().copied().map(rgba).collect();
    assert_eq!(
        first,
        [BLUE, RED, ORANGE].map(|c| with_alpha(c, 1.0)).to_vec()
    );
    let outlabeled = parse(
        r#"{"type":"outlabeledDoughnut","data":{"labels":["a","b","c"],"datasets":[{"data":[1,2,3]}]},"options":{"plugins":{"colors":{"forceOverride":true}}}}"#,
    );
    let fills: Vec<_> = outlabeled.series[0]
        .fill
        .iter()
        .copied()
        .map(rgba)
        .collect();
    assert_eq!(
        fills,
        [BLUE, RED, ORANGE].map(|c| with_alpha(c, 1.0)).to_vec()
    );
}

#[test]
fn force_override_recolors_horizontal_violins() {
    let spec = parse(
        r#"{"type":"horizontalViolin","data":{"labels":["a"],"datasets":[{"data":[[1,2,3]],"backgroundColor":"red","borderColor":"green"}]},"options":{"plugins":{"colors":{"forceOverride":true}}}}"#,
    );
    assert_eq!(rgba(spec.series[0].fill[0]), with_alpha(BLUE, 0.5));
    assert_eq!(rgba(spec.series[0].stroke[0]), with_alpha(BLUE, 1.0));
}

#[test]
fn null_plugin_options_stand_the_plugin_down() {
    // Chart.js skips a plugin whose options are null, and `enabled: null` is falsy.
    for colors in ["null", r#"{"enabled":null}"#] {
        let spec = parse(&format!(
            r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[{{"data":[1]}}]}},"options":{{"plugins":{{"colors":{colors}}}}}}}"#
        ));
        assert_eq!(rgba(spec.series[0].fill[0]), GREY, "{colors}");
    }
    // `forceOverride: null` is false.
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1],"backgroundColor":"red"}]},"options":{"plugins":{"colors":{"forceOverride":null}}}}"#,
    );
    assert_eq!(rgba(spec.series[0].fill[0]), (255, 0, 0, 1.0));
}

#[test]
fn an_empty_pie_color_takes_the_palette_per_slice() {
    let spec = parse(
        r#"{"type":"pie","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"backgroundColor":""}]}}"#,
    );
    let fills: Vec<_> = spec.series[0].fill.iter().copied().map(rgba).collect();
    assert_eq!(fills, [BLUE, RED].map(|c| with_alpha(c, 1.0)).to_vec());
}

#[test]
fn strict_mode_checks_the_plugin_options() {
    let chart = |colors: &str| {
        format!(
            r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[{{"data":[1]}}]}},"options":{{"plugins":{{"colors":{colors}}}}}}}"#
        )
    };
    assert!(chartjs::parse(&chart(r#"{"enabled":true,"forceOverride":false}"#), true).is_ok());
    assert!(chartjs::parse(&chart("true"), true).is_ok());
    assert!(chartjs::parse(&chart(r#"{"enable":true}"#), true).is_err());
    assert!(chartjs::parse(&chart(r#"{"enabled":"yes"}"#), true).is_err());
    assert!(chartjs::parse(&chart("1"), true).is_err());
    let sparkline = r#"{"type":"sparkline","data":{"labels":["a"],"datasets":[{"data":[1]}]},"options":{"plugins":{"colors":{"enabled":false}}}}"#;
    assert!(chartjs::parse(sparkline, true).is_err());
    let outlabeled = r#"{"type":"outlabeledPie","data":{"labels":["a"],"datasets":[{"data":[1]}]},"options":{"plugins":{"colors":{"enabled":false}}}}"#;
    assert!(chartjs::parse(outlabeled, true).is_ok());
    // Lenient parsing reads what it can.
    assert!(chartjs::parse(&chart(r#"{"enable":true}"#), false).is_ok());
}

#[test]
fn an_empty_color_takes_no_palette_with_the_plugin_off() {
    let spec = parse(
        r#"{"type":"pie","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"backgroundColor":""}]},"options":{"plugins":{"colors":false}}}"#,
    );
    let series = &spec.series[0];
    assert_eq!(
        (rgba(series.fill_at(0)), rgba(series.fill_at(1))),
        (GREY, GREY)
    );
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1],"backgroundColor":"","borderColor":""}]},"options":{"plugins":{"colors":{"enabled":false}}}}"#,
    );
    assert_eq!(rgba(spec.series[0].fill[0]), GREY);
    assert_eq!(rgba(spec.series[0].stroke[0]), GREY);
}

#[test]
fn an_unparsed_color_in_an_array_takes_no_palette_with_the_plugin_off() {
    let spec = parse(
        r#"{"type":"pie","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"backgroundColor":["","red"]}]},"options":{"plugins":{"colors":false}}}"#,
    );
    let series = &spec.series[0];
    assert_eq!(rgba(series.fill_at(0)), GREY);
    assert_eq!(rgba(series.fill_at(1)), (255, 0, 0, 1.0));
    let spec = parse(
        r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"backgroundColor":["","red"],"borderColor":["",""]}]},"options":{"plugins":{"colors":false}}}"#,
    );
    let series = &spec.series[0];
    assert_eq!(rgba(series.fill_at(0)), GREY);
    assert_eq!(rgba(series.stroke_at(0)), GREY);
    assert_eq!(rgba(series.stroke_at(1)), GREY);
}
