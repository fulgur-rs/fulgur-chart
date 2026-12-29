//! The colors Vega-Lite gives a color field when the spec names none.
//!
//! The range follows the type of the field and the mark (`config.range`): nominal values
//! take the categorical palette, ordinal values evenly spaced samples of `blues`, and
//! numbers a continuous ramp, `yellowgreenblue` on heatmaps and maps and `blues` elsewhere.

use crate::ir::{ChartKind, ChartSpec, Color, VegaColorRamp};
use crate::palette::VEGALITE_PALETTE;
use serde_json::Value;

const fn rgb(hex: u32) -> Color {
    Color {
        r: (hex >> 16) as u8,
        g: (hex >> 8) as u8,
        b: hex as u8,
        a: 1.0,
    }
}

/// Vega's `blues` scheme.
static BLUES: [Color; 11] = [
    rgb(0xcfe1f2),
    rgb(0xbed8ec),
    rgb(0xa8cee5),
    rgb(0x8fc1de),
    rgb(0x74b2d7),
    rgb(0x5ba3cf),
    rgb(0x4592c6),
    rgb(0x3181bd),
    rgb(0x206fb2),
    rgb(0x125ca4),
    rgb(0x0a4a90),
];

/// Vega's `yellowgreenblue` scheme.
static YELLOW_GREEN_BLUE: [Color; 11] = [
    rgb(0xeff9bd),
    rgb(0xdbf1b4),
    rgb(0xbde5b5),
    rgb(0x94d5b9),
    rgb(0x69c5be),
    rgb(0x45b4c2),
    rgb(0x2c9ec0),
    rgb(0x2182b8),
    rgb(0x2163aa),
    rgb(0x23479c),
    rgb(0x1c3185),
];

/// The default range of a color scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::frontend) struct ColorRange {
    scheme: Scheme,
    /// Whether `sort: "descending"` turns a continuous scale around.
    reversed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Scheme {
    /// `config.range.category`.
    #[default]
    Category,
    /// `config.range.ordinal`.
    Ordinal,
    /// `config.range.ramp`.
    Ramp,
    /// `config.range.heatmap`.
    Heatmap,
}

impl Scheme {
    fn continuous(mark: &str) -> Self {
        if matches!(mark, "rect" | "geoshape") {
            Self::Heatmap
        } else {
            Self::Ramp
        }
    }

    fn is_continuous(self) -> bool {
        matches!(self, Self::Ramp | Self::Heatmap)
    }
}

impl ColorRange {
    /// The range of `channel`, the color channel of a `mark`.
    pub(super) fn of(mark: &str, channel: &Value) -> Self {
        let binned = channel
            .get("bin")
            .is_some_and(|bin| !matches!(bin, Value::Null | Value::Bool(false)));
        let aggregated = channel.get("aggregate").is_some_and(|op| !op.is_null());
        let scheme = match channel.get("type").and_then(Value::as_str) {
            Some("ordinal") => Scheme::Ordinal,
            Some("quantitative") | None if binned => Scheme::Category,
            Some("quantitative") => Scheme::continuous(mark),
            None if aggregated => Scheme::continuous(mark),
            _ => Scheme::Category,
        };
        Self {
            scheme,
            reversed: channel.get("sort").and_then(Value::as_str) == Some("descending"),
        }
    }

    pub(super) fn is_continuous(self) -> bool {
        self.scheme.is_continuous()
    }

    /// The range of a scale that views with `ranges` share: that of the first view, turned
    /// around when any of them is. `None` when only some of the scales are continuous, which
    /// Vega-Lite does not share.
    pub(in crate::frontend) fn shared(ranges: &[Self]) -> Option<Self> {
        let first = ranges.first()?;
        let same_kind = |range: &Self| range.scheme.is_continuous() == first.scheme.is_continuous();
        ranges.iter().all(same_kind).then(|| Self {
            scheme: first.scheme,
            reversed: ranges.iter().any(|range| range.reversed),
        })
    }

    /// This range for a rect or a map whose colors turned out to be numbers.
    pub(super) fn for_numbers(self) -> Self {
        Self {
            scheme: if self.scheme.is_continuous() {
                self.scheme
            } else {
                Scheme::Heatmap
            },
            ..self
        }
    }

