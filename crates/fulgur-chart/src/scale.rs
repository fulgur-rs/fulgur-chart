//! 線形スケールと nice ticks（1-2-5 ステップ）。すべて決定的な純関数。

use crate::ir::{AxisTickOptions, VegaScaleCurve};
use crate::temporal::TemporalScale;

pub(crate) const MAX_TICK_INTERVALS: usize = 1_000;

/// 値→ピクセルの線形写像。px_min>px_max（y軸の上下反転）も許容。
#[derive(Debug, Clone)]
pub struct LinearScale {
    d0: f64,
    d1: f64,
    p0: f64,
    p1: f64,
    /// `d0` and `d1` are on this curve.
    curve: VegaScaleCurve,
    clamp: bool,
}

impl LinearScale {
    pub fn new(d0: f64, d1: f64, p0: f64, p1: f64) -> Self {
        Self {
            d0,
            d1,
            p0,
            p1,
            curve: VegaScaleCurve::Linear,
            clamp: false,
        }
    }

    /// The scale of a numeric axis from its smallest and largest value to two pixels.
    pub(crate) fn of_axis(options: &AxisTickOptions, domain: (f64, f64), p0: f64, p1: f64) -> Self {
        let Some(vega) = options.vega else {
            return Self::new(domain.0, domain.1, p0, p1);
        };
        let curve = vega.curve.facing(domain.1);
        Self {
            curve,
            clamp: vega.clamp,
            ..Self::new(curve.lift(domain.0), curve.lift(domain.1), p0, p1)
        }
    }

    pub fn map(&self, v: f64) -> f64 {
        let v = self.curve.lift(v);
        let span = self.d1 - self.d0;
        if span == 0.0 {
            return self.p0;
        }
        let t = if span.is_infinite() && self.d0.is_finite() && self.d1.is_finite() {
            let endpoint_scale = self.d0.abs().max(self.d1.abs());
            let scaled_d0 = self.d0 / endpoint_scale;
            let scaled_d1 = self.d1 / endpoint_scale;
            (v / endpoint_scale - scaled_d0) / (scaled_d1 - scaled_d0)
        } else {
            (v - self.d0) / span
        };
        let t = if self.clamp { t.clamp(0.0, 1.0) } else { t };
        let pixel_span = self.p1 - self.p0;
        if pixel_span.is_infinite() && self.p0.is_finite() && self.p1.is_finite() {
            self.p0 * (1.0 - t) + self.p1 * t
        } else {
            self.p0 + t * pixel_span
        }
    }

    pub(crate) fn unmap(&self, p: f64) -> f64 {
        self.curve.ground(self.unmap_lifted(p))
    }

    fn unmap_lifted(&self, p: f64) -> f64 {
        let pixel_span = self.p1 - self.p0;
        if pixel_span == 0.0 {
            return self.d0;
        }
        let t = (p - self.p0) / pixel_span;
        let data_span = self.d1 - self.d0;
        if data_span.is_finite() {
            self.d0 + t * data_span
        } else if self.d0.is_finite() && self.d1.is_finite() {
            let endpoint_scale = self.d0.abs().max(self.d1.abs());
            if endpoint_scale == 0.0 {
                self.d0
            } else {
                endpoint_scale
                    * (self.d0 / endpoint_scale * (1.0 - t) + self.d1 / endpoint_scale * t)
            }
        } else {
            self.d0 + t * data_span
        }
    }
}

impl VegaScaleCurve {
    /// The curve for a domain that ends at `end`: a logarithm takes negative numbers if all
    /// of them are.
    fn facing(self, end: f64) -> Self {
        match self {
            Self::Log { base, .. } => Self::Log {
                base,
                negative: end < 0.0,
            },
            curve => curve,
        }
    }

    /// Where a value stands on the curve. Steps along it are even.
    pub(crate) fn lift(self, value: f64) -> f64 {
        /// The smallest number above zero, which is a subnormal one.
        const LEAST: f64 = f64::from_bits(1);
        match self {
            Self::Linear => value,
            Self::Log { negative: true, .. } => -(-value).max(LEAST).ln(),
            Self::Log { .. } => value.max(LEAST).ln(),
            Self::Pow(0.5) => value.abs().sqrt().copysign(value),
            Self::Pow(exponent) => value.abs().powf(exponent).copysign(value),
            Self::Symlog(constant) => (value / constant).abs().ln_1p().copysign(value),
        }
    }

