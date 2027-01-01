use super::vegalite::axis::PositionAxes;
use super::vegalite::color_range::ColorRange;
use super::vegalite::composed_legends::LeafLegends;
use super::vegalite::guides::LegendContext;
use super::vegalite::legend::ColorLegend;
use super::vegalite::scale::PositionScales;
use super::vegalite::view_size::ViewDefaults;
use crate::ir::{ChartJsTitleAlign, VegaTitle};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// The keys that make a node a composition of views.
const COMPOSITION_OPERATORS: [&str; 4] = ["layer", "hconcat", "vconcat", "concat"];
/// Pixels between concatenated views by default.
const DEFAULT_SPACING: f64 = 20.0;

#[derive(Debug, PartialEq)]
enum ExpandedCompositionNode<'v> {
    Unit(Box<ExpandedUnitSpec<'v>>),
    Layer(ExpandedCompositionContainer<'v>),
    Concat(ExpandedCompositionContainer<'v>),
}

#[derive(Debug, PartialEq)]
struct ExpandedCompositionContainer<'v> {
    path: String,
    /// The container without its data, with an empty list of views.
    raw_spec: Value,
    children: Vec<ExpandedCompositionNode<'v>>,
    /// How the children divide the data of one view.
    facet: Option<ExpandedFacet<'v>>,
    effective_width: Option<Value>,
    effective_height: Option<Value>,
}

#[derive(Debug, PartialEq)]
struct ExpandedFacet<'v> {
    facet: crate::ir::VegaFacet,
    /// The view with the whole data, by which the shared scales are ordered.
    whole: Option<Box<ExpandedCompositionNode<'v>>>,
}

#[derive(Debug, PartialEq)]
struct ExpandedUnitSpec<'v> {
    effective_spec: Value,
    /// The spec before `effective_spec` had its encoding aggregates applied and its missing
    /// values dropped, when it has any: a shared scale sorts by the records, not by the
    /// drawn rows, and views of one table must still be recognized as such.
    raw_spec: Option<RawUnitSpec<'v>>,
    /// Read before aggregates rename the fields.
    position_axes: PositionAxes,
    position_scales: PositionScales,
    path: String,
    /// What the unit says about its legends, read before its channels are rewritten.
    legends: LegendContext,
    color_legend: ColorLegend,
    /// The rows of all parts of a facet, for a view of one part that draws by them.
    whole_rows: Option<Rc<Vec<serde_json::Map<String, Value>>>>,
    /// The largest total of the centered stacks in all parts of a facet.
    stack_total: Option<f64>,
    /// Whether the values on x and y are shares, read before the aggregates.
    share_axes: [bool; 2],
}

/// A unit spec apart from its data, which may be a large table that many views share.
#[derive(Debug, PartialEq)]
struct RawUnitSpec<'v> {
    /// Has a placeholder for the data.
    spec: Value,
    data: Option<Cow<'v, Value>>,
}

impl ExpandedUnitSpec<'_> {
    /// How the sides of the view are sized. The parts of a facet share the scale of an
    /// offset channel.
    fn sizing(&self, defaults: ViewDefaults, strict: bool) -> Result<UnitSizing, String> {
        let spec = &self.effective_spec;
        let rows = self.whole_rows.as_deref().map(Vec::as_slice);
        super::vegalite::view_size::part_sizing(
            spec,
            &self.position_scales.bands(),
            rows,
            defaults,
            strict,
        )
        .map_err(|error| prefix_path(&self.path, error))
    }
}

#[derive(Debug, Default, PartialEq)]
struct CompositionBudget {
    views: usize,
    rows: usize,
    text_bytes: usize,
    font_attribute_bytes: usize,
}