    /// The continuous scale over `domain`, for a field of numbers.
    pub(super) fn ramp(self, domain: (f64, f64)) -> Option<VegaColorRamp> {
        let mut colors = match self.scheme {
            Scheme::Category | Scheme::Ordinal => return None,
            Scheme::Ramp => BLUES.to_vec(),
            Scheme::Heatmap => YELLOW_GREEN_BLUE.to_vec(),
        };
        if self.reversed {
            colors.reverse();
        }
        Some(VegaColorRamp {
            min: domain.0,
            max: domain.1,
            colors,
        })
    }

    /// The colors of the discrete `values`, in the order of the scale's domain. A numeric
    /// scale spans `domain`, or the values themselves.
    pub(super) fn palette(self, values: &[String], domain: Option<(f64, f64)>) -> Vec<Color> {
        match self.scheme {
            Scheme::Category => VEGALITE_PALETTE.to_vec(),
            Scheme::Ordinal => {
                let spaces = values.len() as f64 + 1.0;
                (1..=values.len().max(1))
                    .map(|index| sample(&BLUES, index as f64 / spaces))
                    .collect()
            }
            Scheme::Ramp | Scheme::Heatmap => {
                let Some(ramp) = domain
                    .or_else(|| numeric_extent(values))
                    .and_then(|domain| self.ramp(domain))
                else {
                    return VEGALITE_PALETTE.to_vec();
                };
                values
                    .iter()
                    .map(|value| color_at(&ramp, value.parse().unwrap_or(f64::NAN)))
                    .collect()
            }
        }
    }

    /// Give the series (or slices, or groups) of a parsed chart their colors in this range.
    /// `shared` and `domain` are the domain of a scale shared with other views.
    pub(super) fn recolor(
        self,
        spec: &mut ChartSpec,
        shared: Option<&[String]>,
        domain: Option<(f64, f64)>,
    ) {
        if self.scheme == Scheme::Category {
            return;
        }
        let names: Vec<String> = match (&spec.kind, shared) {
            (_, Some(shared)) => shared.to_vec(),
            (ChartKind::Pie { .. }, None) => spec.categories.clone(),
            (ChartKind::VegaBoxPlot(data), None) => {
                crate::layout::vega_boxplot::color_legend_groups(data)
                    .into_iter()
                    .map(|(name, _)| name)
                    .collect()
            }
            _ => spec
                .series
                .iter()
                .map(|series| series.name.clone())
                .collect(),
        };
        let palette = self.palette(&names, domain);
        let mut colors = std::collections::HashMap::with_capacity(names.len());
        for (name, color) in names.iter().zip(palette) {
            colors.entry(name.as_str()).or_insert(color);
        }
        match &mut spec.kind {
            ChartKind::VegaBoxPlot(data) => {
                for group in &mut data.groups {
                    let label = group.color_label.as_deref();
                    if let Some(color) = label.and_then(|label| colors.get(label)) {
                        group.color = *color;
                    }
                }
                data.category_colors = data
                    .color_categories
                    .iter()
                    .map_while(|label| colors.get(label.as_str()).copied())
                    .collect();
            }
            ChartKind::Pie { .. } => {
                let fills: Vec<Color> = spec
                    .categories
                    .iter()
                    .filter_map(|category| colors.get(category.as_str()).copied())
                    .collect();
                if let Some(series) = spec.series.first_mut()
                    && fills.len() == spec.categories.len()
                {
                    series.fill = fills;
                }
            }
            _ => {
                for series in &mut spec.series {
                    if let Some(color) = colors.get(series.name.as_str()) {
                        series.fill = vec![*color];
                        series.stroke = vec![*color];
                    }
                }
            }
        }
        if let Some(domain) = domain.or_else(|| numeric_extent(&names)) {
            spec.legend_options.vega_color_ramp = self.ramp(domain);
        }
    }
}

