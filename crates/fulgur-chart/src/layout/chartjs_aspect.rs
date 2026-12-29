//! Chart.js canvas sizing with `maintainAspectRatio` (`helpers.dom` `getMaximumSize`).
//!
//! A responsive Chart.js chart fills the width of its container and takes
//! `width / aspectRatio` as its height. Where the container is lower than that, the
//! height is the container's and the width shrinks to keep the ratio. The spec's
//! `width` / `height` stand for the container; this module is the one place that turns
//! the container into the canvas size.

use crate::ir::{ChartJsCanvasFit, ChartSpec};

/// `Math.round(v * 10) / 10`.
fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// The canvas size Chart.js picks for a chart with `aspect_ratio` in a container of
/// `container_width` × `container_height` (`getMaximumSize` once the container has its
/// own height). A ratio of 0 or NaN keeps no ratio (it is falsy in JS).
pub(crate) fn fitted_size(
    container_width: f64,
    container_height: f64,
    aspect_ratio: f64,
) -> (f64, f64) {
    let keeps_ratio = aspect_ratio != 0.0 && !aspect_ratio.is_nan();
    let mut width = container_width.max(0.0);
    let mut height = if keeps_ratio {
        // JS `Math.max(0, NaN)` is NaN, which the `!height` check below treats as 0.
        let height = width / aspect_ratio;
        if height.is_nan() {
            0.0
        } else {
            height.max(0.0)
        }
    } else {
        container_height.max(0.0)
    };
    width = round1(width);
    height = round1(height);
    if width != 0.0 && height == 0.0 {
        // Chart.js issue 4659: a canvas with a width but no height is 2:1.
        height = round1(width / 2.0);
    }
    if keeps_ratio && container_height > 0.0 && height > container_height {
        height = container_height;
        width = round1((height * aspect_ratio).floor()).max(0.0);
    }
    (width, height)
}

/// Fit `spec`'s canvas into its Chart.js container, when it keeps an aspect ratio.
pub(crate) fn fit_canvas(spec: &mut ChartSpec) {
    if let Some(fit) = spec.chartjs_canvas_fit {
        let (width, height) =
            fitted_size(fit.container_width, fit.container_height, fit.aspect_ratio);
        spec.width = width;
        spec.height = height;
    }
}

/// Keep `aspect_ratio` for a chart whose container is its current `width` / `height`,
/// and fit its canvas. Non-finite sizes are left for the guard to reject.
pub(crate) fn set_container(spec: &mut ChartSpec, aspect_ratio: f64) {
    if !spec.width.is_finite() || !spec.height.is_finite() {
        return;
    }
    spec.chartjs_canvas_fit = Some(ChartJsCanvasFit {
        container_width: spec.width,
        container_height: spec.height,
        aspect_ratio,
    });
    fit_canvas(spec);
}

/// Resize the container of a Chart.js chart that keeps an aspect ratio, as the CLI and
/// bindings `width` / `height` do, and refit its canvas. Returns `false` for a chart
/// that keeps no ratio.
pub(crate) fn override_container(
    spec: &mut ChartSpec,
    width: Option<f64>,
    height: Option<f64>,
) -> bool {
    let Some(fit) = spec.chartjs_canvas_fit.as_mut() else {
        return false;
    };
    if let Some(width) = width {
        fit.container_width = width;
    }
    if let Some(height) = height {
        fit.container_height = height;
    }
    if !fit.container_width.is_finite() || !fit.container_height.is_finite() {
        // Leave the invalid size on the spec for the guard to reject.
        spec.width = fit.container_width;
        spec.height = fit.container_height;
        spec.chartjs_canvas_fit = None;
        return true;
    }
    fit_canvas(spec);
    true
}

#[cfg(test)]
mod tests {
    use super::fitted_size;

    #[test]
    fn matches_chartjs_in_a_fixed_container() {
        // Measured with Chart.js 4.6.2 in an 800×450 div.
        assert_eq!(fitted_size(800.0, 450.0, 2.0), (800.0, 400.0));
        assert_eq!(fitted_size(800.0, 450.0, 1.0), (450.0, 450.0));
        assert_eq!(fitted_size(800.0, 450.0, 3.0), (800.0, 266.7));
    }

    #[test]
    fn zero_or_nan_ratio_fills_the_container() {
        assert_eq!(fitted_size(800.0, 450.0, 0.0), (800.0, 450.0));
        assert_eq!(fitted_size(800.0, 450.0, f64::NAN), (800.0, 450.0));
    }

    #[test]
    fn negative_ratio_falls_back_to_two_to_one() {
        assert_eq!(fitted_size(800.0, 450.0, -1.0), (800.0, 400.0));
    }

    #[test]
    fn shrinks_width_with_floor() {
        // 450 * 1.7 = 765 → floor; 300 * 1.33 = 399 → 399.
        assert_eq!(fitted_size(800.0, 300.0, 1.33), (399.0, 300.0));
    }
}
