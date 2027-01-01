//! The colors of a color field: `encoding.color.scale`, and what Vega-Lite takes without it.
//!
//! The default range follows the type of the field and the mark (`config.range`): nominal values
//! take the categorical palette, ordinal values evenly spaced samples of `blues`, and
//! numbers a continuous ramp, `yellowgreenblue` on heatmaps and maps and `blues` elsewhere.

use super::classes::ClassRule;
use super::color_bins::Categories;
use super::color_dates::ColorDates;
use super::color_schemes::{CONTINUOUS, DISCRETE};
use crate::ir::{ChartKind, ChartSpec, Color, VegaClasses, VegaColorRamp, VegaRampDates};
use crate::palette::VEGALITE_PALETTE;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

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

/// The range and the domain of a color scale.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::frontend) struct ColorRange {
    scheme: Scheme,
    /// Whether `sort: "descending"` turns a continuous scale around.
    descending: bool,
    /// `scale.reverse`, which wins over the sort.
    reverse: Option<bool>,
    /// `scale.clamp`: numbers beyond the domain take its last colors.
    clamp: bool,
    domain: Domain,
    /// Whether the field is nominal, whose listed values also order stacks.
    is_nominal: bool,
    /// The classes of a scale that gives each of them one color.
    classes: Option<ClassRule>,
    /// Set for a scale of dates.
    dates: Option<ColorDates>,
    /// Set when the categories are bins.
    bins: Option<Categories>,
    /// The colors of `config.range`, by their place in [`DEFAULT_RANGES`].
    defaults: [Option<Rc<Named>>; DEFAULT_RANGES.len()],
}

/// The members of `config.range` that hold colors.
pub(super) const DEFAULT_RANGES: [&str; 5] =
    ["category", "ordinal", "ramp", "heatmap", "diverging"];

#[derive(Clone, Debug, Default, PartialEq)]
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
    /// The colors that the spec names, for a discrete scale.
    Discrete(Rc<Named>),
    /// The same for a scale of numbers.
    Continuous(Rc<Named>),
    /// `config.range.diverging`, the default with a `domainMid`.
    Diverging,
    /// `scale: null`: the values are colors themselves.
    Values,
}

/// `scale.scheme` or `scale.range`.
#[derive(Clone, Debug, PartialEq)]
struct Named {
    colors: Vec<Color>,
    /// Whether the spec lists the colors and does not name a scheme.
    is_listed: bool,
    /// Whether the colors are steps of a ramp and not a palette.
    is_ramp: bool,
    /// How many steps of the ramp a discrete scale takes. The default is one for each value.
    count: Option<usize>,
    /// The part of the ramp in use.
    extent: (f64, f64),
    /// The space between the colors of a palette on a scale of numbers.
    space: Space,
}

impl Named {
    fn listed(colors: Vec<Color>) -> Self {
        Self {
            colors,
            is_listed: true,
            is_ramp: false,
            count: None,
            extent: (0.0, 1.0),
            space: Space::Hcl,
        }
    }

    fn parts(&self) -> Vec<[f64; 4]> {
        let colors = self.colors.iter();
        colors.map(|color| self.space.parts(*color)).collect()
    }

    /// `count` colors out of a ramp.
    fn steps(&self, count: usize) -> Vec<Color> {
        if !self.is_listed {
            return steps(&self.colors, count, self.extent);
        }
        let parts = self.parts();
        let (from, to) = self.extent;
        let spaces = count as f64 + 1.0;
        (1..=count.max(1))
            .map(|index| from + (to - from) * index as f64 / spaces)
            .map(|place| mix(&parts, self.space, place))
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Space {
    Rgb,
    Hcl,
}

impl Space {
    /// The parts of `color`, as d3-color has them: a color that cannot be seen has only its
    /// alpha.
    fn parts(self, color: Color) -> [f64; 4] {
        if color.a <= 0.0 {
            return [f64::NAN, f64::NAN, f64::NAN, 0.0];
        }
        let [one, two, three] = match self {
            Self::Rgb => [color.r, color.g, color.b].map(f64::from),
            Self::Hcl => hcl(color),
        };
        [one, two, three, f64::from(color.a)]
    }

    fn color(self, [one, two, three, alpha]: [f64; 4]) -> Color {
        let known = |part: f64| if part.is_nan() { 0.0 } else { part };
        let parts = [one, two, three].map(known);
        let color = match self {
            Self::Rgb => {
                let [r, g, b] = parts.map(|part| part.round() as u8);
                Color { r, g, b, a: 1.0 }
            }
            Self::Hcl => from_hcl(parts),
        };
        Color {
            a: known(alpha).clamp(0.0, 1.0) as f32,
            ..color
        }
    }
}

/// What the spec says about the domain.
#[derive(Clone, Debug, Default, PartialEq)]
struct Domain {
    values: Option<Rc<Vec<String>>>,
    /// The length of the list as written, with its duplicates, if it has any.
    written: Option<usize>,
    /// The first and the last number of `scale.domain`.
    ends: Option<(f64, f64)>,
    /// The number between them.
    between: Option<f64>,
    min: Option<f64>,
    max: Option<f64>,
    mid: Option<f64>,
    /// `scale.zero`.
    zero: bool,
}

impl Domain {
    /// The ends of the scale, and the middle point if there is one, over the numbers `data`.
    fn points(&self, data: (f64, f64)) -> Vec<f64> {
        let (mut first, mut last) = self.ends.unwrap_or(data);
        if self.zero {
            (first, last) = (first.min(0.0), last.max(0.0));
        }
        let mut points = vec![self.min.unwrap_or(first), self.max.unwrap_or(last)];
        if let Some(mid) = self.mid.or(self.between) {
            // Vega also adds one beyond the ends.
            let place = if mid > points[1] {
                2
            } else {
                usize::from(mid >= points[0])
            };
            points.insert(place, mid);
        }
        points
    }
}

/// The options of a color scale that are read here.
const OPTIONS: &[&str] = &[
    "type",
    "scheme",
    "range",
    "domain",
    "domainMin",
    "domainMax",
    "domainMid",
    "zero",
    "reverse",
    "clamp",
    "interpolate",
];

/// The color of a value that has none, as outside of a listed domain.
pub(super) const INVISIBLE: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 0.0,
};

/// How many steps describe a scale whose colors are not at even distances.
const EVEN_STEPS: usize = 128;

/// The most values that a domain can list, and colors that a range can.
const MAX_LISTED: usize = 10_000;

impl Scheme {
    /// The place of a default range in [`DEFAULT_RANGES`].
    fn default_place(&self) -> Option<usize> {
        match self {
            Self::Category => Some(0),
            Self::Ordinal => Some(1),
            Self::Ramp => Some(2),
            Self::Heatmap => Some(3),
            Self::Diverging => Some(4),
            Self::Discrete(_) | Self::Continuous(_) | Self::Values => None,
        }
    }

    fn continuous(mark: &str) -> Self {
        if matches!(mark, "rect" | "geoshape") {
            Self::Heatmap
        } else {
            Self::Ramp
        }
    }

