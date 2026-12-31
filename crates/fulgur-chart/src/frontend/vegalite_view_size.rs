//! Vega-Lite view size: top-level `width` / `height` are the size of the view (the plot
//! area), not of the whole canvas. Axes, legends and titles are laid out around it.
//!
//! - A number sets the view size in pixels.
//! - `"container"` is the default size of a continuous scale, as there is no page element.
//! - `{"step": n}` sizes a discrete x (or y) scale by `n` pixels per category. A continuous
//!   scale ignores it, as Vega-Lite does.
//! - Without a size, a continuous scale is `config.view.continuousWidth` /
//!   `continuousHeight` (300) and a discrete scale is 20 pixels per category
//!   (`config.view.discreteWidth` / `discreteHeight`). A channel without a scale is one step
//!   wide, except for arc and geoshape marks, which take the continuous size.
//!
//! The discrete category count comes from `scale.domain` when given (vegalite_scale.rs), else from the distinct
//! values of the field in the inline data.

use super::scale::merge_bands;
use crate::ir::{BandPadding, ChartKind, ChartSpec, SizeMode, VegaBandOptions, VegaBandSpec};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// Vega-Lite `config.view.continuousWidth` / `continuousHeight`.
const CONTINUOUS_SIZE: f64 = 300.0;
/// Vega-Lite `config.view.discreteWidth` / `discreteHeight` step.
const DISCRETE_STEP: f64 = 20.0;

/// A requested `width` or `height`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SizeRequest {
    Default,
    Pixels(f64),
    /// Pixels per category, or per offset band when an offset channel splits the
    /// categories. `for_position` always counts per category (`"for": "position"`).
    Step {
        step: f64,
        for_position: bool,
    },
}

/// The sizes of one side of a view that asks for none (`config.view`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct SideDefaults {
    /// `continuousWidth` / `continuousHeight`.
    continuous: f64,
    /// `discreteWidth` / `discreteHeight`: pixels for the whole side or a step.
    discrete: SizeRequest,
}

/// The view sizes of a spec's `config.view`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::frontend) struct ViewDefaults {
    width: SideDefaults,
    height: SideDefaults,
}

impl Default for ViewDefaults {
    fn default() -> Self {
        let side = SideDefaults {
            continuous: CONTINUOUS_SIZE,
            discrete: SizeRequest::Step {
                step: DISCRETE_STEP,
                for_position: false,
            },
        };
        Self {
            width: side,
            height: side,
        }
    }
}

/// Take the view sizes out of `config.view`, and the objects that are empty without them.
pub(in crate::frontend) fn take_view_defaults(
    value: &mut Value,
    strict: bool,
) -> Result<ViewDefaults, String> {
    let mut defaults = ViewDefaults::default();
    let Some(top) = value.as_object_mut() else {
        return Ok(defaults);
    };
    if let Some(config) = top.get_mut("config").and_then(Value::as_object_mut) {
        remove_if_empty(config, "view");
    }
    remove_if_empty(top, "config");
    let Some(config) = top.get_mut("config").and_then(Value::as_object_mut) else {
        return Ok(defaults);
    };
    let Some(view) = config.get_mut("view").and_then(Value::as_object_mut) else {
        return Ok(defaults);
    };
    let mut take = |key: &str| -> Result<Option<SizeRequest>, String> {
        let Some(size) = view.remove(key) else {
            return Ok(None);
        };
        let request = size_request(Some(&size), &format!("config.view.{key}"), strict)?;
        Ok(Some(request).filter(|request| *request != SizeRequest::Default))
    };
    let step = match take("step")? {
        Some(SizeRequest::Pixels(step)) => SizeRequest::Step {
            step,
            for_position: false,
        },
        Some(_) if strict => return Err("config.view.step must be a positive number".into()),
        _ => defaults.width.discrete,
    };
    for (side, continuous, discrete) in [
        (&mut defaults.width, "continuousWidth", "discreteWidth"),
        (&mut defaults.height, "continuousHeight", "discreteHeight"),
    ] {
        match take(continuous)? {
            Some(SizeRequest::Pixels(pixels)) => side.continuous = pixels,
            Some(_) if strict => {
                return Err(format!(
                    "config.view.{continuous} must be a positive number"
                ));
            }
            _ => {}
        }
        side.discrete = take(discrete)?.unwrap_or(step);
    }
    remove_if_empty(config, "view");
    remove_if_empty(top, "config");
    Ok(defaults)
}