#[derive(Clone, Debug, Default)]
struct VegaInheritedSpec<'v> {
    data: Option<&'v Value>,
    encoding: Option<Value>,
    width: Option<Value>,
    height: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct ResolvedScaleInput {
    leaf_scales: BTreeMap<String, crate::ir::VegaLeafScaleDomains>,
    node_resolve: BTreeMap<String, crate::ir::VegaCompositionResolve>,
    /// The label order of each discrete scale that several leaves share, by the channel
    /// and the path of the outermost node sharing it.
    shared_orders: BTreeMap<(&'static str, String), Vec<String>>,
    /// The default colors of the views whose color scale is shared.
    color_ranges: BTreeMap<String, ColorRange>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct VegaUnitScaleOverrides {
    /// The symbols of the values of `encoding.shape`.
    pub(super) shapes: Rc<super::vegalite::shape::Shapes>,
    pub(super) color_categories: Option<Vec<String>>,
    pub(super) color_numeric_domain: Option<(f64, f64)>,
    pub(super) size_numeric_domain: Option<(f64, f64)>,
    pub(super) opacity_numeric_domain: Option<(f64, f64)>,
    /// The default colors of the unit's color field.
    pub(super) color_range: ColorRange,
    /// The values that `encoding.color.scale.domain` of the unit lists, which order its stacks.
    pub(super) stack_values: Option<Rc<Vec<String>>>,
    /// The steps between categories on x and y.
    pub(super) steps: Option<(f64, f64)>,
    /// The rows of all parts of a facet, of which the unit draws one.
    pub(super) whole_rows: Option<Rc<Vec<serde_json::Map<String, Value>>>>,
    /// The largest total of the centered stacks in those parts.
    pub(super) stack_total: Option<f64>,
    /// Whether the values on x and y are shares, also where aggregates left one row each.
    pub(super) share_axes: [bool; 2],
}

impl VegaUnitScaleOverrides {
    pub(super) fn from_domains(domains: &crate::ir::VegaLeafScaleDomains) -> Self {
        use crate::ir::VegaScaleDomain;
        let mut overrides = Self::default();
        match &domains.color {
            Some(VegaScaleDomain::Categories(categories)) => {
                overrides.color_categories = Some(categories.clone());
            }
            Some(VegaScaleDomain::Numeric { min, max }) => {
                overrides.color_numeric_domain = Some((*min, *max));
            }
            Some(VegaScaleDomain::Temporal { .. }) | None => {}
        }
        if let Some(VegaScaleDomain::Numeric { min, max }) = &domains.size {
            overrides.size_numeric_domain = Some((*min, *max));
        }
        if let Some(VegaScaleDomain::Numeric { min, max }) = &domains.opacity {
            overrides.opacity_numeric_domain = Some((*min, *max));
        }
        overrides
    }

    /// The numbers that the shared scale of colors covers, also where they are listed.
    pub(super) fn color_extent(&self) -> Option<(f64, f64)> {
        self.color_numeric_domain.or_else(|| {
            super::vegalite::color_range::numeric_extent(self.color_categories.as_deref()?)
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct ResolveOverrides {
    x_scale: Option<crate::ir::VegaResolutionMode>,
    y_scale: Option<crate::ir::VegaResolutionMode>,
    color_scale: Option<crate::ir::VegaResolutionMode>,
    size_scale: Option<crate::ir::VegaResolutionMode>,
    opacity_scale: Option<crate::ir::VegaResolutionMode>,
    x_axis: Option<crate::ir::VegaResolutionMode>,
    y_axis: Option<crate::ir::VegaResolutionMode>,
    color_legend: Option<crate::ir::VegaResolutionMode>,
    size_legend: Option<crate::ir::VegaResolutionMode>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RawScaleType {
    Categories,
    Numeric,
    Temporal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RawCategoryValueType {
    String,
    Number,
    Boolean,
}

#[derive(Clone, Debug)]
struct RawUnitScales {
    domains: crate::ir::VegaLeafScaleDomains,
    color_range: ColorRange,
    kinds: BTreeMap<&'static str, RawScaleType>,
    mark: String,
    category_values: BTreeMap<&'static str, Vec<(String, RawCategoryValueType)>>,
    /// The leaf's own order of each discrete channel its parser sorts.
    orders: BTreeMap<&'static str, Vec<String>>,
    /// The channel of a stacked measure.
    stacked: Option<&'static str>,
}

#[derive(Clone, Debug)]
enum ResolvedRawNode {
    Unit {
        path: String,
        scales: Box<RawUnitScales>,
    },
    Layer {
        path: String,
        resolve: crate::ir::VegaCompositionResolve,
        children: Vec<ResolvedRawNode>,
    },
    Concat {
        path: String,
        resolve: crate::ir::VegaCompositionResolve,
        children: Vec<ResolvedRawNode>,
        /// That of [`ExpandedFacet::whole`].
        whole: Option<Box<ResolvedRawNode>>,
    },
}

#[cfg(test)]
fn resolve_raw_color_size_scales(
    node: &ExpandedCompositionNode,
) -> Result<ResolvedScaleInput, String> {
    resolve_raw_color_size_scales_with_limits(
        node,
        &crate::guard::InputLimits::default(),
        &super::vegalite::timeunit::ColorTimeKeys::default(),
    )
}

fn resolve_raw_color_size_scales_with_limits(
    node: &ExpandedCompositionNode,
    limits: &crate::guard::InputLimits,
    time_keys: &super::vegalite::timeunit::ColorTimeKeys,
) -> Result<ResolvedScaleInput, String> {
    let mut output = ResolvedScaleInput::default();
    let tree = resolve_raw_node(node, &mut output, limits)?;
    validate_shared_channel_types(&tree, limits)?;
    collect_shared_orders(
        node,
        &tree,
        &[],
        &mut output.shared_orders,
        limits,
        time_keys,
    );

    let mut color_inherited = None;
    let mut size_inherited = None;
    let mut opacity_inherited = None;
    assign_leaf_domains(
        &tree,
        &mut color_inherited,
        &mut size_inherited,
        &mut opacity_inherited,
        &output.shared_orders,
        &mut output.leaf_scales,
        limits,
    )?;
    assign_color_ranges(&tree, None, &mut output.color_ranges);
    Ok(output)
}

fn resolve_raw_node(
    node: &ExpandedCompositionNode,
    output: &mut ResolvedScaleInput,
    limits: &crate::guard::InputLimits,
) -> Result<ResolvedRawNode, String> {
    match node {
        ExpandedCompositionNode::Unit(unit) => {
            let mut scales = raw_unit_scales(&unit.effective_spec, &unit.path, limits)?;
            for channel in unit.position_scales.pixels() {
                // Pixels are no part of a shared scale.
                scales.kinds.remove(channel);
                match channel {
                    "x" => scales.domains.x = None,
                    _ => scales.domains.y = None,
                }
            }
            scales.color_range = unit.legends.color_range();
            if scales.color_range.is_unscaled() {
                scales.domains.color = None;
                scales.kinds.remove("color");
            }
            if scales.kinds.get("color") == Some(&RawScaleType::Numeric) {
                // The channel may leave its type to the data.
                let range = scales.color_range.for_numbers();
                scales.color_range = range.map_err(|error| prefix_path(&unit.path, error))?;
            }
            // Marks other than heatmaps list the numbers of their colors.
            if scales.color_range.is_continuous()
                && scales.kinds.get("color") == Some(&RawScaleType::Categories)
            {
                let extent = match &scales.domains.color {
                    Some(crate::ir::VegaScaleDomain::Categories(values)) => {
                        super::vegalite::color_range::numeric_extent(values)
                    }
                    _ => None,
                };
                scales.domains.color =
                    extent.map(|(min, max)| crate::ir::VegaScaleDomain::Numeric { min, max });
                scales.kinds.insert("color", RawScaleType::Numeric);
                scales.category_values.remove("color");
                scales.orders.remove("color");
            }
            // The scale of dates may go farther than the numbers of the data.
            if let Some(crate::ir::VegaScaleDomain::Numeric { min, max }) =
                &mut scales.domains.color
            {
                (*min, *max) = scales.color_range.ends((*min, *max));
            }
            Ok(ResolvedRawNode::Unit {
                path: unit.path.clone(),
                scales: Box::new(scales),
            })
        }
        ExpandedCompositionNode::Layer(container) => {
            resolve_raw_container(container, &container.children, "layer", output, limits)
        }
        ExpandedCompositionNode::Concat(container) => {
            let operator = if container.facet.is_some() {
                "facet"
            } else {
                "concat"
            };
            resolve_raw_container(container, &container.children, operator, output, limits)
        }
    }
}

fn resolve_raw_container(
    container: &ExpandedCompositionContainer,
    children: &[ExpandedCompositionNode],
    operator: &str,
    output: &mut ResolvedScaleInput,
    limits: &crate::guard::InputLimits,
) -> Result<ResolvedRawNode, String> {
    // Vega-Lite does not hand a `resolve` down to nested compositions.
    let own = parse_resolve_overrides(container.raw_spec.get("resolve"), &container.path)?;
    let mut resolve = resolved_modes(operator, own, &container.path)?;
    let mut resolved_children = Vec::with_capacity(children.len());
    for child in children {
        resolved_children.push(resolve_raw_node(child, output, limits)?);
    }
    if resolve.color_scale == crate::ir::VegaResolutionMode::Shared {
        let mut ranges = Vec::new();
        for child in &resolved_children {
            collect_color_ranges(child, &mut ranges);
        }
        // Vega-Lite does not share a scale between numbers, dates and categories.
        if ranges.windows(2).any(|pair| !pair[0].is_like(&pair[1])) {
            resolve.color_scale = crate::ir::VegaResolutionMode::Independent;
            resolve.color_legend = crate::ir::VegaResolutionMode::Independent;
        } else {
            ColorRange::check_shared(&ranges)
                .map_err(|error| prefix_path(&container.path, error))?;
        }
    }
    output.node_resolve.insert(container.path.clone(), resolve);
    let path = container.path.clone();
    Ok(match operator {
        "layer" => ResolvedRawNode::Layer {
            path,
            resolve,
            children: resolved_children,
        },
        "concat" | "facet" => ResolvedRawNode::Concat {
            path,
            resolve,
            children: resolved_children,
            whole: container
                .facet
                .as_ref()
                .and_then(|facet| facet.whole.as_deref())
                .map(|whole| {
                    // It is not drawn, so its scales belong nowhere else.
                    let mut unused = ResolvedScaleInput::default();
                    resolve_raw_node(whole, &mut unused, limits).map(Box::new)
                })
                .transpose()?,
        },
        _ => unreachable!("operator comes from fixed list"),
    })
}

fn parse_resolve_overrides(value: Option<&Value>, path: &str) -> Result<ResolveOverrides, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(ResolveOverrides::default());
    };
    let resolve_path = format!("{}.resolve", path_or_root(path));
    let object = value
        .as_object()
        .ok_or_else(|| format!("{resolve_path} must be an object"))?;
    for key in object.keys() {
        if !["scale", "axis", "legend"].contains(&key.as_str()) {
            return Err(format!("{resolve_path}.{key} is not supported"));
        }
    }
    let mut result = ResolveOverrides::default();
    if let Some(scale) = object.get("scale").filter(|value| !value.is_null()) {
        let scale = scale
            .as_object()
            .ok_or_else(|| format!("{resolve_path}.scale must be an object"))?;
        for (channel, value) in scale {
            let target = match channel.as_str() {
                "x" => &mut result.x_scale,
                "y" => &mut result.y_scale,
                "color" => &mut result.color_scale,
                "size" => &mut result.size_scale,
                "opacity" => &mut result.opacity_scale,
                _ => return Err(format!("{resolve_path}.scale.{channel} is not supported")),
            };
            *target = Some(parse_resolve_mode(
                value,
                &format!("{resolve_path}.scale.{channel}"),
            )?);
        }
    }
    if let Some(axis) = object.get("axis").filter(|value| !value.is_null()) {
        let axis = axis
            .as_object()
            .ok_or_else(|| format!("{resolve_path}.axis must be an object"))?;
        for (channel, value) in axis {
            let target = match channel.as_str() {
                "x" => &mut result.x_axis,
                "y" => &mut result.y_axis,
                _ => return Err(format!("{resolve_path}.axis.{channel} is not supported")),
            };
            *target = Some(parse_resolve_mode(
                value,
                &format!("{resolve_path}.axis.{channel}"),
            )?);
        }
    }
    if let Some(legend) = object.get("legend").filter(|value| !value.is_null()) {
        let legend = legend
            .as_object()
            .ok_or_else(|| format!("{resolve_path}.legend must be an object"))?;
        for (channel, value) in legend {
            let target = match channel.as_str() {
                "color" => &mut result.color_legend,
                "size" => &mut result.size_legend,
                _ => return Err(format!("{resolve_path}.legend.{channel} is not supported")),
            };
            *target = Some(parse_resolve_mode(
                value,
                &format!("{resolve_path}.legend.{channel}"),
            )?);
        }
    }
    Ok(result)
}

fn parse_resolve_mode(value: &Value, path: &str) -> Result<crate::ir::VegaResolutionMode, String> {
    match value.as_str() {
        Some("shared") => Ok(crate::ir::VegaResolutionMode::Shared),
        Some("independent") => Ok(crate::ir::VegaResolutionMode::Independent),
        _ => Err(format!("{path} must be \"shared\" or \"independent\"")),
    }
}

fn resolved_modes(
    operator: &str,
    overrides: ResolveOverrides,
    path: &str,
) -> Result<crate::ir::VegaCompositionResolve, String> {
    use crate::ir::VegaResolutionMode::{Independent, Shared};
    let is_layer = operator == "layer";
    // The views of a facet share their scales and axes like layers.
    let shares = is_layer || operator == "facet";
    let x_scale = overrides
        .x_scale
        .unwrap_or(if shares { Shared } else { Independent });
    let y_scale = overrides
        .y_scale
        .unwrap_or(if shares { Shared } else { Independent });
    let color_scale = overrides.color_scale.unwrap_or(Shared);
    let size_scale = overrides.size_scale.unwrap_or(Shared);
    let opacity_scale = overrides.opacity_scale.unwrap_or(Shared);
    let x_axis = overrides.x_axis.unwrap_or(if x_scale == Independent {
        Independent
    } else if shares {
        Shared
    } else {
        Independent
    });
    let y_axis = overrides.y_axis.unwrap_or(if y_scale == Independent {
        Independent
    } else if shares {
        Shared
    } else {
        Independent
    });
    let color_legend = overrides
        .color_legend
        .unwrap_or(if color_scale == Independent {
            Independent
        } else {
            Shared
        });
    let size_legend = overrides
        .size_legend
        .unwrap_or(if size_scale == Independent {
            Independent
        } else {
            Shared
        });
    if !shares && (x_axis == Shared || y_axis == Shared) {
        return Err(format!(
            "{}.resolve.axis shared is not supported for concat nodes",
            path_or_root(path)
        ));
    }
    for (scale, guide, channel) in [
        (x_scale, x_axis, "x"),
        (y_scale, y_axis, "y"),
        (color_scale, color_legend, "color"),
        (size_scale, size_legend, "size"),
    ] {
        if scale == Independent && guide == Shared {
            let group = if channel == "x" || channel == "y" {
                "axis"
            } else {
                "legend"
            };
            return Err(format!(
                "{}.resolve.{group}.{channel} cannot be shared with an independent scale",
                path_or_root(path)
            ));
        }
    }
    Ok(crate::ir::VegaCompositionResolve {
        x_scale,
        y_scale,
        color_scale,
        size_scale,
        opacity_scale,
        x_axis,
        y_axis,
        color_legend,
        size_legend,
    })
}

fn raw_unit_scales(
    spec: &Value,
    path: &str,
    limits: &crate::guard::InputLimits,
) -> Result<RawUnitScales, String> {
    let object = spec
        .as_object()
        .ok_or_else(|| format!("{} must be an object", node_path(path)))?;
    let encoding = object
        .get("encoding")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mark = object
        .get("mark")
        .and_then(Value::as_str)
        .or_else(|| {
            object
                .get("mark")
                .and_then(Value::as_object)
                .and_then(|m| m.get("type"))?
                .as_str()
        })
        .unwrap_or_default();
    // x2 / y2 付きの bar / rect は rule と同じ位置型推論で解析される。
    let ranged = super::vegalite::is_ranged_bar_or_rect(object);
    let continuous_color = ranged && super::vegalite::rule::has_continuous_color(mark, &encoding);
    let mark = if ranged {
        "rule"
    } else if super::vegalite::is_ranged_area(object) {
        // range area は errorband として解析される。
        "errorband"
    } else {
        mark
    };
    let records = raw_scale_records(object.get("data"), mark);
    // 横棒は x が値軸・y がカテゴリ軸になる。type 省略時の既定もそれに合わせる。
    let bar_horizontal = mark == "bar"
        && super::vegalite::bar_is_horizontal(
            object.get("mark"),
            &encoding,
            records.iter().map(Cow::as_ref),
        )
        .map_err(|error| format!("{}: {error}", path_or_root(path)))?;
    let mut domains = crate::ir::VegaLeafScaleDomains::default();
    let mut kinds = BTreeMap::new();
    let mut category_values = BTreeMap::new();
    let mut orders = BTreeMap::new();
    let stacked = if ranged {
        super::vegalite::ranged_stacked_channel(object, &records)
            .map_err(|error| format!("{}: {error}", path_or_root(path)))?
    } else {
        super::vegalite::stacked_measure(&encoding, mark, bar_horizontal)
    };
    for channel in ["x", "y", "color", "size", "opacity"] {
        let Some(binding) = encoding.get(channel).and_then(Value::as_object) else {
            continue;
        };
        let Some(field) = binding.get("field").and_then(Value::as_str) else {
            continue;
        };
        // Values drawn without a scale are no part of a shared one.
        if matches!(channel, "size" | "opacity") && binding.get("scale") == Some(&Value::Null) {
            continue;
        }
        let kind = if channel == "color" && continuous_color {
            RawScaleType::Numeric
        } else {
            raw_channel_kind(channel, mark, bar_horizontal, binding, &records, field)
                .map_err(|error| format!("{}.encoding.{channel}: {error}", path_or_root(path)))?
        };
        kinds.insert(channel, kind);
        if kind == RawScaleType::Categories {
            let mut values = raw_category_value_types(&records, field);
            if mark == "rule" {
                let endpoint_channel = match channel {
                    "x" => Some("x2"),
                    "y" => Some("y2"),
                    _ => None,
                };
                if let Some(endpoint_field) = endpoint_channel
                    .and_then(|endpoint| encoding.get(endpoint))
                    .and_then(Value::as_object)
                    .and_then(|binding| binding.get("field"))
                    .and_then(Value::as_str)
                {
                    values.extend(raw_category_value_types(&records, endpoint_field));
                }
            }
            category_values.insert(channel, values);
        }
        let mut domain = raw_channel_domain(kind, &records, field);
        // Only marks whose standalone parsers apply `sort` are sorted here; the rest
        // (image) still keep their discrete domains in first-seen order.
        if let Some(crate::ir::VegaScaleDomain::Categories(values)) = &mut domain
            && matches!(channel, "x" | "y" | "color")
            && mark != "image"
        {
            let order = super::vegalite::sort_composition_categories(
                object,
                stacked,
                &records,
                channel,
                values,
                raw_category_value,
                limits,
            )
            .map_err(|error| format!("{}: {error}", path_or_root(path)))?;
            orders.insert(channel, order);
        }
        match channel {
            "x" => domains.x = domain,
            "y" => domains.y = domain,
            "color" => domains.color = domain,
            "size" => domains.size = domain,
            "opacity" => domains.opacity = domain,
            _ => unreachable!(),
        }
    }
    Ok(RawUnitScales {
        domains,
        color_range: ColorRange::default(),
        kinds,
        mark: mark.to_string(),
        category_values,
        orders,
        stacked,
    })
}

/// The scales whose label order views agree on.
const ORDERED_CHANNELS: [&str; 3] = ["x", "y", "color"];

/// Record the order of every discrete scale that several leaves share. `inherited` lists
/// the channels an ancestor already shares: its order covers this node too.
fn collect_shared_orders(
    node: &ExpandedCompositionNode,
    tree: &ResolvedRawNode,
    inherited: &[&'static str],
    output: &mut BTreeMap<(&'static str, String), Vec<String>>,
    limits: &crate::guard::InputLimits,
    time_keys: &super::vegalite::timeunit::ColorTimeKeys,
) {
    let (Some(children), Some(raw_children), Some(resolve)) = (
        expanded_children(node),
        raw_node_children(tree),
        raw_node_resolve(tree),
    ) else {
        return;
    };
    let mut shared = Vec::new();
    for channel in ORDERED_CHANNELS {
        if scale_mode(resolve, channel) != crate::ir::VegaResolutionMode::Shared {
            continue;
        }
        shared.push(channel);
        if inherited.contains(&channel) {
            continue;
        }
        let mut leaves = Vec::new();
        shared_scale_leaves(node, tree, channel, &mut leaves);
        // A scale drawn by one leaf keeps that leaf's own order.
        if leaves.len() < 2 && !has_facet(node) {
            continue;
        }
        let domains = leaves
            .into_iter()
            .filter_map(|(unit, scales)| shared_domain(unit, scales, channel, limits, time_keys))
            .collect();
        output.insert(
            (channel, raw_node_path(tree).to_owned()),
            super::vegalite::sort::shared::shared_order(domains),
        );
    }
    for (child, raw_child) in children.iter().zip(raw_children) {
        collect_shared_orders(child, raw_child, &shared, output, limits, time_keys);
    }
}

fn expanded_children<'a, 'v>(
    node: &'a ExpandedCompositionNode<'v>,
) -> Option<&'a [ExpandedCompositionNode<'v>]> {
    match node {
        ExpandedCompositionNode::Unit(_) => None,
        ExpandedCompositionNode::Layer(container) | ExpandedCompositionNode::Concat(container) => {
            Some(&container.children)
        }
    }
}

fn has_facet(node: &ExpandedCompositionNode) -> bool {
    let children = expanded_children(node).unwrap_or_default();
    whole_view(node).is_some() || children.iter().any(has_facet)
}

/// The undivided view of a facet.
fn whole_view<'a, 'v>(
    node: &'a ExpandedCompositionNode<'v>,
) -> Option<&'a ExpandedCompositionNode<'v>> {
    match node {
        ExpandedCompositionNode::Concat(container) => container.facet.as_ref()?.whole.as_deref(),
        _ => None,
    }
}

fn raw_whole_view(node: &ResolvedRawNode) -> Option<&ResolvedRawNode> {
    match node {
        ResolvedRawNode::Concat { whole, .. } => whole.as_deref(),
        _ => None,
    }
}

/// The leaves under `node` that draw `channel` on its shared discrete scale.
fn shared_scale_leaves<'a>(
    node: &'a ExpandedCompositionNode<'a>,
    tree: &'a ResolvedRawNode,
    channel: &str,
    output: &mut Vec<(&'a ExpandedUnitSpec<'a>, &'a RawUnitScales)>,
) {
    if let (ExpandedCompositionNode::Unit(unit), ResolvedRawNode::Unit { scales, .. }) =
        (node, tree)
    {
        if scales.kinds.get(channel) == Some(&RawScaleType::Categories) {
            output.push((unit, scales));
        }
        return;
    }
    let shares = raw_node_resolve(tree).is_some_and(|resolve| {
        scale_mode(resolve, channel) == crate::ir::VegaResolutionMode::Shared
    });
    if !shares {
        return;
    }
    if let (Some(whole), Some(raw_whole)) = (whole_view(node), raw_whole_view(tree)) {
        shared_scale_leaves(whole, raw_whole, channel, output);
        return;
    }
    let children = expanded_children(node).unwrap_or_default();
    let raw_children = raw_node_children(tree).unwrap_or_default();
    for (child, raw_child) in children.iter().zip(raw_children) {
        shared_scale_leaves(child, raw_child, channel, output);
    }
}

/// What a leaf brings to the shared scale of `channel`.
fn shared_domain<'a>(
    unit: &'a ExpandedUnitSpec<'a>,
    scales: &'a RawUnitScales,
    channel: &'static str,
    limits: &crate::guard::InputLimits,
    time_keys: &'a super::vegalite::timeunit::ColorTimeKeys,
) -> Option<super::vegalite::sort::shared::SharedDomain<'a>> {
    let effective_spec = unit.effective_spec.as_object()?;
    let (spec, data) = match &unit.raw_spec {
        Some(raw) => (raw.spec.as_object()?, raw.data.as_deref()),
        None => (effective_spec, effective_spec.get("data")),
    };
    // A range area is parsed as an error band, but its rows are the records.
    let mark = if super::vegalite::is_ranged_area(spec) {
        "area"
    } else {
        scales.mark.as_str()
    };
    let encoding = spec.get("encoding").and_then(Value::as_object);
    let field_of = |channel: &str| encoding?.get(channel)?.get("field")?.as_str();
    let secondary = match channel {
        "x" => field_of("x2"),
        "y" => field_of("y2"),
        _ => None,
    };
    let field = field_of(channel)?;
    // A mark that summarizes its records does so without the missing values.
    let has_aggregate = unit
        .raw_spec
        .as_ref()
        .is_some_and(|raw| has_encoding_aggregate(&raw.spec));
    let (summarized, summarized_data) = if has_aggregate {
        (spec, data)
    } else {
        (effective_spec, effective_spec.get("data"))
    };
    let summary = super::vegalite::composite_summary(summarized, summarized_data, channel, limits);
    // The leaf's own order of a summary mark ranks its records instead of the summaries,
    // and that of an aggregated view ranks the aggregated rows instead of the records.
    let leaf_order = scales.orders.get(channel).map(Vec::as_slice);
    let leaf_order = leaf_order.filter(|_| summary.is_none());
    let (own_order, aggregated_order) = match &unit.raw_spec {
        Some(_) => (None, leaf_order),
        None => (leaf_order, None),
    };
    let mut drawn_records = None;
    // Whether the effective spec holds the aggregated rows.
    let resolved = if has_aggregate {
        !has_encoding_aggregate(&unit.effective_spec)
    } else {
        summary.is_none()
    };
    if unit.raw_spec.is_some() && resolved {
        let mut rows = raw_scale_records(effective_spec.get("data"), mark);
        // An aggregate such as `argmax` leaves its value under a name of its own.
        let output = effective_spec
            .get("encoding")
            .and_then(|encoding| encoding.get(channel)?.get("field")?.as_str())
            .filter(|output| *output != field);
        for row in rows.iter_mut().filter(|_| has_aggregate) {
            if let Some(value) = output.and_then(|output| row.get(output)).cloned() {
                row.to_mut().insert(field.to_owned(), value);
            }
        }
        drawn_records = Some(rows);
    }
    let (mut records, measure, layers) = match summary {
        Some(summary) => (
            summary.rows.into_iter().map(Cow::Owned).collect(),
            Some(summary.measure),
            summary.layers,
        ),
        None => {
            // The leaf's scales come from the spec without its aggregates and the stacks of
            // points.
            let stacked = encoding
                .filter(|_| super::vegalite::point_stack::is_placed_mark(mark))
                .and_then(|encoding| {
                    super::vegalite::point_stack::stacked_channel(encoding, channel)
                });
            let stacked = stacked.or(scales.stacked).filter(|measure| {
                !encoding.is_some_and(|encoding| {
                    super::vegalite::draws_one_row_per_group(encoding, measure)
                })
            });
            (raw_scale_records(data, mark), stacked, None)
        }
    };
    if unit.raw_spec.is_some() {
        for field in std::iter::once(field).chain(secondary) {
            super::vegalite::missing::label_missing_categories(&mut records, field);
        }
    }
    let continuous = scales.kinds.iter();
    let continuous = continuous
        .filter(|(_, kind)| **kind != RawScaleType::Categories)
        .map(|(channel, _)| *channel)
        .collect();
    let dated_channels = encoding
        .into_iter()
        .flat_map(|encoding| encoding.keys().map(String::as_str))
        .filter(|channel| {
            time_keys
                .chronology(&unit.path, channel)
                .is_some_and(|(_, direction)| direction.is_some())
        })
        .collect();
    let (chronology, dated) = time_keys.chronology(&unit.path, channel).unzip();
    Some(super::vegalite::sort::shared::SharedDomain {
        unit: spec,
        data,
        mark,
        records,
        drawn_records,
        channel,
        field,
        secondary: secondary.filter(|_| mark == "rule"),
        measure,
        layers,
        continuous,
        dated_channels,
        has_time_unit: time_keys.has_time_unit(&unit.path),
        chronology,
        dated: dated.flatten(),
        own_order,
        aggregated_order,
    })
}

/// Put the union of a shared scale's categories in the order of its views' sorts. The union
/// itself lists them in the order the views draw them.
fn sort_shared_domain(domain: &mut crate::ir::VegaScaleDomain, order: Option<&Vec<String>>) {
    if let (crate::ir::VegaScaleDomain::Categories(labels), Some(order)) = (domain, order) {
        super::vegalite::sort::reorder_labels(labels, order);
    }
}

fn raw_channel_kind(
    channel: &str,
    mark: &str,
    bar_horizontal: bool,
    binding: &serde_json::Map<String, Value>,
    records: &[RawRecord<'_>],
    field: &str,
) -> Result<RawScaleType, String> {
    use RawScaleType::{Categories, Numeric, Temporal};
    let hinted = binding
        .get("type")
        .filter(|value| !value.is_null())
        .map(|hint| match hint.as_str() {
            Some("quantitative") => Ok(Numeric),
            Some("temporal") => Ok(Temporal),
            Some("nominal" | "ordinal") => Ok(Categories),
            Some(other) => Err(format!("unsupported scale type {other:?}")),
            None => Err("type must be a string".into()),
        })
        .transpose()?;
    if channel == "color" && !matches!(mark, "rect" | "geoshape") {
        return Ok(Categories);
    }
    if let Some(hinted) = hinted {
        return Ok(hinted);
    }
    if matches!(channel, "x" | "y") && matches!(mark, "boxplot" | "errorbar" | "errorband" | "rule")
    {
        return Ok(
            if records
                .iter()
                .filter_map(|record| record.get(field))
                .find(|value| !value.is_null())
                .is_some_and(Value::is_number)
            {
                Numeric
            } else {
                Categories
            },
        );
    }
    Ok(match channel {
        "size" | "opacity" => Numeric,
        "color"
            if matches!(mark, "rect" | "geoshape")
                && records
                    .iter()
                    .any(|record| record.get(field).is_some_and(Value::is_number)) =>
        {
            Numeric
        }
        "x" if matches!(mark, "point" | "circle" | "square" | "text") => Numeric,
        "x" if mark == "rect" => Categories,
        "x" if bar_horizontal => Numeric,
        "x" => Categories,
        "y" if bar_horizontal => Categories,
        "y" if matches!(mark, "rect") => Categories,
        "y" => Numeric,
        _ => Categories,
    })
}

/// A record as the scales read it, borrowed from the data where it can be: the views of a
/// composition may share one large table.
type RawRecord<'a> = Cow<'a, serde_json::Map<String, Value>>;

fn raw_scale_records<'a>(data: Option<&'a Value>, mark: &str) -> Vec<RawRecord<'a>> {
    let Some(values) = data
        .and_then(Value::as_object)
        .and_then(|data| data.get("values"))
    else {
        return Vec::new();
    };
    if mark == "geoshape" {
        if values
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind == "FeatureCollection")
        {
            return values
                .get("features")
                .and_then(Value::as_array)
                .map(|features| features.iter().filter_map(raw_scale_record).collect())
                .unwrap_or_default();
        }
        if values
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind == "Feature")
        {
            return raw_scale_record(values).into_iter().collect();
        }
    }
    if let Some(array) = values.as_array() {
        return array.iter().filter_map(raw_scale_record).collect();
    }
    raw_scale_record(values).into_iter().collect()
}

fn raw_scale_record(value: &Value) -> Option<RawRecord<'_>> {
    let record = value.as_object()?;
    let Some(properties) = record.get("properties").and_then(Value::as_object) else {
        return Some(Cow::Borrowed(record));
    };
    let mut record = record.clone();
    for (key, value) in properties {
        record.entry(key.clone()).or_insert_with(|| value.clone());
    }
    Some(Cow::Owned(record))
}

fn raw_channel_domain(
    kind: RawScaleType,
    records: &[RawRecord<'_>],
    field: &str,
) -> Option<crate::ir::VegaScaleDomain> {
    use crate::ir::VegaScaleDomain;
    match kind {
        RawScaleType::Categories => {
            let mut seen = HashSet::new();
            let values = records
                .iter()
                .filter_map(|record| record.get(field))
                .filter_map(raw_category_value)
                .filter(|value| seen.insert(value.clone()))
                .collect::<Vec<_>>();
            (!values.is_empty()).then_some(VegaScaleDomain::Categories(values))
        }
        RawScaleType::Numeric => numeric_field_domain(records, field)
            .map(|(min, max)| VegaScaleDomain::Numeric { min, max }),
        RawScaleType::Temporal => {
            let mut values = records
                .iter()
                .filter_map(|record| record.get(field))
                .filter_map(|value| crate::temporal::vega_millis(field, value).ok());
            let first = values.next()?;
            let (min, max) = values.fold((first, first), |(min, max), value| {
                (min.min(value), max.max(value))
            });
            Some(VegaScaleDomain::Temporal {
                min_millis: min,
                max_millis: max,
            })
        }
    }
}

pub(super) fn raw_category_value(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(super::vegalite::number_category(value)),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

fn raw_category_value_type(value: &Value) -> Option<RawCategoryValueType> {
    match value {
        Value::String(_) => Some(RawCategoryValueType::String),
        Value::Number(_) => Some(RawCategoryValueType::Number),
        Value::Bool(_) => Some(RawCategoryValueType::Boolean),
        _ => None,
    }
}

fn raw_category_value_types(
    records: &[RawRecord<'_>],
    field: &str,
) -> Vec<(String, RawCategoryValueType)> {
    let mut label_types = BTreeMap::<String, u8>::new();
    for value in records.iter().filter_map(|record| record.get(field)) {
        let (Some(label), Some(value_type)) =
            (raw_category_value(value), raw_category_value_type(value))
        else {
            continue;
        };
        let bit = match value_type {
            RawCategoryValueType::String => 1,
            RawCategoryValueType::Number => 2,
            RawCategoryValueType::Boolean => 4,
        };
        *label_types.entry(label).or_default() |= bit;
    }

    label_types
        .into_iter()
        .flat_map(|(label, types)| {
            [
                RawCategoryValueType::String,
                RawCategoryValueType::Number,
                RawCategoryValueType::Boolean,
            ]
            .into_iter()
            .filter(move |value_type| {
                let bit = match value_type {
                    RawCategoryValueType::String => 1,
                    RawCategoryValueType::Number => 2,
                    RawCategoryValueType::Boolean => 4,
                };
                types & bit != 0
            })
            .map(move |value_type| (label.clone(), value_type))
        })
        .collect()
}

fn numeric_field_domain(records: &[RawRecord<'_>], field: &str) -> Option<(f64, f64)> {
    let mut values = records
        .iter()
        .filter_map(|record| record.get(field).and_then(Value::as_f64))
        .filter(|value| value.is_finite());
    let first = values.next()?;
    Some(values.fold((first, first), |(min, max), value| {
        (min.min(value), max.max(value))
    }))
}

fn validate_shared_channel_types(
    node: &ResolvedRawNode,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    let mut position_categories_remaining = limits.max_categories;
    for channel in ["x", "y", "color", "size", "opacity"] {
        let Some(resolve) = raw_node_resolve(node) else {
            continue;
        };
        if scale_mode(resolve, channel) != crate::ir::VegaResolutionMode::Shared {
            continue;
        }
        let mut kinds = Vec::new();
        collect_shared_channel_types(node, channel, &mut kinds);
        if let Some((first_path, first_kind)) = kinds.first()
            && let Some((other_path, other_kind)) = kinds
                .iter()
                .find(|(_, other_kind)| other_kind != first_kind)
        {
            let path = raw_node_path(node);
            return Err(format!(
                "{}.resolve.scale.{channel} has incompatible scale types: {first_kind:?} at {first_path} and {other_kind:?} at {other_path}",
                path_or_root(path)
            ));
        }
        let category_budget = match channel {
            "x" | "y" => position_categories_remaining,
            "color" => limits.max_series,
            _ => usize::MAX,
        };
        let category_count =
            validate_shared_category_value_types(node, channel, category_budget, limits)?;
        if matches!(channel, "x" | "y") {
            position_categories_remaining =
                position_categories_remaining.saturating_sub(category_count);
        }
    }
    match node {
        ResolvedRawNode::Unit { .. } => Ok(()),
        ResolvedRawNode::Layer { children, .. } | ResolvedRawNode::Concat { children, .. } => {
            for child in children {
                validate_shared_channel_types(child, limits)?;
            }
            Ok(())
        }
    }
}

fn validate_shared_category_value_types(
    node: &ResolvedRawNode,
    channel: &str,
    category_budget: usize,
    limits: &crate::guard::InputLimits,
) -> Result<usize, String> {
    let mut seen = HashMap::new();
    collect_shared_category_values(node, channel, &mut seen, category_budget, limits)?;
    Ok(seen.len())
}

fn collect_shared_category_values<'a>(
    node: &'a ResolvedRawNode,
    channel: &str,
    seen: &mut HashMap<&'a str, Vec<(RawCategoryValueType, &'a str, &'a str)>>,
    category_budget: usize,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    match node {
        ResolvedRawNode::Unit { path, scales } => {
            if scales.kinds.get(channel) == Some(&RawScaleType::Categories) {
                let mark = scales.mark.as_str();
                for (label, value_type) in scales.category_values.get(channel).into_iter().flatten()
                {
                    if label.len() > limits.max_label_bytes {
                        return Err(format!(
                            "{}.resolve.scale.{channel} category label length {} exceeds max_label_bytes limit {} (pre-allocation)",
                            path_or_root(raw_node_path(node)),
                            label.len(),
                            limits.max_label_bytes
                        ));
                    }
                    if !seen.contains_key(label.as_str()) && seen.len() >= category_budget {
                        let limit_name = if channel == "color" {
                            "max_series"
                        } else {
                            "max_categories"
                        };
                        let limit = if channel == "color" {
                            limits.max_series
                        } else {
                            limits.max_categories
                        };
                        return Err(format!(
                            "{}.resolve.scale.{channel} category count exceeds {limit_name} limit {limit} (pre-allocation)",
                            path_or_root(raw_node_path(node))
                        ));
                    }
                    let occurrences = seen.entry(label.as_str()).or_default();
                    if let Some((previous_type, previous_path, _)) =
                        occurrences
                            .iter()
                            .find(|(previous_type, _, previous_mark)| {
                                previous_type != value_type
                                    && (mark == "rule"
                                        || *previous_mark == "rule"
                                        || mark == "tick"
                                        || *previous_mark == "tick")
                            })
                    {
                        return Err(format!(
                            "{}.resolve.scale.{channel} category label {label:?} has conflicting JSON value types at {previous_path} ({previous_type:?}) and {path} ({value_type:?})",
                            path_or_root(raw_node_path(node))
                        ));
                    }
                    if !occurrences.iter().any(|(seen_type, _, seen_mark)| {
                        seen_type == value_type && *seen_mark == mark
                    }) {
                        occurrences.push((*value_type, path, mark));
                    }
                }
            }
            Ok(())
        }
        ResolvedRawNode::Layer {
            resolve, children, ..
        }
        | ResolvedRawNode::Concat {
            resolve, children, ..
        } => {
            if scale_mode(resolve, channel) == crate::ir::VegaResolutionMode::Shared {
                for child in children {
                    collect_shared_category_values(child, channel, seen, category_budget, limits)?;
                }
            }
            Ok(())
        }
    }
}

fn collect_shared_channel_types<'a>(
    node: &'a ResolvedRawNode,
    channel: &str,
    output: &mut Vec<(&'a str, RawScaleType)>,
) {
    match node {
        ResolvedRawNode::Unit { path, scales } => {
            if let Some(kind) = scales.kinds.get(channel) {
                output.push((path, *kind));
            }
        }
        ResolvedRawNode::Layer {
            resolve, children, ..
        }
        | ResolvedRawNode::Concat {
            resolve, children, ..
        } => {
            if scale_mode(resolve, channel) == crate::ir::VegaResolutionMode::Shared {
                for child in children {
                    collect_shared_channel_types(child, channel, output);
                }
            }
        }
    }
}

fn raw_node_resolve(node: &ResolvedRawNode) -> Option<&crate::ir::VegaCompositionResolve> {
    match node {
        ResolvedRawNode::Unit { .. } => None,
        ResolvedRawNode::Layer { resolve, .. } | ResolvedRawNode::Concat { resolve, .. } => {
            Some(resolve)
        }
    }
}

fn raw_node_path(node: &ResolvedRawNode) -> &str {
    match node {
        ResolvedRawNode::Unit { path, .. }
        | ResolvedRawNode::Layer { path, .. }
        | ResolvedRawNode::Concat { path, .. } => path,
    }
}

fn scale_mode(
    resolve: &crate::ir::VegaCompositionResolve,
    channel: &str,
) -> crate::ir::VegaResolutionMode {
    match channel {
        "x" => resolve.x_scale,
        "y" => resolve.y_scale,
        "color" => resolve.color_scale,
        "size" => resolve.size_scale,
        "opacity" => resolve.opacity_scale,
        _ => unreachable!("scale channel is fixed"),
    }
}

fn raw_node_domains(
    node: &ResolvedRawNode,
    channel: &str,
    limits: &crate::guard::InputLimits,
) -> Result<Option<crate::ir::VegaScaleDomain>, String> {
    if let ResolvedRawNode::Unit { scales, .. } = node {
        return Ok(match channel {
            "x" => scales.domains.x.clone(),
            "y" => scales.domains.y.clone(),
            "color" => scales.domains.color.clone(),
            "size" => scales.domains.size.clone(),
            "opacity" => scales.domains.opacity.clone(),
            _ => unreachable!("scale channel is fixed"),
        });
    }
    let Some(resolve) = raw_node_resolve(node) else {
        unreachable!("composition node has resolution")
    };
    if scale_mode(resolve, channel) == crate::ir::VegaResolutionMode::Independent {
        return Ok(None);
    }
    let mut domain = None;
    for child in raw_node_children(node).expect("composition node has children") {
        if let Some(child_domain) = raw_node_domains(child, channel, limits)? {
            domain = Some(union_scale_domains(
                domain,
                child_domain,
                &format!(
                    "{}.resolve.scale.{channel}",
                    path_or_root(raw_node_path(node))
                ),
                shared_category_limit(channel, limits),
            )?);
        }
    }
    Ok(domain)
}

fn raw_node_children(node: &ResolvedRawNode) -> Option<&[ResolvedRawNode]> {
    match node {
        ResolvedRawNode::Unit { .. } => None,
        ResolvedRawNode::Layer { children, .. } | ResolvedRawNode::Concat { children, .. } => {
            Some(children)
        }
    }
}

/// The cap on a shared domain's categories while unions are built, matching the budgets
/// `validate_shared_channel_types` checks: positions use `max_categories`, colors
/// `max_series`, and size / opacity have none.
fn shared_category_limit(
    channel: &str,
    limits: &crate::guard::InputLimits,
) -> Option<(&'static str, usize)> {
    match channel {
        "x" | "y" => Some(("max_categories", limits.max_categories)),
        "color" => Some(("max_series", limits.max_series)),
        _ => None,
    }
}

fn union_scale_domains(
    current: Option<crate::ir::VegaScaleDomain>,
    next: crate::ir::VegaScaleDomain,
    path: &str,
    limit: Option<(&str, usize)>,
) -> Result<crate::ir::VegaScaleDomain, String> {
    use crate::ir::VegaScaleDomain;
    let Some(current) = current else {
        return Ok(next);
    };
    match (current, next) {
        (VegaScaleDomain::Categories(mut left), VegaScaleDomain::Categories(right)) => {
            let mut seen = left.iter().cloned().collect::<HashSet<_>>();
            for value in right {
                if seen.insert(value.clone()) {
                    if let Some((name, cap)) = limit.filter(|(_, cap)| left.len() >= *cap) {
                        // Stop while merging so an oversized union is never built.
                        return Err(format!(
                            "{path} shared category count exceeds {name} limit {cap}"
                        ));
                    }
                    left.push(value);
                }
            }
            Ok(VegaScaleDomain::Categories(left))
        }
        (
            VegaScaleDomain::Numeric {
                min: left_min,
                max: left_max,
            },
            VegaScaleDomain::Numeric {
                min: right_min,
                max: right_max,
            },
        ) => Ok(VegaScaleDomain::Numeric {
            min: left_min.min(right_min),
            max: left_max.max(right_max),
        }),
        (
            VegaScaleDomain::Temporal {
                min_millis: left_min,
                max_millis: left_max,
            },
            VegaScaleDomain::Temporal {
                min_millis: right_min,
                max_millis: right_max,
            },
        ) => Ok(VegaScaleDomain::Temporal {
            min_millis: left_min.min(right_min),
            max_millis: left_max.max(right_max),
        }),
        (left, right) => Err(format!(
            "{path} has incompatible domains {left:?} and {right:?}"
        )),
    }
}

fn assign_leaf_domains(
    node: &ResolvedRawNode,
    inherited_color: &mut Option<crate::ir::VegaScaleDomain>,
    inherited_size: &mut Option<crate::ir::VegaScaleDomain>,
    inherited_opacity: &mut Option<crate::ir::VegaScaleDomain>,
    shared_orders: &BTreeMap<(&'static str, String), Vec<String>>,
    output: &mut BTreeMap<String, crate::ir::VegaLeafScaleDomains>,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    match node {
        ResolvedRawNode::Unit { path, scales } => {
            // A view without a color scale shares none.
            let is_scaled = !scales.color_range.is_unscaled();
            output.insert(
                path.clone(),
                crate::ir::VegaLeafScaleDomains {
                    color: inherited_color
                        .clone()
                        .filter(|_| is_scaled)
                        .or_else(|| scales.domains.color.clone()),
                    size: inherited_size
                        .clone()
                        .or_else(|| scales.domains.size.clone()),
                    opacity: inherited_opacity
                        .clone()
                        .or_else(|| scales.domains.opacity.clone()),
                    ..crate::ir::VegaLeafScaleDomains::default()
                },
            );
        }
        ResolvedRawNode::Layer {
            resolve, children, ..
        }
        | ResolvedRawNode::Concat {
            resolve, children, ..
        } => {
            let old_color = inherited_color.clone();
            let old_size = inherited_size.clone();
            let old_opacity = inherited_opacity.clone();
            if resolve.color_scale == crate::ir::VegaResolutionMode::Shared {
                *inherited_color = match &old_color {
                    Some(color) => Some(color.clone()),
                    None => {
                        let mut color = raw_node_domains(node, "color", limits)?;
                        if let Some(color) = &mut color {
                            let key = ("color", raw_node_path(node).to_owned());
                            sort_shared_domain(color, shared_orders.get(&key));
                        }
                        color
                    }
                };
            } else {
                *inherited_color = None;
            }
            if resolve.size_scale == crate::ir::VegaResolutionMode::Shared {
                *inherited_size = old_size.clone().or(raw_node_domains(node, "size", limits)?);
            } else {
                *inherited_size = None;
            }
            if resolve.opacity_scale == crate::ir::VegaResolutionMode::Shared {
                *inherited_opacity = old_opacity
                    .clone()
                    .or(raw_node_domains(node, "opacity", limits)?);
            } else {
                *inherited_opacity = None;
            }
            for child in children {
                assign_leaf_domains(
                    child,
                    inherited_color,
                    inherited_size,
                    inherited_opacity,
                    shared_orders,
                    output,
                    limits,
                )?;
            }
            *inherited_color = old_color;
            *inherited_size = old_size;
            *inherited_opacity = old_opacity;
        }
    }
    Ok(())
}

/// The default ranges of the color scales that `node` offers to its parent.
fn collect_color_ranges(node: &ResolvedRawNode, ranges: &mut Vec<ColorRange>) {
    match node {
        ResolvedRawNode::Unit { scales, .. } => {
            // A scale of numbers counts also where all of them are missing.
            let has_numbers = scales.kinds.get("color") == Some(&RawScaleType::Numeric);
            if scales.domains.color.is_some() || has_numbers {
                ranges.push(scales.color_range.clone());
            }
        }
        _ if shares_color(node) => {
            for child in raw_node_children(node).unwrap_or_default() {
                collect_color_ranges(child, ranges);
            }
        }
        _ => {}
    }
}

fn shares_color(node: &ResolvedRawNode) -> bool {
    raw_node_resolve(node)
        .is_some_and(|resolve| resolve.color_scale == crate::ir::VegaResolutionMode::Shared)
}

/// Give the views below a shared color scale the default colors of that scale.
fn assign_color_ranges(
    node: &ResolvedRawNode,
    inherited: Option<ColorRange>,
    output: &mut BTreeMap<String, ColorRange>,
) {
    if let ResolvedRawNode::Unit { path, scales } = node {
        // Other views may have series of the same names, but no color scale.
        if let Some(range) = inherited.filter(|_| scales.domains.color.is_some()) {
            output.insert(path.clone(), range);
        }
        return;
    }
    let range = shares_color(node)
        .then(|| {
            inherited.or_else(|| {
                let mut ranges = Vec::new();
                collect_color_ranges(node, &mut ranges);
                ColorRange::shared(&ranges)
            })
        })
        .flatten();
    for child in raw_node_children(node).unwrap_or_default() {
        assign_color_ranges(child, range.clone(), output);
    }
}

fn parse_resolved_composition(
    node: ExpandedCompositionNode,
    scales: &ResolvedScaleInput,
    view_defaults: ViewDefaults,
    strict: bool,
    limits: &crate::guard::InputLimits,
    color_time_keys: &super::vegalite::timeunit::ColorTimeKeys,
    legend_config: &super::vegalite::legend::LegendProperties,
) -> Result<crate::ir::VegaCompositionNode, String> {
    let mut legends = LeafLegends::new(legend_config);
    let mut parsed = parse_resolved_node(
        node,
        scales,
        view_defaults,
        strict,
        limits,
        color_time_keys,
        &mut legends,
    )?;
    super::vegalite::composed_legends::apply(&mut parsed, legends);
    finalize_position_domains(&mut parsed, &scales.shared_orders, limits)?;
    check_category_domains(&parsed)?;
    check_log_domains(&parsed)?;
    Ok(parsed)
}

pub(super) fn parse_composition_value(
    mut value: Value,
    view_defaults: ViewDefaults,
    strict: bool,
    limits: &crate::guard::InputLimits,
    color_time_keys: &super::vegalite::timeunit::ColorTimeKeys,
    legend_config: &super::vegalite::legend::LegendProperties,
) -> Result<crate::ir::ChartSpec, String> {
    let padding = match value.as_object_mut() {
        Some(top) => super::vegalite::view::take_padding(top)?,
        None => None,
    };
    let sizes = autosize_members(&value);
    super::vegalite::autosize::remove(&mut value);
    preflight_composition(&value, limits)?;
    let mut expanded = expand_composition(&value, strict, color_time_keys)?;
    for channel in super::vegalite::channels::NUMBER_CHANNELS {
        let mut views = Vec::new();
        share_number_scale(&mut expanded, channel, color_time_keys, &mut views)?;
        super::vegalite::channels::share_scale_options(&mut views, channel, color_time_keys)?;
    }
    for channel in super::vegalite::channels::NUMBER_CHANNELS
        .into_iter()
        .chain(["color"])
    {
        let mut views = Vec::new();
        share_quantiles(&mut expanded, channel, color_time_keys, &mut views);
        set_quantiles(&mut views, channel, color_time_keys);
    }
    let sizings = match &expanded {
        ExpandedCompositionNode::Layer(layer) => {
            child_sizings(&layer.children, view_defaults, strict)?
        }
        _ => Vec::new(),
    };
    preflight_composition_allocation_limits(&expanded, limits)?;
    share_shape_scale(&mut expanded)?;
    share_offset_scales(&mut expanded, limits)?;
    let resolved_scales =
        resolve_raw_color_size_scales_with_limits(&expanded, limits, color_time_keys)?;
    let node = parse_resolved_composition(
        expanded,
        &resolved_scales,
        view_defaults,
        strict,
        limits,
        color_time_keys,
        legend_config,
    )?;
    let autosize = root_autosize(&sizes, &node, &sizings)?;
    let (width, height) = composition_node_dimensions(&node);
    let first_leaf = first_unit_leaf(&node)
        .ok_or_else(|| "composition must contain at least one unit view".to_string())?;
    let mut root = (*first_leaf.spec).clone();
    root.kind = crate::ir::ChartKind::VegaComposition(Box::new(node.clone()));
    root.series.clear();
    root.categories.clear();
    root.width = width;
    root.height = height;
    root.title = None;
    root.view_frame = Some(super::vegalite::view::view_frame(padding));
    super::vegalite::autosize::apply(&mut root, autosize);
    // The background fills the whole image; the ones of inner nodes stay on those.
    let background = match &node {
        crate::ir::VegaCompositionNode::Unit(leaf) => leaf.spec.theme.background,
        crate::ir::VegaCompositionNode::Layer(layer) => layer.background,
        crate::ir::VegaCompositionNode::Concat(concat) => concat.background,
    };
    root.theme.background = background.or(crate::palette::vegalite_theme().background);
    crate::guard::validate_vega_composition(&root, limits)?;
    Ok(root)
}

/// Give all views with a `shape` field the scale they share. `resolve.scale.shape` is an error.
fn share_shape_scale(root: &mut ExpandedCompositionNode) -> Result<(), String> {
    fn units<'a, 'v>(
        node: &'a mut ExpandedCompositionNode<'v>,
        found: &mut Vec<&'a mut ExpandedUnitSpec<'v>>,
    ) {
        match node {
            ExpandedCompositionNode::Unit(unit) => found.push(unit),
            ExpandedCompositionNode::Layer(container)
            | ExpandedCompositionNode::Concat(container) => {
                for child in &mut container.children {
                    units(child, found);
                }
            }
        }
    }
    let mut found = Vec::new();
    units(root, &mut found);
    let views = found
        .iter()
        .filter_map(|unit| unit.effective_spec.as_object());
    let shapes = Rc::new(super::vegalite::shape::Shapes::shared(views)?);
    for unit in found {
        let spec = unit.effective_spec.as_object();
        let shows_mark = unit.legends.shows_mark_shape();
        let plain = spec
            .map(|top| super::vegalite::shape::legend_symbol(top, shows_mark, &shapes))
            .transpose();
        let plain = plain.map_err(|error| format!("{}.{error}", unit.path))?;
        unit.legends.set_shapes(shapes.clone(), plain.flatten());
    }
    Ok(())
}

/// Give the bars that the layers of one view put side by side the offsets of all of them,
/// so that each takes its own place.
fn share_offset_scales(
    node: &mut ExpandedCompositionNode,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    fn units<'a, 'v>(
        node: &'a mut ExpandedCompositionNode<'v>,
        all: &mut Vec<&'a mut ExpandedUnitSpec<'v>>,
    ) {
        match node {
            ExpandedCompositionNode::Unit(unit) => all.push(unit),
            ExpandedCompositionNode::Layer(container)
            | ExpandedCompositionNode::Concat(container) => container
                .children
                .iter_mut()
                .for_each(|child| units(child, all)),
        }
    }
    match node {
        ExpandedCompositionNode::Unit(_) => Ok(()),
        ExpandedCompositionNode::Concat(container) => container
            .children
            .iter_mut()
            .try_for_each(|child| share_offset_scales(child, limits)),
        ExpandedCompositionNode::Layer(_) => {
            let mut layers = Vec::new();
            units(node, &mut layers);
            let mut points = 0;
            ["xOffset", "yOffset"]
                .iter()
                .try_for_each(|channel| share_offsets(&mut layers, channel, limits, &mut points))
        }
    }
}

fn share_offsets(
    layers: &mut [&mut ExpandedUnitSpec],
    channel: &str,
    limits: &crate::guard::InputLimits,
    points: &mut usize,
) -> Result<(), String> {
    use super::vegalite::{category_value, fields::is_constant};
    let field_of = |unit: &ExpandedUnitSpec| {
        let encoding = unit.effective_spec.get("encoding")?;
        Some(encoding.get(channel)?.get("field")?.as_str()?.to_string())
    };
    let mut members: Vec<_> = layers
        .iter_mut()
        .filter_map(|unit| Some((field_of(unit)?, unit)))
        .collect();
    let mut labels = HashSet::new();
    let mut shared = Vec::new();
    let mut counts = Vec::with_capacity(members.len());
    for (field, unit) in &members {
        let drawn = unit.effective_spec.pointer("/data/values");
        let drawn = drawn.and_then(Value::as_array).into_iter().flatten();
        let whole = unit.whole_rows.iter().flat_map(|rows| rows.iter());
        let mut own = HashSet::new();
        for value in whole
            .chain(drawn.filter_map(Value::as_object))
            .filter_map(|row| row.get(field))
        {
            let label = category_value(value);
            if own.contains(&label) {
                continue;
            }
            if labels.insert(label.clone()) {
                shared.push(value.clone());
            }
            own.insert(label);
        }
        counts.push(own.len());
    }
    if counts.iter().all(|count| *count == shared.len()) {
        return Ok(());
    }
    let only_constants = members.iter().all(|(field, _)| is_constant(field));
    for (field, unit) in &mut members {
        *points = points.saturating_add(shared.len());
        if *points > limits.max_total_data_points {
            return Err(prefix_path(
                &unit.path,
                format!(
                    "the shared offsets exceed max_total_data_points limit {}",
                    limits.max_total_data_points
                ),
            ));
        }
        let encoding = unit
            .effective_spec
            .get_mut("encoding")
            .and_then(Value::as_object_mut);
        let has_sort = encoding
            .as_ref()
            .and_then(|encoding| encoding.get(channel)?.get("sort"))
            .is_some();
        if is_constant(field) {
            // Next to a field, constants are sorted with its values.
            if !only_constants && let Some(encoding) = encoding {
                for channel in [channel, "color"] {
                    if let Some(Value::Object(definition)) = encoding.get_mut(channel) {
                        definition.remove("sort");
                    }
                }
            }
        } else if has_sort {
            return Err(prefix_path(
                &unit.path,
                format!(
                    "encoding.{channel}.sort is not supported where layers have different offsets"
                ),
            ));
        }
        let rows = shared
            .iter()
            .map(|value| serde_json::Map::from_iter([(field.clone(), value.clone())]));
        unit.whole_rows = Some(Rc::new(rows.collect()));
    }
    Ok(())
}

/// Share the options of the scale of `channel` among the symbols below `node`, where its
/// views resolve the scale on their own, and collect in `views` the encodings of the symbols
/// that share it with others above.
fn share_number_scale<'a>(
    node: &'a mut ExpandedCompositionNode,
    channel: &str,
    keys: &super::vegalite::timeunit::ColorTimeKeys,
    views: &mut Vec<&'a mut serde_json::Map<String, Value>>,
) -> Result<(), String> {
    let container = match node {
        ExpandedCompositionNode::Unit(unit) => {
            let spec = unit.effective_spec.as_object_mut();
            let spec = spec.filter(|spec| {
                super::vegalite::channels::drawn_mark(spec).is_some_and(|mark| {
                    super::vegalite::channels::takes_field(mark, channel)
                        || mark == "trail" && channel == "size"
                })
            });
            views.extend(
                spec.and_then(|spec| spec.get_mut("encoding"))
                    .and_then(Value::as_object_mut),
            );
            return Ok(());
        }
        ExpandedCompositionNode::Layer(container) | ExpandedCompositionNode::Concat(container) => {
            container
        }
    };
    let is_independent = container
        .raw_spec
        .get("resolve")
        .and_then(|resolve| resolve.get("scale")?.get(channel)?.as_str())
        == Some("independent");
    for child in &mut container.children {
        if is_independent {
            let mut own = Vec::new();
            share_number_scale(child, channel, keys, &mut own)?;
            super::vegalite::channels::share_scale_options(&mut own, channel, keys)?;
        } else {
            share_number_scale(child, channel, keys, views)?;
        }
    }
    Ok(())
}

/// Give the views below `node` that resolve a scale of quantiles on their own the numbers it
/// is made of, and collect in `views` those that share it with others above.
fn share_quantiles<'a, 'v>(
    node: &'a mut ExpandedCompositionNode<'v>,
    channel: &str,
    time_keys: &super::vegalite::timeunit::ColorTimeKeys,
    views: &mut Vec<&'a mut ExpandedUnitSpec<'v>>,
) {
    let container = match node {
        ExpandedCompositionNode::Unit(unit) => {
            views.push(unit);
            return;
        }
        ExpandedCompositionNode::Layer(container) | ExpandedCompositionNode::Concat(container) => {
            container
        }
    };
    let is_independent = container
        .raw_spec
        .get("resolve")
        .and_then(|resolve| resolve.get("scale")?.get(channel)?.as_str())
        == Some("independent");
    let mut groups = Vec::with_capacity(container.children.len());
    for child in &mut container.children {
        let mut own = Vec::new();
        share_quantiles(child, channel, time_keys, &mut own);
        groups.push(own);
    }
    // Fields of different kinds do not share a scale either.
    let mut colors = groups.iter().flatten().filter_map(|unit| {
        let color = unit.effective_spec.get("encoding")?.get(channel)?;
        color.get("field")?;
        Some(unit.legends.color_range())
    });
    let is_mixed = channel == "color"
        && colors
            .next()
            .is_some_and(|first| colors.any(|other| !first.is_like(&other)));
    for mut own in groups {
        if is_independent || is_mixed {
            set_quantiles(&mut own, channel, time_keys);
        } else {
            views.append(&mut own);
        }
    }
}

/// Set the numbers of the scale of quantiles that `views` share, if it is one.
fn set_quantiles(
    views: &mut [&mut ExpandedUnitSpec],
    channel: &str,
    time_keys: &super::vegalite::timeunit::ColorTimeKeys,
) {
    use super::vegalite::classes::{has_open_quantiles, numbers_in, write_quantiles};
    let is_color = channel == "color";
    let is_open = |unit: &&mut ExpandedUnitSpec| {
        if is_color {
            return unit.legends.color_range().needs_numbers();
        }
        let encoding = unit.effective_spec.get("encoding");
        encoding
            .and_then(Value::as_object)
            .is_some_and(|encoding| has_open_quantiles(encoding, channel))
    };
    if !views.iter().any(is_open) {
        return;
    }
    // The parts of a facet are one view of the whole data.
    let mut wholes = std::collections::BTreeMap::<_, (Option<&Value>, Vec<f64>)>::new();
    for unit in views.iter() {
        let spec = &unit.effective_spec;
        let field = spec
            .get("encoding")
            .and_then(|encoding| encoding.get(channel)?.get("field"));
        if field.is_some() {
            let path = time_keys.facets.undivided(&unit.path);
            let whole = wholes.entry(path).or_default();
            whole.0 = field;
            whole.1.extend(numbers_in(spec, channel));
        }
    }
    // Views that read one field of one source count its numbers once, as in Vega.
    let mut sources = Vec::new();
    let mut numbers = Vec::new();
    for (path, (field, mut own)) in wholes {
        own.sort_by(f64::total_cmp);
        // Aggregates over other groups are other numbers.
        let source = (time_keys.quantile_source(&path), field, own.clone());
        if !sources.contains(&source) {
            sources.push(source);
            numbers.extend(own);
        }
    }
    numbers.sort_by(f64::total_cmp);
    if is_color {
        let numbers = Rc::new(numbers);
        for unit in views {
            unit.legends.set_numbers(Rc::clone(&numbers));
        }
        return;
    }
    let mut encodings: Vec<_> = views
        .iter_mut()
        .filter_map(|unit| unit.effective_spec.get_mut("encoding")?.as_object_mut())
        .collect();
    write_quantiles(&mut encodings, channel, &numbers);
}

/// The members of a top-level spec that decide its autosize.
fn autosize_members(value: &Value) -> Value {
    let mut members = serde_json::Map::new();
    for key in ["width", "height", "autosize"] {
        if let Some(member) = value.get(key) {
            members.insert(key.into(), member.clone());
        }
    }
    if let Some(autosize) = value
        .get("config")
        .and_then(|config| config.get("autosize"))
    {
        members.insert("config".into(), serde_json::json!({ "autosize": autosize }));
    }
    Value::Object(members)
}

/// The autosize of the whole composition. Only a layer is fitted; `sizings` are those of
/// its children.
fn root_autosize(
    members: &Value,
    root: &crate::ir::VegaCompositionNode,
    sizings: &[ChildSizing],
) -> Result<super::vegalite::autosize::Autosize, String> {
    let layer = match root {
        crate::ir::VegaCompositionNode::Layer(layer) => Some(layer),
        _ => None,
    };
    let stepped = layer.map_or((false, false), |layer| {
        let side = |side, size| {
            // Like a unit view, a layer without any stepped scale is fitted.
            sizings
                .iter()
                .flat_map(|sizing| leaf_sizings(sizing, side))
                .any(|view| view.is_stepped())
                && is_sized_by_step(&layer.children, sizings, &layer.resolve, side, size)
        };
        (
            side(Side::Width, layer.width),
            side(Side::Height, layer.height),
        )
    });
    let autosize = super::vegalite::autosize::view_autosize(members, stepped)?;
    Ok(layer.map_or(Default::default(), |_| autosize))
}

/// All views of `sizing` on `side`.
fn leaf_sizings(sizing: &ChildSizing, side: Side) -> Vec<super::vegalite::view_size::AxisSizing> {
    match sizing {
        ChildSizing::Unit(unit) => vec![side.pick(unit)],
        ChildSizing::Container(sizings) => sizings
            .iter()
            .flat_map(|sizing| leaf_sizings(sizing, side))
            .collect(),
    }
}

/// Whether a step decided the `size` of a layer's view on `side`, by the rules that size
/// the layer: all views of a shared scale count, but only one view of independent scales.
fn is_sized_by_step(
    children: &[crate::ir::VegaCompositionNode],
    sizings: &[ChildSizing],
    resolve: &crate::ir::VegaCompositionResolve,
    side: Side,
    size: f64,
) -> bool {
    use super::vegalite::view_size::AxisSizing;
    if scale_mode(resolve, side.channel()) == crate::ir::VegaResolutionMode::Shared {
        let views = sharing_views(children, sizings, side);
        if !views.is_empty() {
            return AxisSizing::is_shared_stepped(&views)
                || views.iter().all(|view| view.is_step_long());
        }
    }
    let sized = children.iter().zip(sizings).find(|(_, sizing)| {
        leaf_sizings(sizing, side)
            .iter()
            .any(|view| view.has_request())
    });
    match sized {
        // The first view that sets a size.
        Some((_, ChildSizing::Unit(unit))) => side.pick(unit).is_step_long(),
        Some((crate::ir::VegaCompositionNode::Layer(layer), ChildSizing::Container(sizings))) => {
            is_sized_by_step(&layer.children, sizings, &layer.resolve, side, size)
        }
        Some(_) => false,
        // The largest default: a step, unless a view without one is that large.
        None => !sizings
            .iter()
            .flat_map(|sizing| leaf_sizings(sizing, side))
            .any(|view| !view.is_step_long() && view.size(None) >= size),
    }
}

fn preflight_composition_allocation_limits(
    node: &ExpandedCompositionNode,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    fn visit(
        node: &ExpandedCompositionNode,
        limits: &crate::guard::InputLimits,
        bar_expansion_points: &mut usize,
    ) -> Result<(), String> {
        match node {
            ExpandedCompositionNode::Unit(unit) => {
                let unit_bar_points =
                    super::vegalite::preflight_composition_unit(&unit.effective_spec, limits)
                        .map_err(|error| prefix_path(&unit.path, error))?;
                *bar_expansion_points = (*bar_expansion_points).saturating_add(unit_bar_points);
                if *bar_expansion_points > limits.max_categorical_primitives {
                    return Err(prefix_path(
                        &unit.path,
                        format!(
                            "categorical bar expansion count {} exceeds max_categorical_primitives limit {}",
                            *bar_expansion_points, limits.max_categorical_primitives
                        ),
                    ));
                }
                if *bar_expansion_points > limits.max_total_data_points {
                    return Err(prefix_path(
                        &unit.path,
                        format!(
                            "categorical bar expansion count {} exceeds max_total_data_points limit {}",
                            *bar_expansion_points, limits.max_total_data_points
                        ),
                    ));
                }
                Ok(())
            }
            ExpandedCompositionNode::Layer(container)
            | ExpandedCompositionNode::Concat(container) => {
                for child in &container.children {
                    visit(child, limits, bar_expansion_points)?;
                }
                Ok(())
            }
        }
    }

    let mut bar_expansion_points = 0;
    visit(node, limits, &mut bar_expansion_points)
}

fn first_unit_leaf(
    node: &crate::ir::VegaCompositionNode,
) -> Option<&crate::ir::VegaCompositionLeaf> {
    match node {
        crate::ir::VegaCompositionNode::Unit(leaf) => Some(leaf),
        crate::ir::VegaCompositionNode::Layer(layer) => {
            layer.children.iter().find_map(first_unit_leaf)
        }
        crate::ir::VegaCompositionNode::Concat(concat) => {
            concat.children.iter().find_map(first_unit_leaf)
        }
    }
}

fn parse_resolved_node(
    node: ExpandedCompositionNode,
    scales: &ResolvedScaleInput,
    view_defaults: ViewDefaults,
    strict: bool,
    limits: &crate::guard::InputLimits,
    color_time_keys: &super::vegalite::timeunit::ColorTimeKeys,
    legends: &mut LeafLegends<'_>,
) -> Result<crate::ir::VegaCompositionNode, String> {
    use crate::ir::{VegaCompositionNode, VegaConcatNode, VegaLayerNode};
    match node {
        ExpandedCompositionNode::Unit(unit) => {
            let (width, height) = unit.sizing(view_defaults, strict)?;
            let view = super::vegalite::view_size::own_size(width, height);
            let mut effective = unit.effective_spec;
            let view_box = color_time_keys
                .view_config
                .take_unit(&mut effective)
                .map_err(|error| prefix_path(&unit.path, error))?;
            validate_explicit_dimension(effective.get("width"), &unit.path, "width", limits)?;
            validate_explicit_dimension(effective.get("height"), &unit.path, "height", limits)?;
            let has_background = effective
                .get("background")
                .is_some_and(|background| !background.is_null());
            let title = effective
                .as_object_mut()
                .and_then(|unit| unit.remove("title"))
                .map(|title| {
                    composition_title(&title, ChartJsTitleAlign::Center, &unit.path, limits)
                })
                .transpose()?
                .flatten();
            let leaf_scales = scales
                .leaf_scales
                .get(&unit.path)
                .cloned()
                .unwrap_or_default();
            super::vegalite::view_size::write_view_size(&mut effective, view);
            let mut position_scales = unit.position_scales;
            position_scales.drop_ends(view.stepped);
            let draws_part = unit.whole_rows.is_some();
            let overrides = VegaUnitScaleOverrides {
                color_range: scales
                    .color_ranges
                    .get(&unit.path)
                    .cloned()
                    .unwrap_or_else(|| unit.legends.color_range()),
                stack_values: unit.legends.color_range().stack_values(),
                whole_rows: unit.whole_rows,
                stack_total: unit.stack_total,
                share_axes: unit.share_axes,
                shapes: Rc::clone(unit.legends.shapes()),
                steps: Some(view.steps),
                ..VegaUnitScaleOverrides::from_domains(&leaf_scales)
            };
            let mark_style = super::vegalite::mark::take_mark_style(&mut effective)
                .map_err(|error| prefix_path(&unit.path, error))?;
            // Constant dashes: fields are rejected by now.
            let (line_stroke, _) =
                super::vegalite::stroke_dash::take_line_stroke(&mut effective, strict, [None; 2])
                    .map_err(|error| prefix_path(&unit.path, error))?;
            let order = super::vegalite::stack_order::take_stack_order(
                &mut effective,
                strict,
                color_time_keys,
                &unit.path,
                overrides.stack_values.as_deref().map(Vec::as_slice),
            )
            .map_err(|error| prefix_path(&unit.path, error))?;
            let (mut spec, records) = super::vegalite::parse_unit_value_with_overrides(
                &mut effective,
                strict,
                limits,
                &overrides,
                color_time_keys,
                &unit.path,
            )
            .map_err(|error| prefix_path(&unit.path, error))?;
            position_scales
                .apply(&mut spec, true, view.steps, limits)
                .map_err(|error| prefix_path(&unit.path, error))?;
            unit.position_axes
                .apply(&mut spec)
                .map_err(|error| prefix_path(&unit.path, error))?;
            let mut color_entries = super::vegalite::guides::color_entries(&spec);
            let explicit = unit.color_legend.explicit(&unit.legends);
            let legend_properties = super::vegalite::legend::apply_color_legend(
                &mut spec,
                unit.color_legend,
                &unit.legends,
            )
            .map_err(|error| prefix_path(&unit.path, error))?;
            super::vegalite::stroke_dash::apply_line_stroke(&mut spec, line_stroke.as_ref(), &[]);
            super::vegalite::mark::apply_mark_style(&mut spec, mark_style, &records)
                .map_err(|error| prefix_path(&unit.path, error))?;
            super::vegalite::stack_order::apply_stack_order(&mut spec, order);
            let listed = overrides.color_range.listed_values();
            let color_domain = match &leaf_scales.color {
                Some(crate::ir::VegaScaleDomain::Categories(categories)) => {
                    Some(listed.unwrap_or(categories))
                }
                _ => None,
            };
            if let Some(domain) = color_domain.filter(|_| draws_part && listed.is_none()) {
                // Bars side by side have the groups of other parts, which a color scale of
                // the part alone does not know.
                let own: HashSet<&str> = domain.iter().map(String::as_str).collect();
                color_entries.retain(|(name, _)| own.contains(name.as_str()));
            }
            let leaf_legends = super::vegalite::guides::take_composed_legends(
                &mut spec,
                &unit.legends,
                explicit,
                legend_properties,
                color_entries,
                color_domain,
                legends.config,
            );
            legends.views.insert(unit.path.clone(), leaf_legends);
            // `width` / `height` are the view size; layout grows the cell around it.
            spec.width = view.width;
            spec.height = view.height;
            spec.size_mode = crate::ir::SizeMode::VegaView;
            if !has_background {
                // The default background is that of the whole image.
                spec.theme.background = None;
            }
            spec.view_box = view_box;
            validate_parsed_dimensions(&spec, &unit.path, limits)?;
            let mut resolved_scales = parsed_leaf_domains(&spec);
            resolved_scales.color = leaf_scales.color;
            resolved_scales.size = leaf_scales.size;
            resolved_scales.opacity = leaf_scales.opacity;
            Ok(VegaCompositionNode::Unit(Box::new(
                crate::ir::VegaCompositionLeaf {
                    path: unit.path,
                    spec: Box::new(spec),
                    title,
                    scales: resolved_scales,
                    legends: Default::default(),
                },
            )))
        }
        ExpandedCompositionNode::Layer(container) => {
            validate_explicit_dimension(
                container.effective_width.as_ref(),
                &container.path,
                "width",
                limits,
            )?;
            validate_explicit_dimension(
                container.effective_height.as_ref(),
                &container.path,
                "height",
                limits,
            )?;
            let mut styles = Vec::new();
            view_styles(&container.children, &mut styles)?;
            let view_box = color_time_keys
                .view_config
                .layer(&container.raw_spec, &styles)
                .map_err(|error| prefix_path(&container.path, error))?;
            let explicit_width = first_explicit_size(&container.children, "width");
            let explicit_height = first_explicit_size(&container.children, "height");
            let sizings = child_sizings(&container.children, view_defaults, strict)?;
            // The layers share one view. A shared scale sizes it once for all of them;
            // with independent scales the first layer that sets a size wins, and without
            // one the view is as big as the largest layer needs.
            let (position_axes, resolve) =
                layer_position_axes(&container.children, scales, &container.path)?;
            let mut children = parse_resolved_children(
                container.children,
                scales,
                view_defaults,
                strict,
                limits,
                color_time_keys,
                legends,
            )?;
            validate_layer_children(&children, &container.path)?;
            // Only the first layer's guides are drawn on a shared axis; every layer carries
            // the merged title, so their label bands agree.
            for child in &mut children {
                set_position_axes(child, &position_axes, resolve)?;
            }
            let (x_count, y_count) =
                shared_discrete_counts(&children, &resolve, &container.path, limits)?;
            let sizes: Vec<(f64, f64)> = children.iter().map(composition_node_dimensions).collect();
            let largest = sizes.iter().fold((0.0_f64, 0.0_f64), |(w, h), &(cw, ch)| {
                (w.max(cw), h.max(ch))
            });
            let width = shared_view_side(&children, &sizings, &resolve, Side::Width, x_count)
                .unwrap_or_else(|| explicit_width.map_or(largest.0, |index| sizes[index].0));
            let height = shared_view_side(&children, &sizings, &resolve, Side::Height, y_count)
                .unwrap_or_else(|| explicit_height.map_or(largest.1, |index| sizes[index].1));
            children
                .iter_mut()
                .for_each(|child| set_layer_view(child, width, height));
            let first = children.first().ok_or_else(|| {
                format!("{}.layer must be non-empty", path_or_root(&container.path))
            })?;
            let (width, height) = composition_node_dimensions(first);
            for child in &children[1..] {
                let (child_width, child_height) = composition_node_dimensions(child);
                if child_width != width || child_height != height {
                    return Err(format!(
                        "{}layer children must resolve to equal dimensions (expected {width}×{height}, got {child_width}×{child_height})",
                        node_path(&container.path)
                    ));
                }
            }
            check_composition_dimension(width, &container.path, "width", limits)?;
            check_composition_dimension(height, &container.path, "height", limits)?;
            Ok(VegaCompositionNode::Layer(Box::new(VegaLayerNode {
                path: container.path.clone(),
                children,
                width,
                height,
                title: node_title(
                    &container.raw_spec,
                    ChartJsTitleAlign::Center,
                    &container.path,
                    limits,
                )?,
                background: composition_background(&container.raw_spec, &container.path)?,
                view_box,
                resolve,
                legends: Default::default(),
            })))
        }
        ExpandedCompositionNode::Concat(container) => {
            validate_explicit_dimension(
                container.effective_width.as_ref(),
                &container.path,
                "width",
                limits,
            )?;
            validate_explicit_dimension(
                container.effective_height.as_ref(),
                &container.path,
                "height",
                limits,
            )?;
            let sizings = child_sizings(&container.children, view_defaults, strict)?;
            let facet = container.facet;
            let mut children = parse_resolved_children(
                container.children,
                scales,
                view_defaults,
                strict,
                limits,
                color_time_keys,
                legends,
            )?;
            let resolve = node_resolution(scales, &container.path)?;
            share_concat_views(&mut children, &sizings, &resolve, &container.path, limits)?;
            let layout = grid_layout(&container.raw_spec, &container.path, limits)?;
            // Vega-Lite merges the lengths across a single row or column.
            let has_common_side = [
                (layout.is_row(), Side::Height),
                (layout.is_column(), Side::Width),
            ]
            .into_iter()
            .any(|(single, side)| {
                single && common_side(&children, &sizings, &resolve, side).is_some()
            });
            let (width, height) = concat_dimensions(&children, &layout);
            check_composition_dimension(width, &container.path, "derived width", limits)?;
            check_composition_dimension(height, &container.path, "derived height", limits)?;
            Ok(VegaCompositionNode::Concat(Box::new(VegaConcatNode {
                path: container.path.clone(),
                children,
                width,
                height,
                has_common_side,
                layout,
                facet: facet.map(|facet| Box::new(facet.facet)),
                title: node_title(
                    &container.raw_spec,
                    ChartJsTitleAlign::Start,
                    &container.path,
                    limits,
                )?,
                background: composition_background(&container.raw_spec, &container.path)?,
                resolve,
                legends: Default::default(),
            })))
        }
    }
}

/// The styles of the marks in the layers, for the view they share.
fn view_styles(
    layers: &[ExpandedCompositionNode],
    styles: &mut Vec<super::vegalite::view_box::Style>,
) -> Result<(), String> {
    use super::vegalite::view_box::{merge_styles, unit_styles};
    for layer in layers {
        match layer {
            ExpandedCompositionNode::Unit(unit) => {
                let own = unit_styles(&unit.effective_spec)
                    .map_err(|error| prefix_path(&unit.path, error))?;
                merge_styles(styles, own);
            }
            ExpandedCompositionNode::Layer(layer) => view_styles(&layer.children, styles)?,
            ExpandedCompositionNode::Concat(_) => {}
        }
    }
    Ok(())
}

/// How each child asks to be sized before the shared domains are known.
fn child_sizings(
    children: &[ExpandedCompositionNode],
    view_defaults: ViewDefaults,
    strict: bool,
) -> Result<Vec<ChildSizing>, String> {
    children
        .iter()
        .map(|child| match child {
            ExpandedCompositionNode::Unit(unit) => unit
                .sizing(view_defaults, strict)
                .map(|sizing| ChildSizing::Unit(Box::new(sizing))),
            ExpandedCompositionNode::Layer(container)
            | ExpandedCompositionNode::Concat(container) => {
                child_sizings(&container.children, view_defaults, strict)
                    .map(ChildSizing::Container)
            }
        })
        .collect()
}

/// The category counts of the shared discrete x and y scales of a node's children.
fn shared_discrete_counts(
    children: &[crate::ir::VegaCompositionNode],
    resolve: &crate::ir::VegaCompositionResolve,
    path: &str,
    limits: &crate::guard::InputLimits,
) -> Result<(Option<usize>, Option<usize>), String> {
    let count = |channel: &str| -> Result<Option<usize>, String> {
        Ok(
            match ir_composition_domain(children, resolve, path, channel, limits.max_categories)? {
                Some(crate::ir::VegaScaleDomain::Categories(categories))
                    if scale_mode(resolve, channel) == crate::ir::VegaResolutionMode::Shared =>
                {
                    Some(categories.len())
                }
                _ => None,
            },
        )
    };
    Ok((count("x")?, count("y")?))
}

/// The sizings of every unit view below `children` that shares their parent's scale on
/// `side`, in document order.
fn sharing_views(
    children: &[crate::ir::VegaCompositionNode],
    sizings: &[ChildSizing],
    side: Side,
) -> Vec<super::vegalite::view_size::AxisSizing> {
    children
        .iter()
        .zip(sizings)
        .flat_map(|(child, sizing)| match sizing {
            ChildSizing::Unit(unit) => vec![side.pick(unit)],
            ChildSizing::Container(sizings) if shares_scale(child, side.channel()) => {
                sharing_views(ir_children(child), sizings, side)
            }
            ChildSizing::Container(_) => Vec::new(),
        })
        .collect()
}

/// Whether a container passes its parent's `channel` scale on to its children.
fn shares_scale(node: &crate::ir::VegaCompositionNode, channel: &str) -> bool {
    use crate::ir::VegaCompositionNode;
    let resolve = match node {
        VegaCompositionNode::Unit(_) => return true,
        VegaCompositionNode::Layer(layer) => &layer.resolve,
        VegaCompositionNode::Concat(concat) => &concat.resolve,
    };
    scale_mode(resolve, channel) == crate::ir::VegaResolutionMode::Shared
}

fn ir_children(node: &crate::ir::VegaCompositionNode) -> &[crate::ir::VegaCompositionNode] {
    use crate::ir::VegaCompositionNode;
    match node {
        VegaCompositionNode::Unit(_) => &[],
        VegaCompositionNode::Layer(layer) => &layer.children,
        VegaCompositionNode::Concat(concat) => &concat.children,
    }
}

/// The view size on `side` that the children of a node share with their scale, or `None`
/// when the scale is independent.
fn shared_view_side(
    children: &[crate::ir::VegaCompositionNode],
    sizings: &[ChildSizing],
    resolve: &crate::ir::VegaCompositionResolve,
    side: Side,
    count: Option<usize>,
) -> Option<f64> {
    if scale_mode(resolve, side.channel()) != crate::ir::VegaResolutionMode::Shared {
        return None;
    }
    let views = sharing_views(children, sizings, side);
    super::vegalite::view_size::AxisSizing::shared_size(&views, count)
}

/// The length on `side` that Vega-Lite merges the views of a concat to: all views have it,
/// and it does not come from the categories of a scale only one of them has.
fn common_side(
    children: &[crate::ir::VegaCompositionNode],
    sizings: &[ChildSizing],
    resolve: &crate::ir::VegaCompositionResolve,
    side: Side,
) -> Option<f64> {
    use crate::ir::{VegaCompositionNode, VegaResolutionMode};
    let along = |(width, height): (f64, f64)| match side {
        Side::Width => width,
        Side::Height => height,
    };
    let shared = scale_mode(resolve, side.channel()) == VegaResolutionMode::Shared;
    let mut common = None;
    for (child, sizing) in children.iter().zip(sizings) {
        let stepped = || {
            leaf_sizings(sizing, side)
                .iter()
                .any(|view| view.is_stepped())
        };
        let (length, stepped) = match (child, sizing) {
            (VegaCompositionNode::Unit(leaf), _) => {
                (along((leaf.spec.width, leaf.spec.height)), stepped())
            }
            (VegaCompositionNode::Layer(layer), ChildSizing::Container(sizings)) => {
                let length = along((layer.width, layer.height));
                let by_step =
                    is_sized_by_step(&layer.children, sizings, &layer.resolve, side, length);
                (length, stepped() && by_step)
            }
            (VegaCompositionNode::Concat(concat), ChildSizing::Container(sizings))
                if match side {
                    Side::Height => concat.layout.is_row(),
                    Side::Width => concat.layout.is_column(),
                } =>
            {
                let length = common_side(&concat.children, sizings, &concat.resolve, side)?;
                (length, false)
            }
            // A row has no width of its own, and a column no height.
            _ => return None,
        };
        let first = *common.get_or_insert(length);
        if !shared && (stepped || first != length) {
            return None;
        }
    }
    common
}

/// Size concat children whose scale is shared alike, as Vega-Lite does: a size or a step
/// set on one of them applies to all, and a discrete side spans all shared categories.
fn share_concat_views(
    children: &mut [crate::ir::VegaCompositionNode],
    sizings: &[ChildSizing],
    resolve: &crate::ir::VegaCompositionResolve,
    path: &str,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    let (x_count, y_count) = shared_discrete_counts(children, resolve, path, limits)?;
    let width = shared_view_side(children, sizings, resolve, Side::Width, x_count);
    let height = shared_view_side(children, sizings, resolve, Side::Height, y_count);
    children
        .iter_mut()
        .try_for_each(|child| resize_view(child, width, height, limits))
}

/// Give a concat child (and, through nested concats that keep sharing, its own children)
/// the shared view size; a `None` side keeps its own.
fn resize_view(
    node: &mut crate::ir::VegaCompositionNode,
    width: Option<f64>,
    height: Option<f64>,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    use crate::ir::VegaCompositionNode;
    let width = width.filter(|_| shares_scale(node, "x"));
    let height = height.filter(|_| shares_scale(node, "y"));
    if width.is_none() && height.is_none() {
        return Ok(());
    }
    match node {
        VegaCompositionNode::Unit(leaf) => {
            leaf.spec.width = width.unwrap_or(leaf.spec.width);
            leaf.spec.height = height.unwrap_or(leaf.spec.height);
            validate_parsed_dimensions(&leaf.spec, &leaf.path, limits)?;
        }
        VegaCompositionNode::Layer(layer) => {
            let width = width.unwrap_or(layer.width);
            let height = height.unwrap_or(layer.height);
            check_composition_dimension(width, &layer.path, "width", limits)?;
            check_composition_dimension(height, &layer.path, "height", limits)?;
            set_layer_view(node, width, height);
        }
        VegaCompositionNode::Concat(concat) => {
            for child in &mut concat.children {
                resize_view(child, width, height, limits)?;
            }
            let (width, height) = concat_dimensions(&concat.children, &concat.layout);
            check_composition_dimension(width, &concat.path, "derived width", limits)?;
            check_composition_dimension(height, &concat.path, "derived height", limits)?;
            concat.width = width;
            concat.height = height;
        }
    }
    Ok(())
}

/// The size of the views of a concat with its spacing.
fn concat_dimensions(
    children: &[crate::ir::VegaCompositionNode],
    layout: &crate::ir::VegaGridLayout,
) -> (f64, f64) {
    let sizes: Vec<_> = children.iter().map(composition_node_dimensions).collect();
    let (width, height) = layout.span(&sizes);
    let gaps = layout.gaps(sizes.len());
    (width + gaps.0, height + gaps.1)
}

fn validate_layer_children(
    children: &[crate::ir::VegaCompositionNode],
    path: &str,
) -> Result<(), String> {
    fn check_node(node: &crate::ir::VegaCompositionNode, path: &str) -> Result<(), String> {
        match node {
            crate::ir::VegaCompositionNode::Unit(leaf) => {
                if matches!(
                    &leaf.spec.kind,
                    crate::ir::ChartKind::Bar { .. }
                        | crate::ir::ChartKind::Line { .. }
                        | crate::ir::ChartKind::Trail
                        | crate::ir::ChartKind::Scatter
                        | crate::ir::ChartKind::Bubble
                        | crate::ir::ChartKind::Square
                        | crate::ir::ChartKind::VegaRect { .. }
                        | crate::ir::ChartKind::VegaImage(_)
                        | crate::ir::ChartKind::VegaText(_)
                        | crate::ir::ChartKind::VegaTick(_)
                        | crate::ir::ChartKind::ErrorMark(_)
                        | crate::ir::ChartKind::VegaRule(_)
                        | crate::ir::ChartKind::VegaBoxPlot(_)
                        | crate::ir::ChartKind::GeoShape { .. }
                ) {
                    Ok(())
                } else {
                    Err(format!(
                        "{path} uses a mark that cannot share a Cartesian layer frame"
                    ))
                }
            }
            crate::ir::VegaCompositionNode::Layer(layer) => {
                validate_layer_children(&layer.children, &layer.path)
            }
            crate::ir::VegaCompositionNode::Concat(_) => Err(format!(
                "{path} concat node cannot be nested inside a layer"
            )),
        }
    }

    for (index, child) in children.iter().enumerate() {
        let child_path = if path.is_empty() {
            format!("layer[{index}]")
        } else {
            format!("{path}.layer[{index}]")
        };
        check_node(child, &child_path)?;
    }
    Ok(())
}

fn parse_resolved_children(
    children: Vec<ExpandedCompositionNode>,
    scales: &ResolvedScaleInput,
    view_defaults: ViewDefaults,
    strict: bool,
    limits: &crate::guard::InputLimits,
    color_time_keys: &super::vegalite::timeunit::ColorTimeKeys,
    legends: &mut LeafLegends<'_>,
) -> Result<Vec<crate::ir::VegaCompositionNode>, String> {
    // Formatting can lengthen text labels past the raw bytes the composition preflight
    // counted, so each child parses against what its earlier siblings left of the text budget.
    let mut remaining = limits.clone();
    let mut parsed = Vec::with_capacity(children.len());
    for child in children {
        let node = parse_resolved_node(
            child,
            scales,
            view_defaults,
            strict,
            &remaining,
            color_time_keys,
            legends,
        )?;
        let used = node_text_bytes(&node);
        if used > remaining.max_total_text_bytes {
            return Err(format!(
                "Vega-Lite composition text label bytes exceed max_total_text_bytes ({})",
                limits.max_total_text_bytes
            ));
        }
        remaining.max_total_text_bytes -= used;
        parsed.push(node);
    }
    Ok(parsed)
}

/// Text and font-family attribute bytes a parsed node's text marks draw, as the guard counts
/// them.
fn node_text_bytes(node: &crate::ir::VegaCompositionNode) -> usize {
    match node {
        crate::ir::VegaCompositionNode::Unit(leaf) => match &leaf.spec.kind {
            crate::ir::ChartKind::VegaText(data) => {
                data.marks.iter().fold(0usize, |total, mark| {
                    let budget = crate::guard::vega_text_mark_budget(mark);
                    total
                        .saturating_add(budget.text_bytes)
                        .saturating_add(budget.font_attribute_bytes)
                })
            }
            _ => 0,
        },
        crate::ir::VegaCompositionNode::Layer(layer) => {
            layer.children.iter().fold(0usize, |total, child| {
                total.saturating_add(node_text_bytes(child))
            })
        }
        crate::ir::VegaCompositionNode::Concat(concat) => {
            concat.children.iter().fold(0usize, |total, child| {
                total.saturating_add(node_text_bytes(child))
            })
        }
    }
}

/// The width and height sizing of one unit view.
type UnitSizing = (
    super::vegalite::view_size::AxisSizing,
    super::vegalite::view_size::AxisSizing,
);

/// The unit sizings of a node's children, shaped like the composition.
enum ChildSizing {
    Unit(Box<UnitSizing>),
    Container(Vec<ChildSizing>),
}

/// A side of a view, with the position channel whose scale runs along it.
#[derive(Clone, Copy)]
enum Side {
    Width,
    Height,
}

impl Side {
    fn channel(self) -> &'static str {
        match self {
            Self::Width => "x",
            Self::Height => "y",
        }
    }

    fn pick(self, sizing: &UnitSizing) -> super::vegalite::view_size::AxisSizing {
        match self {
            Self::Width => sizing.0,
            Self::Height => sizing.1,
        }
    }
}

/// Index of the first layer child that sets `key` itself (or through a nested layer).
fn first_explicit_size(children: &[ExpandedCompositionNode], key: &str) -> Option<usize> {
    fn sets(node: &ExpandedCompositionNode, key: &str) -> bool {
        match node {
            // `null` asks for the default size, like leaving the key out.
            ExpandedCompositionNode::Unit(unit) => unit
                .effective_spec
                .get(key)
                .is_some_and(|size| !size.is_null()),
            ExpandedCompositionNode::Layer(layer) => {
                let own = if key == "width" {
                    &layer.effective_width
                } else {
                    &layer.effective_height
                };
                own.as_ref().is_some_and(|size| !size.is_null())
                    || layer.children.iter().any(|child| sets(child, key))
            }
            ExpandedCompositionNode::Concat(_) => false,
        }
    }
    children.iter().position(|child| sets(child, key))
}

/// The merged axes that layers share, and how the layer at `path` resolves them.
fn layer_position_axes(
    children: &[ExpandedCompositionNode],
    scales: &ResolvedScaleInput,
    path: &str,
) -> Result<(PositionAxes, crate::ir::VegaCompositionResolve), String> {
    use crate::ir::VegaResolutionMode::{Independent, Shared};
    let axes = children
        .iter()
        .map(|child| match child {
            ExpandedCompositionNode::Unit(unit) => Ok(unit.position_axes.clone()),
            ExpandedCompositionNode::Layer(container) => {
                // The axes a nested layer keeps apart have titles of their own.
                let (axes, resolve) =
                    layer_position_axes(&container.children, scales, &container.path)?;
                Ok(axes.only(resolve.x_axis == Shared, resolve.y_axis == Shared))
            }
            ExpandedCompositionNode::Concat(_) => Ok(PositionAxes::default()),
        })
        .try_fold(PositionAxes::default(), |axes, child: Result<_, String>| {
            Ok::<_, String>(axes.merge(child?))
        })?;
    let mut resolve = node_resolution(scales, path)?;
    let (x_apart, y_apart) = axes.are_apart();
    if x_apart {
        resolve.x_axis = Independent;
    }
    if y_apart {
        resolve.y_axis = Independent;
    }
    Ok((axes, resolve))
}

/// Set the shared axes of every unit view in a layer.
fn set_position_axes(
    node: &mut crate::ir::VegaCompositionNode,
    axes: &PositionAxes,
    mut resolve: crate::ir::VegaCompositionResolve,
) -> Result<(), String> {
    use crate::ir::{VegaCompositionNode, VegaResolutionMode};
    match node {
        VegaCompositionNode::Unit(leaf) => {
            let shared = |mode| mode == VegaResolutionMode::Shared;
            axes.apply_shared(
                &mut leaf.spec,
                shared(resolve.x_axis),
                shared(resolve.y_axis),
            )
            .map_err(|error| prefix_path(&leaf.path, error))?;
        }
        VegaCompositionNode::Layer(layer) => {
            if layer.resolve.x_axis == VegaResolutionMode::Independent {
                resolve.x_axis = VegaResolutionMode::Independent;
            }
            if layer.resolve.y_axis == VegaResolutionMode::Independent {
                resolve.y_axis = VegaResolutionMode::Independent;
            }
            for child in &mut layer.children {
                set_position_axes(child, axes, resolve)?;
            }
        }
        VegaCompositionNode::Concat(_) => {}
    }
    Ok(())
}

/// Give a layer child the size of the shared view.
fn set_layer_view(node: &mut crate::ir::VegaCompositionNode, width: f64, height: f64) {
    match node {
        crate::ir::VegaCompositionNode::Unit(leaf) => {
            leaf.spec.width = width;
            leaf.spec.height = height;
        }
        crate::ir::VegaCompositionNode::Layer(layer) => {
            layer.width = width;
            layer.height = height;
            for child in &mut layer.children {
                set_layer_view(child, width, height);
            }
        }
        crate::ir::VegaCompositionNode::Concat(_) => {}
    }
}

fn composition_node_dimensions(node: &crate::ir::VegaCompositionNode) -> (f64, f64) {
    match node {
        crate::ir::VegaCompositionNode::Unit(leaf) => (leaf.spec.width, leaf.spec.height),
        crate::ir::VegaCompositionNode::Layer(layer) => (layer.width, layer.height),
        crate::ir::VegaCompositionNode::Concat(concat) => (concat.width, concat.height),
    }
}

fn node_resolution(
    scales: &ResolvedScaleInput,
    path: &str,
) -> Result<crate::ir::VegaCompositionResolve, String> {
    scales.node_resolve.get(path).copied().ok_or_else(|| {
        format!(
            "{}resolved composition settings are missing",
            node_path(path)
        )
    })
}

/// The title of a composition node.
fn node_title(
    spec: &Value,
    default_align: ChartJsTitleAlign,
    path: &str,
    limits: &crate::guard::InputLimits,
) -> Result<Option<Box<VegaTitle>>, String> {
    let title = spec
        .get("title")
        .map(|title| composition_title(title, default_align, path, limits));
    Ok(title.transpose()?.flatten())
}

fn composition_title(
    title: &Value,
    default_align: ChartJsTitleAlign,
    path: &str,
    limits: &crate::guard::InputLimits,
) -> Result<Option<Box<VegaTitle>>, String> {
    super::vegalite::view::resolve_title(title, default_align, limits)
        .map(|title| title.map(Box::new))
        .map_err(|error| format!("{}.{error}", path_or_root(path)))
}

fn composition_background(spec: &Value, path: &str) -> Result<Option<crate::ir::Color>, String> {
    match spec.get("background") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(color)) => crate::color::parse_color(color)
            .map(Some)
            .ok_or_else(|| format!("{}.background must be a valid color", path_or_root(path))),
        Some(_) => Err(format!(
            "{}.background must be a color string",
            path_or_root(path)
        )),
    }
}

/// Read `columns`, `align`, `spacing`, `center` and `bounds` of a concatenation.
fn grid_layout(
    spec: &Value,
    path: &str,
    limits: &crate::guard::InputLimits,
) -> Result<crate::ir::VegaGridLayout, String> {
    use crate::ir::{VegaGridAlign, VegaGridLayout, VegaRowCol};
    let place = path_or_root(path);
    let member = |key: &str| spec.get(key).filter(|value| !value.is_null());
    // Rows and columns take one value, or one each under `row` and `column`.
    let sides = |key: &str| -> Result<VegaRowCol<Option<(&Value, String)>>, String> {
        let value = member(key);
        let Some(object) = value.and_then(Value::as_object) else {
            let one = value.map(|value| (value, format!("{place}.{key}")));
            return Ok(VegaRowCol {
                row: one.clone(),
                column: one,
            });
        };
        if let Some(other) = object
            .keys()
            .find(|other| !matches!(other.as_str(), "row" | "column"))
        {
            return Err(format!("unknown key: {place}.{key}.{other}"));
        }
        let side = |side: &str| {
            let value = object.get(side).filter(|value| !value.is_null())?;
            Some((value, format!("{place}.{key}.{side}")))
        };
        Ok(VegaRowCol {
            row: side("row"),
            column: side("column"),
        })
    };
    let spacing = |value: Option<(&Value, String)>| {
        let Some((value, place)) = value else {
            return Ok(DEFAULT_SPACING);
        };
        let spacing = value
            .as_f64()
            .ok_or_else(|| format!("{place} must be a number"))?;
        if !spacing.is_finite() || spacing < 0.0 || spacing > limits.max_dimension_px {
            return Err(format!(
                "{place} must be finite, non-negative, and at most {} px",
                limits.max_dimension_px
            ));
        }
        Ok(spacing)
    };
    let align = |value: Option<(&Value, String)>| match value {
        // Naming one side only leaves the other without an alignment.
        None if member("align").is_some() => Ok(VegaGridAlign::None),
        None => Ok(VegaGridAlign::Each),
        Some((value, place)) => match value.as_str() {
            Some("all") => Ok(VegaGridAlign::All),
            Some("each") => Ok(VegaGridAlign::Each),
            Some("none") => Ok(VegaGridAlign::None),
            _ => Err(format!("{place} must be \"all\", \"each\" or \"none\"")),
        },
    };
    let center = |value: Option<(&Value, String)>| match value {
        None => Ok(false),
        Some((value, place)) => value
            .as_bool()
            .ok_or_else(|| format!("{place} must be a boolean")),
    };
    let columns = if spec.get("vconcat").is_some() {
        std::num::NonZeroUsize::new(1)
    } else {
        match member("columns").filter(|_| spec.get("concat").is_some()) {
            // Vega takes 0 for no columns given.
            None => None,
            Some(columns) => std::num::NonZeroUsize::new(
                columns
                    .as_f64()
                    .filter(|columns| columns.fract() == 0.0 && *columns >= 0.0)
                    .ok_or_else(|| format!("{place}.columns must be a whole number"))?
                    as usize,
            ),
        }
    };
    let flush = match member("bounds").map(Value::as_str) {
        None | Some(Some("full")) => false,
        Some(Some("flush")) => true,
        Some(_) => return Err(format!("{place}.bounds must be \"full\" or \"flush\"")),
    };
    let (spacings, aligns, centers) = (sides("spacing")?, sides("align")?, sides("center")?);
    Ok(VegaGridLayout {
        columns,
        align: VegaRowCol {
            row: align(aligns.row)?,
            column: align(aligns.column)?,
        },
        spacing: VegaRowCol {
            row: spacing(spacings.row)?,
            column: spacing(spacings.column)?,
        },
        center: VegaRowCol {
            row: center(centers.row)?,
            column: center(centers.column)?,
        },
        flush,
    })
}

fn validate_parsed_dimensions(
    spec: &crate::ir::ChartSpec,
    path: &str,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    check_composition_dimension(spec.width, path, "width", limits)?;
    check_composition_dimension(spec.height, path, "height", limits)
}

fn validate_explicit_dimension(
    value: Option<&Value>,
    path: &str,
    label: &str,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    match value.filter(|value| !value.is_null()) {
        None => Ok(()),
        Some(Value::Number(number)) => {
            let value = number.as_f64().ok_or_else(|| {
                format!("{}.{} must be a finite number", path_or_root(path), label)
            })?;
            check_composition_dimension(value, path, label, limits)
        }
        // `{"step": n}`: the unit's view size resolver checks it, and the resolved size is
        // checked with the other parsed dimensions.
        Some(Value::Object(_)) => Ok(()),
        // The default continuous size.
        Some(Value::String(size)) if size == "container" => Ok(()),
        Some(_) => Err(format!(
            "{}.{} must be a finite number",
            path_or_root(path),
            label
        )),
    }
}

fn check_composition_dimension(
    value: f64,
    path: &str,
    label: &str,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    if !value.is_finite() || value < limits.min_dimension_px || value > limits.max_dimension_px {
        return Err(format!(
            "{}.{} must be between {} and {} px",
            path_or_root(path),
            label,
            limits.min_dimension_px,
            limits.max_dimension_px
        ));
    }
    Ok(())
}

pub(in crate::frontend) fn parsed_leaf_domains(
    spec: &crate::ir::ChartSpec,
) -> crate::ir::VegaLeafScaleDomains {
    let mut domains = drawn_leaf_domains(spec);
    // Values that are pixels have no scale to share.
    if spec.x_axis.holds_pixels() {
        domains.x = None;
    }
    if spec.y_axis.holds_pixels() {
        domains.y = None;
    }
    domains
}

fn drawn_leaf_domains(spec: &crate::ir::ChartSpec) -> crate::ir::VegaLeafScaleDomains {
    use crate::ir::{ChartKind, ErrorMarkOrient, VegaBoxPlotOrient, XPositions};
    let mut domains = crate::ir::VegaLeafScaleDomains::default();
    if let XPositions::Temporal { unix_millis } = &spec.x_positions {
        domains.x = temporal_domain(unix_millis.iter().copied());
    }
    if let XPositions::Linear { values } = &spec.x_positions {
        domains.x = numeric_domain(
            values
                .iter()
                .copied()
                // The bins of a binned axis reach past their middles.
                .chain(spec.x_axis.min)
                .chain(spec.x_axis.max),
        );
    }
    match &spec.kind {
        ChartKind::VegaRect {
            x_labels, y_labels, ..
        } => {
            domains.x = category_domain(x_labels.clone());
            domains.y = category_domain(y_labels.clone());
        }
        ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square => {
            domains.x = point_position_domain(
                &spec.x_axis,
                spec.series
                    .iter()
                    .flat_map(|series| series.points.iter().map(|point| point.x))
                    // The bins of a binned axis reach past the points in their middles.
                    .chain(spec.x_axis.min)
                    .chain(spec.x_axis.max),
            );
            domains.y = point_position_domain(
                &spec.y_axis,
                spec.series
                    .iter()
                    .flat_map(|series| series.points.iter().map(|point| point.y))
                    .chain(spec.y_axis.min)
                    .chain(spec.y_axis.max),
            );
        }
        ChartKind::VegaText(data) => {
            domains.x = point_position_domain(
                &spec.x_axis,
                data.marks
                    .iter()
                    .map(|mark| mark.point.x)
                    .chain(spec.x_axis.min)
                    .chain(spec.x_axis.max),
            );
            domains.y = point_position_domain(
                &spec.y_axis,
                data.marks
                    .iter()
                    .map(|mark| mark.point.y)
                    .chain(spec.y_axis.min)
                    .chain(spec.y_axis.max),
            );
        }
        ChartKind::VegaRule(data) => {
            let x_values = data
                .segments
                .iter()
                .flat_map(|segment| [segment.x1, segment.x2]);
            let y_values = data
                .segments
                .iter()
                .flat_map(|segment| [segment.y1, segment.y2]);
            domains.x = rule_position_domain(x_values, &data.x_categories);
            domains.y = rule_position_domain(y_values, &data.y_categories);
        }
        ChartKind::VegaTick(data) => {
            let x_values = data.marks.iter().map(|mark| match mark.x {
                crate::ir::VegaTickPosition::Center | crate::ir::VegaTickPosition::Fixed(_) => {
                    crate::ir::ErrorPosition::FullAxis
                }
                crate::ir::VegaTickPosition::Category(index) => {
                    crate::ir::ErrorPosition::Category(index)
                }
                crate::ir::VegaTickPosition::Quantitative(value) => {
                    crate::ir::ErrorPosition::Quantitative(value)
                }
                crate::ir::VegaTickPosition::Temporal(value) => {
                    crate::ir::ErrorPosition::Temporal(value)
                }
            });
            let y_values = data.marks.iter().map(|mark| match mark.y {
                crate::ir::VegaTickPosition::Center | crate::ir::VegaTickPosition::Fixed(_) => {
                    crate::ir::ErrorPosition::FullAxis
                }
                crate::ir::VegaTickPosition::Category(index) => {
                    crate::ir::ErrorPosition::Category(index)
                }
                crate::ir::VegaTickPosition::Quantitative(value) => {
                    crate::ir::ErrorPosition::Quantitative(value)
                }
                crate::ir::VegaTickPosition::Temporal(value) => {
                    crate::ir::ErrorPosition::Temporal(value)
                }
            });
            domains.x = error_position_domain(x_values, &data.x_categories);
            domains.y = error_position_domain(y_values, &data.y_categories);
        }
        ChartKind::VegaBoxPlot(data) => {
            let values = data.groups.iter().flat_map(|group| {
                std::iter::once(group.summary.data_min)
                    .chain(std::iter::once(group.summary.data_max))
                    .chain(group.summary.outliers.iter().copied())
            });
            if data.orient == VegaBoxPlotOrient::Vertical {
                domains.x = category_domain(data.categories.clone());
                domains.y = numeric_domain(values);
            } else {
                domains.x = numeric_domain(values);
                domains.y = category_domain(data.categories.clone());
            }
        }
        ChartKind::ErrorMark(data) => {
            let position_domain = error_position_domain(
                data.ranges.iter().map(|range| range.position),
                &spec.categories,
            );
            let measure_domain = numeric_domain(
                data.ranges
                    .iter()
                    .flat_map(|range| [range.lower, range.center, range.upper]),
            );
            if data.orient == ErrorMarkOrient::Vertical {
                domains.x = position_domain;
                domains.y = measure_domain;
            } else {
                domains.x = measure_domain;
                domains.y = position_domain;
            }
        }
        ChartKind::Bar {
            horizontal: false,
            value_stacked,
            ..
        } => {
            domains.x = category_domain(spec.categories.clone());
            let stacked = *value_stacked && holds_stacks(&spec.y_axis);
            domains.y = series_value_domain(&spec.series, stacked, spec.y_axis.ticks.vega_stack);
        }
        // Horizontal bars put the categories on y and the values on x.
        ChartKind::Bar {
            horizontal: true,
            value_stacked,
            ..
        } => {
            let stacked = *value_stacked && holds_stacks(&spec.x_axis);
            domains.x = series_value_domain(&spec.series, stacked, spec.x_axis.ticks.vega_stack);
            domains.y = category_domain(spec.categories.clone());
        }
        ChartKind::Line { stacked, .. } => {
            if domains.x.is_none() {
                domains.x = category_domain(spec.categories.clone());
            }
            domains.y = series_value_domain(&spec.series, *stacked, spec.y_axis.ticks.vega_stack);
        }
        ChartKind::Trail => {
            if domains.x.is_none() {
                domains.x = category_domain(spec.categories.clone());
            }
            domains.y = series_value_domain(&spec.series, false, None);
        }
        _ => {}
    }
    // Discrete positions on point and text marks (a point scale) share the category domain.
    if matches!(
        spec.kind,
        ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square | ChartKind::VegaText(_)
    ) {
        if !spec.x_axis.ticks.point_labels.is_empty() {
            domains.x = category_domain(spec.x_axis.ticks.point_labels.clone());
        }
        if !spec.y_axis.ticks.point_labels.is_empty() {
            // The y labels run bottom-up; the domain runs top-down.
            let mut labels = spec.y_axis.ticks.point_labels.clone();
            labels.reverse();
            domains.y = category_domain(labels);
        }
    }
    // Explicit domains take the place of the data.
    for (axis, domain) in [
        (&spec.x_axis, &mut domains.x),
        (&spec.y_axis, &mut domains.y),
    ] {
        // Marks at a fixed place have no scale.
        if axis.ticks.vega_fixed.is_some() {
            *domain = None;
        }
        if let (Some(range), Some(crate::ir::VegaScaleDomain::Numeric { min, max })) =
            (axis.ticks.vega_range, domain.as_mut())
        {
            (*min, *max) = (min.min(range.0), max.max(range.1));
        }
        if let Some(explicit) = axis
            .ticks
            .vega_band
            .as_ref()
            .and_then(|band| band.domain.clone())
        {
            *domain = category_domain(explicit);
        }
    }
    // All bins of a binned channel, also those that a part of a facet has no records in.
    for (axis, domain) in [
        (&spec.x_axis, &mut domains.x),
        (&spec.y_axis, &mut domains.y),
    ] {
        if let Some((low, high)) = axis.ticks.vega.and_then(|vega| vega.bins)
            && let Some(crate::ir::VegaScaleDomain::Numeric { min, max }) = domain
        {
            (*min, *max) = (min.min(low), max.max(high));
        }
    }
    // The data of stacked marks hold both of their ends.
    for (axis, domain) in [
        (&spec.x_axis, &mut domains.x),
        (&spec.y_axis, &mut domains.y),
    ] {
        if axis.ticks.vega.is_some_and(|vega| vega.from_zero)
            && let Some(crate::ir::VegaScaleDomain::Numeric { min, max }) = domain
        {
            (*min, *max) = (min.min(0.0), max.max(0.0));
        }
    }
    domains
}

fn category_domain(values: Vec<String>) -> Option<crate::ir::VegaScaleDomain> {
    (!values.is_empty()).then_some(crate::ir::VegaScaleDomain::Categories(values))
}

fn numeric_domain(values: impl IntoIterator<Item = f64>) -> Option<crate::ir::VegaScaleDomain> {
    let mut values = values.into_iter().filter(|value| value.is_finite());
    let first = values.next()?;
    let (min, max) = values.fold((first, first), |(min, max), value| {
        (min.min(value), max.max(value))
    });
    Some(crate::ir::VegaScaleDomain::Numeric { min, max })
}

/// A point or text position's domain: Unix milliseconds on a time axis, so the mark can
/// share a temporal scale with lines, rules and ticks; numbers otherwise.
fn point_position_domain(
    axis: &crate::ir::AxisSpec,
    values: impl IntoIterator<Item = f64>,
) -> Option<crate::ir::VegaScaleDomain> {
    if axis.scale_kind == crate::ir::ScaleKind::Time {
        temporal_domain(
            values
                .into_iter()
                .filter(|value| value.is_finite())
                .map(|value| value.round() as i64),
        )
    } else {
        numeric_domain(values)
    }
}

fn temporal_domain(values: impl IntoIterator<Item = i64>) -> Option<crate::ir::VegaScaleDomain> {
    let mut values = values.into_iter();
    let first = values.next()?;
    let (min_millis, max_millis) = values.fold((first, first), |(min, max), value| {
        (min.min(value), max.max(value))
    });
    Some(crate::ir::VegaScaleDomain::Temporal {
        min_millis,
        max_millis,
    })
}

fn rule_position_domain(
    positions: impl IntoIterator<Item = crate::ir::VegaRulePosition>,
    categories: &[String],
) -> Option<crate::ir::VegaScaleDomain> {
    use crate::ir::VegaRulePosition;
    let positions = positions.into_iter().collect::<Vec<_>>();
    if positions
        .iter()
        .any(|position| matches!(position, VegaRulePosition::Temporal(_)))
    {
        return temporal_domain(positions.iter().filter_map(|position| match position {
            VegaRulePosition::Temporal(value) => Some(*value),
            _ => None,
        }));
    }
    if positions
        .iter()
        .any(|position| matches!(position, VegaRulePosition::Quantitative(_)))
    {
        return numeric_domain(positions.iter().filter_map(|position| match position {
            VegaRulePosition::Quantitative(value) => Some(*value),
            _ => None,
        }));
    }
    let category_count = positions
        .iter()
        .filter_map(|position| match position {
            VegaRulePosition::Category(index) => Some(*index),
            _ => None,
        })
        .max()
        .map_or(0, |index| index + 1);
    category_domain(categories.iter().take(category_count).cloned().collect())
}

fn error_position_domain(
    positions: impl IntoIterator<Item = crate::ir::ErrorPosition>,
    categories: &[String],
) -> Option<crate::ir::VegaScaleDomain> {
    use crate::ir::ErrorPosition;
    let positions = positions.into_iter().collect::<Vec<_>>();
    if positions
        .iter()
        .any(|position| matches!(position, ErrorPosition::Temporal(_)))
    {
        return temporal_domain(positions.iter().filter_map(|position| match position {
            ErrorPosition::Temporal(value) => Some(*value),
            _ => None,
        }));
    }
    if positions
        .iter()
        .any(|position| matches!(position, ErrorPosition::Quantitative(_)))
    {
        return numeric_domain(positions.iter().filter_map(|position| match position {
            ErrorPosition::Quantitative(value) => Some(*value),
            _ => None,
        }));
    }
    let category_count = positions
        .iter()
        .filter_map(|position| match position {
            ErrorPosition::Category(index) => Some(*index),
            _ => None,
        })
        .max()
        .map_or(0, |index| index + 1);
    category_domain(categories.iter().take(category_count).cloned().collect())
}

/// Whether bars stack from zero on this axis. Single aggregates do not, and their domain
/// can leave out zero.
fn holds_stacks(axis: &crate::ir::AxisSpec) -> bool {
    axis.ticks.vega.is_none_or(|vega| vega.from_zero)
}

fn series_value_domain(
    series: &[crate::ir::Series],
    stacked: bool,
    mode: Option<crate::ir::VegaStack>,
) -> Option<crate::ir::VegaScaleDomain> {
    if stacked {
        let point_count = series
            .iter()
            .map(|series| match series.row_categories() {
                Some(rows) => rows.last().map_or(0, |last| last + 1),
                None => series.values.len(),
            })
            .max()
            .unwrap_or(0);
        let mut values = Vec::with_capacity(point_count.saturating_mul(2));
        for index in 0..point_count {
            let mut positive = 0.0;
            let mut negative = 0.0;
            for item in series {
                // A missing value (NaN) stacks as zero.
                for &value in item.values_in(index).iter().filter(|v| v.is_finite()) {
                    if value >= 0.0 {
                        positive += value;
                    } else {
                        negative += value;
                    }
                }
            }
            if let Some(mode) = mode {
                positive = mode.end(positive);
            }
            values.extend([positive, negative]);
        }
        numeric_domain(values)
    } else {
        numeric_domain(
            series
                .iter()
                .flat_map(|series| series.values.iter().copied()),
        )
    }
}

fn finalize_position_domains(
    node: &mut crate::ir::VegaCompositionNode,
    shared_orders: &BTreeMap<(&'static str, String), Vec<String>>,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    match node {
        crate::ir::VegaCompositionNode::Unit(_) => Ok(()),
        crate::ir::VegaCompositionNode::Layer(layer) => {
            for child in &mut layer.children {
                finalize_position_domains(child, shared_orders, limits)?;
            }
            share_number_formats(&mut layer.children, &layer.resolve);
            apply_shared_position_domains(
                &mut layer.children,
                &layer.resolve,
                &layer.path,
                shared_orders,
                limits,
            )
        }
        crate::ir::VegaCompositionNode::Concat(concat) => {
            for child in &mut concat.children {
                finalize_position_domains(child, shared_orders, limits)?;
            }
            apply_shared_position_domains(
                &mut concat.children,
                &concat.resolve,
                &concat.path,
                shared_orders,
                limits,
            )
        }
    }
}

/// Check that the merged log scales have a place for the data of all their views.
fn check_log_domains(node: &crate::ir::VegaCompositionNode) -> Result<(), String> {
    let crate::ir::VegaCompositionNode::Unit(leaf) = node else {
        return ir_children(node).iter().try_for_each(check_log_domains);
    };
    // An explicit domain takes the place of the data in `leaf.scales`.
    let data = parsed_leaf_domains(&leaf.spec);
    for channel in ["x", "y"] {
        for domains in [&leaf.scales, &data] {
            super::vegalite::scale::check_log_domain(&leaf.spec, domains, channel)
                .map_err(|error| prefix_path(&leaf.path, error))?;
        }
    }
    Ok(())
}

/// Check that explicit domains, once merged, hold all categories of their views.
fn check_category_domains(node: &crate::ir::VegaCompositionNode) -> Result<(), String> {
    let crate::ir::VegaCompositionNode::Unit(leaf) = node else {
        return ir_children(node)
            .iter()
            .try_for_each(check_category_domains);
    };
    for channel in ["x", "y"] {
        if let Some(band) = &position_axis(&leaf.spec, channel).ticks.vega_band
            && let Some(domain) = &band.domain
            && let Some(labels) =
                crate::layout::vega_composition::category_labels(&leaf.spec, channel)
        {
            super::vegalite::scale::check_domain(domain, &labels, channel)
                .map_err(|error| prefix_path(&leaf.path, error))?;
        }
    }
    Ok(())
}

/// Layers on one axis write its numbers in the format of the first one that has any.
fn share_number_formats(
    children: &mut [crate::ir::VegaCompositionNode],
    resolve: &crate::ir::VegaCompositionResolve,
) {
    for channel in ["x", "y"] {
        let mut format = None;
        for_each_layer_on_axis(children, resolve, channel, &mut |spec| {
            if format.is_none() {
                format.clone_from(&position_axis_mut(spec, channel).ticks.format);
            }
        });
        if format.is_none() {
            continue;
        }
        for_each_layer_on_axis(children, resolve, channel, &mut |spec| {
            let ticks = &mut position_axis_mut(spec, channel).ticks;
            if ticks.vega.is_some() && ticks.format.is_none() {
                ticks.format.clone_from(&format);
            }
        });
    }
}

/// Run `apply` on every unit that draws on the one `channel` axis of these layers, if they
/// share it. Nested layers with axes of their own are left out.
fn for_each_layer_on_axis(
    children: &mut [crate::ir::VegaCompositionNode],
    resolve: &crate::ir::VegaCompositionResolve,
    channel: &str,
    apply: &mut impl FnMut(&mut crate::ir::ChartSpec),
) {
    let shared = crate::ir::VegaResolutionMode::Shared;
    let axis = if channel == "x" {
        resolve.x_axis
    } else {
        resolve.y_axis
    };
    if axis != shared || scale_mode(resolve, channel) != shared {
        return;
    }
    for child in children {
        match child {
            crate::ir::VegaCompositionNode::Unit(leaf) => apply(&mut leaf.spec),
            crate::ir::VegaCompositionNode::Layer(layer) => {
                for_each_layer_on_axis(&mut layer.children, &layer.resolve, channel, apply);
            }
            _ => {}
        }
    }
}

fn apply_shared_position_domains(
    children: &mut [crate::ir::VegaCompositionNode],
    resolve: &crate::ir::VegaCompositionResolve,
    path: &str,
    shared_orders: &BTreeMap<(&'static str, String), Vec<String>>,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    let max_categories = limits.max_categories;
    for channel in ["x", "y"] {
        if scale_mode(resolve, channel) != crate::ir::VegaResolutionMode::Shared {
            continue;
        }
        let mut domain = None;
        for child in children.iter() {
            if let Some(child_domain) = ir_node_domain(child, channel, max_categories)? {
                domain = Some(union_scale_domains(
                    domain,
                    child_domain,
                    &format!("{}.resolve.scale.{channel}", path_or_root(path)),
                    Some(("max_categories", max_categories)),
                )?);
            }
        }
        if let Some(mut domain) = domain {
            sort_shared_domain(&mut domain, shared_orders.get(&(channel, path.to_owned())));
            // Every child gets a copy of the shared domain, so check its categories before
            // cloning (the guard checks the copies again for IR built without the parser).
            if let crate::ir::VegaScaleDomain::Categories(labels) = &domain {
                crate::guard::validate_point_labels(
                    &format!("{}.resolve.scale.{channel} shared", path_or_root(path)),
                    labels,
                    limits,
                )?;
            }
            // A shared discrete x scale is a band scale as soon as one child draws bars.
            // Vega-Lite then centers every layered mark (lines, points, rules) in the
            // band, so propagate the bar's category offset to all siblings. The first unit
            // decides the padding of the scale, and every bar fills the resulting band.
            if matches!(domain, crate::ir::VegaScaleDomain::Categories(_)) {
                let offset = channel == "x"
                    && children
                        .iter()
                        .any(|child| any_sharing_leaf(child, "x", &|spec| spec.x_axis.offset));
                let band = shared_band(children, channel);
                if let Some(explicit) = band.as_ref().and_then(|band| band.domain.clone()) {
                    check_shared_count(&explicit, path, channel, max_categories)?;
                    domain = crate::ir::VegaScaleDomain::Categories(explicit);
                }
                check_shared_copies(&domain, children, path, channel, limits)?;
                for child in children.iter_mut() {
                    for_each_sharing_leaf(child, channel, &mut |spec| {
                        if offset {
                            spec.x_axis.offset = true;
                        }
                        if let Some(band) = &band {
                            super::vegalite::scale::set_shared_band(spec, channel, band);
                        }
                    });
                }
            }
            if !matches!(domain, crate::ir::VegaScaleDomain::Categories(_))
                && let Some(scale) = shared_numeric_scale(children, channel)
            {
                if let Some(explicit) = &scale.set.domain {
                    domain = match domain {
                        crate::ir::VegaScaleDomain::Temporal { .. } => {
                            crate::ir::VegaScaleDomain::Temporal {
                                min_millis: explicit.0.min(explicit.1) as i64,
                                max_millis: explicit.0.max(explicit.1) as i64,
                            }
                        }
                        _ => numeric_domain([explicit.0, explicit.1]).unwrap_or(domain),
                    };
                }
                for child in children.iter_mut() {
                    set_numeric_scale(child, channel, &scale)?;
                }
            }
            for child in children.iter_mut() {
                apply_ir_domain(child, channel, &domain);
            }
        }
    }
    Ok(())
}

/// The scale properties views share with a numeric position scale.
#[derive(Clone)]
struct SharedNumericScale {
    /// What the views set themselves.
    set: crate::ir::VegaScaleSpec,
    zero: bool,
    nice: bool,
    bin_step: Option<f64>,
    bins: Option<(f64, f64)>,
    given_step: Option<f64>,
}

/// Merge the default scale properties of the views sharing a numeric scale as Vega-Lite
/// does: the first view that sets one decides it. A binned view sets `zero` (off) and its
/// bins, but leaves `nice` unset.
fn shared_numeric_scale(
    children: &[crate::ir::VegaCompositionNode],
    channel: &str,
) -> Option<SharedNumericScale> {
    let mut merged: Option<SharedNumericScale> = None;
    for child in children {
        let scale = match child {
            crate::ir::VegaCompositionNode::Unit(leaf) => numeric_scale(leaf, channel),
            crate::ir::VegaCompositionNode::Layer(layer) => (scale_mode(&layer.resolve, channel)
                == crate::ir::VegaResolutionMode::Shared)
                .then(|| shared_numeric_scale(&layer.children, channel))
                .flatten(),
            crate::ir::VegaCompositionNode::Concat(concat) => {
                (scale_mode(&concat.resolve, channel) == crate::ir::VegaResolutionMode::Shared)
                    .then(|| shared_numeric_scale(&concat.children, channel))
                    .flatten()
            }
        };
        merged = match (merged, scale) {
            (Some(first), Some(scale)) => Some(SharedNumericScale {
                set: super::vegalite::scale::merge(&first.set, &scale.set),
                zero: first.zero,
                nice: first.nice || scale.nice,
                // The first view with bins decides on them.
                given_step: match first.bin_step {
                    Some(_) => None,
                    None => first.given_step.or(scale.given_step),
                },
                bin_step: match first.given_step {
                    Some(_) => None,
                    None => first.bin_step.or(scale.bin_step),
                },
                bins: match (first.bins, scale.bins) {
                    // The parts of a facet each know the bins of their own records.
                    (Some(bins), Some(other)) if first.bin_step == scale.bin_step => {
                        Some((bins.0.min(other.0), bins.1.max(other.1)))
                    }
                    (None, _) if first.given_step.is_some() => None,
                    (bins, other) => bins.or(other),
                },
            }),
            (first, scale) => first.or(scale),
        };
    }
    merged
}

fn numeric_scale(
    leaf: &crate::ir::VegaCompositionLeaf,
    channel: &str,
) -> Option<SharedNumericScale> {
    let (axis, domain) = if channel == "x" {
        (&leaf.spec.x_axis, &leaf.scales.x)
    } else {
        (&leaf.spec.y_axis, &leaf.scales.y)
    };
    if matches!(
        domain,
        None | Some(crate::ir::VegaScaleDomain::Categories(_))
    ) {
        return None;
    }
    axis.ticks.vega.map(|vega| SharedNumericScale {
        set: axis
            .ticks
            .vega_scale
            .as_deref()
            .cloned()
            .unwrap_or_default(),
        zero: axis.begin_at_zero,
        nice: vega.nice,
        bin_step: axis.ticks.step_size,
        bins: vega.bins,
        given_step: vega.given_step,
    })
}

/// Mirrors `apply_ir_domain` for the merged scale properties.
fn set_numeric_scale(
    node: &mut crate::ir::VegaCompositionNode,
    channel: &str,
    scale: &SharedNumericScale,
) -> Result<(), String> {
    let children = match node {
        crate::ir::VegaCompositionNode::Unit(leaf) => {
            let temporal = super::vegalite::scale::is_temporal(&leaf.spec, channel);
            let axis = position_axis_mut(&mut leaf.spec, channel);
            if axis.holds_pixels() {
                return Ok(());
            }
            if temporal {
                if scale.set != crate::ir::VegaScaleSpec::default() {
                    super::vegalite::scale::set_time_scale(axis, scale.set.clone(), channel == "y")
                        .map_err(|error| {
                            format!("{}.encoding.{channel}.scale {error}", leaf.path)
                        })?;
                }
                return Ok(());
            }
            if axis.ticks.vega.is_some() {
                super::vegalite::scale::set_scale(
                    axis,
                    scale.set.clone(),
                    scale.zero,
                    scale.nice,
                    channel == "y",
                )
                .map_err(|error| format!("{}.encoding.{channel}.scale {error}", leaf.path))?;
                axis.ticks.step_size = scale.bin_step;
                if let Some(vega) = axis.ticks.vega.as_mut() {
                    vega.bins = scale.bins;
                    vega.given_step = scale.given_step;
                }
                let curve = scale.set.curve();
                let is_log = matches!(curve, crate::ir::VegaScaleCurve::Log { .. });
                if scale.bin_step.is_some() && curve != crate::ir::VegaScaleCurve::Linear
                    || is_log && scale.given_step.is_some()
                {
                    return Err(format!(
                        "{}.encoding.{channel}.scale.type is not supported on a binned channel yet",
                        leaf.path
                    ));
                }
                super::vegalite::path::follow_axis(&mut leaf.spec);
            }
            return Ok(());
        }
        crate::ir::VegaCompositionNode::Layer(layer)
            if scale_mode(&layer.resolve, channel) == crate::ir::VegaResolutionMode::Shared =>
        {
            &mut layer.children
        }
        crate::ir::VegaCompositionNode::Concat(concat)
            if scale_mode(&concat.resolve, channel) == crate::ir::VegaResolutionMode::Shared =>
        {
            &mut concat.children
        }
        _ => return Ok(()),
    };
    for child in children {
        set_numeric_scale(child, channel, scale)?;
    }
    Ok(())
}

fn position_axis<'a>(spec: &'a crate::ir::ChartSpec, channel: &str) -> &'a crate::ir::AxisSpec {
    if channel == "x" {
        &spec.x_axis
    } else {
        &spec.y_axis
    }
}