    fn is_continuous(&self) -> bool {
        matches!(
            self,
            Self::Ramp | Self::Heatmap | Self::Diverging | Self::Continuous(_)
        )
    }
}

/// Values that the domain leaves out stack in the order of the data, each stack in its own.
/// Here one order serves all stacks, which only shows when a condition paints such values.
fn check_painted_ties(
    top: &Map<String, Value>,
    data: Option<&Value>,
    listed: &[String],
) -> Result<(), String> {
    let encoding = top.get("encoding").and_then(Value::as_object);
    let field = |channel: &str| {
        let channel = encoding?.get(channel)?;
        channel.get("field").and_then(Value::as_str)
    };
    let condition = encoding.and_then(|encoding| encoding.get("color")?.get("condition"));
    let places_apart = encoding.is_some_and(|encoding| {
        let is_unstacked = |channel: &Value| {
            matches!(channel.get("stack"), Some(Value::Null | Value::Bool(false)))
        };
        let is_ordered = encoding.get("order").is_some_and(|order| !order.is_null());
        is_ordered
            || field("xOffset").or(field("yOffset")).is_some()
            || ["x", "y"]
                .iter()
                .filter_map(|key| encoding.get(*key))
                .any(is_unstacked)
    });
    if places_apart {
        return Ok(());
    }
    let data = data.or_else(|| top.get("data"));
    let rows = data.and_then(|data| data.get("values"));
    let (Some(_), Some(color), Some(rows)) = (
        condition.filter(|condition| !condition.is_null()),
        field("color"),
        rows.and_then(Value::as_array),
    ) else {
        return Ok(());
    };
    let label = |row: &Value, field: &str| super::category_value(&row[field]);
    let listed: HashSet<&str> = listed.iter().map(String::as_str).collect();
    let mut places = HashMap::new();
    // The channels that part the stacks, not the one along which they grow. A field without a
    // type holds numbers if all of its values are.
    let parts = |channel: &&str| {
        let Some(channel) = encoding.and_then(|encoding| encoding.get(*channel)) else {
            return false;
        };
        let field = channel.get("field").and_then(Value::as_str);
        let is_typed = channel.get("type").is_some_and(|kind| !kind.is_null());
        !holds_numbers(channel)
            && field.is_some_and(|field| {
                is_typed
                    || !rows
                        .iter()
                        .all(|row| row.get(field).is_some_and(Value::is_number))
            })
    };
    let mut positions: Vec<&str> = ["x", "y"].into_iter().filter(parts).collect();
    if positions.is_empty() {
        // Bars between two axes of numbers grow along y.
        positions.push("x");
    }
    for position in positions.into_iter().filter_map(field) {
        // The last new value of each stack, and all of its values.
        let mut stacks: HashMap<String, (usize, HashSet<usize>)> = HashMap::new();
        for row in rows {
            let value = label(row, color);
            if listed.contains(value.as_str()) {
                continue;
            }
            let next = places.len();
            let place = *places.entry(value).or_insert(next);
            let (last, seen) = stacks.entry(label(row, position)).or_default();
            if seen.insert(place) {
                if place < *last {
                    return Err(
                        "encoding.color.condition with a scale.domain that leaves out values, \
                         which stacks hold in different orders, is not supported yet"
                            .into(),
                    );
                }
                *last = place;
            }
        }
    }
    Ok(())
}

/// Whether the channel has a continuous scale, as far as its definition tells.
fn holds_numbers(channel: &Value) -> bool {
    // `argmin` and `argmax` pick a value of any type, so they do not imply numbers.
    let aggregated = channel.get("aggregate").is_some_and(Value::is_string);
    match channel.get("type").and_then(Value::as_str) {
        Some(kind) => kind == "quantitative" && !is_binned(channel),
        None => aggregated && !is_binned(channel),
    }
}

fn is_binned(channel: &Value) -> bool {
    channel
        .get("bin")
        .is_some_and(|bin| !matches!(bin, Value::Null | Value::Bool(false)))
}

/// Whether the listed values of the color scale order the offsets, as
/// [`ColorRange::take_scale`] found it, and not the stacks.
pub(in crate::frontend) fn orders_offset(encoding: &Map<String, Value>) -> bool {
    let is_marked = |channel: &Value| channel.get(super::point_stack::LISTED_KEY).is_some();
    ["xOffset", "yOffset"]
        .iter()
        .any(|channel| encoding.get(*channel).is_some_and(is_marked))
}

impl ColorRange {
    /// The range of `channel`, the color channel of a `mark`. [`Self::take_scale`] reports
    /// what is wrong with it.
    pub(super) fn of(mark: &str, channel: &Value) -> Self {
        Self::parse(mark, channel).unwrap_or_else(|_| Self {
            scheme: Self::default_scheme(mark, channel),
            dates: ColorDates::of(channel),
            ..Self::default()
        })
    }

    /// Check the scale of the color channel of the unit `value` and take it out: only
    /// [`Self::of`] reads it.
    pub(in crate::frontend) fn take_scale(
        value: &mut Value,
        data: Option<&Value>,
    ) -> Result<(), String> {
        let Some(top) = value.as_object_mut() else {
            return Ok(());
        };
        let Some(mark) = super::read_mark_name(top).map(str::to_owned) else {
            return Ok(());
        };
        let color = top
            .get_mut("encoding")
            .and_then(|encoding| encoding.get_mut("color"));
        let Some(color) = color else {
            return Ok(());
        };
        let has_source = ["field", "aggregate"]
            .iter()
            .any(|key| color.get(key).is_some_and(|value| !value.is_null()));
        match color.get("scale") {
            Some(Value::Object(_) | Value::Null) if has_source => {}
            Some(_) if has_source => return Err("encoding.color.scale must be an object".into()),
            _ => return Ok(()),
        }
        let range = Self::parse(&mark, color)?;
        if let Some(color) = color.as_object_mut() {
            color.remove("scale");
        }
        let Some(listed) = range.stack_values() else {
            return Ok(());
        };
        if matches!(mark.as_str(), "bar" | "area") {
            check_painted_ties(top, data, listed.as_ref())?;
        }
        let listed = Value::from(listed.as_ref().clone());
        let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
            return Ok(());
        };
        // Grouped and stacked marks follow the listed values, as in Vega-Lite.
        let is_offset = |channel: &&str| {
            // A constant has no order to take.
            let field = super::channel_field(encoding, channel);
            field.is_some_and(|field| !super::fields::is_constant(&field))
        };
        let offset = ["xOffset", "yOffset"].into_iter().find(is_offset);
        if let Some(offset) = offset
            && encoding.get("order").is_none_or(Value::is_null)
            && let Some(Value::Object(offset)) = encoding.get_mut(offset)
        {
            if offset.get("sort").is_none_or(Value::is_null) {
                offset.insert("sort".into(), listed.clone());
                offset.insert(super::point_stack::LISTED_KEY.into(), true.into());
                // The scale ignores this sort, which the offsets must share.
                if let Some(Value::Object(color)) = encoding.get_mut("color") {
                    color.insert("sort".into(), listed);
                }
            }
        } else if super::point_stack::is_placed_mark(&mark)
            && let Some(Value::Object(color)) = encoding.get_mut("color")
        {
            color.insert(super::point_stack::LISTED_KEY.into(), listed);
        }
        Ok(())
    }

    fn default_scheme(mark: &str, channel: &Value) -> Scheme {
        match channel.get("type").and_then(Value::as_str) {
            Some("ordinal") => Scheme::Ordinal,
            _ if holds_numbers(channel) => Scheme::continuous(mark),
            _ => Scheme::Category,
        }
    }

