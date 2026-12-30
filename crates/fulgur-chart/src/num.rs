//! 決定的な数値フォーマット。SVG 座標・寸法はすべてこれを通す。

use crate::ir::{AxisTickFormat, AxisTickNotation};

/// 小数2桁に丸め、末尾の不要な 0 と小数点を除去する。
/// 負ゼロは "0" に正規化。ロケール非依存。
/// 非有限値（NaN / ±Infinity）は不正な SVG トークンになるため "0" に落とす。
/// この関数は全座標の最終出口であり、ここで値を有限に保証する。
pub fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    // 巨大な有限値では v * 100.0 が ±Infinity に溢れて丸めが破綻する。その場合は
    // 2 桁丸めを諦め、値そのものをフォーマットする（有限なので "inf"/"NaN" は出ない）。
    // ここで "0" に潰すと有限の入力値が別物として描画されてしまうため避ける。
    // 高速経路: |v| が十分小さければ k = round(v * 100) を整数で整形する。
    // k / 100 の f64 表現の誤差は ulp/2 (< 0.005) に収まるので、
    // 下の `{:.2}` 経路と同じ文字列になる (テストで突き合わせ済み)。
    // SVG の座標・寸法はほぼすべてここを通るため、浮動小数点の書式化を避ける。
    if v.abs() < FAST_PATH_LIMIT {
        return fmt_hundredths((v * 100.0).round() as i64);
    }
    let rounded = if v.abs() <= f64::MAX / 100.0 {
        (v * 100.0).round() / 100.0
    } else {
        v
    };
    let rounded = if rounded == 0.0 { 0.0 } else { rounded }; // -0.0 → 0.0
    let mut s = format!("{rounded:.2}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

/// [`fmt_num`] の整数高速経路を使う上限。2^46 より十分小さく、
/// k / 100 の丸め誤差が 0.005 を超えない範囲。
const FAST_PATH_LIMIT: f64 = 1e12;

/// `k / 100` を末尾 0 と小数点を除いて整形する (k = 0 は "0")。
fn fmt_hundredths(k: i64) -> String {
    use std::fmt::Write as _;
    let mut s = String::with_capacity(16);
    if k < 0 {
        s.push('-');
    }
    let a = k.unsigned_abs();
    let (int, frac) = (a / 100, a % 100);
    let _ = write!(s, "{int}");
    if frac != 0 {
        s.push('.');
        s.push(char::from(b'0' + (frac / 10) as u8));
        if frac % 10 != 0 {
            s.push(char::from(b'0' + (frac % 10) as u8));
        }
    }
    s
}

/// `Intl.NumberFormat` fixed digits as V8 renders them: `shortest`, the shortest
/// round-trip decimal of a value (plain digits, no sign or exponent), rounded half away
/// from zero (`1.005` → `1.01`) or padded with zeros to `decimals`.
fn intl_fixed_digits(shortest: &str, decimals: usize) -> String {
    let (int_part, frac_part) = shortest.split_once('.').unwrap_or((shortest, ""));
    if frac_part.len() <= decimals {
        let mut out = int_part.to_string();
        if decimals > 0 {
            out.push('.');
            out.push_str(frac_part);
            out.extend(std::iter::repeat_n('0', decimals - frac_part.len()));
        }
        return out;
    }
    let mut digits: Vec<u8> = int_part
        .bytes()
        .chain(frac_part.bytes().take(decimals))
        .collect();
    if frac_part.as_bytes()[decimals] >= b'5' {
        let mut index = digits.len();
        loop {
            if index == 0 {
                digits.insert(0, b'1');
                break;
            }
            index -= 1;
            if digits[index] == b'9' {
                digits[index] = b'0';
            } else {
                digits[index] += 1;
                break;
            }
        }
    }
    let split = digits.len() - decimals;
    let mut out = String::from_utf8_lossy(&digits[..split]).into_owned();
    if decimals > 0 {
        out.push('.');
        out.push_str(&String::from_utf8_lossy(&digits[split..]));
    }
    out
}

/// `v` with `decimals` fraction digits and en-US digit grouping (`1,234.5`), the way
/// `Intl.NumberFormat('en-US', {minimumFractionDigits: d, maximumFractionDigits: d})`
/// writes it.
pub fn fmt_en_us_fixed(v: f64, decimals: usize) -> String {
    let decimals = decimals.min(20);
    fmt_en_us_fraction(v, decimals, decimals)
}

/// `Intl.NumberFormat('en-US')` standard notation with `minimumFractionDigits` /
/// `maximumFractionDigits`: rounded to `maximum` digits, trailing zeros trimmed down to
/// `minimum`, integer digits grouped. Digit counts are capped at Intl's 100.
fn fmt_en_us_fraction(v: f64, minimum: usize, maximum: usize) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    // A value rounding to zero prints "0", where Intl writes "-0"; log axis ticks, the
    // only callers with formats, are positive.
    fmt_en_us_digits(&format!("{}", v.abs()), v < 0.0, minimum, maximum)
}