fn position_axis_mut<'a>(
    spec: &'a mut crate::ir::ChartSpec,
    channel: &str,
) -> &'a mut crate::ir::AxisSpec {
    if channel == "x" {
        &mut spec.x_axis
    } else {
        &mut spec.y_axis
    }
}

/// The discrete scale the units under `nodes` share on `channel`, with all explicit domains.
fn shared_band(
    nodes: &[crate::ir::VegaCompositionNode],
    channel: &str,
) -> Option<crate::ir::VegaBandSpec> {
    let mut merged: Option<crate::ir::VegaBandSpec> = None;
    let mut domain: Option<Vec<String>> = None;
    let mut seen = HashSet::new();
    for node in nodes {
        let mut band = match node {
            crate::ir::VegaCompositionNode::Unit(leaf) => {
                let scale = if channel == "x" {
                    &leaf.scales.x
                } else {
                    &leaf.scales.y
                };
                if scale.is_none() {
                    continue;
                }
                let axis = position_axis(&leaf.spec, channel);
                match &axis.ticks.vega_band {
                    Some(band) => (**band).clone(),
                    None => crate::ir::VegaBandSpec {
                        options: crate::ir::VegaBandOptions {
                            default: axis.band_padding,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                }
            }
            _ => match shared_band(sharing_children(node, channel), channel) {
                Some(band) => band,
                None => continue,
            },
        };
        if let Some(labels) = band.domain.take() {
            let domain = domain.get_or_insert_default();
            domain.extend(
                labels
                    .into_iter()
                    .filter(|label| seen.insert(label.clone())),
            );
        }
        merged = Some(match merged {
            None => band,
            Some(first) => super::vegalite::scale::merge_band_specs(first, band),
        });
    }
    let mut merged = merged?;
    merged.domain = domain;
    Some(merged)
}

/// Whether a unit under `node` that shares its `channel` scale with it passes `test`.
fn any_sharing_leaf(
    node: &crate::ir::VegaCompositionNode,
    channel: &str,
    test: &impl Fn(&crate::ir::ChartSpec) -> bool,
) -> bool {
    match node {
        crate::ir::VegaCompositionNode::Unit(leaf) => test(&leaf.spec),
        _ => sharing_children(node, channel)
            .iter()
            .any(|child| any_sharing_leaf(child, channel, test)),
    }
}

/// The children of a container that shares its `channel` scale. Mirrors
/// `apply_ir_domain`: subtrees with an independent scale neither receive nor contribute
/// the shared band settings.
fn sharing_children<'a>(
    node: &'a crate::ir::VegaCompositionNode,
    channel: &str,
) -> &'a [crate::ir::VegaCompositionNode] {
    let (children, resolve) = match node {
        crate::ir::VegaCompositionNode::Unit(_) => return &[],
        crate::ir::VegaCompositionNode::Layer(layer) => (&layer.children, &layer.resolve),
        crate::ir::VegaCompositionNode::Concat(concat) => (&concat.children, &concat.resolve),
    };
    if scale_mode(resolve, channel) == crate::ir::VegaResolutionMode::Shared {
        children
    } else {
        &[]
    }
}

