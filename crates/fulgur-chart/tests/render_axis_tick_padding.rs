//! Chart.js tick marks (`grid.drawTicks`, `grid.tickLength`) and `ticks.padding`: the
//! labels sit `tickLength + padding` away from the axis. Expected offsets come from
//! Chart.js 4.6.2 label items on the same specs.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Anchor, Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn scene(scales: &str) -> Scene {
    let json = format!(
        r#"{{"type":"bar","data":{{"labels":["Jan","Feb","Mar"],"datasets":[{{"label":"A","data":[12,19,3]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{scales}}}}}"#
    );
    let spec = chartjs::parse(&json, true).unwrap();
    build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

/// Left and bottom edges of the plot, from the horizontal grid lines.
fn plot_left_bottom(scene: &Scene) -> (f64, f64) {
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Line { x1, x2, y1, y2, .. } if y1 == y2 && x2 - x1 > 100.0 => Some((*x1, *y1)),
            _ => None,
        })
        .fold(
            (f64::INFINITY, f64::NEG_INFINITY),
            |(left, bottom), (x, y)| (left.min(x), bottom.max(y)),
        )
}

/// `(x, y)` of the text primitive with this content and anchor.
fn label(scene: &Scene, content: &str, anchor: Anchor) -> (f64, f64) {
    scene
        .items
        .iter()
        .find_map(|prim| match prim {
            Prim::Text {
                x,
                y,
                anchor: a,
                content: c,
                ..
            } if c == content && *a == anchor => Some((*x, *y)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {content:?} label"))
}

/// Short tick marks left of the plot (horizontal lines ending on its left edge).
fn y_tick_marks(scene: &Scene, plot_left: f64) -> Vec<f64> {
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Line { x1, x2, y1, y2, .. }
                if y1 == y2 && (*x2 - plot_left).abs() < 1e-9 && *x1 < plot_left =>
            {
                Some(x2 - x1)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn default_labels_sit_past_8px_tick_marks_and_3px_padding() {
    let scene = scene("{}");
    let (left, bottom) = plot_left_bottom(&scene);
    let marks = y_tick_marks(&scene, left);
    assert!(!marks.is_empty());
    assert!(marks.iter().all(|length| (length - 8.0).abs() < 1e-9));
    let (x, _) = label(&scene, "10", Anchor::End);
    assert!(
        (left - x - 11.0).abs() < 1e-9,
        "label edge {x}, plot left {left}"
    );
    // The x label line is centred `gap + lineHeight / 2` below the axis.
    let (_, y) = label(&scene, "Jan", Anchor::Middle);
    assert!((y - bottom - (11.0 + 12.0 * (0.6 + 0.35))).abs() < 1e-9);
}

#[test]
fn ticks_padding_moves_labels_and_drop_ticks_keeps_only_the_padding() {
    let scene = scene(
        r#"{"x":{"ticks":{"padding":10}},"y":{"ticks":{"padding":10},"grid":{"drawTicks":false}}}"#,
    );
    let (left, bottom) = plot_left_bottom(&scene);
    assert!(y_tick_marks(&scene, left).is_empty());
    let (x, _) = label(&scene, "10", Anchor::End);
    assert!((left - x - 10.0).abs() < 1e-9);
    let (_, y) = label(&scene, "Jan", Anchor::Middle);
    assert!((y - bottom - (18.0 + 12.0 * (0.6 + 0.35))).abs() < 1e-9);
}

#[test]
fn ticks_padding_takes_room_from_the_plot() {
    let (narrow_left, narrow_bottom) = plot_left_bottom(&scene("{}"));
    let (wide_left, wide_bottom) = plot_left_bottom(&scene(
        r#"{"x":{"ticks":{"padding":10}},"y":{"ticks":{"padding":10}}}"#,
    ));
    // Chart.js pads both sides of the labels.
    assert!((wide_left - narrow_left - 14.0).abs() < 1e-9);
    assert!((narrow_bottom - wide_bottom - 14.0).abs() < 1e-9);
}

#[test]
fn hidden_grid_drops_tick_marks_but_draw_on_chart_area_false_keeps_them() {
    let hidden = scene(r#"{"y":{"grid":{"display":false}}}"#);
    let tick_count = |scene: &Scene| {
        scene
            .items
            .iter()
            .filter(|prim| {
                matches!(prim, Prim::Line { x1, x2, y1, y2, .. }
                    if y1 == y2 && (x2 - x1 - 8.0).abs() < 1e-9)
            })
            .count()
    };
    assert_eq!(tick_count(&hidden), 0);
    let off_area = scene(r#"{"y":{"grid":{"drawOnChartArea":false}}}"#);
    assert!(tick_count(&off_area) > 0);
}

#[test]
fn strict_mode_accepts_ticks_padding() {
    let json = r#"{"type":"line","data":{"labels":["a"],"datasets":[{"data":[1]}]},
        "options":{"scales":{"y":{"ticks":{"padding":6}}}}}"#;
    let spec = chartjs::parse(json, true).unwrap();
    assert_eq!(spec.y_axis.ticks.label_padding, Some(6.0));
}

#[test]
fn hidden_grid_keeps_the_tick_length_in_the_label_spacing() {
    // Chart.js 4.6.2: `ticks.padding: 10` puts the y labels 18px from the plot whether or
    // not `grid.display: false` hides the tick marks.
    let visible = scene(r#"{"x":{"ticks":{"padding":10}},"y":{"ticks":{"padding":10}}}"#);
    let hidden = scene(
        r#"{"x":{"ticks":{"padding":10},"grid":{"display":false}},
            "y":{"ticks":{"padding":10},"grid":{"display":false}}}"#,
    );
    let (label_x, _) = label(&hidden, "10", Anchor::End);
    let (_, label_y) = label(&hidden, "Jan", Anchor::Middle);
    let (left, bottom) = plot_left_bottom(&visible);
    assert!(
        (left - label_x - 18.0).abs() < 1e-9,
        "label edge {label_x}, plot left {left}"
    );
    assert!((label_y - bottom - (18.0 + 12.0 * (0.6 + 0.35))).abs() < 1e-9);
    assert_eq!(label(&visible, "10", Anchor::End).0, label_x);
}