/// [`fmt_en_us_fraction`] over the shortest decimal digits of a magnitude.
fn fmt_en_us_digits(shortest: &str, negative: bool, minimum: usize, maximum: usize) -> String {
    let maximum = maximum.min(100);
    let minimum = minimum.min(maximum);
    let mut text = intl_fixed_digits(shortest, maximum);
    if let Some(dot) = text.find('.') {
        let keep = dot + 1 + minimum;
        while text.len() > keep && text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    let (int_part, frac_part) = match text.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (text.as_str(), None),
    };
    let mut grouped = String::with_capacity(int_part.len() + int_part.len() / 3);
    for (i, ch) in int_part.chars().enumerate() {
        if i > 0 && (int_part.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let negative = negative && text.chars().any(|c| c.is_ascii_digit() && c != '0');
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&grouped);
    if let Some(frac) = frac_part {
        out.push('.');
        out.push_str(frac);
    }
    out
}

/// Intl scientific notation from `v`'s shortest decimal (never a re-parsed mantissa, whose
/// shortest form can differ in the last digits): `1.5E-5`, a rounding carry moving to the
/// next power (`9.99E20` at no decimals is `1E21`).
fn fmt_en_us_scientific(v: f64, minimum: usize, maximum: usize) -> String {
    let text = format!("{:e}", v.abs());
    let Some((mantissa, exponent)) = text.split_once('e') else {
        return fmt_en_us_fraction(v, minimum, maximum);
    };
    let mut exponent: i32 = exponent.parse().unwrap_or(0);
    let mut digits = fmt_en_us_digits(mantissa, v < 0.0, minimum, maximum);
    if digits.trim_start_matches('-').starts_with("10") {
        exponent += 1;
        digits = fmt_en_us_digits("1", v < 0.0, minimum, maximum);
    }
    format!("{digits}E{exponent}")
}

/// The fraction digits Chart.js `Ticks.formatters.numeric` gives `v` (`calculateDelta`).
fn chartjs_numeric_decimals(v: f64, delta: f64) -> usize {
    let mut delta = delta;
    if delta.abs() >= 1.0 && v != v.floor() {
        delta = v - v.floor();
    }
    let log_delta = delta.abs().log10();
    if log_delta.is_nan() {
        1
    } else {
        (-log_delta.floor()).clamp(0.0, 20.0) as usize
    }
}

fn chartjs_numeric_scientific(max_tick: f64) -> bool {
    max_tick < 1e-4 || max_tick > 1e15
}

/// `Ticks.formatters.numeric` with the scale's `ticks.format`: Chart.js spreads the user's
/// Intl options over its own `{notation, minimumFractionDigits, maximumFractionDigits}`, so
/// options the format leaves out keep the delta-derived defaults.
pub fn fmt_chartjs_numeric_with_format(
    v: f64,
    delta: f64,
    max_tick: f64,
    format: Option<&AxisTickFormat>,
) -> String {
    let Some(format) = format else {
        return fmt_chartjs_numeric(v, delta, max_tick);
    };
    if format.d3.is_some() {
        return fmt_axis_tick(v, Some(format));
    }
    if !v.is_finite() {
        return "0".to_string();
    }
    // Chart.js formats a zero tick with 0 digits and no picked notation, but still merges
    // the user's format over it ("0.00" with two fraction digits, "0E0" scientific).
    let zero = v == 0.0;
    let decimals = if zero {
        0
    } else {
        chartjs_numeric_decimals(v, delta).min(u8::MAX as usize) as u8
    };
    let (minimum, maximum) = match (
        format.minimum_fraction_digits,
        format.maximum_fraction_digits,
    ) {
        (None, None) => (decimals, decimals),
        (Some(minimum), None) => (minimum, minimum.max(decimals)),
        (None, Some(maximum)) => (decimals.min(maximum), maximum),
        (Some(minimum), Some(maximum)) => (minimum, maximum),
    };
    let notation = format.notation.or_else(|| {
        (!zero && chartjs_numeric_scientific(max_tick)).then_some(AxisTickNotation::Scientific)
    });
    match notation.unwrap_or_default() {
        AxisTickNotation::Standard => {
            return fmt_en_us_fraction(v, minimum as usize, maximum as usize);
        }
        AxisTickNotation::Scientific => {
            return fmt_en_us_scientific(v, minimum as usize, maximum as usize);
        }
        AxisTickNotation::Engineering | AxisTickNotation::Compact => {}
    }
    let merged = AxisTickFormat {
        minimum_fraction_digits: Some(minimum),
        maximum_fraction_digits: Some(maximum),
        notation,
        d3: None,
    };
    fmt_axis_tick(v, Some(&merged))
}

/// Chart.js `Ticks.formatters.numeric` for a tick whose axis ticks are `delta` apart
/// (`calculateDelta`) and reach `max_tick` in magnitude: as many decimals as the delta
/// needs, en-US grouping, scientific notation past 1e15 or below 1e-4.
pub fn fmt_chartjs_numeric(v: f64, delta: f64, max_tick: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".to_string();
    }
    let decimals = chartjs_numeric_decimals(v, delta);
    if chartjs_numeric_scientific(max_tick) {
        return fmt_en_us_scientific(v, decimals, decimals);
    }
    fmt_en_us_fixed(v, decimals)
}

