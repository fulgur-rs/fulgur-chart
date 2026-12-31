//! Vega-Lite `encoding.<x|y>.scale` on position channels.
//!
//! The scale is taken out of the channel before the mark is parsed and applied to the
//! axis of the parsed chart. Views that share a scale merge the properties they set, see
//! [`merge`] and [`merge_bands`]. Other scale properties are rejected rather than silently
//! ignored.

use super::scale_config::ScaleConfig;
use crate::ir::{
    AxisSpec, BandKind, BandPadding, BarThickness, ChartKind, ChartSpec, TimeUnit, VegaBandConfig,
    VegaBandOptions, VegaBandSpec, VegaBase, VegaImplicitScale, VegaNice, VegaNumericType,
    VegaRuleShape, VegaScaleCurve, VegaScaleRange, VegaScaleSpec, VegaTimeNice, XPositions,
};
use crate::layout::vega_composition::{category_labels, remap_categories};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// Marks without x and y scales.
const OTHER_MARKS: &[&str] = &["arc", "geoshape"];

/// Scale properties accepted on a position channel.
const SUPPORTED_KEYS: &[&str] = &[
    "domain",
    "domainMin",
    "domainMax",
    "zero",
    "nice",
    "padding",
    "reverse",
    "type",
    "base",
    "exponent",
    "constant",
    "clamp",
    "range",
    "rangeMin",
    "rangeMax",
];

/// Scale properties of a temporal position channel.
const TIME_KEYS: &[&str] = &[
    "domain",
    "domainMin",
    "domainMax",
    "nice",
    "padding",
    "reverse",
    "type",
    // No date is a zero.
    "zero",
    "range",
    "rangeMin",
    "rangeMax",
];

/// Scale properties of a discrete position channel.
const BAND_KEYS: &[&str] = &[
    "domain",
    "type",
    "padding",
    "paddingInner",
    "paddingOuter",
    "align",
    "round",
    "reverse",
    "range",
    "rangeMin",
    "rangeMax",
];

/// Properties Vega-Lite ignores on a discrete position scale.
const IGNORED_BAND_KEYS: &[&str] = &[
    "base",
    "bins",
    "clamp",
    "constant",
    "domainMax",
    "domainMin",
    "exponent",
    "nice",
    "zero",
];

/// The largest `nice` tick count and `padding`.
const MAX_NICE_COUNT: f64 = 1000.0;
pub(super) const MAX_PADDING: f64 = 10_000.0;
/// The largest `base`, which has as many ticks between two of its powers, and the smallest,
/// which has as many powers.
const LOG_BASES: std::ops::RangeInclusive<f64> = 1.01..=100.0;
/// The `exponent`s whose curve still tells values apart.
const EXPONENTS: std::ops::RangeInclusive<f64> = 0.01..=100.0;
const CONSTANTS: std::ops::RangeInclusive<f64> = 1e-100..=1e100;

/// The x / y scales of a unit spec, removed from its channels.
#[derive(Debug, Default, PartialEq)]
pub(in crate::frontend) struct PositionScales {
    x: Option<PositionScale>,
    y: Option<PositionScale>,
    /// The channel whose values the mark stacks from zero.
    stacked: Option<&'static str>,
    /// Whether the mark is a bar or a cell.
    fills_bands: bool,
    config: ScaleConfig,
    x_defaults: ChannelDefaults,
    y_defaults: ChannelDefaults,
}

/// What a channel says about the scale that it has by default.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ChannelDefaults {
    given: bool,
    /// Whether the scale is continuous and runs backwards.
    descending: bool,
    /// Whether a bar or an area stands on zero whatever `config.scale.zero` says.
    keeps_zero: bool,
    /// The ends of the bins that `bin` cut the data into. A part of a facet may lack some.
    bins: Option<(f64, f64)>,
    /// The size of bins that came with the data.
    given_step: Option<f64>,
    /// Whether the channel only has the start of such bins.
    starts_of_bins: bool,
}

#[derive(Debug, PartialEq)]
enum PositionScale {
    Numeric(VegaScaleSpec),
    Time(VegaScaleSpec),
    Band(Box<VegaBandSpec>),
    /// The channel has no type: the parsed axis tells which scale it is.
    Untyped(Value),
}

impl PositionScale {
    fn parse(raw: Value, channel: &str, kind: Option<&str>) -> Result<Self, String> {
        match kind {
            Some("quantitative") => parse_position_scale(&raw, channel).map(Self::Numeric),
            Some("nominal" | "ordinal") => {
                parse_band_scale(&raw, channel).map(|band| Self::Band(Box::new(band)))
            }
            Some("temporal") => parse_time_scale(&raw, channel).map(Self::Time),
            _ if raw.is_object() => Ok(Self::Untyped(raw)),
            _ => Err(format!("encoding.{channel}.scale must be an object")),
        }
    }

    fn numeric(self, channel: &str) -> Result<VegaScaleSpec, String> {
        match self {
            Self::Numeric(scale) => Ok(scale),
            Self::Untyped(raw) => parse_position_scale(&raw, channel),
            _ => Err(no_scale(channel)),
        }
    }

    fn time(self, channel: &str) -> Result<VegaScaleSpec, String> {
        match self {
            Self::Time(scale) => Ok(scale),
            Self::Untyped(raw) => parse_time_scale(&raw, channel),
            _ => Err(no_scale(channel)),
        }
    }

    fn band(self, channel: &str) -> Result<VegaBandSpec, String> {
        match self {
            Self::Band(band) => Ok(*band),
            Self::Untyped(raw) => parse_band_scale(&raw, channel),
            _ => Err(no_scale(channel)),
        }
    }
}

impl PositionScales {
    /// What the x and y scales set if they are discrete, to size the view by. Scales that do
    /// not parse are reported by the parser of the view.
    pub(in crate::frontend) fn bands(&self) -> [Option<VegaBandSpec>; 2] {
        [(&self.x, "x"), (&self.y, "y")].map(|(scale, channel)| {
            let band = match scale {
                Some(PositionScale::Band(band)) => Some((**band).clone()),
                Some(PositionScale::Untyped(raw)) => parse_band_scale(raw, channel).ok(),
                _ => None,
            };
            configured(band, &self.config, channel)
        })
    }

    /// The same for the scales a unit spec still holds.
    pub(in crate::frontend) fn bands_of(
        value: &Value,
        config: &ScaleConfig,
    ) -> [Option<VegaBandSpec>; 2] {
        ["x", "y"].map(|channel| {
            let encoding = value.get("encoding").and_then(|all| all.get(channel));
            let scale = encoding.and_then(|channel| channel.get("scale"));
            let band = scale.and_then(|scale| parse_band_scale(scale, channel).ok());
            configured(band, config, channel)
        })
    }

