//! Legends of layered and concatenated Vega-Lite views.
//!
//! Vega-Lite merges the legends of the views below a `layer` or `concat` when the channel's
//! legends are shared (the default for shared scales), and draws the result once around the
//! whole layer or concatenation (`mergeLegendComponent` in `compile/legend/parse.ts`):
//!
//! - an explicit `title`, `orient` or `legend: null` wins over the default of another view,
//!   and different titles of the same kind are joined with a comma;
//! - the symbols are filled when one view fills its marks and outlined when one strokes
//!   them, and a circle replaces the shape of the views before it;
//! - the colors and the opacity that the marks of the first such view set hold for all its
//!   symbols, whatever the legends of the other views ask for;
//! - a gradient keeps the opacity of the first view that has one, and turns into symbols
//!   when one view fills its marks and another strokes them;
//! - legends with different explicit `orient`s stay apart.

use super::color_range::color_at;
use super::guides::{
    EntryOptions, SYMBOL_TICKS, SizeScale, SymbolOverrides, SymbolStyle, color_legend, gradient,
};
use super::legend::LegendProperties;
use crate::ir::{
    Color, VegaColorRamp, VegaCompositionNode, VegaLegend, VegaLegendOrient, VegaLegendStyle,
    VegaResolutionMode,
};
use crate::layout::vega_legend::single_value_label;
use std::collections::{BTreeMap, HashMap};

/// The channel a legend describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::frontend) enum Channel {
    Color,
    Size,
    StrokeWidth,
    Opacity,
}

/// The legend one view contributes, before it is merged with those of other views.
#[derive(Clone, Debug)]
pub(in crate::frontend) struct ComposedLegend {
    pub(super) channel: Channel,
    /// The view has no legend (`legend: null`, or `config.legend.disable` without a legend of
    /// its own), so it says nothing about the shared one but what its
    /// color scale paints.
    pub(super) disabled: bool,
    /// Whether an explicit `legend` hides (or shows) it.
    pub(super) hidden: Option<bool>,
    /// `orient: "none"`, a side that is not drawn.
    pub(super) off_chart: bool,
    /// An explicit side.
    pub(super) orient: Option<VegaLegendOrient>,
    /// `None` for `title: null`. An empty title yields to those of the other views.
    pub(super) title: Option<String>,
    pub(super) title_is_explicit: bool,
    pub(super) style: VegaLegendStyle,
    pub(super) symbols: SymbolOverrides,
    pub(super) options: EntryOptions,
    pub(super) entries: Entries,
}

#[derive(Clone, Debug)]
pub(super) enum Entries {
    /// The values of the color scale at their place in its domain.
    Color {
        style: SymbolStyle,
        values: BTreeMap<usize, (String, Color)>,
    },
    /// A continuous color scale.
    Gradient {
        ramp: VegaColorRamp,
        /// `None` when the view leaves the bar opaque.
        opacity: Option<f64>,
        /// The symbols that replace the bar when marks are both filled and outlined.
        style: SymbolStyle,
    },
    Size(Box<SizeScale>),
    /// The colors of a view without a color scale (`scale: null`), which has none to show. Its
    /// symbols still count, but not how the scale paints them.
    Unscaled(SymbolStyle),
}

impl Entries {
    fn style_mut(&mut self) -> Option<&mut SymbolStyle> {
        match self {
            Self::Color { style, .. } | Self::Gradient { style, .. } | Self::Unscaled(style) => {
                Some(style)
            }
            Self::Size(_) => None,
        }
    }
}

/// The legends of the views of a composition.
pub(in crate::frontend) struct LeafLegends<'a> {
    /// `config.legend`.
    pub(in crate::frontend) config: &'a LegendProperties,
    /// The legends by the path of their view in the spec.
    pub(in crate::frontend) views: BTreeMap<String, Vec<ComposedLegend>>,
}

impl<'a> LeafLegends<'a> {
    pub(in crate::frontend) fn new(config: &'a LegendProperties) -> Self {
        Self {
            config,
            views: BTreeMap::new(),
        }
    }
}

