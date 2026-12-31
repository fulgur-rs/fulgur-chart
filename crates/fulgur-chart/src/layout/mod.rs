//! IR(ChartSpec) → Scene のレイアウト。チャート種別ごとに分岐。

pub mod bar;
pub mod boxplot;
pub(crate) mod chartjs_annotation;
pub(crate) mod chartjs_aspect;
pub(crate) mod chartjs_financial;
pub(crate) mod chartjs_legend;
pub(crate) mod chartjs_padding;
pub(crate) mod chartjs_radial;
pub(crate) mod chartjs_spline;
pub(crate) mod chartjs_time;
pub(crate) mod chartjs_title;
pub mod common;
mod d3_arc;
mod d3_curve;
pub(crate) mod datalabels;
mod decimate;
pub(crate) mod error_mark;
pub mod gauge;
#[cfg(feature = "geo")]
pub mod geoshape;
pub mod line;
pub mod matrix;
pub(crate) mod matrix_cells;
pub mod mixed;
pub mod monotone;
pub mod outlabeled_pie;
pub mod pie;
pub mod polar_area;
pub mod progress;
pub mod radar;
pub mod sankey;
pub mod scatter;
pub mod sparkline;
pub mod treemap;
pub(crate) mod vega_axes;
mod vega_bar;
pub(crate) mod vega_boxplot;
pub(crate) mod vega_composition;
pub(crate) mod vega_composition_frame;
mod vega_facet;
pub(crate) mod vega_frame;
mod vega_grid;
pub(crate) mod vega_legend;
mod vega_path;
pub mod vega_rect;
pub(crate) mod vega_rule;
pub(crate) mod vega_text;
pub(crate) mod vega_tick;
mod vega_trail;
pub(crate) mod vega_view;
pub mod violin;
pub mod wordcloud;

use crate::ir::{ChartKind, ChartSpec, SizeMode};
use crate::scene::{Prim, Scene};
use crate::text::TextMeasurer;

/// 描画結果全体の寸法（SVG の user unit、scale 1.0 の px）。
///
/// 軸・凡例・タイトルを含む外寸で、[`Scene`] の `width` / `height` と一致する。
/// SVG の `width` / `height` 属性は、この値を小数第 2 位に丸めたもの。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartSize {
    pub width: f64,
    pub height: f64,
}

impl ChartSize {
    /// `scale` 適用後の PNG/WebP のピクセル寸法 `(幅, 高さ)`。
    ///
    /// ラスタ出力と同じ規則を使う。`scale` が 0 以下または NaN なら 1.0 とみなし、
    /// 各辺は四捨五入して最低 1 px、`u32` の範囲で飽和する。
    pub fn pixel_dimensions(self, scale: f32) -> (u32, u32) {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        let to_px = |length: f64| (length as f32 * scale).round().max(1.0) as u32;
        (to_px(self.width), to_px(self.height))
    }
}

/// [`Scene`] を組み立てずに、描画結果全体の寸法を求める。
///
/// `spec.width` / `spec.height` は `SizeMode::PlotArea` ではプロット領域の寸法なので、
/// 出力の外寸が必要な呼び出し元はこの関数を使う。`spec` は検証しない。未検証の入力には
/// [`crate::render::chart_size_with_font_and_limits`] を使う。
pub fn chart_size(spec: &ChartSpec, m: &TextMeasurer) -> ChartSize {
    // The size of a chart past the image limit is still reported.
    let unlimited = crate::guard::InputLimits {
        max_dimension_px: f64::INFINITY,
        ..Default::default()
    };
    if let Some(Ok(scene)) = framed_scene(spec, m, &unlimited) {
        return ChartSize {
            width: scene.width,
            height: scene.height,
        };
    }
    estimated_chart_size(spec, m)
}

/// [`chart_size`] for callers that check the size: a chart that cannot be laid out within
/// `limits` is an error instead of an estimate.
pub(crate) fn checked_chart_size(
    spec: &ChartSpec,
    m: &TextMeasurer,
    limits: &crate::guard::InputLimits,
) -> Result<ChartSize, String> {
    let Some(scene) = framed_scene(spec, m, limits) else {
        return Ok(estimated_chart_size(spec, m));
    };
    let scene = scene?;
    Ok(ChartSize {
        width: scene.width,
        height: scene.height,
    })
}

