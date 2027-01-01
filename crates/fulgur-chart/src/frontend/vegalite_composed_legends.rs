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
//!
//! The legends of the colors and the shapes of one field then become one by the same rules
//! (`assembleLegends` in `compile/legend/assemble.ts`). It lists the values of the shape
//! scale, or those of both scales where each lists its own.

use super::color_range::color_at;
use super::guides::{
    ColorPart, EntryOptions, SizeScale, SymbolOverrides, SymbolStyle, color_legend, gradient,
    ramp_labels, shape_entries,
};
use super::legend::LegendProperties;
use super::shape::ShapeScale;
use crate::ir::{
    Color, VegaColorRamp, VegaCompositionNode, VegaLegend, VegaLegendOrient, VegaLegendStyle,
    VegaResolutionMode,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// The channel a legend describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::frontend) enum Channel {
    Color,
    Size,
    StrokeWidth,
    Opacity,
    Shape,
}

/// The legend one view contributes, before it is merged with those of other views.
#[derive(Clone, Debug)]
pub(in crate::frontend) struct ComposedLegend {
    pub(super) channel: Channel,
    /// The field of the color or shape scale. `None` for more than one.
    pub(super) field: Option<String>,
    /// Whether a `domain` lists the values of the scale.
    pub(super) is_listed: bool,
    /// The view has no legend (`legend: null`, or `config.legend.disable` without a legend of
    /// its own), so it says nothing about the shared one but what its
    /// color scale paints.
    pub(super) disabled: bool,
    /// Whether an explicit `legend` hides (or shows) it.
    pub(super) hidden: Option<bool>,
    /// An explicit side.
    pub(super) orient: Option<VegaLegendOrient>,
    /// `None` for `title: null`. An empty title yields to those of the other views.
    pub(super) title: Option<String>,
    pub(super) title_is_explicit: bool,
    pub(super) style: VegaLegendStyle,
    pub(super) symbols: SymbolOverrides,
    pub(super) options: EntryOptions,
    pub(super) entries: Entries,
    /// The place of the first view with this legend among those of the subtree.
    pub(super) view: usize,
    /// The side and the direction of that legend before others joined it.
    pub(super) own_side: Option<OwnSide>,
    /// Whether a legend that joined this one, or this one before, leaves its side to
    /// `config.legend`.
    pub(super) takes_config_side: bool,
}

/// An explicit side, and whether the legend runs horizontally.
type OwnSide = (Option<VegaLegendOrient>, Option<bool>);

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
        /// Whether the marks set the look of the bar.
        looks: bool,
        /// The symbols that replace the bar when marks are both filled and outlined.
        style: SymbolStyle,
    },
    Size(Box<SizeScale>),
    /// The values of a shape scale.
    Shape {
        style: SymbolStyle,
        scale: Rc<ShapeScale>,
    },
    /// The values of a color and a shape scale of one field.
    Joined {
        style: SymbolStyle,
        labels: Vec<String>,
        colors: HashMap<String, Color>,
        scale: Rc<ShapeScale>,
    },
    /// The colors or shapes of a view without a scale (`scale: null`), which has none to show.
    /// Its symbols still count, but not how a color scale paints them.
    Unscaled(SymbolStyle),
}