/// Remove a member that sets nothing. `null` stays, for the parsers to reject.
pub(super) fn remove_if_empty(object: &mut serde_json::Map<String, Value>, key: &str) {
    if object
        .get(key)
        .and_then(Value::as_object)
        .is_some_and(serde_json::Map::is_empty)
    {
        object.remove(key);
    }
}

/// Take a `"container"` width or height: a page's element is not known here, so it has the
/// size Vega falls back to without one, `config.view.continuousWidth` / `continuousHeight`.
fn requested_size(
    value: Option<&Value>,
    defaults: SideDefaults,
    name: &str,
    strict: bool,
) -> Result<SizeRequest, String> {
    if is_container(value) {
        return Ok(SizeRequest::Pixels(defaults.continuous));
    }
    size_request(value, name, strict)
}

fn is_container(value: Option<&Value>) -> bool {
    value.and_then(Value::as_str) == Some("container")
}

/// What a position channel puts along one side of the view.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Extent {
    /// No scale on this side.
    Missing,
    Continuous,
    /// A discrete scale of `count` categories, each split into `offset` bands when an
    /// offset channel is present.
    Discrete {
        count: usize,
        offset: Option<usize>,
    },
}

/// The resolved view size of a unit spec.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::frontend) struct ViewSize {
    pub(in crate::frontend) width: f64,
    pub(in crate::frontend) height: f64,
    /// The distance between two categories on x and y, which Vega-Lite also uses for the
    /// largest default size of points when nothing is discrete.
    pub(in crate::frontend) steps: (f64, f64),
    /// Whether the categories on x and y take their places by a step.
    pub(in crate::frontend) stepped: (bool, bool),
}

/// Write the quantitative default type of aggregated positions, which their plain field no
/// longer implies once the aggregate is resolved.
pub(in crate::frontend) fn write_aggregate_types(top: &mut Map<String, Value>) {
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return;
    };
    for channel in ["x", "y"] {
        if let Some(definition) = encoding.get_mut(channel).and_then(Value::as_object_mut)
            && definition.get("aggregate").is_some_and(Value::is_string)
            && definition.get("type").is_none_or(Value::is_null)
        {
            definition.insert("type".into(), "quantitative".into());
        }
    }
}

/// What the discrete x and y scales of a unit spec set.
pub(in crate::frontend) type Bands = [Option<VegaBandSpec>; 2];

/// Resolve the view size of a unit spec (after bins and time units are applied).
pub(in crate::frontend) fn view_size(
    value: &Value,
    bands: &Bands,
    defaults: ViewDefaults,
    strict: bool,
) -> Result<ViewSize, String> {
    let (width, height) = axis_sizing(value, bands, defaults, strict)?;
    Ok(own_size(width, height))
}

/// The size of a view whose scales are its own.
pub(in crate::frontend) fn own_size(width: AxisSizing, height: AxisSizing) -> ViewSize {
    ViewSize {
        width: width.size(None),
        height: height.size(None),
        steps: (width.step(), height.step()),
        stepped: (width.is_stepped(), height.is_stepped()),
    }
}

/// How one side of a unit view is sized, before a shared discrete domain is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::frontend) struct AxisSizing {
    request: SizeRequest,
    defaults: SideDefaults,
    extent: Extent,
    continuous_without_scale: bool,
    /// The options and default padding of this view's own discrete scale.
    band: VegaBandOptions,
}

