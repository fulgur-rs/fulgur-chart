//! Helpers shared by the layout tests.

use fulgur_chart::ir::ChartSpec;
use fulgur_chart::layout;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

/// Build a scene without the groups that place a Vega-Lite view on its canvas, beside its
/// legends and its axes on whole pixels, so that tests can look at the chart's own
/// primitives. Coordinates are those of the chart.
pub fn build_chart(spec: &ChartSpec, measurer: &TextMeasurer) -> Result<Scene, String> {
    let mut scene = layout::build_scene_checked(spec, measurer)?;
    scene.items = scene
        .items
        .into_iter()
        .flat_map(ungrouped)
        .flat_map(without_axis_groups)
        .collect();
    Ok(scene)
}

fn ungrouped(item: Prim) -> Vec<Prim> {
    match item {
        Prim::Group {
            clip: None,
            children,
            ..
        } => children,
        item => vec![item],
    }
}

fn without_axis_groups(item: Prim) -> Vec<Prim> {
    if holds_axes(&item) {
        ungrouped(item)
            .into_iter()
            .flat_map(without_axis_groups)
            .collect()
    } else {
        vec![item]
    }
}

/// Whether `item` is a group of axis parts, which Vega shifts by half a pixel, or has one.
fn holds_axes(item: &Prim) -> bool {
    matches!(item, Prim::Group { translate_x, translate_y, clip: None, children }
        if (*translate_x, *translate_y) == (0.5, 0.5) || children.iter().any(holds_axes))
}
