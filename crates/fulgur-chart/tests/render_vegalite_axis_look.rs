//! The default look of Vega-Lite axes (Vega's axis config) in every layout that draws them.
#![cfg(feature = "vegalite")]

use crate::support;

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::Color;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

fn items(spec: &str) -> Vec<Prim> {
    let spec = vegalite::parse(spec, true).expect("spec parses");
    support::build_chart(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .unwrap()
        .items
}

fn gray(level: u8) -> Color {
    Color {
        r: level,
        g: level,
        b: level,
        a: 1.0,
    }
}

/// Lines of a color as (x1, y1, x2, y2).
fn lines(items: &[Prim], color: Color) -> Vec<(f64, f64, f64, f64)> {
    items
        .iter()
        .filter_map(|item| match item {
            Prim::Line {
                x1,
                y1,
                x2,
                y2,
                stroke,
                ..
            } if *stroke == color => Some((*x1, *y1, *x2, *y2)),
            _ => None,
        })
        .collect()
}

const DATA: &str = r#""width":200,"height":120,
    "data":{"values":[{"g":"A","v":24,"w":28},{"g":"A","v":26,"w":30},{"g":"B","v":31,"w":36}]}"#;

fn vertical(mark: &str, extra: &str) -> String {
    format!(
        r#"{{"mark":"{mark}",{DATA},"encoding":{{
          "x":{{"field":"g","type":"nominal"}},"y":{{"field":"v","type":"quantitative"}}{extra}}}}}"#
    )
}

fn horizontal(mark: &str, extra: &str) -> String {
    format!(
        r#"{{"mark":"{mark}",{DATA},"encoding":{{
          "y":{{"field":"g","type":"nominal"}},"x":{{"field":"v","type":"quantitative"}}{extra}}}}}"#
    )
}

/// Axis lines, tick marks of 5px, 10px black labels and grid lines on the quantitative
/// axis only.
fn check(name: &str, spec: &str, vertical: bool) {
    let items = items(spec);
    let dark = lines(&items, gray(0x88));
    let (axis_lines, ticks): (Vec<_>, Vec<_>) = dark
        .into_iter()
        .partition(|(x1, y1, x2, y2)| (x1 - x2).abs().max((y1 - y2).abs()) > 50.0);
    assert_eq!(axis_lines.len(), 2, "{name}: {axis_lines:?}");
    assert!(
        ticks
            .iter()
            .all(|(x1, y1, x2, y2)| ((x1 - x2).abs() + (y1 - y2).abs() - 5.0).abs() < 1e-6),
        "{name}: {ticks:?}"
    );
    // Two category ticks, the rest along the quantitative axis.
    let category = ticks
        .iter()
        .filter(|(x1, _, x2, _)| (x1 == x2) == vertical)
        .count();
    assert_eq!(category, 2, "{name}: {ticks:?}");
    let grid = lines(&items, gray(0xdd));
    assert_eq!(grid.len(), ticks.len() - 2, "{name}: {grid:?}");
    assert!(
        grid.iter().all(|(_, y1, _, y2)| (y1 == y2) == vertical),
        "{name}: {grid:?}"
    );
    for label in ["A", "B", "20"] {
        assert!(
            items.iter().any(|item| matches!(item,
                Prim::Text { content, size, fill, .. }
                    if content == label && *size == 10.0 && *fill == gray(0))),
            "{name}: label {label}"
        );
    }
}

#[test]
fn vertical_charts_draw_vega_axes() {
    for (mark, extra) in [
        ("bar", ""),
        ("line", ""),
        ("point", ""),
        ("tick", ""),
        ("boxplot", ""),
        ("errorbar", r#","y2":{"field":"w"}"#),
        ("rule", r#","y2":{"field":"w"}"#),
    ] {
        check(mark, &vertical(mark, extra), true);
    }
}

#[test]
fn horizontal_charts_draw_vega_axes() {
    for (mark, extra) in [
        ("bar", ""),
        ("point", ""),
        ("tick", ""),
        ("boxplot", ""),
        ("errorbar", r#","x2":{"field":"w"}"#),
        ("rule", r#","x2":{"field":"w"}"#),
    ] {
        check(mark, &horizontal(mark, extra), false);
    }
}

#[test]
fn heatmaps_draw_axes_without_grid_lines() {
    let items = items(
        r#"{"mark":"rect","width":120,"height":120,
          "data":{"values":[{"x":"a","y":"p","v":1},{"x":"b","y":"q","v":2}]},
          "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"nominal"},
                      "color":{"field":"v","type":"quantitative"}}}"#,
    );
    // Two axis lines and two tick marks on each.
    assert_eq!(lines(&items, gray(0x88)).len(), 6);
    assert!(lines(&items, gray(0xdd)).is_empty());
}

#[test]
fn binned_axes_have_no_grid_lines_unless_configured() {
    let histogram = |config: &str| {
        format!(
            r#"{{"mark":"bar","width":200,"height":120{config},
              "data":{{"values":[{{"v":1}},{{"v":4}},{{"v":9}}]}},
              "encoding":{{"x":{{"field":"v","bin":true,"type":"quantitative"}},"y":{{"aggregate":"count","type":"quantitative"}}}}}}"#
        )
    };
    let vertical_grid = |spec: &str| {
        lines(&items(spec), gray(0xdd))
            .into_iter()
            .filter(|(x1, _, x2, _)| x1 == x2)
            .count()
    };
    assert_eq!(vertical_grid(&histogram("")), 0);
    assert!(vertical_grid(&histogram(r#","config":{"axis":{"grid":true}}"#)) > 0);
}

#[test]
fn an_axis_line_can_be_turned_off_on_both_axes() {
    let spec = |domain: bool| {
        format!(
            r#"{{"mark":"bar",{DATA},"encoding":{{
              "x":{{"field":"g","type":"nominal","axis":{{"domain":{domain}}}}},
              "y":{{"field":"v","type":"quantitative","axis":{{"domain":{domain}}}}}}}}}"#
        )
    };
    let long = |spec: &str| {
        lines(&items(spec), gray(0x88))
            .into_iter()
            .filter(|(x1, y1, x2, y2)| (x1 - x2).abs().max((y1 - y2).abs()) > 50.0)
            .count()
    };
    assert_eq!(long(&spec(true)), 2);
    assert_eq!(long(&spec(false)), 0);
}