/// The entries of a view's color legend at their place in the shared `domain`; values the
/// domain does not name follow it.
pub(super) fn ranked(
    entries: Vec<(String, Color)>,
    domain: Option<&[String]>,
) -> BTreeMap<usize, (String, Color)> {
    let domain = domain.unwrap_or_default();
    let mut ranks = HashMap::with_capacity(domain.len());
    for (rank, value) in domain.iter().enumerate() {
        ranks.entry(value.as_str()).or_insert(rank);
    }
    entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| {
            let rank = ranks.get(entry.0.as_str()).copied();
            (rank.unwrap_or(domain.len() + index), entry)
        })
        .collect()
}

/// The first explicit value wins, and an explicit one over a default.
fn merge_title(a: &mut ComposedLegend, b: &mut ComposedLegend) {
    if a.title_is_explicit == b.title_is_explicit {
        match (&mut a.title, b.title.take()) {
            (Some(title), Some(other)) if title.is_empty() => *title = other,
            (Some(title), Some(other)) if !other.is_empty() && *title != other => {
                title.push_str(", ");
                title.push_str(&other);
            }
            (Some(_), Some(_)) => {}
            // A view that removes the title removes it for all.
            (title, _) => *title = None,
        }
    } else if b.title_is_explicit {
        a.title = b.title.take();
        a.title_is_explicit = true;
    }
}

/// Symbols at the ticks of a continuous color scale.
fn ramp_entries(ramp: &VegaColorRamp, options: &EntryOptions) -> Vec<(String, Color)> {
    let mut labeled = options.labeled(ramp.min, ramp.max, SYMBOL_TICKS);
    if ramp.min == ramp.max {
        if options.values.is_none() {
            labeled = vec![(ramp.min, String::new())];
        }
        for (value, label) in &mut labeled {
            *label = single_value_label(*value);
        }
    }
    labeled
        .into_iter()
        .map(|(value, label)| (label, color_at(ramp, value)))
        .collect()
}

impl ComposedLegend {
    /// Whether both legends ask for a different side.
    fn conflicts(&self, other: &Self) -> bool {
        match (self.orient, other.orient) {
            (Some(a), Some(b)) => a != b,
            (Some(_), None) => other.off_chart,
            (None, Some(_)) => self.off_chart,
            (None, None) => false,
        }
    }

    fn merge(&mut self, mut other: Self) {
        self.hidden = self.hidden.or(other.hidden);
        if self.disabled != other.disabled {
            if self.disabled {
                other.hidden = self.hidden;
                std::mem::swap(self, &mut other);
            }
            match (&mut self.entries, other.entries) {
                (
                    Entries::Color { style, values },
                    Entries::Color {
                        style: other_style,
                        values: others,
                    },
                ) => {
                    style.merge_paint(&other_style);
                    for (rank, value) in others {
                        values.entry(rank).or_insert(value);
                    }
                }
                (
                    Entries::Gradient { style, .. },
                    Entries::Gradient {
                        style: other_style, ..
                    },
                ) => style.merge_paint(&other_style),
                (own @ Entries::Unscaled(_), mut entries) => {
                    if let (Entries::Unscaled(first), Some(style)) = (&*own, entries.style_mut()) {
                        let other = std::mem::replace(style, first.clone());
                        style.merge_paint(&other);
                    }
                    *own = entries;
                }
                _ => {}
            }
            return;
        }
        merge_title(self, &mut other);
        self.off_chart |= other.off_chart;
        self.orient = self.orient.or(other.orient);
        self.style = std::mem::take(&mut self.style).or(other.style);
        self.symbols = std::mem::take(&mut self.symbols).or(other.symbols);
        self.options = std::mem::take(&mut self.options).or(other.options);
        match (&mut self.entries, other.entries) {
            (own @ Entries::Unscaled(_), mut entries) => {
                if let (Entries::Unscaled(first), Some(style)) = (&*own, entries.style_mut()) {
                    let other = std::mem::replace(style, first.clone());
                    style.merge(other);
                }
                *own = entries;
            }
            (entries, Entries::Unscaled(other)) => {
                if let Some(style) = entries.style_mut() {
                    style.merge(other);
                }
            }
            (
                Entries::Color { style, values },
                Entries::Color {
                    style: other_style,
                    values: other_values,
                },
            ) => {
                style.merge(other_style);
                for (rank, value) in other_values {
                    values.entry(rank).or_insert(value);
                }
            }
            (Entries::Size(scale), Entries::Size(other)) => scale.merge(&other),
            (
                Entries::Gradient { opacity, style, .. },
                Entries::Gradient {
                    opacity: other_opacity,
                    style: other_style,
                    ..
                },
            ) => {
                *opacity = opacity.or(other_opacity);
                style.merge(other_style);
            }
            _ => {}
        }
    }