/// Run `apply` on every unit under `node` that shares its `channel` scale with it.
fn for_each_sharing_leaf(
    node: &mut crate::ir::VegaCompositionNode,
    channel: &str,
    apply: &mut impl FnMut(&mut crate::ir::ChartSpec),
) {
    let (children, resolve) = match node {
        crate::ir::VegaCompositionNode::Unit(leaf) => return apply(&mut leaf.spec),
        crate::ir::VegaCompositionNode::Layer(layer) => (&mut layer.children, &layer.resolve),
        crate::ir::VegaCompositionNode::Concat(concat) => (&mut concat.children, &concat.resolve),
    };
    if scale_mode(resolve, channel) == crate::ir::VegaResolutionMode::Shared {
        for child in children {
            for_each_sharing_leaf(child, channel, apply);
        }
    }
}

fn ir_node_domain(
    node: &crate::ir::VegaCompositionNode,
    channel: &str,
    max_categories: usize,
) -> Result<Option<crate::ir::VegaScaleDomain>, String> {
    match node {
        crate::ir::VegaCompositionNode::Unit(leaf) => Ok(match channel {
            "x" => leaf.scales.x.clone(),
            "y" => leaf.scales.y.clone(),
            _ => None,
        }),
        crate::ir::VegaCompositionNode::Layer(layer) => ir_composition_domain(
            &layer.children,
            &layer.resolve,
            &layer.path,
            channel,
            max_categories,
        ),
        crate::ir::VegaCompositionNode::Concat(concat) => ir_composition_domain(
            &concat.children,
            &concat.resolve,
            &concat.path,
            channel,
            max_categories,
        ),
    }
}

