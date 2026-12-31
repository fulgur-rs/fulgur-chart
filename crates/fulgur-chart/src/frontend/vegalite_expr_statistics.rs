//! The functions of probability distributions in Vega's expressions, ported from
//! vega-statistics (Copyright (c) 2015-2023, University of Washington Interactive Data Lab,
//! BSD-3-Clause), whose approximations they repeat: `cumulativeNormal` is West's (2009) and
//! `quantileNormal` is Giles's (2010).

use std::f64::consts::SQRT_2;

/// `values`, the mean or lower end, and the deviation or upper end; `None` for a missing one.
pub(super) type Distribution = fn(f64, Option<f64>, Option<f64>) -> f64;

/// The function with this name.
pub(super) fn distribution(name: &str) -> Option<(&'static str, Distribution)> {
    Some(match name {
        "cumulativeNormal" => ("cumulativeNormal", cumulative_normal),
        "densityNormal" => ("densityNormal", density_normal),
        "quantileNormal" => ("quantileNormal", quantile_normal),
        "cumulativeLogNormal" => ("cumulativeLogNormal", |value, mean, deviation| {
            if value <= 0.0 {
                0.0
            } else {
                cumulative_normal(value.ln(), mean, deviation)
            }
        }),
        "densityLogNormal" => ("densityLogNormal", |value, mean, deviation| {
            if value <= 0.0 {
                0.0
            } else {
                density_normal_over(value.ln(), mean, deviation, value)
            }
        }),
        "quantileLogNormal" => ("quantileLogNormal", |share, mean, deviation| {
            quantile_normal(share, mean, deviation).exp()
        }),
        "cumulativeUniform" => ("cumulativeUniform", |value, low, high| {
            let (low, high) = ends(low, high);
            if value < low {
                0.0
            } else if value > high {
                1.0
            } else {
                (value - low) / (high - low)
            }
        }),
        "densityUniform" => ("densityUniform", |value, low, high| {
            let (low, high) = ends(low, high);
            if value >= low && value <= high {
                1.0 / (high - low)
            } else {
                0.0
            }
        }),
        "quantileUniform" => ("quantileUniform", |share, low, high| {
            let (low, high) = ends(low, high);
            if (0.0..=1.0).contains(&share) {
                low + share * (high - low)
            } else {
                f64::NAN
            }
        }),
        _ => return None,
    })
}

/// A single end is the upper one.
fn ends(low: Option<f64>, high: Option<f64>) -> (f64, f64) {
    match high {
        Some(high) => (low.unwrap_or(0.0), high),
        None => (0.0, low.unwrap_or(1.0)),
    }
}

/// `mean || 0`.
fn center(mean: Option<f64>) -> f64 {
    mean.filter(|mean| !mean.is_nan()).unwrap_or(0.0)
}

fn density_normal(value: f64, mean: Option<f64>, deviation: Option<f64>) -> f64 {
    density_normal_over(value, mean, deviation, 1.0)
}

/// The density divided by `divisor`, in one division: the density alone may be infinite.
fn density_normal_over(value: f64, mean: Option<f64>, deviation: Option<f64>, divisor: f64) -> f64 {
    let deviation = deviation.unwrap_or(1.0);
    let z = (value - center(mean)) / deviation;
    (-0.5 * z * z).exp() / (deviation * (2.0 * std::f64::consts::PI).sqrt() * divisor)
}

fn cumulative_normal(value: f64, mean: Option<f64>, deviation: Option<f64>) -> f64 {
    let z = (value - center(mean)) / deviation.unwrap_or(1.0);
    let size = z.abs();
    let upper = if size > 37.0 {
        0.0
    } else {
        let exp = (-size * size / 2.0).exp();
        if size < 7.07106781186547 {
            exp * polynomial(&NUMERATOR, size) / polynomial(&DENOMINATOR, size)
        } else {
            let mut sum = size + 0.65;
            for part in [4.0, 3.0, 2.0, 1.0] {
                sum = size + part / sum;
            }
            exp / sum / 2.506628274631
        }
    };
    if z > 0.0 { 1.0 - upper } else { upper }
}

fn quantile_normal(share: f64, mean: Option<f64>, deviation: Option<f64>) -> f64 {
    if !(0.0..=1.0).contains(&share) {
        return f64::NAN;
    }
    center(mean) + deviation.unwrap_or(1.0) * SQRT_2 * inverse_error(2.0 * share - 1.0)
}

fn inverse_error(x: f64) -> f64 {
    let w = -((1.0 - x) * (1.0 + x)).ln();
    let factor = if w < 6.25 {
        polynomial(&CENTRAL, w - 3.125)
    } else if w < 16.0 {
        polynomial(&OUTER, w.sqrt() - 3.25)
    } else if w.is_finite() {
        polynomial(&TAIL, w.sqrt() - 5.0)
    } else {
        f64::INFINITY
    };
    factor * x
}

