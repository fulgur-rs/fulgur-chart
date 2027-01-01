//! The ticks of a Chart.js `time` / `timeseries` x axis, built the way `TimeScale` does
//! (`determineDataLimits`, `_generate`, `buildTicks`, `initOffsets`,
//! `_tickFormatFunction`). The labels' rotation and auto-skip are applied afterwards by
//! the shared Chart.js x label layout.

use crate::ir::{AxisSpec, ScaleKind, TimeTickSource, TimeUnit};
use crate::temporal::date_fns::{self, UNITS};
use crate::temporal::{ChartjsTimeMap, format_timestamp};
use crate::text::TextMeasurer;

/// One tick of a Chart.js time axis before auto-skip.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TimeTick {
    pub(crate) value: i64,
    pub(crate) major: bool,
    pub(crate) label: String,
}

/// The ticks and projection of a Chart.js time x axis.
#[derive(Clone, Debug)]
pub(crate) struct TimeAxis {
    /// Every tick in ascending order, before auto-skip.
    pub(crate) ticks: Vec<TimeTick>,
    pub(crate) map: ChartjsTimeMap,
}

/// Builds the axis from the label timestamps (`labels`) and the timestamps that carry
/// data (`data`, `getDataTimestamps`). `width` is the scale's length, which sets how
/// many example labels fit (`_getLabelCapacity`); `font` is the tick label font size.
pub(crate) fn build(
    axis: &AxisSpec,
    labels: &[i64],
    data: &[i64],
    width: f64,
    m: &TextMeasurer,
    font: f32,
) -> TimeAxis {
    build_oriented(axis, labels, data, width, m, font, true)
}

/// [`build`] for an axis that runs across (`horizontal`) or up the chart: a vertical
/// axis counts its label capacity by the labels' height (`_getLabelSize`).
pub(crate) fn build_oriented(
    axis: &AxisSpec,
    labels: &[i64],
    data: &[i64],
    width: f64,
    m: &TextMeasurer,
    font: f32,
    horizontal: bool,
) -> TimeAxis {
    let sorted = |values: &[i64]| {
        let mut values = values.to_vec();
        values.sort_unstable();
        values.dedup();
        values
    };
    let labels = sorted(labels);
    let data = sorted(data);
    // `determineDataLimits`: the label bounds and the data bounds.
    let mut bounds = labels.clone();
    bounds.extend_from_slice(&data);
    let (min, max) = limits(axis, &sorted(&bounds));
    let default_time = crate::ir::TimeOptions::default();
    let time = axis.time.as_ref().unwrap_or(&default_time);
    let min_unit = time.min_unit.unwrap_or(TimeUnit::Millisecond);
    let capacity = || label_capacity(axis, min, width, m, font, horizontal);
    let series = axis.scale_kind == ScaleKind::Timeseries;

    // buildTicks: the candidate timestamps.
    let timestamps = if axis.ticks.time_source == TimeTickSource::Labels {
        labels.clone()
    } else if series {
        // TimeSeriesScale._generate: the data, with the limits added.
        let mut timestamps = data.clone();
        if !timestamps.contains(&min) || timestamps.is_empty() {
            timestamps.insert(0, min);
        }
        if !timestamps.contains(&max) || timestamps.len() == 1 {
            timestamps.push(max);
        }
        timestamps.sort_unstable();
        timestamps
    } else {
        let unit = time
            .unit
            .unwrap_or_else(|| unit_for_auto_ticks(min_unit, min, max, capacity()));
        let snap = (axis.ticks.time_source == TimeTickSource::Data).then_some(data.as_slice());
        let week_start = time.week_start.filter(|_| unit == TimeUnit::Week);
        generate(min, max, unit, step_size(axis), week_start, snap)
    };
    let in_range: Vec<i64> = timestamps
        .iter()
        .copied()
        .filter(|value| (min..=max).contains(value))
        .collect();
    let auto_skip = axis.ticks.label_layout.unwrap_or_default().auto_skip;
    let unit = time.unit.unwrap_or_else(|| {
        if auto_skip {
            unit_for_auto_ticks(min_unit, min, max, capacity())
        } else {
            unit_for_formatting(in_range.len(), min_unit, min, max)
        }
    });
    let major_unit = (axis.ticks.major_enabled && unit != TimeUnit::Year)
        .then(|| major_unit(unit))
        .flatten();

    // `_getTimestampsForTable`: the data timestamps and the label timestamps. For a
    // timeseries axis `_generate` has already added the limits to the cached data
    // timestamps, so the table and the offsets include them.
    let table: Vec<i64> = {
        let mut table = if series && axis.ticks.time_source != TimeTickSource::Labels {
            timestamps.clone()
        } else {
            data.clone()
        };
        table.extend_from_slice(&labels);
        sorted(&table)
    };
    let mut map = ChartjsTimeMap::new(min, max, series.then_some(table.as_slice()));
    if axis.offset {
        if series {
            map.set_offsets(&table);
        } else {
            map.set_offsets(&timestamps);
        }
    }

    let ticks = in_range
        .into_iter()
        .map(|value| {
            let major = major_unit.is_some_and(|major| date_fns::start_of(value, major) == value);
            let label_unit = match major_unit {
                Some(major_unit) if major => major_unit,
                _ => unit,
            };
            TimeTick {
                value,
                major,
                label: label(axis, value, label_unit),
            }
        })
        .collect();
    TimeAxis { ticks, map }
}