    /// The inverse of [`Self::lift`].
    pub(crate) fn ground(self, lifted: f64) -> f64 {
        match self {
            Self::Linear => lifted,
            Self::Log { negative: true, .. } => -(-lifted).exp(),
            Self::Log { .. } => lifted.exp(),
            Self::Pow(exponent) => lifted.abs().powf(1.0 / exponent).copysign(lifted),
            Self::Symlog(constant) => lifted.abs().exp_m1().copysign(lifted) * constant,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NiceTicks {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub ticks: Vec<f64>,
    /// What marks do with values outside the domain.
    pub overflow: Overflow,
}

/// What marks do with values outside the domain of their scale.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Overflow {
    /// They end at the edge of the plot (Chart.js).
    #[default]
    Cut,
    /// They reach out of the view (Vega). Bars and areas start at `base` in place of zero.
    Shown { base: f64 },
}

fn expand_finite_degenerate_domain(value: f64) -> (f64, f64) {
    if !value.is_finite() {
        return (0.0, 1.0);
    }
    let upper = value + 1.0;
    if upper.is_finite() && upper > value {
        return (value, upper);
    }

    // At magnitudes where +1.0 cannot advance, move one representable value
    // toward zero. This keeps f64::MAX endpoints finite and expands inward.
    let inward = f64::from_bits(value.to_bits() - 1);
    if value.is_sign_positive() {
        (inward, value)
    } else {
        (value, inward)
    }
}

/// `data_min`〜`data_max` を 1-2-5 系列の「きれいな」目盛りに丸める。
/// `target_count` は目安の目盛り間隔数（ticks数 - 1）。chart.js `maxTicksLimit=11` に合わせる場合は 10 を渡す。
/// 範囲が 0（縮退）でも panic しない。極端な有限値でも panic しない。
pub fn nice_ticks(data_min: f64, data_max: f64, target_count: usize) -> NiceTicks {
    // 1. 0除算回避。目盛り間隔数も上限を設け、極端な有限値での過大確保を防ぐ。
    let count = target_count.clamp(1, MAX_TICK_INTERVALS);

    // 2. 縮退（range<=0）: range を 1.0 とみなし data_max を +1.0 して汎用処理に乗せる。
    let (data_min, data_max) = if data_max - data_min <= 0.0 {
        expand_finite_degenerate_domain(data_min)
    } else {
        (data_min, data_max)
    };
    let range = data_max - data_min;

    // 3-5. 1-2-5 ステップを選ぶ。
    let raw_step = range / count as f64;
    let step = nice_step(raw_step);

    // 6. データ範囲を step グリッドに合わせて外側に丸める。
    let nice_min = (data_min / step).floor() * step;
    let nice_max = (data_max / step).ceil() * step;

    // 極端な有限値では、丸め計算が f64 の上限を超えて inf になる場合がある。
    // その場合は「nice」丸めを諦め、入力範囲を有限なまま等分して返す。
    if !nice_min.is_finite() || !nice_max.is_finite() || !step.is_finite() || step <= 0.0 {
        return bounded_ticks(data_min, data_max, count);
    }

    // 7. 整数 i から目盛りを生成（決定性のため浮動加算ループは使わない）。
    let intervals = ((nice_max - nice_min) / step).round();
    // nice_min と nice_max が両方有限でも、その差が f64::MAX を超えて span = inf に
    // なる場合がある（例: nice_min=-8e307, nice_max=1e308）。nice 境界を bounded_ticks
    // に渡すと LinearScale も同じ inf span を使い、全値が p0 にマップされる。
    // data_min/data_max は入力境界なので span が有限であることが保証されている。
    if !intervals.is_finite() || intervals < 1.0 || intervals > MAX_TICK_INTERVALS as f64 {
        return bounded_ticks(data_min, data_max, count);
    }
    let n = intervals as usize;
    let mut ticks: Vec<f64> = (0..=n).map(|i| nice_min + i as f64 * step).collect();
    ticks.dedup_by(|left, right| *left == *right);
    let step = if ticks.len() < n + 1 && ticks.len() == 2 {
        ticks[1] - ticks[0]
    } else {
        step
    };

    // 8.
    NiceTicks {
        min: nice_min,
        max: nice_max,
        step,
        ticks,
        overflow: Default::default(),
    }
}

/// Chart.js 線形軸の `ticks` 設定を反映した目盛りを生成する。
///
/// `maxTicksLimit` の既定値は `stepSize` がない場合だけ Chart.js と同じ 11。指定された
/// `stepSize` は明示上限か生成安全上限に達しない限り維持する。両端 bounds と `stepSize`
/// が整数個の間隔を作れる場合は `count` より優先し、それ以外は `count` を使う。
/// `precision` は `stepSize` がない場合だけ間隔を切り上げる。
pub fn configured_ticks(
    data_min: f64,
    data_max: f64,
    options: &AxisTickOptions,
    hard_min: Option<f64>,
    hard_max: Option<f64>,
) -> NiceTicks {
    if let Some(vega) = options.vega {
        return vega_ticks(data_min, data_max, options, vega);
    }
    let requested_step = options
        .step_size
        .filter(|step| step.is_finite() && *step > 0.0);
    let max_ticks = options
        .max_ticks_limit
        .unwrap_or_else(|| {
            if requested_step.is_some() {
                MAX_TICK_INTERVALS + 1
            } else {
                11
            }
        })
        .clamp(2, MAX_TICK_INTERVALS + 1);
    let base = nice_ticks(data_min, data_max, max_ticks - 1);
    let min_bound = hard_min.filter(|value| value.is_finite());
    let max_bound =
        hard_max.filter(|value| value.is_finite() && min_bound.is_none_or(|min| *value > min));
    let fixed_hard_bounds = requested_step.is_some_and(|requested| {
        if let (Some(min), Some(max)) = (min_bound, max_bound) {
            let spaces = (max - min) / requested;
            spaces.is_finite() && (spaces - spaces.round()).abs() <= spaces.abs().max(1.0) * 1e-9
        } else {
            false
        }
    });

    if !fixed_hard_bounds && let Some(count) = options.count.filter(|count| *count >= 1) {
        let count = count.clamp(1, MAX_TICK_INTERVALS + 1);
        let min = min_bound.unwrap_or(base.min);
        let max = max_bound.unwrap_or(base.max);
        if count == 1 {
            return NiceTicks {
                min,
                max,
                step: base.step,
                ticks: vec![max],
                overflow: Default::default(),
            };
        }
        let span = max - min;
        let step = span / (count - 1) as f64;
        if span.is_finite() && span > 0.0 && step.is_finite() && step > 0.0 {
            let ticks = (0..count)
                .map(|index| {
                    if index + 1 == count {
                        max
                    } else {
                        min + index as f64 * step
                    }
                })
                .collect();
            return NiceTicks {
                min,
                max,
                step,
                ticks,
                overflow: Default::default(),
            };
        }
        return base;
    }

    let mut step = if let Some(unit) = requested_step {
        let multiples = (base.step / unit).ceil().max(1.0);
        let scaled = unit * multiples;
        if scaled.is_finite() && scaled > 0.0 {
            scaled
        } else {
            base.step
        }
    } else {
        base.step
    };
    if requested_step.is_none()
        && let Some(precision) = options.precision
    {
        let factor = 10f64.powi(precision.min(100) as i32);
        let scaled = step * factor;
        if factor.is_finite() && scaled.is_finite() {
            let rounded = scaled.ceil() / factor;
            if rounded.is_finite() && rounded > 0.0 {
                step = rounded;
            }
        }
    }

    let mut min = if fixed_hard_bounds {
        min_bound.unwrap_or(data_min)
    } else {
        nice_bound((data_min / step).floor() * step, step)
    };
    let mut max = if fixed_hard_bounds {
        max_bound.unwrap_or(data_max)
    } else {
        nice_bound((data_max / step).ceil() * step, step)
    };
    if !min.is_finite() || !max.is_finite() || !step.is_finite() || max <= min {
        return base;
    }
    let mut on_step_hard_bounds = fixed_hard_bounds && {
        let spaces = (max - min) / step;
        spaces.is_finite() && (spaces - spaces.round()).abs() <= spaces.abs().max(1.0) * 1e-9
    };

    let max_intervals = max_ticks.saturating_sub(1).max(1);
    let intervals = interval_count((max - min) / step, step);
    if !intervals.is_finite() {
        return base;
    }
    if intervals > max_intervals as f64 {
        let ideal = (max - min) / max_intervals as f64;
        let adjusted = requested_step.map_or_else(
            || nice_step(ideal),
            |unit| nice_step(ideal / unit).max(1.0) * unit,
        );
        if !adjusted.is_finite() || adjusted <= 0.0 {
            return base;
        }
        step = adjusted;
        on_step_hard_bounds = false;
        // Chart.js `generateTicks` rounds the range out to the final spacing (`niceMin` /
        // `niceMax`) even when `min` / `max` are set: the bounds are added as ticks of
        // their own. Only bounds a `stepSize` divides keep them as the ends.
        if !fixed_hard_bounds || min_bound.is_none() {
            min = nice_bound((data_min / step).floor() * step, step);
        }
        if !fixed_hard_bounds || max_bound.is_none() {
            max = nice_bound((data_max / step).ceil() * step, step);
        }
    }

    configured_ticks_from_step(min, max, step, on_step_hard_bounds, base)
}

/// Chart.js counts `(niceMax - niceMin) / spacing` intervals, taking a count within
/// `spacing / 1000` of a whole number as that number, so float error does not add a space.
fn interval_count(spaces: f64, step: f64) -> f64 {
    let whole = spaces.round();
    if (spaces - whole).abs() <= step / 1000.0 {
        whole
    } else {
        spaces.ceil()
    }
}

/// Chart.js rounds a computed nice bound to the decimals of the step (`spacingFactor`), so
/// float error such as 0.30000000000000004 does not count as extra decimals of the bound.
fn nice_bound(value: f64, step: f64) -> f64 {
    decimal_places(step)
        .map(|places| 10f64.powi(places))
        .and_then(|factor| round_to(value, factor))
        .unwrap_or(value)
}

/// `value` rounded to `1 / factor`, or `None` when `value * factor` is past 2^53, where
/// doubles no longer hold every integer and rounding would move `value` off its own grid
/// point (1801439850948199 * 10 rounds to 1801439850948199.25).
fn round_to(value: f64, factor: f64) -> Option<f64> {
    const EXACT_INTEGER_LIMIT: f64 = 9_007_199_254_740_992.0;
    let scaled = value * factor;
    if !scaled.is_finite() || scaled.abs() >= EXACT_INTEGER_LIMIT {
        return None;
    }
    Some(scaled.round() / factor).filter(|rounded| rounded.is_finite())
}

/// Chart.js `_decimalPlaces`: the decimals needed to write `value` exactly, or `None` when
/// it needs more than 20 (very small or non-decimal values), where rounding would merge
/// distinct ticks.
fn decimal_places(value: f64) -> Option<i32> {
    if !value.is_finite() {
        return Some(0);
    }
    let mut factor = 1.0;
    for places in 0..=20 {
        if (value * factor).round() / factor == value {
            return Some(places);
        }
        factor *= 10.0;
    }
    None
}

/// `on_step_hard_bounds`: both bounds are explicit and `max` lies on the step from `min`;
/// Chart.js then ends the ticks on `max` itself (`niceMax = max`), whatever float error the
/// last step accumulates.
fn configured_ticks_from_step(
    min: f64,
    max: f64,
    step: f64,
    on_step_hard_bounds: bool,
    base: NiceTicks,
) -> NiceTicks {
    let spaces = (max - min) / step;
    let intervals = if on_step_hard_bounds {
        spaces.round()
    } else {
        interval_count(spaces, step)
    };
    if !intervals.is_finite() || intervals > MAX_TICK_INTERVALS as f64 {
        return base;
    }
    let mut ticks = Vec::with_capacity(intervals as usize + 1);
    // Chart.js rounds each tick to the decimals of the step and the first tick, so float
    // error (0.1 * 3 is 0.30000000000000004) does not push a tick past a decimal bound.
    let factor = decimal_places(step)
        .zip(decimal_places(min))
        .map(|(step_places, min_places)| 10f64.powi(step_places.max(min_places)));
    for index in 0..=(intervals as usize) {
        let raw = min + index as f64 * step;
        if on_step_hard_bounds && index >= 1 && index as f64 == intervals {
            ticks.push(max);
            break;
        }
        let value = factor
            .and_then(|factor| round_to(raw, factor))
            .unwrap_or(raw);
        // A tick past `max` only after rounding is still on the grid: a computed nice max
        // carries the same float error as the raw tick (-0.30000000000000004 rounds to -0.3,
        // which Chart.js keeps because it rounds niceMax too).
        if !value.is_finite() || (value > max && raw > max) {
            break;
        }
        if ticks.last().is_none_or(|last| *last != value) {
            ticks.push(value);
        }
    }
    let actual_step = ticks.get(1).map_or(step, |next| *next - ticks[0]);
    // Chart.js rounds niceMax with the ticks, so a top tick past `max` only by float error
    // widens the axis to it instead of falling outside the domain.
    let max = ticks.last().map_or(max, |last| last.max(max));
    NiceTicks {
        min,
        max,
        step: actual_step,
        ticks,
        overflow: Default::default(),
    }
}

/// 対数スケールの目盛りセット。`major` は 10^n(ラベル表示対象)、`minor` は
/// 各 decade の mantissa 2..9 倍(ラベルなしグリッド用)。両方とも値空間(データ空間)の
/// 実値であり、log10 変換は `ValueScale::Log` が写像時に行う。
///
/// # テストされている構造的不変条件
///
/// 以下は `log_ticks` のテストモジュール(`log_ticks_brackets_domain_for_reasonable_inputs`
/// 等の property スタイルテスト群、および単体テスト)で複数のドメインに対して
/// 固定されている契約。`log_ticks` 自身はもう実写像のクランプ境界には使われていない
/// (それは `log_ticks_within` の役割 — このモジュール下部の doc 参照。`log_ticks` は
/// 「decade 境界へ外側丸めした目盛集合」が欲しい汎用ユーティリティとして引き続き
/// 独立にテストされている)が、契約は変わらないためここに明示しておく:
/// - **ドメインブラケティング:** 縮退していない「妥当な」ドメインでは
///   `min <= data_min` かつ `max >= data_max`(極端/縮退したドメインでの例外は
///   `log_ticks` 関数のドキュメントコメントを参照)。
/// - `major`・`minor` はともに昇順ソート済み。
/// - `major` の各要素は厳密に 10 の整数乗(`10^n`)。
/// - `min == major[0]`、`max == major[major.len() - 1]`(どちらも 10 の整数乗)。
/// - `minor` は最上位 decade(`major` の最後の要素が表す decade)の mantissa
///   倍数を含まない。含めると必ず `max` を超えてしまうため、意図的に除外している。
/// - `log_ticks` はどんな有限入力の組(順序が `data_min > data_max` でも、
///   負値・0・NaN が混じっていても)に対してもパニックしない。
///
/// # 非目標: chart.js との tick-for-tick / ラベル可視性ルールの parity
///
/// chart.js 実機の `generateTicks()` は decade+mantissa(2..9) よりも複雑な規則
/// (単一 decade ドメインでの細分化、複数 decade ドメインでの非対称な mantissa=1.5
/// tick 挿入)とラベル可視性ルール(`Ticks.formatters.logarithmic`)を持つが、
/// `log_ticks` は意図的にこれらを再現しない。上記の構造的不変条件のみが
/// テスト・保証される範囲であり、それ以上を期待しないこと。
/// Chart.js の対数軸そのものは [`chartjs_log_ticks`] / [`log_axis_ticks`] が
/// `generateTicks` とラベル規則を移植して描く(`log_ticks_within` はその生成が
/// 歩けないドメインのフォールバックとしてだけ残る)。
/// 経緯・実測根拠: `docs/plans/2026-08-08-fulgur-chart-smw-logarithmic-scale.md`
/// の「Task 6 実測結果」節(特に末尾の「スコープ決定」小節)、および
/// `bd show fulgur-chart-smw` の acceptance フィールド。
#[derive(Clone, Debug, PartialEq)]
pub struct LogTicks {
    pub min: f64,
    pub max: f64,
    pub major: Vec<f64>,
    pub minor: Vec<f64>,
}

/// nice_ticks の MAX_TICK_INTERVALS と同じ趣旨: 極端なドメイン(例 1..1e300)で
/// decade 数が爆発しないよう上限を設ける。この値は `10f64.powi` が有限を保てる
/// 指数の限界(10^308 は有限、10^309 は inf)とも一致させ、指数クランプの境界にも使う。
///
/// これは数値的な安全弁(inf/NaN 化の防止)であり、目盛の「本数」自体の上限では
/// ない点に注意。本数の上限は `MAX_TICK_INTERVALS` 側で別途担う(下記参照)。
const MAX_LOG_DECADES: i32 = 308;

/// `v` が(丸め誤差を許容して)ちょうど 10 の整数乗かどうかを判定する。
/// `layout::common::log_value_domain` の beginAtZero 特例と、`log_ticks_within` の
/// decade 指数判定(浮動小数の `log10()` が厳密な整数を返すとは限らないための
/// 補正)の両方で使う。
pub(crate) fn is_exact_decade_boundary(v: f64) -> bool {
    if !v.is_finite() || v <= 0.0 {
        return false;
    }
    let exp = v.log10().round();
    (10f64.powf(exp) - v).abs() < v * 1e-9
}

/// `data_min`..`data_max`(共に正の有限値)を 10^n の decade 境界に丸め、
/// 主目盛(10^n)と minor目盛(mantissa 2..9)を生成する。
/// 呼び出し側契約: `data_min > 0.0 && data_max >= data_min && 両方有限`。
///
/// 注意: `min <= data_min` は無条件の保証ではない。ドメインが
/// `MAX_LOG_DECADES`(308)decade 以内に収まり、かつ `data_min >= f64::MIN_POSITIVE`
/// である場合にのみ成り立つ。それ以外の極端/縮退した入力
/// (例: `data_min` が非正規化数(subnormal)に近い極小値、あるいはドメインが
/// 308 decade を超えて広がる場合)では、指数クランプにより `min` が
/// `data_min` を上回ることがある。
///
/// # 目盛数のガード(MAX_TICK_INTERVALS)
///
/// `MAX_LOG_DECADES` は inf/NaN 化を防ぐだけで、decade 数そのものは最大 616
/// (major 617本)まで許容してしまう。加えて各 decade は minor(mantissa 2..9)を
/// 8本持つため、フル展開すると `9 * decades + 1` 本の目盛になり、縮退した
/// ドメイン(例: `data_min<=0` が `f64::MIN_POSITIVE` にフォールバックし、308
/// decade 近くに広がるケース)では容易に数千本へ達する。
/// これを避けるため、フル展開時の本数が `nice_ticks` と共通の
/// `MAX_TICK_INTERVALS` を超える場合は minor 目盛の生成を省略し、major
/// (decade 境界)のみを返す。`MAX_LOG_DECADES` による decade 数の上限(616)
/// があるため、minor を省略すれば major だけで必ず `MAX_TICK_INTERVALS`
/// 未満に収まる(617 < 1000)。ドメインを覆う契約(上記の
/// ブラケティング規則)は major のみになっても変わらず維持される。
pub fn log_ticks(data_min: f64, data_max: f64) -> LogTicks {
    let data_min = if data_min.is_finite() && data_min > 0.0 {
        data_min
    } else {
        f64::MIN_POSITIVE
    };
    // data_min が f64::MAX 付近(例: 1.7e308)だと、この乗算自体が inf に
    // オーバーフローし得る。それでも正しく動くのは暗黙の頑健性による: 後段の
    // data_max.log10().ceil() as i32 という f64→i32 キャストは Rust の cast
    // セマンティクスにより inf を i32::MAX に飽和させ、続く
    // .min(MAX_LOG_DECADES) がそれを有限範囲に収める。
    let data_max = if data_max.is_finite() && data_max >= data_min {
        data_max
    } else {
        data_min * 10.0
    };

    // 指数を [-MAX_LOG_DECADES, MAX_LOG_DECADES] の範囲に収め、10f64.powi が
    // オーバーフローして inf にならないようにする。
    //
    // オーバーフロー防止に実際に効いているのは次の 2 箇所だけ:
    // - lo_exp の上限を MAX_LOG_DECADES - 1 に制限すること。これにより、
    //   直後の hi_exp = max(hi_exp_raw, lo_exp + 1) で lo_exp + 1 が
    //   MAX_LOG_DECADES を超えることがなくなる(例: data_min = f64::MAX の
    //   とき、この上限がなければ lo_exp=308 → hi_exp=309 → 10^309 = inf)。
    // - hi_exp_raw の上限を MAX_LOG_DECADES に制限すること。これがないと、
    //   data_max が f64::MAX 付近のとき hi_exp_raw が 309 になり、
    //   MAX_LOG_DECADES(=308) を超えて 10f64.powi(hi_exp) がオーバーフローし得る。
    //
    // lo_exp の下限(-MAX_LOG_DECADES)はオーバーフロー防止ではなく、
    // 10f64.powi(lo_exp) が 0 にアンダーフローするのを防ぐためのもの
    // (data_min が非正規化数(subnormal)に近い極小値だと、クランプ前の
    // floor(log10(data_min)) はこれよりもさらに負になり得る。例:
    // f64 最小の非正規化数 5e-324 では floor(log10(..)) = -324)。
    //
    // hi_exp_raw には下限クランプを付けていない: lo_exp の下限が
    // -MAX_LOG_DECADES である以上 lo_exp + 1 は常に -MAX_LOG_DECADES + 1
    // 以上になるため、hi_exp = max(hi_exp_raw, lo_exp + 1) は hi_exp_raw
    // 側に下限クランプを足しても足さなくても結果が変わらない(= 何を
    // 設定しても不活性)。追加すると「対称に見える」だけで実質的な意味は
    // ないため、意図的に付けていない。
    let lo_exp = (data_min.log10().floor() as i32).clamp(-MAX_LOG_DECADES, MAX_LOG_DECADES - 1);
    let hi_exp_raw = (data_max.log10().ceil() as i32).min(MAX_LOG_DECADES);
    let hi_exp = hi_exp_raw.max(lo_exp + 1);
    // decade 数が上限を超える場合は、実データの上端を表す hi_exp を保ったまま
    // lo_exp を引き上げて範囲を狭める。逆に hi_exp を下げてしまうと、実際の
    // data_max より小さい max を返すことになり、「min/max はドメインを覆う
    // decade 境界である」という契約を破ってしまう。この結果、極端な入力では
    // min(= 10^lo_exp) が data_min を上回ることがある(関数doc コメント参照)。
    let lo_exp = lo_exp.max(hi_exp - MAX_LOG_DECADES);

    // フル展開(major 1本 + minor 8本 per decade、最上位decadeのみminorなし)
    // した場合の目盛総数が MAX_TICK_INTERVALS を超えるなら、minor の生成を
    // 省略して major(decade境界)のみにする。MAX_LOG_DECADES による decade数の
    // 上限(616)により、major だけなら617本で必ず MAX_TICK_INTERVALS(1000)
    // 未満に収まる。
    let decades = (hi_exp - lo_exp) as i64;
    let full_tick_count = 9 * decades + 1;
    let include_minor = full_tick_count <= MAX_TICK_INTERVALS as i64;

    let mut major = Vec::new();
    let mut minor = Vec::new();
    for exp in lo_exp..=hi_exp {
        let decade = 10f64.powi(exp);
        major.push(decade);
        if include_minor && exp < hi_exp {
            for mantissa in 2..=9 {
                minor.push(mantissa as f64 * decade);
            }
        }
    }

    LogTicks {
        min: 10f64.powi(lo_exp),
        max: 10f64.powi(hi_exp),
        major,
        minor,
    }
}

/// `domain_min`..`domain_max`(共に正の有限値、tight/生ドメイン)の**内側**に
/// 収まる対数目盛を生成する。`log_ticks` と異なりドメインを decade 境界へ
/// 外側丸め**しない** — `min`/`max` は渡した `domain_min`/`domain_max` を
/// そのまま返す。
///
/// 存在理由: `ValueScale::Log` のピクセル写像は(chart.js 実機で確認した通り)
/// tight データドメインをそのまま使う。`log_ticks` の decade 外側丸め済み範囲を
/// 写像に使うと、実データがプロット高さの一部にしか使われず圧縮されて見える
/// バグになる(PR #144 の自動レビュー P1 指摘)。かといって `log_ticks` の目盛を
/// そのままフィルタなしで使うと、範囲外の目盛がプロット境界の外側へ描かれて
/// しまう。この関数は両方を満たす: 目盛は必ず `[domain_min, domain_max]` の
/// 内側だけに生成される。
///
/// ドメイン内に decade 境界(10^n)が1つも収まらない場合(例: `[3.0, 7.0]`、
/// `[11.0, 89.0]`)、major が空になりラベルが1つも出せなくなる。この場合は
/// `nice_ticks` による線形の等間隔目盛にフォールバックし、`major` に詰めて返す
/// (`minor` は空のまま)。
///
/// # 目盛数のガード(MAX_TICK_INTERVALS)
///
/// `log_ticks` と同じ理由(fulgur-chart-8so): `domain_min`/`domain_max` が
/// (フォールバック経由も含め)数百 decade に及ぶと、フル展開時の目盛数が
/// `9 * decades` 程度まで膨れ、かつ tight ドメインフィルタ自体はこの爆発を
/// 抑止しない(ドメインが広い=フィルタがほぼ何も落とさないため)。
/// `log_ticks` と同じく、フル展開時の本数が `MAX_TICK_INTERVALS` を超える場合は
/// minor(mantissa 2..9)の生成を省略し major(decade境界、ドメイン内のみ)だけを
/// 返す。`MAX_LOG_DECADES` により `lo_exp`/`hi_exp` は各々 `[-308, 308]` に
/// クランプされるため decade 数は最大616、major だけなら617本で必ず
/// `MAX_TICK_INTERVALS` 未満に収まる。
///
/// # 非目標
///
/// `log_ticks` の非目標(このモジュール上部の `LogTicks` doc 参照)と同じく、
/// chart.js 実機の `generateTicks()` が単一 decade ドメインで生成する非常に
/// 細かい(0.1刻み等)非 decade 目盛や、そのラベル可視性の間引きルールは
/// 再現しない。ここでのフォールバックは「ドメイン内に収まる、ラベル可能な
/// 目盛が最低限存在すること」だけを保証する独自の簡略版。
pub fn log_ticks_within(domain_min: f64, domain_max: f64) -> LogTicks {
    let domain_min = if domain_min.is_finite() && domain_min > 0.0 {
        domain_min
    } else {
        f64::MIN_POSITIVE
    };

    // v の decade 指数を求める。log_ticks と同じ理由(浮動小数の log10() は
    // ちょうど 10^n でも整数を返すとは限らない)で、境界値は round()、
    // それ以外は floor() を使う。v が非有限(inf/NaN)でも log10()/as i32 の
    // 飽和キャストにより有限範囲へ収まる。
    let exp_of = |v: f64| -> i32 {
        let e = if is_exact_decade_boundary(v) {
            v.log10().round()
        } else {
            v.log10().floor()
        };
        (e as i32).clamp(-MAX_LOG_DECADES, MAX_LOG_DECADES)
    };
    let lo_exp = exp_of(domain_min);

    let domain_max = if domain_max.is_finite() && domain_max >= domain_min {
        domain_max
    } else {
        // domain_min * 10.0 だと domain_min が f64::MAX 近傍のとき inf に
        // オーバーフローしうる(log_ticks で回避済みの罠と同じ)。指数空間で
        // 1桁上げてから 10f64.powi で折り返す方が常に有限。それでもなお
        // domain_min を下回る場合(lo_exp が既に MAX_LOG_DECADES で頭打ちの
        // 極端な入力)は domain_min 自身に潰し、縮退した1点ドメインにする。
        (10f64.powi((lo_exp + 1).min(MAX_LOG_DECADES))).max(domain_min)
    };

    let hi_exp = exp_of(domain_max).max(lo_exp);

    // フル展開(mantissa 1..=9 × 各decade)時の目盛総数が MAX_TICK_INTERVALS を
    // 超えうる場合は、log_ticks と同じく minor の生成を省略する。decades は
    // MAX_LOG_DECADES のクランプにより最大616(major最大617本)に収まるため、
    // minor を省略すれば必ず MAX_TICK_INTERVALS 未満になる。
    let decades = (hi_exp - lo_exp) as i64;
    let full_tick_count = 9 * (decades + 1);
    let include_minor = full_tick_count <= MAX_TICK_INTERVALS as i64;

    let mut major = Vec::new();
    let mut minor = Vec::new();
    for exp in lo_exp..=hi_exp {
        let decade = 10f64.powi(exp);
        let top_mantissa = if include_minor { 9 } else { 1 };
        for mantissa in 1..=top_mantissa {
            let v = mantissa as f64 * decade;
            if v < domain_min || v > domain_max {
                continue;
            }
            if mantissa == 1 {
                major.push(v);
            } else {
                minor.push(v);
            }
        }
    }

    if major.is_empty() {
        // decade 境界がドメイン内に1つもない: 線形 nice_ticks へフォールバック。
        // nice_ticks は「見た目のいい」軸境界へ外側丸めする設計(例:
        // nice_ticks(100,10000,10) は min=0 まで広げる)なので、生成される
        // tick 自体が domain_min/domain_max の外へはみ出しうる。tight ドメインで
        // 描く以上そのままは使えないため、ドメイン内のものだけへ絞り込む。
        // 絞り込んだ結果が空になる(丸めが極端でどの nice tick もドメインに
        // 収まらない)場合は、ドメイン自身の両端をそのまま目盛にする
        // (最低限ラベルが2本は出ることを保証する最終フォールバック)。
        let mut fallback: Vec<f64> = nice_ticks(domain_min, domain_max, 10)
            .ticks
            .into_iter()
            .filter(|&v| v >= domain_min && v <= domain_max)
            .collect();
        if fallback.is_empty() {
            fallback = vec![domain_min, domain_max];
        }
        return LogTicks {
            min: domain_min,
            max: domain_max,
            major: fallback,
            minor: Vec::new(),
        };
    }

    LogTicks {
        min: domain_min,
        max: domain_max,
        major,
        minor,
    }
}

/// One tick of a Chart.js 4.6.2 `LogarithmicScale` (`generateTicks`): its value and the
/// significand the generator stepped through (`10` / `15` past the first decade).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChartjsLogTick {
    pub value: f64,
    pub significand: f64,
}

/// Exponents whose V8 `Math.pow(10, n)` lands one ulp above the correctly rounded `1e{n}`.
const V8_POW10_ULP_UP: [i32; 38] = [
    -307, -303, -278, -268, -246, -207, -163, -148, -145, -106, -104, -88, -76, -57, -39, -29, -24,
    -23, -21, -20, 29, 34, 39, 49, 58, 61, 111, 126, 165, 166, 169, 187, 210, 215, 225, 273, 274,
    275,
];
/// Exponents whose V8 `Math.pow(10, n)` lands one ulp below the correctly rounded `1e{n}`
/// (`Math.pow(10, -4)` is `0.00009999999999999999`).
const V8_POW10_ULP_DOWN: [i32; 31] = [
    -306, -222, -166, -138, -128, -122, -111, -101, -63, -32, -17, -5, -4, 26, 36, 42, 70, 95, 96,
    136, 142, 191, 218, 232, 242, 244, 260, 279, 284, 290, 294,
];

/// `Math.pow(10, exp)` as V8 computes it. Chart.js' log scale compares these results
/// exactly (`isMajor`, the formatter's significand), so `0.0001` is not a power of ten there.
pub(crate) fn js_pow10(exp: f64) -> f64 {
    static EXACT: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    if exp.fract() != 0.0 || !(-330.0..=310.0).contains(&exp) {
        return 10f64.powf(exp);
    }
    let n = exp as i32;
    let exact = EXACT.get_or_init(|| {
        (-330..=310)
            .map(|n: i32| format!("1e{n}").parse::<f64>().unwrap_or(0.0))
            .collect()
    })[(n + 330) as usize];
    if V8_POW10_ULP_UP.contains(&n) {
        f64::from_bits(exact.to_bits() + 1)
    } else if V8_POW10_ULP_DOWN.contains(&n) {
        f64::from_bits(exact.to_bits() - 1)
    } else {
        exact
    }
}

/// Chart.js `changeExponent`: `10^(floor(log10(value)) + by)`.
pub(crate) fn chartjs_change_exponent(value: f64, by: f64) -> f64 {
    js_pow10(chartjs_log10_floor(value) + by)
}

fn chartjs_log10_floor(v: f64) -> f64 {
    v.log10().floor()
}

/// Chart.js `startExp`: the exponent of the step that gives about ten steps over the range,
/// never above the exponent of `min`.
fn chartjs_log_start_exp(min: f64, max: f64) -> f64 {
    let steps = |range_exp: f64| {
        let range_step = js_pow10(range_exp);
        (max / range_step).ceil() - (min / range_step).floor()
    };
    let mut range_exp = chartjs_log10_floor(max - min);
    if !range_exp.is_finite() {
        return chartjs_log10_floor(min);
    }
    let mut guard = 0;
    while steps(range_exp) > 10.0 && guard < 2 * MAX_LOG_DECADES {
        range_exp += 1.0;
        guard += 1;
    }
    while steps(range_exp) < 10.0 && guard < 4 * MAX_LOG_DECADES {
        range_exp -= 1.0;
        guard += 1;
    }
    range_exp.min(chartjs_log10_floor(min))
}

/// Chart.js 4.6.2 `LogarithmicScale` `generateTicks`: ticks from `min` (or the user `min`)
/// stepping 1..9 × 10^exp and then by decade, ending with one tick at or past `max` (or the
/// user `max`). Returns nothing for a domain the generator can't walk.
pub(crate) fn chartjs_log_ticks(
    min: f64,
    max: f64,
    user_min: Option<f64>,
    user_max: Option<f64>,
) -> Vec<ChartjsLogTick> {
    // Chart.js `LogarithmicScale.parse` turns 0 into undefined and negatives into null, so
    // such bounds are ignored.
    let positive = |bound: Option<f64>| bound.filter(|v| v.is_finite() && *v > 0.0);
    let (user_min, user_max) = (positive(user_min), positive(user_max));
    let min = user_min.unwrap_or(min);
    if !(min.is_finite() && max.is_finite() && min > 0.0 && max > 0.0) {
        return Vec::new();
    }
    let min_exp = chartjs_log10_floor(min);
    let mut exp = chartjs_log_start_exp(min, max);
    if !exp.is_finite() || exp.abs() > MAX_LOG_DECADES as f64 {
        return Vec::new();
    }
    let mut precision = if exp < 0.0 { js_pow10(exp.abs()) } else { 1.0 };
    let step_size = js_pow10(exp);
    let base = if min_exp > exp {
        js_pow10(min_exp)
    } else {
        0.0
    };
    let start = ((min - base) * precision).round() / precision;
    let offset = ((min - base) / step_size / 10.0).floor() * step_size * 10.0;
    let mut significand = ((start - offset) / js_pow10(exp)).floor();
    let value_at = |significand: f64, exp: f64, precision: f64| {
        ((base + offset + significand * js_pow10(exp)) * precision).round() / precision
    };
    let mut value = user_min.unwrap_or_else(|| value_at(significand, exp, precision));
    let mut ticks = Vec::new();
    while value < max {
        if !value.is_finite() || ticks.len() >= MAX_TICK_INTERVALS {
            return Vec::new();
        }
        ticks.push(ChartjsLogTick { value, significand });
        if significand >= 10.0 {
            significand = if significand < 15.0 { 15.0 } else { 20.0 };
        } else {
            significand += 1.0;
        }
        if significand >= 20.0 {
            exp += 1.0;
            significand = 2.0;
            if exp >= 0.0 {
                precision = 1.0;
            }
        }
        value = value_at(significand, exp, precision);
    }
    let last = user_max.unwrap_or(value);
    if !last.is_finite() {
        // The step past the data overflowed (data near f64::MAX).
        return Vec::new();
    }
    ticks.push(ChartjsLogTick {
        value: last,
        significand,
    });
    ticks
}

/// Chart.js `isMajor` on a logarithmic tick: an exact power of ten.
pub(crate) fn chartjs_log_is_major(value: f64) -> bool {
    value / js_pow10(chartjs_log10_floor(value)) == 1.0
}

/// Chart.js `Ticks.formatters.logarithmic` shows a label only for significands 1, 2, 3, 5,
/// 10 and 15, and for the last fifth of the ticks.
fn chartjs_log_label_shown(ticks: &[ChartjsLogTick], index: usize) -> bool {
    let tick = ticks[index];
    let remain = if tick.significand != 0.0 {
        tick.significand
    } else {
        tick.value / js_pow10(chartjs_log10_floor(tick.value))
    };
    [1.0, 2.0, 3.0, 5.0, 10.0, 15.0].contains(&remain) || index as f64 > 0.8 * ticks.len() as f64
}

/// Chart.js `calculateDelta` over the generated ticks, which `Ticks.formatters.numeric`
/// turns into the label decimals.
pub(crate) fn chartjs_log_label_delta(ticks: &[f64]) -> f64 {
    match ticks {
        [_, second, third, _, ..] => third - second,
        [first, second, ..] => second - first,
        _ => 0.0,
    }
}

/// Log axis ticks the Chart.js way: `ticks` hold the generated ticks that show a label,
/// the returned minor ticks the ones whose label the logarithmic formatter blanks (they
/// keep their grid line and tick mark). `min` / `max` widen to the first and last tick
/// (`bounds: 'ticks'`), and `step` carries the size of the formatter's delta.
#[cfg(test)]
pub(crate) fn log_axis_ticks(
    domain_min: f64,
    domain_max: f64,
    user_min: Option<f64>,
    user_max: Option<f64>,
) -> (NiceTicks, Vec<f64>) {
    log_axis_ticks_oriented(domain_min, domain_max, user_min, user_max, false)
}

/// [`log_axis_ticks`] on an axis that may be reversed: Chart.js reverses the ticks in
/// `buildTicks`, before the formatter picks labels (the last fifth) and its delta.
pub(crate) fn log_axis_ticks_oriented(
    domain_min: f64,
    domain_max: f64,
    user_min: Option<f64>,
    user_max: Option<f64>,
    reverse: bool,
) -> (NiceTicks, Vec<f64>) {
    // Chart.js builds the ticks twice: layout calls `update()` again with the data limits
    // cached, so the second `generateTicks` walks the bounds the first pass widened to its
    // ticks (`bounds: 'ticks'`). Float error can put the first pass's first tick below the
    // data, and the second pass then starts from it (data 7..9 gives 7.0, 7.5, 8.0, 9.0).
    let first_pass = chartjs_log_ticks(domain_min, domain_max, user_min, user_max);
    let (mut domain_min, mut domain_max) = (domain_min, domain_max);
    let generated = if first_pass.len() < 2 {
        first_pass
    } else {
        domain_min = first_pass
            .iter()
            .fold(domain_min, |m, tick| m.min(tick.value));
        domain_max = first_pass
            .iter()
            .fold(domain_max, |m, tick| m.max(tick.value));
        let second_pass = chartjs_log_ticks(domain_min, domain_max, user_min, user_max);
        if second_pass.len() < 2 {
            first_pass
        } else {
            second_pass
        }
    };
    if generated.len() < 2 {
        let log = log_ticks_within(domain_min, domain_max);
        return (
            NiceTicks {
                min: log.min,
                max: log.max,
                step: 0.0,
                ticks: log.major,
                overflow: Default::default(),
            },
            log.minor,
        );
    }
    let mut generated = generated;
    if reverse {
        generated.reverse();
    }
    let values: Vec<f64> = generated.iter().map(|tick| tick.value).collect();
    let (mut labeled, mut blank) = (Vec::new(), Vec::new());
    for (index, tick) in generated.iter().enumerate() {
        if chartjs_log_label_shown(&generated, index) {
            labeled.push(tick.value);
        } else {
            blank.push(tick.value);
        }
    }
    if reverse {
        labeled.reverse();
        blank.reverse();
    }
    let first = values.iter().copied().fold(f64::INFINITY, f64::min);
    let last = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    (
        NiceTicks {
            min: domain_min.min(first),
            max: domain_max.max(last),
            step: chartjs_log_label_delta(&values).abs(),
            ticks: labeled,
            overflow: Default::default(),
        },
        blank,
    )
}

#[cfg(test)]
pub(crate) fn chartjs_log_auto_skip(
    ticks: &mut NiceTicks,
    minor: &mut Vec<f64>,
    length: f64,
    chart_length: f64,
    tick_size: f64,
    limit: Option<usize>,
    reverse: bool,
) {
    chartjs_log_auto_skip_with_majors(
        ticks,
        minor,
        length,
        chart_length,
        tick_size,
        limit,
        reverse,
        true,
    );
}

/// Chart.js `autoSkip` over a log axis split by [`log_axis_ticks`]: keeps the ticks
/// `chartjs_auto_skip` picks from the merged list (powers of ten are major), each staying
/// labeled or blank. `tick_size` is the label extent plus `autoSkipPadding` along the axis.
/// It runs even when every tick would fit (the log scale enables `ticks.major`), so a tail
/// past the last power of ten can lose ticks: 1..90 ends at 80.
#[allow(clippy::too_many_arguments)]
pub(crate) fn chartjs_log_auto_skip_with_majors(
    ticks: &mut NiceTicks,
    minor: &mut Vec<f64>,
    length: f64,
    chart_length: f64,
    tick_size: f64,
    limit: Option<usize>,
    reverse: bool,
    majors_enabled: bool,
) {
    let mut merged: Vec<(f64, bool)> = ticks
        .ticks
        .iter()
        .map(|&v| (v, true))
        .chain(minor.iter().map(|&v| (v, false)))
        .collect();
    merged.sort_by(|a, b| a.0.total_cmp(&b.0));
    if reverse {
        // A reversed scale reverses its ticks before `autoSkip`, which picks by index.
        merged.reverse();
    }
    if merged.is_empty() || !(tick_size > 0.0 && tick_size.is_finite()) {
        return;
    }
    let max_ticks = (length / tick_size + 1.0)
        .min(chart_length / tick_size)
        .floor();
    let max_ticks = limit.map_or(max_ticks, |limit| max_ticks.min(limit as f64));
    // No early return when every tick fits: Chart.js always runs the major segments, and
    // the last one stops one average major spacing past the last power of ten.
    // `ticks.major.enabled` (on by default on a logarithmic scale) makes autoSkip keep
    // the powers of ten first; disabled, every tick is spaced alike.
    let majors: Vec<bool> = merged
        .iter()
        .map(|(v, _)| majors_enabled && chartjs_log_is_major(*v))
        .collect();
    let kept = crate::layout::common::chartjs_auto_skip(merged.len(), Some(&majors), max_ticks);
    ticks.ticks = kept
        .iter()
        .filter(|&&i| merged[i].1)
        .map(|&i| merged[i].0)
        .collect();
    *minor = kept
        .iter()
        .filter(|&&i| !merged[i].1)
        .map(|&i| merged[i].0)
        .collect();
    if reverse {
        ticks.ticks.reverse();
        minor.reverse();
    }
}

/// d3-array's `tickSpec`: the first and last tick index and the increment of about `count`
/// 1 / 2 / 5 × 10^k ticks between `start` and `stop`. A negative increment is an inverse
/// step (`tick = index / -increment`), which keeps decimal steps exact.
fn d3_tick_spec(start: f64, stop: f64, count: f64) -> Option<(f64, f64, f64)> {
    let mut count = count;
    loop {
        let step = (stop - start) / count.max(0.0);
        if !step.is_finite() || step <= 0.0 {
            return None;
        }
        let power = step.log10().floor();
        let error = step / 10f64.powi(power as i32);
        let factor = if error >= 50f64.sqrt() {
            10.0
        } else if error >= 10f64.sqrt() {
            5.0
        } else if error >= 2f64.sqrt() {
            2.0
        } else {
            1.0
        };
        // JavaScript's `Math.round`: halves go up. Adding 0.5 instead would move integers
        // above 2^52.
        let round = |value: f64| {
            let floor = value.floor();
            if value - floor < 0.5 {
                floor
            } else {
                floor + 1.0
            }
        };
        let (first, last, increment) = if power < 0.0 {
            let inverse = 10f64.powi(-power as i32) / factor;
            let mut first = round(start * inverse);
            let mut last = round(stop * inverse);
            if first / inverse < start {
                first += 1.0;
            }
            if last / inverse > stop {
                last -= 1.0;
            }
            (first, last, -inverse)
        } else {
            let increment = 10f64.powi(power as i32) * factor;
            let mut first = round(start / increment);
            let mut last = round(stop / increment);
            if first * increment < start {
                first += 1.0;
            }
            if last * increment > stop {
                last -= 1.0;
            }
            (first, last, increment)
        };
        if ![first, last, increment].into_iter().all(f64::is_finite) || increment == 0.0 {
            return None;
        }
        if last < first && (0.5..2.0).contains(&count) {
            count *= 2.0;
            continue;
        }
        return Some((first, last, increment));
    }
}

/// The tick step Vega derives the precision of an axis's labels from. A binned axis asks
/// for up to one tick per 10 px.
pub(crate) fn vega_label_step(ticks: &NiceTicks, options: &AxisTickOptions) -> Option<f64> {
    let vega = options.vega?;
    let count = vega_axis_tick_count(ticks, options.step_size, vega, vega.binned);
    if count < 1.0 {
        return None;
    }
    let (_, _, increment) = d3_tick_spec(ticks.min, ticks.max, count)?;
    Some(if increment < 0.0 {
        1.0 / -increment
    } else {
        increment
    })
}

/// The ticks that d3-scale's `nice` rounds for by default.
const NICE_COUNT: f64 = 10.0;

/// d3-scale's linear `nice`: widen a domain to tick steps of about `count` ticks.
pub(crate) fn vega_nice_domain(min: f64, max: f64, count: f64) -> (f64, f64) {
    const MAX_ROUNDS: usize = 10;
    if !min.is_finite() || !max.is_finite() || min >= max {
        return (min, max);
    }
    let (mut start, mut stop) = (min, max);
    let mut previous = None;
    for _ in 0..MAX_ROUNDS {
        let Some((_, _, increment)) = d3_tick_spec(start, stop, count) else {
            break;
        };
        if previous == Some(increment) {
            // Rounding in the division can pull a bound just inside the data. Vega draws
            // such values anyway, but values outside the domain are dropped here.
            return (start.min(min), stop.max(max));
        }
        let (low, high) = if increment > 0.0 {
            (
                (start / increment).floor() * increment,
                (stop / increment).ceil() * increment,
            )
        } else {
            (
                (start * increment).ceil() / increment,
                (stop * increment).floor() / increment,
            )
        };
        if !low.is_finite() || !high.is_finite() {
            break;
        }
        // `+ 0.0` turns a negative zero from the inverse step into zero.
        (start, stop) = (low + 0.0, high + 0.0);
        previous = Some(increment);
    }
    // d3 leaves the domain alone when the step never settles.
    (min, max)
}

/// d3's `tickStep`: a 1 / 2 / 5 x 10^k step giving about `count` ticks over `span`.
fn d3_tick_step(span: f64, count: f64) -> f64 {
    let raw = span / count;
    if !(raw.is_finite() && raw > 0.0) {
        return 0.0;
    }
    let power = 10f64.powf(raw.log10().floor());
    let error = raw / power;
    let factor = if error >= 50f64.sqrt() {
        10.0
    } else if error >= 10f64.sqrt() {
        5.0
    } else if error >= 2f64.sqrt() {
        2.0
    } else {
        1.0
    };
    factor * power
}

/// Vega-Lite's default view side, for a chart whose plot area is not resolved yet.
const DEFAULT_VEGA_EXTENT: f64 = 300.0;

/// [`vega_padded_domain`] along the curve of a scale.
fn vega_padded_curve(
    (min, max): (f64, f64),
    curve: VegaScaleCurve,
    padding: f64,
    extent: Option<f64>,
) -> (f64, f64) {
    if curve == VegaScaleCurve::Linear || padding == 0.0 {
        return vega_padded_domain(min, max, padding, extent);
    }
    let curve = curve.facing(max);
    let (low, high) = vega_padded_domain(curve.lift(min), curve.lift(max), padding, extent);
    let (low, high) = (curve.ground(low), curve.ground(high));
    if low.is_finite() && high.is_finite() && low < high {
        (low, high)
    } else {
        (min, max)
    }
}

/// Widen a domain so that `padding` pixels stay free at both ends of a view side.
pub(crate) fn vega_padded_domain(
    min: f64,
    max: f64,
    padding: f64,
    extent: Option<f64>,
) -> (f64, f64) {
    let extent = extent.unwrap_or(DEFAULT_VEGA_EXTENT);
    // A view that is all padding has no scale to widen.
    if padding != 0.0 && extent > 2.0 * padding {
        let middle = min / 2.0 + max / 2.0;
        let widening = extent / (extent - 2.0 * padding);
        let wide = (
            middle + (min - middle) * widening,
            middle + (max - middle) * widening,
        );
        if wide.0.is_finite() && wide.1.is_finite() && wide.0 < wide.1 {
            return wide;
        }
    }
    (min, max)
}

/// The domain of a numeric Vega scale with its `padding` and `nice`, in this order.
fn vega_scale_domain(min: f64, max: f64, vega: crate::ir::VegaTicks) -> (f64, f64) {
    let (mut min, mut max) = if min < max {
        vega_padded_curve((min, max), vega.curve, vega.padding, vega.span())
    } else {
        (min, max)
    };
    if let VegaScaleCurve::Log { base, .. } = vega.curve {
        return if vega.nice {
            vega_nice_log_domain(min, max, base)
        } else {
            (min, max)
        };
    }
    if vega.nice {
        (min, max) = vega_nice_domain(min, max, vega.nice_count.unwrap_or(NICE_COUNT));
    }
    (min, max)
}

/// d3's `powp(base)` and `logp(base)`.
fn log_power(base: f64, exponent: f64) -> f64 {
    if base == 10.0 {
        js_pow10(exponent)
    } else {
        base.powf(exponent)
    }
}

fn log_of(base: f64, value: f64) -> f64 {
    if base == 10.0 {
        value.log10()
    } else if base == 2.0 {
        value.log2()
    } else {
        js_ln(value) / js_ln(base)
    }
}

/// V8's `Math.log` (fdlibm's `__ieee754_log`, Copyright (C) 1993 by Sun Microsystems, Inc.,
/// freely usable with this notice). The logarithms of the platforms differ in the last
/// digit, which decides whether d3 sees a whole power of a base.
fn js_ln(value: f64) -> f64 {
    const LN2_HI: f64 = 6.931_471_803_691_238e-1;
    const LN2_LO: f64 = 1.908_214_929_270_587_7e-10;
    const LG: [f64; 7] = [
        6.666_666_666_666_735e-1,
        3.999_999_999_940_942e-1,
        2.857_142_874_366_239e-1,
        2.222_219_843_214_978_4e-1,
        1.818_357_216_161_805e-1,
        1.531_383_769_920_937_3e-1,
        1.479_819_860_511_658_6e-1,
    ];
    if !(value > 0.0 && value.is_finite()) {
        return value.ln();
    }
    let (value, mut k) = if value < f64::MIN_POSITIVE {
        (value * 2f64.powi(54), -54)
    } else {
        (value, 0)
    };
    let bits = value.to_bits();
    k += (bits >> 52) as i32 - 1023;
    let high = (bits >> 32) as i32 & 0x000f_ffff;
    let carry = (high + 0x95f64) & 0x0010_0000;
    k += carry >> 20;
    let mantissa =
        f64::from_bits(((high | (carry ^ 0x3ff0_0000)) as u64) << 32 | (bits & 0xffff_ffff));
    let f = mantissa - 1.0;
    let dk = f64::from(k);
    if 0x000f_ffff & (2 + high) < 3 {
        if f == 0.0 {
            return dk * LN2_HI + dk * LN2_LO;
        }
        let r = f * f * (0.5 - 1.0 / 3.0 * f);
        return dk * LN2_HI - ((r - dk * LN2_LO) - f);
    }
    let s = f / (2.0 + f);
    let z = s * s;
    let w = z * z;
    let even = w * (LG[1] + w * (LG[3] + w * LG[5]));
    let odd = z * (LG[0] + w * (LG[2] + w * (LG[4] + w * LG[6])));
    let r = odd + even;
    if (high - 0x6147a) | (0x6b851 - high) > 0 {
        let half = 0.5 * f * f;
        dk * LN2_HI - ((half - (s * (half + r) + dk * LN2_LO)) - f)
    } else {
        dk * LN2_HI - ((s * (f - r) - dk * LN2_LO) - f)
    }
}

/// d3-scale's `nice` of a log scale: whole powers of its base.
fn vega_nice_log_domain(min: f64, max: f64, base: f64) -> (f64, f64) {
    let below = |value: f64| log_power(base, log_of(base, value).floor());
    let above = |value: f64| log_power(base, log_of(base, value).ceil());
    let (low, high) = if max < 0.0 {
        (-above(-min), -below(-max))
    } else {
        (below(min), above(max))
    };
    // Rounding in the logarithm can pull a bound just inside the data, see
    // `vega_nice_domain`.
    let (low, high) = (low.min(min), high.max(max));
    if low.is_finite() && high.is_finite() && (low > 0.0 || high < 0.0) {
        (low, high)
    } else {
        (min, max)
    }
}

/// d3-scale's `ticks` of a log scale, in ascending order.
fn d3_log_ticks(min: f64, max: f64, base: f64, count: f64) -> Vec<f64> {
    if max < 0.0 {
        let mut ticks = d3_log_ticks(-max, -min, base, count);
        ticks.iter_mut().for_each(|tick| *tick = -*tick);
        ticks.reverse();
        return ticks;
    }
    let (low, high) = (log_of(base, min), log_of(base, max));
    if base.fract() != 0.0 || high - low >= count || (high - low) * (base - 1.0) > MAX_LOG_TICKS {
        return d3_ticks(low, high, count.min(high - low))
            .into_iter()
            .map(|exponent| log_power(base, exponent))
            .collect();
    }
    let mut ticks = Vec::new();
    let mut exponent = low.floor();
    while exponent <= high.ceil() {
        let mut digit = 1.0;
        while digit < base {
            let tick = if exponent < 0.0 {
                digit / log_power(base, -exponent)
            } else {
                digit * log_power(base, exponent)
            };
            if tick > max {
                break;
            }
            if tick >= min {
                ticks.push(tick);
            }
            digit += 1.0;
        }
        exponent += 1.0;
    }
    if (ticks.len() as f64) * 2.0 < count {
        return d3_ticks(min, max, count);
    }
    ticks
}

/// d3-array's `ticks`.
fn d3_ticks(start: f64, stop: f64, count: f64) -> Vec<f64> {
    if count <= 0.0 {
        return Vec::new();
    }
    if start == stop {
        return vec![start];
    }
    let Some((first, last, increment)) = d3_tick_spec(start, stop, count) else {
        return Vec::new();
    };
    if last < first {
        return Vec::new();
    }
    let intervals = (last - first).min(MAX_TICK_INTERVALS as f64) as usize;
    (0..=intervals)
        .map(|index| {
            let index = first + index as f64;
            if increment < 0.0 {
                index / -increment
            } else {
                index * increment
            }
        })
        .collect()
}

/// Vega's default count of ticks on an axis without a `tickCount`.
const LOG_TICK_COUNT: f64 = 10.0;

/// Only the powers of the base get ticks where the numbers between them would need more.
/// Vega's default count stays below this up to a base of 100.
const MAX_LOG_TICKS: f64 = 2000.0;

/// The domain and ticks of a Vega log scale.
fn vega_log_ticks(min: f64, max: f64, vega: crate::ir::VegaTicks, base: f64) -> NiceTicks {
    let (min, max) = vega_scale_domain(min, max, vega);
    let mut result = NiceTicks {
        min,
        max,
        step: 0.0,
        ticks: Vec::new(),
        overflow: Overflow::Shown {
            base: match vega.base {
                // Which the scale clamps to the end next to it.
                _ if vega.from_zero => 0.0,
                crate::ir::VegaBase::Upper => max,
                _ => min,
            },
        },
    };
    if vega.count.is_none_or(|count| count > 0.0) {
        let count = vega_axis_tick_count(&result, None, vega, false);
        result.ticks = d3_log_ticks(min, max, base, count);
    }
    if min == max {
        // d3 puts a single value into the middle.
        let half = base.sqrt();
        (result.min, result.max) = if max < 0.0 {
            (min * half, max / half)
        } else {
            (min / half, max * half)
        };
        if let Overflow::Shown { base } = &mut result.overflow {
            *base = min;
        }
    }
    result
}

/// How Vega writes the ticks of a log axis: those far from a power of its base stay blank,
/// unless the axis lists its `values`.
pub(crate) fn vega_log_label(
    ticks: &NiceTicks,
    options: &AxisTickOptions,
    value: f64,
    listed: bool,
) -> Option<String> {
    let vega = options.vega?;
    let VegaScaleCurve::Log { base, .. } = vega.curve else {
        return None;
    };
    if !listed {
        let count = vega_axis_tick_count(ticks, None, vega, false);
        let most = (base * count / ticks.ticks.len() as f64).max(1.0);
        // Vega takes the logarithm of negative numbers too, and so leaves them all blank.
        if value <= 0.0 {
            return Some(String::new());
        }
        let mut digit = value / base.powf(log_of(base, value).round());
        if digit * base < base - 0.5 {
            digit *= base;
        }
        if digit > most {
            return Some(String::new());
        }
    }
    let format = options
        .format
        .as_ref()
        .and_then(|format| format.d3.as_ref());
    Some(match format {
        Some(format) => format.for_float().format(value),
        None => crate::d3format::NumberFormat::float_default().format(value),
    })
}

/// The scale domain and axis ticks of a continuous Vega-Lite position axis.
fn vega_ticks(
    data_min: f64,
    data_max: f64,
    options: &AxisTickOptions,
    vega: crate::ir::VegaTicks,
) -> NiceTicks {
    if let VegaScaleCurve::Log { base, .. } = vega.curve
        && data_min <= data_max
        && (data_min > 0.0 || data_max < 0.0)
    {
        return vega_log_ticks(data_min, data_max, vega, base);
    }
    let (min, max) = if data_max > data_min {
        (data_min, data_max)
    } else {
        expand_finite_degenerate_domain(data_min)
    };
    let (min, max) = vega_scale_domain(min, max, vega);
    use crate::ir::VegaBase;
    let base = match vega.base {
        _ if vega.from_zero => 0.0,
        VegaBase::Zero => 0.0,
        VegaBase::ZeroOrLower if (min..=max).contains(&0.0) => 0.0,
        VegaBase::ZeroOrLower | VegaBase::Lower => min,
        VegaBase::Upper => max,
    };
    let overflow = Overflow::Shown { base };
    let empty = NiceTicks {
        min,
        max,
        step: 0.0,
        ticks: Vec::new(),
        overflow,
    };
    let bins = options.step_size;
    let count = vega_axis_tick_count(&empty, bins, vega, false);
    if count <= 0.0 {
        return empty;
    }
    // Vega finds no bins in a domain that runs downwards.
    let runs_down = || {
        let scale = options.vega_scale.as_deref();
        scale.is_some_and(|scale| {
            let Some((mut from, mut to)) = scale.domain else {
                return false;
            };
            if scale.zero == Some(true) {
                (from, to) = (from.min(0.0), to.max(0.0));
            }
            scale.domain_min.unwrap_or(from) > scale.domain_max.unwrap_or(to)
        })
    };
    let bin_ticks = |step: f64| {
        let mut ticks = full_step_ticks(min, max, step)?;
        if let Some((first, last)) = vega.bins {
            if runs_down() {
                return Some(Vec::new());
            }
            let slack = step * 1e-9;
            ticks.retain(|tick| (first - slack..=last + slack).contains(tick));
        }
        Some(ticks)
    };
    // Binned axes tick on all bin boundaries. Only `tickMinStep` thins them out.
    if let Some(step) = bins.filter(|step| step.is_finite() && *step > 0.0)
        && let Some(ticks) = bin_ticks(step)
    {
        return NiceTicks {
            step,
            ticks: vega_thinned_ticks(ticks, count),
            ..empty
        };
    }
    if let Some(step) = vega.given_step
        && let Some(mut ticks) = ticks_from_start(min, max, step)
    {
        if runs_down() {
            ticks.clear();
        }
        return NiceTicks {
            step,
            ticks: vega_thinned_ticks(ticks, count),
            ..empty
        };
    }
    let Some((first, last, increment)) = d3_tick_spec(min, max, count) else {
        return NiceTicks {
            overflow,
            ..bounded_ticks(min, max, 1)
        };
    };
    let intervals = (last - first).clamp(0.0, MAX_TICK_INTERVALS as f64) as usize;
    let tick = |index: usize| {
        let index = first + index as f64;
        if increment < 0.0 {
            index / -increment
        } else {
            index * increment
        }
    };
    NiceTicks {
        min,
        max,
        step: if increment < 0.0 {
            1.0 / -increment
        } else {
            increment
        },
        ticks: if last < first {
            Vec::new()
        } else {
            (0..=intervals).map(tick).collect()
        },
        overflow,
    }
}

/// Vega-Lite asks for one axis tick per this many px of the view.
pub(crate) const VEGA_TICK_SPACING: f64 = 40.0;

/// The number of ticks a linear Vega axis asks for on the domain of `ticks` (`tickCount` of
/// vega-scale), with the step of its `bins`. A `dense` axis asks for up to one per 10 px.
pub(crate) fn vega_axis_tick_count(
    ticks: &NiceTicks,
    bins: Option<f64>,
    vega: crate::ir::VegaTicks,
    dense: bool,
) -> f64 {
    let bins = bins.filter(|step| *step > 0.0);
    let logarithmic = matches!(vega.curve, VegaScaleCurve::Log { .. });
    let default = || {
        if logarithmic {
            return LOG_TICK_COUNT;
        }
        let per_tick = if dense || bins.is_some() { 4.0 } else { 1.0 };
        vega_tick_count(vega.extent.unwrap_or(DEFAULT_VEGA_EXTENT) * per_tick)
    };
    let mut count = vega.count.unwrap_or_else(default);
    let span = (ticks.max - ticks.min).abs();
    if let Some(step) = bins {
        // All the bin boundaries.
        count = count.max((span / step).round() + 1.0);
    }
    if let Some(step) = vega.given_step {
        count = count.max((span / step + 0.5).floor() + 1.0);
    }
    if let Some(step) = vega.min_step.filter(|step| *step > 0.0) {
        let steps = span / step;
        count = count.min(if steps > 0.0 { steps.floor() } else { 1.0 } + 1.0);
        while bins.is_none()
            && vega.given_step.is_none()
            && !logarithmic
            && count > 1.0
            && span > 0.0
            && d3_tick_step(span, count) < step
        {
            count -= 1.0;
        }
    }
    // As many bins have one tick more.
    let is_given = usize::from(vega.given_step.is_some());
    count.min((MAX_TICK_INTERVALS + is_given) as f64)
}

/// `tickCount` of vega-scale for a time scale.
pub(crate) fn vega_time_tick_count(
    count: f64,
    (min, max): (i64, i64),
    vega: crate::ir::VegaTicks,
) -> f64 {
    let Some(step) = vega.min_step else {
        return count;
    };
    let steps = (max as f64 - min as f64).abs() / step;
    count.min(if steps > 0.0 { steps.floor() } else { 1.0 } + 1.0)
}

/// vega-scale's `validTicks`: leave out every other tick until there are at most `count`.
/// Both ends stay when fewer than three would.
pub(crate) fn vega_thinned_ticks<T: Clone>(mut ticks: Vec<T>, count: f64) -> Vec<T> {
    if count.is_nan() || count <= 0.0 || ticks.len() < 2 {
        return ticks;
    }
    let ends = [ticks[0].clone(), ticks[ticks.len() - 1].clone()];
    while ticks.len() as f64 > count && ticks.len() >= 3 {
        ticks = ticks.into_iter().step_by(2).collect();
    }
    if ticks.len() < 3 {
        ends.to_vec()
    } else {
        ticks
    }
}

/// Vega-Lite's default `axis.tickCount`: one tick per 40 px of the view.
pub(crate) fn vega_tick_count(extent: f64) -> f64 {
    // A resolved plot area can be off its view size by rounding noise.
    const NOISE: f64 = 1e-6;
    if extent.is_finite() {
        ((extent - NOISE) / VEGA_TICK_SPACING)
            .ceil()
            .clamp(1.0, MAX_TICK_INTERVALS as f64)
    } else {
        1.0
    }
}

fn nice_step(raw_step: f64) -> f64 {
    let magnitude = 10f64.powf(raw_step.log10().floor());
    let normalized = raw_step / magnitude;
    magnitude
        * if normalized <= 1.0 {
            1.0
        } else if normalized <= 2.0 {
            2.0
        } else if normalized <= 5.0 {
            5.0
        } else {
            10.0
        }
}

fn full_step_ticks(min: f64, max: f64, step: f64) -> Option<Vec<f64>> {
    if !min.is_finite() || !max.is_finite() || !step.is_finite() || step <= 0.0 {
        return None;
    }
    // A bound that is a multiple of the step up to rounding (0.1 with an inferred step of
    // 0.2 - 0.1 = 0.0999...) counts as one, and its tick sits exactly on the bound.
    const TOLERANCE: f64 = 1e-9;
    let first = (min / step - TOLERANCE).ceil();
    let intervals = (max / step + TOLERANCE).floor() - first;
    if !intervals.is_finite() || intervals < 0.0 || intervals > MAX_TICK_INTERVALS as f64 {
        return None;
    }
    Some(
        (0..=intervals as usize)
            .map(|index| ((first + index as f64) * step).clamp(min, max))
            .collect(),
    )
}

/// A tick at every `step` from `min` on, like the bins that Vega makes of a step: rounding
/// can put the last one outside of the domain. Beyond the limit only every second, third, ...
/// bin has one.
fn ticks_from_start(min: f64, max: f64, step: f64) -> Option<Vec<f64>> {
    let intervals = ((max - min) / step - 0.5).ceil();
    if !(step > 0.0 && intervals.is_finite() && intervals >= 0.0) {
        return None;
    }
    let every = (intervals / MAX_TICK_INTERVALS as f64).ceil().max(1.0);
    Some(
        (0..=(intervals / every).floor() as usize)
            .map(|index| min + index as f64 * every * step)
            .filter(|tick| *tick <= max)
            .collect(),
    )
}

/// nice 丸めが使えない場合のフォールバック: データ範囲を等分して目盛りを返す。
fn bounded_ticks(data_min: f64, data_max: f64, count: usize) -> NiceTicks {
    let min = if data_min.is_finite() { data_min } else { 0.0 };
    let max = if data_max.is_finite() {
        data_max
    } else {
        min + 1.0
    };
    let (min, max) = if max <= min {
        expand_finite_degenerate_domain(min)
    } else {
        (min, max)
    };

    let range = max - min;
    // range が inf になる場合（例: min=-f64::MAX, max=f64::MAX）は
    // range / count も inf になるため、分配してから減算する形で step を計算する。
    let step = if range.is_finite() && range > 0.0 {
        let divided = range / count as f64;
        if divided > 0.0 { divided } else { range }
    } else {
        // count == 1 では max - min と同じでなおオーバーフローし得るので、有限値に飽和する。
        let split = max / count as f64 - min / count as f64;
        if split.is_finite() { split } else { f64::MAX }
    };
    // 同じ理由で tick 生成も lerp を使う: min + range*t は中間でオーバーフローするが
    // min*(1-t) + max*t は各係数が 1 以下なので有限を保てる。
    let mut ticks: Vec<f64> = (0..=count)
        .map(|i| {
            if i == count {
                max
            } else if range.is_finite() {
                min + range * (i as f64 / count as f64)
            } else {
                let t = i as f64 / count as f64;
                min * (1.0 - t) + max * t
            }
        })
        .collect();
    ticks.dedup_by(|left, right| *left == *right);
    let step = if ticks.len() < count + 1 && ticks.len() == 2 {
        ticks[1] - ticks[0]
    } else {
        step
    };

    NiceTicks {
        min,
        max,
        step,
        ticks,
        overflow: Default::default(),
    }
}

/// 値とピクセルの写像。線形は `LinearScale` に委譲し、対数は `log10` 空間で写す。
/// 呼び出し側は `map` / `unmap` を通じて線形・対数の分岐を意識しない。
#[derive(Debug, Clone)]
pub enum ValueScale {
    Linear(LinearScale),
    Temporal(TemporalScale),
    Log {
        /// ログ空間(log10(d0)..log10(d1))を写す内部スケール。
        inner: LinearScale,
        /// この値以下は floor にクランプしてから log10 する(0 や丸め誤差での
        /// 負値が -inf/NaN を作らないための総関数化)。呼び出し側で「floor 未満は
        /// 描画しない」判断が必要な場合(負値スキップ)は、ここに来る前に
        /// 呼び出し側がフィルタ済みである前提(`layout/common.rs::compute()` が
        /// 対数y軸で構築する — floor は `log_ticks_within` が返す tight ドメイン下端
        /// `ticks.min` = `domain_min`)。
        floor: f64,
    },
}

impl ValueScale {
    pub fn map(&self, v: f64) -> f64 {
        match self {
            ValueScale::Linear(s) => s.map(v),
            ValueScale::Temporal(scale) => scale.map_value(v),
            ValueScale::Log { inner, floor } => inner.map(v.max(*floor).log10()),
        }
    }