impl AxisSizing {
    /// The side's size; `shared_count` replaces the category count of a discrete scale
    /// whose domain is shared with other views (a layer), which can hold more categories
    /// than this unit's own data.
    pub(in crate::frontend) fn size(self, shared_count: Option<usize>) -> f64 {
        let extent = match (self.extent, shared_count) {
            (Extent::Discrete { offset, .. }, Some(count)) => Extent::Discrete { count, offset },
            (extent, _) => extent,
        };
        resolve(
            self.request,
            self.defaults,
            extent,
            self.continuous_without_scale,
            &self.band,
        )
    }

    /// The requested or default step between two categories, whatever the side shows.
    fn step(self) -> f64 {
        [self.request, self.defaults.discrete]
            .into_iter()
            .find_map(|request| match request {
                SizeRequest::Step { step, .. } => Some(step),
                SizeRequest::Default | SizeRequest::Pixels(_) => None,
            })
            .unwrap_or(DISCRETE_STEP)
    }

    /// Whether the view asks for a size on this side.
    pub(in crate::frontend) fn has_request(self) -> bool {
        self.request != SizeRequest::Default
    }

    /// Whether the side is as long as its categories need at a given step.
    pub(in crate::frontend) fn is_stepped(self) -> bool {
        matches!(self.extent, Extent::Discrete { .. })
            && matches!(
                self.request.or(self.defaults.discrete),
                SizeRequest::Step { .. }
            )
    }

    /// Whether a step gives the side its length: one per category, or a single one without
    /// a scale.
    pub(in crate::frontend) fn is_step_long(self) -> bool {
        self.is_stepped()
            || (self.extent == Extent::Missing
                && !self.continuous_without_scale
                && matches!(
                    self.request.or(self.defaults.discrete),
                    SizeRequest::Step { .. }
                ))
    }

    /// Whether a side shared by `views` is as long as its categories need at a given step:
    /// by the rules of [`Self::shared_size`], when one asks for a step or none for pixels.
    pub(in crate::frontend) fn is_shared_stepped(views: &[Self]) -> bool {
        let pixels = |view: &Self| matches!(view.request, SizeRequest::Pixels(_));
        let default_steps = !views.iter().any(pixels);
        views
            .iter()
            .any(|view| view.is_stepped() && (view.has_request() || default_steps))
    }

    /// The one size of `views` whose scale on this side is shared, in document order.
    ///
    /// Like Vega-Lite, a step wins over pixels, and either one over the default; the first
    /// pixel size wins, and the largest step. Every category is spaced by that step, while
    /// the first view decides the padding around them. `None` without any view.
    pub(in crate::frontend) fn shared_size(
        views: &[Self],
        shared_count: Option<usize>,
    ) -> Option<f64> {
        let discrete = |view: &Self| match view.extent {
            Extent::Discrete { count, offset } => Some((*view, count, offset)),
            Extent::Continuous | Extent::Missing => None,
        };
        let scaled: Vec<_> = views.iter().filter_map(discrete).collect();
        let has_step = |view: &Self| matches!(view.request, SizeRequest::Step { .. });
        let stepped = scaled.iter().any(|(view, ..)| has_step(view));
        if !stepped
            && let Some(pixels) = views.iter().find_map(|view| match view.request {
                SizeRequest::Pixels(pixels) => Some(pixels),
                _ => None,
            })
        {
            return Some(pixels);
        }
        let Some(&(first, ..)) = scaled.first() else {
            // Nothing discrete: a side without a scale counts only when no view has one.
            let continuous =
                |view: &&Self| view.extent == Extent::Continuous || view.continuous_without_scale;
            return views.iter().find(continuous).or(views.first()).map(|view| {
                resolve(
                    SizeRequest::Default,
                    view.defaults,
                    view.extent,
                    view.continuous_without_scale,
                    &view.band,
                )
            });
        };
        if !stepped && let SizeRequest::Pixels(pixels) = first.defaults.discrete {
            return Some(pixels);
        }
        // The padding of the first view replaces the one an offset step was made for.
        let padding = scaled
            .iter()
            .skip(1)
            .fold(first.band, |band, (view, ..)| {
                merge_bands(&band, &view.band)
            })
            .sizing();
        // (pixels per category, whether offset bands decide it)
        let step = scaled
            .iter()
            .filter(|(view, ..)| !stepped || has_step(view))
            .map(|(view, _, offset)| {
                view.request
                    .or(view.defaults.discrete)
                    .category_step(*offset, padding.inner)
            })
            .reduce(|kept, next| match (kept, next) {
                ((kept, false), (next, false)) => (kept.max(next), false),
                _ => kept,
            })
            .map_or(DISCRETE_STEP, |(step, _)| step);
        let count = shared_count
            .or_else(|| scaled.iter().map(|&(_, count, _)| count).max())
            .unwrap_or(1);
        Some(step * padding.span(count.max(1)))
    }
}