/// `determineDataLimits`: the data range, widened by a suggested bound and replaced by
/// a hard one, at least a millisecond wide.
fn limits(axis: &AxisSpec, data: &[i64]) -> (i64, i64) {
    let valid = |value: f64| crate::layout::common::temporal_value_is_valid(value);
    let user_min = axis.min.filter(|v| valid(*v)).map(|v| v.trunc() as i64);
    let user_max = axis.max.filter(|v| valid(*v)).map(|v| v.trunc() as i64);
    let mut min = user_min
        .or_else(|| {
            axis.suggested_min
                .filter(|v| valid(*v))
                .map(|v| v.trunc() as i64)
        })
        .unwrap_or(i64::MAX);
    let mut max = user_max
        .or_else(|| {
            axis.suggested_max
                .filter(|v| valid(*v))
                .map(|v| v.trunc() as i64)
        })
        .unwrap_or(i64::MIN);
    if user_min.is_none()
        && let Some(&first) = data.first()
    {
        min = min.min(first);
    }
    if user_max.is_none()
        && let Some(&last) = data.last()
    {
        max = max.max(last);
    }
    // A missing bound: Chart.js uses today's start / end of `time.unit` (day by
    // default). A static render keeps the output stable instead: one day from the
    // other bound, or the epoch's first day when neither is known.
    const DAY: i64 = 86_400_000;
    match (min == i64::MAX, max == i64::MIN) {
        (true, true) => {
            min = 0;
            max = DAY;
        }
        (true, false) => min = max.saturating_sub(DAY),
        (false, true) => max = min.saturating_add(DAY),
        (false, false) => {}
    }
    (
        min.min(max.saturating_sub(1)),
        max.max(min.saturating_add(1)),
    )
}

/// `ticks.stepSize` as a whole number of units (default 1).
fn step_size(axis: &AxisSpec) -> i64 {
    axis.ticks
        .step_size
        .filter(|step| step.is_finite() && *step >= 1.0)
        .map_or(1, |step| step.trunc().min(1e9) as i64)
}

/// Chart.js `_generate` refuses more steps than this.
const CHARTJS_MAX_STEPS: usize = 100_000;

/// `TimeScale._generate`: a tick every `step` units from the unit start before `min`
/// until `max`; weekly ticks start on `week_start` (`isoWeekday`) when it is set. With
/// `snap` (`ticks.source: "data"`) each one moves to the first data timestamp at or after
/// it (the last one past the data).
fn generate(
    min: i64,
    max: i64,
    unit: TimeUnit,
    step: i64,
    week_start: Option<u8>,
    snap: Option<&[i64]>,
) -> Vec<i64> {
    // Chart.js generates every step and throws past 100000 of them; widen the step only
    // there, so the output stays bounded.
    let estimate = date_fns::diff(max, min, unit) / step as f64;
    let step = if estimate > CHARTJS_MAX_STEPS as f64 {
        step.saturating_mul((estimate / CHARTJS_MAX_STEPS as f64).ceil() as i64)
    } else {
        step
    };
    let mut ticks = std::collections::BTreeSet::new();
    let mut add_tick = |time: i64| match snap {
        None => {
            ticks.insert(time);
        }
        Some([]) => {}
        Some(timestamps) => {
            let after = timestamps.partition_point(|&value| value < time);
            ticks.insert(timestamps[after.min(timestamps.len() - 1)]);
        }
    };
    let mut time = match week_start {
        Some(day) => date_fns::start_of_week(min, day),
        None => date_fns::start_of(min, unit),
    };
    let mut count = 0;
    while time < max && count <= CHARTJS_MAX_STEPS {
        add_tick(time);
        match date_fns::add(time, step, unit) {
            Some(next) if next > time => time = next,
            _ => return ticks.into_iter().collect(),
        }
        count += 1;
    }
    if time == max || count == 1 {
        add_tick(time);
    }
    ticks.into_iter().collect()
}

