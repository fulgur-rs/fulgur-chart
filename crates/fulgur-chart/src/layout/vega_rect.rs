//! Vega-Lite `mark: "rect"` (ヒートマップ) のレイアウト。
//! 純粋な grid renderer: cells[row][col] が Some のときのみ Prim::Rect を出す。
//! matrix.rs の構造を踏襲するが、scale 解決は frontend/vegalite.rs 側で完結している。

use super::common::{
    OUTER_PAD, TEXT_BASELINE_RATIO, TITLE_BAND, TITLE_FONT, X_LABEL_BAND, X_LABEL_CENTER_RATIO,
};
use crate::ir::{ChartKind, ChartSpec};
use crate::scene::{Anchor, Prim, Scene};
use crate::text::TextMeasurer;

pub(crate) fn plot_rect(spec: &ChartSpec, m: &TextMeasurer) -> (f64, f64, f64, f64) {
    let y_labels = match &spec.kind {
        ChartKind::VegaRect { y_labels, .. } => y_labels,
        _ => unreachable!("vega_rect::plot_rect called on non-VegaRect kind"),
    };
    let max_y_w = y_labels
        .iter()
        .map(|label| m.width(label, spec.theme.font_size as f32))
        .fold(0.0_f32, f32::max);
    let title_band = if spec.title.is_some() {
        TITLE_BAND
    } else {
        0.0
    };
    (
        OUTER_PAD + max_y_w as f64 + 10.0,
        OUTER_PAD + title_band,
        spec.width - OUTER_PAD,
        spec.height - OUTER_PAD - X_LABEL_BAND,
    )
}

pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    let (x_labels, y_labels, cells) = match &spec.kind {
        ChartKind::VegaRect {
            x_labels,
            y_labels,
            cells,
        } => (x_labels, y_labels, cells),
        _ => unreachable!("vega_rect::build called on non-VegaRect kind"),
    };

    // Frontend invariant: cells は y_labels.len() 行 × x_labels.len() 列。
    // 不整合は描画が黙って歪むだけなので debug 時に早期パニック。
    debug_assert_eq!(
        cells.len(),
        y_labels.len(),
        "vega_rect cells row count must equal y_labels len"
    );
    debug_assert!(
        cells.iter().all(|row| row.len() == x_labels.len()),
        "vega_rect cells column count must equal x_labels len for every row"
    );

    let ink = spec.theme.text_color;
    let label_font = spec.theme.font_size;

    let n_rows = y_labels.len();
    let n_cols = x_labels.len();

    let (plot_left, plot_top, plot_right, plot_bottom) = plot_rect(spec, m);

    // Guard against negative dimensions when y-label width exceeds available space.
    let plot_w = (plot_right - plot_left).max(0.0);
    let plot_h = (plot_bottom - plot_top).max(0.0);

    // Cells fill their band. A layered bar with an offset channel pads the shared scale.
    let (x_padding, y_padding) = (spec.x_axis.band_padding, spec.y_axis.band_padding);
    let column = |col: usize| x_padding.position(col, n_cols, plot_left, plot_left + plot_w);
    let row_band = |row: usize| y_padding.position(row, n_rows, plot_top, plot_top + plot_h);
    let cell_w = column(0).1 * (1.0 - x_padding.inner);
    let cell_h = row_band(0).1 * (1.0 - y_padding.inner);

    let mut items: Vec<Prim> = Vec::new();

    // Title
    if let Some(title) = &spec.title {
        items.push(Prim::Text {
            x: spec.width / 2.0,
            y: OUTER_PAD + TITLE_FONT,
            size: TITLE_FONT,
            anchor: Anchor::Middle,
            fill: ink,
            content: title.clone(),
            rotate_deg: None,
        });
    }

    // Cells (skip None)
    for (row, row_cells) in cells.iter().enumerate() {
        let cell_y = row_band(row).0 - cell_h / 2.0;
        for (col, cell) in row_cells.iter().enumerate() {
            if let Some(fill) = cell {
                let cell_x = column(col).0 - cell_w / 2.0;
                items.push(Prim::Rect {
                    x: cell_x,
                    y: cell_y,
                    w: cell_w,
                    h: cell_h,
                    fill: *fill,
                });
            }
        }
    }

    // x-axis labels (below each column, centered)
    for (col, label) in x_labels.iter().enumerate() {
        items.push(Prim::Text {
            x: column(col).0,
            y: plot_bottom + X_LABEL_BAND * X_LABEL_CENTER_RATIO,
            size: label_font,
            anchor: Anchor::Middle,
            fill: ink,
            content: label.clone(),
            rotate_deg: None,
        });
    }

    // y-axis labels (left of each row, right-anchored)
    for (row, label) in y_labels.iter().enumerate() {
        items.push(Prim::Text {
            x: plot_left - 6.0,
            y: row_band(row).0 + label_font * TEXT_BASELINE_RATIO,
            size: label_font,
            anchor: Anchor::End,
            fill: ink,
            content: label.clone(),
            rotate_deg: None,
        });
    }

    Scene {
        width: spec.width,
        height: spec.height,
        items,
    }
}
