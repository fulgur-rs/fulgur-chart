//! Chart.js `options.layout.padding`: the chart is laid out in the canvas less the padding
//! and moved in by the left and top sides. Everything Chart.js lays out, titles and the
//! legend included, sits inside the padding.

use crate::ir::{ChartSpec, LayoutPadding, SizeMode};

/// The output can grow by the padding past the chart's own size; bound it like the title
/// boxes bound theirs.
const MAX_OUTPUT_DIMENSION: f64 = crate::guard::DEFAULT_MAX_DIMENSION_PX * 3.0;

/// The padding of `spec` when it moves or resizes anything.
pub(crate) fn padding(spec: &ChartSpec) -> Option<LayoutPadding> {
    spec.layout_padding.filter(|padding| {
        [padding.top, padding.right, padding.bottom, padding.left]
            .iter()
            .all(|side| side.is_finite())
            && *padding != LayoutPadding::default()
    })
}

/// The chart drawn inside the padding: on a canvas it gets the canvas less the padding
/// (never below zero, as in Chart.js); other size modes keep their size and the output
/// grows instead. The theme background is left to the padded chart, which fills it
/// behind the padding too.
pub(crate) fn inner_spec(spec: &ChartSpec, padding: LayoutPadding) -> ChartSpec {
    let mut child = spec.clone();
    child.layout_padding = None;
    // The padding counts toward the room `autoPadding` keeps from the canvas edges.
    child.chartjs_auto_padding = spec.chartjs_auto_padding.map(|auto| {
        let outside = auto.outside;
        crate::ir::ChartJsAutoPadding {
            outside: LayoutPadding {
                top: outside.top + padding.top,
                right: outside.right + padding.right,
                bottom: outside.bottom + padding.bottom,
                left: outside.left + padding.left,
            },
            ..auto
        }
    });
    child.theme.background = None;
    if matches!(spec.size_mode, SizeMode::Canvas) {
        child.width = (spec.width - padding.width()).max(0.0);
        child.height = (spec.height - padding.height()).max(0.0);
    }
    child
}

/// The output size of a padded chart whose inner chart is `inner_width` x `inner_height`.
pub(crate) fn output_size(
    spec: &ChartSpec,
    padding: LayoutPadding,
    inner_width: f64,
    inner_height: f64,
) -> (f64, f64) {
    if matches!(spec.size_mode, SizeMode::Canvas) {
        return (spec.width, spec.height);
    }
    let grow = |inner: f64, sides: f64| (inner + sides).clamp(0.0, MAX_OUTPUT_DIMENSION);
    (
        grow(inner_width, padding.width()),
        grow(inner_height, padding.height()),
    )
}