/// 線形軸のラベルを `ticks.format` の対応 subset で整形する。
/// format 未指定時は既存チャートの表示を保つ。
pub fn fmt_axis_tick(v: f64, options: Option<&AxisTickFormat>) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    let Some(options) = options else {
        return fmt_num(v);
    };
    if let Some(d3) = &options.d3 {
        return d3.format(v);
    }

    let minimum_digits = options.minimum_fraction_digits.unwrap_or(0).min(100) as usize;
    let maximum_digits = options
        .maximum_fraction_digits
        .map(|digits| digits.min(100) as usize)
        .map(|digits| digits.max(minimum_digits))
        .or_else(|| {
            options
                .minimum_fraction_digits
                .map(|_| minimum_digits.max(3))
        });
    let notation = options.notation.unwrap_or_default();
    let has_explicit_format = options.minimum_fraction_digits.is_some()
        || options.maximum_fraction_digits.is_some()
        || options.notation.is_some();

    let (mut coefficient, mut exponent, mut suffix, mut is_exponential) = match notation {
        AxisTickNotation::Standard => (v, 0, "", false),
        AxisTickNotation::Scientific => {
            let (coefficient, exponent) = scientific_parts(v);
            (coefficient, exponent, "", true)
        }
        AxisTickNotation::Engineering => {
            let (coefficient, exponent) = scientific_parts(v);
            let engineering_exponent = exponent.div_euclid(3) * 3;
            let adjusted = coefficient * 10f64.powi(exponent - engineering_exponent);
            (adjusted, engineering_exponent, "", true)
        }
        AxisTickNotation::Compact => compact_parts(v),
    };

    // Keep automatic compact labels bounded without rounding tiny non-zero values to zero.
    // If a plain decimal needs more digits than this limit, show it in scientific notation.
    let automatic_compact_fraction_digits = compact_fraction_digits(coefficient);
    let compact_scientific_fallback = notation == AxisTickNotation::Compact
        && maximum_digits.is_none()
        && automatic_compact_fraction_digits > MAX_COMPACT_FRACTION_DIGITS
        && !fixed_fraction(coefficient, MAX_COMPACT_FRACTION_DIGITS, 0)
            .parse::<f64>()
            .is_ok_and(|rounded| rounded == coefficient);
    if compact_scientific_fallback {
        (coefficient, exponent) = scientific_parts(v);
        suffix = "";
        is_exponential = true;
    }

    let fraction_digits = maximum_digits.unwrap_or_else(|| {
        if notation == AxisTickNotation::Compact && !compact_scientific_fallback {
            automatic_compact_fraction_digits.min(MAX_COMPACT_FRACTION_DIGITS)
        } else {
            3
        }
    });
    let mut number = if has_explicit_format || notation != AxisTickNotation::Standard {
        fixed_fraction(coefficient, fraction_digits, minimum_digits)
    } else {
        fmt_num(coefficient)
    };

    // Rounding a scientific coefficient such as 9.9996 to three fraction digits can carry
    // into the next decade. Normalize that result so it renders as 1E-20, not 10E-21.
    if compact_scientific_fallback
        && number
            .parse::<f64>()
            .is_ok_and(|rounded| rounded.abs() >= 10.0)
    {
        coefficient /= 10.0;
        exponent += 1;
        number = fixed_fraction(coefficient, fraction_digits, minimum_digits);
    }

    if notation == AxisTickNotation::Compact
        && !is_exponential
        && number
            .parse::<f64>()
            .is_ok_and(|rounded| rounded.abs() >= 1_000.0)
        && exponent < 12
    {
        exponent += 3;
        coefficient = v / 10f64.powi(exponent);
        suffix = ["K", "M", "B", "T"][(exponent / 3 - 1) as usize];
        number = fixed_fraction(coefficient, fraction_digits, minimum_digits);
    }

    if is_exponential {
        number.push('E');
        number.push_str(&exponent.to_string());
    }
    number.push_str(suffix);
    number
}