    fn parse(mark: &str, channel: &Value) -> Result<Self, String> {
        let mut range = Self {
            scheme: Self::default_scheme(mark, channel),
            descending: channel.get("sort").and_then(Value::as_str) == Some("descending"),
            is_nominal: matches!(
                channel.get("type").and_then(Value::as_str),
                None | Some("nominal")
            ) && !holds_numbers(channel),
            dates: ColorDates::of(channel),
            bins: Categories::of(channel),
            ..Self::default()
        };
        if channel.get("scale").is_some_and(Value::is_null) {
            if holds_numbers(channel) {
                return Err("encoding.color.scale null needs a field of colors".into());
            }
            range.scheme = Scheme::Values;
            return Ok(range);
        }
        let empty = Map::new();
        let scale = match channel.get("scale").and_then(Value::as_object) {
            Some(scale) => scale,
            None if channel.get(super::range_config::DEFAULTS_KEY).is_some() => &empty,
            None => return Ok(range),
        };
        const PATH: &str = "encoding.color.scale";
        let numbers = holds_numbers(channel);
        if channel.get("type").and_then(Value::as_str) == Some("temporal")
            && !scale.values().all(Value::is_null)
        {
            return Err(format!("{PATH} is not supported on dates yet"));
        }
        if let Some(key) = scale
            .keys()
            .find(|key| !OPTIONS.contains(&key.as_str()) && *key != super::color_bins::EDGES_KEY)
        {
            return Err(format!("{PATH}.{key} is not supported yet"));
        }
        let given = |key: &str| scale.get(key).filter(|value| !value.is_null());
        let flag = |key: &str| match given(key) {
            None => Ok(None),
            Some(Value::Bool(flag)) => Ok(Some(*flag)),
            Some(_) => Err(format!("{PATH}.{key} must be a boolean")),
        };
        let number = |key: &str| match given(key) {
            None => Ok(None),
            Some(value) => value
                .as_f64()
                .filter(|value| value.is_finite())
                .map(Some)
                .ok_or_else(|| format!("{PATH}.{key} must be a number")),
        };
        range.classes = ClassRule::parse(scale, PATH)?.filter(|_| numbers);
        if let Some(kind) = given("type").filter(|_| range.classes.is_none()) {
            let own = if numbers { "linear" } else { "ordinal" };
            if kind != own {
                return Err(format!(
                    "{PATH}.type must be \"{own}\" for this field for now"
                ));
            }
        }
        if !numbers {
            let only_numbers = ["domainMin", "domainMax", "domainMid", "zero", "clamp"];
            if let Some(key) = only_numbers.iter().find(|key| given(key).is_some()) {
                return Err(format!("{PATH}.{key} needs a field of numbers"));
            }
        }
        if range.dates.is_some() && given("domainMid").is_some() {
            return Err(format!("{PATH}.domainMid is not supported on dates yet"));
        }
        range.reverse = flag("reverse")?;
        range.clamp = flag("clamp")?.unwrap_or(false);
        let space = match given("interpolate").map(|space| (space, space.as_str())) {
            None if channel.get("type").and_then(Value::as_str) == Some("nominal") => Space::Rgb,
            None | Some((_, Some("hcl"))) => Space::Hcl,
            Some((_, Some("rgb"))) => Space::Rgb,
            Some(_) => {
                return Err(format!(
                    "{PATH}.interpolate must be \"rgb\" or \"hcl\" for now"
                ));
            }
        };
        range.defaults = read_defaults(channel, space)?;
        for named in range.defaults.iter_mut().flatten() {
            *named = Rc::new(range_fit(
                range.classes.as_ref(),
                range.dates.is_some(),
                named,
            ));
        }
        let fit = |scheme: Named| range_fit(range.classes.as_ref(), range.dates.is_some(), &scheme);
        let scheme = given("scheme").map(parse_scheme).transpose()?.map(fit);
        // The range wins.
        let named = match (given("range"), scheme) {
            (Some(Value::Array(colors)), _) => {
                // Bins take the colors one by one; other numbers mix them.
                let is_binned = range
                    .classes
                    .as_ref()
                    .is_some_and(|classes| classes.is_binned());
                let least = if numbers && !is_binned { 2 } else { 1 };
                if !(least..=MAX_LISTED).contains(&colors.len()) {
                    return Err(format!(
                        "{PATH}.range must list {least} to {MAX_LISTED} colors"
                    ));
                }
                let colors = colors
                    .iter()
                    .map(|color| parse_listed_color(color, "encoding.color.scale.range"))
                    .collect::<Result<_, _>>()?;
                Some(Named {
                    space,
                    ..Named::listed(colors)
                })
            }
            (Some(Value::String(name)), _) => {
                let Some(place) = DEFAULT_RANGES.iter().position(|known| known == name) else {
                    return Err(format!(
                        "{PATH}.range must be an array of colors or one of {}",
                        DEFAULT_RANGES.join(", ")
                    ));
                };
                match &range.defaults[place] {
                    Some(named) => Some(Named::clone(named)),
                    None => Some(Named {
                        space,
                        ..fit(built_in(place)?)
                    }),
                }
            }
            (Some(_), _) => return Err(format!("{PATH}.range must be an array of colors")),
            (None, Some(scheme)) => Some(Named { space, ..scheme }),
            (None, None) => None,
        };
        if let Some(named) = named {
            let named = Rc::new(named);
            range.scheme = if numbers {
                Scheme::Continuous(named)
            } else {
                Scheme::Discrete(named)
            };
        }
        range.domain = Domain {
            values: None,
            written: None,
            ends: None,
            between: None,
            min: number("domainMin")?,
            max: number("domainMax")?,
            mid: number("domainMid")?,
            zero: flag("zero")?.unwrap_or(false),
        };
        match given("domain") {
            // The rule of the classes holds it.
            Some(_) if range.classes.as_ref().is_some_and(ClassRule::lists_domain) => {}
            None => {}
            Some(Value::Array(values)) if numbers => {
                let ends: Option<Vec<f64>> = values
                    .iter()
                    .map(|value| value.as_f64().filter(|value| value.is_finite()))
                    .collect();
                let sorted = |ends: &[f64]| ends.windows(2).all(|pair| pair[0] <= pair[1]);
                match ends.as_deref() {
                    Some([min, max]) => range.domain.ends = Some((*min, *max)),
                    Some([min, mid, max])
                        if range.dates.is_none()
                            && range.domain.mid.is_none()
                            && sorted(&[*min, *mid, *max]) =>
                    {
                        range.domain.ends = Some((*min, *max));
                        range.domain.between = Some(*mid);
                    }
                    _ => {
                        return Err(format!(
                            "{PATH}.domain must be two numbers, or three in ascending order, for now"
                        ));
                    }
                }
            }
            Some(Value::Array(values)) => {
                if !(1..=MAX_LISTED).contains(&values.len()) {
                    return Err(format!("{PATH}.domain must list 1 to {MAX_LISTED} values"));
                }
                let mut seen = HashSet::new();
                let mut labels = Vec::with_capacity(values.len());
                for value in values {
                    if !(value.is_string() || value.is_number() || value.is_boolean()) {
                        return Err(format!(
                            "{PATH}.domain must list strings, numbers or booleans"
                        ));
                    }
                    let label = super::category_value(value);
                    if seen.insert(label.clone()) {
                        labels.push(label);
                    }
                }
                range.domain.written = Some(values.len()).filter(|count| *count != labels.len());
                range.domain.values = Some(Rc::new(labels));
            }
            Some(_) => return Err(format!("{PATH}.domain must be an array for now")),
        }
        if given("domainMid").is_some() && matches!(range.scheme, Scheme::Ramp | Scheme::Heatmap) {
            range.scheme = Scheme::Diverging;
        }
        Ok(range)
    }

    /// Whether the field is one of numbers.
    pub(in crate::frontend) fn is_continuous(&self) -> bool {
        self.scheme.is_continuous()
    }

    /// Whether the numbers are dates.
    pub(in crate::frontend) fn has_dates(&self) -> bool {
        self.dates.is_some()
    }

    /// Whether the number is below the bins of the scale, which have no color for it.
    pub(in crate::frontend) fn is_below_bins(&self, value: f64) -> bool {
        matches!(&self.classes, Some(ClassRule::Bins(edges)) if edges.first() > Some(&value))
    }

