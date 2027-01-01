//! chartjs-chart-financial 0.2.1 candlestick and OHLC elements, drawn over the floating
//! `[low, high]` bars that place them ([`crate::ir::FinancialSeries`]).

use crate::ir::{FinancialColors, FinancialKind, FinancialSeries, Series};
use crate::num::fmt_num;
use crate::scene::{ClipRect, Prim};

use super::bar::BarBox;
use super::common::Frame;
use super::datalabels::LabelGeometry;

/// `OhlcElement.defaults.lineWidth`: the element reads it from itself, not its options.
const OHLC_LINE_WIDTH: f64 = 2.0;
/// `OhlcElement.defaults.armLengthRatio`, read from the element like `lineWidth`.
const OHLC_ARM_LENGTH_RATIO: f64 = 0.8;

/// Where chartjs-plugin-datalabels places the label of the financial element at bar `b`.
/// The element extends the bar element, so the plugin's `bar` positioner reads it: from
/// its `base` (the low) to its `y`, which the controller sets halfway between the low and
/// the high, not to the high.
pub(crate) fn label_geometry(
    financial: &FinancialSeries,
    series: &Series,
    b: &BarBox,
    frame: &Frame,
) -> Option<LabelGeometry> {
    let (Some(&open), Some(&close), Some(start)) = (
        financial.open.get(b.index),
        financial.close.get(b.index),
        series.bar_start(b.index),
    ) else {
        return None;
    };
    let (low, high) = (start.min(b.value), start.max(b.value));
    if ![open, close, low, high].iter().all(|v| v.is_finite()) {
        return None;
    }
    let axis = frame.for_value_axis(series.value_axis);
    let px = |value: f64| axis.ys.map_unfloored(value);
    let (low, high) = (px(low), px(high));
    let middle = (low + high) / 2.0;
    let x = b.x + b.w / 2.0;
    Some(LabelGeometry::Bar {
        left: x,
        top: middle.min(low),
        right: x,
        bottom: middle.max(low),
        horizontal: false,
    })
}

/// The primitives of the financial element at bar `b`, clipped to the chart area like the
/// plugin's `draw` (`clipArea`). Empty where the dataset has no datum.
pub(crate) fn primitives(
    financial: &FinancialSeries,
    series: &Series,
    b: &BarBox,
    frame: &Frame,
) -> Vec<Prim> {
    let (Some(&open), Some(&close), Some(start)) = (
        financial.open.get(b.index),
        financial.close.get(b.index),
        series.bar_start(b.index),
    ) else {
        return Vec::new();
    };
    // The floating bar keeps `[l, h]` with the end farther from zero last, so below zero
    // its start is the high: read the low and high back by value.
    let (low, high) = (start.min(b.value), start.max(b.value));
    if ![open, close, low, high].iter().all(|v| v.is_finite()) {
        return Vec::new();
    }
    let axis = frame.for_value_axis(series.value_axis);
    // Unfloored: a candle below a log axis minimum keeps its place and is clipped away.
    let px = |value: f64| axis.ys.map_unfloored(value);
    let (open, close, low, high) = (px(open), px(close), px(low), px(high));
    let x = b.x + b.w / 2.0;
    let width = b.w;
    // The plugin compares pixels, so a reversed scale swaps up and down.
    let pick = |colors: &FinancialColors| {
        if close < open {
            colors.up
        } else if close > open {
            colors.down
        } else {
            colors.unchanged
        }
    };
    let mut prims = Vec::with_capacity(2);
    match financial.kind {
        FinancialKind::Candlestick => {
            let border = pick(&financial.border);
            let stroke = (financial.border_width > 0.0).then_some(border);
            let wick = format!(
                "M {x} {high} L {x} {top} M {x} {low} L {x} {bottom}",
                x = fmt_num(x),
                high = fmt_num(high),
                top = fmt_num(open.min(close)),
                low = fmt_num(low),
                bottom = fmt_num(open.max(close)),
            );
            if stroke.is_some() {
                prims.push((wick, None, stroke, financial.border_width));
            }
            let (left, right) = (x - width / 2.0, x + width / 2.0);
            let (top, bottom) = (open.min(close), open.max(close));
            let body = format!(
                "M {l} {t} L {r} {t} L {r} {b} L {l} {b} Z",
                l = fmt_num(left),
                r = fmt_num(right),
                t = fmt_num(top),
                b = fmt_num(bottom),
            );
            prims.push((
                body,
                Some(pick(&financial.fill)),
                stroke,
                financial.border_width,
            ));
        }
        FinancialKind::Ohlc => {
            let arm = width * OHLC_ARM_LENGTH_RATIO * 0.5;
            let d = format!(
                "M {x} {high} L {x} {low} M {ol} {open} L {x} {open} M {cr} {close} L {x} {close}",
                x = fmt_num(x),
                high = fmt_num(high),
                low = fmt_num(low),
                ol = fmt_num(x - arm),
                open = fmt_num(open),
                cr = fmt_num(x + arm),
                close = fmt_num(close),
            );
            prims.push((d, None, Some(pick(&financial.border)), OHLC_LINE_WIDTH));
        }
    }
    // Clip only an element that reaches past the chart area, to keep the output small.
    let reach = match financial.kind {
        FinancialKind::Candlestick => width / 2.0 + financial.border_width / 2.0,
        FinancialKind::Ohlc => width * OHLC_ARM_LENGTH_RATIO * 0.5,
    };
    // Half the stroke spills past the outline's coordinates.
    let half_stroke = match financial.kind {
        FinancialKind::Candlestick => financial.border_width / 2.0,
        FinancialKind::Ohlc => OHLC_LINE_WIDTH / 2.0,
    };
    let (top, bottom) = (
        [open, close, low, high]
            .into_iter()
            .fold(f64::INFINITY, f64::min)
            - half_stroke,
        [open, close, low, high]
            .into_iter()
            .fold(f64::NEG_INFINITY, f64::max)
            + half_stroke,
    );
    let clip = (x - reach < frame.plot_left
        || x + reach > frame.plot_right
        || top < frame.plot_top
        || bottom > frame.plot_bottom)
        .then_some(ClipRect {
            x: frame.plot_left,
            y: frame.plot_top,
            w: frame.plot_right - frame.plot_left,
            h: frame.plot_bottom - frame.plot_top,
        });
    prims
        .into_iter()
        .map(|(d, fill, stroke, stroke_width)| match clip {
            Some(clip) => Prim::ClippedPath {
                d,
                fill,
                stroke,
                stroke_width,
                clip: Box::new(clip),
            },
            None => Prim::Path {
                d,
                fill,
                stroke,
                stroke_width,
            },
        })
        .collect()
}