/// Whether the image of a chart is fitted to what is drawn around its Vega-Lite views.
pub(crate) fn is_framed(spec: &ChartSpec) -> bool {
    matches!(spec.kind, ChartKind::VegaComposition(_)) || vega_frame::view_frame(spec).is_some()
}

/// The scene of a chart whose image is fitted to its Vega-Lite views, or `None` for charts
/// laid out on a given canvas.
fn framed_scene(
    spec: &ChartSpec,
    m: &TextMeasurer,
    limits: &crate::guard::InputLimits,
) -> Option<Result<Scene, String>> {
    if let ChartKind::VegaComposition(root) = &spec.kind {
        return Some(vega_composition_frame::build(spec, root, m, limits));
    }
    let frame = vega_frame::view_frame(spec)?;
    Some(vega_frame::build(spec, frame, m, limits).map(|framed| framed.scene))
}

/// [`chart_size`] without building the scene: a Vega-Lite view gets the canvas its
/// layout draws on instead of the one fitted to what is drawn.
fn estimated_chart_size(spec: &ChartSpec, m: &TextMeasurer) -> ChartSize {
    if let Some(padding) = chartjs_padding::padding(spec) {
        let inner = estimated_chart_size(&chartjs_padding::inner_spec(spec, padding), m);
        let (width, height) =
            chartjs_padding::output_size(spec, padding, inner.width, inner.height);
        return ChartSize { width, height };
    }
    let base = chart_size_without_titles(spec, m);
    chartjs_title::chartjs_title_layout(spec, base.width, base.height).map_or(base, |layout| {
        ChartSize {
            width: layout.scene_width,
            height: layout.scene_height,
        }
    })
}

/// Draw a Chart.js chart on a canvas of exactly its `width` / `height`, as a
/// non-responsive chart (`responsive: false`) does: `aspectRatio` no longer shrinks the
/// canvas inside the size. QuickChart renders this way (chartjs-node-canvas sets
/// `responsive: false`), so the QuickChart-compatible server calls this after parsing.
pub fn use_fixed_chartjs_canvas(spec: &mut ChartSpec) {
    if let Some(fit) = spec.chartjs_canvas_fit.take() {
        spec.width = fit.container_width;
        spec.height = fit.container_height;
    }
}

/// Override a chart's output size, as the CLI and bindings `width` / `height` options do.
///
/// The options are the size of the whole image. A Chart.js chart that keeps its aspect
/// ratio (`maintainAspectRatio`) takes them as the size of its container instead, and its
/// canvas keeps the ratio inside it. A Vega-Lite unit spec sizes its view or
/// plot area instead (`SizeMode::VegaView` / `SizeMode::PlotArea`), so it turns into a
/// canvas of the given size; a side left out keeps the size the view would have produced. A spec that fails the default
/// input limits only takes the given values, since the guard rejects it afterwards.
pub fn override_output_size(spec: &mut ChartSpec, width: Option<f64>, height: Option<f64>) {
    override_output_size_with_font(spec, width, height, crate::font::DEFAULT_FONT);
}

/// [`override_output_size`] measuring a left-out side with `font_bytes`, the font the
/// chart is rendered with.
pub fn override_output_size_with_font(
    spec: &mut ChartSpec,
    width: Option<f64>,
    height: Option<f64>,
    font_bytes: &[u8],
) {
    override_output_size_with_font_and_limits(
        spec,
        width,
        height,
        font_bytes,
        &crate::guard::InputLimits::default(),
    );
}