    /// Whether Vega-Lite gives the two fields scales of the same kind, which views can share.
    pub(in crate::frontend) fn is_like(&self, other: &Self) -> bool {
        let has_bins = |range: &Self| range.classes.as_ref().is_some_and(ClassRule::is_binned);
        // Vega-Lite makes one scale of these, which has no color for some of them.
        if self.bins.is_some() && has_bins(other) || has_bins(self) && other.bins.is_some() {
            return true;
        }
        self.is_continuous() == other.is_continuous()
            && self.has_dates() == other.has_dates()
            && has_bins(self) == has_bins(other)
    }

    /// The length of the bins that are the categories.
    pub(super) fn bin_step(&self) -> Option<f64> {
        self.bins.as_ref().map(|bins| bins.step)
    }

    /// The numbers from which the scale starts and at which it ends, over those of the data.
    pub(in crate::frontend) fn ends(&self, data: (f64, f64)) -> (f64, f64) {
        self.dates.as_ref().map_or(data, |dates| dates.domain(data))
    }

    /// The values that the spec lists as the domain of a discrete scale.
    pub(in crate::frontend) fn listed_values(&self) -> Option<&[String]> {
        self.domain.values.as_ref().map(|values| values.as_slice())
    }

    /// Whether the values are colors, without a scale.
    pub(in crate::frontend) fn is_unscaled(&self) -> bool {
        self.scheme == Scheme::Values
    }

    /// The listed values by which the marks of this view stack.
    pub(in crate::frontend) fn stack_values(&self) -> Option<Rc<Vec<String>>> {
        self.domain.values.clone().filter(|_| self.is_nominal)
    }

    /// Whether views with `ranges` give the scale that they share one middle at most.
    pub(in crate::frontend) fn check_shared(ranges: &[Self]) -> Result<(), String> {
        let numbers = ranges.iter().filter(|range| range.is_continuous());
        ClassRule::check_shared(numbers.map(|range| range.classes.as_ref()))?;
        if ranges.windows(2).any(|pair| pair[0].bins != pair[1].bins) {
            return Err(
                "encoding.color.bin of a discrete type cannot share its scale with other \
                 categories or bins yet: give them the same field, sort and bins with one step"
                    .into(),
            );
        }
        // Different domains are joined without their middle.
        let domain = Self::shared(ranges).map(|range| range.domain);
        if domain.is_some_and(|domain| domain.mid.is_some() && domain.between.is_some()) {
            return Err(
                "encoding.color.scale.domainMid with a scale.domain of three numbers in another \
                 view is not supported yet"
                    .into(),
            );
        }
        Ok(())
    }

    /// The range of a scale that views with `ranges` share: that of the first view, or of the
    /// first that names its colors, turned around when any of them is. What the views list as
    /// the domain is joined.
    pub(in crate::frontend) fn shared(ranges: &[Self]) -> Option<Self> {
        let first = ranges.first()?;
        let is_named =
            |range: &&Self| matches!(range.scheme, Scheme::Discrete(_) | Scheme::Continuous(_));
        let named = ranges.iter().find(is_named).unwrap_or(first);
        let lists: Vec<_> = ranges
            .iter()
            .filter_map(|range| range.domain.values.as_ref())
            .collect();
        let values = match lists.as_slice() {
            [] => None,
            [list] => Some(Rc::clone(list)),
            [list, rest @ ..] if rest.iter().all(|other| other == list) => Some(Rc::clone(list)),
            lists => {
                let mut seen = HashSet::new();
                let values = lists.iter().flat_map(|list| list.iter());
                let values = values.filter(|value| seen.insert(value.as_str()));
                Some(Rc::new(values.cloned().collect()))
            }
        };
        let end = |pick: fn(&Domain) -> Option<f64>, join: fn(f64, f64) -> f64| {
            let ends = ranges.iter().filter_map(|range| pick(&range.domain));
            ends.reduce(join)
        };
        let given = |range: &Self| Some((range.domain.ends?, range.domain.between));
        let domains = ranges.iter().filter_map(given);
        let domain = domains.reduce(|domain, next| {
            if domain == next {
                return domain;
            }
            // Different domains are joined without their middle.
            let (one, other) = (domain.0, next.0);
            let min = one.0.min(one.1).min(other.0).min(other.1);
            ((min, one.0.max(one.1).max(other.0).max(other.1)), None)
        });
        let written = ranges.iter().find_map(|range| range.domain.written);
        // Joined lists have no duplicates.
        let written = written.filter(|_| lists.windows(2).all(|pair| pair[0] == pair[1]));
        Some(Self {
            scheme: named.scheme.clone(),
            descending: ranges.iter().any(|range| range.descending),
            reverse: ranges.iter().find_map(|range| range.reverse),
            clamp: ranges.iter().any(|range| range.clamp),
            domain: Domain {
                values,
                written,
                ends: domain.map(|(ends, _)| ends),
                between: domain.and_then(|(_, between)| between),
                min: end(|domain| domain.min, f64::min),
                max: end(|domain| domain.max, f64::max),
                mid: ranges.iter().find_map(|range| range.domain.mid),
                zero: ranges.iter().any(|range| range.domain.zero),
            },
            is_nominal: ranges.iter().all(|range| range.is_nominal),
            classes: ranges.iter().find_map(|range| range.classes.clone()),
            bins: first.bins.clone(),
            defaults: named.defaults.clone(),
            dates: ColorDates::joined(ranges.iter().filter_map(|range| range.dates.as_ref())),
        })
    }

    /// This range for a rect or a map whose colors turned out to be numbers.
    pub(in crate::frontend) fn for_numbers(&self) -> Result<Self, String> {
        if self.listed_values().is_some() {
            return Err("encoding.color.scale.domain needs a type on a field of numbers".into());
        }
        Ok(Self {
            scheme: match &self.scheme {
                Scheme::Discrete(named) => Scheme::Continuous(Rc::clone(named)),
                scheme if scheme.is_continuous() => scheme.clone(),
                _ => Scheme::Heatmap,
            },
            ..self.clone()
        })
    }

    /// Whether the classes of the scale depend on all numbers of the field.
    pub(in crate::frontend) fn needs_numbers(&self) -> bool {
        self.classes.as_ref().is_some_and(ClassRule::needs_numbers)
    }

    /// Give a scale of quantiles the numbers of the field, in ascending order.
    pub(in crate::frontend) fn set_numbers(&mut self, numbers: Rc<Vec<f64>>) {
        if self.needs_numbers() {
            self.classes = Some(ClassRule::Quantile(Some(numbers)));
        }
    }

    /// The scheme, with the colors of `config.range` in place of a default that it replaces.
    fn scheme(&self) -> Scheme {
        let place = self.scheme.default_place();
        match place.and_then(|place| self.defaults[place].as_ref()) {
            Some(named) if self.is_continuous() => Scheme::Continuous(Rc::clone(named)),
            Some(named) => Scheme::Discrete(Rc::clone(named)),
            None => self.scheme.clone(),
        }
    }

    /// The colors of the classes of `rule`.
    fn class_colors(&self, rule: &ClassRule) -> Vec<Color> {
        let count = || rule.color_count(None);
        let mut colors = match &self.scheme() {
            Scheme::Continuous(named) if !named.is_ramp => named.colors.clone(),
            Scheme::Continuous(named) => named.steps(rule.color_count(named.count)),
            Scheme::Heatmap => steps(&YELLOW_GREEN_BLUE, count(), (0.0, 1.0)),
            Scheme::Diverging => {
                let named = parse_scheme(&"blueorange".into());
                let colors = named.map(|named| named.colors).unwrap_or_default();
                steps(&colors, count(), (1.0, 0.0))
            }
            _ => steps(&BLUES, count(), (0.0, 1.0)),
        };
        if self.reverse.unwrap_or(self.descending) {
            colors.reverse();
        }
        colors
    }