impl SizeRequest {
    /// This request, or `default` when nothing was asked for.
    fn or(self, default: Self) -> Self {
        match self {
            Self::Default => default,
            request => request,
        }
    }

    /// The distance between two categories, and whether a step per offset band decided it.
    fn category_step(self, offset: Option<usize>, inner_padding: f64) -> (f64, bool) {
        let (step, for_position) = match self {
            Self::Step { step, for_position } => (step, for_position),
            Self::Default | Self::Pixels(_) => (DISCRETE_STEP, false),
        };
        match offset.filter(|_| !for_position) {
            Some(bands) => (step * bands.max(1) as f64 / (1.0 - inner_padding), true),
            None => (step, false),
        }
    }
}

/// [`axis_sizing`] of a view that draws one part of `whole_rows`, whose offset bands all
/// parts have.
pub(in crate::frontend) fn part_sizing(
    value: &Value,
    bands: &Bands,
    whole_rows: Option<&[Map<String, Value>]>,
    defaults: ViewDefaults,
    strict: bool,
) -> Result<(AxisSizing, AxisSizing), String> {
    let (mut width, mut height) = axis_sizing(value, bands, defaults, strict)?;
    let Some(rows) = whole_rows else {
        return Ok((width, height));
    };
    for (side, channel) in [(&mut width, "xOffset"), (&mut height, "yOffset")] {
        if let Extent::Discrete {
            offset: Some(count),
            ..
        } = &mut side.extent
            && let Some(field) = value
                .get("encoding")
                .and_then(|encoding| encoding.get(channel)?.get("field")?.as_str())
        {
            let labels: HashSet<String> = rows
                .iter()
                .filter_map(|row| row.get(field))
                .map(super::category_value)
                .collect();
            *count = (*count).max(labels.len());
        }
    }
    Ok((width, height))
}

/// The sizing of a unit spec's width and height.
pub(in crate::frontend) fn axis_sizing(
    value: &Value,
    bands: &Bands,
    defaults: ViewDefaults,
    strict: bool,
) -> Result<(AxisSizing, AxisSizing), String> {
    let continuous_without_scale = matches!(mark_type(value), Some("arc" | "geoshape"));
    let sizing = |name: &str,
                  channel: &str,
                  offset: &str,
                  band: &Option<VegaBandSpec>,
                  defaults: SideDefaults|
     -> Result<AxisSizing, String> {
        let domain = band.as_ref().and_then(|band| band.domain.as_ref());
        let extent = match (extent(value, channel, offset), domain) {
            (Extent::Discrete { offset, .. }, Some(domain)) => Extent::Discrete {
                count: domain.len(),
                offset,
            },
            (extent, _) => extent,
        };
        let split = matches!(
            extent,
            Extent::Discrete {
                offset: Some(_),
                ..
            }
        );
        Ok(AxisSizing {
            request: requested_size(value.get(name), defaults, name, strict)?,
            defaults,
            extent,
            continuous_without_scale,
            band: VegaBandOptions {
                default: match mark_type(value) {
                    _ if split => BandPadding::OFFSET,
                    Some("bar") => BandPadding::BAR,
                    Some("tick") => BandPadding::TICK,
                    Some("rect" | "image" | "rule" | "boxplot" | "errorbar") => {
                        BandPadding::default()
                    }
                    _ => BandPadding::POINT,
                },
                ..band.as_ref().map(|band| band.options).unwrap_or_default()
            },
        })
    };
    Ok((
        sizing("width", "x", "xOffset", &bands[0], defaults.width)?,
        sizing("height", "y", "yOffset", &bands[1], defaults.height)?,
    ))
}