fn ir_composition_domain(
    children: &[crate::ir::VegaCompositionNode],
    resolve: &crate::ir::VegaCompositionResolve,
    path: &str,
    channel: &str,
    max_categories: usize,
) -> Result<Option<crate::ir::VegaScaleDomain>, String> {
    if scale_mode(resolve, channel) == crate::ir::VegaResolutionMode::Independent {
        return Ok(None);
    }
    let mut domain = None;
    for child in children {
        if let Some(child_domain) = ir_node_domain(child, channel, max_categories)? {
            domain = Some(union_scale_domains(
                domain,
                child_domain,
                &format!("{}.resolve.scale.{channel}", path_or_root(path)),
                Some(("max_categories", max_categories)),
            )?);
        }
    }
    if matches!(domain, Some(crate::ir::VegaScaleDomain::Categories(_)))
        && let Some(explicit) = shared_band(children, channel).and_then(|band| band.domain)
    {
        check_shared_count(&explicit, path, channel, max_categories)?;
        domain = Some(crate::ir::VegaScaleDomain::Categories(explicit));
    }
    Ok(domain)
}

/// Every view gets a copy of the domains that the views set together.
fn check_shared_count(
    domain: &[String],
    path: &str,
    channel: &str,
    max_categories: usize,
) -> Result<(), String> {
    if domain.len() > max_categories {
        return Err(format!(
            "{}.resolve.scale.{channel}: the domains of the views have {} categories, exceeding max_categories ({max_categories})",
            path_or_root(path),
            domain.len()
        ));
    }
    Ok(())
}