    /// Take `encoding.x.scale` / `encoding.y.scale` out of a unit spec whose mark this
    /// module handles. Specs with other marks are left alone.
    ///
    /// With `data`, that of `value` is only a placeholder and `data` is read in its place.
    pub(in crate::frontend) fn take(
        value: &mut Value,
        data: Option<&Value>,
        config: &ScaleConfig,
    ) -> Result<Self, String> {
        let mut scales = Self::default();
        let Some(top) = value.as_object_mut() else {
            return Ok(scales);
        };
        if super::read_mark_name(top).is_none_or(|mark| OTHER_MARKS.contains(&mark)) {
            return Ok(scales);
        }
        scales.config = *config;
        let map = super::geo::take_map_view(top);
        scales.stacked = stacked_from_zero(top, data);
        let fills = matches!(super::read_mark_name(top), Some("bar" | "area"));
        let stands_on_zero = fills
            && scales.stacked != Some("y")
            && (super::read_mark_name(top) == Some("area")
                || top
                    .get("encoding")
                    .and_then(Value::as_object)
                    .and_then(|encoding| is_horizontal_bar(top, data, encoding))
                    == Some(false));
        // The other marks can stand on dates as on categories, in this order.
        let is_numeric = matches!(
            super::read_mark_name(top),
            Some("area" | "line" | "trail" | "text")
        );
        scales.fills_bands = matches!(super::read_mark_name(top), Some("bar" | "rect"));
        let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
            return Ok(scales);
        };
        for (name, slot, sides) in [
            ("x", &mut scales.x, &mut scales.x_defaults),
            ("y", &mut scales.y, &mut scales.y_defaults),
        ] {
            let end = encoding.get(&format!("{name}2"));
            let ranged = end.is_some_and(|end| !end.is_null());
            sides.bins = end
                .and_then(Value::as_object)
                .and_then(super::bin::derived_range)
                .map(|(extent, _)| extent);
            let Some(channel) = encoding.get_mut(name).and_then(Value::as_object_mut) else {
                continue;
            };
            sides.given = true;
            sides.given_step = super::bin::take_given_step(channel);
            sides.starts_of_bins = !ranged && channel.get("bin").is_some_and(|bin| bin == "binned");
            if sides.starts_of_bins && sides.given_step.is_some() && scales.fills_bands {
                return Err(format!(
                    "encoding.{name}.bin with binned: true needs encoding.{name}2 on bar and rect marks"
                ));
            }
            sides.keeps_zero = fills && !ranged;
            // Vega cannot sort the domain of a continuous scale, so Vega-Lite turns it.
            if is_continuous(channel)
                && let Some(sort @ ("ascending" | "descending")) =
                    channel.get("sort").and_then(Value::as_str)
            {
                sides.descending = sort == "descending";
                if is_numeric || channel.contains_key("aggregate") || channel.contains_key("bin") {
                    channel.remove("sort");
                }
            }
            let Some(raw) = channel.remove("scale") else {
                continue;
            };
            let kind = channel.get("type").and_then(Value::as_str);
            if raw.is_null() {
                if kind.is_some_and(|kind| kind != "quantitative") {
                    return Err(format!(
                        "encoding.{name}.scale null is only supported on quantitative channels"
                    ));
                }
                if name == "y" && stands_on_zero && !ranged {
                    // Vega-Lite draws these up to the bottom of the view.
                    return Err(
                        "encoding.y.scale null is not supported on bars and areas without a \
                         stack yet"
                            .into(),
                    );
                }
                *slot = Some(PositionScale::Numeric(VegaScaleSpec {
                    domain: Some((0.0, 1.0)),
                    domain_base: VegaBase::Zero,
                    nice: Some(VegaNice::Off),
                    range: Some(VegaScaleRange::Both(0.0, 1.0)),
                    pixels: true,
                    map,
                    ..Default::default()
                }));
                continue;
            }
            *slot = Some(PositionScale::parse(raw, name, kind)?);
        }
        Ok(scales)
    }

    /// The channels with `scale: null`, whose values are pixels.
    pub(in crate::frontend) fn pixels(&self) -> impl Iterator<Item = &'static str> {
        [("x", &self.x), ("y", &self.y)]
            .into_iter()
            .filter(
                |(_, scale)| matches!(scale, Some(PositionScale::Numeric(scale)) if scale.pixels),
            )
            .map(|(channel, _)| channel)
    }

    /// Forget the ends that Vega-Lite puts in place of those of the view on the sides (`x`
    /// and `y`) where categories take their places by a step.
    pub(in crate::frontend) fn drop_ends(&mut self, stepped: (bool, bool)) {
        for (scale, stepped) in [(&mut self.x, stepped.0), (&mut self.y, stepped.1)] {
            match scale {
                Some(PositionScale::Band(band)) if stepped => {
                    let options = &mut band.options;
                    if matches!(options.range, Some(VegaScaleRange::Ends(..))) {
                        options.range = None;
                    }
                }
                Some(PositionScale::Untyped(raw)) if stepped => drop_range_ends(raw),
                _ => {}
            }
        }
    }

    /// Apply the scales to the parsed chart's axes. In a `composed` view the categories get
    /// their places once the scales of all views are merged.
    pub(in crate::frontend) fn apply(
        self,
        spec: &mut ChartSpec,
        composed: bool,
        steps: (f64, f64),
        limits: &crate::guard::InputLimits,
    ) -> Result<(), String> {
        let numeric = super::axis_defaults::numeric_axes(spec);
        for (channel, scale, numeric, defaults) in [
            ("x", self.x, numeric.0, self.x_defaults),
            ("y", self.y, numeric.1, self.y_defaults),
        ] {
            let axis = position_axis(spec, channel);
            if let Some(vega) = axis.ticks.vega.as_mut() {
                vega.from_zero = numeric && self.stacked == Some(channel);
                vega.given_step = defaults.given_step;
                if numeric && defaults.starts_of_bins {
                    // Vega-Lite neither rounds the domain of bins nor extends it to zero.
                    vega.nice = false;
                    axis.begin_at_zero = false;
                }
                // Vega has ticks at the bins only, however far a scale reaches.
                if vega.binned && axis.ticks.step_size.is_some() && vega.bins.is_none() {
                    if let Some((low, high)) = defaults.bins {
                        (axis.min, axis.max) = (Some(low), Some(high));
                    }
                    vega.bins = axis.min.zip(axis.max);
                }
            }
            let bands = self.config.bands(channel);
            if !defaults.given {
                // Without a scale, bars leave out what is between two of them.
                if bands != VegaBandConfig::default() {
                    let options = VegaBandOptions {
                        default: position_axis(spec, channel).band_padding,
                        config: VegaBandConfig {
                            outer: None,
                            round: None,
                            reverse: None,
                            ..bands
                        },
                        ..Default::default()
                    };
                    let padding = options.resolve();
                    set_band_padding(spec, channel, padding);
                    if let ChartKind::VegaTick(data) = &mut spec.kind {
                        data.view_share = 1.0 - padding.inner;
                    }
                }
                continue;
            }
            let implicit = self.config.continuous(channel, defaults.descending);
            let continuous = numeric || is_temporal(spec, channel);
            if continuous && self.config.rejects_round() {
                return Err(format!(
                    "config.scale.round is not supported yet for the continuous scale of \
                     encoding.{channel}"
                ));
            }
            let own = scale.is_some();
            let scale = match scale {
                Some(scale) => scale,
                None if continuous
                    && (implicit != Default::default() || numeric && !self.config.zero())
                    || !continuous && bands != VegaBandConfig::default() =>
                {
                    PositionScale::Untyped(Value::Object(Map::new()))
                }
                None => continue,
            };
            if is_temporal(spec, channel) {
                let mut scale = scale.time(channel)?;
                scale.implicit = implicit;
                let bounded = scale.domain.is_some()
                    || scale.domain_min.is_some()
                    || scale.domain_max.is_some();
                if bounded && scale.clamps() {
                    return Err(format!(
                        "config.scale.clamp is not supported yet for the time scale of \
                         encoding.{channel}"
                    ));
                }
                set_time_scale(position_axis(spec, channel), scale, channel == "y")
                    .map_err(|error| format!("encoding.{channel}.scale {error}"))?;
                continue;
            }
            if !numeric {
                let Some(labels) = category_labels(spec, channel) else {
                    if own {
                        return Err(no_scale(channel));
                    }
                    continue;
                };
                let mut band = scale.band(channel)?;
                band.options.config = bands;
                if let Some(domain) = &band.domain {
                    let path = format!("encoding.{channel}.scale.domain");
                    crate::guard::validate_point_labels(&path, domain, limits)?;
                    if !composed {
                        check_domain(domain, &labels, channel)?;
                    }
                }
                band.options.default = position_axis(spec, channel).band_padding;
                if band.options.is_point() {
                    let fills = match &spec.kind {
                        ChartKind::VegaRect { .. } | ChartKind::VegaBoxPlot(_) => true,
                        // Between two points there is no band to fill.
                        ChartKind::VegaRule(rule) => {
                            self.fills_bands && !is_ranged_along(&rule.shape, channel)
                        }
                        _ => false,
                    };
                    let split = band.options.default == BandPadding::OFFSET;
                    if fills || split {
                        return Err(format!(
                            "encoding.{channel}.scale.type \"point\" is not supported for this mark"
                        ));
                    }
                    let step = if channel == "x" { steps.0 } else { steps.1 };
                    band.point_bar_size = Some((step - 2.0).max(0.0));
                }
                set_band(spec, channel, band);
                continue;
            }
            let mut scale = scale.numeric(channel)?;
            if !scale.pixels {
                scale.implicit = implicit;
            }
            let axis = position_axis(spec, channel);
            let Some(vega) = axis.ticks.vega else {
                if own {
                    return Err(no_scale(channel));
                }
                continue;
            };
            let zero = scale.zero.unwrap_or(match scale.domain {
                Some((first, last)) => first <= 0.0 && last >= 0.0,
                None => axis.begin_at_zero && (defaults.keeps_zero || self.config.zero()),
            });
            let bounded =
                scale.domain.is_some() || scale.domain_min.is_some() || scale.domain_max.is_some();
            // The bins of a binned channel take the place of its data.
            let bins = axis.min.zip(axis.max).filter(|_| scale.domain.is_none());
            let is_log = matches!(scale.curve(), VegaScaleCurve::Log { .. });
            if scale.curve() != VegaScaleCurve::Linear && (vega.binned || bins.is_some())
                || is_log && vega.given_step.is_some()
            {
                return Err(format!(
                    "encoding.{channel}.scale.type is not supported on a binned channel yet"
                ));
            }
            let pixels = scale.pixels;
            set_scale(axis, scale, zero, vega.nice && !bounded, channel == "y")
                .and_then(|()| bins.map_or(Ok(()), |bins| cover_bins(axis, bins)))
                .map_err(|error| format!("encoding.{channel}.scale {error}"))?;
            if let ChartKind::VegaRule(rule) = &mut spec.kind
                && pixels
                && channel == "y"
            {
                // Without a scale, Vega-Lite takes the bottom of the view for zero.
                for segment in &mut rule.segments {
                    for end in [&mut segment.y1, &mut segment.y2] {
                        if *end == crate::ir::VegaRulePosition::Baseline {
                            *end = crate::ir::VegaRulePosition::FullAxisEnd;
                        }
                    }
                }
            }
            // Views that share a scale are checked once it is merged.
            if !composed {
                let domains = super::super::vegalite_composition::parsed_leaf_domains(spec);
                check_log_domain(spec, &domains, channel)?;
            }
        }
        super::path::follow_axis(spec);
        Ok(())
    }
}