/// Horner's rule from the highest power down.
fn polynomial(factors: &[f64], x: f64) -> f64 {
    factors.iter().fold(0.0, |sum, factor| factor + sum * x)
}

const NUMERATOR: [f64; 7] = [
    3.52624965998911e-02,
    0.700383064443688,
    6.37396220353165,
    33.912866078383,
    112.079291497871,
    221.213596169931,
    220.206867912376,
];
const DENOMINATOR: [f64; 8] = [
    8.83883476483184e-02,
    1.75566716318264,
    16.064177579207,
    86.7807322029461,
    296.564248779674,
    637.333633378831,
    793.826512519948,
    440.413735824752,
];
const CENTRAL: [f64; 23] = [
    -3.64441206401782e-21,
    -1.6850591381820166e-19,
    1.28584807152564e-18,
    1.1157877678025181e-17,
    -1.333171662854621e-16,
    2.0972767875968562e-17,
    6.637638134358324e-15,
    -4.054566272975207e-14,
    -8.151934197605472e-14,
    2.6335093153082323e-12,
    -1.2975133253453532e-11,
    -5.415412054294628e-11,
    1.0512122733215323e-09,
    -4.112633980346984e-09,
    -2.9070369957882005e-08,
    4.2347877827932404e-07,
    -1.3654692000834679e-06,
    -1.3882523362786469e-05,
    0.00018673420803405714,
    -0.000740702534166267,
    -0.006033670871430149,
    0.24015818242558962,
    1.6536545626831027,
];
const OUTER: [f64; 19] = [
    2.2137376921775787e-09,
    9.075656193888539e-08,
    -2.7517406297064545e-07,
    1.8239629214389228e-08,
    1.5027403968909828e-06,
    -4.013867526981546e-06,
    2.9234449089955446e-06,
    1.2475304481671779e-05,
    -4.7318229009055734e-05,
    6.828485145957318e-05,
    2.4031110387097894e-05,
    -0.0003550375203628475,
    0.0009532893797373805,
    -0.0016882755560235047,
    0.002491442096107851,
    -0.003751208507569241,
    0.005370914553590064,
    1.0052589676941592,
    3.0838856104922208,
];
const TAIL: [f64; 17] = [
    -2.7109920616438573e-11,
    -2.555641816996525e-10,
    1.5076572693500548e-09,
    -3.789465440126737e-09,
    7.61570120807834e-09,
    -1.496002662714924e-08,
    2.914795345090108e-08,
    -6.771199775845234e-08,
    2.2900482228026655e-07,
    -9.9298272942317e-07,
    4.526062597223154e-06,
    -1.968177810553167e-05,
    7.599527703001776e-05,
    -0.00021503011930044477,
    -0.00013871931833623122,
    1.0103004648645344,
    4.849906401408584,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// What vega-statistics 2.0 returns for `(0.3)`, `(0.999, 1, 2)`, `(8, 0.5)`, `(1e-9)`.
    #[test]
    fn distributions_match_vega() {
        let nan = f64::NAN;
        for (name, expected) in [
            (
                "cumulativeNormal",
                [
                    0.6179114221889526,
                    0.49980052886811066,
                    0.9999999999999681,
                    0.5000000003989423,
                ],
            ),
            (
                "densityNormal",
                [
                    0.38138781546052414,
                    0.1994711152668254,
                    2.43432053302901e-13,
                    0.3989422804014327,
                ],
            ),
            (
                "quantileNormal",
                [
                    -0.5244005127080409,
                    7.180464612335627,
                    nan,
                    -5.997807010584733,
                ],
            ),
            (
                "cumulativeLogNormal",
                [
                    0.11430004504915153,
                    0.30836144001916677,
                    0.94288259238697,
                    1.0684400279278444e-95,
                ],
            ),
            (
                "densityLogNormal",
                [
                    0.6442032573591996,
                    0.17616478146447587,
                    0.014325732738261304,
                    2.2192886882877187e-85,
                ],
            ),
            (
                "quantileLogNormal",
                [
                    0.5919101006095541,
                    1313.5183933451606,
                    nan,
                    0.0024841940187229627,
                ],
            ),
            ("cumulativeUniform", [0.3, 0.0, 1.0, 1e-9]),
            ("densityUniform", [1.0, 0.0, 0.0, 1.0]),
            ("quantileUniform", [0.3, 1.999, nan, 1e-9]),
        ] {
            let (_, function) = distribution(name).expect(name);
            let actual = [
                function(0.3, None, None),
                function(0.999, Some(1.0), Some(2.0)),
                function(8.0, Some(0.5), None),
                function(1e-9, None, None),
            ];
            for (actual, expected) in actual.into_iter().zip(expected) {
                let is_same = actual.is_nan() && expected.is_nan()
                    || (actual - expected).abs() <= expected.abs() * 1e-12;
                assert!(is_same, "{name}: {actual} {expected}");
            }
        }
    }
}