/// [`override_output_size_with_font`] for a chart validated against `limits` instead of
/// the defaults: the natural size of a side left out is resolved under the same limits
/// (with the image-size limit doubled, since the override may bring that side back).
pub fn override_output_size_with_font_and_limits(
    spec: &mut ChartSpec,
    width: Option<f64>,
    height: Option<f64>,
    font_bytes: &[u8],
    limits: &crate::guard::InputLimits,
) {
    if width.is_none() && height.is_none() {
        return;
    }
    // A Chart.js chart that keeps its aspect ratio sizes its container: the canvas
    // inside it keeps the ratio. The container is the whole image, so a plot-area size
    // becomes a canvas size and the titles stay inside it.
    if chartjs_aspect::override_container(spec, width, height) {
        spec.size_mode = SizeMode::Canvas;
        return;
    }
    if width.is_none() || height.is_none() {
        // A Vega-Lite chart sizes its view or plot area: keep the natural image size of the
        // side left out.
        if matches!(spec.size_mode, SizeMode::VegaView | SizeMode::PlotArea) {
            let kept = (width.is_none(), height.is_none());
            set_natural_canvas(spec, font_bytes, limits, kept);
        }
        if matches!(spec.size_mode, SizeMode::VegaView | SizeMode::PlotArea) {
            // The natural size could not be resolved (the spec fails validation), so the
            // side left out has no image size to keep; leave the spec for the guard.
            return;
        }
    }
    // The options size the whole image, so Vega-Lite view and plot-area sizes become a
    // canvas size, and its axes tick for the plot area left on it. The chart beside the
    // legends gives way on an overridden side.
    spec.size_mode = SizeMode::Canvas;
    vega_view::clear_tick_extents(spec);
    if let Some(width) = width {
        spec.width = width;
        spec.legend_options.vega_inner_size.0 = None;
    }
    if let Some(height) = height {
        spec.height = height;
        spec.legend_options.vega_inner_size.1 = None;
    }
}

/// Turn Vega-Lite view sizes (`SizeMode::VegaView`) into the canvas sizes they render at with the default font, so `width` / `height` become the
/// whole image. Other specs, and specs that fail validation, are left as they are.
pub fn resolve_view_size(spec: &mut ChartSpec) {
    resolve_view_size_with_font(spec, crate::font::DEFAULT_FONT);
}

/// [`resolve_view_size`] measuring text with `font_bytes`.
pub fn resolve_view_size_with_font(spec: &mut ChartSpec, font_bytes: &[u8]) {
    resolve_views(spec, font_bytes, &crate::guard::InputLimits::default());
}

fn resolve_views(spec: &mut ChartSpec, font_bytes: &[u8], limits: &crate::guard::InputLimits) {
    if spec.size_mode == SizeMode::VegaView {
        set_natural_canvas(spec, font_bytes, limits, (true, true));
    }
}

/// `limits` with the image-size limit doubled, for resolving natural sizes that an output
/// size override may still bring back under the limit.
fn natural_size_limits(limits: &crate::guard::InputLimits) -> crate::guard::InputLimits {
    crate::guard::InputLimits {
        max_dimension_px: limits.max_dimension_px * 2.0,
        ..limits.clone()
    }
}

/// Switch a Vega-Lite chart to `Canvas` at its whole natural image size (title bands
/// included: a canvas lays titles inside it). Specs that fail validation are left alone.
/// The image-size limit is doubled here: axes and legends can carry a view at the limit
/// past it, an output override may bring that side back within it, and the side left out
/// must still keep its natural size. A side that is not `kept` is overridden next, so its
/// natural size is not limited.
fn set_natural_canvas(
    spec: &mut ChartSpec,
    font_bytes: &[u8],
    limits: &crate::guard::InputLimits,
    kept: (bool, bool),
) {
    let Ok(measurer) = TextMeasurer::new(font_bytes) else {
        return;
    };
    let limits = natural_size_limits(limits);
    if crate::guard::validate_spec_before_layout(spec, &limits, &measurer).is_err() {
        return;
    }
    let unlimited = crate::guard::InputLimits {
        max_dimension_px: f64::INFINITY,
        ..limits.clone()
    };
    let Ok(natural) = checked_chart_size(spec, &measurer, &unlimited) else {
        return;
    };
    let fits =
        |side: f64, kept: bool| side.is_finite() && (!kept || side <= limits.max_dimension_px);
    if !fits(natural.width, kept.0) || !fits(natural.height, kept.1) {
        return;
    }
    // The view keeps its size when a legend or title beside it makes the image larger.
    if matches!(spec.kind, ChartKind::VegaComposition(_)) {
        spec.legend_options.vega_inner_size = (Some(spec.width), Some(spec.height));
    } else if vega_frame::view_frame(spec).is_some()
        && let Some(inner) = vega_legend::natural_inner_size(spec, &measurer)
    {
        spec.legend_options.vega_inner_size = (Some(inner.width), Some(inner.height));
    }
    spec.size_mode = SizeMode::Canvas;
    spec.width = natural.width;
    spec.height = natural.height;
}