/// The limit of the guard on all copies of shared categories, before they are made.
fn check_shared_copies(
    domain: &crate::ir::VegaScaleDomain,
    children: &[crate::ir::VegaCompositionNode],
    path: &str,
    channel: &str,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    let crate::ir::VegaScaleDomain::Categories(labels) = domain else {
        return Ok(());
    };
    let views = std::cell::Cell::new(0_usize);
    let count = |_: &crate::ir::ChartSpec| {
        views.set(views.get() + 1);
        false
    };
    for child in children {
        any_sharing_leaf(child, channel, &count);
    }
    let entries = labels.len().saturating_mul(views.get());
    let limit = limits.max_categorical_primitives;
    if entries > limit {
        return Err(format!(
            "{}.resolve.scale.{channel}: {} categories in {} views exceed max_categorical_primitives ({limit})",
            path_or_root(path),
            labels.len(),
            views.get()
        ));
    }
    Ok(())
}

fn apply_ir_domain(
    node: &mut crate::ir::VegaCompositionNode,
    channel: &str,
    domain: &crate::ir::VegaScaleDomain,
) {
    match node {
        crate::ir::VegaCompositionNode::Unit(leaf) => match channel {
            "x" if !leaf.spec.x_axis.holds_pixels() => leaf.scales.x = Some(domain.clone()),
            "y" if !leaf.spec.y_axis.holds_pixels() => leaf.scales.y = Some(domain.clone()),
            _ => {}
        },
        crate::ir::VegaCompositionNode::Layer(layer) => {
            if scale_mode(&layer.resolve, channel) == crate::ir::VegaResolutionMode::Shared {
                for child in &mut layer.children {
                    apply_ir_domain(child, channel, domain);
                }
            }
        }
        crate::ir::VegaCompositionNode::Concat(concat) => {
            if scale_mode(&concat.resolve, channel) == crate::ir::VegaResolutionMode::Shared {
                for child in &mut concat.children {
                    apply_ir_domain(child, channel, domain);
                }
            }
        }
    }
}

fn prefix_path(path: &str, error: String) -> String {
    if path.is_empty() {
        error
    } else if let Some(key) = error.strip_prefix("unknown key: ") {
        format!("unknown key: {path}.{key}")
    } else {
        format!("{path}: {error}")
    }
}

fn expand_composition<'v>(
    value: &'v Value,
    strict: bool,
    color_time_keys: &'v super::vegalite::timeunit::ColorTimeKeys,
) -> Result<ExpandedCompositionNode<'v>, String> {
    expand_node(
        value,
        &VegaInheritedSpec::default(),
        strict,
        color_time_keys,
        "",
        0,
    )
}

fn has_encoding_aggregate(unit: &Value) -> bool {
    unit.get("encoding")
        .and_then(Value::as_object)
        .is_some_and(|encoding| {
            encoding
                .values()
                .any(|binding| binding.get("aggregate").is_some())
        })
}

/// This fast path only accepts plain bar summaries that discard the raw rows. Sort fields and
/// other aggregate operators can refer to columns another view added.
fn can_borrow_bar_summary_data(
    unit: &serde_json::Map<String, Value>,
    encoding: Option<&Value>,
    data: &Value,
) -> bool {
    fn indirect_read(value: &Value) -> bool {
        match value {
            Value::Object(object) => object.iter().any(|(key, value)| {
                matches!(
                    key.as_str(),
                    "field" | "sort" | "condition" | "test" | "expr"
                ) || indirect_read(value)
            }),
            Value::Array(items) => items.iter().any(indirect_read),
            _ => false,
        }
    }

    let bar_mark = match unit.get("mark") {
        Some(Value::String(mark)) => mark == "bar",
        Some(Value::Object(mark)) => {
            mark.get("type").and_then(Value::as_str) == Some("bar")
                && mark.iter().all(|(key, value)| match key.as_str() {
                    "type" => true,
                    "invalid" => value.is_null(),
                    _ => false,
                })
        }
        _ => false,
    };
    if !bar_mark {
        return false;
    }
    let Some(encoding) = encoding.and_then(Value::as_object) else {
        return false;
    };
    let Some(rows) = data.get("values").and_then(Value::as_array) else {
        return false;
    };
    if !rows.iter().all(Value::is_object) {
        return false;
    }
    let mut found = false;
    for (name, channel) in encoding {
        let Some(channel) = channel.as_object() else {
            return false;
        };
        if channel.iter().any(|(key, value)| {
            (key == "sort" && !value.is_null())
                || matches!(key.as_str(), "condition" | "test" | "expr")
                || (key != "field" && indirect_read(value))
        }) || channel.get("field").is_some_and(|field| !field.is_string())
        {
            return false;
        }
        if let Some(operation) = channel.get("aggregate") {
            if found
                || !matches!(name.as_str(), "x" | "y")
                || !matches!(operation.as_str(), Some("sum" | "mean" | "count"))
            {
                return false;
            }
            found = true;
        }
    }
    found
}

fn preflight_composition(
    value: &Value,
    limits: &crate::guard::InputLimits,
) -> Result<CompositionBudget, String> {
    let mut budget = CompositionBudget::default();
    preflight_node(
        value,
        &VegaInheritedSpec::default(),
        "",
        0,
        limits,
        &mut budget,
    )?;
    Ok(budget)
}

fn expand_node<'v>(
    value: &'v Value,
    inherited: &VegaInheritedSpec<'v>,
    strict: bool,
    color_time_keys: &'v super::vegalite::timeunit::ColorTimeKeys,
    path: &str,
    composition_depth: usize,
) -> Result<ExpandedCompositionNode<'v>, String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("{} must be an object", node_path(path)))?;
    reject_unsupported_fields(object, path)?;

    let operators = COMPOSITION_OPERATORS
        .into_iter()
        .filter(|name| object.contains_key(*name))
        .collect::<Vec<_>>();
    if operators.len() > 1 {
        return Err(format!(
            "{}composition operators cannot be combined",
            node_path(path)
        ));
    }
    let Some(operator) = operators.first().copied() else {
        // The data is copied once, for the encoding of this view.
        let mut effective = without_members(object, &["data"]);
        let effective_object = effective.as_object_mut().expect("object checked above");
        if !effective_object.contains_key("mark") {
            return Err(format!(
                "{}mark is required for a unit view",
                node_path(path)
            ));
        }
        let own_encoding = effective_object.get("encoding").cloned();
        let encoding = merge_encoding(inherited.encoding.as_ref(), own_encoding.as_ref(), path)?;
        // The spec has a placeholder for the data until its own records are known: they are few
        // in a view that aggregates a large table.
        let data = object.get("data").or(inherited.data);
        let borrows_summary_data = data.is_some_and(|data| {
            can_borrow_bar_summary_data(effective_object, encoding.as_ref(), data)
        });
        let data = data.map(|data| {
            if borrows_summary_data {
                // Aggregation produces fresh summary rows, so filtering another layer's
                // derived columns would copy the entire raw table only to discard it.
                Cow::Borrowed(data)
            } else {
                super::vegalite::fields::data_of(data, encoding.as_ref())
            }
        });
        if data.is_some() {
            effective_object.insert("data".into(), Value::Null);
        }
        if let Some(encoding) = encoding {
            effective_object.insert("encoding".into(), encoding);
        }
        super::vegalite::fields::drop_empty_positions(&mut effective);
        super::vegalite::scale::hide_axes_of_pixels(&mut effective);
        super::vegalite::bar_look::write_range_orientation(
            &mut effective,
            color_time_keys.scales.leaves_room(),
        );
        let legends = LegendContext::capture(
            &effective,
            &Default::default(),
            &color_time_keys.titles,
            Some(color_time_keys),
        );
        super::vegalite::mark_config::drop_legend_defaults(&mut effective);
        super::vegalite::detail::reject_composed_detail(&effective)?;
        super::vegalite::stroke_dash::reject_composed_line_stroke(&effective)?;
        super::vegalite::mark::drop_overridden_color(&mut effective);
        super::vegalite::mark::write_line_size(&mut effective)
            .map_err(|error| prefix_path(path, error))?;
        super::vegalite::aggregate::write_position_types(&mut effective);
        ColorRange::take_scale(&mut effective, data.as_deref())
            .map_err(|error| prefix_path(path, error))?;
        let position_axes =
            PositionAxes::take(&mut effective, data.as_deref(), color_time_keys, strict)
                .map_err(|error| prefix_path(path, error))?;
        let position_scales =
            PositionScales::take(&mut effective, data.as_deref(), &color_time_keys.scales)
                .map_err(|error| prefix_path(path, error))?;
        let color_legend = super::vegalite::legend::take_color_legend(&mut effective)
            .map_err(|error| prefix_path(path, error))?;
        let raw_spec = (has_encoding_aggregate(&effective)
            || effective.as_object().is_some_and(|effective| {
                super::vegalite::missing::has_missing_values(effective, data.as_deref())
                    || super::vegalite::point_stack::has_stack(effective)
            }))
        .then(|| effective.clone());
        let share_axes = super::vegalite::axis_defaults::share_axes(&effective);
        let effective_object = effective.as_object_mut().expect("object checked above");
        super::vegalite::mark::write_aggregate_opacity(effective_object);
        super::vegalite::view_size::write_aggregate_types(effective_object);
        let raw_spec = match raw_spec {
            Some(spec) => Some(RawUnitSpec { spec, data }),
            None => {
                if let Some(data) = data {
                    effective_object.insert("data".into(), data.into_owned());
                }
                None
            }
        };
        super::vegalite::apply_encoding_aggregate(
            effective_object,
            raw_spec.as_ref().and_then(|raw| raw.data.as_deref()),
            strict,
            color_time_keys,
        )
        .map_err(|error| prefix_path(path, error))?;
        for (key, inherited_value) in [("width", &inherited.width), ("height", &inherited.height)] {
            if !effective_object.contains_key(key)
                && let Some(value) = inherited_value
            {
                effective_object.insert(key.into(), value.clone());
            }
        }
        if strict
            && !matches!(
                effective_object
                    .get("mark")
                    .and_then(Value::as_str)
                    .or_else(|| effective_object
                        .get("mark")
                        .and_then(Value::as_object)
                        .and_then(|mark| mark.get("type"))?
                        .as_str()),
                Some("boxplot" | "image" | "rule")
            )
        {
            // The title and mark style properties are taken out before the leaf is parsed,
            // so check the unit the same way.
            let mut checked = effective.clone();
            if let Some(checked) = checked.as_object_mut() {
                checked.remove("title");
                checked.remove("view");
            }
            // A view that a facet divides has the records of all its parts here.
            let data = checked
                .as_object_mut()
                .and_then(|checked| checked.remove("data"));
            super::vegalite::mark::take_mark_style(&mut checked)
                .map_err(|error| prefix_path(path, error))?;
            super::vegalite::stroke_dash::take_line_stroke(&mut checked, true, [None; 2])
                .map_err(|error| prefix_path(path, error))?;
            if let (Some(data), Some(checked)) = (data, checked.as_object_mut()) {
                checked.insert("data".into(), data);
            }
            super::vegalite::take_arc_geometry(&mut checked)
                .map_err(|error| prefix_path(path, error))?;
            super::vegalite::take_interpolation(&mut checked)
                .map_err(|error| prefix_path(path, error))?;
            super::vegalite::stack_order::take_stack_order(
                &mut checked,
                true,
                color_time_keys,
                path,
                None,
            )
            .map_err(|error| prefix_path(path, error))?;
            super::vegalite::channels::strip_channels(&mut checked)
                .map_err(|error| prefix_path(path, error))?;
            super::vegalite::free_path::strip_trail_size(&mut checked)
                .map_err(|error| prefix_path(path, error))?;
            super::vegalite::point_scale::strip_places(&mut checked)
                .map_err(|error| prefix_path(path, error))?;
            super::vegalite::check_unknown_value(&checked)
                .map_err(|error| prefix_path(path, error))?;
        }
        return Ok(ExpandedCompositionNode::Unit(Box::new(ExpandedUnitSpec {
            effective_spec: effective,
            raw_spec,
            position_axes,
            position_scales,
            path: path.to_string(),
            legends,
            color_legend,
            whole_rows: None,
            stack_total: None,
            share_axes,
        })));
    };

    if object.contains_key("mark") {
        return Err(format!(
            "{}mark cannot be combined with a composition operator",
            node_path(path)
        ));
    }
    let depth = composition_depth + 1;
    validate_composition_object(object, operator, path, strict)?;
    let own = inherited_at_node(object, inherited, operator, path)?;
    let children = object[operator]
        .as_array()
        .ok_or_else(|| format!("{}.{} must be a non-empty array", node_path(path), operator))?;
    if children.is_empty() {
        return Err(format!(
            "{}.{} must be a non-empty array",
            node_path(path),
            operator
        ));
    }
    let mut expanded_children = Vec::with_capacity(children.len());
    for (index, child) in children.iter().enumerate() {
        let child_path = format!("{}[{}]", operator_path(path, operator), index);
        expanded_children.push(expand_node(
            child,
            &own,
            strict,
            color_time_keys,
            &child_path,
            depth,
        )?);
    }
    let facet = color_time_keys.facets.get(path).cloned();
    let facet = facet
        .map(|facet| {
            let child_path = format!("{}[0]", operator_path(path, operator));
            let whole = color_time_keys.facets.whole(path).map(|whole| {
                expand_node(whole, &own, strict, color_time_keys, &child_path, depth).map(Box::new)
            });
            let whole = whole.transpose()?;
            if let Some(whole) = &whole {
                let own = color_time_keys.facets.own_data(path);
                let parts = expanded_children.iter_mut().collect();
                share_whole_rows(whole, parts, "", own, true);
            }
            Ok::<_, String>(ExpandedFacet { facet, whole })
        })
        .transpose()?;
    let mut raw_spec = without_members(object, &["data", operator]);
    // The layout reads which operator it is.
    raw_spec[operator] = Value::Array(Vec::new());
    let container = ExpandedCompositionContainer {
        path: path.to_string(),
        facet,
        raw_spec,
        children: expanded_children,
        effective_width: object
            .get("width")
            .cloned()
            .or_else(|| inherited.width.clone()),
        effective_height: object
            .get("height")
            .cloned()
            .or_else(|| inherited.height.clone()),
    };
    match operator {
        "layer" => Ok(ExpandedCompositionNode::Layer(container)),
        "hconcat" | "vconcat" | "concat" => Ok(ExpandedCompositionNode::Concat(container)),
        _ => unreachable!("operator comes from fixed list"),
    }
}