/// `_getLabelCapacity(min)`: how many example labels (the `millisecond` format, or the
/// configured unit's), turned to `maxRotation`, fit along the axis, less one.
fn label_capacity(
    axis: &AxisSpec,
    example: i64,
    width: f64,
    m: &TextMeasurer,
    font: f32,
    horizontal: bool,
) -> f64 {
    let unit = axis
        .time
        .as_ref()
        .and_then(|time| time.unit)
        .unwrap_or(TimeUnit::Millisecond);
    let text = label(axis, example, unit);
    // `_getLabelSize`: a horizontal axis measures at `maxRotation`, a vertical one at
    // `minRotation` and by the labels' height.
    let layout = axis.ticks.label_layout.unwrap_or_default();
    let rotation = if horizontal {
        layout.max_rotation
    } else {
        layout.min_rotation
    }
    .to_radians();
    let label_width = f64::from(m.width(&text, font));
    let size = if horizontal {
        label_width * rotation.cos() + f64::from(font) * rotation.sin()
    } else {
        label_width * rotation.sin() + f64::from(font) * rotation.cos()
    };
    let capacity = if size > 0.0 {
        (width / size).floor() - 1.0
    } else {
        f64::INFINITY
    };
    if capacity > 0.0 { capacity } else { 1.0 }
}

/// `determineUnitForAutoTicks`: the smallest common unit from `min_unit` whose steps
/// cover the range within `capacity` ticks.
fn unit_for_auto_ticks(min_unit: TimeUnit, min: i64, max: i64, capacity: f64) -> TimeUnit {
    let span = max as f64 - min as f64;
    let first = UNITS.iter().position(|&unit| unit == min_unit).unwrap_or(0);
    for &unit in &UNITS[first..UNITS.len() - 1] {
        let (common, size, steps) = date_fns::interval(unit);
        let factor = steps.unwrap_or(9_007_199_254_740_991.0);
        if common && (span / (factor * size)).ceil() <= capacity {
            return unit;
        }
    }
    TimeUnit::Year
}

/// `determineUnitForFormatting`: the largest common unit from `min_unit` that the range
/// spans at least `count - 1` times.
fn unit_for_formatting(count: usize, min_unit: TimeUnit, min: i64, max: i64) -> TimeUnit {
    let first = UNITS.iter().position(|&unit| unit == min_unit).unwrap_or(0);
    for &unit in UNITS[first..].iter().rev() {
        let (common, _, _) = date_fns::interval(unit);
        if common && date_fns::diff(max, min, unit) >= count as f64 - 1.0 {
            return unit;
        }
    }
    UNITS[first]
}

/// `determineMajorUnit`: the next larger common unit.
fn major_unit(unit: TimeUnit) -> Option<TimeUnit> {
    let index = UNITS.iter().position(|&candidate| candidate == unit)?;
    UNITS[index + 1..]
        .iter()
        .copied()
        .find(|&candidate| date_fns::interval(candidate).0)
}