/// Values without a scale are pixels, and Vega-Lite draws no axis for them.
pub(in crate::frontend) fn hide_axes_of_pixels(view: &mut Value) {
    let Some(encoding) = view.get_mut("encoding").and_then(Value::as_object_mut) else {
        return;
    };
    for name in ["x", "y"] {
        if let Some(channel) = encoding.get_mut(name).and_then(Value::as_object_mut)
            && channel.get("scale").is_some_and(Value::is_null)
        {
            channel.insert("axis".into(), Value::Null);
        }
    }
}

/// Remove `rangeMin` and `rangeMax`, unless they are invalid.
pub(in crate::frontend) fn drop_range_ends(scale: &mut Value) {
    if let Some(scale) = scale.as_object_mut() {
        for key in ["rangeMin", "rangeMax"] {
            if scale.get(key).is_some_and(Value::is_number) {
                scale.remove(key);
            }
        }
    }
}

/// `band` with the defaults of the spec, if it has any.
fn configured(
    band: Option<VegaBandSpec>,
    config: &ScaleConfig,
    channel: &str,
) -> Option<VegaBandSpec> {
    let config = config.bands(channel);
    if config == VegaBandConfig::default() {
        return band;
    }
    let mut band = band.unwrap_or_default();
    band.options.config = config;
    Some(band)
}

/// Whether a channel has a continuous scale, by its definition.
fn is_continuous(channel: &Map<String, Value>) -> bool {
    match channel.get("type").and_then(Value::as_str) {
        Some(kind) => matches!(kind, "quantitative" | "temporal"),
        None => ["aggregate", "bin", "timeUnit"].iter().any(|key| {
            let value = channel.get(*key);
            value.is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
        }),
    }
}