/// The view size of a polar arc layer: an arc has no position scale.
pub(super) fn polar_view_size(
    value: &Value,
    defaults: ViewDefaults,
    strict: bool,
) -> Result<ViewSize, String> {
    let width = requested_size(value.get("width"), defaults.width, "width", strict)?;
    let height = requested_size(value.get("height"), defaults.height, "height", strict)?;
    Ok(ViewSize {
        width: resolve(
            width,
            defaults.width,
            Extent::Missing,
            true,
            &Default::default(),
        ),
        height: resolve(
            height,
            defaults.height,
            Extent::Missing,
            true,
            &Default::default(),
        ),
        steps: (DISCRETE_STEP, DISCRETE_STEP),
        stepped: (false, false),
    })
}

/// Write the resolved pixels where no pixel size is given, so the mark-specific parsers take
/// steps, `"container"` and `config.view` defaults, and count binned ticks for the real view.
pub(in crate::frontend) fn write_view_size(value: &mut Value, size: ViewSize) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    for (key, pixels) in [("width", size.width), ("height", size.height)] {
        if !object.get(key).is_some_and(Value::is_number) {
            object.insert(key.into(), Value::from(pixels));
        }
    }
    for (channel, stepped) in [("x", size.stepped.0), ("y", size.stepped.1)] {
        let scale = object
            .get_mut("encoding")
            .and_then(|encoding| encoding.get_mut(channel)?.get_mut("scale")?.as_object_mut());
        if let Some(scale) = scale.filter(|_| stepped) {
            // Vega-Lite puts these in place of an end of the view, which steps do not use.
            for key in ["rangeMin", "rangeMax"] {
                if scale.get(key).is_some_and(Value::is_number) {
                    scale.remove(key);
                }
            }
        }
    }
}

/// Give the parsed chart its view size. Layout grows the canvas around it.
pub(super) fn apply_view_size(spec: &mut ChartSpec, size: ViewSize) {
    spec.width = size.width;
    spec.height = size.height;
    // Lines already size their plot area themselves.
    spec.size_mode = if matches!(spec.kind, ChartKind::Line { .. } | ChartKind::Trail) {
        spec.x_axis.ticks.set_vega_extent(Some(size.width));
        spec.y_axis.ticks.set_vega_extent(Some(size.height));
        SizeMode::PlotArea
    } else {
        SizeMode::VegaView
    };
}

fn size_request(value: Option<&Value>, name: &str, strict: bool) -> Result<SizeRequest, String> {
    let container = if name.starts_with("config.") {
        ""
    } else {
        ", \"container\""
    };
    let invalid = || {
        if strict {
            Err(format!(
                "{name} must be a positive number{container} or {{\"step\": <positive number>}}"
            ))
        } else {
            Ok(SizeRequest::Default)
        }
    };
    match value {
        None | Some(Value::Null) => Ok(SizeRequest::Default),
        Some(Value::Number(number)) => match number.as_f64() {
            Some(pixels) if pixels.is_finite() && pixels > 0.0 => Ok(SizeRequest::Pixels(pixels)),
            _ => invalid(),
        },
        Some(Value::Object(object)) => {
            let step = object.get("step").and_then(Value::as_f64);
            let known = object
                .keys()
                .all(|key| matches!(key.as_str(), "step" | "for"));
            match step {
                Some(step) if step.is_finite() && step > 0.0 && (known || !strict) => {
                    let for_position = match object.get("for").and_then(Value::as_str) {
                        Some("position") => true,
                        Some("offset") => false,
                        _ if strict && object.contains_key("for") => return invalid(),
                        _ => false,
                    };
                    Ok(SizeRequest::Step { step, for_position })
                }
                _ => invalid(),
            }
        }
        Some(_) => invalid(),
    }
}

