//! Which x tick labels a continuous Vega axis shows, and how they line up with their
//! ticks: Vega-Lite's default `labelOverlap` and `labelFlush`. Tick marks and grid lines
//! stay where a label is hidden.

use super::common::anchor_left_share;
use crate::ir::{AxisSpec, ScaleKind};
use crate::scene::Anchor;
use crate::text::TextMeasurer;

/// `labelFlush: true`: labels of ticks this close to an end of the axis stay inside it.
const FLUSH_THRESHOLD: f64 = 1.0;

/// The anchor of each label of an x axis, `None` for the hidden ones. `ticks` are the
/// labels with their pixel positions, and `range` the two ends of the axis. Returns
/// `None` on an axis without Vega's ticks, whose layout keeps its own rules.
pub(crate) fn x_label_anchors<'a>(
    axis: &AxisSpec,
    m: &TextMeasurer,
    font: f64,
    range: (f64, f64),
    ticks: impl Iterator<Item = (f64, &'a str)>,
) -> Option<Vec<Option<Anchor>>> {
    axis.ticks.vega?;
    let boxes = label_boxes(m, font, range, ticks);
    let greedy = axis.scale_kind == ScaleKind::Logarithmic;
    let mut shown = visible(&boxes, greedy).into_iter();
    Some(
        boxes
            .iter()
            .map(|label| shown.next().unwrap_or(true).then_some(label.anchor))
            .collect(),
    )
}

/// Which labels of a discrete x axis show: Vega-Lite only thins out those of a time unit.
pub(crate) fn centered_labels_shown<'a>(
    m: &TextMeasurer,
    font: f64,
    ticks: impl Iterator<Item = (f64, &'a str)>,
) -> Vec<bool> {
    let unbounded = (f64::NEG_INFINITY, f64::INFINITY);
    visible(&label_boxes(m, font, unbounded, ticks), false)
}

/// How far the labels [`centered_labels_shown`] keeps reach past the left and right ends of
/// an axis `extent` px long. `ticks` are the labels with their positions from the left end.
pub(crate) fn centered_label_overhang<'a>(
    m: &TextMeasurer,
    font: f64,
    extent: f64,
    ticks: impl Iterator<Item = (f64, &'a str)>,
) -> (f64, f64) {
    let unbounded = (f64::NEG_INFINITY, f64::INFINITY);
    overhang(&label_boxes(m, font, unbounded, ticks), false, extent)
}

/// How far the shown labels of an x axis `extent` px long reach past its left and right
/// ends. `ticks` are the labels with their positions from the left end.
pub(crate) fn x_label_overhang<'a>(
    axis: &AxisSpec,
    m: &TextMeasurer,
    font: f64,
    extent: f64,
    ticks: impl Iterator<Item = (f64, &'a str)>,
) -> Option<(f64, f64)> {
    axis.ticks.vega?;
    if axis.ticks.hide_labels {
        return Some((0.0, 0.0));
    }
    let boxes = label_boxes(m, font, (0.0, extent), ticks);
    let greedy = axis.scale_kind == ScaleKind::Logarithmic;
    Some(overhang(&boxes, greedy, extent))
}

fn overhang(boxes: &[LabelBox], greedy: bool, extent: f64) -> (f64, f64) {
    boxes
        .iter()
        .zip(visible(boxes, greedy))
        .filter(|(_, shown)| *shown)
        .fold((0.0, 0.0), |(left, right): (f64, f64), (label, _)| {
            (left.max(-label.start), right.max(label.end - extent))
        })
}

struct LabelBox {
    anchor: Anchor,
    start: f64,
    end: f64,
}

impl LabelBox {
    fn overlaps(&self, other: &Self) -> bool {
        self.start < other.end && other.start < self.end
    }
}

fn label_boxes<'a>(
    m: &TextMeasurer,
    font: f64,
    (start, end): (f64, f64),
    ticks: impl Iterator<Item = (f64, &'a str)>,
) -> Vec<LabelBox> {
    let (left, right) = (start.min(end), start.max(end));
    ticks
        .map(|(x, label)| {
            let (from_left, from_right) = ((x - left).abs(), (right - x).abs());
            let anchor = if from_left < from_right && from_left <= FLUSH_THRESHOLD {
                Anchor::Start
            } else if from_right <= FLUSH_THRESHOLD {
                Anchor::End
            } else {
                Anchor::Middle
            };
            let width = f64::from(m.width(label, font as f32));
            let start = x - width * anchor_left_share(anchor);
            LabelBox {
                anchor,
                start,
                end: start + width,
            }
        })
        .collect()
}

/// Vega's label overlap removal: `parity` hides every other label until none overlap,
/// `greedy` (log scales) each label that overlaps the last one kept. At least two labels
/// stay.
fn visible(boxes: &[LabelBox], greedy: bool) -> Vec<bool> {
    let overlapping = |kept: &[usize]| {
        kept.windows(2)
            .any(|pair| boxes[pair[0]].overlaps(&boxes[pair[1]]))
    };
    // Vega skips labels without content.
    let labels: Vec<usize> = (0..boxes.len())
        .filter(|&index| boxes[index].end - boxes[index].start > 1.0)
        .collect();
    let mut kept = labels.clone();
    while kept.len() >= 3 && overlapping(&kept) {
        if greedy {
            let mut last: Option<usize> = None;
            kept.retain(|&index| {
                let keep = last.is_none_or(|last| !boxes[last].overlaps(&boxes[index]));
                if keep {
                    last = Some(index);
                }
                keep
            });
        } else {
            kept = kept.into_iter().step_by(2).collect();
        }
    }
    if let Some(&last) = labels.last()
        && kept.len() < 3
        && kept.last() != Some(&last)
    {
        if kept.len() > 1 {
            kept.pop();
        }
        kept.push(last);
    }
    let mut shown = vec![false; boxes.len()];
    for index in kept {
        shown[index] = true;
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes(count: usize, spacing: f64, width: f64) -> Vec<LabelBox> {
        (0..count)
            .map(|index| {
                let center = index as f64 * spacing;
                LabelBox {
                    anchor: Anchor::Middle,
                    start: center - width / 2.0,
                    end: center + width / 2.0,
                }
            })
            .collect()
    }

    fn kept(boxes: &[LabelBox], greedy: bool) -> Vec<usize> {
        visible(boxes, greedy)
            .iter()
            .enumerate()
            .filter_map(|(index, shown)| shown.then_some(index))
            .collect()
    }

    #[test]
    fn parity_halves_the_labels_until_they_fit() {
        assert_eq!(kept(&boxes(6, 10.0, 10.0), false), [0, 1, 2, 3, 4, 5]);
        assert_eq!(kept(&boxes(6, 10.0, 11.0), false), [0, 2, 4]);
        assert_eq!(kept(&boxes(12, 10.0, 25.0), false), [0, 4, 8]);
    }

    #[test]
    fn greedy_keeps_each_label_that_fits_after_the_last() {
        assert_eq!(kept(&boxes(7, 10.0, 25.0), true), [0, 3, 6]);
    }

    #[test]
    fn the_first_and_last_labels_stay_when_nothing_fits() {
        assert_eq!(kept(&boxes(12, 10.0, 100.0), false), [0, 11]);
        assert_eq!(kept(&boxes(2, 10.0, 100.0), false), [0, 1]);
        assert_eq!(kept(&boxes(0, 10.0, 100.0), false), [0usize; 0]);
    }
}