/// Chart.js の title/subtitle を載せる前の寸法。
pub(crate) fn chart_size_without_titles(spec: &ChartSpec, m: &TextMeasurer) -> ChartSize {
    let spec = &*vega_view::resolve(spec, m);
    let (width, height) = match &spec.kind {
        ChartKind::Line { .. } | ChartKind::Trail
            if matches!(spec.size_mode, SizeMode::PlotArea) =>
        {
            if let Some(frame) = vega_legend::frame(spec, m) {
                return frame.placement.size;
            }
            let frame = common::compute(spec, m);
            (frame.scene_width, frame.scene_height)
        }
        _ => (spec.width, spec.height),
    };
    ChartSize { width, height }
}

pub fn build_scene(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    build_scene_checked(spec, m).expect("chart layout failed")
}

/// Fallible layout path for renderers that can report projection/layout errors to callers.
pub fn build_scene_checked(spec: &ChartSpec, m: &TextMeasurer) -> Result<Scene, String> {
    build_scene_checked_with_limits(spec, m, &crate::guard::InputLimits::default())
}

/// Fallible layout path that applies caller-provided GeoShape projection limits.
pub fn build_scene_checked_with_limits(
    spec: &ChartSpec,
    m: &TextMeasurer,
    limits: &crate::guard::InputLimits,
) -> Result<Scene, String> {
    crate::guard::validate_vega_text(spec, limits)?;
    crate::guard::validate_vega_arc_labels(spec, limits)?;
    crate::guard::validate_vega_image(spec, limits)?;
    if let Some(padding) = chartjs_padding::padding(spec) {
        let inner = build_scene_checked_with_limits(
            &chartjs_padding::inner_spec(spec, padding),
            m,
            limits,
        )?;
        let (width, height) =
            chartjs_padding::output_size(spec, padding, inner.width, inner.height);
        let mut scene = Scene {
            width,
            height,
            items: vec![Prim::Group {
                translate_x: padding.left,
                translate_y: padding.top,
                clip: None,
                children: inner.items,
            }],
        };
        if let Some(fill) = spec.theme.background {
            scene.items.insert(
                0,
                Prim::Rect {
                    x: 0.0,
                    y: 0.0,
                    w: scene.width,
                    h: scene.height,
                    fill,
                },
            );
        }
        return Ok(scene);
    }
    let mut scene = if let Some(scene) = framed_scene(spec, m, limits) {
        scene?
    } else if !chartjs_title::has_visible_chartjs_titles(spec) {
        build_chart_scene(spec, m, limits)?
    } else {
        let (base_scene, layout) = if matches!(spec.size_mode, crate::ir::SizeMode::Canvas) {
            let layout = chartjs_title::chartjs_title_layout(spec, spec.width, spec.height)
                .ok_or_else(|| "visible Chart.js title produces no layout".to_string())?;
            let child_spec = chartjs_title::chart_view_spec(spec, &layout);
            (build_chart_scene(&child_spec, m, limits)?, layout)
        } else {
            let mut child_spec = spec.clone();
            child_spec.chartjs_title = None;
            child_spec.chartjs_subtitle = None;
            let base_scene = build_chart_scene(&child_spec, m, limits)?;
            let layout =
                chartjs_title::chartjs_title_layout(spec, base_scene.width, base_scene.height)
                    .ok_or_else(|| "visible Chart.js title produces no layout".to_string())?;
            (base_scene, layout)
        };

        // Chart.js clips the chart only at the canvas, and a canvas-spanning (`fullSize`)
        // legend reaches past the title viewport into the title bands. With such a legend
        // on a fixed canvas the child scene is therefore clipped to the canvas, not to its
        // viewport.
        let canvas_legend = !matches!(spec.legend, crate::ir::LegendPos::None)
            && spec
                .legend_options
                .chartjs
                .as_deref()
                .is_some_and(|legend| legend.full_size);
        let clip = if canvas_legend && matches!(spec.size_mode, crate::ir::SizeMode::Canvas) {
            crate::scene::ClipRect {
                x: -layout.left,
                y: -layout.top,
                w: layout.scene_width,
                h: layout.scene_height,
            }
        } else {
            crate::scene::ClipRect {
                x: 0.0,
                y: 0.0,
                w: layout.viewport_width,
                h: layout.viewport_height,
            }
        };
        let mut items = Vec::with_capacity(1 + layout.text_items.len());
        items.push(Prim::Group {
            translate_x: layout.left,
            translate_y: layout.top,
            clip: Some(Box::new(clip)),
            children: base_scene.items,
        });
        items.extend(layout.text_items);
        Scene {
            width: layout.scene_width,
            height: layout.scene_height,
            items,
        }
    };

    // テーマ背景色: 指定時のみ最背面(index 0)へ全面矩形を挿入する。
    if let Some(fill) = spec.theme.background {
        scene.items.insert(
            0,
            Prim::Rect {
                x: 0.0,
                y: 0.0,
                w: scene.width,
                h: scene.height,
                fill,
            },
        );
    }

    Ok(scene)
}