fn resolve(
    request: SizeRequest,
    defaults: SideDefaults,
    extent: Extent,
    continuous_without_scale: bool,
    band: &VegaBandOptions,
) -> f64 {
    let continuous = match extent {
        Extent::Continuous => true,
        Extent::Missing => continuous_without_scale,
        Extent::Discrete { .. } => false,
    };
    // A continuous side ignores a step.
    if continuous {
        return match request {
            SizeRequest::Pixels(pixels) => pixels,
            _ => defaults.continuous,
        };
    }
    let request = request.or(defaults.discrete);
    if let SizeRequest::Pixels(pixels) = request {
        return pixels;
    }
    match extent {
        Extent::Missing | Extent::Continuous => request.category_step(None, 0.0).0,
        Extent::Discrete { count, offset } => {
            let padding = band.sizing();
            request.category_step(offset, padding.inner).0 * padding.span(count.max(1))
        }
    }
}

fn mark_type(value: &Value) -> Option<&str> {
    match value.get("mark")? {
        Value::String(mark) => Some(mark),
        Value::Object(mark) => mark.get("type").and_then(Value::as_str),
        _ => None,
    }
}

fn extent(value: &Value, channel: &str, offset_channel: &str) -> Extent {
    let Some(definition) = value
        .get("encoding")
        .and_then(|encoding| encoding.get(channel))
        .filter(|definition| !definition.is_null())
    else {
        return Extent::Missing;
    };
    if definition.get("scale").is_some_and(Value::is_null) {
        return Extent::Missing;
    }
    // A ranged mark's x2 / y2 values join the primary channel's discrete domain.
    let secondary = value
        .get("encoding")
        .and_then(|encoding| encoding.get(format!("{channel}2")))
        .and_then(|definition| definition.get("field"))
        .and_then(Value::as_str);
    match discrete_count(value, definition, secondary) {
        None => Extent::Continuous,
        Some(count) => {
            let offset = value
                .get("encoding")
                .and_then(|encoding| encoding.get(offset_channel))
                .filter(|definition| !definition.is_null())
                .map(|definition| offset_count(value, definition));
            Extent::Discrete { count, offset }
        }
    }
}

/// The category count of a discrete channel, or `None` for a continuous one. The values
/// of `secondary` (the x2 / y2 field) count toward the domain too.
fn discrete_count(value: &Value, definition: &Value, secondary: Option<&str>) -> Option<usize> {
    let definition = definition.as_object()?;
    let truthy = |key: &str| {
        definition
            .get(key)
            .is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
    };
    let field = definition.get("field").and_then(Value::as_str);
    let kind = definition.get("type").and_then(Value::as_str).unwrap_or(
        if truthy("bin") || truthy("aggregate") {
            "quantitative"
        } else if truthy("timeUnit") {
            "temporal"
        } else if field.is_some() {
            // Vega-Lite reads an untyped plain field as nominal, numbers included.
            "nominal"
        } else {
            // A `datum` or `value` without a field: one discrete position.
            return Some(1);
        },
    );
    if truthy("bin") || matches!(kind, "quantitative" | "temporal") {
        return None;
    }
    if let Some(domain) = definition
        .get("scale")
        .and_then(|scale| scale.get("domain"))
        .and_then(Value::as_array)
    {
        return Some(domain.len());
    }
    let Some(field) = field else {
        return Some(1);
    };
    let fields: Vec<&str> = [Some(field), secondary].into_iter().flatten().collect();
    Some(distinct_count(value, &fields))
}

/// The group count of an offset channel. Like the bar parser, an untyped offset field
/// groups by its values even when they are numbers.
fn offset_count(value: &Value, definition: &Value) -> usize {
    let untyped_field = definition.get("type").is_none()
        && definition.get("bin").is_none()
        && definition.get("aggregate").is_none()
        && definition.get("timeUnit").is_none();
    match definition.get("field").and_then(Value::as_str) {
        Some(field) if untyped_field => distinct_count(value, &[field]).max(1),
        _ => discrete_count(value, definition, None).unwrap_or(1),
    }
}

