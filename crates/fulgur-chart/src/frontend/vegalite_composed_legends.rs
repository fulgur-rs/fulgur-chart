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
//! - a gradient keeps the opacity of the first view that has one, and turns into symbols
//!   when one view fills its marks and another strokes them;
//! - legends with different explicit `orient`s stay apart.

use super::color_range::color_at;
use super::guides::{SYMBOL_TICKS, SymbolOverrides, SymbolStyle, color_legend};
use crate::ir::{
    Color, DatasetPointStyle, VegaColorRamp, VegaCompositionNode, VegaLegend, VegaLegendEntry,
    VegaLegendGradient, VegaLegendOrient, VegaLegendShape, VegaLegendStyle, VegaResolutionMode,
};
use crate::layout::vega_legend::single_value_label;
use std::collections::{BTreeMap, HashMap};

/// The channel a legend describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::frontend) enum Channel {
    Color,
    Size,
}

/// The legend one view contributes, before it is merged with those of other views.
#[derive(Clone, Debug)]
pub(in crate::frontend) struct ComposedLegend {
    pub(super) channel: Channel,
    /// Whether an explicit `legend` hides (or shows) it.
    pub(super) hidden: Option<bool>,
    /// `orient: "none"`, a side that is not drawn.
    pub(super) off_chart: bool,
    /// An explicit side.
    pub(super) orient: Option<VegaLegendOrient>,
    pub(super) title: Option<String>,
    pub(super) title_is_explicit: bool,
    pub(super) style: VegaLegendStyle,
    pub(super) symbols: SymbolOverrides,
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
    Size(Vec<VegaLegendEntry>),
}

/// The legends of the views by their path in the spec.
pub(in crate::frontend) type LeafLegends = BTreeMap<String, Vec<ComposedLegend>>;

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
            (Some(title), Some(other)) if *title != other => {
                title.push_str(", ");
                title.push_str(&other);
            }
            (title @ None, other) => *title = other,
            _ => {}
        }
    } else if b.title_is_explicit {
        a.title = b.title.take();
        a.title_is_explicit = true;
    }
}

/// Symbols at the ticks of a continuous color scale.
fn ramp_entries(ramp: &VegaColorRamp) -> Vec<(String, Color)> {
    let ticks = crate::scale::D3Ticks::new(ramp.min, ramp.max, SYMBOL_TICKS);
    let labeled = if ramp.min == ramp.max {
        vec![(ramp.min, single_value_label(ramp.min))]
    } else {
        ticks.labeled()
    };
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
        merge_title(self, &mut other);
        self.hidden = self.hidden.or(other.hidden);
        self.off_chart |= other.off_chart;
        self.orient = self.orient.or(other.orient);
        self.style = std::mem::take(&mut self.style).or(other.style);
        self.symbols = std::mem::take(&mut self.symbols).or(other.symbols);
        match (&mut self.entries, other.entries) {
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
            (Entries::Size(entries), Entries::Size(others)) => {
                const CIRCLE: VegaLegendShape = VegaLegendShape::Point(DatasetPointStyle::Circle);
                if others
                    .first()
                    .is_some_and(|other| other.symbol.shape == CIRCLE)
                {
                    // The sizes of the circles, not the line widths of a trail.
                    *entries = others;
                }
            }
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

    fn into_legend(mut self) -> Option<VegaLegend> {
        if self.hidden == Some(true) || self.off_chart {
            return None;
        }
        let mut gradient = None;
        if matches!(&self.entries, Entries::Gradient { style, .. } if style.fills_and_strokes()) {
            // Vega-Lite sets the legend up as a gradient before Vega draws symbols: they
            // take no symbol options, and run like the bar would.
            self.symbols = SymbolOverrides::default();
            if self.orient.unwrap_or_default().is_corner() {
                self.style.horizontal.get_or_insert(true);
            }
        }
        let color_entries = |values: Vec<(String, Color)>, style: &SymbolStyle| {
            color_legend(values, &self.symbols, |_, color| {
                let mut symbol = style.symbol(color, true);
                self.symbols.apply(&mut symbol);
                symbol
            })
        };
        let entries = match self.entries {
            Entries::Color { style, values } => {
                color_entries(values.into_values().collect(), &style)
            }
            Entries::Gradient { ramp, style, .. } if style.fills_and_strokes() => {
                color_entries(ramp_entries(&ramp), &style)
            }
            Entries::Gradient { ramp, opacity, .. } => {
                gradient = Some(VegaLegendGradient {
                    ramp,
                    opacity: opacity.unwrap_or(1.0),
                });
                Vec::new()
            }
            Entries::Size(mut entries) => {
                self.symbols.apply_to_sizes(&mut entries);
                entries
            }
        };
        (gradient.is_some() || !entries.is_empty()).then(|| VegaLegend {
            orient: self.orient.unwrap_or_default(),
            title: self.title,
            style: self.style,
            entries,
            gradient,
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

fn draw_around(node: &mut VegaCompositionNode, legends: impl IntoIterator<Item = ComposedLegend>) {
    node.legends_mut().legends = legends
        .into_iter()
        .filter_map(ComposedLegend::into_legend)
        .collect();
}

fn resolve(node: &mut VegaCompositionNode, leaves: &mut LeafLegends) -> Pending {
    match node {
        VegaCompositionNode::Unit(leaf) => Pending {
            own: leaves.remove(&leaf.path).unwrap_or_default(),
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
            });
            // The layers share one view, so their own legends stand around it too.
            let apart = children
                .into_iter()
                .flat_map(|child| child.own.into_iter().chain(child.apart))
                .collect();
            Pending { own, apart }
        }
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
            let mut children: Vec<Pending> = concat
                .children
                .iter_mut()
                .map(|child| resolve(child, leaves))
                .collect();
            let own = share(&mut children, |channel| match channel {
                Channel::Color => concat.resolve.color_legend,
                Channel::Size => concat.resolve.size_legend,
            });
            for (node, child) in concat.children.iter_mut().zip(children) {
                draw_around(node, child.own.into_iter().chain(child.apart));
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
fn share_domains(root: &VegaCompositionNode, leaves: &mut LeafLegends) {
    let mut scales: Vec<BTreeMap<usize, (String, Color)>> = vec![BTreeMap::new()];
    let mut scale_of: Vec<(&str, usize)> = Vec::new();
    let mut nodes = vec![(root, 0)];
    while let Some((node, scale)) = nodes.pop() {
        let (children, resolve) = match node {
            VegaCompositionNode::Unit(leaf) => {
                for legend in leaves.get(&leaf.path).into_iter().flatten() {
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
            VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
                (&concat.children, &concat.resolve)
            }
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
        for legend in leaves.get_mut(path).into_iter().flatten() {
            if let Entries::Color { values, .. } = &mut legend.entries {
                for (rank, value) in &scales[scale] {
                    values.entry(*rank).or_insert_with(|| value.clone());
                }
            }
        }
    }
}

/// Put the legends of the views around the nodes of the composition that draw them.
pub(in crate::frontend) fn apply(root: &mut VegaCompositionNode, mut leaves: LeafLegends) {
    share_domains(root, &mut leaves);
    let Pending { own, apart } = resolve(root, &mut leaves);
    draw_around(root, own.into_iter().chain(apart));
}