/// The marks of a Vega-Lite view on its canvas, without its axes.
pub(crate) fn build_marks_checked(
    spec: &ChartSpec,
    m: &TextMeasurer,
    limits: &crate::guard::InputLimits,
) -> Result<Scene, String> {
    crate::guard::validate_vega_text(spec, limits)?;
    crate::guard::validate_vega_image(spec, limits)?;
    build_marks_scene(&vega_view::resolve(spec, m), m, limits)
}

/// A chart on its canvas, with the axes of a Vega-Lite view around its marks.
fn build_chart_scene(
    spec: &ChartSpec,
    m: &TextMeasurer,
    limits: &crate::guard::InputLimits,
) -> Result<Scene, String> {
    let spec = &*vega_view::resolve(spec, m);
    if let Some(frame) = vega_legend::frame(spec, m) {
        let scene = build_chart_scene(&frame.inner, m, limits)?;
        return Ok(frame.placement.wrap(scene));
    }
    let mut scene =
        chartjs_legend::refit_to_chart_area(spec, |spec| build_marks_scene(spec, m, limits))?;
    let axes = vega_axes::unit_axes(spec, m);
    crate::guard::validate_axis_dashes(axes.dashes)?;
    scene.items = axes.around(scene.items);
    Ok(scene)
}