/// Distinct categories of `fields` in the inline data, keyed like the mark parsers.
fn distinct_count(value: &Value, fields: &[&str]) -> usize {
    let rows = value
        .get("data")
        .and_then(|data| data.get("values"))
        .and_then(Value::as_array);
    rows.map_or(0, |rows| {
        rows.iter()
            .flat_map(|row| {
                fields
                    .iter()
                    .filter_map(move |field| field_value(row, field))
            })
            .map(super::category_value)
            .collect::<HashSet<_>>()
            .len()
    })
}

/// The value of `field` in `row`: the key itself, else a dotted path.
fn field_value<'a>(row: &'a Value, field: &str) -> Option<&'a Value> {
    if let Some(value) = row.get(field) {
        return Some(value);
    }
    field
        .split('.')
        .try_fold(row, |value, key| value.get(key))
        .filter(|_| field.contains('.'))
}

#[cfg(test)]
mod tests {
    use super::super::scale::PositionScales;
    use super::*;
    use serde_json::json;

    fn size(value: Value) -> (f64, f64) {
        let bands = PositionScales::bands_of(&value, &Default::default());
        let size = view_size(&value, &bands, ViewDefaults::default(), true).unwrap();
        (size.width, size.height)
    }

    fn rows() -> Value {
        json!({"values": [
            {"a": "x", "b": "p", "v": 1}, {"a": "y", "b": "q", "v": 2},
            {"a": "z", "b": "p", "v": 3}, {"a": "x", "b": "q", "v": 4}
        ]})
    }

    // Expected sizes are what Vega-Lite 6.5.0 reports as `view.width()` / `view.height()`.
    #[test]
    fn secondary_endpoints_join_the_discrete_domain() {
        let rule = |width: Value| {
            json!({"mark":"rule","width":width,
              "data":{"values":[{"x":"A","x2":"B","y":1}]},
              "encoding":{"x":{"field":"x","type":"nominal"},"x2":{"field":"x2"},
                          "y":{"field":"y","type":"quantitative"}}})
        };
        assert_eq!(size(rule(Value::Null)), (40.0, 300.0));
        assert_eq!(size(rule(json!({"step":40}))), (80.0, 300.0));
    }

    #[test]
    fn offsets_count_groups_like_the_bar_parser() {
        let bar = |offset: Value| {
            json!({"mark":"bar",
              "data":{"values":[{"x":"A","g":1,"y":1},{"x":"B","g":2,"y":2},{"x":"C","g":1,"y":3}]},
              "encoding":{"x":{"field":"x","type":"nominal"},"xOffset":offset,
                          "y":{"field":"y","type":"quantitative"}}})
        };
        // Untyped numeric offsets still group; `null` means no offset.
        assert_eq!(size(bar(json!({"field":"g"}))), (160.0, 300.0));
        assert_eq!(size(bar(Value::Null)), (60.0, 300.0));
    }

