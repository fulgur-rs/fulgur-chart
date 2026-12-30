//! chartjs-chart-boxplot statistics: a port of `@sgratzl/boxplots` `boxplot()` with the
//! plugin's defaults (type 7 quantiles, whisker coefficient 1.5, `nearest` whiskers).

use crate::ir::BoxPoint;

/// Whisker coefficient (`coef`), multiplied by the interquartile range.
const WHISKER_COEF: f64 = 1.5;
/// `@sgratzl/boxplots` compares whisker candidates and outliers within this distance.
const EPS: f64 = 10e-3;

/// The statistics of one boxplot datum given as an array of samples.
///
/// The plugin copies the array into a `Float64Array`, which turns `null` into `0`, so a null
/// sample counts as zero exactly as in the browser.
pub(super) fn box_point_from_samples(row: &[Option<f64>]) -> BoxPoint {
    let mut sorted: Vec<f64> = row
        .iter()
        .map(|value| value.unwrap_or(0.0))
        .filter(|value| !value.is_nan())
        .collect();
    if sorted.is_empty() {
        return BoxPoint::missing(row.len());
    }
    sorted.sort_by(f64::total_cmp);
    let count = sorted.len();
    let min = sorted[0];
    let max = sorted[count - 1];
    let (q1, median, q3) = quantiles_type7(&sorted);
    // Summed in ascending order, as the plugin sums its sorted copy.
    let mean = sorted.iter().sum::<f64>() / count as f64;
    let (whisker_min, whisker_max, outliers) = whiskers(&sorted, min, max, q1, q3);
    BoxPoint {
        min,
        q1,
        median,
        q3,
        max,
        mean,
        whisker_min,
        whisker_max,
        outliers,
        sample_slots: row.len(),
    }
}

/// R's quantile type 7 (`quantilesType7`) over a sorted, non-empty slice.
fn quantiles_type7(sorted: &[f64]) -> (f64, f64, f64) {
    let last = sorted.len() - 1;
    let compute = |q: f64| {
        let index = q * last as f64;
        let lo = index.floor() as usize;
        let h = index - lo as f64;
        let a = sorted[lo];
        if h == 0.0 {
            a
        } else {
            a + h * (sorted[(lo + 1).min(last)] - a)
        }
    };
    (compute(0.25), compute(0.5), compute(0.75))
}

/// `computeWhiskers` with `whiskersMode: 'nearest'`.
fn whiskers(sorted: &[f64], min: f64, max: f64, q1: f64, q3: f64) -> (f64, f64, Vec<f64>) {
    let same = |a: f64, b: f64| (a - b).abs() < EPS;
    let iqr = q3 - q1;
    let mut low = min.max(q1 - WHISKER_COEF * iqr);
    let mut high = max.min(q3 + WHISKER_COEF * iqr);

    let mut outliers_low: Vec<f64> = Vec::new();
    for &value in sorted {
        if value >= low || same(value, low) {
            low = value;
            break;
        }
        if outliers_low.last().is_none_or(|&last| !same(last, value)) {
            outliers_low.push(value);
        }
    }
    let mut outliers_high: Vec<f64> = Vec::new();
    for &value in sorted.iter().rev() {
        if value <= high || same(value, high) {
            high = value;
            break;
        }
        if outliers_high.last().is_none_or(|&last| !same(last, value))
            && outliers_low.last().is_none_or(|&last| !same(last, value))
        {
            outliers_high.push(value);
        }
    }
    outliers_high.reverse();
    outliers_low.extend(outliers_high);
    (low, high, outliers_low)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(values: &[f64]) -> BoxPoint {
        box_point_from_samples(&values.iter().copied().map(Some).collect::<Vec<_>>())
    }

    #[test]
    fn five_sorted_values_keep_their_five_number_summary() {
        let bp = stats(&[1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(
            (bp.min, bp.q1, bp.median, bp.q3, bp.max),
            (1.0, 2.0, 3.0, 4.0, 5.0)
        );
        assert_eq!(bp.mean, 3.0);
        assert_eq!((bp.whisker_min, bp.whisker_max), (1.0, 5.0));
        assert!(bp.outliers.is_empty());
    }

    /// Values from `@sgratzl/boxplots` 2.0.0 (chartjs-chart-boxplot 4.4.5).
    #[test]
    fn far_values_become_outliers_and_whiskers_snap_to_samples() {
        let bp = stats(&[0.0, 25.0, 50.0, 75.0, 1000.0]);
        assert_eq!((bp.q1, bp.median, bp.q3), (25.0, 50.0, 75.0));
        assert_eq!(bp.mean, 230.0);
        assert_eq!((bp.whisker_min, bp.whisker_max), (0.0, 75.0));
        assert_eq!(bp.outliers, vec![1000.0]);

        let bp = stats(&[1.0, 2.0, 3.0, 4.0, 5.0, 30.0]);
        assert_eq!((bp.q1, bp.median, bp.q3), (2.25, 3.5, 4.75));
        assert_eq!((bp.whisker_min, bp.whisker_max), (1.0, 5.0));
        assert_eq!(bp.outliers, vec![30.0]);
    }

    #[test]
    fn unsorted_samples_are_sorted_and_null_counts_as_zero() {
        let bp = box_point_from_samples(&[Some(5.0), None, Some(1.0), Some(3.0)]);
        assert_eq!((bp.min, bp.max), (0.0, 5.0));
        assert_eq!((bp.q1, bp.median, bp.q3), (0.75, 2.0, 3.5));
        assert_eq!(bp.mean, 2.25);
        assert_eq!(bp.sample_slots, 4);
    }

    #[test]
    fn near_duplicate_outliers_collapse() {
        let bp = stats(&[
            -100.0, -100.005, 10.0, 11.0, 12.0, 13.0, 14.0, 200.0, 200.001,
        ]);
        assert_eq!(bp.outliers, vec![-100.005, 200.001]);
    }

    #[test]
    fn empty_rows_have_no_statistics() {
        let bp = box_point_from_samples(&[]);
        assert!(!bp.is_drawable());
        assert_eq!(bp.sample_slots, 0);
    }
}