    /// The legend as it is drawn. `config` is `config.legend`.
    fn into_legend(mut self, config: &LegendProperties) -> Option<VegaLegend> {
        if self.off_chart || self.hidden.unwrap_or(config.hidden) {
            return None;
        }
        let title = self
            .title
            .filter(|title| !title.is_empty())
            .filter(|_| self.title_is_explicit || !config.removes_titles());
        // Vega-Lite sets such a legend up as a gradient before Vega draws symbols: they take no
        // symbol options from the legend, and run like the bar would.
        let runs_like_a_bar = matches!(
            &self.entries,
            Entries::Gradient { style, .. } if style.fills_and_strokes()
        );
        if runs_like_a_bar {
            self.symbols = SymbolOverrides::default();
        }
        let mut properties = LegendProperties {
            orient: self.orient,
            style: self.style,
            symbols: self.symbols,
            entries: self.options,
            ..LegendProperties::default()
        }
        .or_config(config);
        if properties.hidden {
            return None;
        }
        if runs_like_a_bar && properties.orient.unwrap_or_default().is_corner() {
            properties.style.horizontal.get_or_insert(true);
        }
        let symbols = &properties.symbols;
        // An empty choice of entries still shows the title.
        let chosen =
            properties.entries.values.is_some() || matches!(self.entries, Entries::Size(_));
        let mut style = properties.style.clone();
        let mut bar = None;
        let color_entries = |values: Vec<(String, Color)>, style: &SymbolStyle, options: &_| {
            color_legend(values, symbols, options, |_, color| {
                let mut symbol = style.symbol(color, symbols);
                symbols.apply(&mut symbol);
                symbol
            })
        };
        let entries = match self.entries {
            Entries::Color { style, values } => {
                color_entries(values.into_values().collect(), &style, &properties.entries)
            }
            Entries::Gradient { ramp, style, .. } if style.fills_and_strokes() => {
                let entries = ramp_entries(&ramp, &properties.entries);
                color_entries(entries, &style, &EntryOptions::default())
            }
            Entries::Gradient { ramp, opacity, .. } => {
                style = properties.bar_style();
                bar = Some(gradient(ramp, opacity, &properties.entries));
                Vec::new()
            }
            Entries::Size(scale) => scale.entries(&properties),
            Entries::Unscaled(_) => return None,
        };
        (bar.is_some() || chosen || !entries.is_empty()).then(|| VegaLegend {
            orient: properties.orient.unwrap_or_default(),
            title,
            style,
            entries,
            gradient: bar,
        })
    }
}

/// The legends of a subtree that are not drawn yet.
#[derive(Default)]
struct Pending {
    /// Legends of the subtree's own scales, at most one for each channel, which the parent
    /// may share.
    own: Vec<ComposedLegend>,
    /// Legends that stay with the views they describe.
    apart: Vec<ComposedLegend>,
}

/// Merge the legends of the children wherever the channel's legends are shared. The rest
/// stays in the children's `own`.
fn share(
    children: &mut [Pending],
    modes: impl Fn(Channel) -> VegaResolutionMode,
) -> Vec<ComposedLegend> {
    let mut channels: Vec<Channel> = Vec::new();
    for legend in children.iter().flat_map(|child| &child.own) {
        if !channels.contains(&legend.channel) {
            channels.push(legend.channel);
        }
    }
    let mut merged = Vec::new();
    for channel in channels {
        let legends = || {
            children
                .iter()
                .flat_map(|child| &child.own)
                .filter(move |legend| legend.channel == channel)
        };
        let first_side = legends().find(|legend| legend.orient.is_some() || legend.off_chart);
        let conflict =
            first_side.is_some_and(|first| legends().any(|legend| first.conflicts(legend)));
        if modes(channel) == VegaResolutionMode::Independent || conflict {
            continue;
        }
        let mut shared: Option<ComposedLegend> = None;
        for child in children.iter_mut() {
            let Some(index) = child.own.iter().position(|own| own.channel == channel) else {
                continue;
            };
            let legend = child.own.remove(index);
            match &mut shared {
                Some(shared) => shared.merge(legend),
                None => shared = Some(legend),
            }
        }
        merged.extend(shared);
    }
    merged
}