    #[test]
    fn equal_numbers_are_one_category() {
        let value = json!({"mark":"bar","data":{"values":[{"x":1,"y":1},{"x":1.0,"y":2}]},
          "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}});
        assert_eq!(size(value), (20.0, 300.0));
    }

    #[test]
    fn null_position_channels_are_missing() {
        let without = json!({"mark":"tick","data":{"values":[{"y":1}]},
          "encoding":{"y":{"field":"y","type":"quantitative"}}});
        let with_null = json!({"mark":"tick","data":{"values":[{"y":1}]},
          "encoding":{"x":null,"y":{"field":"y","type":"quantitative"}}});
        assert_eq!(size(with_null), size(without));
    }

    #[test]
    fn step_sizes_are_written_back_as_pixels() {
        let mut value = json!({"width":{"step":40},"height":120});
        write_view_size(
            &mut value,
            ViewSize {
                width: 80.0,
                height: 120.0,
                steps: (20.0, 20.0),
                stepped: (false, false),
            },
        );
        assert_eq!(value, json!({"width":80.0,"height":120}));
    }

    #[test]
    fn untyped_fields_are_nominal_like_vega_lite() {
        // Vega-Lite 6.5.0 steps an untyped numeric field (20px per value) for every mark.
        let data = json!({"values": [{"x": 1, "y": 1}, {"x": 2, "y": 2}]});
        for mark in ["bar", "rect", "point", "line", "tick"] {
            assert_eq!(
                size(json!({"data": data, "mark": mark, "encoding": {
                    "x": {"field": "x"}, "y": {"field": "y"}}})),
                (40.0, 40.0),
                "{mark}"
            );
        }
        // A binned or aggregated field stays continuous.
        assert_eq!(
            size(json!({"data": data, "mark": "bar", "encoding": {
                "x": {"field": "x", "bin": true}, "y": {"aggregate": "count"}}})),
            (300.0, 300.0)
        );
    }

    #[test]
    fn defaults_follow_vega_lite() {
        let data = rows();
        let nominal = json!({"field": "a", "type": "nominal"});
        let quantitative = json!({"field": "v", "type": "quantitative"});
        assert_eq!(
            size(json!({"data": data, "mark": "text", "encoding": {"text": {"field": "v"}}})),
            (20.0, 20.0)
        );
        assert_eq!(
            size(json!({"data": data, "mark": "point",
                "encoding": {"x": nominal, "y": quantitative}})),
            (60.0, 300.0)
        );
        assert_eq!(
            size(json!({"data": data, "mark": "bar",
                "encoding": {"x": nominal, "xOffset": {"field": "b"}, "y": quantitative}})),
            (160.0, 300.0)
        );
        assert_eq!(
            size(json!({"data": data, "mark": "arc",
                "encoding": {"theta": quantitative, "color": nominal}})),
            (300.0, 300.0)
        );
        assert_eq!(
            size(json!({"data": data, "mark": "rect", "encoding": {
                "x": nominal, "y": {"field": "b", "type": "nominal"}}})),
            (60.0, 40.0)
        );
        assert_eq!(
            size(json!({"data": data, "mark": "rule", "encoding": {"y": quantitative}})),
            (20.0, 300.0)
        );
        assert_eq!(
            size(json!({"data": data, "mark": "bar",
                "encoding": {"x": {"field": "v", "bin": true}, "y": {"aggregate": "count"}}})),
            (300.0, 300.0)
        );
        assert_eq!(
            size(json!({"data": data, "mark": "bar", "encoding": {
                "x": {"field": "a", "type": "nominal", "scale": {"domain": ["x", "y", "z", "w", "u"]}},
                "y": quantitative}})),
            (100.0, 300.0)
        );
    }

    #[test]
    fn explicit_sizes_and_steps() {
        let data = rows();
        let nominal = json!({"field": "a", "type": "nominal"});
        let quantitative = json!({"field": "v", "type": "quantitative"});
        assert_eq!(
            size(
                json!({"data": data, "width": {"step": 40}, "height": 120, "mark": "bar",
                "encoding": {"x": nominal, "y": quantitative}})
            ),
            (120.0, 120.0)
        );
        // A continuous scale ignores the step.
        assert_eq!(
            size(json!({"data": data, "width": {"step": 40}, "mark": "point",
                "encoding": {"x": quantitative, "y": quantitative}})),
            (300.0, 300.0)
        );
    }

    #[test]
    fn strict_mode_rejects_unsupported_sizes() {
        for width in [json!("wide"), json!(-1), json!({"step": 0})] {
            assert!(
                view_size(
                    &json!({"width": width, "mark": "bar"}),
                    &Bands::default(),
                    ViewDefaults::default(),
                    true
                )
                .is_err()
            );
            assert_eq!(
                view_size(
                    &json!({"width": width, "mark": "bar"}),
                    &Bands::default(),
                    ViewDefaults::default(),
                    false
                )
                .unwrap()
                .width,
                20.0
            );
        }
    }
}