/// Whether Vega-Lite stacks the bars or areas of a facet before it divides the data, and so fills them
/// up at the x values of all parts. It does so for a view whose tables it can keep outside of
/// the parts (`is_only`), which another mark or another table for the order of a scale prevents.
fn stacks_before_facet(spec: &Value, is_only: bool) -> bool {
    let encoding = spec.get("encoding").and_then(Value::as_object);
    let mark = spec.as_object().and_then(super::vegalite::read_mark_name);
    let is_bar = mark == Some("bar");
    is_only
        && encoding.is_some_and(|encoding| {
            (is_bar || super::vegalite::stacks_areas(encoding))
                && super::vegalite::is_drawn_from_one_table(spec.get("mark"), encoding)
        })
}

/// Give the rows of the `whole` view to the parts of a facet that draw by them: bars side by
/// side, whose offset scale all parts share, and stacked areas. `is_only` tells whether no
/// other view is in a layer with this one, apart from those with data of their own (`own`),
/// which are not divided. `pointer` leads to the view from the one of the facet.
fn share_whole_rows(
    whole: &ExpandedCompositionNode,
    mut parts: Vec<&mut ExpandedCompositionNode>,
    pointer: &str,
    own: &[String],
    is_only: bool,
) {
    let layers = match whole {
        ExpandedCompositionNode::Unit(unit) => {
            let spec = &unit.effective_spec;
            let encodes = |channel: &str| {
                let definition = spec.get("encoding").and_then(|all| all.get(channel));
                definition.is_some_and(|definition| !definition.is_null())
            };
            // The aggregates are done in the effective one.
            let raw_spec = unit.raw_spec.as_ref().map_or(spec, |raw| &raw.spec);
            let needs_rows = match spec.as_object().and_then(super::vegalite::read_mark_name) {
                Some("bar") => encodes("xOffset") || encodes("yOffset"),
                Some("area") => stacks_before_facet(raw_spec, is_only),
                _ => false,
            };
            if stacks_before_facet(raw_spec, is_only) {
                let total = |part: &ExpandedCompositionNode| {
                    let ExpandedCompositionNode::Unit(part) = part else {
                        return None;
                    };
                    super::vegalite::centered_total(part.effective_spec.as_object()?)
                };
                let largest = parts.iter().filter_map(|part| total(part));
                let largest = largest.reduce(f64::max);
                for part in &mut parts {
                    if let ExpandedCompositionNode::Unit(part) = part {
                        part.stack_total = largest;
                    }
                }
            }
            let rows = spec.get("data").and_then(|data| data.get("values"));
            if let Some(rows) = rows.and_then(Value::as_array).filter(|_| needs_rows) {
                let rows = rows.iter().filter_map(Value::as_object).cloned();
                let rows = Rc::new(rows.collect::<Vec<_>>());
                for part in parts {
                    if let ExpandedCompositionNode::Unit(part) = part {
                        part.whole_rows = Some(Rc::clone(&rows));
                    }
                }
            }
            return;
        }
        ExpandedCompositionNode::Layer(layers) => &layers.children,
        ExpandedCompositionNode::Concat(_) => return,
    };
    let pointers: Vec<String> = (0..layers.len())
        .map(|index| format!("{pointer}/layer/{index}"))
        .collect();
    let divided = pointers.iter().filter(|pointer| !own.contains(pointer));
    let is_only = is_only && divided.count() == 1;
    for ((index, layer), pointer) in layers.iter().enumerate().zip(&pointers) {
        // All parts at once, so that they share one copy of the rows.
        let parts = parts.iter_mut().filter_map(|part| match part {
            ExpandedCompositionNode::Layer(part) => part.children.get_mut(index),
            _ => None,
        });
        share_whole_rows(layer, parts.collect(), pointer, own, is_only);
    }
}

fn validate_composition_object(
    object: &serde_json::Map<String, Value>,
    operator: &str,
    path: &str,
    strict: bool,
) -> Result<(), String> {
    if operator != "layer" && object.contains_key("encoding") {
        return Err(format!(
            "{}.encoding is only supported on layer nodes",
            node_path(path)
        ));
    }
    if strict {
        let common = [
            "$schema",
            "data",
            "resolve",
            "width",
            "height",
            "title",
            "background",
        ];
        let concat = ["spacing", "align", "center", "bounds"];
        let mut allowed = common.to_vec();
        allowed.push(operator);
        if operator == "layer" {
            allowed.extend(["encoding", "view"]);
        } else {
            allowed.extend(concat);
            if operator == "concat" {
                allowed.push("columns");
            }
        }
        if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(format!("{}.{} is not supported", node_path(path), key));
        }
    }
    if let Some(data) = object.get("data") {
        validate_inline_data(data, &format!("{}.data", path_or_root(path)))?;
    }
    if let Some(children) = object.get(operator) {
        let array = children.as_array().ok_or_else(|| {
            format!(
                "{}.{} must be a non-empty array",
                path_or_root(path),
                operator
            )
        })?;
        if array.is_empty() {
            return Err(format!(
                "{}.{} must be a non-empty array",
                path_or_root(path),
                operator
            ));
        }
    }
    Ok(())
}

/// A copy of a view without some of its members, such as those that are large and not read.
fn without_members(object: &serde_json::Map<String, Value>, names: &[&str]) -> Value {
    let members = object.iter();
    let members = members.filter(|(name, _)| !names.contains(&name.as_str()));
    members
        .map(|(name, member)| (name.clone(), member.clone()))
        .collect()
}

fn inherited_at_node<'v>(
    object: &'v serde_json::Map<String, Value>,
    inherited: &VegaInheritedSpec<'v>,
    operator: &str,
    path: &str,
) -> Result<VegaInheritedSpec<'v>, String> {
    let data = match object.get("data") {
        Some(value) => Some(value),
        None => inherited.data,
    };
    if let Some(data) = data {
        validate_inline_data(data, &format!("{}.data", path_or_root(path)))?;
    }
    let encoding = if operator == "layer" {
        merge_encoding(inherited.encoding.as_ref(), object.get("encoding"), path)?
    } else {
        inherited.encoding.clone()
    };
    // Sizes are view sizes, so a composition title does not take room from them. Vega-Lite
    // gives the views of a concatenation no size.
    let size = |key: &str, inherited: &Option<Value>| {
        let own = object.get(key).cloned().or_else(|| inherited.clone());
        own.filter(|_| operator == "layer")
    };
    Ok(VegaInheritedSpec {
        data,
        encoding,
        width: size("width", &inherited.width),
        height: size("height", &inherited.height),
    })
}

pub(super) fn merge_encoding(
    inherited: Option<&Value>,
    own: Option<&Value>,
    path: &str,
) -> Result<Option<Value>, String> {
    if own.is_none() {
        return Ok(inherited.cloned());
    }
    let own = own.expect("checked above");
    let own_object = own
        .as_object()
        .ok_or_else(|| format!("{}.encoding must be an object", path_or_root(path)))?;
    let mut merged = inherited
        .map(|value| {
            value
                .as_object()
                .cloned()
                .ok_or_else(|| format!("{}.encoding must be an object", path_or_root(path)))
        })
        .transpose()?
        .unwrap_or_default();
    for (channel, definition) in own_object {
        // A null channel drops the inherited definition (e.g. a bin-generated `x2`
        // under a child that re-encodes `x`).
        if definition.is_null() {
            merged.remove(channel);
            continue;
        }
        // A field takes over the properties that it does not set itself.
        let has = |key: &str| definition.get(key).is_some_and(|value| !value.is_null());
        let is_field = has("field")
            || definition.get("datum").is_some()
            || definition.get("aggregate").and_then(Value::as_str) == Some("count");
        match (merged.get_mut(channel), definition) {
            (Some(Value::Object(inherited)), Value::Object(own)) if is_field => {
                inherited.remove("value");
                inherited.extend(own.clone());
                // These say nothing, but not every reader of a merged channel takes null.
                for key in ["aggregate", "bin", "timeUnit"] {
                    if inherited.get(key).is_some_and(Value::is_null) {
                        inherited.remove(key);
                    }
                }
            }
            _ => {
                merged.insert(channel.clone(), definition.clone());
            }
        }
    }
    Ok(Some(Value::Object(merged)))
}

fn reject_unsupported_fields(
    object: &serde_json::Map<String, Value>,
    path: &str,
) -> Result<(), String> {
    for unsupported in ["transform", "facet", "repeat"] {
        if object.contains_key(unsupported) {
            return Err(format!(
                "{}.{} is not supported",
                path_or_root(path),
                unsupported
            ));
        }
    }
    if let Some(data) = object.get("data") {
        validate_inline_data(data, &format!("{}.data", path_or_root(path)))?;
    }
    Ok(())
}

fn validate_inline_data(data: &Value, path: &str) -> Result<(), String> {
    if let Some(object) = data.as_object()
        && object.contains_key("url")
    {
        return Err(format!(
            "{path}.url is not supported; provide inline data.values"
        ));
    }
    Ok(())
}

fn preflight_node(
    value: &Value,
    inherited: &VegaInheritedSpec,
    path: &str,
    composition_depth: usize,
    limits: &crate::guard::InputLimits,
    budget: &mut CompositionBudget,
) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("{} must be an object", node_path(path)))?;
    reject_unsupported_fields(object, path)?;
    let operators = COMPOSITION_OPERATORS
        .into_iter()
        .filter(|name| object.contains_key(*name))
        .collect::<Vec<_>>();
    if operators.len() > 1 {
        return Err(format!(
            "{}composition operators cannot be combined",
            node_path(path)
        ));
    }
    let Some(operator) = operators.first().copied() else {
        if !object.contains_key("mark") {
            return Err(format!(
                "{}mark is required for a unit view",
                node_path(path)
            ));
        }
        let effective_data = object.get("data").or(inherited.data);
        if let Some(data) = effective_data {
            validate_inline_data(data, &format!("{}.data", path_or_root(path)))?;
        }
        let mark = object.get("mark");
        let mark_type = mark.and_then(Value::as_str).or_else(|| {
            mark.and_then(Value::as_object)
                .and_then(|mark| mark.get("type"))
                .and_then(Value::as_str)
        });
        let rows = inline_row_count(effective_data);
        if mark_type == Some("text") {
            let encoding =
                merge_encoding(inherited.encoding.as_ref(), object.get("encoding"), path)?;
            let label_bytes = super::vegalite::preflight_text_label_bytes(
                effective_data,
                encoding.as_ref(),
                mark,
                limits,
            )
            .map_err(|error| prefix_path(path, error))?;
            budget.text_bytes = budget.text_bytes.saturating_add(label_bytes);
            if budget.text_bytes > limits.max_total_text_bytes {
                return Err(format!(
                    "{}composition text label bytes {} exceeds max_total_text_bytes ({})",
                    node_path(path),
                    budget.text_bytes,
                    limits.max_total_text_bytes
                ));
            }
            let font_attribute_bytes =
                super::vegalite::preflight_text_font_attribute_bytes(mark, rows, limits)
                    .map_err(|error| prefix_path(path, error))?;
            budget.font_attribute_bytes = budget
                .font_attribute_bytes
                .saturating_add(font_attribute_bytes);
            let expanded_text_bytes = budget
                .text_bytes
                .saturating_add(budget.font_attribute_bytes);
            if expanded_text_bytes > limits.max_total_text_bytes {
                return Err(format!(
                    "{}composition text label and font-family SVG attribute bytes {expanded_text_bytes} exceed max_total_text_bytes ({})",
                    node_path(path),
                    limits.max_total_text_bytes
                ));
            }
        }
        budget.views = budget.views.saturating_add(1);
        budget.rows = budget.rows.saturating_add(rows);
        if budget.views > limits.max_vega_composition_views {
            return Err(format!(
                "{}composition exceeds max_vega_composition_views ({})",
                node_path(path),
                limits.max_vega_composition_views
            ));
        }
        if budget.rows > limits.max_total_data_points {
            return Err(format!(
                "{}composition exceeds max_total_data_points ({})",
                node_path(path),
                limits.max_total_data_points
            ));
        }
        return Ok(());
    };
    if object.contains_key("mark") {
        return Err(format!(
            "{}mark cannot be combined with a composition operator",
            node_path(path)
        ));
    }
    let depth = composition_depth.saturating_add(1);
    if depth > limits.max_vega_composition_depth {
        return Err(format!(
            "{}composition exceeds max_vega_composition_depth ({})",
            node_path(path),
            limits.max_vega_composition_depth
        ));
    }
    let own = inherited_at_node(object, inherited, operator, path)?;
    let children = object[operator]
        .as_array()
        .ok_or_else(|| format!("{}.{} must be a non-empty array", node_path(path), operator))?;
    if children.is_empty() {
        return Err(format!(
            "{}.{} must be a non-empty array",
            node_path(path),
            operator
        ));
    }
    for (index, child) in children.iter().enumerate() {
        let child_path = format!("{}[{}]", operator_path(path, operator), index);
        preflight_node(child, &own, &child_path, depth, limits, budget)?;
    }
    Ok(())
}

fn inline_row_count(data: Option<&Value>) -> usize {
    let Some(values) = data
        .and_then(Value::as_object)
        .and_then(|object| object.get("values"))
    else {
        return 0;
    };
    if let Some(array) = values.as_array() {
        return array.len();
    }
    if values
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind == "FeatureCollection")
    {
        return values
            .get("features")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
    }
    usize::from(values.is_object())
}

fn node_path(path: &str) -> String {
    if path.is_empty() {
        "root: ".to_string()
    } else {
        format!("{path}: ")
    }
}

fn path_or_root(path: &str) -> &str {
    if path.is_empty() { "root" } else { path }
}

