//! Helpers shared by the layout tests.

use fulgur_chart::ir::ChartSpec;
use fulgur_chart::layout;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

/// Build a scene without the group that places a Vega-Lite view on its canvas, so that
/// tests can look at the chart's own primitives. Coordinates are those of the chart.
pub fn build_chart(spec: &ChartSpec, measurer: &TextMeasurer) -> Result<Scene, String> {
    let mut scene = layout::build_scene_checked(spec, measurer)?;
    scene.items = scene
        .items
        .into_iter()
        .flat_map(|item| match item {
            Prim::Group {
                clip: None,
                children,
                ..
            } => children,
            item => vec![item],
        })
        .collect();
    Ok(scene)
}
