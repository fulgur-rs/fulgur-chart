//! Vega's grid layout (`gridLayout` of vega-view-transforms), which places the views of a
//! concatenation.
//!
//! The views of a row share the top edge of their view and those of a column its left edge.
//! A view starts `spacing` after everything drawn for the one before, plus the whole pixels
//! that are drawn before its own view. How far the rows and columns look at each other for
//! that is the alignment.

use super::vega_frame::{Bounds, side};
use crate::ir::{VegaGridAlign, VegaGridLayout};

/// The place of each view of a grid. `boxes` are what is drawn for the views, from the
/// top-left corner of each.
pub(super) fn origins(boxes: &[Bounds], layout: &VegaGridLayout) -> Vec<(f64, f64)> {
    let columns = layout.columns_of(boxes.len());
    let rows = boxes.len().div_ceil(columns);
    let mut across = Line {
        ends: boxes.iter().map(|bounds| bounds.right.max(0.0)).collect(),
        before: boxes.iter().map(|bounds| side(-bounds.left)).collect(),
        spacing: layout.spacing.column,
        align: layout.align.column,
    }
    .starts(&|view| (view / columns, view % columns), rows, columns);
    let mut down = Line {
        ends: boxes.iter().map(|bounds| bounds.bottom.max(0.0)).collect(),
        before: boxes.iter().map(|bounds| side(-bounds.top)).collect(),
        spacing: layout.spacing.row,
        align: layout.align.row,
    }
    .starts(&|view| (view % columns, view / columns), columns, rows);
    // A single row or column has nothing to center its views in.
    if layout.center.column && rows > 1 {
        across.center();
    }
    if layout.center.row && columns > 1 {
        down.center();
    }
    across.starts.into_iter().zip(down.starts).collect()
}

/// The views of a grid along one direction.
struct Line {
    /// Where everything drawn for each view ends, from the start of the view.
    ends: Vec<f64>,
    /// The whole pixels drawn before each view.
    before: Vec<f64>,
    spacing: f64,
    align: VegaGridAlign,
}

struct Placed {
    starts: Vec<f64>,
    /// The empty room after each view, or none without an alignment.
    spare: Vec<f64>,
}

impl Line {
    /// Place the views on `lines` lines with `slots` slots each; `position` tells the line and
    /// the slot of a view.
    fn starts(
        self,
        position: &dyn Fn(usize) -> (usize, usize),
        lines: usize,
        slots: usize,
    ) -> Placed {
        let views = 0..self.ends.len();
        let mut extents = vec![0.0_f64; slots];
        let mut offsets = vec![0.0_f64; slots];
        for view in views.clone() {
            let slot = position(view).1;
            extents[slot] = extents[slot].max(self.ends[view]);
            if slot > 0 {
                offsets[slot] = offsets[slot].max(self.spacing + self.before[view]);
            }
        }
        if self.align == VegaGridAlign::All {
            let widest = extents.iter().copied().fold(0.0, f64::max);
            extents.fill(widest);
            let offset = offsets.iter().copied().fold(0.0, f64::max);
            offsets.iter_mut().skip(1).for_each(|slot| *slot = offset);
        }
        let mut next = vec![0.0_f64; lines];
        let mut starts = Vec::with_capacity(self.ends.len());
        for view in views.clone() {
            let (line, slot) = position(view);
            if slot > 0 {
                let offset = match self.align {
                    VegaGridAlign::None => self.spacing + self.before[view],
                    VegaGridAlign::Each | VegaGridAlign::All => offsets[slot],
                };
                next[line] += extents[slot - 1] + offset;
            }
            starts.push(next[line]);
        }
        let spare = views.map(|view| match self.align {
            VegaGridAlign::None => 0.0,
            _ => extents[position(view).1] - self.ends[view],
        });
        Placed {
            spare: spare.collect(),
            starts,
        }
    }
}