fn operator_path(path: &str, operator: &str) -> String {
    if path.is_empty() {
        operator.to_string()
    } else {
        format!("{path}.{operator}")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_null_child_channel_drops_the_inherited_one() {
        let inherited = serde_json::json!({"x": {"field": "a"}, "x2": {"field": "b"}});
        let own = serde_json::json!({"x": {"field": "c"}, "x2": null});
        let merged = merge_encoding(Some(&inherited), Some(&own), "layer[0]")
            .unwrap()
            .unwrap();
        assert_eq!(merged, serde_json::json!({"x": {"field": "c"}}));
    }

    use super::*;
    use serde_json::{Value, json};

    /// The nodes borrow from the spec, which the tests need not keep.
    fn expand(json: Value, strict: bool) -> Result<ExpandedCompositionNode<'static>, String> {
        expand_composition(Box::leak(Box::new(json)), strict, Box::leak(Box::default()))
    }

    fn units<'a>(node: &'a ExpandedCompositionNode<'a>) -> Vec<&'a ExpandedUnitSpec<'a>> {
        fn visit<'a>(
            node: &'a ExpandedCompositionNode<'a>,
            out: &mut Vec<&'a ExpandedUnitSpec<'a>>,
        ) {
            match node {
                ExpandedCompositionNode::Unit(unit) => out.push(unit),
                ExpandedCompositionNode::Layer(container)
                | ExpandedCompositionNode::Concat(container) => {
                    for child in &container.children {
                        visit(child, out);
                    }
                }
            }
        }

        let mut output = Vec::new();
        visit(node, &mut output);
        output
    }

    #[test]
    fn vegalite_composition_inherits_and_overrides_data_and_encoding() {
        let value = json!({
            "data": {"values": [{"day": "Mon", "base": 4, "current": 5}]},
            "encoding": {
                "x": {"field": "day", "type": "nominal"},
                "y": {"field": "base", "type": "quantitative"}
            },
            "layer": [
                {"mark": "bar"},
                {"mark": "line", "encoding": {"y": {"field": "current", "type": "quantitative"}}}
            ]
        });

        let expanded = expand(value, true).expect("layer should expand");
        let leaves = units(&expanded);
        assert_eq!(leaves.len(), 2);
        assert_eq!(leaves[0].effective_spec["data"]["values"][0]["base"], 4);
        assert_eq!(leaves[0].effective_spec["encoding"]["x"]["field"], "day");
        assert_eq!(leaves[0].effective_spec["encoding"]["y"]["field"], "base");
        assert_eq!(leaves[1].effective_spec["encoding"]["x"]["field"], "day");
        assert_eq!(
            leaves[1].effective_spec["encoding"]["y"]["field"],
            "current"
        );
    }

    #[test]
    fn aggregated_views_borrow_the_records_they_share() {
        let sum = |field: &str| {
            json!({"mark": "bar", "encoding": {
                "x": {"field": "day", "type": "nominal"},
                "y": {"field": field, "type": "quantitative", "aggregate": "sum"},
                "color": {"field": format!("\u{1}datum:{field}")}
            }})
        };
        let value = json!({
            "data": {"values": [
                {"day": "Mon", "a": 1, "b": 5, "\u{1}datum:a": "a", "\u{1}datum:b": "b"},
                {"day": "Mon", "a": 2, "b": 6, "\u{1}datum:a": "a", "\u{1}datum:b": "b"}
            ]},
            "hconcat": [sum("a"), sum("b")]
        });
        let expanded = expand(value, true).unwrap();
        let tables: Vec<&Value> = units(&expanded)
            .into_iter()
            .map(|unit| {
                let rows = unit.effective_spec["data"]["values"].as_array().unwrap();
                assert_eq!(rows.len(), 1);
                let raw = unit.raw_spec.as_ref().unwrap();
                assert!(raw.spec["data"].is_null());
                match raw.data.as_ref().unwrap() {
                    Cow::Borrowed(data) => *data,
                    Cow::Owned(_) => panic!("the records were copied"),
                }
            })
            .collect();
        assert!(std::ptr::eq(tables[0], tables[1]));
        assert_eq!(tables[0]["values"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn aggregate_sort_cannot_read_another_views_derived_column() {
        let value = json!({
            "data": {"values": [
                {"c": "A", "v": 1, "x": 0},
                {"c": "B", "v": 1, "x": 1},
                {"c": "B", "v": 1, "x": 2}
            ]},
            "hconcat": [
                {"mark": "point", "encoding": {
                    "x": {"field": "x", "type": "quantitative"},
                    "y": {"field": "v", "type": "quantitative"},
                    "color": {"datum": 1}
                }},
                {"mark": "bar", "encoding": {
                    "x": {"field": "c", "type": "nominal", "sort": {
                        "field": "\u{1}datum:1", "op": "sum", "order": "descending"
                    }},
                    "y": {"field": "v", "type": "quantitative", "aggregate": "sum"}
                }}
            ]
        });
        for strict in [false, true] {
            let parsed = crate::frontend::vegalite::parse(&value.to_string(), strict).unwrap();
            let crate::ir::ChartKind::VegaComposition(root) = parsed.kind else {
                panic!("the views remain a composition")
            };
            let crate::ir::VegaCompositionNode::Concat(concat) = *root else {
                panic!("hconcat remains a concat")
            };
            let crate::ir::VegaCompositionNode::Unit(bar) = &concat.children[1] else {
                panic!("the bar is a unit")
            };
            assert_eq!(bar.spec.categories, ["A", "B"]);
        }
    }

    #[test]
    fn aggregate_detail_array_cannot_split_on_another_views_derived_column() {
        let chart = |second| {
            json!({
                "data": {"values": [
                    {"c": "A", "v": 1, "x": 0, "\u{1}datum:other": 0},
                    {"c": "A", "v": 1, "x": 1, "\u{1}datum:other": second}
                ]},
                "hconcat": [
                    {"mark": "point", "encoding": {
                        "x": {"field": "x", "type": "quantitative"},
                        "y": {"field": "v", "type": "quantitative"}
                    }},
                    {"mark": "bar", "encoding": {
                        "x": {"field": "c", "type": "nominal"},
                        "y": {"field": "v", "type": "quantitative", "aggregate": "sum"},
                        "detail": [{"field": "\u{1}datum:other", "type": "nominal"}]
                    }}
                ]
            })
        };
        let bar = |value: Value, strict| {
            let parsed = crate::frontend::vegalite::parse(&value.to_string(), strict).unwrap();
            let crate::ir::ChartKind::VegaComposition(root) = parsed.kind else {
                panic!("the views remain a composition")
            };
            let crate::ir::VegaCompositionNode::Concat(concat) = *root else {
                panic!("hconcat remains a concat")
            };
            let crate::ir::VegaCompositionNode::Unit(bar) = &concat.children[1] else {
                panic!("the bar is a unit")
            };
            bar.spec.clone()
        };
        for strict in [false, true] {
            assert_eq!(bar(chart(1), strict), bar(chart(0), strict));
        }
    }

    #[test]
    fn raw_summary_borrowing_requires_supported_aggregate_and_object_rows() {
        let bar = json!({"mark": "bar"});
        let point = json!({"mark": "point"});
        let encoding = json!({
            "x": {"field": "c", "type": "nominal"},
            "y": {"field": "v", "aggregate": "sum"}
        });
        let rows = json!({"values": [{"c": "A", "v": 1, "\u{1}datum:other": 2}]});
        let can_borrow = |mark: &Value, encoding: &Value, data: &Value| {
            can_borrow_bar_summary_data(mark.as_object().unwrap(), Some(encoding), data)
        };
        assert!(can_borrow(&bar, &encoding, &rows));
        let configured_bar = json!({"mark": {"type": "bar", "invalid": null}});
        let mut defaulted = encoding.clone();
        defaulted["color"] = json!({"field": "\u{1}datum:other", "sort": null});
        defaulted["xOffset"] = json!({"field": "\u{1}datum:other", "sort": null});
        assert!(can_borrow(&configured_bar, &defaulted, &rows));
        assert!(!can_borrow(&point, &encoding, &rows));
        assert!(!can_borrow(&bar, &encoding, &json!({"values": [42]})));
        let mut sorted = encoding.clone();
        sorted["x"]["sort"] = json!({"field": "\u{1}datum:other", "op": "sum"});
        assert!(!can_borrow(&bar, &sorted, &rows));
        let mut with_detail = encoding.clone();
        with_detail["detail"] = json!([{"field": "\u{1}datum:other"}]);
        assert!(!can_borrow(&bar, &with_detail, &rows));
        let mut nested_field = encoding.clone();
        nested_field["x"]["scale"] = json!({"domain": {"field": "\u{1}datum:other"}});
        assert!(!can_borrow(&bar, &nested_field, &rows));
        for aggregate in [json!({"argmax": "other"}), json!("median"), Value::Null] {
            let mut other_operation = encoding.clone();
            other_operation["y"]["aggregate"] = aggregate;
            assert!(!can_borrow(&bar, &other_operation, &rows));
        }
        let mut unsupported_channel = encoding.clone();
        unsupported_channel["y"]
            .as_object_mut()
            .unwrap()
            .remove("aggregate");
        unsupported_channel["color"] = json!({"field": "v", "aggregate": "sum"});
        assert!(!can_borrow(&bar, &unsupported_channel, &rows));
    }

    #[test]
    fn vegalite_composition_child_data_replaces_parent_data() {
        let value = json!({
            "data": {"values": [{"day": "parent", "value": 1}]},
            "layer": [
                {
                    "mark": "bar",
                    "data": {"values": [{"day": "child", "value": 9}]},
                    "encoding": {"x": {"field": "day"}, "y": {"field": "value"}}
                },
                {"mark": "line", "encoding": {"x": {"field": "day"}, "y": {"field": "value"}}}
            ]
        });

        let expanded = expand(value, false).expect("child data should replace parent data");
        let leaves = units(&expanded);
        assert_eq!(
            leaves[0].effective_spec["data"]["values"][0]["day"],
            "child"
        );
        assert_eq!(
            leaves[1].effective_spec["data"]["values"][0]["day"],
            "parent"
        );
    }

    #[test]
    fn vegalite_composition_rejects_unsupported_nodes_in_both_modes() {
        let cases = [
            (
                json!({"layer": [{"mark": "bar", "transform": []}]}),
                "layer[0].transform",
            ),
            (json!({"layer": [{"mark": "bar"}], "facet": {}}), "facet"),
            (json!({"layer": [{"mark": "bar"}], "repeat": {}}), "repeat"),
            (
                json!({"layer": [{"mark": "bar"}], "concat": []}),
                "composition operators",
            ),
            (
                json!({"layer": [{"mark": "bar", "data": {"url": "https://example.test/data.json"}}]}),
                "layer[0].data.url",
            ),
            (
                json!({"layer": [{"mark": "bar"}], "hconcat": [{"mark": "line"}]}),
                "composition operators",
            ),
        ];

        for strict in [false, true] {
            for (value, expected_path) in &cases {
                let error = expand(value.clone(), strict).expect_err("unsupported node must fail");
                assert!(
                    error.contains(expected_path),
                    "expected path {expected_path:?}, got {error:?}"
                );
            }
        }
    }

    #[test]
    fn composition_guard_checks_depth_and_view_boundaries() {
        let nested = json!({
            "layer": [{"layer": [{"mark": "bar"}]}],
            "data": {"values": [{"x": 1}]}
        });
        assert!(preflight(&nested, 2, 1, 1).is_ok());
        assert!(preflight(&nested, 1, 1, 1).is_err());

        let two_views = json!({
            "layer": [{"mark": "bar"}, {"mark": "line"}],
            "data": {"values": [{"x": 1}]}
        });
        assert!(preflight(&two_views, 1, 2, 2).is_ok());
        assert!(preflight(&two_views, 1, 1, 2).is_err());
    }

    #[test]
    fn composition_guard_counts_reused_data_across_leaves() {
        let value = json!({
            "layer": [{"mark": "bar"}, {"mark": "line"}],
            "data": {"values": [{"x": 1}, {"x": 2}]}
        });
        let budget = preflight(&value, 1, 2, 4).expect("4 inherited rows fit");
        assert_eq!(budget.views, 2);
        assert_eq!(budget.rows, 4);
        assert!(preflight(&value, 1, 2, 3).is_err());
    }

    fn preflight(
        value: &Value,
        depth: usize,
        views: usize,
        points: usize,
    ) -> Result<CompositionBudget, String> {
        let limits = crate::guard::InputLimits {
            max_vega_composition_depth: depth,
            max_vega_composition_views: views,
            max_total_data_points: points,
            ..crate::guard::InputLimits::default()
        };
        preflight_composition(value, &limits)
    }

    #[test]
    fn composition_shared_scale_sorts_the_union_of_its_leaves() {
        let value = json!({
            "layer": [
                {"data": {"values": [{"x": "a", "y": 1, "group": "z"}, {"x": "b", "y": 2, "group": "a"}]}, "mark": "line", "encoding": {"x": {"field": "x"}, "y": {"field": "y"}, "color": {"field": "group", "type": "nominal"}}},
                {"data": {"values": [{"x": "c", "y": 3, "group": "m"}, {"x": "d", "y": 4, "group": "z"}]}, "mark": "line", "encoding": {"x": {"field": "x"}, "y": {"field": "y"}, "color": {"field": "group", "type": "nominal"}}}
            ]
        });
        let expanded = expand(value, false).expect("valid layer");
        let scales = resolve_raw_color_size_scales(&expanded).expect("shared domains resolve");
        // Vega-Lite sorts the union, not each leaf's own domain (a, z / m, z).
        let expected =
            crate::ir::VegaScaleDomain::Categories(vec!["a".into(), "m".into(), "z".into()]);
        assert_eq!(scales.leaf_scales["layer[0]"].color, Some(expected.clone()));
        assert_eq!(scales.leaf_scales["layer[1]"].color, Some(expected));
    }

    #[test]
    fn composition_shared_color_and_size_use_union_domains() {
        let value = json!({
            "layer": [
                {"data": {"values": [{"x": 1, "y": 2, "size": 2, "color": "red"}]}, "mark": "point", "encoding": {"x": {"field": "x", "type": "quantitative"}, "y": {"field": "y", "type": "quantitative"}, "size": {"field": "size", "type": "quantitative"}, "color": {"field": "color", "type": "nominal"}}},
                {"data": {"values": [{"x": 3, "y": 4, "size": 9, "color": "blue"}]}, "mark": "point", "encoding": {"x": {"field": "x", "type": "quantitative"}, "y": {"field": "y", "type": "quantitative"}, "size": {"field": "size", "type": "quantitative"}, "color": {"field": "color", "type": "nominal"}}}
            ]
        });
        let expanded = expand(value, false).expect("valid layer");
        let scales = resolve_raw_color_size_scales(&expanded).expect("shared domains resolve");
        for leaf in ["layer[0]", "layer[1]"] {
            assert_eq!(
                scales.leaf_scales[leaf].size,
                Some(crate::ir::VegaScaleDomain::Numeric { min: 2.0, max: 9.0 })
            );
        }
        assert_eq!(
            scales.leaf_scales["layer[0]"].color,
            Some(crate::ir::VegaScaleDomain::Categories(vec![
                "blue".into(),
                "red".into()
            ]))
        );
        assert_eq!(
            scales.leaf_scales["layer[1]"].color,
            Some(crate::ir::VegaScaleDomain::Categories(vec![
                "blue".into(),
                "red".into()
            ]))
        );
    }

    #[test]
    fn composition_shared_quantitative_color_unions_numeric_extents() {
        let value = json!({
            "layer": [
                {"data": {"values": [{"x": "a", "y": "row", "value": 1.5}]}, "mark": "rect", "encoding": {"x": {"field": "x", "type": "nominal"}, "y": {"field": "y", "type": "nominal"}, "color": {"field": "value", "type": "quantitative"}}},
                {"data": {"values": [{"x": "b", "y": "row", "value": 17.0}]}, "mark": "rect", "encoding": {"x": {"field": "x", "type": "nominal"}, "y": {"field": "y", "type": "nominal"}, "color": {"field": "value", "type": "quantitative"}}}
            ]
        });
        let expanded = expand(value, false).expect("valid layer");
        let scales = resolve_raw_color_size_scales(&expanded).expect("shared domains resolve");
        let expected = crate::ir::VegaScaleDomain::Numeric {
            min: 1.5,
            max: 17.0,
        };
        assert_eq!(scales.leaf_scales["layer[0]"].color, Some(expected.clone()));
        assert_eq!(scales.leaf_scales["layer[1]"].color, Some(expected));
    }

    #[test]
    fn composition_shared_scale_rejects_incompatible_channel_types() {
        let value = json!({
            "layer": [
                {"data": {"values": [{"x": "a", "y": "row", "color": "red"}]}, "mark": "point", "encoding": {"x": {"field": "x", "type": "nominal"}, "y": {"field": "y", "type": "nominal"}, "size": {"field": "color", "type": "nominal"}}},
                {"data": {"values": [{"x": "b", "y": "row", "color": 1}]}, "mark": "point", "encoding": {"x": {"field": "x", "type": "nominal"}, "y": {"field": "y", "type": "nominal"}, "size": {"field": "color", "type": "quantitative"}}}
            ]
        });
        let expanded = expand(value, false).expect("shapes expand before scale validation");
        let error = resolve_raw_color_size_scales(&expanded)
            .expect_err("incompatible scale types must fail");
        assert!(error.contains("root.resolve.scale.size"), "got {error:?}");
    }

    #[test]
    fn composition_colors_of_numbers_and_categories_do_not_share_a_scale() {
        let value = json!({
            "layer": [
                {"data": {"values": [{"x": "a", "y": "row", "color": "red"}]}, "mark": "rect", "encoding": {"x": {"field": "x", "type": "nominal"}, "y": {"field": "y", "type": "nominal"}, "color": {"field": "color", "type": "nominal"}}},
                {"data": {"values": [{"x": "b", "y": "row", "color": 1}]}, "mark": "rect", "encoding": {"x": {"field": "x", "type": "nominal"}, "y": {"field": "y", "type": "nominal"}, "color": {"field": "color", "type": "quantitative"}}}
            ]
        });
        let expanded = expand(value, false).expect("shapes expand before scale validation");
        let scales = resolve_raw_color_size_scales(&expanded).expect("scales resolve");
        let resolve = scales.node_resolve[""];
        assert_eq!(
            (resolve.color_scale, resolve.color_legend),
            (
                crate::ir::VegaResolutionMode::Independent,
                crate::ir::VegaResolutionMode::Independent
            )
        );
        assert_ne!(
            scales.leaf_scales["layer[0]"].color,
            scales.leaf_scales["layer[1]"].color
        );
    }

    #[test]
    fn composition_independent_scales_keep_per_child_domains() {
        let value = json!({
            "resolve": {"scale": {"color": "independent"}},
            "layer": [
                {"data": {"values": [{"x": "a", "y": 1, "group": "left"}]}, "mark": "line", "encoding": {"x": {"field": "x"}, "y": {"field": "y"}, "color": {"field": "group"}}},
                {"data": {"values": [{"x": "b", "y": 2, "group": "right"}]}, "mark": "line", "encoding": {"x": {"field": "x"}, "y": {"field": "y"}, "color": {"field": "group"}}}
            ]
        });
        let expanded = expand(value, false).expect("valid layer");
        let scales = resolve_raw_color_size_scales(&expanded).expect("independent domains resolve");
        assert_eq!(
            scales.leaf_scales["layer[0]"].color,
            Some(crate::ir::VegaScaleDomain::Categories(vec!["left".into()]))
        );
        assert_eq!(
            scales.leaf_scales["layer[1]"].color,
            Some(crate::ir::VegaScaleDomain::Categories(vec!["right".into()]))
        );
    }

    #[test]
    fn composition_resolve_stays_with_its_own_node() {
        let value = json!({
            "resolve": {"scale": {"color": "independent"}},
            "layer": [
                {"layer": [{"mark": "line"}], "resolve": {"scale": {"size": "independent", "opacity": "independent"}}},
                {"mark": "line"}
            ]
        });
        let expanded = expand(value, false).expect("valid nested layer");
        let scales = resolve_raw_color_size_scales(&expanded).expect("nested resolution resolves");
        let root = scales.node_resolve[""];
        let nested = scales.node_resolve["layer[0]"];
        assert_eq!(root.color_scale, crate::ir::VegaResolutionMode::Independent);
        // Vega-Lite does not hand the parent's `resolve` down.
        assert_eq!(nested.color_scale, crate::ir::VegaResolutionMode::Shared);
        assert_eq!(
            nested.size_scale,
            crate::ir::VegaResolutionMode::Independent
        );
        assert_eq!(
            nested.opacity_scale,
            crate::ir::VegaResolutionMode::Independent
        );
        assert_eq!(nested.x_scale, crate::ir::VegaResolutionMode::Shared);
    }

    #[test]
    fn composition_resolve_rejects_unsupported_guides_and_channels() {
        let cases = [
            (
                json!({"hconcat": [{"mark": "bar"}], "resolve": {"axis": {"x": "shared"}}}),
                "resolve.axis shared is not supported for concat",
            ),
            (
                json!({"layer": [{"mark": "bar"}], "resolve": {"scale": {"shape": "shared"}}}),
                "resolve.scale.shape is not supported",
            ),
            (
                json!({"layer": [{"mark": "bar"}], "resolve": {"scale": {"x": "independent"}, "axis": {"x": "shared"}}}),
                "cannot be shared with an independent scale",
            ),
        ];
        for (value, expected) in cases {
            let expanded = expand(value, false).expect("node shape is valid");
            let error = resolve_raw_color_size_scales(&expanded)
                .expect_err("unsupported resolution should fail");
            assert!(
                error.contains(expected),
                "expected {expected:?}, got {error:?}"
            );
        }
    }

    #[test]
    fn strict_nested_unknown_key_error_contains_leaf_path() {
        let value = json!({
            "layer": [{"mark": "bar", "data": {"values": [{"x": "a", "y": 1}]}, "encoding": {"x": {"field": "x"}, "y": {"field": "y"}}, "typo": true}]
        });
        let error = expand(value, true).expect_err("strict parser rejects unknown leaf key");
        assert!(error.contains("layer[0].typo"), "got {error:?}");
    }

    #[test]
    fn composition_leaf_parser_applies_shared_color_and_size_domains() {
        let mut value = json!({
            "data": {"values": [
                {"x": 1, "y": 2, "group": "blue", "size": 10},
                {"x": 2, "y": 3, "group": "red", "size": 10}
            ]},
            "mark": "point",
            "encoding": {
                "x": {"field": "x", "type": "quantitative"},
                "y": {"field": "y", "type": "quantitative"},
                "color": {"field": "group", "type": "nominal"},
                "size": {"field": "size", "type": "quantitative"}
            }
        });
        let overrides = VegaUnitScaleOverrides {
            shapes: Rc::default(),
            share_axes: [false; 2],
            whole_rows: None,
            stack_total: None,
            color_categories: Some(vec!["red".into(), "blue".into()]),
            color_numeric_domain: None,
            size_numeric_domain: Some((0.0, 10.0)),
            opacity_numeric_domain: None,
            color_range: Default::default(),
            stack_values: None,
            steps: None,
        };
        let parsed = crate::frontend::vegalite::parse_unit_value_with_overrides(
            &mut value,
            false,
            &crate::guard::InputLimits::default(),
            &overrides,
            &Default::default(),
            "",
        )
        .expect("unit parser accepts resolved scale domains");
        let expected_red = crate::palette::VEGALITE_PALETTE[0];
        let expected_blue = crate::palette::VEGALITE_PALETTE[1];
        assert_eq!(parsed.0.series[0].name, "blue");
        assert_eq!(parsed.0.series[0].fill[0], expected_blue);
        assert_eq!(parsed.0.series[1].name, "red");
        assert_eq!(parsed.0.series[1].fill[0], expected_red);
        let expected_radius = 361f64.sqrt() / 2.0;
        assert!((parsed.0.series[0].points[0].r.unwrap() - expected_radius).abs() < 1e-12);
    }

    #[test]
    fn composition_leaf_tick_uses_shared_size_and_opacity_domains() {
        let mut value = json!({
            "data": {"values": [
                {"x": 1, "row": "A", "size": 10, "opacity": 0.2},
                {"x": 2, "row": "B", "size": 20, "opacity": 0.8}
            ]},
            "mark": "tick",
            "encoding": {
                "x": {"field": "x", "type": "quantitative"},
                "y": {"field": "row", "type": "nominal"},
                "size": {"field": "size", "type": "quantitative"},
                "opacity": {"field": "opacity", "type": "quantitative"}
            }
        });
        let overrides = VegaUnitScaleOverrides {
            shapes: Rc::default(),
            size_numeric_domain: Some((0.0, 100.0)),
            opacity_numeric_domain: Some((0.0, 1.0)),
            ..VegaUnitScaleOverrides::default()
        };
        let parsed = crate::frontend::vegalite::parse_unit_value_with_overrides(
            &mut value,
            false,
            &crate::guard::InputLimits::default(),
            &overrides,
            &Default::default(),
            "",
        )
        .expect("tick leaf accepts resolved shared scale domains");
        let crate::ir::ChartKind::VegaTick(data) = parsed.0.kind else {
            panic!("tick leaf did not normalize to VegaTick")
        };

        let crate::ir::VegaTickSize::Scaled(first_size) = data.marks[0].size else {
            panic!("field size should map to the shared numeric domain")
        };
        let crate::ir::VegaTickSize::Scaled(second_size) = data.marks[1].size else {
            panic!("field size should map to the shared numeric domain")
        };
        assert!((first_size - 0.1).abs() < 1e-12);
        assert!((second_size - 0.2).abs() < 1e-12);
        assert!((data.marks[0].fill.a - 0.4).abs() < 1e-6);
        assert!((data.marks[1].fill.a - 0.7).abs() < 1e-6);
    }

    #[test]
    fn composition_leaf_rect_uses_shared_quantitative_color_domain() {
        let mut value = json!({
            "data": {"values": [{"x": "a", "y": "row", "value": 10.0}]},
            "mark": "rect",
            "encoding": {
                "x": {"field": "x", "type": "nominal"},
                "y": {"field": "y", "type": "nominal"},
                "color": {"field": "value", "type": "quantitative"}
            }
        });
        let overrides = VegaUnitScaleOverrides {
            shapes: Rc::default(),
            share_axes: [false; 2],
            whole_rows: None,
            stack_total: None,
            color_categories: None,
            color_numeric_domain: Some((0.0, 20.0)),
            size_numeric_domain: None,
            opacity_numeric_domain: None,
            color_range: Default::default(),
            stack_values: None,
            steps: None,
        };
        let parsed = crate::frontend::vegalite::parse_unit_value_with_overrides(
            &mut value,
            false,
            &crate::guard::InputLimits::default(),
            &overrides,
            &Default::default(),
            "",
        )
        .expect("resolved rect scale is accepted");
        let crate::ir::ChartKind::VegaRect { cells, .. } = parsed.0.kind else {
            panic!("rect mark should parse as VegaRect")
        };
        assert_eq!(
            cells[0][0],
            Some(crate::ir::Color {
                r: 69,
                g: 180,
                b: 194,
                a: 1.0,
            })
        );
    }

    #[test]
    fn composition_parser_builds_resolved_layer_leaf_domains() {
        let value = json!({
            "layer": [
                {"data": {"values": [{"x": "a", "y": 1, "group": "red"}]}, "mark": "line", "encoding": {"x": {"field": "x", "type": "nominal"}, "y": {"field": "y", "type": "quantitative"}, "color": {"field": "group", "type": "nominal"}}},
                {"data": {"values": [{"x": "b", "y": 5, "group": "blue"}]}, "mark": "line", "encoding": {"x": {"field": "x", "type": "nominal"}, "y": {"field": "y", "type": "quantitative"}, "color": {"field": "group", "type": "nominal"}}}
            ]
        });
        let parsed = parse_test_composition(value);
        let crate::ir::VegaCompositionNode::Layer(layer) = parsed else {
            panic!("layer root is preserved in composition IR")
        };
        let expected_color =
            crate::ir::VegaScaleDomain::Categories(vec!["blue".into(), "red".into()]);
        let expected_x = crate::ir::VegaScaleDomain::Categories(vec!["a".into(), "b".into()]);
        for child in &layer.children {
            let crate::ir::VegaCompositionNode::Unit(leaf) = child else {
                panic!("layer children are parsed units")
            };
            assert_eq!(leaf.scales.color, Some(expected_color.clone()));
            assert_eq!(leaf.scales.x, Some(expected_x.clone()));
            assert_eq!(
                leaf.scales.y,
                Some(crate::ir::VegaScaleDomain::Numeric { min: 1.0, max: 5.0 })
            );
            // Zero and nice are applied to the merged domain by the layout.
            assert!(leaf.spec.y_axis.begin_at_zero);
            assert!(leaf.spec.y_axis.ticks.vega.is_some_and(|vega| vega.nice));
        }
    }

    #[test]
    fn composition_parser_unions_temporal_position_domains() {
        let value = json!({
            "layer": [
                {"data": {"values": [{"date": "2025-01-01T00:00:00Z", "value": 1}]}, "mark": "line", "encoding": {"x": {"field": "date", "type": "temporal"}, "y": {"field": "value", "type": "quantitative"}}},
                {"data": {"values": [{"date": "2025-01-04T00:00:00Z", "value": 3}]}, "mark": "line", "encoding": {"x": {"field": "date", "type": "temporal"}, "y": {"field": "value", "type": "quantitative"}}}
            ]
        });
        let parsed = parse_test_composition(value);
        let crate::ir::VegaCompositionNode::Layer(layer) = parsed else {
            panic!("layer root is preserved in composition IR")
        };
        let expected = crate::ir::VegaScaleDomain::Temporal {
            min_millis: 1_735_689_600_000,
            max_millis: 1_735_948_800_000,
        };
        for child in &layer.children {
            let crate::ir::VegaCompositionNode::Unit(leaf) = child else {
                panic!("layer children are parsed units")
            };
            assert_eq!(leaf.scales.x, Some(expected.clone()));
        }
    }

    #[test]
    fn composition_parser_unions_error_mark_measurement_ranges() {
        let value = json!({
            "layer": [
                {"data": {"values": [{"x": "a", "low": 2, "high": 4}]}, "mark": "errorbar", "encoding": {"x": {"field": "x", "type": "nominal"}, "y": {"field": "low", "type": "quantitative"}, "y2": {"field": "high", "type": "quantitative"}}},
                {"data": {"values": [{"x": "b", "low": 10, "high": 12}]}, "mark": "errorbar", "encoding": {"x": {"field": "x", "type": "nominal"}, "y": {"field": "low", "type": "quantitative"}, "y2": {"field": "high", "type": "quantitative"}}}
            ]
        });
        let parsed = parse_test_composition(value);
        let crate::ir::VegaCompositionNode::Layer(layer) = parsed else {
            panic!("layer root is preserved in composition IR")
        };
        for child in &layer.children {
            let crate::ir::VegaCompositionNode::Unit(leaf) = child else {
                panic!("layer children are parsed units")
            };
            assert_eq!(
                leaf.scales.y,
                Some(crate::ir::VegaScaleDomain::Numeric {
                    min: 2.0,
                    max: 12.0
                })
            );
            assert_eq!(
                leaf.scales.x,
                Some(crate::ir::VegaScaleDomain::Categories(vec![
                    "a".into(),
                    "b".into()
                ]))
            );
        }
    }

    #[test]
    fn composition_parser_derives_concat_dimensions_and_spacing() {
        let value = json!({
            "data": {"values": [{"x": "a", "y": 1}]},
            "spacing": 30,
            "hconcat": [
                {"mark": "bar", "encoding": {"x": {"field": "x"}, "y": {"field": "y"}}},
                {"mark": "bar", "encoding": {"x": {"field": "x"}, "y": {"field": "y"}}}
            ]
        });
        let parsed = parse_test_composition(value);
        let crate::ir::VegaCompositionNode::Concat(concat) = parsed else {
            panic!("hconcat root is preserved in composition IR")
        };
        // Two 20x20 views (Vega-Lite reads both untyped fields as nominal: one step
        // each) and the spacing. Layout grows each cell around its view later.
        assert_eq!(
            (concat.width, concat.height, concat.layout.spacing.column),
            (70.0, 20.0, 30.0)
        );
    }

    #[test]
    fn composition_parser_shares_geoshape_color_categories_across_concat() {
        let geometry = json!({
            "type": "Polygon",
            "coordinates": [[[0, 0], [1, 0], [1, 1], [0, 0]]]
        });
        let value = json!({
            "hconcat": [
                {
                    "data": {"values": {"type": "FeatureCollection", "features": [
                        {"type": "Feature", "properties": {"shade": "blue"}, "geometry": geometry}
                    ]}},
                    "mark": "geoshape",
                    "encoding": {"color": {"field": "shade", "type": "nominal"}}
                },
                {
                    "data": {"values": {"type": "FeatureCollection", "features": [
                        {"type": "Feature", "properties": {"shade": "red"}, "geometry": geometry}
                    ]}},
                    "mark": "geoshape",
                    "encoding": {"color": {"field": "shade", "type": "nominal"}}
                }
            ]
        });
        let parsed = parse_test_composition(value);
        let crate::ir::VegaCompositionNode::Concat(concat) = parsed else {
            panic!("hconcat root is preserved in composition IR")
        };
        for (index, child) in concat.children.iter().enumerate() {
            let crate::ir::VegaCompositionNode::Unit(leaf) = child else {
                panic!("concat children are parsed units")
            };
            let crate::ir::ChartKind::GeoShape { data } = &leaf.spec.kind else {
                panic!("geoshape leaf retains its GeoShape data")
            };
            assert_eq!(
                leaf.scales.color,
                Some(crate::ir::VegaScaleDomain::Categories(vec![
                    "blue".into(),
                    "red".into()
                ]))
            );
            assert_eq!(
                data.features[0].fill,
                Some(crate::palette::VEGALITE_PALETTE[index])
            );
        }
    }

    #[test]
    fn composition_parser_shares_boxplot_color_categories_across_concat() {
        let value = json!({
            "hconcat": [
                {
                    "data": {"values": [{"category": "A", "group": "blue", "value": 1}]},
                    "mark": "boxplot",
                    "encoding": {
                        "x": {"field": "category", "type": "nominal"},
                        "y": {"field": "value", "type": "quantitative"},
                        "color": {"field": "group", "type": "nominal"}
                    }
                },
                {
                    "data": {"values": [{"category": "B", "group": "red", "value": 2}]},
                    "mark": "boxplot",
                    "encoding": {
                        "x": {"field": "category", "type": "nominal"},
                        "y": {"field": "value", "type": "quantitative"},
                        "color": {"field": "group", "type": "nominal"}
                    }
                }
            ]
        });
        let parsed = parse_test_composition(value);
        let crate::ir::VegaCompositionNode::Concat(concat) = parsed else {
            panic!("hconcat root is preserved in composition IR")
        };
        for (index, child) in concat.children.iter().enumerate() {
            let crate::ir::VegaCompositionNode::Unit(leaf) = child else {
                panic!("concat children are parsed units")
            };
            let crate::ir::ChartKind::VegaBoxPlot(data) = &leaf.spec.kind else {
                panic!("boxplot leaf retains its statistics")
            };
            assert_eq!(
                data.groups[0].color,
                crate::palette::VEGALITE_PALETTE[index]
            );
        }
    }

    fn parse_test_composition(value: Value) -> crate::ir::VegaCompositionNode {
        let limits = crate::guard::InputLimits::default();
        preflight_composition(&value, &limits).expect("input is within guards");
        let expanded = expand(value, false).expect("input expands");
        let scales = resolve_raw_color_size_scales(&expanded).expect("scales resolve");
        parse_resolved_composition(
            expanded,
            &scales,
            Default::default(),
            false,
            &limits,
            &Default::default(),
            &Default::default(),
        )
        .expect("units parse")
    }
}