    /// The continuous scale over `domain`, for a field of numbers.
    pub(super) fn scale(&self, domain: (f64, f64)) -> Option<ColorScale> {
        let dates = self.dates.as_ref();
        let domain = self.ends(domain);
        if let Some(rule) = self.classes.as_ref().filter(|_| self.is_continuous()) {
            let colors = self.class_colors(rule);
            let (first, last) = self.domain.ends.unwrap_or(domain);
            // Such a scale only has two ends.
            let last = self.domain.between.unwrap_or(last);
            let domain = if self.domain.zero {
                (first.min(0.0), last.max(0.0))
            } else {
                (first, last)
            };
            let classes = rule.classes(colors.len(), domain);
            return Some(ColorScale {
                points: vec![classes.span.0, classes.span.1],
                colors: Colors::Classes(classes, colors),
                extent: (0.0, 1.0),
                clamp: false,
                dates: None,
            });
        }
        let ramp = |colors: &[Color]| Colors::Even(colors.to_vec());
        let scheme = self.scheme();
        let (mut colors, mut extent) = match &scheme {
            Scheme::Category | Scheme::Ordinal | Scheme::Discrete(_) | Scheme::Values => {
                return None;
            }
            Scheme::Ramp => (ramp(&BLUES), (0.0, 1.0)),
            Scheme::Heatmap => (ramp(&YELLOW_GREEN_BLUE), (0.0, 1.0)),
            Scheme::Diverging => {
                let named = parse_scheme(&"blueorange".into()).ok()?;
                (ramp(&named.colors), (1.0, 0.0))
            }
            Scheme::Continuous(named) if named.is_ramp && !named.is_listed => {
                (ramp(&named.colors), named.extent)
            }
            Scheme::Continuous(named) => {
                // Vega ignores the extent of palettes here.
                let extent = match named.is_ramp {
                    true => named.extent,
                    false => (0.0, 1.0),
                };
                (Colors::Listed(named.parts(), named.space), extent)
            }
        };
        let is_reversed = self.reverse.unwrap_or(self.descending);
        let listed_ramp = match &scheme {
            Scheme::Continuous(named) if named.is_ramp && named.is_listed => Some(named),
            _ => None,
        };
        if dates.is_some() {
            // Vega does not take the colors of a time scale from a whole ramp: it has two of
            // them, which leave out the ends of a scheme, and what lies between.
            let space = match &scheme {
                Scheme::Continuous(named) => named.space,
                _ => Space::Hcl,
            };
            let of_ramp = |mut ends: Vec<Color>| {
                if is_reversed {
                    ends.reverse();
                }
                ends.into_iter().map(|color| space.parts(color)).collect()
            };
            let mut pair = match &colors {
                _ if listed_ramp.is_some() => {
                    listed_ramp.map_or_else(Vec::new, |named| of_ramp(named.steps(2)))
                }
                Colors::Listed(listed, _) => {
                    let mut listed = listed.clone();
                    if is_reversed {
                        listed.reverse();
                    }
                    listed
                }
                Colors::Even(ramp) | Colors::Classes(_, ramp) => of_ramp(steps(ramp, 2, extent)),
            };
            pair.truncate(2);
            colors = Colors::Listed(pair, space);
            extent = (0.0, 1.0);
        } else if is_reversed {
            match &mut colors {
                Colors::Even(_) => extent = (extent.1, extent.0),
                Colors::Listed(..) if listed_ramp.is_some() => extent = (extent.1, extent.0),
                // Which of two colors gives what a grey between them lacks changes too.
                Colors::Listed(colors, _) => colors.reverse(),
                Colors::Classes(_, colors) => colors.reverse(),
            }
        }
        Some(ColorScale {
            points: self.domain.points(domain),
            colors,
            extent,
            clamp: self.clamp,
            dates: dates.map(ColorDates::labels),
        })
    }

    /// The colors of the discrete `values`, in the order of the scale's domain unless the
    /// spec lists one. A numeric scale spans `domain`, or the values themselves.
    pub(super) fn palette(&self, values: &[String], domain: Option<(f64, f64)>) -> Vec<Color> {
        if self.is_continuous() {
            let scale = domain
                .or_else(|| numeric_extent(values))
                .and_then(|domain| self.scale(domain));
            let Some(scale) = scale else {
                return vec![INVISIBLE; values.len()];
            };
            return values
                .iter()
                .map(|value| number(value).map_or(INVISIBLE, |value| scale.color(value)))
                .collect();
        }
        if self.is_unscaled() {
            let parsed = values.iter().map(|value| crate::color::parse_color(value));
            return parsed.map(|color| color.unwrap_or(INVISIBLE)).collect();
        }
        let Some(listed) = self.listed_values() else {
            let colors = self.discrete(values.len());
            let count = colors.len().max(values.len());
            return colors.into_iter().cycle().take(count).collect();
        };
        let colors = self.discrete(self.domain.written.unwrap_or(listed.len()));
        let listed = listed.iter().map(String::as_str);
        let listed: HashMap<&str, Color> = listed.zip(colors.iter().copied().cycle()).collect();
        // Other values have no color.
        let color = |value: &String| listed.get(value.as_str()).copied();
        values
            .iter()
            .map(|value| color(value).unwrap_or(INVISIBLE))
            .collect()
    }

    /// The colors of a discrete scale of `count` values, which are used in turn. Only
    /// `reverse` turns them around.
    fn discrete(&self, count: usize) -> Vec<Color> {
        let mut colors = match &self.scheme() {
            Scheme::Discrete(named) if !named.is_ramp => named.colors.clone(),
            Scheme::Discrete(named) => named.steps(named.count.unwrap_or(count)),
            Scheme::Ordinal => steps(&BLUES, count, (0.0, 1.0)),
            _ => VEGALITE_PALETTE.to_vec(),
        };
        if self.reverse == Some(true) {
            colors.reverse();
        }
        colors
    }