impl Placed {
    fn center(&mut self) {
        for (start, spare) in self.starts.iter_mut().zip(&self.spare) {
            // Vega also subtracts where the view stands, so that hardly any but the first
            // row or column moves.
            *start += (spare - *start).max(0.0) / 2.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::VegaRowCol;
    use VegaGridAlign::{All, Each, None as Free};

    /// Five point views as Vega-Lite 6.5.0 draws them: 0.5 px of outline and 7.24 px of a
    /// point on the top-right corner.
    fn boxes() -> Vec<Bounds> {
        [
            (80.0, 100.0),
            (60.0, 150.0),
            (120.0, 40.0),
            (50.0, 60.0),
            (90.0, 70.0),
        ]
        .map(|(width, height)| Bounds {
            left: -0.5,
            top: -7.24,
            right: width + 7.24,
            bottom: height + 0.5,
        })
        .to_vec()
    }

    fn grid(columns: usize, align: (VegaGridAlign, VegaGridAlign), center: bool) -> VegaGridLayout {
        let both = |value: f64| VegaRowCol {
            row: value,
            column: value,
        };
        VegaGridLayout {
            columns: std::num::NonZeroUsize::new(columns),
            align: VegaRowCol {
                row: align.0,
                column: align.1,
            },
            spacing: both(20.0),
            center: VegaRowCol {
                row: center,
                column: center,
            },
            flush: false,
        }
    }

    /// The places from the first view.
    fn places(layout: VegaGridLayout) -> Vec<(f64, f64)> {
        let origins = origins(&boxes(), &layout);
        let (x, y) = origins[0];
        let round = |value: f64| (value * 100.0).round() / 100.0;
        origins
            .iter()
            .map(|origin| (round(origin.0 - x), round(origin.1 - y)))
            .collect()
    }

    /// Every expected number is a place that Vega 6.4.0 gave the same views.
    #[test]
    fn places_views_like_vega() {
        let two = [(0.0, 0.0), (148.24, 0.0), (0.0, 178.5), (148.24, 178.5)];
        for (align, last) in [
            ((Each, Each), 267.0),
            ((All, All), 357.0),
            ((All, Free), 357.0),
            ((Free, Free), 267.0),
        ] {
            let mut expected = two.to_vec();
            expected.push((0.0, last));
            assert_eq!(places(grid(2, align, false)), expected, "{align:?}");
        }
        assert_eq!(
            places(grid(3, (Each, Each), false)),
            [
                (0.0, 0.0),
                (108.24, 0.0),
                (226.48, 0.0),
                (0.0, 178.5),
                (108.24, 178.5)
            ]
        );
    }

    #[test]
    fn centers_views_like_vega() {
        for (align, last) in [(Each, 242.0), (All, 332.0)] {
            assert_eq!(
                places(grid(2, (align, align), true)),
                [
                    (0.0, 0.0),
                    (128.24, -25.0),
                    (-20.0, 153.5),
                    (128.24, 153.5),
                    (-5.0, last)
                ],
                "{align:?}"
            );
        }
        assert_eq!(places(grid(2, (Free, Free), true))[1], (148.24, 0.0));
        assert_eq!(
            places(grid(0, (Each, Each), true)),
            [
                (0.0, 0.0),
                (108.24, -25.0),
                (196.48, 30.0),
                (344.72, 20.0),
                (422.96, 15.0)
            ]
        );
        assert_eq!(
            places(grid(1, (Each, Each), true)),
            [
                (0.0, 0.0),
                (10.0, 128.5),
                (-20.0, 307.0),
                (15.0, 375.5),
                (-5.0, 464.0)
            ]
        );
    }

    #[test]
    fn rows_and_columns_have_their_own_spacing() {
        let mut layout = grid(2, (Each, Each), false);
        layout.spacing.row = 5.0;
        assert_eq!(places(layout)[3..], [(148.24, 163.5), (0.0, 237.0)]);
    }
}