/// A log scale has no place for zero, nor for numbers of both signs. Vega draws nothing
/// sensible then.
pub(in crate::frontend) fn check_log_domain(
    spec: &ChartSpec,
    domains: &crate::ir::VegaLeafScaleDomains,
    channel: &str,
) -> Result<(), String> {
    let axis = if channel == "x" {
        &spec.x_axis
    } else {
        &spec.y_axis
    };
    let Some(vega) = axis.ticks.vega else {
        return Ok(());
    };
    if !matches!(vega.curve, VegaScaleCurve::Log { .. }) {
        return Ok(());
    }
    if clamps_to(vega.clamp, axis.min, axis.max) {
        return Ok(());
    }
    if vega.from_zero {
        return Err(format!(
            "encoding.{channel}.scale.type \"log\" has no zero for the marks to stack from: \
             set encoding.{channel}.stack to null"
        ));
    }
    let domain = if channel == "x" {
        &domains.x
    } else {
        &domains.y
    };
    check_log_ends(domain.as_ref(), axis.min, axis.max)
        .map_err(|error| format!("encoding.{channel}.{error}"))
}

/// Whether a log scale takes any number, as it has a domain of its own and clamps to it.
fn clamps_to(clamp: bool, min: Option<f64>, max: Option<f64>) -> bool {
    clamp && matches!((min, max), (Some(min), Some(max)) if min * max.signum() > 0.0)
}

fn check_log_ends(
    data: Option<&crate::ir::VegaScaleDomain>,
    min: Option<f64>,
    max: Option<f64>,
) -> Result<(), String> {
    let data = match data {
        Some(crate::ir::VegaScaleDomain::Numeric { min, max }) => [Some(*min), Some(*max)],
        _ => [None, None],
    };
    let mut ends = data.into_iter().chain([min, max]).flatten();
    let Some(first) = ends.next() else {
        return Ok(());
    };
    if first == 0.0 || ends.any(|end| end * first.signum() <= 0.0) {
        return Err(
            "scale.type \"log\" needs a domain and data above zero: filter the data, or set \
             both a domain and clamp"
                .to_owned(),
        );
    }
    Ok(())
}

fn is_horizontal_bar(
    top: &Map<String, Value>,
    data: Option<&Value>,
    encoding: &Map<String, Value>,
) -> Option<bool> {
    let records = data
        .or_else(|| top.get("data"))
        .and_then(|data| data.get("values"))
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(Value::as_object);
    let has = |channel: &str, key: &str| {
        let value = encoding.get(channel).and_then(|channel| channel.get(key));
        value.is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
    };
    if let Some(across) = super::time_bars::across(top) {
        return Some(across == "y");
    }
    let oriented = top
        .get("mark")
        .and_then(|mark| mark.get("orient"))
        .is_some();
    if !oriented && has("y", "bin") && !has("x", "bin") {
        return Some(has("x", "field") || has("x", "aggregate"));
    }
    // The bar parser reports an invalid `orient`.
    super::bar_is_horizontal(top.get("mark"), encoding, records).ok()
}

/// The channel that a bar or area stacks along, as in Vega-Lite's `stack`: by default even
/// marks without a series, unless they are aggregated.
///
/// `data` is that of the view where `top` only has a placeholder.
pub(super) fn stacked_from_zero(
    top: &Map<String, Value>,
    data: Option<&Value>,
) -> Option<&'static str> {
    let mark = super::read_mark_name(top)?;
    let encoding = top.get("encoding")?.as_object()?;
    let set = |channel: &str, key: &str| {
        let value = encoding.get(channel)?.get(key)?;
        (!value.is_null()).then_some(value)
    };
    let horizontal = match mark {
        "bar" => is_horizontal_bar(top, data, encoding)?,
        "area" => false,
        _ => return None,
    };
    let (channel, dimension, offset) = if horizontal {
        ("x", "y", "yOffset")
    } else {
        ("y", "x", "xOffset")
    };
    let given = |name: &str| encoding.get(name).is_some_and(|channel| !channel.is_null());
    // Bins have an `x2` or `y2` of their own.
    let binned = |name: &str| {
        set(name, "bin").is_some_and(|bin| *bin != Value::Bool(false))
            || super::time_bars::covers_units(encoding, name)
    };
    if given("y2") && !binned("y") || mark != "area" && given("x2") && !binned("x") {
        return None;
    }
    if let Some(stack) = encoding.get(channel)?.get("stack")
        && matches!(stack, Value::Null | Value::Bool(false))
    {
        return None;
    }
    let aggregated = encoding.keys().any(|name| set(name, "aggregate").is_some());
    let series = encoding.keys().any(|name| {
        !matches!(
            name.as_str(),
            "x" | "x2" | "y" | "y2" | "xOffset" | "yOffset" | "tooltip"
        ) && set(name, "aggregate").is_none()
            && set(name, "field").is_some_and(|field| {
                // Vega-Lite groups the stacks by these, but not by a constant.
                !field.as_str().is_some_and(super::fields::is_constant)
                    && Some(field) != set(dimension, "field")
                    && Some(field) != set(offset, "field")
            })
    });
    (series || !aggregated).then_some(channel)
}

const EMPTY_DOMAIN: &str = "domain minimum must be below its maximum, at a finite distance";

fn no_scale(channel: &str) -> String {
    format!("encoding.{channel}.scale is not supported on this position channel yet")
}

fn position_axis<'a>(spec: &'a mut ChartSpec, channel: &str) -> &'a mut AxisSpec {
    if channel == "x" {
        &mut spec.x_axis
    } else {
        &mut spec.y_axis
    }
}

/// Whether the `channel` axis is a time scale.
pub(in crate::frontend) fn is_temporal(spec: &ChartSpec, channel: &str) -> bool {
    let (axis, positions) = if channel == "x" {
        (&spec.x_axis, &spec.x_positions)
    } else {
        (&spec.y_axis, &spec.y_positions)
    };
    axis.time.is_some() || matches!(positions, XPositions::Temporal { .. })
}

/// Set a time scale. Its layout pads and rounds the domain.
pub(in crate::frontend) fn set_time_scale(
    axis: &mut AxisSpec,
    mut scale: VegaScaleSpec,
    vertical: bool,
) -> Result<(), String> {
    let flipped = set_bounds(axis, &scale, false)?;
    axis.ticks.reverse = scale.reverses() != flipped;
    scale.descending = flipped;
    if let Some(vega) = axis.ticks.vega.as_mut() {
        vega.range = scale.placed(vertical);
    }
    check_padded_range(&scale)?;
    axis.ticks.vega_scale = Some(Box::new(scale));
    Ok(())
}

/// Vega turns the domain around when the padding takes more than the whole range.
fn check_padded_range(scale: &VegaScaleSpec) -> Result<(), String> {
    let padding = scale.padding().unwrap_or(0.0);
    match scale.range {
        Some(VegaScaleRange::Both(first, last) | VegaScaleRange::Ends(Some(first), Some(last)))
            if padding > 0.0 && (last - first).abs() <= 2.0 * padding =>
        {
            Err(format!(
                "range must be longer than the padding of {padding} pixels at both ends"
            ))
        }
        _ => Ok(()),
    }
}