    /// Give the series (or slices, or groups) of a parsed chart their colors in this range.
    /// `shared` and `domain` are the domain of a scale shared with other views.
    pub(super) fn recolor(
        &self,
        spec: &mut ChartSpec,
        shared: Option<&[String]>,
        domain: Option<(f64, f64)>,
    ) {
        let listed = self.listed_values();
        if self.scheme() == Scheme::Category && self.reverse != Some(true) && listed.is_none() {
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
        let mut colors = HashMap::with_capacity(names.len());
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
        if let Some(listed) = listed {
            let colors = self.palette(listed, None);
            // The legend shows the listed values, with or without data.
            spec.legend_options.vega_color_domain = listed.iter().cloned().zip(colors).collect();
        }
        if let Some(ramp) = self.ramp(&names, domain) {
            spec.legend_options.vega_color_ramp = Some(ramp);
        }
    }

    /// The color bar of a numeric scale over `domain`, or over the `values`.
    pub(super) fn ramp(
        &self,
        values: &[String],
        domain: Option<(f64, f64)>,
    ) -> Option<crate::ir::VegaColorRamp> {
        let domain = domain.or_else(|| numeric_extent(values))?;
        let scale = self.is_continuous().then(|| self.scale(domain));
        scale.flatten().map(|scale| scale.ramp())
    }
}

/// `count` colors at even distances in the part of a ramp from one place to the other.
fn steps(colors: &[Color], count: usize, (from, to): (f64, f64)) -> Vec<Color> {
    let spaces = count as f64 + 1.0;
    (1..=count.max(1))
        .map(|index| sample(colors, from + (to - from) * index as f64 / spaces))
        .collect()
}

/// The color at `place`, 0 to 1, of the way through `colors`, which are parts of `space`.
fn mix(colors: &[[f64; 4]], space: Space, place: f64) -> Color {
    let last = colors.len() - 1;
    let place = place * last as f64;
    let index = (place.floor() as usize).min(last.saturating_sub(1));
    let (from, to) = (colors[index], colors[(index + 1).min(last)]);
    let t = place - index as f64;
    space.color(std::array::from_fn(|part| {
        let (from, to) = (from[part], to[part]);
        let change = if part == 0 && space == Space::Hcl {
            // The shorter way around the hue circle.
            (to - from + 180.0).rem_euclid(360.0) - 180.0
        } else {
            to - from
        };
        if from.is_nan() {
            // What one side lacks is that of the other.
            to
        } else if to.is_nan() || change == 0.0 {
            from
        } else {
            from + change * t
        }
    }))
}

/// The number that names a series.
fn number(name: &str) -> Option<f64> {
    super::numbers::number(name)?.as_f64()
}

pub(in crate::frontend) fn numeric_extent(values: &[String]) -> Option<(f64, f64)> {
    values
        .iter()
        .filter_map(|value| number(value))
        .map(|value| (value, value))
        .reduce(|(min, max), (value, _)| (min.min(value), max.max(value)))
}

/// A continuous scale of colors.
pub(super) struct ColorScale {
    /// The ends of the domain, in the order of the colors, and the middle point if any.
    points: Vec<f64>,
    colors: Colors,
    /// The places of the ends on the way through the colors, from 0 to 1.
    extent: (f64, f64),
    clamp: bool,
    dates: Option<VegaRampDates>,
}

/// Evenly spaced colors, and how to go from one to the next.
enum Colors {
    Even(Vec<Color>),
    /// The colors of a list as parts of a color space, with their alpha at the end. A part
    /// that a color lacks is `NaN`.
    Listed(Vec<[f64; 4]>, Space),
    /// One color for each class of numbers.
    Classes(VegaClasses, Vec<Color>),
}

/// The color of the class of `value`.
fn class_color(classes: &VegaClasses, colors: &[Color], value: f64) -> Color {
    let color = classes.place(value, colors.len());
    let color = color.and_then(|place| colors.get(place));
    color.copied().unwrap_or(INVISIBLE)
}

impl ColorScale {
    /// The color of `value`. Beyond the domain, the last colors go on changing as they did
    /// unless the scale is clamped.
    pub(super) fn color(&self, value: f64) -> Color {
        if let Colors::Classes(classes, colors) = &self.colors {
            return class_color(classes, colors, value);
        }
        // The share of the way from `from` to `to`; halved, so that it cannot overflow.
        let share = |from: f64, to: f64| {
            let length = to / 2.0 - from / 2.0;
            (length != 0.0).then_some((value / 2.0 - from / 2.0) / length)
        };
        let place = match self.points[..] {
            [from, to] => share(from, to).unwrap_or(0.5),
            [from, mid, to, ..] => {
                let is_first = if mid < from { value > mid } else { value < mid };
                let part = if is_first {
                    share(mid, from).map(|share| -share)
                } else {
                    share(mid, to)
                };
                0.5 + part.unwrap_or(0.0) / 2.0
            }
            _ => 0.5,
        };
        let place = if place.is_nan() { 0.0 } else { place };
        let place = if self.clamp {
            place.clamp(0.0, 1.0)
        } else {
            place
        };
        self.at(place)
    }

    /// The color at `place`, 0 to 1, of the scale.
    fn at(&self, place: f64) -> Color {
        let place = self.extent.0 + (self.extent.1 - self.extent.0) * place;
        match &self.colors {
            Colors::Even(colors) | Colors::Classes(_, colors) => sample(colors, place),
            Colors::Listed(colors, space) => mix(colors, *space, place),
        }
    }