/// A tick label in `unit`'s display format: the configured one, else the adapter's.
fn label(axis: &AxisSpec, value: i64, unit: TimeUnit) -> String {
    axis.time
        .as_ref()
        .and_then(|time| time.display_formats.get(&unit))
        .and_then(|format| format_timestamp(value, format))
        .unwrap_or_else(|| date_fns::default_label(value, unit))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;
    /// 2024-03-01T00:00:00Z, a Friday.
    const MARCH_1: i64 = 1_709_251_200_000;

    fn axis(kind: ScaleKind) -> AxisSpec {
        AxisSpec {
            title: None,
            min: None,
            max: None,
            suggested_min: None,
            suggested_max: None,
            begin_at_zero: false,
            offset: false,
            band_padding: crate::ir::BandPadding::default(),
            grid: crate::ir::AxisGrid::default(),
            border: crate::ir::AxisBorder::default(),
            scale_kind: kind,
            time: None,
            ticks: crate::ir::AxisTickOptions {
                label_layout: Some(crate::ir::TickLabelLayout::default()),
                label_padding: Some(3.0),
                ..Default::default()
            },
            top: false,
        }
    }

    fn measurer() -> TextMeasurer<'static> {
        TextMeasurer::new(crate::font::TEST_FONT).unwrap()
    }

    #[test]
    fn timeseries_ticks_sit_on_the_data() {
        let positions = [MARCH_1, MARCH_1 + 3 * DAY, MARCH_1 + 24 * DAY];
        let built = build(
            &axis(ScaleKind::Timeseries),
            &positions,
            &positions,
            700.0,
            &measurer(),
            12.0,
        );
        let values: Vec<i64> = built.ticks.iter().map(|tick| tick.value).collect();
        assert_eq!(values, positions);
        assert_eq!(built.ticks[1].label, "Mar 4");
        // Evenly spaced by index.
        assert!((built.map.fraction((MARCH_1 + 3 * DAY) as f64) - 0.5).abs() < 1e-9);
        // Over a few days the ticks label hours, as Chart.js does.
        let short = [MARCH_1, MARCH_1 + 3 * DAY, MARCH_1 + 4 * DAY];
        let built = build(
            &axis(ScaleKind::Timeseries),
            &short,
            &short,
            700.0,
            &measurer(),
            12.0,
        );
        assert_eq!(built.ticks[1].label, "12AM");
    }

    #[test]
    fn data_source_snaps_each_day_to_the_next_data_point() {
        let mut spec = axis(ScaleKind::Time);
        spec.ticks.time_source = TimeTickSource::Data;
        let positions = [MARCH_1, MARCH_1 + 3 * DAY, MARCH_1 + 4 * DAY];
        let built = build(&spec, &positions, &positions, 700.0, &measurer(), 12.0);
        let values: Vec<i64> = built.ticks.iter().map(|tick| tick.value).collect();
        assert_eq!(values, positions);
    }

    #[test]
    fn major_ticks_take_the_larger_unit_format() {
        let mut spec = axis(ScaleKind::Timeseries);
        spec.ticks.major_enabled = true;
        let positions = [MARCH_1 - DAY, MARCH_1, MARCH_1 + 20 * DAY];
        let built = build(&spec, &positions, &positions, 700.0, &measurer(), 12.0);
        let labels: Vec<(&str, bool)> = built
            .ticks
            .iter()
            .map(|tick| (tick.label.as_str(), tick.major))
            .collect();
        assert_eq!(
            labels,
            [("Feb 29", false), ("Mar 2024", true), ("Mar 21", false)]
        );
    }

    #[test]
    fn offsets_follow_init_offsets() {
        let mut spec = axis(ScaleKind::Timeseries);
        spec.offset = true;
        let positions: Vec<i64> = (0..20).map(|day| MARCH_1 + day * DAY).collect();
        let built = build(&spec, &positions, &positions, 700.0, &measurer(), 12.0);
        // Half a slot on each side: 1/19 / 2 of the decimal range, shrunk by the factor.
        let start = 1.0 / 19.0 / 2.0;
        let expected = start / (1.0 + 2.0 * start);
        assert!((built.map.fraction(MARCH_1 as f64) - expected).abs() < 1e-9);
    }

    #[test]
    fn auto_time_ticks_step_through_the_chosen_unit() {
        let positions = [MARCH_1, MARCH_1 + 10 * DAY];
        let built = build(
            &axis(ScaleKind::Time),
            &positions,
            &positions,
            700.0,
            &measurer(),
            12.0,
        );
        assert_eq!(built.ticks.len(), 11);
        assert_eq!(built.ticks[0].label, "Mar 1");
    }

    #[test]
    fn timeseries_table_includes_a_user_min_outside_the_data() {
        // Chart.js: data at days 10, 11, 30 with min at day 5 gives the table
        // [d5, d10, d11, d30], so d10 sits at 1/3 and the offsets are 1/6.
        let mut spec = axis(ScaleKind::Timeseries);
        spec.min = Some((MARCH_1 + 5 * DAY) as f64);
        spec.offset = true;
        let positions = [MARCH_1 + 10 * DAY, MARCH_1 + 11 * DAY, MARCH_1 + 30 * DAY];
        let built = build(&spec, &positions, &positions, 700.0, &measurer(), 12.0);
        let mut plain = spec.clone();
        plain.offset = false;
        let unoffset = build(&plain, &positions, &positions, 700.0, &measurer(), 12.0);
        assert!((unoffset.map.fraction((MARCH_1 + 10 * DAY) as f64) - 1.0 / 3.0).abs() < 1e-9);
        let start = built.map.fraction((MARCH_1 + 5 * DAY) as f64);
        assert!(
            (start - (1.0 / 6.0) / (1.0 + 2.0 / 6.0)).abs() < 1e-9,
            "{start}"
        );
    }

    #[test]
    fn a_lone_user_bound_survives_empty_data() {
        let mut spec = axis(ScaleKind::Time);
        spec.min = Some(MARCH_1 as f64);
        assert_eq!(limits(&spec, &[]), (MARCH_1, MARCH_1 + DAY));
        let mut spec = axis(ScaleKind::Time);
        spec.max = Some(MARCH_1 as f64);
        assert_eq!(limits(&spec, &[]), (MARCH_1 - DAY, MARCH_1));
    }
}