/// Set the ends that a scale fixes, and return whether its domain runs downwards.
fn set_bounds(axis: &mut AxisSpec, scale: &VegaScaleSpec, zero: bool) -> Result<bool, String> {
    (axis.min, axis.max) = (scale.domain_min, scale.domain_max);
    let mut flipped = false;
    if let Some((mut first, mut last)) = scale.domain {
        // Vega's order: zero, then the bounds.
        if zero {
            first = first.min(0.0);
            last = last.max(0.0);
        }
        first = scale.domain_min.unwrap_or(first);
        last = scale.domain_max.unwrap_or(last);
        flipped = first > last;
        (axis.min, axis.max) = (Some(first.min(last)), Some(first.max(last)));
    }
    if let (Some(min), Some(max)) = (axis.min, axis.max)
        && !(min < max && (max - min).is_finite())
    {
        return Err(EMPTY_DOMAIN.into());
    }
    Ok(flipped)
}

/// Put the categories of a single view in the order of their `domain`.
pub(in crate::frontend) fn order_categories(
    spec: &mut ChartSpec,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    for channel in ["x", "y"] {
        let band = position_axis(spec, channel).ticks.vega_band.as_deref();
        if let Some(domain) = band.and_then(|band| band.domain.clone()) {
            check_grid(spec, channel, domain.len(), limits)?;
            remap_categories(spec, channel, &domain);
        }
    }
    Ok(())
}

/// A heatmap has a cell for every pair of categories: check them before they are made.
fn check_grid(
    spec: &ChartSpec,
    channel: &str,
    count: usize,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    let ChartKind::VegaRect {
        x_labels, y_labels, ..
    } = &spec.kind
    else {
        return Ok(());
    };
    let other = if channel == "x" { y_labels } else { x_labels };
    let limit = limits.max_categorical_primitives;
    if count.saturating_mul(other.len()) > limit {
        return Err(format!(
            "encoding.{channel}.scale.domain makes {count} × {} cells, exceeding max_categorical_primitives ({limit})",
            other.len()
        ));
    }
    Ok(())
}

/// Vega draws the marks of a category that is not in the domain at the edge of the view,
/// over others. Report them instead.
pub(in crate::frontend) fn check_domain(
    domain: &[String],
    labels: &[String],
    channel: &str,
) -> Result<(), String> {
    let known: HashSet<&str> = domain.iter().map(String::as_str).collect();
    match labels.iter().find(|label| !known.contains(label.as_str())) {
        None => Ok(()),
        Some(label) => Err(format!(
            "encoding.{channel}.scale.domain has no {}, which the data hold: filter the data",
            crate::temporal::bounded_error_fragment(label)
        )),
    }
}

/// Set a discrete scale, except for its domain.
pub(in crate::frontend) fn set_band(spec: &mut ChartSpec, channel: &str, band: VegaBandSpec) {
    let padding = band.options.resolve();
    let size = band
        .options
        .is_point()
        .then_some(band.point_bar_size)
        .flatten();
    let own = position_axis(spec, channel).ticks.vega_band.take();
    let own_size = own
        .and_then(|own| own.point_bar_size)
        .map(BarThickness::Pixels);
    position_axis(spec, channel).ticks.vega_band = Some(Box::new(band));
    set_band_padding(spec, channel, padding);
    if !fills_bands_along(spec, channel) {
        return;
    }
    // A bar with a size of its own keeps it.
    for geometry in spec
        .series
        .iter_mut()
        .filter_map(|series| series.bar_geometry.as_mut())
    {
        if geometry.bar_thickness.is_none() || geometry.bar_thickness == own_size {
            geometry.bar_thickness = size.map(BarThickness::Pixels);
        }
    }
}

/// Whether rectangles reach from one field to another along the axis.
fn is_ranged_along(shape: &VegaRuleShape, channel: &str) -> bool {
    match shape {
        VegaRuleShape::Rect {
            x_ranged, y_ranged, ..
        } => {
            if channel == "x" {
                *x_ranged
            } else {
                *y_ranged
            }
        }
        VegaRuleShape::Line => false,
    }
}

/// Whether the chart draws bars along `channel`.
fn fills_bands_along(spec: &ChartSpec, channel: &str) -> bool {
    matches!(spec.kind, ChartKind::Bar { horizontal, .. } if horizontal == (channel == "y"))
}

/// Pad the bands of an axis, and make the bars along it as wide as a band.
pub(in crate::frontend) fn set_band_padding(
    spec: &mut ChartSpec,
    channel: &str,
    padding: BandPadding,
) {
    position_axis(spec, channel).band_padding = padding;
    if !fills_bands_along(spec, channel) {
        return;
    }
    let bars = spec.series.iter_mut();
    for geometry in bars.filter_map(|series| series.bar_geometry.as_mut()) {
        geometry.category_percentage = Some(1.0 - padding.inner);
    }
}

/// Merge what views set on the discrete scale they share: the first value of each option
/// wins, and one band makes a band scale. The first view decides the default padding.
pub(in crate::frontend) fn merge_bands(
    first: &VegaBandOptions,
    second: &VegaBandOptions,
) -> VegaBandOptions {
    VegaBandOptions {
        config: first.config,
        default: match (first.default, second.default) {
            // A band scale without the paddings of one.
            (BandPadding::POINT, second) if second != BandPadding::POINT => BandPadding::default(),
            (first, _) => first,
        },
        kind: match (first.kind, second.kind) {
            (Some(BandKind::Point), Some(BandKind::Band)) => second.kind,
            (kind, second) => kind.or(second),
        },
        padding: first.padding.or(second.padding),
        padding_inner: first.padding_inner.or(second.padding_inner),
        padding_outer: first.padding_outer.or(second.padding_outer),
        align: first.align.or(second.align),
        round: first.round.or(second.round),
        reverse: first.reverse.or(second.reverse),
        range: first.range.or(second.range),
    }
}