/// [`build_chart_scene`] without the axes of a Vega-Lite view. `spec` is resolved.
fn build_marks_scene(
    spec: &ChartSpec,
    m: &TextMeasurer,
    limits: &crate::guard::InputLimits,
) -> Result<Scene, String> {
    let mut scene = match spec.kind {
        ChartKind::Bar { .. } => bar::build(spec, m),
        ChartKind::Line { .. } | ChartKind::Trail => {
            line::build_checked_with_limits(spec, m, limits)?
        }
        ChartKind::Pie { .. } => pie::build(spec, m),
        ChartKind::PolarArea => polar_area::build(spec, m),
        // scatter/bubble/square は同じレイアウト。マーカー形状・サイズは scatter.rs で分岐。
        ChartKind::Scatter
        | ChartKind::Bubble
        | ChartKind::Square
        | ChartKind::VegaImage(_)
        | ChartKind::MatrixCells(_) => scatter::build(spec, m),
        ChartKind::VegaText(_) => vega_text::build(spec, m),
        ChartKind::VegaTick(_) => vega_tick::build_checked(spec, m, limits)?,
        ChartKind::VegaRule(_) => vega_rule::build_checked(spec, m, limits)?,
        ChartKind::Radar => radar::build(spec, m),
        ChartKind::Mixed { .. } => mixed::build_checked_with_limits(spec, m, limits)?,
        ChartKind::Matrix { .. } => matrix::build(spec, m),
        ChartKind::VegaRect { .. } => vega_rect::build(spec),
        #[cfg(feature = "geo")]
        ChartKind::GeoShape { .. } => {
            geoshape::build_with_primitive_limit(spec, m, limits.max_geo_primitives)?
        }
        #[cfg(not(feature = "geo"))]
        ChartKind::GeoShape { .. } => return Err(crate::geoshape::GEO_FEATURE_DISABLED.to_string()),
        ChartKind::ErrorMark(_) => {
            error_mark::build_checked(spec, m, limits.max_categorical_primitives)?
        }
        ChartKind::VegaBoxPlot(_) => vega_boxplot::build_checked(spec, limits)?,
        ChartKind::VegaComposition(ref root) => {
            vega_composition_frame::build(spec, root, m, limits)?
        }
        ChartKind::Progress => progress::build(spec, m),
        ChartKind::BoxPlot => boxplot::build(spec, m),
        ChartKind::Violin { .. } => violin::build(spec, m),
        ChartKind::Sparkline => sparkline::build(spec, m),
        ChartKind::RadialGauge { .. } | ChartKind::Gauge { .. } => gauge::build(spec, m),
        ChartKind::OutlabeledPie { .. } => outlabeled_pie::build(spec, m),
        ChartKind::Treemap(_) => treemap::build(spec, m),
        ChartKind::WordCloud { .. } => wordcloud::build(spec, m),
        ChartKind::Sankey { .. } => sankey::build(spec, m),
    };
    if let ChartKind::VegaRule(_) | ChartKind::ErrorMark(_) | ChartKind::VegaBoxPlot(_) = spec.kind
    {
        // These clip their own marks.
        for item in &scene.items {
            if let Prim::Group {
                clip: Some(clip),
                children,
                ..
            } = item
            {
                crate::guard::validate_clipped_dashes(children, (clip.w, clip.h))?;
            }
        }
    }
    for (channel, axis) in [("x", &spec.x_axis), ("y", &spec.y_axis)] {
        // Scales of dates keep their padding to themselves. All of them are at one place on a
        // range without a length.
        let scale = axis.ticks.vega_scale.as_deref();
        let padding = scale.and_then(crate::ir::VegaScaleSpec::padding);
        if let Some(vega) = axis.ticks.vega
            && let Some(span) = vega.span()
            && (vega.padding > 0.0 && span <= 2.0 * vega.padding
                || padding.is_some_and(|padding| span > 0.0 && span <= 2.0 * padding))
        {
            return Err(format!(
                "encoding.{channel}.scale.padding leaves no room for the scale in the view"
            ));
        }
    }
    if spec.clip_marks
        && let Some(view) = vega_view::plot_rect(spec, m)
    {
        let (w, h) = (view.right - view.left, view.bottom - view.top);
        // Symbols far outside of the view are too far away for the rasterizer.
        scene.items.retain(|item| match *item {
            Prim::Circle {
                cx,
                cy,
                r,
                stroke_width,
                ..
            } => {
                let reach = r + stroke_width;
                cx + reach >= view.left
                    && cx - reach <= view.right
                    && cy + reach >= view.top
                    && cy - reach <= view.bottom
            }
            _ => true,
        });
        crate::guard::validate_clipped_dashes(&scene.items, (w, h))?;
        scene.items = vec![Prim::Group {
            translate_x: 0.0,
            translate_y: 0.0,
            clip: Some(Box::new(crate::scene::ClipRect {
                x: view.left,
                y: view.top,
                w,
                h,
            })),
            children: scene.items,
        }];
    }
    Ok(scene)
}