    /// Like [`Self::map`], but a positive log value below the floor keeps its own position
    /// instead of sitting on the floor (Chart.js clipped datasets draw past the axis).
    pub(crate) fn map_unfloored(&self, v: f64) -> f64 {
        match self {
            ValueScale::Log { inner, .. } if v > 0.0 => inner.map(v.log10()),
            _ => self.map(v),
        }
    }

    /// The scale with both ends of its range moved by `place`.
    pub(crate) fn with_moved_range(mut self, place: impl Fn(f64) -> f64) -> Self {
        match &mut self {
            ValueScale::Linear(scale) | ValueScale::Log { inner: scale, .. } => {
                (scale.p0, scale.p1) = (place(scale.p0), place(scale.p1));
            }
            ValueScale::Temporal(scale) => scale.move_range(place),
        }
        self
    }

    pub(crate) fn unmap(&self, p: f64) -> f64 {
        match self {
            ValueScale::Linear(scale) => scale.unmap(p),
            ValueScale::Temporal(scale) => scale.unmap_pixel(p),
            ValueScale::Log { inner, floor } => 10.0_f64.powf(inner.unmap(p)).max(*floor),
        }
    }
}

/// d3's `ticks(min, max, count)` with the labels of its default tick format.
pub(crate) struct D3Ticks {
    pub(crate) values: Vec<f64>,
    format: Option<crate::d3format::NumberFormat>,
    /// The distance of the ticks and the largest magnitude of the domain.
    span: Option<(f64, f64)>,
}

impl D3Ticks {
    pub(crate) fn new(min: f64, max: f64, count: f64) -> Self {
        let single = |value| Self {
            values: vec![value],
            format: None,
            span: None,
        };
        let raw_step = max / count - min / count;
        if raw_step.is_nan() || raw_step <= 0.0 {
            return single(min);
        }
        let power = raw_step.log10().floor();
        let error = raw_step / 10f64.powf(power);
        let factor = if error >= 50f64.sqrt() {
            10.0
        } else if error >= 10f64.sqrt() {
            5.0
        } else if error >= 2f64.sqrt() {
            2.0
        } else {
            1.0
        };
        // Below one, d3 divides by the inverse step to keep the ticks exact.
        let inverse = power < 0.0;
        let unit = if inverse {
            10f64.powf(-power) / factor
        } else {
            10f64.powf(power) * factor
        };
        if !unit.is_finite() || unit <= 0.0 {
            return single(max);
        }
        let index = |value: f64| if inverse { value * unit } else { value / unit };
        let value = |index: f64| if inverse { index / unit } else { index * unit };
        let mut first = index(min).round();
        let mut last = index(max).round();
        if value(first) < min {
            first += 1.0;
        }
        if value(last) > max {
            last -= 1.0;
        }
        if last < first && (0.5..2.0).contains(&count) {
            // d3 tries again rather than show nothing.
            return Self::new(min, max, count * 2.0);
        }
        let step = if inverse { 1.0 / unit } else { unit };
        let digits = (-step.log10().floor()).clamp(0.0, 20.0) as u32;
        let values = if last < first {
            Vec::new()
        } else {
            let count = (last - first).min(2.0 * count) as usize;
            (0..=count)
                // `+ 0.0` turns -0 into 0.
                .map(|offset| value(first + offset as f64) + 0.0)
                .collect()
        };
        Self {
            values,
            format: crate::d3format::NumberFormat::parse(&format!(",.{digits}f")).ok(),
            span: Some((step, min.abs().max(max.abs()))),
        }
    }