impl Entries {
    fn style_mut(&mut self) -> Option<&mut SymbolStyle> {
        match self {
            Self::Color { style, .. }
            | Self::Gradient { style, .. }
            | Self::Unscaled(style)
            | Self::Shape { style, .. }
            | Self::Joined { style, .. } => Some(style),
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

/// Merge titles, each with whether it is explicit. An explicit one wins over a default.
fn merge_titles(a: &mut (Option<String>, bool), b: (Option<String>, bool)) {
    if a.1 == b.1 {
        match (&mut a.0, b.0) {
            (Some(title), Some(other)) if title.is_empty() => *title = other,
            (Some(title), Some(other)) if !other.is_empty() && *title != other => {
                // Joined titles take one line.
                *title = format!("{title}, {other}").replace('\n', ", ");
            }
            (Some(_), Some(_)) => {}
            // A view that removes the title removes it for all.
            (title, _) => *title = None,
        }
    } else if b.1 {
        *a = b;
    }
}

/// Symbols at the ticks of a continuous color scale.
fn ramp_entries(
    ramp: &VegaColorRamp,
    options: &EntryOptions,
    symbols: &SymbolOverrides,
) -> Vec<(String, Color)> {
    ramp_labels(ramp, options, |count| symbols.shown(count))
        .into_iter()
        .map(|(value, label)| (label, color_at(ramp, value)))
        .collect()
}

impl ComposedLegend {
    /// Whether both legends ask for a different side.
    fn conflicts(&self, other: &Self) -> bool {
        match (self.orient, other.orient) {
            (Some(a), Some(b)) => a != b,
            _ => false,
        }
    }

    /// Take the options that only `other` sets.
    fn merge_options(&mut self, other: &mut Self) {
        self.takes_config_side |=
            other.takes_config_side || self.orient.is_none() || other.orient.is_none();
        let mut title = (self.title.take(), self.title_is_explicit);
        merge_titles(&mut title, (other.title.take(), other.title_is_explicit));
        (self.title, self.title_is_explicit) = title;
        self.orient = self.orient.or(other.orient);
        self.style = std::mem::take(&mut self.style).or(std::mem::take(&mut other.style));
        self.symbols = std::mem::take(&mut self.symbols).or(std::mem::take(&mut other.symbols));
        self.options = std::mem::take(&mut self.options).or(std::mem::take(&mut other.options));
    }

    /// The entries of one legend for the colors and the shapes of a field, if these legends
    /// are those.
    fn joined_entries(&self, other: &Self) -> Option<Entries> {
        if self.field.is_none() || self.field != other.field || self.conflicts(other) {
            return None;
        }
        let sized = match (&self.entries, &other.entries) {
            (Entries::Size(scale), Entries::Size(later)) => Some(scale.with(later)),
            (Entries::Gradient { .. }, Entries::Size(scale)) => {
                self.color_part(true).map(|color| scale.colored(&color))
            }
            (Entries::Size(scale), Entries::Gradient { .. }) => {
                other.color_part(false).map(|color| scale.colored(&color))
            }
            _ => None,
        };
        if let Some(scale) = sized {
            return Some(Entries::Size(Box::new(scale)));
        }
        let (style, later, values, scale) = match (&self.entries, &other.entries) {
            (
                Entries::Color { style, values },
                Entries::Shape {
                    style: later,
                    scale,
                },
            )
            | (
                Entries::Shape { style, scale },
                Entries::Color {
                    style: later,
                    values,
                },
            ) => (style, later, values, scale),
            _ => return None,
        };
        let mut style = style.clone();
        style.merge(later.clone());
        let mut labels = scale.domain().to_vec();
        if self.is_listed && other.is_listed {
            let of_colors = values.values().map(|(label, _)| label.clone());
            labels = if matches!(self.entries, Entries::Shape { .. }) {
                labels.into_iter().chain(of_colors).collect()
            } else {
                of_colors.chain(labels).collect()
            };
            let mut seen = HashSet::new();
            labels.retain(|label| seen.insert(label.clone()));
        }
        Some(Entries::Joined {
            style,
            labels,
            colors: values.values().cloned().collect(),
            scale: Rc::clone(scale),
        })
    }

    /// What this legend of a color scale brings to one of sizes.
    fn color_part(&self, is_first: bool) -> Option<ColorPart<'_>> {
        match &self.entries {
            Entries::Gradient {
                ramp, looks, style, ..
            } => Some(ColorPart {
                ramp,
                style,
                looks: *looks,
                orient: self.orient,
                is_first,
            }),
            _ => None,
        }
    }

    /// Become one legend with `other`, whose `entries` they share.
    fn join(&mut self, mut other: Self, entries: Entries) {
        self.hidden = self.hidden.or(other.hidden);
        for legend in [&mut *self, &mut other] {
            let entries = &legend.entries;
            if matches!(entries, Entries::Gradient { ramp, .. } if ramp.has_bar()) {
                // Vega-Lite takes none of these from the legend of a bar.
                legend.symbols = SymbolOverrides::default();
            }
        }
        // A view without a legend sets no options.
        if self.disabled {
            std::mem::swap(self, &mut other);
            self.hidden = other.hidden;
        }
        if !other.disabled {
            self.merge_options(&mut other);
        }
        self.entries = entries;
    }

    fn merge(&mut self, mut other: Self) {
        for legend in [&mut *self, &mut other] {
            let side = (legend.orient, legend.style.horizontal);
            legend.own_side.get_or_insert(side);
        }
        self.hidden = self.hidden.or(other.hidden);
        self.is_listed |= other.is_listed;
        if self.field != other.field {
            self.field = None;
        }
        if self.disabled != other.disabled {
            if self.disabled {
                other.hidden = self.hidden;
                other.field = self.field.take();
                other.is_listed = self.is_listed;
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
        self.merge_options(&mut other);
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
            (Entries::Shape { style, .. }, Entries::Shape { style: other, .. }) => {
                style.merge(other);
            }
            (
                Entries::Gradient {
                    opacity,
                    looks,
                    style,
                    ..
                },
                Entries::Gradient {
                    opacity: other_opacity,
                    looks: other_looks,
                    style: other_style,
                    ..
                },
            ) => {
                *looks |= other_looks;
                *opacity = opacity.or(other_opacity);
                style.merge(other_style);
            }
            _ => {}
        }
    }

    /// The legend as it is drawn. `config` is `config.legend`.
    fn into_legend(mut self, config: &LegendProperties) -> Option<VegaLegend> {
        if self.hidden.unwrap_or(config.hidden) {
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
            Entries::Gradient { style, ramp, .. }
                if style.fills_and_strokes() && ramp.has_bar()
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
        let own_side = self.own_side.map(|(orient, horizontal)| {
            let orient = orient.or(config.orient).unwrap_or_default();
            (orient, horizontal.or(config.style.horizontal))
        });
        // A legend that runs horizontally on the side from `config.legend` still does so where
        // another view moves it.
        let lies_down = self.takes_config_side
            && match config.orient.unwrap_or_default() {
                VegaLegendOrient::Top | VegaLegendOrient::Bottom => true,
                orient => {
                    let bar = matches!(
                        &self.entries, Entries::Gradient { ramp, .. } if ramp.classes.is_none()
                    );
                    orient.is_corner() && bar
                }
            };
        if lies_down {
            properties.style.horizontal.get_or_insert(true);
        }
        let is_corner = properties.orient.unwrap_or_default().is_corner();
        let runs_like_its_colors = matches!(
            &self.entries, Entries::Size(scale) if scale.runs_like_a_bar(config.orient)
        );
        if (runs_like_a_bar && is_corner) || runs_like_its_colors {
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
            Entries::Gradient { ramp, style, .. }
                if style.fills_and_strokes() || ramp.classes.is_none() && !ramp.has_bar() =>
            {
                let entries = ramp_entries(&ramp, &properties.entries, symbols);
                color_entries(entries, &style, &EntryOptions::default())
            }
            Entries::Gradient { ramp, opacity, .. } => {
                style = properties.bar_style();
                bar = Some(gradient(ramp, opacity, &properties.entries))
                    .filter(|bar| !bar.is_empty());
                Vec::new()
            }
            Entries::Size(scale) => scale.entries(&properties),
            Entries::Shape { style, scale } => {
                shape_entries(&style, scale.domain(), &HashMap::new(), &scale, &properties)
            }
            Entries::Joined {
                style,
                labels,
                colors,
                scale,
            } => shape_entries(&style, &labels, &colors, &scale, &properties),
            Entries::Unscaled(_) => return None,
        };
        (bar.is_some() || chosen || !entries.is_empty()).then(|| VegaLegend {
            orient: properties.orient.unwrap_or_default(),
            title,
            style,
            entries,
            gradient: bar,
            view: self.view,
            own_side,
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
    /// The number of concatenated views.
    views: usize,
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
        let first_side = legends().find(|legend| legend.orient.is_some());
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

/// Join the legends of the colors and the shapes of one field. `legends` are those of the
/// scales of one view.
fn joined(legends: Vec<ComposedLegend>) -> Vec<ComposedLegend> {
    let mut joined: Vec<ComposedLegend> = Vec::with_capacity(legends.len());
    for legend in legends {
        let partner = joined
            .iter_mut()
            .find_map(|own| own.joined_entries(&legend).map(|entries| (own, entries)));
        match partner {
            Some((own, entries)) => own.join(legend, entries),
            None => joined.push(legend),
        }
    }
    joined
}

/// The legends of one view as they are drawn. `config` is `config.legend`.
pub(super) fn draw(legends: Vec<ComposedLegend>, config: &LegendProperties) -> Vec<VegaLegend> {
    joined(legends)
        .into_iter()
        .filter_map(|legend| legend.into_legend(config))
        .collect()
}

impl Pending {
    /// All legends of the subtree.
    fn all(self) -> impl Iterator<Item = ComposedLegend> {
        joined(self.own).into_iter().chain(self.apart)
    }
}

fn draw_around(node: &mut VegaCompositionNode, legends: Pending, config: &LegendProperties) {
    node.legends_mut().legends = legends
        .all()
        .filter_map(|legend| legend.into_legend(config))
        .collect();
}

fn resolve(node: &mut VegaCompositionNode, leaves: &mut LeafLegends<'_>) -> Pending {
    match node {
        VegaCompositionNode::Unit(leaf) => Pending {
            own: leaves.views.remove(&leaf.path).unwrap_or_default(),
            apart: Vec::new(),
            views: 1,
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
                // `resolve` does not take these channels yet, and Vega-Lite shares them.
                Channel::StrokeWidth | Channel::Shape => VegaResolutionMode::Shared,
            });
            // The layers share one view, so their own legends stand around it too.
            let apart = children.into_iter().flat_map(Pending::all).collect();
            Pending {
                own,
                apart,
                views: 1,
            }
        }
        VegaCompositionNode::Concat(concat) => {
            let mut children: Vec<Pending> = concat
                .children
                .iter_mut()
                .map(|child| resolve(child, leaves))
                .collect();
            // Count the views of the whole row, column or grid in what it shares.
            let counts: Vec<usize> = children.iter().map(|child| child.views).collect();
            let mut views = 0;
            for child in &mut children {
                for legend in &mut child.own {
                    legend.view += views;
                }
                views += child.views;
            }
            let own = share(&mut children, |channel| match channel {
                Channel::Color => concat.resolve.color_legend,
                Channel::Size => concat.resolve.size_legend,
                // `resolve.legend` does not take the opacity: its legends follow the scales.
                Channel::Opacity => concat.resolve.opacity_scale,
                // `resolve` does not take these channels yet, and Vega-Lite shares them.
                Channel::StrokeWidth | Channel::Shape => VegaResolutionMode::Shared,
            });
            let mut before = 0;
            let around = concat.children.iter_mut().zip(children).zip(counts);
            for ((node, mut child), count) in around {
                for legend in &mut child.own {
                    legend.view -= before;
                }
                before += count;
                draw_around(node, child, leaves.config);
            }
            Pending {
                own,
                apart: Vec::new(),
                views,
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
    let legends = resolve(root, &mut leaves);
    draw_around(root, legends, leaves.config);
}