    /// The scale with evenly spaced colors from its smallest to its largest number.
    pub(super) fn ramp(&self) -> VegaColorRamp {
        if let Colors::Classes(classes, colors) = &self.colors {
            return VegaColorRamp {
                min: classes.span.0,
                max: classes.span.1,
                colors: colors.clone(),
                descending: false,
                classes: Some(classes.clone()),
                dates: None,
            };
        }
        let min = self.points.iter().copied().fold(f64::INFINITY, f64::min);
        let max = self.points.iter().copied();
        let max = max.fold(f64::NEG_INFINITY, f64::max);
        let colors = match &self.colors {
            Colors::Even(colors)
                if self.points.len() == 2 && matches!(self.extent, (0.0, 1.0) | (1.0, 0.0)) =>
            {
                let mut colors = colors.clone();
                if (self.points[0] > self.points[1]) != (self.extent == (1.0, 0.0)) {
                    colors.reverse();
                }
                colors
            }
            _ => (0..=EVEN_STEPS)
                .map(|step| step as f64 / EVEN_STEPS as f64)
                .map(|place| {
                    if min == max {
                        self.at(place)
                    } else {
                        self.color(min * (1.0 - place) + max * place)
                    }
                })
                .collect(),
        };
        VegaColorRamp {
            min,
            max,
            colors,
            descending: self.points[0] > self.points[self.points.len() - 1],
            classes: None,
            dates: self.dates.clone(),
        }
    }
}

fn parse_listed_color(color: &Value, path: &str) -> Result<Color, String> {
    color
        .as_str()
        .and_then(crate::color::parse_color)
        .ok_or_else(|| format!("{path} must list valid CSS colors"))
}

/// The colors that Vega has for a member of `config.range`.
fn built_in(place: usize) -> Result<Named, String> {
    let scheme = match DEFAULT_RANGES[place] {
        "category" => Value::from("tableau10"),
        "heatmap" => Value::from("yellowgreenblue"),
        "diverging" => serde_json::json!({"name": "blueorange", "extent": [1, 0]}),
        _ => Value::from("blues"),
    };
    parse_scheme(&scheme)
}

/// A member of `config.range`: a list of colors, or `{scheme, count, extent}`.
fn parse_default(name: &str, value: &Value) -> Result<Named, String> {
    let path = format!("config.range.{name}");
    let list = |colors: &[Value], path: &str, least: usize| {
        if !(least..=MAX_LISTED).contains(&colors.len()) {
            return Err(format!("{path} must list {least} to {MAX_LISTED} colors"));
        }
        let colors = colors.iter().map(|color| parse_listed_color(color, path));
        colors.collect::<Result<Vec<_>, _>>()
    };
    let scheme = match value {
        Value::Array(colors) => {
            // Scales of numbers mix two of them.
            let is_discrete = matches!(name, "category" | "ordinal");
            let least = if is_discrete { 1 } else { 2 };
            return list(colors, &path, least).map(Named::listed);
        }
        Value::Object(scheme) => scheme,
        _ => {
            return Err(format!(
                "{path} must be an array of colors or an object with a scheme"
            ));
        }
    };
    super::check_object(scheme, &["scheme", "count", "extent"], &path)?;
    // Vega runs through listed colors as through those of a scheme.
    let listed = match scheme.get("scheme") {
        Some(Value::Array(colors)) => Some(list(colors, &format!("{path}.scheme"), 2)?),
        _ => None,
    };
    let mut named = Map::from_iter([(
        "name".to_owned(),
        match &listed {
            Some(_) => "blues".into(),
            None => scheme.get("scheme").cloned().unwrap_or_default(),
        },
    )]);
    for key in ["count", "extent"] {
        named.extend(scheme.get(key).map(|value| (key.to_owned(), value.clone())));
    }
    let named = parse_scheme(&Value::Object(named)).map_err(|error| {
        let error = error.replace(
            "encoding.color.scale.scheme.name",
            &format!("{path}.scheme"),
        );
        let error = error.replace("encoding.color.scale.scheme.", &format!("{path}."));
        error.replace("encoding.color.scale.scheme", &format!("{path}.scheme"))
    })?;
    Ok(match listed {
        Some(colors) => Named {
            colors,
            is_listed: true,
            ..named
        },
        None => named,
    })
}

/// Check a member of `config.range`, and write its listed colors in a short way.
pub(super) fn tidy_default(name: &str, value: &mut Value) -> Result<(), String> {
    let named = parse_default(name, value)?;
    let listed = match value {
        Value::Object(scheme) => scheme.get_mut("scheme"),
        listed => Some(listed),
    };
    if let Some(Value::Array(listed)) = listed {
        let colors = named.colors.iter();
        *listed = colors
            .map(|Color { r, g, b, a }| Value::from(format!("rgba({r},{g},{b},{a})")))
            .collect();
    }
    Ok(())
}

/// The colors of `config.range` that came with the channel.
fn read_defaults(
    channel: &Value,
    space: Space,
) -> Result<[Option<Rc<Named>>; DEFAULT_RANGES.len()], String> {
    let mut defaults = <[Option<Rc<Named>>; DEFAULT_RANGES.len()]>::default();
    let Some(given) = channel.get(super::range_config::DEFAULTS_KEY) else {
        return Ok(defaults);
    };
    for (name, slot) in DEFAULT_RANGES.iter().zip(&mut defaults) {
        if let Some(value) = given.get(*name) {
            let named = parse_default(name, value)?;
            *slot = Some(Rc::new(Named { space, ..named }));
        }
    }
    Ok(defaults)
}

/// The colors of a scheme that a scale of classes or dates takes.
fn range_fit(classes: Option<&ClassRule>, has_dates: bool, scheme: &Named) -> Named {
    let mut scheme = scheme.clone();
    if scheme.is_ramp || scheme.is_listed {
        return scheme;
    }
    if let Some(classes) = classes {
        scheme.colors.truncate(classes.color_count(scheme.count));
    }
    // Vega takes two colors for dates, before it turns them around.
    if has_dates {
        scheme.colors.truncate(2);
    }
    scheme
}

/// `scale.scheme`: a name, or `{name, count, extent}`.
fn parse_scheme(scheme: &Value) -> Result<Named, String> {
    const PATH: &str = "encoding.color.scale.scheme";
    let (name, count, extent) = match scheme {
        Value::String(name) => (name, None, None),
        Value::Object(scheme) => {
            super::check_object(scheme, &["name", "count", "extent"], PATH)?;
            let given = |key: &str| scheme.get(key).filter(|value| !value.is_null());
            let name = match given("name") {
                Some(Value::String(name)) => name,
                _ => return Err(format!("{PATH}.name must be a string")),
            };
            (name, given("count"), given("extent"))
        }
        _ => return Err(format!("{PATH} must be a name or an object")),
    };
    let lower = name.to_ascii_lowercase();
    let find = |table: &[(&str, &'static str)]| {
        let place = table.binary_search_by(|(name, _)| (*name).cmp(&lower));
        place.ok().map(|place| table[place].1)
    };
    let (colors, is_ramp) = match (find(DISCRETE), find(CONTINUOUS)) {
        (Some(colors), _) => (colors, false),
        (None, Some(colors)) => (colors, true),
        (None, None) => {
            let name = crate::temporal::bounded_error_fragment(name);
            return Err(format!("{PATH} {name} is not a color scheme of Vega"));
        }
    };
    let count = match count {
        None => None,
        Some(count) => Some(
            count
                .as_f64()
                .filter(|count| count.fract() == 0.0)
                .map(|count| count as usize)
                .filter(|count| (1..=MAX_LISTED).contains(count))
                .ok_or_else(|| format!("{PATH}.count must be from 1 to {MAX_LISTED}"))?,
        ),
    };
    let extent = match extent {
        None => (0.0, 1.0),
        Some(extent) => {
            let part = |index: usize| {
                let part = extent.get(index)?.as_f64()?;
                (0.0..=1.0).contains(&part).then_some(part)
            };
            part(0)
                .zip(part(1))
                .filter(|_| extent.as_array().is_some_and(|extent| extent.len() == 2))
                .ok_or_else(|| format!("{PATH}.extent must be two numbers from 0 to 1"))?
        }
    };
    let digits = colors.as_bytes().chunks(6);
    let colors = digits
        .filter_map(|digits| u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok())
        .map(rgb)
        .collect();
    Ok(Named {
        colors,
        is_listed: false,
        is_ramp,
        count,
        extent,
        space: Space::Hcl,
    })
}

/// The color of `value`; the middle of the ramp when its domain is a single value.
pub(super) fn color_at(ramp: &VegaColorRamp, value: f64) -> Color {
    if let Some(classes) = &ramp.classes {
        return class_color(classes, &ramp.colors, value);
    }
    let range = ramp.max - ramp.min;
    let position = if range == 0.0 {
        0.5
    } else {
        super::normalize_quantitative_value(value, ramp.min, ramp.max, range)
    };
    sample(&ramp.colors, position)
}

/// The D50 white point of d3-color's CIELAB.
const WHITE: [f64; 3] = [0.96422, 1.0, 0.82521];

/// The hue in degrees, chroma and luminance of `color`, as d3-color has them. A grey has no
/// hue (`NaN`).
fn hcl(color: Color) -> [f64; 3] {
    let [r, g, b] = [color.r, color.g, color.b].map(|part| {
        let part = f64::from(part) / 255.0;
        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    });
    let [x, y, z] = [
        (0.436_074_7 * r + 0.385_064_9 * g + 0.143_080_4 * b) / WHITE[0],
        (0.222_504_5 * r + 0.716_878_6 * g + 0.060_616_9 * b) / WHITE[1],
        (0.013_932_2 * r + 0.097_104_5 * g + 0.714_173_3 * b) / WHITE[2],
    ]
    .map(|part| {
        if part > (6.0_f64 / 29.0).powi(3) {
            part.cbrt()
        } else {
            part / (3.0 * (6.0_f64 / 29.0).powi(2)) + 4.0 / 29.0
        }
    });
    if color.r == color.g && color.g == color.b {
        // Black and white have no chroma either: they fade without it.
        let chroma = if matches!(color.r, 0 | 255) {
            f64::NAN
        } else {
            0.0
        };
        return [f64::NAN, chroma, 116.0 * y - 16.0];
    }
    let (a, b) = (500.0 * (x - y), 200.0 * (y - z));
    [b.atan2(a).to_degrees(), a.hypot(b), 116.0 * y - 16.0]
}

fn from_hcl([hue, chroma, luminance]: [f64; 3]) -> Color {
    let (sin, cos) = hue.to_radians().sin_cos();
    let y = (luminance + 16.0) / 116.0;
    let mut xyz = [y + chroma * cos / 500.0, y, y - chroma * sin / 200.0];
    for (part, white) in xyz.iter_mut().zip(WHITE) {
        *part = white
            * if *part > 6.0 / 29.0 {
                part.powi(3)
            } else {
                3.0 * (6.0_f64 / 29.0).powi(2) * (*part - 4.0 / 29.0)
            };
    }
    let [x, y, z] = xyz;
    let [r, g, b] = [
        3.133_856_1 * x - 1.616_866_7 * y - 0.490_614_6 * z,
        -0.978_768_4 * x + 1.916_141_5 * y + 0.033_454_0 * z,
        0.071_945_3 * x - 0.228_991_4 * y + 1.405_242_7 * z,
    ]
    .map(|part| {
        let part = if part <= 0.003_130_8 {
            12.92 * part
        } else {
            1.055 * part.powf(1.0 / 2.4) - 0.055
        };
        (255.0 * part).round().clamp(0.0, 255.0) as u8
    });
    Color { r, g, b, a: 1.0 }
}

/// The color at `position` (0 to 1) of evenly spaced `colors`. Other positions prolong the
/// first or the last step.
fn sample(colors: &[Color], position: f64) -> Color {
    let last = colors.len() - 1;
    let position = if position.is_nan() {
        0.0
    } else {
        position * last as f64
    };
    // Negative and huge numbers saturate.
    let index = (position.floor() as usize).min(last.saturating_sub(1));
    let (from, to) = (colors[index], colors[(index + 1).min(last)]);
    let t = position - index as f64;
    // Equal parts stay the same however far the position is.
    let mix = |from: f64, to: f64| {
        if from == to {
            from
        } else {
            from + (to - from) * t
        }
    };
    let part = |from: u8, to: u8| mix(f64::from(from), f64::from(to)).round() as u8;
    Color {
        r: part(from.r, to.r),
        g: part(from.g, to.g),
        b: part(from.b, to.b),
        a: mix(f64::from(from.a), f64::from(to.a)).clamp(0.0, 1.0) as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn range(scheme: Scheme) -> ColorRange {
        ColorRange {
            is_nominal: matches!(scheme, Scheme::Category),
            scheme,
            ..ColorRange::default()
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
        let shared = |ranges: [&ColorRange; 2]| ColorRange::shared(&ranges.map(Clone::clone));
        let (nominal, ordinal) = (range(Scheme::Category), range(Scheme::Ordinal));
        let scheme = |range: &ColorRange| Some(range.scheme.clone());
        let shared_scheme = |ranges| scheme(&shared(ranges)?);
        assert_eq!(shared_scheme([&nominal, &ordinal]), scheme(&nominal));
        assert_eq!(shared_scheme([&ordinal, &nominal]), scheme(&ordinal));
        let named = json!({"type":"ordinal","scale":{"scheme":"tableau10"}});
        let named = of("line", named);
        assert!(matches!(named.scheme, Scheme::Discrete(_)));
        assert_eq!(shared_scheme([&ordinal, &named]), scheme(&named));
        let numbers = json!({"type":"quantitative","scale":{"scheme":"tableau10"}});
        let ramp = of("bar", numbers).scale((0.0, 1.0)).unwrap();
        // From Vega 6.
        for (position, color) in [
            (0.0, rgb(0x4c78a8)),
            (0.05, rgb(0xc866b5)),
            (0.25, rgb(0xbf8334)),
            (0.5, rgb(0x9dba3b)),
            (1.0, rgb(0xbab0ac)),
        ] {
            let actual = ramp.color(position);
            for (actual, color) in [
                (actual.r, color.r),
                (actual.g, color.g),
                (actual.b, color.b),
            ] {
                assert!(actual.abs_diff(color) <= 2, "{position}: {actual} {color}");
            }
        }
        let up = of("bar", json!({"type":"quantitative"}));
        let down = of("circle", json!({"type":"quantitative","sort":"descending"}));
        assert_eq!(shared([&up, &down]), Some(down.clone()));
        assert_eq!(ColorRange::shared(&[]), None);
        let ramp = down.scale((0.0, 1.0)).unwrap();
        assert_eq!((ramp.color(0.0), ramp.color(1.0)), (BLUES[10], BLUES[0]));
    }

    #[test]
    fn numbers_interpolate_between_the_scheme_colors() {
        let ramp = range(Scheme::Heatmap).scale((4.0, 31.0)).unwrap();
        assert_eq!(ramp.color(4.0), YELLOW_GREEN_BLUE[0]);
        assert_eq!(ramp.color(31.0), YELLOW_GREEN_BLUE[10]);
        assert_eq!(ramp.color(6.0), rgb(0xe0f3b6));
        let single = range(Scheme::Ramp).scale((3.0, 3.0)).unwrap();
        assert_eq!(single.color(3.0), BLUES[5]);
        let wide = range(Scheme::Ramp).scale((-f64::MAX, f64::MAX)).unwrap();
        assert_eq!(wide.color(0.0), BLUES[5]);
    }

    /// The expected colors are those of Vega 6.4.
    #[test]
    fn listed_colors_keep_alpha_and_borrow_what_greys_lack() {
        let scale = |scale: Value| {
            let channel = json!({"field": "n", "type": "quantitative", "scale": scale});
            ColorRange::of("bar", &channel).scale((0.0, 10.0)).unwrap()
        };
        let rgba = |color: Color| (color.r, color.g, color.b, (color.a * 100.0).round() as u8);
        for space in ["hcl", "rgb"] {
            let faint = scale(json!({"range": ["transparent", "red"], "interpolate": space}));
            assert_eq!(rgba(faint.color(5.0)), (255, 0, 0, 50), "{space}");
        }
        let mixed = scale(json!({"range": ["rgba(255,0,0,0.2)", "rgba(0,0,255,0.9)"]}));
        assert_eq!(rgba(mixed.color(3.0)), (255, 0, 84, 41));
        let middle = |black: &str| {
            let range = json!({"range": ["red", black, "blue"], "domainMid": 5, "reverse": true});
            rgba(scale(range).color(5.0))
        };
        assert_eq!(middle("white"), (255, 178, 123, 100));
        assert_eq!(middle("black"), (89, 0, 0, 100));
        // The first two numbers of the domain tell its direction.
        let beyond = scale(json!({"domain": [10, 0], "domainMid": 20}));
        assert_eq!(rgba(beyond.color(4.0)), (251, 191, 116, 100));
        // Colors far beyond the domain are still colors.
        let tiny = scale(json!({"domain": [0, 1e-300]}));
        assert_eq!(tiny.color(5.0).a, 1.0);
    }

    #[test]
    fn a_shared_scale_keeps_the_colors_that_a_view_names() {
        let of = |scale: Value| {
            let channel = json!({"field": "n", "type": "quantitative", "scale": scale});
            ColorRange::of("bar", &channel)
        };
        let color = |ranges: &[ColorRange]| {
            let shared = ColorRange::shared(ranges).unwrap();
            shared.scale((0.0, 10.0)).unwrap().color(0.0)
        };
        let diverging = of(json!({"domainMid": 5}));
        let named = [diverging.clone(), of(json!({"scheme": "viridis"}))];
        assert_eq!(color(&named), rgb(0x440154));
        assert_eq!(color(&[of(json!({})), diverging]), BLUES[0]);
        let ends = [
            of(json!({"domain": [0, 1, 10]})),
            of(json!({"domain": [0, 20]})),
        ];
        let shared = ColorRange::shared(&ends).unwrap();
        assert_eq!(shared.domain.points((0.0, 1.0)), [0.0, 20.0]);
    }

    #[test]
    fn repeated_values_of_a_domain_count_as_steps() {
        let channel = json!({
            "field": "s", "type": "ordinal", "scale": {"domain": ["y", "y", "x", "z", "w"]}
        });
        let values = ["y", "x"].map(String::from);
        let colors = ColorRange::of("bar", &channel).palette(&values, None);
        let steps = range(Scheme::Ordinal).discrete(5);
        assert_eq!(colors, steps[..2]);
    }
}