    /// Write the labels in this format, as precise as the ticks need if it does not say so.
    pub(crate) fn with_format(self, format: Option<&crate::d3format::NumberFormat>) -> Self {
        let Some(format) = format else {
            return self;
        };
        let format = match self.span {
            Some((step, max)) => format.for_span(step, max),
            None => format.clone(),
        };
        Self {
            format: Some(format),
            ..self
        }
    }

    pub(crate) fn label(&self, value: f64) -> String {
        self.format.as_ref().map_or_else(
            || crate::d3format::js_to_string(value),
            |format| format.format(value),
        )
    }

    pub(crate) fn labeled(&self) -> Vec<(f64, String)> {
        self.values
            .iter()
            .map(|value| (*value, self.label(*value)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_ticks_preserve_step_size_without_explicit_bounds() {
        let options = AxisTickOptions {
            step_size: Some(2.0),
            ..AxisTickOptions::default()
        };

        let ticks = configured_ticks(1.0, 9.0, &options, None, None);

        assert_eq!(ticks.step, 2.0);
        assert_eq!(ticks.ticks, vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0]);
    }

    #[test]
    fn bounded_ticks_round_out_to_the_widened_spacing() {
        // Chart.js `generateTicks` over min 0.5, max 2.5: 0.2 apart needs 11 spaces, so the
        // spacing grows to 0.5 and the ticks start at floor(0.5 / 0.5) * 0.5, not at 0.4.
        let options = AxisTickOptions::default();
        for (min, max) in [(Some(0.5), Some(2.5)), (Some(0.5), None), (None, Some(2.5))] {
            let ticks = configured_ticks(0.5, 2.5, &options, min, max);
            assert_eq!(ticks.step, 0.5, "{min:?} {max:?}");
            assert_eq!(
                ticks.ticks,
                vec![0.5, 1.0, 1.5, 2.0, 2.5],
                "{min:?} {max:?}"
            );
        }
    }

    #[test]
    fn configured_ticks_returns_base_for_count_outside_the_auto_domain() {
        let options = AxisTickOptions {
            count: Some(3),
            ..AxisTickOptions::default()
        };
        let base = nice_ticks(0.0, 1.0, 10);

        assert_eq!(
            configured_ticks(0.0, 1.0, &options, Some(100.0), None),
            base
        );
    }

    #[test]
    fn configured_ticks_falls_back_when_requested_step_overflows() {
        let options = AxisTickOptions {
            step_size: Some(f64::from_bits(1)),
            ..AxisTickOptions::default()
        };
        let base = nice_ticks(0.0, 1e300, MAX_TICK_INTERVALS);

        assert_eq!(
            configured_ticks(0.0, 1e300, &options, None, None).step,
            base.step
        );
    }

    #[test]
    fn configured_ticks_handles_precision_overflow() {
        let options = AxisTickOptions {
            precision: Some(100),
            ..AxisTickOptions::default()
        };

        let ticks = configured_ticks(0.0, 1e300, &options, None, None);

        assert!(ticks.step.is_finite() && ticks.step > 0.0);
    }

    #[test]
    fn configured_ticks_returns_base_for_degenerate_step_domain() {
        let options = AxisTickOptions {
            step_size: Some(1.0),
            ..AxisTickOptions::default()
        };

        assert_eq!(
            configured_ticks(0.0, 0.0, &options, None, None),
            nice_ticks(0.0, 0.0, MAX_TICK_INTERVALS)
        );
    }

    #[test]
    fn configured_ticks_returns_base_for_overflowing_span() {
        let min = -f64::MAX;
        let max = f64::MAX;
        let options = AxisTickOptions::default();

        assert_eq!(
            configured_ticks(min, max, &options, None, None),
            nice_ticks(min, max, 10)
        );
    }

    #[test]
    fn configured_ticks_adjusts_spacing_to_explicit_tick_limit() {
        let options = AxisTickOptions {
            step_size: Some(3.0),
            max_ticks_limit: Some(3),
            ..AxisTickOptions::default()
        };

        let ticks = configured_ticks(-1.0, 9.0, &options, None, None);

        assert_eq!(ticks.ticks.len(), 3);
        assert_eq!(ticks.step, 15.0);
        assert_eq!(ticks.step % 3.0, 0.0);
    }

    #[test]
    fn configured_ticks_uses_nice_spacing_when_default_limit_is_exceeded() {
        let options = AxisTickOptions::default();

        let ticks = configured_ticks(0.5, 10.4, &options, None, None);

        assert_eq!(ticks.step, 2.0);
        assert!(ticks.ticks.len() <= 11);
    }

    #[test]
    fn configured_ticks_adjustment_rejects_infinite_step() {
        let min = -1e300;
        let max = 1e300;
        let options = AxisTickOptions {
            step_size: Some(f64::from_bits(1)),
            max_ticks_limit: Some(2),
            ..AxisTickOptions::default()
        };
        let base = nice_ticks(min, max, 1);

        assert_eq!(configured_ticks(min, max, &options, None, None), base);
    }

    #[test]
    fn configured_ticks_stops_at_non_divisible_maximum() {
        let options = AxisTickOptions {
            step_size: Some(0.1),
            ..AxisTickOptions::default()
        };

        let ticks = configured_ticks(0.0, 0.3, &options, None, None);

        assert!(ticks.ticks.iter().all(|tick| *tick <= ticks.max));
    }

    #[test]
    fn configured_ticks_from_step_falls_back_above_safety_limit() {
        let base = nice_ticks(0.0, 1.0, 10);

        assert_eq!(
            configured_ticks_from_step(
                0.0,
                (MAX_TICK_INTERVALS + 1) as f64,
                1.0,
                false,
                base.clone()
            ),
            base
        );
    }

    #[test]
    fn value_scale_map_and_unmap_round_trip_linear_and_log_values() {
        let linear = ValueScale::Linear(LinearScale::new(-100.0, 100.0, 400.0, 40.0));
        for value in [-100.0, -40.0, 0.0, 1.0, 100.0] {
            assert!((linear.unmap(linear.map(value)) - value).abs() < 1e-9);
        }

        let logarithmic = ValueScale::Log {
            inner: LinearScale::new(0.0, 2.0, 400.0, 40.0),
            floor: 1.0,
        };
        for value in [1.0, 10.0, 100.0] {
            assert!((logarithmic.unmap(logarithmic.map(value)) - value).abs() < 1e-9);
        }
    }

    fn assert_extreme_singleton_domain(ticks: &NiceTicks, value: f64) {
        assert!(ticks.min.is_finite(), "{ticks:?}");
        assert!(ticks.max.is_finite(), "{ticks:?}");
        assert!(ticks.min < ticks.max, "{ticks:?}");
        assert!(ticks.step.is_finite() && ticks.step > 0.0, "{ticks:?}");
        assert!(
            ticks
                .ticks
                .windows(2)
                .all(|pair| pair[0].is_finite() && pair[0] < pair[1]),
            "{ticks:?}"
        );
        assert!(ticks.ticks.last().is_some_and(|tick| tick.is_finite()));
        assert_eq!(ticks.step, ticks.ticks[1] - ticks.ticks[0]);
        if value.is_sign_positive() {
            assert_eq!(ticks.max, value);
        } else {
            assert_eq!(ticks.min, value);
        }

        let scale = LinearScale::new(ticks.min, ticks.max, 0.0, 1.0);
        assert_eq!(scale.map(ticks.min), 0.0);
        assert_eq!(scale.map(ticks.max), 1.0);
    }

    #[test]
    fn nice_ticks_expands_extreme_singletons_inward() {
        for value in [f64::MAX, -f64::MAX] {
            assert_extreme_singleton_domain(&nice_ticks(value, value, 5), value);
        }
    }

    #[test]
    fn bounded_ticks_step_stays_finite_for_single_interval_full_range() {
        let ticks = bounded_ticks(-f64::MAX, f64::MAX, 1);
        assert!(ticks.step.is_finite(), "step={}", ticks.step);
        assert!(ticks.ticks.iter().all(|t| t.is_finite()));
    }

    #[test]
    fn bounded_ticks_expands_extreme_singletons_inward() {
        for value in [f64::MAX, -f64::MAX] {
            assert_extreme_singleton_domain(&bounded_ticks(value, value, 5), value);
        }
    }

    fn vega_options(nice: bool, extent: f64) -> AxisTickOptions {
        AxisTickOptions {
            vega: Some(crate::ir::VegaTicks {
                nice,
                extent: Some(extent),
                ..Default::default()
            }),
            ..AxisTickOptions::default()
        }
    }

    /// Expected values are what d3-scale's `nice()` and `ticks(ceil(extent / 40))` return.
    #[test]
    fn vega_ticks_follow_d3_nice_and_tick_count() {
        for (min, max, extent, domain, expected) in [
            // The domain is rounded for ten ticks, the axis asks for fewer.
            (
                0.0,
                22.0,
                200.0,
                (0.0, 22.0),
                vec![0.0, 5.0, 10.0, 15.0, 20.0],
            ),
            (
                0.0,
                61.0,
                320.0,
                (0.0, 65.0),
                vec![0.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0],
            ),
            (
                -1.0,
                28.0,
                200.0,
                (-2.0, 28.0),
                vec![0.0, 5.0, 10.0, 15.0, 20.0, 25.0],
            ),
            (
                0.0,
                0.6,
                200.0,
                (0.0, 0.6),
                vec![0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6],
            ),
        ] {
            let ticks = configured_ticks(min, max, &vega_options(true, extent), None, None);
            assert_eq!((ticks.min, ticks.max), domain, "domain of {min}..{max}");
            assert_eq!(ticks.ticks, expected, "ticks of {min}..{max}");
        }
    }

    #[test]
    fn vega_nice_domain_contains_the_data_despite_rounding() {
        // d3-scale returns 0.3..0.35, one unit in the last place below the maximum.
        let (min, max) = (0.30000000000000004, 0.35000000000000003);
        assert_eq!(vega_nice_domain(min, max, NICE_COUNT), (0.3, max));
        let ticks = configured_ticks(min, max, &vega_options(true, 200.0), None, None);
        assert_eq!(ticks.ticks, vec![0.3, 0.31, 0.32, 0.33, 0.34, 0.35]);
    }

    #[test]
    fn vega_ticks_keep_a_fixed_domain() {
        let fixed = configured_ticks(
            3.0,
            97.0,
            &vega_options(false, 200.0),
            Some(3.0),
            Some(97.0),
        );
        assert_eq!((fixed.min, fixed.max), (3.0, 97.0));
        assert_eq!(fixed.ticks, vec![20.0, 40.0, 60.0, 80.0]);
        let not_nice = configured_ticks(3.0, 97.0, &vega_options(false, 200.0), None, None);
        assert_eq!(not_nice, fixed);
        // An explicit `nice` widens an explicit domain too.
        let nice = configured_ticks(3.0, 97.0, &vega_options(true, 200.0), Some(3.0), Some(97.0));
        assert_eq!((nice.min, nice.max), (0.0, 100.0));
    }

    #[test]
    fn vega_ticks_keep_large_integer_bounds() {
        let min = 4_503_599_627_370_497.0;
        let ticks = configured_ticks(min, min + 8.0, &vega_options(false, 320.0), None, None);
        assert_eq!(
            ticks.ticks,
            (0..=8).map(|i| min + f64::from(i)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn vega_ticks_step_on_bins() {
        let options = AxisTickOptions {
            step_size: Some(5.0),
            ..vega_options(false, 100.0)
        };
        let ticks = configured_ticks(5.0, 20.0, &options, Some(5.0), Some(20.0));
        assert_eq!(ticks.ticks, vec![5.0, 10.0, 15.0, 20.0]);
        // A shorter view keeps them all: Vega counts at least as many ticks as bins, and
        // leaves it to the labels to skip some.
        let options = AxisTickOptions {
            step_size: Some(5.0),
            ..vega_options(false, 20.0)
        };
        let ticks = configured_ticks(5.0, 20.0, &options, Some(5.0), Some(20.0));
        assert_eq!(ticks.ticks, vec![5.0, 10.0, 15.0, 20.0]);
    }

    #[test]
    fn vega_tick_count_ignores_layout_rounding_noise() {
        assert_eq!(vega_tick_count(200.0), 5.0);
        assert_eq!(vega_tick_count(200.0 + 1e-10), 5.0);
        assert_eq!(vega_tick_count(201.0), 6.0);
        assert_eq!(vega_tick_count(0.0), 1.0);
        assert_eq!(vega_tick_count(f64::NAN), 1.0);
    }

    #[test]
    fn vega_ticks_stay_finite_and_ordered_for_extreme_domains() {
        for (min, max) in [
            (f64::MAX, f64::MAX),
            (-f64::MAX, -f64::MAX),
            (-f64::MAX, f64::MAX),
            (0.0, f64::MAX),
            (0.0, f64::from_bits(1)),
            (0.0, f64::MIN_POSITIVE),
            (1.0, 1.0 + f64::EPSILON),
            (f64::NAN, 1.0),
            (f64::NEG_INFINITY, f64::INFINITY),
        ] {
            for nice in [true, false] {
                let ticks = configured_ticks(min, max, &vega_options(nice, 320.0), None, None);
                assert!(
                    ticks.min.is_finite() && ticks.max.is_finite() && ticks.min < ticks.max,
                    "{min}..{max}: {ticks:?}"
                );
                assert!(ticks.ticks.len() <= MAX_TICK_INTERVALS + 1);
                assert!(ticks.ticks.iter().all(|tick| tick.is_finite()));
                assert!(ticks.ticks.windows(2).all(|pair| pair[0] <= pair[1]));
            }
        }
    }

    #[test]
    fn vega_step_selection_and_empty_tick_ranges_are_bounded() {
        assert_eq!(nice_step(1.0), 1.0);
        assert_eq!(nice_step(2.0), 2.0);
        assert_eq!(nice_step(5.0), 5.0);
        assert_eq!(nice_step(6.0), 10.0);
        assert_eq!(full_step_ticks(0.1, 0.3, 0.1).unwrap(), vec![0.1, 0.2, 0.3]);
        // The step inferred from decimal bins is not exactly 0.1.
        assert_eq!(full_step_ticks(0.1, 0.3, 0.3 - 0.2).unwrap().len(), 3);
        assert_eq!(full_step_ticks(0.5, 3.5, 1.0).unwrap(), vec![1.0, 2.0, 3.0]);
        assert!(full_step_ticks(f64::NAN, 1.0, 1.0).is_none());
        assert!(full_step_ticks(1.0, 0.0, 1.0).is_none());
        assert!(full_step_ticks(f64::MAX, f64::MAX, f64::EPSILON).is_none());
        assert!(full_step_ticks(0.0, 1_001.0, 1.0).is_none());
    }

    #[test]
    fn nice_ticks_round_numbers() {
        let t = nice_ticks(0.0, 200.0, 5);
        assert_eq!(t.ticks, vec![0.0, 50.0, 100.0, 150.0, 200.0]);
        assert_eq!(t.min, 0.0);
        assert_eq!(t.max, 200.0);
        assert_eq!(t.step, 50.0);
    }

    #[test]
    fn nice_ticks_non_round_range() {
        let t = nice_ticks(0.0, 173.0, 5);
        assert_eq!(t.step, 50.0);
        assert_eq!(t.min, 0.0);
        assert_eq!(t.max, 200.0);
        assert_eq!(t.ticks, vec![0.0, 50.0, 100.0, 150.0, 200.0]);
    }

    #[test]
    fn nice_ticks_handles_negative_min() {
        let t = nice_ticks(-30.0, 70.0, 5);
        assert_eq!(t.step, 20.0);
        assert_eq!(t.min, -40.0);
        assert_eq!(t.max, 80.0);
        assert_eq!(t.ticks, vec![-40.0, -20.0, 0.0, 20.0, 40.0, 60.0, 80.0]);
    }

    #[test]
    fn nice_ticks_flat_range_does_not_panic() {
        let t = nice_ticks(5.0, 5.0, 5);
        assert!(t.step > 0.0);
        assert!(!t.ticks.is_empty());
        assert_eq!((t.min, t.max), (5.0, 6.0));
    }

    #[test]
    fn nice_ticks_reversed_nonfinite_domain_uses_finite_default() {
        let ticks = nice_ticks(f64::INFINITY, 1.0, 5);
        assert_eq!((ticks.min, ticks.max), (0.0, 1.0));
        assert_eq!(
            ticks.ticks,
            vec![0.0, 0.2, 0.4, 0.6000000000000001, 0.8, 1.0]
        );
    }

    #[test]
    fn nice_ticks_extreme_finite_range_is_bounded() {
        let t = nice_ticks(0.0, f64::MAX, 5);
        assert_eq!(t.min, 0.0);
        assert_eq!(t.max, f64::MAX);
        assert!(t.step.is_finite());
        assert_eq!(t.ticks.len(), 6);
        assert!(t.ticks.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn nice_ticks_caps_requested_tick_count() {
        let t = nice_ticks(0.0, 10.0, usize::MAX);
        assert!(t.ticks.len() <= 1_001);
    }

    #[test]
    fn nice_ticks_near_f64_max_span_has_finite_domain() {
        // nice 丸めが境界を拡張して span = inf になるケース。
        // nice_min=-8e307, nice_max=1e308 → 差が f64::MAX を超えて inf になる。
        // bounded_ticks に nice 境界を渡すと LinearScale が壊れるため、
        // data 境界にフォールバックして min/max が有限の span に収まること。
        let t = nice_ticks(-8e307, 9e307, 10);
        assert!(t.min.is_finite());
        assert!(t.max.is_finite());
        let span = t.max - t.min;
        assert!(span.is_finite(), "span={span}");
        assert!(t.step.is_finite());
        assert!(t.ticks.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn nice_ticks_full_f64_range_is_bounded() {
        // min=-f64::MAX, max=f64::MAX: range がオーバーフローして inf になる場合でも
        // 全 tick が有限値で等分されること。
        let t = nice_ticks(-f64::MAX, f64::MAX, 5);
        assert_eq!(t.min, -f64::MAX);
        assert_eq!(t.max, f64::MAX);
        assert!(t.step.is_finite());
        assert_eq!(t.ticks.len(), 6);
        assert!(t.ticks.iter().all(|v| v.is_finite()));
        // 中間 tick が全て -f64::MAX ではなく単調増加していること。
        assert!(t.ticks.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn linear_scale_maps_endpoints_and_midpoint() {
        let s = LinearScale::new(0.0, 200.0, 0.0, 400.0);
        assert!((s.map(0.0) - 0.0).abs() < 1e-9);
        assert!((s.map(100.0) - 200.0).abs() < 1e-9);
        assert!((s.map(200.0) - 400.0).abs() < 1e-9);
    }

    #[test]
    fn linear_scale_inverted_pixel_range() {
        let s = LinearScale::new(0.0, 100.0, 300.0, 0.0);
        assert!((s.map(0.0) - 300.0).abs() < 1e-9);
        assert!((s.map(100.0) - 0.0).abs() < 1e-9);
        assert!((s.map(50.0) - 150.0).abs() < 1e-9);
    }

    #[test]
    fn linear_scale_maps_overflowing_domain_to_normal_pixel_range() {
        let s = LinearScale::new(-1e308, 1e308, 0.0, 400.0);

        for (value, expected) in [(-1e308, 0.0), (0.0, 200.0), (1e308, 400.0)] {
            let mapped = s.map(value);
            assert!(mapped.is_finite(), "{value} mapped to {mapped}");
            assert!((mapped - expected).abs() < 1e-9, "{value}: {mapped}");
        }
    }

    #[test]
    fn linear_scale_maps_overflowing_domain_to_inverted_pixel_range() {
        let s = LinearScale::new(-1e308, 1e308, 300.0, 0.0);

        for (value, expected) in [(-1e308, 300.0), (0.0, 150.0), (1e308, 0.0)] {
            let mapped = s.map(value);
            assert!(mapped.is_finite(), "{value} mapped to {mapped}");
            assert!((mapped - expected).abs() < 1e-9, "{value}: {mapped}");
        }
    }

    #[test]
    fn linear_scale_maps_overflowing_domain_and_pixel_range() {
        for (p0, p1) in [(-1e308, 1e308), (1e308, -1e308)] {
            let s = LinearScale::new(-f64::MAX, f64::MAX, p0, p1);

            for (value, expected) in [(-f64::MAX, p0), (0.0, 0.0), (f64::MAX, p1)] {
                let mapped = s.map(value);
                assert!(mapped.is_finite(), "{value} mapped to {mapped}");
                assert_eq!(mapped, expected, "{value}: {mapped}");
            }
        }
    }

    #[test]
    fn linear_scale_zero_domain_does_not_panic() {
        let s = LinearScale::new(5.0, 5.0, 0.0, 400.0);
        assert!(s.map(5.0).is_finite());
    }

    // chart.js v4（maxTicksLimit=11、10インターバル）の実出力に対するピンテスト。
    // 期待値は tools/chartjs_ticks.mjs の実行結果で確定。
    // 再生成: cd tools && node chartjs_ticks.mjs > chartjs_ticks_output.json

    #[test]
    fn chartjs_compat_0_to_100() {
        // chart.js: [0,100] → step=10, min=0, max=100, 11本
        let t = nice_ticks(0.0, 100.0, 10);
        assert_eq!(t.step, 10.0);
        assert_eq!(t.min, 0.0);
        assert_eq!(t.max, 100.0);
        assert_eq!(t.ticks.len(), 11);
        assert_eq!(t.ticks[0], 0.0);
        assert_eq!(t.ticks[10], 100.0);
    }

    #[test]
    fn chartjs_compat_0_to_173() {
        // chart.js: [0,173] → step=20, min=0, max=180, 10本
        let t = nice_ticks(0.0, 173.0, 10);
        assert_eq!(t.step, 20.0);
        assert_eq!(t.min, 0.0);
        assert_eq!(t.max, 180.0);
        assert_eq!(t.ticks.len(), 10);
    }

    #[test]
    fn chartjs_compat_neg30_to_70() {
        // chart.js: [-30,70] → step=10, min=-30, max=70, 11本
        let t = nice_ticks(-30.0, 70.0, 10);
        assert_eq!(t.step, 10.0);
        assert_eq!(t.min, -30.0);
        assert_eq!(t.max, 70.0);
        assert_eq!(t.ticks.len(), 11);
    }

    #[test]
    fn chartjs_compat_0_to_1() {
        // chart.js: [0,1] → step=0.1, min=0, max=1, 11本
        // step は浮動小数点誤差を許容して比較する
        let t = nice_ticks(0.0, 1.0, 10);
        assert!((t.step - 0.1).abs() < 1e-9, "step={}", t.step);
        assert_eq!(t.min, 0.0);
        assert_eq!(t.max, 1.0);
        assert_eq!(t.ticks.len(), 11);
    }

    #[test]
    fn chartjs_compat_100_to_10000() {
        // chart.js: [100,10000] → step=1000, min=0, max=10000, 11本
        // nice_min = floor(100/1000)*1000 = 0 (データ範囲外に拡張)
        let t = nice_ticks(100.0, 10000.0, 10);
        assert_eq!(t.step, 1000.0);
        assert_eq!(t.min, 0.0);
        assert_eq!(t.max, 10000.0);
        assert_eq!(t.ticks.len(), 11);
    }

    #[test]
    fn log_ticks_single_decade() {
        let t = log_ticks(3.0, 7.0);
        assert_eq!(t.min, 1.0);
        assert_eq!(t.max, 10.0);
        assert_eq!(t.major, vec![1.0, 10.0]);
        assert_eq!(t.minor, vec![2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0]);
    }

    #[test]
    fn log_ticks_multi_decade() {
        let t = log_ticks(30.0, 4000.0);
        assert_eq!(t.min, 10.0);
        assert_eq!(t.max, 10000.0);
        assert_eq!(t.major, vec![10.0, 100.0, 1000.0, 10000.0]);
        assert!(t.minor.contains(&20.0));
        assert!(t.minor.contains(&9000.0));
    }

    #[test]
    fn log_ticks_handles_subnormal_scale_domain_without_panicking() {
        let t = log_ticks(f64::MIN_POSITIVE, f64::MIN_POSITIVE * 10.0);
        assert!(t.min.is_finite() && t.min > 0.0);
        assert!(t.max.is_finite() && t.max > t.min);
    }

    #[test]
    fn log_ticks_non_positive_min_still_brackets_domain() {
        // data_min<=0 や NaN は呼び出し側契約違反だが、Task 4 でマスクされた負値が
        // ここまで来る現実的な経路がある。data_min を f64::MIN_POSITIVE に
        // フォールバックさせても、実データの上端(data_max)は必ず覆われること。
        for data_min in [0.0, -5.0, f64::NAN] {
            let t = log_ticks(data_min, 100.0);
            assert!(t.min.is_finite() && t.min > 0.0, "{data_min}: {t:?}");
            assert!(t.max.is_finite() && t.max >= 100.0, "{data_min}: {t:?}");
            assert!(t.major.iter().all(|v| v.is_finite()), "{data_min}: {t:?}");
        }
    }

    #[test]
    fn log_ticks_extreme_domain_stays_finite() {
        // data_max が f64 の指数上限付近にあると、ちょうど覆う decade 境界
        // (10^309)が inf になってしまう。この場合は正確なブラケットより
        // 有限性を優先し、min/max/major/minor が全て有限であること。
        let t = log_ticks(1.5e308, 1.7e308);
        assert!(t.min.is_finite() && t.min > 0.0, "{t:?}");
        assert!(t.max.is_finite() && t.max > t.min, "{t:?}");
        assert!(t.major.iter().all(|v| v.is_finite()), "{t:?}");
        assert!(t.minor.iter().all(|v| v.is_finite()), "{t:?}");
    }

    #[test]
    fn log_ticks_tick_count_never_exceeds_max_tick_intervals_across_decade_spans() {
        // フル展開(9*decades+1)は decades=111 でちょうど MAX_TICK_INTERVALS(1000)
        // に達し、それ以上は minor 省略により major のみ(高々617本)へ落ちる。
        // つまり本数は decades に対して単調ではなく「111で山、その後は減少」の
        // 形になるが、どの decades でも MAX_TICK_INTERVALS は超えない。
        for decades in [1, 5, 20, 50, 100, 111, 112, 200, 308] {
            let data_max = 10f64.powi(decades);
            let t = log_ticks(1.0, data_max);
            let total = t.major.len() + t.minor.len();
            assert!(
                total <= MAX_TICK_INTERVALS,
                "decades={decades}: total {total} exceeds MAX_TICK_INTERVALS"
            );
        }
    }

    #[test]
    fn log_ticks_caps_count_for_degenerate_near_zero_domain() {
        // fulgur-chart-8so の再現ケース: data_min<=0 は f64::MIN_POSITIVE に
        // フォールバックし、decade 範囲が -308..=2 まで広がる。フル展開すると
        // major 311本 + minor 2480本 = 2791本になるが、MAX_TICK_INTERVALS
        // ガードにより minor は省略され major のみ(1000本未満)になるはず。
        let t = log_ticks(0.0, 100.0);
        assert!(
            t.major.len() + t.minor.len() <= MAX_TICK_INTERVALS,
            "tick count {} exceeds MAX_TICK_INTERVALS: major={}, minor={}",
            t.major.len() + t.minor.len(),
            t.major.len(),
            t.minor.len()
        );
        assert!(
            t.minor.is_empty(),
            "expected minor ticks to be dropped: {t:?}"
        );
        // ガードが効いても、ドメインを覆う契約(min<=フォールバック後data_min,
        // max>=data_max)は major のみで維持される。
        assert!(t.max >= 100.0, "{t:?}");
    }

    #[test]
    fn log_ticks_caps_count_for_wide_domain() {
        // fulgur-chart-8so で言及されているもう一つの爆発ケース: 1e-300..1e300。
        let t = log_ticks(1e-300, 1e300);
        assert!(
            t.major.len() + t.minor.len() <= MAX_TICK_INTERVALS,
            "tick count {} exceeds MAX_TICK_INTERVALS: {t:?}",
            t.major.len() + t.minor.len()
        );
    }

    // --- 構造的不変条件の property スタイルテスト(Task 7) --------------------
    //
    // 以下は特定の1-2ケースの厳密値ではなく、「妥当な」(縮退していない)複数の
    // ドメインに対して log_ticks 自身の契約(chart.js の実装詳細には依存しない)
    // を汎用的に検証する。ケース一覧は tools/chartjs_ticks.mjs の log ケース
    // (single/multi decade, sub-one, wide, exact powers)に対応させている。

    /// property テスト共通の「妥当な」ドメイン一覧: 単一 decade・複数 decade・
    /// sub-one(1未満)・広域・ちょうど10の整数乗境界、をそれぞれ代表させる。
    const REASONABLE_LOG_DOMAINS: [(f64, f64); 5] = [
        (3.0, 7.0),         // 単一 decade
        (30.0, 4000.0),     // 複数 decade
        (0.003, 0.7),       // sub-one(1未満)にまたがる
        (1.0, 1_000_000.0), // 広域(6 decade)
        (1.0, 1000.0),      // ちょうど10の整数乗の境界
    ];

    #[test]
    fn log_ticks_brackets_domain_for_reasonable_inputs() {
        for &(data_min, data_max) in &REASONABLE_LOG_DOMAINS {
            let t = log_ticks(data_min, data_max);
            assert!(
                t.min <= data_min,
                "domain {data_min}..{data_max}: min {} > data_min {data_min}: {t:?}",
                t.min
            );
            assert!(
                t.max >= data_max,
                "domain {data_min}..{data_max}: max {} < data_max {data_max}: {t:?}",
                t.max
            );
        }
    }

    #[test]
    fn log_ticks_major_and_minor_are_strictly_ascending() {
        for &(data_min, data_max) in &REASONABLE_LOG_DOMAINS {
            let t = log_ticks(data_min, data_max);
            assert!(
                t.major.windows(2).all(|w| w[0] < w[1]),
                "domain {data_min}..{data_max}: major not ascending: {:?}",
                t.major
            );
            assert!(
                t.minor.windows(2).all(|w| w[0] < w[1]),
                "domain {data_min}..{data_max}: minor not ascending: {:?}",
                t.minor
            );
        }
    }

    #[test]
    fn log_ticks_major_values_are_exact_powers_of_ten() {
        for &(data_min, data_max) in &REASONABLE_LOG_DOMAINS {
            let t = log_ticks(data_min, data_max);
            for &v in &t.major {
                let rounded_exp = v.log10().round();
                assert!(
                    (v.log10() - rounded_exp).abs() < 1e-9,
                    "domain {data_min}..{data_max}: major value {v} is not a power of ten \
                     (log10={}, nearest integer={rounded_exp})",
                    v.log10()
                );
            }
        }
    }

    #[test]
    fn log_ticks_min_max_match_major_endpoints() {
        for &(data_min, data_max) in &REASONABLE_LOG_DOMAINS {
            let t = log_ticks(data_min, data_max);
            assert_eq!(
                t.min,
                *t.major.first().expect("major must be non-empty"),
                "domain {data_min}..{data_max}: {t:?}"
            );
            assert_eq!(
                t.max,
                *t.major.last().expect("major must be non-empty"),
                "domain {data_min}..{data_max}: {t:?}"
            );
        }
    }

    #[test]
    fn log_ticks_minor_excludes_top_decade() {
        for &(data_min, data_max) in &REASONABLE_LOG_DOMAINS {
            let t = log_ticks(data_min, data_max);
            assert!(
                t.minor.iter().all(|&v| v < t.max),
                "domain {data_min}..{data_max}: minor contains a value >= max ({}): {:?}",
                t.max,
                t.minor
            );
        }
    }

    #[test]
    fn log_ticks_never_panics_across_finite_and_pathological_inputs() {
        // 「有限な入力の組」に加えて、実運用で入り込みうる非有限値(NaN/inf)や
        // data_min > data_max の順序違反も総当たりで確認する(既存の単体テストは
        // それぞれ個別のケースをピン留めしているが、ここでは組み合わせを網羅する)。
        let probes = [
            f64::NEG_INFINITY,
            -1e300,
            -1.0,
            0.0,
            f64::MIN_POSITIVE,
            f64::EPSILON,
            1.0,
            100.0,
            1e300,
            f64::MAX,
            f64::INFINITY,
            f64::NAN,
        ];
        for &data_min in &probes {
            for &data_max in &probes {
                // パニックしないことが主目的だが、呼び出しに成功しただけでは
                // 一部の組み合わせ(例: data_min=0.0, data_max=100.0 のような
                // 縮退入力は f64::MIN_POSITIVE へのフォールバック経由で
                // 数百 decade に及ぶ major/minor を構築しうる)を素通りしてしまう。
                // min/max/major/minor が全て有限であること、かつ目盛総数が
                // MAX_TICK_INTERVALS ガード(fulgur-chart-8so)の範囲内であることまで
                // 確認し、この重い呼び出しを実際に検証に使う。
                let t = log_ticks(data_min, data_max);
                assert!(
                    t.min.is_finite() && t.max.is_finite(),
                    "data_min={data_min}, data_max={data_max}: min/max not finite: {t:?}"
                );
                assert!(
                    t.major.iter().all(|v| v.is_finite()),
                    "data_min={data_min}, data_max={data_max}: major contains non-finite value: {:?}",
                    t.major
                );
                assert!(
                    t.minor.iter().all(|v| v.is_finite()),
                    "data_min={data_min}, data_max={data_max}: minor contains non-finite value: {:?}",
                    t.minor
                );
                assert!(
                    t.major.len() + t.minor.len() <= MAX_TICK_INTERVALS,
                    "data_min={data_min}, data_max={data_max}: tick count {} exceeds MAX_TICK_INTERVALS ({MAX_TICK_INTERVALS}): {t:?}",
                    t.major.len() + t.minor.len()
                );
            }
        }
    }

    // --- log_ticks_within (PR #144 P1 修正: tight ドメイン写像用) ---------------

    #[test]
    fn log_ticks_within_min_max_equal_the_given_tight_domain() {
        // log_ticks と違い、外側丸めせず渡した domain をそのまま折り返す。
        for &(domain_min, domain_max) in &[(3.0, 7.0), (40.0, 4000.0), (1.0, 100.0)] {
            let t = log_ticks_within(domain_min, domain_max);
            assert_eq!(t.min, domain_min, "domain {domain_min}..{domain_max}");
            assert_eq!(t.max, domain_max, "domain {domain_min}..{domain_max}");
        }
    }

    #[test]
    fn chartjs_log_ticks_match_chartjs_generate_ticks() {
        // Expected values come from Chart.js 4.6.2 `generateTicks` run in node.
        #[allow(clippy::type_complexity)]
        let cases: Vec<(f64, f64, Option<f64>, Option<f64>, Vec<(f64, f64)>)> = vec![
            (
                40.0,
                4000.0,
                None,
                None,
                vec![
                    (40.0, 4.0),
                    (50.0, 5.0),
                    (60.0, 6.0),
                    (70.0, 7.0),
                    (80.0, 8.0),
                    (90.0, 9.0),
                    (100.0, 10.0),
                    (150.0, 15.0),
                    (200.0, 2.0),
                    (300.0, 3.0),
                    (400.0, 4.0),
                    (500.0, 5.0),
                    (600.0, 6.0),
                    (700.0, 7.0),
                    (800.0, 8.0),
                    (900.0, 9.0),
                    (1000.0, 10.0),
                    (1500.0, 15.0),
                    (2000.0, 2.0),
                    (3000.0, 3.0),
                    (4000.0, 4.0),
                ],
            ),
            (
                0.003,
                0.7,
                None,
                None,
                vec![
                    (0.003, 3.0),
                    (0.004, 4.0),
                    (0.005, 5.0),
                    (0.006, 6.0),
                    (0.007, 7.0),
                    (0.008, 8.0),
                    (0.009, 9.0),
                    (0.01, 10.0),
                    (0.015, 15.0),
                    (0.02, 2.0),
                    (0.03, 3.0),
                    (0.04, 4.0),
                    (0.05, 5.0),
                    (0.06, 6.0),
                    (0.07, 7.0),
                    (0.08, 8.0),
                    (0.09, 9.0),
                    (0.1, 10.0),
                    (0.15, 15.0),
                    (0.2, 2.0),
                    (0.3, 3.0),
                    (0.4, 4.0),
                    (0.5, 5.0),
                    (0.6, 6.0),
                    (0.7, 7.0),
                ],
            ),
            (
                3.0,
                7.0,
                None,
                None,
                vec![
                    (3.0, 0.0),
                    (3.1, 1.0),
                    (3.2, 2.0),
                    (3.3, 3.0),
                    (3.4, 4.0),
                    (3.5, 5.0),
                    (3.6, 6.0),
                    (3.7, 7.0),
                    (3.8, 8.0),
                    (3.9, 9.0),
                    (4.0, 10.0),
                    (4.5, 15.0),
                    (5.0, 2.0),
                    (6.0, 3.0),
                    (7.0, 4.0),
                ],
            ),
            (
                5.0,
                50000.0,
                Some(3.5),
                None,
                vec![
                    (3.5, 4.0),
                    (5.0, 5.0),
                    (6.0, 6.0),
                    (7.0, 7.0),
                    (8.0, 8.0),
                    (9.0, 9.0),
                    (10.0, 10.0),
                    (15.0, 15.0),
                    (20.0, 2.0),
                    (30.0, 3.0),
                    (40.0, 4.0),
                    (50.0, 5.0),
                    (60.0, 6.0),
                    (70.0, 7.0),
                    (80.0, 8.0),
                    (90.0, 9.0),
                    (100.0, 10.0),
                    (150.0, 15.0),
                    (200.0, 2.0),
                    (300.0, 3.0),
                    (400.0, 4.0),
                    (500.0, 5.0),
                    (600.0, 6.0),
                    (700.0, 7.0),
                    (800.0, 8.0),
                    (900.0, 9.0),
                    (1000.0, 10.0),
                    (1500.0, 15.0),
                    (2000.0, 2.0),
                    (3000.0, 3.0),
                    (4000.0, 4.0),
                    (5000.0, 5.0),
                    (6000.0, 6.0),
                    (7000.0, 7.0),
                    (8000.0, 8.0),
                    (9000.0, 9.0),
                    (10000.0, 10.0),
                    (15000.0, 15.0),
                    (20000.0, 2.0),
                    (30000.0, 3.0),
                    (40000.0, 4.0),
                    (50000.0, 5.0),
                ],
            ),
            (
                2.0,
                900.0,
                None,
                Some(1000.0),
                vec![
                    (2.0, 2.0),
                    (3.0, 3.0),
                    (4.0, 4.0),
                    (5.0, 5.0),
                    (6.0, 6.0),
                    (7.0, 7.0),
                    (8.0, 8.0),
                    (9.0, 9.0),
                    (10.0, 10.0),
                    (15.0, 15.0),
                    (20.0, 2.0),
                    (30.0, 3.0),
                    (40.0, 4.0),
                    (50.0, 5.0),
                    (60.0, 6.0),
                    (70.0, 7.0),
                    (80.0, 8.0),
                    (90.0, 9.0),
                    (100.0, 10.0),
                    (150.0, 15.0),
                    (200.0, 2.0),
                    (300.0, 3.0),
                    (400.0, 4.0),
                    (500.0, 5.0),
                    (600.0, 6.0),
                    (700.0, 7.0),
                    (800.0, 8.0),
                    (1000.0, 9.0),
                ],
            ),
        ];
        for (min, max, user_min, user_max, expected) in cases {
            let ticks: Vec<(f64, f64)> = chartjs_log_ticks(min, max, user_min, user_max)
                .iter()
                .map(|tick| (tick.value, tick.significand))
                .collect();
            assert_eq!(ticks, expected, "domain {min}..{max}");
        }
    }

    #[test]
    fn log_axis_ticks_split_labeled_and_blank_ticks_like_the_chartjs_formatter() {
        let (labeled, blank) = log_axis_ticks(40.0, 4000.0, None, None);
        assert_eq!((labeled.min, labeled.max), (40.0, 4000.0));
        // Significands 1, 2, 3, 5, 10, 15 and the last fifth (index > 16.8 of 21) keep labels.
        assert_eq!(
            labeled.ticks,
            vec![
                50.0, 100.0, 150.0, 200.0, 300.0, 500.0, 1000.0, 1500.0, 2000.0, 3000.0, 4000.0
            ]
        );
        assert_eq!(
            blank,
            vec![
                40.0, 60.0, 70.0, 80.0, 90.0, 400.0, 600.0, 700.0, 800.0, 900.0
            ]
        );
        // calculateDelta: ticks[2] - ticks[1].
        assert_eq!(labeled.step, 10.0);
    }

    #[test]
    fn log_axis_ticks_regenerate_over_the_widened_bounds_like_chartjs_layout() {
        // Chart.js 4.6.2 (autoSkip off) on vertical log axes: data 7..9 → 7.0, 7.5, 8.0, 9.0
        // with min 6.9; data 17..24 → 17.0, 17.5, 18.0, 19.0, 21.0, 23.0, 24.0 with min 16.8.
        let (ticks, _) = log_axis_ticks(7.0, 9.0, None, None);
        assert_eq!(ticks.ticks, vec![7.0, 7.5, 8.0, 9.0]);
        assert!((ticks.min - 6.9).abs() < 1e-9, "{}", ticks.min);
        let (ticks, _) = log_axis_ticks(17.0, 24.0, None, None);
        assert_eq!(ticks.ticks, vec![17.0, 17.5, 18.0, 19.0, 21.0, 23.0, 24.0]);
        assert!((ticks.min - 16.8).abs() < 1e-9, "{}", ticks.min);
    }

    #[test]
    fn chartjs_log_auto_skip_trims_the_tail_past_one_major_spacing_even_when_all_fit() {
        // Chart.js 4.6.2: data 1..90 on a tall vertical axis keeps 1..80, not 90.
        let (mut ticks, mut minor) = log_axis_ticks(1.0, 90.0, None, None);
        chartjs_log_auto_skip(
            &mut ticks, &mut minor, 10_000.0, 10_000.0, 17.4, None, false,
        );
        let mut kept: Vec<f64> = ticks.ticks.iter().chain(minor.iter()).copied().collect();
        kept.sort_by(f64::total_cmp);
        assert_eq!(kept.last(), Some(&80.0), "{kept:?}");
        assert_eq!(kept.first(), Some(&1.0), "{kept:?}");
    }

    #[test]
    fn chartjs_log_auto_skip_spaces_powers_of_ten_alike_when_major_ticks_are_disabled() {
        // Chart.js 4.6.2, 1..100000 with maxTicksLimit 5: major ticks on keep 1, 100 and
        // 10,000; `ticks.major.enabled: false` keeps 1, 15, 150, 1,500 and 15,000.
        let run = |majors: bool| {
            let (mut ticks, mut minor) = log_axis_ticks(1.0, 100_000.0, Some(1.0), Some(100_000.0));
            chartjs_log_auto_skip_with_majors(
                &mut ticks,
                &mut minor,
                10_000.0,
                10_000.0,
                17.4,
                Some(5),
                false,
                majors,
            );
            let mut kept: Vec<f64> = ticks.ticks.iter().chain(minor.iter()).copied().collect();
            kept.sort_by(f64::total_cmp);
            kept
        };
        assert_eq!(run(true), vec![1.0, 100.0, 10_000.0]);
        assert_eq!(run(false), vec![1.0, 15.0, 150.0, 1_500.0, 15_000.0]);
    }

    #[test]
    fn chartjs_log_auto_skip_picks_in_the_reversed_order_on_a_reversed_axis() {
        // Chart.js 4.6.2, 1..100000 with maxTicksLimit 5: 1, 100, 10000 normally, and
        // 100000, 1000, 10 when the axis is reversed.
        let skip = |reverse: bool| {
            let (mut ticks, mut minor) = log_axis_ticks(1.0, 100_000.0, None, None);
            chartjs_log_auto_skip(
                &mut ticks,
                &mut minor,
                1000.0,
                1000.0,
                17.4,
                Some(5),
                reverse,
            );
            let mut kept: Vec<f64> = ticks.ticks.iter().chain(minor.iter()).copied().collect();
            kept.sort_by(f64::total_cmp);
            kept
        };
        assert_eq!(skip(false), vec![1.0, 100.0, 10_000.0]);
        assert_eq!(skip(true), vec![10.0, 1000.0, 100_000.0]);
    }

    #[test]
    fn chartjs_log_ticks_fall_back_when_the_last_step_overflows() {
        assert!(chartjs_log_ticks(1e307, 1.7e308, None, None).is_empty());
        let (ticks, _) = log_axis_ticks(1e307, 1.7e308, None, None);
        assert!(ticks.max.is_finite() && ticks.ticks.iter().all(|t| t.is_finite()));
    }

    #[test]
    fn reversed_log_axis_labels_follow_the_reversed_tick_order() {
        // Chart.js 4.6.2 reverses the ticks before formatting: on a reversed 0.001..700 axis
        // the last fifth is the smallest ticks (0.007, 0.004 labeled) and the delta comes
        // from the top (|200 - 300| = 100), so labels have no decimals forced by 0.001.
        let (ticks, blank) = log_axis_ticks_oriented(0.001, 700.0, None, None, true);
        assert!(ticks.ticks.contains(&0.004) && ticks.ticks.contains(&0.007));
        assert!(!ticks.ticks.contains(&700.0) && blank.contains(&700.0));
        assert_eq!(ticks.step, 100.0);
        let (plain, _) = log_axis_ticks(0.001, 700.0, None, None);
        assert_eq!(plain.step, 0.001);
    }

    #[test]
    fn js_pow10_matches_v8_math_pow() {
        // `Math.pow(10, n)` in V8.
        assert_eq!(js_pow10(-4.0), 0.00009999999999999999);
        assert_eq!(js_pow10(-5.0), 0.000009999999999999999);
        assert_eq!(js_pow10(-3.0), 0.001);
        assert_eq!(js_pow10(-20.0), 1.0000000000000001e-20);
        assert_eq!(js_pow10(26.0), 9.999999999999999e25);
        assert_eq!(js_pow10(5.0), 100000.0);
        // So `0.0001` is not a power of ten to Chart.js' `isMajor`.
        assert!(!chartjs_log_is_major(0.0001));
        assert!(chartjs_log_is_major(0.001));
    }

    #[test]
    fn chartjs_log_ticks_ignore_non_positive_user_bounds() {
        // Chart.js parses a 0 / negative log bound to undefined / null and ignores it.
        let plain = chartjs_log_ticks(5.0, 500.0, None, None);
        for bound in [0.0, -5.0] {
            assert_eq!(chartjs_log_ticks(5.0, 500.0, Some(bound), None), plain);
            assert_eq!(chartjs_log_ticks(5.0, 500.0, None, Some(bound)), plain);
        }
        let (ticks, _) = log_axis_ticks(5.0, 500.0, Some(0.0), Some(-1.0));
        assert!(ticks.step > 0.0);
        assert!(ticks.ticks.iter().all(|tick| *tick > 0.0));
    }

    #[test]
    fn log_axis_ticks_widen_the_domain_to_the_last_tick() {
        // `bounds: 'ticks'`: data up to 45000 ends on the 50000 tick.
        let (ticks, _) = log_axis_ticks(5.0, 45000.0, None, None);
        assert_eq!((ticks.min, ticks.max), (5.0, 50000.0));
    }

    #[test]
    fn chartjs_log_auto_skip_keeps_powers_of_ten_and_spaces_the_rest() {
        let (mut ticks, mut blank) = log_axis_ticks(1.0, 50000.0, None, None);
        // The gallery bar_logarithmic axis: 355.2px, 12px labels (14.4 + 3 padding).
        chartjs_log_auto_skip(&mut ticks, &mut blank, 355.2, 450.0, 17.4, None, false);
        let mut kept: Vec<f64> = ticks.ticks.iter().chain(blank.iter()).copied().collect();
        kept.sort_by(f64::total_cmp);
        // Chart.js 4.6.2 keeps these ticks on that axis.
        assert_eq!(
            kept,
            vec![
                1.0, 4.0, 7.0, 10.0, 30.0, 70.0, 100.0, 300.0, 700.0, 1000.0, 3000.0, 7000.0,
                10000.0, 30000.0
            ]
        );
        assert_eq!(blank, vec![4.0, 7.0, 70.0, 700.0, 7000.0]);
    }

    #[test]
    fn log_ticks_within_all_ticks_lie_inside_the_domain() {
        // gridline/tick がプロット境界の外へはみ出さないことを保証する不変条件
        // (P1 の実害: 範囲外の目盛は tight ドメインでピクセル写像すると
        // プロット領域の外側へ描かれてしまう)。
        for &(domain_min, domain_max) in &[
            (3.0, 7.0),
            (11.0, 89.0),
            (40.0, 4000.0),
            (1.0, 100.0),
            (0.003, 0.7),
            (5.0, 50000.0),
        ] {
            let t = log_ticks_within(domain_min, domain_max);
            for &v in t.major.iter().chain(t.minor.iter()) {
                assert!(
                    v >= domain_min && v <= domain_max,
                    "domain {domain_min}..{domain_max}: tick {v} escapes the domain: {t:?}"
                );
            }
        }
    }

    #[test]
    fn log_ticks_within_sub_decade_domain_falls_back_to_nice_ticks_and_is_non_empty() {
        // [3,7] には 10^n が1つも収まらない(10 も 1 も domain 外)ため major が
        // 空になり得る。この場合は nice_ticks へフォールバックし、ラベル可能な
        // 目盛が最低1本は出ることを保証する(空だと軸にラベルが1つも出ない
        // 退行になる)。
        let t = log_ticks_within(3.0, 7.0);
        assert!(!t.major.is_empty(), "{t:?}");
        assert!(t.minor.is_empty(), "フォールバック時 minor は空: {t:?}");
        for &v in &t.major {
            assert!((3.0..=7.0).contains(&v), "{t:?}");
        }
    }

    #[test]
    fn log_ticks_within_no_decade_boundary_between_endpoints_also_falls_back() {
        // [11,89] も 10^n(10 と 100)がどちらも domain 外なので同じフォールバックに入る。
        let t = log_ticks_within(11.0, 89.0);
        assert!(!t.major.is_empty(), "{t:?}");
        for &v in &t.major {
            assert!((11.0..=89.0).contains(&v), "{t:?}");
        }
    }

    #[test]
    fn log_ticks_within_multi_decade_domain_uses_decade_plus_mantissa_ticks() {
        // ドメイン内に 10^n が2つ(100, 1000)収まる場合は、フォールバックに入らず
        // decade+mantissa 経路を使う。
        let t = log_ticks_within(40.0, 4000.0);
        assert_eq!(t.major, vec![100.0, 1000.0]);
        assert!(t.minor.contains(&50.0));
        assert!(t.minor.contains(&4000.0)); // 4*1000, domain_max ちょうど。
        assert!(!t.minor.contains(&5000.0)); // domain_max=4000 を超えるので含まれない。
    }

    #[test]
    fn log_ticks_within_exact_decade_boundaries_include_both_endpoints_as_major() {
        let t = log_ticks_within(1.0, 1000.0);
        assert_eq!(t.major, vec![1.0, 10.0, 100.0, 1000.0]);
    }

    #[test]
    fn log_ticks_within_never_panics_across_finite_and_pathological_inputs() {
        let probes = [
            f64::NEG_INFINITY,
            -1e300,
            -1.0,
            0.0,
            f64::MIN_POSITIVE,
            f64::EPSILON,
            1.0,
            100.0,
            1e300,
            f64::MAX,
            f64::INFINITY,
            f64::NAN,
        ];
        for &domain_min in &probes {
            for &domain_max in &probes {
                let t = log_ticks_within(domain_min, domain_max);
                assert!(
                    t.min.is_finite() && t.max.is_finite(),
                    "domain_min={domain_min}, domain_max={domain_max}: min/max not finite: {t:?}"
                );
                assert!(
                    t.major.iter().all(|v| v.is_finite()),
                    "domain_min={domain_min}, domain_max={domain_max}: major contains non-finite value: {:?}",
                    t.major
                );
                assert!(
                    t.minor.iter().all(|v| v.is_finite()),
                    "domain_min={domain_min}, domain_max={domain_max}: minor contains non-finite value: {:?}",
                    t.minor
                );
                assert!(
                    t.major.len() + t.minor.len() <= MAX_TICK_INTERVALS,
                    "domain_min={domain_min}, domain_max={domain_max}: tick count {} exceeds MAX_TICK_INTERVALS ({MAX_TICK_INTERVALS}): {t:?}",
                    t.major.len() + t.minor.len()
                );
            }
        }
    }

    #[test]
    fn log_ticks_within_caps_count_for_degenerate_near_zero_domain() {
        // fulgur-chart-8so の再現ケース: domain_min<=0 は f64::MIN_POSITIVE に
        // フォールバックし、decade 範囲が -308..=2 まで広がる。tight ドメイン
        // フィルタはこの爆発を抑止しない(ほぼ全ての mantissa 値が
        // [domain_min, domain_max] に収まってしまうため)。MAX_TICK_INTERVALS
        // ガードにより minor は省略され major のみになるはず。
        let t = log_ticks_within(0.0, 100.0);
        assert!(
            t.major.len() + t.minor.len() <= MAX_TICK_INTERVALS,
            "tick count {} exceeds MAX_TICK_INTERVALS: major={}, minor={}",
            t.major.len() + t.minor.len(),
            t.major.len(),
            t.minor.len()
        );
        assert!(
            t.minor.is_empty(),
            "expected minor ticks to be dropped: {t:?}"
        );
        // tight ドメイン契約(min/max はそのまま渡した値を返す)はガードが
        // 効いても変わらない。
        assert_eq!(t.max, 100.0, "{t:?}");
    }

    #[test]
    fn log_ticks_within_caps_count_for_wide_domain() {
        let t = log_ticks_within(1e-300, 1e300);
        assert!(
            t.major.len() + t.minor.len() <= MAX_TICK_INTERVALS,
            "tick count {} exceeds MAX_TICK_INTERVALS: {t:?}",
            t.major.len() + t.minor.len()
        );
    }

    #[test]
    fn log_ticks_within_tick_count_never_exceeds_max_tick_intervals_across_decade_spans() {
        for decades in [1, 5, 20, 50, 100, 111, 112, 200, 308] {
            let domain_max = 10f64.powi(decades);
            let t = log_ticks_within(1.0, domain_max);
            let total = t.major.len() + t.minor.len();
            assert!(
                total <= MAX_TICK_INTERVALS,
                "decades={decades}: total {total} exceeds MAX_TICK_INTERVALS"
            );
        }
    }

    #[test]
    fn log_ticks_within_minor_guard_never_triggers_the_empty_major_fallback() {
        // exp_of は lo_exp/hi_exp を互いに独立に MAX_LOG_DECADES へクランプするため
        // (log_ticks の `lo_exp.max(hi_exp - MAX_LOG_DECADES)` のような結合がない)、
        // domain_min が subnormal に近い極小値だと lo_exp のクランプにより
        // decades(=hi_exp-lo_exp)が大きく見積もられる一方で、実際のドメインは
        // 偏っている可能性がある。この場合に minor 省略ガードが「major が
        // ドメイン内に1つもない」フォールバック条件と誤って重ならないことを
        // 確認する: ガードが働く(decadesが大きい)なら、その広さ自体が
        // decade境界を内包することを保証するため、フォールバックへは
        // 絶対に落ちないはず。
        for &(domain_min, domain_max) in &[
            (5e-324, 3.0),
            (f64::MIN_POSITIVE, 7.0),
            (f64::MIN_POSITIVE, 1.0),
            (f64::EPSILON, 100.0),
        ] {
            let t = log_ticks_within(domain_min, domain_max);
            assert!(
                !t.major.is_empty(),
                "domain_min={domain_min}, domain_max={domain_max}: major unexpectedly empty \
                 (would indicate the guard collided with the nice_ticks fallback): {t:?}"
            );
        }
    }

    #[test]
    fn d3_ticks_label_values_by_their_step() {
        let labels = |min, max, count| {
            D3Ticks::new(min, max, count)
                .labeled()
                .into_iter()
                .map(|(_, label)| label)
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(0.0, 37.0, 5.0), ["0", "10", "20", "30"]);
        assert_eq!(labels(0.0, 0.93, 5.0), ["0.0", "0.2", "0.4", "0.6", "0.8"]);
        assert_eq!(
            labels(0.0, 93000.0, 5.0),
            ["0", "20,000", "40,000", "60,000", "80,000"]
        );
        assert_eq!(labels(0.0, 0.0, 5.0), ["0"]);
        assert_eq!(labels(4.0, 31.0, 2.0), ["10", "20", "30"]);
        assert_eq!(labels(3.0, 60.0, 2.0), ["20", "40", "60"]);
        // One tick is too few here, so d3 asks for two.
        assert_eq!(labels(11.0, 19.0, 1.0), ["15"]);
        assert_eq!(labels(10.0, 90.0, 0.5), ["50"]);
        assert_eq!(D3Ticks::new(11.0, 19.0, 0.3).values, [] as [f64; 0]);
        assert_eq!(D3Ticks::new(0.0, f64::MAX, 5.0).values.len(), 4);
        assert!(!D3Ticks::new(0.0, f64::MIN_POSITIVE, 5.0).values.is_empty());
    }
}