/// Merge what a view and a later one set on the scale they share, as Vega-Lite does: the
/// first value wins, and a scale covers all explicit domains.
pub(in crate::frontend) fn merge(first: &VegaScaleSpec, second: &VegaScaleSpec) -> VegaScaleSpec {
    VegaScaleSpec {
        domain: match (first.domain, second.domain) {
            (Some(a), Some(b)) if a != b => Some((
                a.0.min(a.1).min(b.0).min(b.1),
                a.0.max(a.1).max(b.0).max(b.1),
            )),
            (a, b) => a.or(b),
        },
        // One domain with zero is enough, even if a bound cuts it off.
        domain_base: match (first.domain, second.domain) {
            (Some(_), Some(_)) if second.domain_base == VegaBase::Zero => VegaBase::Zero,
            (None, _) => second.domain_base,
            _ => first.domain_base,
        },
        domain_min: first.domain_min.or(second.domain_min),
        domain_max: first.domain_max.or(second.domain_max),
        zero: first.zero.or(second.zero),
        nice: first.nice.or(second.nice),
        padding: first.padding.or(second.padding),
        reverse: first.reverse.or(second.reverse),
        time_nice: first.time_nice.or(second.time_nice),
        utc: first.utc.or(second.utc),
        descending: false,
        // Any other type goes before a linear one.
        numeric_type: match (first.numeric_type, second.numeric_type) {
            (Some(VegaNumericType::Linear), Some(second)) => Some(second),
            (first, second) => first.or(second),
        },
        base: first.base.or(second.base),
        exponent: first.exponent.or(second.exponent),
        constant: first.constant.or(second.constant),
        clamp: first.clamp.or(second.clamp),
        range: first.range.or(second.range),
        pixels: first.pixels,
        map: first.map,
        implicit: VegaImplicitScale {
            padding: first.implicit.padding.or(second.implicit.padding),
            clamp: first.implicit.clamp.or(second.implicit.clamp),
            reverse: first.implicit.reverse.or(second.implicit.reverse),
        },
    }
}

/// Extend the domain to all bins, except where the scale sets a bound.
fn cover_bins(axis: &mut AxisSpec, bins: (f64, f64)) -> Result<(), String> {
    let (mut min, mut max) = bins;
    if axis.begin_at_zero {
        (min, max) = (min.min(0.0), max.max(0.0));
    }
    let (min, max) = (axis.min.unwrap_or(min), axis.max.unwrap_or(max));
    if !(min < max && (max - min).is_finite()) {
        return Err(EMPTY_DOMAIN.into());
    }
    (axis.min, axis.max) = (Some(min), Some(max));
    Ok(())
}

/// Check the parameter of a scale's type. Those of other types mean nothing.
fn check_curve(curve: VegaScaleCurve) -> Result<(), String> {
    let (key, value, allowed) = match curve {
        VegaScaleCurve::Linear => return Ok(()),
        VegaScaleCurve::Log { base, .. } => ("base", base, LOG_BASES),
        VegaScaleCurve::Pow(exponent) => ("exponent", exponent, EXPONENTS),
        VegaScaleCurve::Symlog(constant) => ("constant", constant, CONSTANTS),
    };
    if allowed.contains(&value) {
        return Ok(());
    }
    Err(format!(
        "{key} must be from {} to {}",
        crate::d3format::js_to_string(*allowed.start()),
        crate::d3format::js_to_string(*allowed.end())
    ))
}

/// Set a numeric scale. `zero` and `nice` stand for the defaults where the scale says
/// nothing, and for a shared scale they are the merged defaults.
pub(in crate::frontend) fn set_scale(
    axis: &mut AxisSpec,
    mut scale: VegaScaleSpec,
    zero: bool,
    nice: bool,
    vertical: bool,
) -> Result<(), String> {
    let curve = scale.curve();
    check_curve(curve)?;
    let logarithmic = matches!(curve, VegaScaleCurve::Log { .. });
    let zero = !logarithmic && scale.zero.unwrap_or(zero);
    axis.begin_at_zero = zero;
    let flipped = set_bounds(axis, &scale, zero)?;
    axis.ticks.reverse = scale.reverses() != flipped;
    scale.descending = flipped;
    if let Some(vega) = axis.ticks.vega.as_mut() {
        // Vega-Lite's `domainHasZero`.
        vega.base = match scale.domain {
            _ if zero => VegaBase::Zero,
            _ if logarithmic && flipped => VegaBase::Upper,
            _ if logarithmic => VegaBase::Lower,
            None => VegaBase::ZeroOrLower,
            Some(_) if flipped && scale.domain_base == VegaBase::Lower => VegaBase::Upper,
            Some(_) => scale.domain_base,
        };
        (vega.nice, vega.nice_count) = match scale.nice {
            None => (nice, None),
            Some(VegaNice::Off) => (false, None),
            Some(VegaNice::Count(count)) => (true, Some(count)),
        };
        vega.padding = scale.padding().unwrap_or(0.0);
        vega.curve = curve;
        vega.clamp = scale.clamps();
        vega.range = scale.placed(vertical);
    }
    check_padded_range(&scale)?;
    axis.ticks.vega_scale = Some(Box::new(scale));
    Ok(())
}

/// The farthest that a `range` may reach.
const MAX_RANGE: f64 = 100_000.0;

/// `range`, or `rangeMin` and `rangeMax` where there is none.
fn parse_range(
    scale: &Map<String, Value>,
    channel: &str,
    path: &str,
) -> Result<Option<VegaScaleRange>, String> {
    let end = |key: &str| match finite(scale, key, path)? {
        Some(end) if end.abs() > MAX_RANGE => Err(format!(
            "{path}.{key} must be from -{MAX_RANGE} to {MAX_RANGE}"
        )),
        end => Ok(end),
    };
    let side = if channel == "x" { "width" } else { "height" };
    match scale.get("range") {
        None | Some(Value::Null) => {
            let (min, max) = (end("rangeMin")?, end("rangeMax")?);
            Ok((min.is_some() || max.is_some()).then_some(VegaScaleRange::Ends(min, max)))
        }
        Some(Value::String(name)) if name == side => Ok(Some(VegaScaleRange::Side)),
        Some(Value::Array(ends)) => match ends[..] {
            [Value::Number(ref first), Value::Number(ref last)] => {
                let ends = (first.as_f64(), last.as_f64());
                match ends {
                    (Some(first), Some(last)) if first.abs().max(last.abs()) <= MAX_RANGE => {
                        Ok(Some(VegaScaleRange::Both(first, last)))
                    }
                    _ => Err(format!(
                        "{path}.range must hold numbers from -{MAX_RANGE} to {MAX_RANGE}"
                    )),
                }
            }
            _ => Err(format!("{path}.range must be two numbers of pixels")),
        },
        Some(_) => Err(format!(
            "{path}.range is only supported as two numbers of pixels"
        )),
    }
}