fn draw_around(
    node: &mut VegaCompositionNode,
    legends: impl IntoIterator<Item = ComposedLegend>,
    config: &LegendProperties,
) {
    node.legends_mut().legends = legends
        .into_iter()
        .filter_map(|legend| legend.into_legend(config))
        .collect();
}

fn resolve(node: &mut VegaCompositionNode, leaves: &mut LeafLegends<'_>) -> Pending {
    match node {
        VegaCompositionNode::Unit(leaf) => Pending {
            own: leaves.views.remove(&leaf.path).unwrap_or_default(),
            apart: Vec::new(),
        },
        VegaCompositionNode::Layer(layer) => {
            let mut children: Vec<Pending> = layer
                .children
                .iter_mut()
                .map(|child| resolve(child, leaves))
                .collect();
            let own = share(&mut children, |channel| match channel {
                Channel::Color => layer.resolve.color_legend,
                Channel::Size => layer.resolve.size_legend,
                // `resolve.legend` does not take the opacity: its legends follow the scales.
                Channel::Opacity => layer.resolve.opacity_scale,
                // `resolve` does not take this channel yet, and Vega-Lite shares it.
                Channel::StrokeWidth => VegaResolutionMode::Shared,
            });
            // The layers share one view, so their own legends stand around it too.
            let apart = children
                .into_iter()
                .flat_map(|child| child.own.into_iter().chain(child.apart))
                .collect();
            Pending { own, apart }
        }
        VegaCompositionNode::Concat(concat) => {
            let mut children: Vec<Pending> = concat
                .children
                .iter_mut()
                .map(|child| resolve(child, leaves))
                .collect();
            let own = share(&mut children, |channel| match channel {
                Channel::Color => concat.resolve.color_legend,
                Channel::Size => concat.resolve.size_legend,
                // `resolve.legend` does not take the opacity: its legends follow the scales.
                Channel::Opacity => concat.resolve.opacity_scale,
                // `resolve` does not take this channel yet, and Vega-Lite shares it.
                Channel::StrokeWidth => VegaResolutionMode::Shared,
            });
            for (node, child) in concat.children.iter_mut().zip(children) {
                draw_around(
                    node,
                    child.own.into_iter().chain(child.apart),
                    leaves.config,
                );
            }
            Pending {
                own,
                apart: Vec::new(),
            }
        }
    }
}

/// The legends of views that share a color scale show its whole domain, even when each view
/// draws its own.
fn share_domains(root: &VegaCompositionNode, leaves: &mut LeafLegends<'_>) {
    let mut scales: Vec<BTreeMap<usize, (String, Color)>> = vec![BTreeMap::new()];
    let mut scale_of: Vec<(&str, usize)> = Vec::new();
    let mut nodes = vec![(root, 0)];
    while let Some((node, scale)) = nodes.pop() {
        let (children, resolve) = match node {
            VegaCompositionNode::Unit(leaf) => {
                for legend in leaves.views.get(&leaf.path).into_iter().flatten() {
                    if let Entries::Color { values, .. } = &legend.entries {
                        scale_of.push((&leaf.path, scale));
                        for (rank, value) in values {
                            scales[scale].entry(*rank).or_insert_with(|| value.clone());
                        }
                    }
                }
                continue;
            }
            VegaCompositionNode::Layer(layer) => (&layer.children, &layer.resolve),
            VegaCompositionNode::Concat(concat) => (&concat.children, &concat.resolve),
        };
        for child in children {
            let scale = if resolve.color_scale == VegaResolutionMode::Independent {
                scales.push(BTreeMap::new());
                scales.len() - 1
            } else {
                scale
            };
            nodes.push((child, scale));
        }
    }
    for (path, scale) in scale_of {
        for legend in leaves.views.get_mut(path).into_iter().flatten() {
            if let Entries::Color { values, .. } = &mut legend.entries {
                for (rank, value) in &scales[scale] {
                    values.entry(*rank).or_insert_with(|| value.clone());
                }
            }
        }
    }
}

/// Put the legends of the views around the nodes of the composition that draw them.
pub(in crate::frontend) fn apply(root: &mut VegaCompositionNode, mut leaves: LeafLegends<'_>) {
    share_domains(root, &mut leaves);
    let Pending { own, apart } = resolve(root, &mut leaves);
    draw_around(root, own.into_iter().chain(apart), leaves.config);
}