#[test]
fn band_axes_draw_grid_lines_when_asked() {
    for (category, value) in [("x", "y"), ("y", "x")] {
        let spec = format!(
            r#"{{"mark":"bar",{DATA},"config":{{"view":{{"stroke":null}}}},"encoding":{{
              "{category}":{{"field":"g","type":"nominal","axis":{{"grid":true}}}},
              "{value}":{{"field":"v","type":"quantitative","axis":{{"grid":false}}}}}}}}"#
        );
        // Vertical bars draw their category grid as one path.
        let items = items(&spec);
        let found = lines(&items, gray(0xdd)).len()
            + items
                .iter()
                .filter_map(|item| match item {
                    Prim::Path {
                        d,
                        stroke: Some(stroke),
                        ..
                    } if *stroke == gray(0xdd) => Some(d.matches('M').count()),
                    _ => None,
                })
                .sum::<usize>();
        assert_eq!(found, 2, "{category}");
    }
}

#[test]
fn the_axis_config_turns_every_grid_on_or_off() {
    for mark in ["bar", "boxplot", "point", "tick", "rule"] {
        for (category, value) in [("x", "y"), ("y", "x")] {
            // Whether the axes of (category, value) have grid lines.
            let grids = |config: &str| {
                let spec = vegalite::parse(
                    &format!(
                        r#"{{"mark":"{mark}",{DATA}{config},"encoding":{{
                          "{category}":{{"field":"g","type":"nominal"}},
                          "{value}":{{"field":"v","type":"quantitative"}}}}}}"#
                    ),
                    false,
                )
                .unwrap();
                let (x, y) = (spec.x_axis.grid.display, spec.y_axis.grid.display);
                if category == "x" { (x, y) } else { (y, x) }
            };
            let config = |grid: bool| format!(r#","config":{{"axis":{{"grid":{grid}}}}}"#);
            assert_eq!(grids(""), (false, true), "{mark} {category}");
            assert_eq!(grids(&config(true)), (true, true), "{mark} {category}");
            assert_eq!(grids(&config(false)), (false, false), "{mark} {category}");
        }
    }
    // A channel without a field has no axis, so no grid either.
    let spec = format!(
        r#"{{"mark":"tick",{DATA},"config":{{"axis":{{"grid":true}}}},
          "encoding":{{"y":{{"field":"v","type":"quantitative"}}}}}}"#
    );
    let vertical = |(x1, _, x2, _): &(f64, f64, f64, f64)| x1 == x2;
    assert!(!lines(&items(&spec), gray(0xdd)).iter().any(vertical));
}

#[test]
fn layered_text_marks_keep_the_axis_titles_apart() {
    let spec = r#"{"width":200,"height":120,
      "data":{"values":[{"g":"A","v":24},{"g":"B","v":31}]},
      "layer":[
        {"mark":"rule","encoding":{"x":{"field":"g","type":"nominal"},"y":{"field":"v","type":"quantitative"}}},
        {"mark":"text","encoding":{"x":{"field":"g","type":"nominal"},"y":{"field":"v","type":"quantitative"},"text":{"field":"g"}}}]}"#;
    fn count(items: &[Prim], wanted: &str) -> usize {
        items
            .iter()
            .map(|item| match item {
                Prim::Group { children, .. } => count(children, wanted),
                Prim::Text { content, .. } => usize::from(content == wanted),
                Prim::StyledText(text) => usize::from(text.content == wanted),
                _ => 0,
            })
            .sum()
    }
    let items = items(spec);
    assert_eq!(count(&items, "v"), 1);
    // The tick label and the mark.
    assert_eq!(count(&items, "A"), 2);
}