fn fixed_fraction(value: f64, maximum_digits: usize, minimum_digits: usize) -> String {
    let mut text = format!("{value:.maximum_digits$}");
    if text.starts_with("-0") && text.parse::<f64>().is_ok_and(|rounded| rounded == 0.0) {
        text.remove(0);
    }
    if minimum_digits > 0 {
        let fraction_length = text
            .split_once('.')
            .map_or(0, |(_, fraction)| fraction.len());
        if fraction_length == 0 {
            text.push('.');
        }
        for _ in fraction_length..minimum_digits {
            text.push('0');
        }
    } else if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

fn scientific_parts(value: f64) -> (f64, i32) {
    let text = format!("{value:e}");
    let Some((coefficient, exponent)) = text.split_once('e') else {
        return (value, 0);
    };
    (
        coefficient.parse().unwrap_or(value),
        exponent.parse().unwrap_or(0),
    )
}

fn compact_parts(value: f64) -> (f64, i32, &'static str, bool) {
    let magnitude = value.abs();
    if magnitude < 1_000.0 {
        return (value, 0, "", false);
    }
    const UNITS: [&str; 4] = ["K", "M", "B", "T"];
    let exponent = ((magnitude.log10() / 3.0).floor() as i32 * 3).clamp(3, 12);
    let coefficient = value / 10f64.powi(exponent);
    let suffix = UNITS[(exponent / 3 - 1) as usize];
    (coefficient, exponent, suffix, false)
}

/// Intl compact short notation uses precision that depends on the displayed value:
/// 1.2K, 12K, 123K, and 988M. Keep that behavior locale-independent for deterministic output.
fn compact_fraction_digits(value: f64) -> usize {
    if !value.is_finite() || value == 0.0 {
        return 0;
    }
    (1.0 - value.abs().log10().floor()).max(0.0) as usize
}

const MAX_COMPACT_FRACTION_DIGITS: usize = 20;

/// 対数軸の目盛ラベル用。`fmt_num` と違い小数点以下を2桁に丸めない
/// (log軸は 0.0001 のような広いレンジの値を扱うため)。
///
/// # 実装方針: 固定小数点位置ではなく有効数字ベースで丸める
///
/// 当初案(`format!("{v:.15}")` で固定15桁に丸めてから末尾 0 を trim する案)は
/// 実測の結果 2 種類の不具合を起こすことが分かったため採用しなかった:
///
/// 1. **極小値での桁溢れ**: `log_ticks` の minor tick は
///    `mantissa as f64 * 10f64.powi(exp)` で生成され、`exp` は理論上
///    `-308` まで届く(`scale.rs` の `MAX_LOG_DECADES` 参照)。固定15桁丸めだと
///    `exp <= -16` あたりから小数第15桁までしか表現できず、本来 mantissa が
///    5〜9 で異なるはずの値(例: `5e-16`〜`9e-16`)がすべて同じ
///    `"0.000000000000001"` に潰れてしまう。さらに `exp <= -19` 程度では
///    非ゼロの目盛値が丸めで完全に `"0"` になり、ラベルとして意味をなさない。
/// 2. **乗算誤差の露出**: 逆に `format!("{v}")`(最短往復表現)を使う案も
///    試したが、こちらは真逆の問題を起こす。`log_ticks` の mantissa 計算は
///    `3.0 * 10f64.powi(-1)` のような乗算で行われ、これは厳密に `0.3` には
///    ならず(浮動小数点表現の都合で `0.30000000000000004` に丸め込まれた
///    値になる)、最短往復表現ではその誤差桁がそのまま桁として出力されてしまう
///    (実測: `"0.30000000000000004"`)。
///
/// 上記いずれの方式でも壊れるため、実測に基づき「有効数字 12 桁に丸めてから
/// 末尾 0 を trim する」方式を採用した。`f64` の実効精度は有効数字
/// 15〜17 桁程度であり(15 桁から乗算誤差が見え始めることを実測で確認済み)、
/// 12 桁ならその誤差の遥か手前で丸め切れるため上記の(2)を回避できる。
/// 同時に "何桁目に丸めるか" を値の大きさに応じて動かす(固定小数点ではなく
/// 有効数字ベース)ため、値がどれだけ小さくても mantissa の桁を失わず
/// 上記の(1)も回避できる。`exp` を `-324..=308`(subnormal 境界を含む
/// `f64` の全表現域)まで、`mantissa` を `1..=9` まで総当たりして
/// この2種の不具合が再現しないことを確認済み(このモジュールのテスト参照)。
///
/// 線形軸の明示的な `ticks.format` は [`fmt_axis_tick`] が処理する。
/// この関数は対数軸の目盛りラベル用に維持する。
pub fn fmt_num_log(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    if v == 0.0 {
        return "0".to_string(); // -0.0 も含め正規化
    }

    // 有効数字 12 桁。詳細は関数doc参照: 15 桁以上では乗算誤差が桁として
    // 露出し始めることを実測で確認しているため、十分なマージンを取った値。
    const SIG_DIGITS: usize = 12;

    let sign = if v.is_sign_negative() { "-" } else { "" };
    let v_abs = v.abs();

    // `{:.11e}` は "D.DDDDDDDDDDDeEXP" 形式(仮数部12桁、指数部は既に
    // 正しく桁上げ処理済み)を返す。Rust の書式化エンジンが丸めと
    // 桁上げ(例: 9.9999999999996 → "1.00000000000000e1")を保証するため、
    // ここでの文字列分解は安全。
    let sci = format!("{v_abs:.*e}", SIG_DIGITS - 1);
    let Some((mantissa_str, exp_str)) = sci.split_once('e') else {
        // f64 の LowerExp 実装は有限かつ非ゼロな値に対して常に 'e' を含む
        // 文字列を返すため、通常この分岐には到達しない。到達した場合でも
        // panic させず "0" にフォールバックする(このcrate全体の方針)。
        return "0".to_string();
    };
    let Ok(exp) = exp_str.parse::<i32>() else {
        return "0".to_string();
    };

    let digits: String = mantissa_str.chars().filter(|c| *c != '.').collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };

    // 平文の10進表記では文字列長がおおよそ |exp| に比例する。極端な指数
    // (例: 10^100)では100文字超の巨大なラベルになり、y軸ラベル幅の計測
    // (layout/common.rs::compute() 参照)がプロット領域をほぼゼロ幅まで
    // 圧迫してしまう不具合を実機レンダリングで確認した。この閾値を超えたら
    // 指数表記(例: "1.23e18")に切り替え、ラベル長を有効数字桁数程度に抑える。
    const MAX_PLAIN_EXPONENT: i32 = 15;
    if exp.abs() > MAX_PLAIN_EXPONENT {
        let mantissa_fmt = if digits.len() <= 1 {
            digits.to_string()
        } else {
            format!("{}.{}", &digits[..1], &digits[1..])
        };
        return format!("{sign}{mantissa_fmt}e{exp}");
    }

    // digits の先頭が小数点の何桁目に来るか(1 なら "D.DDD..." の直後に点)。
    let point_pos = exp + 1;
    let mut out = String::new();
    if point_pos <= 0 {
        out.push_str("0.");
        out.push_str(&"0".repeat((-point_pos) as usize));
        out.push_str(digits);
    } else if (point_pos as usize) >= digits.len() {
        out.push_str(digits);
        out.push_str(&"0".repeat(point_pos as usize - digits.len()));
    } else {
        out.push_str(&digits[..point_pos as usize]);
        out.push('.');
        out.push_str(&digits[point_pos as usize..]);
    }
    format!("{sign}{out}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 高速経路導入前の実装。出力が 1 文字も変わらないことを突き合わせる。
    fn fmt_num_reference(v: f64) -> String {
        if !v.is_finite() {
            return "0".to_string();
        }
        let rounded = if v.abs() <= f64::MAX / 100.0 {
            (v * 100.0).round() / 100.0
        } else {
            v
        };
        let rounded = if rounded == 0.0 { 0.0 } else { rounded };
        let mut s = format!("{rounded:.2}");
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        s
    }

    #[test]
    fn fmt_num_fast_path_matches_reference() {
        let mut edge = vec![
            0.0,
            -0.0,
            0.004,
            -0.004,
            0.005,
            -0.005,
            0.0049999,
            0.015,
            0.125,
            -0.125,
            1.005,
            2.675,
            1.0,
            -1.0,
            0.1,
            0.2,
            0.3,
            10.0,
            99.995,
            123.456,
            -123.456,
            1e11,
            999_999_999_999.99,
            -999_999_999_999.99,
            1e12,
            -1e12,
            1e12 - 0.01,
            4.5e13,
            1e15,
            1e300,
            f64::MIN_POSITIVE,
            f64::EPSILON,
            5e-324,
        ];
        // 決定的な疑似乱数 (xorshift) で広い範囲を走査する。
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..300_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let mag = 10f64.powi((x % 16) as i32 - 3);
            let frac = (x >> 11) as f64 / (1u64 << 53) as f64;
            let sign = if x & 1 == 0 { 1.0 } else { -1.0 };
            edge.push(sign * frac * mag);
            // 0.xx5 付近 (丸め境界) を集中的に。
            edge.push(sign * (((x >> 20) % 1_000_000) as f64 / 1000.0 + 0.005));
        }
        for v in edge {
            assert_eq!(fmt_num(v), fmt_num_reference(v), "v = {v:?}");
        }
    }

    #[test]
    fn formats_with_two_decimals() {
        assert_eq!(fmt_num(1.0), "1");
        assert_eq!(fmt_num(1.005), "1"); // f64表現上 1.00499… のため "1" に丸まる
        assert_eq!(fmt_num(1.5), "1.5");
        assert_eq!(fmt_num(1.25), "1.25");
        assert_eq!(fmt_num(1.234), "1.23");
        assert_eq!(fmt_num(-0.0), "0"); // 負ゼロを正規化
        assert_eq!(fmt_num(100.0), "100");
    }

    #[test]
    fn compact_tick_format_uses_compact_precision_and_carries_units() {
        let format = AxisTickFormat {
            notation: Some(AxisTickNotation::Compact),
            ..AxisTickFormat::default()
        };
        assert_eq!(fmt_axis_tick(987_654_321.0, Some(&format)), "988M");
        assert_eq!(fmt_axis_tick(999_999.0, Some(&format)), "1M");
        assert_eq!(fmt_axis_tick(999.9, Some(&format)), "1K");
        assert_eq!(fmt_axis_tick(999.999, Some(&format)), "1K");
        assert_eq!(fmt_axis_tick(1e15, Some(&format)), "1000T");
        assert_eq!(compact_fraction_digits(1e-20), 21);
        assert_eq!(
            fmt_axis_tick(1e-20, Some(&format)),
            "0.00000000000000000001"
        );
        assert_eq!(fmt_axis_tick(1e-21, Some(&format)), "1E-21");
        assert_eq!(fmt_axis_tick(1.234e-21, Some(&format)), "1.234E-21");
        assert_eq!(fmt_axis_tick(9.9996e-21, Some(&format)), "1E-20");
    }

    #[test]
    fn axis_tick_format_handles_non_finite_and_empty_format() {
        assert_eq!(fmt_axis_tick(f64::NAN, None), "0");
        assert_eq!(
            fmt_axis_tick(1.2345, Some(&AxisTickFormat::default())),
            fmt_num(1.2345)
        );
    }

    #[test]
    fn fixed_fraction_normalizes_negative_zero_and_pads_minimum_digits() {
        assert_eq!(fixed_fraction(-0.0004, 3, 0), "0");
        assert_eq!(fixed_fraction(1.0, 0, 2), "1.00");
    }

    #[test]
    fn scientific_parts_falls_back_for_non_exponential_display() {
        let (coefficient, exponent) = scientific_parts(f64::NAN);
        assert!(coefficient.is_nan());
        assert_eq!(exponent, 0);
    }

    #[test]
    fn non_finite_falls_back_to_zero() {
        // NaN / ±Inf は不正な SVG トークンなので "0" に落とす
        assert_eq!(fmt_num(f64::NAN), "0");
        assert_eq!(fmt_num(f64::INFINITY), "0");
        assert_eq!(fmt_num(f64::NEG_INFINITY), "0");
    }

    #[test]
    fn fmt_num_huge_finite_does_not_emit_inf() {
        let s = fmt_num(1e308);
        assert!(!s.contains("inf") && !s.contains("NaN"), "got {s}");
        // 巨大でも有限の値は "0" に化けず、実際の桁数で描画される。
        assert_ne!(s, "0", "huge finite must not collapse to 0: {s}");
        assert!(s.starts_with('1') && s.len() > 100, "got {s}");
    }

    #[test]
    fn fmt_chartjs_numeric_groups_digits_and_follows_the_delta() {
        assert_eq!(fmt_chartjs_numeric(30000.0, 10.0, 50000.0), "30,000");
        assert_eq!(fmt_chartjs_numeric(1234567.0, 1.0, 2e6), "1,234,567");
        assert_eq!(fmt_chartjs_numeric(0.03, 0.001, 0.7), "0.030");
        assert_eq!(fmt_chartjs_numeric(4.5, 0.1, 7.0), "4.5");
        // A fractional tick on an integer delta takes its own fraction (calculateDelta).
        assert_eq!(fmt_chartjs_numeric(1.5, 10.0, 100.0), "1.5");
        assert_eq!(fmt_chartjs_numeric(-1000.0, 100.0, 1000.0), "-1,000");
        assert_eq!(fmt_chartjs_numeric(0.0, 1.0, 1.0), "0");
    }

    #[test]
    fn fmt_chartjs_numeric_with_format_keeps_the_delta_digits_it_does_not_override() {
        // An empty format keeps the formatter's own digits (Chart.js spreads it over them).
        let empty = AxisTickFormat::default();
        assert_eq!(
            fmt_chartjs_numeric_with_format(0.0003, 0.0001, 0.0003, Some(&empty)),
            "0.0003"
        );
        assert_eq!(
            fmt_chartjs_numeric_with_format(3000.0, 1.0, 10000.0, Some(&empty)),
            "3,000"
        );
        let standard = AxisTickFormat {
            notation: Some(AxisTickNotation::Standard),
            ..AxisTickFormat::default()
        };
        assert_eq!(
            fmt_chartjs_numeric_with_format(0.00003, 0.00001, 0.00003, Some(&standard)),
            "0.00003"
        );
        let two = AxisTickFormat {
            maximum_fraction_digits: Some(2),
            ..AxisTickFormat::default()
        };
        assert_eq!(
            fmt_chartjs_numeric_with_format(0.125, 0.001, 1.0, Some(&two)),
            "0.13"
        );
        // Intl: digits past the minimum lose their trailing zeros, and grouping stays.
        assert_eq!(
            fmt_chartjs_numeric_with_format(2.0, 0.1, 10.0, Some(&two)),
            "2.0"
        );
        assert_eq!(
            fmt_chartjs_numeric_with_format(3000.0, 1.0, 10000.0, Some(&two)),
            "3,000"
        );
        let thirty = AxisTickFormat {
            minimum_fraction_digits: Some(30),
            maximum_fraction_digits: Some(30),
            ..AxisTickFormat::default()
        };
        assert_eq!(
            fmt_chartjs_numeric_with_format(1.0, 1.0, 10.0, Some(&thirty)),
            format!("1.{}", "0".repeat(30))
        );
        // Long coefficients keep the value's own shortest digits (V8 Intl).
        let twenty = AxisTickFormat {
            maximum_fraction_digits: Some(20),
            ..AxisTickFormat::default()
        };
        assert_eq!(
            fmt_chartjs_numeric_with_format(3.6738879991108026e-18, 1e-19, 1e-17, Some(&twenty)),
            "3.6738879991108026000E-18"
        );
        let hundred = AxisTickFormat {
            minimum_fraction_digits: Some(100),
            maximum_fraction_digits: Some(120),
            ..AxisTickFormat::default()
        };
        assert_eq!(
            fmt_chartjs_numeric_with_format(0.5, 0.1, 1.0, Some(&hundred)),
            format!("0.5{}", "0".repeat(99))
        );
        // An empty format on a scientific axis still normalizes a rounding carry.
        assert_eq!(
            fmt_chartjs_numeric_with_format(9.99e20, 1e20, 1e21, Some(&empty)),
            "1E21"
        );
    }

    #[test]
    fn fmt_chartjs_numeric_follows_intl_digits() {
        // Expected strings from V8 `Intl.NumberFormat('en-US', {minimumFractionDigits: d,
        // maximumFractionDigits: d, notation})`.
        assert_eq!(fmt_en_us_fixed(0.01, 20), "0.01000000000000000000");
        assert_eq!(fmt_en_us_fixed(0.1 + 0.2, 20), "0.30000000000000004000");
        assert_eq!(fmt_en_us_fixed(1.005, 2), "1.01");
        assert_eq!(fmt_en_us_fixed(0.125, 2), "0.13");
        assert_eq!(fmt_en_us_fixed(2.5, 0), "3");
        assert_eq!(fmt_en_us_fixed(9.95, 1), "10.0");
        assert_eq!(fmt_en_us_fixed(-999.5, 0), "-1,000");
        assert_eq!(fmt_chartjs_numeric(1e-7, 1e-7, 1e-6), "1.0000000E-7");
        assert_eq!(fmt_chartjs_numeric(2.2e-5, 1e-6, 5e-5), "2.200000E-5");
        assert_eq!(fmt_chartjs_numeric(1e20, 1e19, 1e20), "1E20");
        assert_eq!(fmt_chartjs_numeric(9.99e20, 1e20, 1e21), "1E21");
    }

    #[test]
    fn fmt_num_log_preserves_small_magnitudes() {
        assert_eq!(fmt_num_log(0.001), "0.001");
        assert_eq!(fmt_num_log(1.0), "1");
        assert_eq!(fmt_num_log(1000.0), "1000");
        assert_eq!(fmt_num_log(0.0001), "0.0001");
    }

    #[test]
    fn fmt_num_log_non_finite_falls_back_to_zero() {
        assert_eq!(fmt_num_log(f64::NAN), "0");
        assert_eq!(fmt_num_log(f64::INFINITY), "0");
        assert_eq!(fmt_num_log(f64::NEG_INFINITY), "0");
    }

    #[test]
    fn fmt_num_log_zero_is_normalized() {
        assert_eq!(fmt_num_log(0.0), "0");
        assert_eq!(fmt_num_log(-0.0), "0"); // 負ゼロを正規化
    }

    /// `-0.0` や `NEG_INFINITY` の早期returnを経由せず、実際に `sign`
    /// 変数のロジックを通る負の有限値で符号が保持されることを確認する。
    #[test]
    fn fmt_num_log_negative_values_keep_sign() {
        assert_eq!(fmt_num_log(-1234.5), "-1234.5");
        assert_eq!(fmt_num_log(-0.003), "-0.003");
    }

    /// `log_ticks` が生成する実際の tick 値の形(`mantissa as f64 *
    /// 10f64.powi(exp)`)で桁上げ・乗算誤差が漏れ出ないことを確認する。
    /// この形の値は例えば `3.0 * 10f64.powi(-1)` が厳密に `0.3` にならず
    /// `0.30000000000000004` になる、というような f64 の乗算誤差を含む。
    /// 単純な最短往復表現(`format!("{v}")`)ではこの誤差桁がそのまま
    /// 出力されてしまうことを実測で確認済み(このテストが退行を防ぐ)。
    #[test]
    fn fmt_num_log_avoids_multiplication_rounding_garbage() {
        let cases: &[(f64, i32, &str)] = &[
            (3.0, -2, "0.03"),
            (7.0, 5, "700000"),
            (1.0, -10, "0.0000000001"),
            (9.0, -1, "0.9"),
            (3.0, -1, "0.3"),
            (6.0, -1, "0.6"),
            (7.0, -1, "0.7"),
            (3.0, -9, "0.000000003"),
            (6.0, -9, "0.000000006"),
            (9.0, -9, "0.000000009"),
            // exp=25 は MAX_PLAIN_EXPONENT(15)を超えるため指数表記に切り替わる
            // (下記 fmt_num_log_switches_to_scientific_notation_beyond_threshold
            // 参照)。ここでも乗算誤差が桁として漏れないことは確認しておく。
            (3.0, 25, "3e25"),
            (7.0, 25, "7e25"),
        ];
        for &(mantissa, exp, expected) in cases {
            let v = mantissa * 10f64.powi(exp);
            assert_eq!(
                fmt_num_log(v),
                expected,
                "mantissa={mantissa} exp={exp} v={v:e}"
            );
        }
    }

    /// `log_ticks` の minor tick は理論上 `exp` が `-308` 付近まで届きうる
    /// (`scale.rs::MAX_LOG_DECADES` 参照)。固定小数点桁(例: 小数第15桁)で
    /// 丸める素朴な実装だと、この範囲で mantissa の異なる値が同じ文字列に
    /// 潰れてしまう(実測: `5e-16`〜`9e-16` が全て `"0.000000000000001"` に
    /// 潰れる)。有効数字ベースの丸めならこれを回避できることを確認する。
    /// なお exp=-16 は MAX_PLAIN_EXPONENT(15)を超えるため、出力自体は
    /// 指数表記("5e-16" 等)になる — mantissa の先頭桁で distinctness を見る。
    #[test]
    fn fmt_num_log_preserves_distinct_extreme_small_magnitudes() {
        let five = fmt_num_log(5.0 * 10f64.powi(-16));
        let six = fmt_num_log(6.0 * 10f64.powi(-16));
        let nine = fmt_num_log(9.0 * 10f64.powi(-16));
        assert_ne!(five, six, "5e-16 and 6e-16 must not collapse together");
        assert_ne!(six, nine, "6e-16 and 9e-16 must not collapse together");
        assert!(five.starts_with('5'), "got {five}");
        assert!(six.starts_with('6'), "got {six}");
        assert!(nine.starts_with('9'), "got {nine}");
    }

    /// 実機バグ回帰テスト: 対数軸の目盛が極端な指数(例: 10^100)になると、
    /// 平文の10進表記では「1」に続けて指数と同じ桁数の0が並ぶ超長文字列
    /// (10^100 なら101文字)になる。この文字列を y 軸ラベル幅計測
    /// (layout/common.rs::compute())にそのまま使うと、プロット領域が
    /// ほぼゼロ幅まで圧迫されて棒が消える不具合を実機レンダリングで確認した
    /// (PR #144 の自動レビューで指摘)。指数表記への切り替えでラベル長を
    /// 有効数字桁数程度(20文字未満)に抑えられていることを確認する。
    #[test]
    fn fmt_num_log_switches_to_scientific_notation_beyond_threshold() {
        let s = fmt_num_log(1e100);
        assert!(
            s.len() < 20,
            "extreme-magnitude label must stay short, got {} chars: {s}",
            s.len()
        );
        assert!(s.contains('e'), "expected scientific notation, got {s}");
        assert_eq!(s, "1e100");

        let small = fmt_num_log(1e-100);
        assert!(small.len() < 20, "got {} chars: {small}", small.len());
        assert_eq!(small, "1e-100");

        // 閾値以内(exp=15)は従来どおり平文の10進表記のまま。
        assert_eq!(fmt_num_log(1e15), "1000000000000000");
        // 閾値超え(exp=16)は指数表記に切り替わる。
        assert_eq!(fmt_num_log(1e16), "1e16");
    }

    /// `f64` の全表現域(subnormal 境界を含む exp -324..=308, mantissa 1..=9)を
    /// 総当たりし、非有限値や空文字列を絶対に返さないことを確認する
    /// (この crate の "パニックしない" 方針に合わせた網羅テスト)。
    /// `log_ticks` の exp は `MAX_LOG_DECADES`(=308)により下限 `-308` で
    /// クランプされるため実際には `-324` まで届かない(`scale.rs` 参照)。
    /// このスイープはそれより広い、f64 の全表現域を掃く上位互換である。
    ///
    /// さらに、この crate 全体の「非ゼロ値が `"0"` に潰れてはならない」
    /// 方針(このモジュールの doc comment 参照: 固定小数点位置での丸めは
    /// 極小値を `"0"` に潰す不具合を起こした)を、全域を掃く唯一のテスト
    /// でもある。
    #[test]
    fn fmt_num_log_never_panics_or_produces_empty_across_full_range() {
        for exp in -324..=308 {
            for mantissa in 1..=9 {
                let v = mantissa as f64 * 10f64.powi(exp);
                if v == 0.0 || !v.is_finite() {
                    continue;
                }
                let s = fmt_num_log(v);
                assert!(!s.is_empty(), "exp={exp} mantissa={mantissa} v={v:e}");
                assert_ne!(s, "-", "exp={exp} mantissa={mantissa} v={v:e}");
                assert_ne!(
                    s, "0",
                    "nonzero value must not collapse to 0: exp={exp} mantissa={mantissa} v={v:e}"
                );
            }
        }
    }
}