pub(super) fn numeric_extent(values: &[String]) -> Option<(f64, f64)> {
    values
        .iter()
        .filter_map(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .map(|value| (value, value))
        .reduce(|(min, max), (value, _)| (min.min(value), max.max(value)))
}

/// The color of `value`; the middle of the ramp when its domain is a single value.
pub(super) fn color_at(ramp: &VegaColorRamp, value: f64) -> Color {
    let range = ramp.max - ramp.min;
    let position = if range == 0.0 {
        0.5
    } else {
        super::normalize_quantitative_value(value, ramp.min, ramp.max, range)
    };
    sample(&ramp.colors, position)
}

/// The color at `position` (0 to 1) of evenly spaced `colors`.
fn sample(colors: &[Color], position: f64) -> Color {
    let last = colors.len() - 1;
    let position = if position.is_nan() {
        0.0
    } else {
        position.clamp(0.0, 1.0) * last as f64
    };
    let index = (position.floor() as usize).min(last.saturating_sub(1));
    let (from, to) = (colors[index], colors[(index + 1).min(last)]);
    let t = position - index as f64;
    let mix =
        |from: u8, to: u8| (f64::from(from) + (f64::from(to) - f64::from(from)) * t).round() as u8;
    Color {
        r: mix(from.r, to.r),
        g: mix(from.g, to.g),
        b: mix(from.b, to.b),
        a: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn range(scheme: Scheme) -> ColorRange {
        ColorRange {
            scheme,
            reversed: false,
        }
    }

    #[test]
    fn the_range_follows_the_field_type_and_the_mark() {
        let of = |mark: &str, channel: Value| ColorRange::of(mark, &channel);
        assert_eq!(
            of("bar", json!({"type":"nominal"})),
            range(Scheme::Category)
        );
        assert_eq!(of("bar", json!({"type":"ordinal"})), range(Scheme::Ordinal));
        assert_eq!(
            of("bar", json!({"type":"quantitative"})),
            range(Scheme::Ramp)
        );
        assert_eq!(
            of("rect", json!({"type":"quantitative"})),
            range(Scheme::Heatmap)
        );
        assert_eq!(
            of("rect", json!({"aggregate":"mean"})),
            range(Scheme::Heatmap)
        );
        assert_eq!(of("point", json!({"field":"a"})), range(Scheme::Category));
    }

    #[test]
    fn ordinal_colors_leave_out_the_ends_of_the_scheme() {
        let values = ["a".to_string(), "b".to_string()];
        assert_eq!(
            range(Scheme::Ordinal).palette(&values, None),
            [rgb(0x86bcdc), rgb(0x3887c0)]
        );
    }

    #[test]
    fn a_shared_scale_takes_the_first_range_and_any_reversal() {
        let of = |mark: &str, channel: Value| ColorRange::of(mark, &channel);
        let shared = |ranges: &[ColorRange]| ColorRange::shared(ranges);
        let (nominal, ordinal) = (range(Scheme::Category), range(Scheme::Ordinal));
        assert_eq!(shared(&[nominal, ordinal]), Some(nominal));
        assert_eq!(shared(&[ordinal, nominal]), Some(ordinal));
        let up = of("bar", json!({"type":"quantitative"}));
        let down = of("circle", json!({"type":"quantitative","sort":"descending"}));
        assert_eq!(shared(&[up, down]), Some(down));
        assert_eq!(shared(&[up, ordinal]), None);
        assert_eq!(shared(&[]), None);
        let ramp = down.ramp((0.0, 1.0)).unwrap();
        assert_eq!(
            (color_at(&ramp, 0.0), color_at(&ramp, 1.0)),
            (BLUES[10], BLUES[0])
        );
    }

    #[test]
    fn numbers_interpolate_between_the_scheme_colors() {
        let ramp = range(Scheme::Heatmap).ramp((4.0, 31.0)).unwrap();
        assert_eq!(color_at(&ramp, 4.0), YELLOW_GREEN_BLUE[0]);
        assert_eq!(color_at(&ramp, 31.0), YELLOW_GREEN_BLUE[10]);
        assert_eq!(color_at(&ramp, 6.0), rgb(0xe0f3b6));
        let single = range(Scheme::Ramp).ramp((3.0, 3.0)).unwrap();
        assert_eq!(color_at(&single, 3.0), BLUES[5]);
        let wide = range(Scheme::Ramp).ramp((-f64::MAX, f64::MAX)).unwrap();
        assert_eq!(color_at(&wide, 0.0), BLUES[5]);
    }
}