fn parse_position_scale(raw: &Value, channel: &str) -> Result<VegaScaleSpec, String> {
    let path = format!("encoding.{channel}.scale");
    let Value::Object(scale) = raw else {
        return Err(format!("{path} must be an object"));
    };
    for key in scale.keys() {
        if !SUPPORTED_KEYS.contains(&key.as_str()) {
            return Err(format!(
                "{path}.{} is not supported yet",
                crate::temporal::bounded_error_fragment(key)
            ));
        }
    }
    let read = |key: &str| scale.get(key).filter(|value| !value.is_null());
    let number = |key: &str| finite(scale, key, &path);
    let boolean = |key: &str| {
        read(key)
            .map(|value| {
                value
                    .as_bool()
                    .ok_or_else(|| format!("{path}.{key} must be a boolean"))
            })
            .transpose()
    };
    let domain = match read("domain") {
        None => None,
        Some(Value::Array(bounds)) => {
            let bounds: Vec<f64> = bounds
                .iter()
                .filter_map(|bound| bound.as_f64().filter(|value| value.is_finite()))
                .take(bounds.len().min(3))
                .collect();
            match bounds[..] {
                [first, last] if scale["domain"].as_array().map(Vec::len) == Some(2) => {
                    Some((first, last))
                }
                _ => return Err(format!("{path}.domain must be two finite numbers")),
            }
        }
        Some(Value::String(_)) => {
            return Err(format!(
                "{path}.domain \"unaggregated\" is not supported yet"
            ));
        }
        Some(_) => return Err(format!("{path}.domain must be an array of two numbers")),
    };
    let nice = match read("nice") {
        None => None,
        Some(Value::Bool(true)) => Some(VegaNice::Count(10.0)),
        Some(Value::Bool(false)) => Some(VegaNice::Off),
        Some(Value::Number(count)) => match count.as_f64() {
            // Vega reads 0 as false.
            Some(0.0) => Some(VegaNice::Off),
            Some(count) if (0.0..=MAX_NICE_COUNT).contains(&count) => Some(VegaNice::Count(count)),
            _ => {
                return Err(format!(
                    "{path}.nice must be a number of ticks from 0 to {MAX_NICE_COUNT}"
                ));
            }
        },
        Some(_) => {
            return Err(format!(
                "{path}.nice must be a boolean or a number of ticks"
            ));
        }
    };
    let padding = number("padding")?;
    if padding.is_some_and(|padding| !(0.0..=MAX_PADDING).contains(&padding)) {
        return Err(format!("{path}.padding must be from 0 to {MAX_PADDING}"));
    }
    let numeric_type = match read("type") {
        None => None,
        Some(Value::String(kind)) => Some(match kind.as_str() {
            "linear" => VegaNumericType::Linear,
            "log" => VegaNumericType::Log,
            "pow" => VegaNumericType::Pow,
            "sqrt" => VegaNumericType::Sqrt,
            "symlog" => VegaNumericType::Symlog,
            _ => {
                return Err(format!(
                    "{path}.type {} is not supported yet",
                    crate::temporal::bounded_error_fragment(kind)
                ));
            }
        }),
        Some(_) => return Err(format!("{path}.type must be a string")),
    };
    Ok(VegaScaleSpec {
        domain,
        domain_base: match domain {
            Some((first, last)) if first <= 0.0 && last >= 0.0 => VegaBase::Zero,
            Some(_) => VegaBase::Lower,
            None => VegaBase::default(),
        },
        domain_min: number("domainMin")?,
        domain_max: number("domainMax")?,
        zero: boolean("zero")?,
        nice,
        padding,
        reverse: boolean("reverse")?,
        numeric_type,
        base: number("base")?,
        exponent: number("exponent")?,
        constant: number("constant")?,
        clamp: boolean("clamp")?,
        range: parse_range(scale, channel, &path)?,
        ..Default::default()
    })
}

fn parse_time_scale(raw: &Value, channel: &str) -> Result<VegaScaleSpec, String> {
    let path = format!("encoding.{channel}.scale");
    let Value::Object(scale) = raw else {
        return Err(format!("{path} must be an object"));
    };
    if let Some(key) = scale.keys().find(|key| !TIME_KEYS.contains(&key.as_str())) {
        return Err(format!(
            "{path}.{} is not supported on a time scale yet",
            crate::temporal::bounded_error_fragment(key)
        ));
    }
    let read = |key: &str| scale.get(key).filter(|value| !value.is_null());
    let date = |value: &Value, key: &str| {
        super::transform::temporal_value(value, "")
            .map_err(|error| format!("{path}.{key}: {error}"))
    };
    let bound = |key: &str| read(key).map(|value| date(value, key)).transpose();
    let domain = match read("domain") {
        None => None,
        Some(Value::Array(dates)) if dates.len() == 2 => {
            Some((date(&dates[0], "domain")?, date(&dates[1], "domain")?))
        }
        Some(_) => return Err(format!("{path}.domain must be an array of two dates")),
    };
    let padding = finite(scale, "padding", &path)?;
    if padding.is_some_and(|padding| !(0.0..=MAX_PADDING).contains(&padding)) {
        return Err(format!("{path}.padding must be from 0 to {MAX_PADDING}"));
    }
    let time_nice = read("nice")
        .map(|nice| {
            parse_time_nice(nice).ok_or_else(|| {
                format!(
                    "{path}.nice must be a boolean, a number of ticks from 0 to \
                     {MAX_NICE_COUNT}, a time interval or an interval and a step"
                )
            })
        })
        .transpose()?;
    let utc = match read("type").map(Value::as_str) {
        None => None,
        Some(Some(kind @ ("time" | "utc"))) => Some(kind == "utc"),
        Some(Some(kind)) => {
            return Err(format!(
                "{path}.type {} is not supported on a temporal channel yet",
                crate::temporal::bounded_error_fragment(kind)
            ));
        }
        Some(None) => return Err(format!("{path}.type must be a string")),
    };
    let reverse = match read("reverse") {
        None => None,
        Some(Value::Bool(reverse)) => Some(*reverse),
        Some(_) => return Err(format!("{path}.reverse must be a boolean")),
    };
    Ok(VegaScaleSpec {
        domain,
        domain_min: bound("domainMin")?,
        domain_max: bound("domainMax")?,
        padding,
        reverse,
        time_nice,
        utc,
        range: parse_range(scale, channel, &path)?,
        ..Default::default()
    })
}

pub(super) fn parse_time_nice(nice: &Value) -> Option<VegaTimeNice> {
    // d3 rounds to the intervals of ten ticks.
    const DEFAULT: VegaTimeNice = VegaTimeNice::Count(10.0);
    let every = |unit: &str, step: Option<i32>| {
        let unit = match unit {
            "year" => TimeUnit::Year,
            // Vega can't take every other quarter.
            "quarter" if step.is_none() => TimeUnit::Quarter,
            "month" => TimeUnit::Month,
            "week" => TimeUnit::Week,
            "day" | "date" => TimeUnit::Day,
            "hours" => TimeUnit::Hour,
            "minutes" => TimeUnit::Minute,
            "seconds" => TimeUnit::Second,
            "milliseconds" => TimeUnit::Millisecond,
            // Names that only Vega-Lite knows mean `true` to Vega.
            "hour" | "minute" | "second" | "millisecond" if step.is_none() => return Some(DEFAULT),
            _ => return None,
        };
        Some(VegaTimeNice::Every {
            unit,
            step: step.unwrap_or(1),
        })
    };
    match nice {
        Value::Bool(true) => Some(DEFAULT),
        Value::Bool(false) => Some(VegaTimeNice::Off),
        Value::Number(count) => match count.as_f64()? {
            0.0 => Some(VegaTimeNice::Off),
            count if (0.0..=MAX_NICE_COUNT).contains(&count) => Some(VegaTimeNice::Count(count)),
            _ => None,
        },
        Value::String(unit) => every(unit, None),
        Value::Object(interval)
            if interval
                .keys()
                .all(|key| matches!(key.as_str(), "interval" | "step")) =>
        {
            let step = match interval.get("step") {
                None | Some(Value::Null) => None,
                Some(step) => {
                    let step = step.as_f64()?.floor();
                    if !(1.0..=MAX_NICE_COUNT).contains(&step) {
                        return None;
                    }
                    Some(step as i32)
                }
            };
            every(interval.get("interval")?.as_str()?, step)
        }
        _ => None,
    }
}

/// [`merge_bands`], with the size of point-scale bars. The caller joins the domains.
pub(in crate::frontend) fn merge_band_specs(
    mut first: VegaBandSpec,
    second: VegaBandSpec,
) -> VegaBandSpec {
    first.options = merge_bands(&first.options, &second.options);
    // The larger step sizes the views, and with them the bars.
    first.point_bar_size = match (first.point_bar_size, second.point_bar_size) {
        (Some(size), Some(other)) => Some(size.max(other)),
        (size, other) => size.or(other),
    };
    first
}

/// Give a view the discrete scale it shares.
pub(in crate::frontend) fn set_shared_band(
    spec: &mut ChartSpec,
    channel: &str,
    band: &VegaBandSpec,
) {
    let defaults = VegaBandOptions {
        default: band.options.default,
        ..Default::default()
    };
    if band.domain.is_none() && band.options == defaults {
        set_band_padding(spec, channel, band.options.default);
    } else {
        set_band(spec, channel, band.clone());
    }
}

fn parse_band_scale(raw: &Value, channel: &str) -> Result<VegaBandSpec, String> {
    let path = format!("encoding.{channel}.scale");
    let Value::Object(scale) = raw else {
        return Err(format!("{path} must be an object"));
    };
    if let Some(key) = scale
        .keys()
        .map(String::as_str)
        .find(|key| !BAND_KEYS.contains(key) && !IGNORED_BAND_KEYS.contains(key))
    {
        return Err(format!(
            "{path}.{} is not supported on a discrete scale yet",
            crate::temporal::bounded_error_fragment(key)
        ));
    }
    let read = |key: &str| scale.get(key).filter(|value| !value.is_null());
    let boolean = |key: &str| match read(key) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("{path}.{key} must be a boolean")),
    };
    let share = |key: &str| {
        let value = finite(scale, key, &path)?;
        if value.is_some_and(|value| !(0.0..=MAX_PADDING).contains(&value)) {
            return Err(format!("{path}.{key} must be from 0 to {MAX_PADDING}"));
        }
        Ok(value)
    };
    let kind = match read("type") {
        None => None,
        Some(Value::String(kind)) => Some(match kind.as_str() {
            "band" => BandKind::Band,
            "point" => BandKind::Point,
            _ => {
                return Err(format!(
                    "{path}.type {} is not supported on a discrete channel",
                    crate::temporal::bounded_error_fragment(kind)
                ));
            }
        }),
        Some(_) => return Err(format!("{path}.type must be a string")),
    };
    let domain = match read("domain") {
        None => None,
        Some(Value::Array(values)) if !values.is_empty() => {
            let mut seen = HashSet::new();
            let mut labels = Vec::new();
            for value in values {
                let label = super::super::vegalite_composition::raw_category_value(value)
                    .ok_or_else(|| {
                        format!("{path}.domain must hold strings, numbers and booleans")
                    })?;
                if !seen.insert(label.clone()) {
                    // Vega leaves room for it twice and draws it once.
                    return Err(format!(
                        "{path}.domain has {} twice",
                        crate::temporal::bounded_error_fragment(&label)
                    ));
                }
                labels.push(label);
            }
            Some(labels)
        }
        Some(_) => return Err(format!("{path}.domain must be an array of categories")),
    };
    Ok(VegaBandSpec {
        options: VegaBandOptions {
            default: BandPadding::default(),
            config: VegaBandConfig::default(),
            kind,
            padding: share("padding")?,
            padding_inner: share("paddingInner")?,
            padding_outer: share("paddingOuter")?,
            align: share("align")?,
            round: boolean("round")?,
            reverse: boolean("reverse")?,
            range: parse_range(scale, channel, &path)?,
        },
        domain,
        point_bar_size: None,
    })
}

fn finite(scale: &Map<String, Value>, key: &str, path: &str) -> Result<Option<f64>, String> {
    match scale.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|number| number.is_finite())
            .map(Some)
            .ok_or_else(|| format!("{path}.{key} must be a finite number")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(scale: Value) -> Result<VegaScaleSpec, String> {
        parse_position_scale(&scale, "y")
    }

    #[test]
    fn parses_domains_zero_and_type() {
        assert_eq!(
            parse(json!({"domain": [100, 0], "nice": 5, "padding": 3})).unwrap(),
            VegaScaleSpec {
                domain: Some((100.0, 0.0)),
                domain_base: VegaBase::Lower,
                nice: Some(VegaNice::Count(5.0)),
                padding: Some(3.0),
                ..VegaScaleSpec::default()
            }
        );
        assert_eq!(
            parse(json!({"domainMax": 10, "zero": true, "nice": false, "reverse": true})).unwrap(),
            VegaScaleSpec {
                domain_max: Some(10.0),
                zero: Some(true),
                nice: Some(VegaNice::Off),
                reverse: Some(true),
                ..VegaScaleSpec::default()
            }
        );
        assert_eq!(
            parse(json!({"type": "linear", "domain": null})).unwrap(),
            VegaScaleSpec {
                numeric_type: Some(VegaNumericType::Linear),
                ..VegaScaleSpec::default()
            }
        );
    }

    #[test]
    fn rejects_unsupported_or_invalid_scales() {
        for scale in [
            json!({"reverse": 1}),
            json!({"nice": "month"}),
            json!({"nice": -1}),
            json!({"padding": -1}),
            json!({"clamp": 1}),
            json!({"type": "identity"}),
            json!({"type": "log", "base": "10"}),
            json!({"domain": [0]}),
            json!({"domain": [0, 1, 2]}),
            json!({"domain": ["a", "b"]}),
            json!({"domain": "unaggregated"}),
            json!({"domainMin": "0"}),
            json!({"zero": "yes"}),
            json!(3),
        ] {
            assert!(parse(scale.clone()).is_err(), "{scale}");
        }
    }
}
