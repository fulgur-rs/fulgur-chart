//! Vega-Lite's titles of position axes: `axis.title`, then the channel's `title`, then a
//! default made from the field definition (`"Mean of price"`, `"Count of Records"`).
//!
//! Titles are read before aggregates are resolved, which renames the fields. Layers that
//! share an axis merge their titles as Vega-Lite does (`mergeTitleComponent`).

use super::axis_defaults;
use crate::ir::{AxisSpec, ChartSpec};
use serde_json::{Map, Value};

/// The title of one channel's axis.
#[derive(Clone, Debug, Default, PartialEq)]
enum ChannelTitle {
    /// The view has no such axis.
    #[default]
    Absent,
    /// Default titles of the channel's fields; layers join the distinct ones.
    Fields(Vec<String>),
    /// A title from the spec, or `None` for no title. An `explicit` title replaces
    /// those of layers that have none.
    Text {
        text: Option<String>,
        explicit: bool,
    },
}

/// The axis titles of a view.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::frontend) struct AxisTitles {
    x: ChannelTitle,
    y: ChannelTitle,
}

impl AxisTitles {
    /// Take the titles out of a unit spec whose aggregates are still in place, so that no
    /// mark has to handle a channel `title` itself.
    pub(in crate::frontend) fn take(value: &mut Value) -> Result<Self, String> {
        let titles = Self::from_unit(value)?;
        if let Some(encoding) = value.get_mut("encoding").and_then(Value::as_object_mut) {
            for channel in ["x", "y", "x2", "y2"] {
                if let Some(channel) = encoding.get_mut(channel).and_then(Value::as_object_mut) {
                    channel.remove("title");
                }
            }
        }
        Ok(titles)
    }

    fn from_unit(value: &Value) -> Result<Self, String> {
        let Some(top) = value.as_object() else {
            return Ok(Self::default());
        };
        let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
            return Ok(Self::default());
        };
        let continuous = composite_value_channel(top, encoding);
        let title = |channel: &str, secondary: &str| {
            channel_title(encoding, channel, secondary, continuous == Some(channel))
        };
        Ok(Self {
            x: title("x", "x2")?,
            y: title("y", "y2")?,
        })
    }

    /// The titles of the axes that this view and a later layer share.
    pub(in crate::frontend) fn merge(self, other: Self) -> Self {
        Self {
            x: self.x.merge(other.x),
            y: self.y.merge(other.y),
        }
    }

    pub(in crate::frontend) fn apply(&self, spec: &mut ChartSpec) {
        self.apply_x(spec);
        self.apply_y(spec);
    }

    pub(in crate::frontend) fn apply_x(&self, spec: &mut ChartSpec) {
        if axis_defaults::is_cartesian(&spec.kind) {
            self.x.apply(&mut spec.x_axis, "x");
        }
    }

    pub(in crate::frontend) fn apply_y(&self, spec: &mut ChartSpec) {
        if axis_defaults::is_cartesian(&spec.kind) {
            self.y.apply(&mut spec.y_axis, "y");
        }
    }
}

impl ChannelTitle {
    fn is_explicit(&self) -> bool {
        matches!(self, Self::Text { explicit: true, .. })
    }

    fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Absent, title) | (title, Self::Absent) => title,
            (first, second) if first.is_explicit() != second.is_explicit() => {
                if first.is_explicit() { first } else { second }
            }
            (
                Self::Text {
                    text: first,
                    explicit,
                },
                Self::Text { text: second, .. },
            ) => Self::Text {
                text: first
                    .zip(second)
                    .map(|(first, second)| merge_texts(first, second)),
                explicit,
            },
            (title @ Self::Text { .. }, Self::Fields(_))
            | (Self::Fields(_), title @ Self::Text { .. }) => title,
            (Self::Fields(mut titles), Self::Fields(others)) => {
                for title in others {
                    if !titles.contains(&title) {
                        titles.push(title);
                    }
                }
                Self::Fields(titles)
            }
        }
    }

    fn apply(&self, axis: &mut AxisSpec, channel: &str) {
        let text = match self {
            Self::Absent => None,
            Self::Fields(titles) => Some(titles.join(", ")),
            Self::Text { text, .. } => text.clone(),
        };
        let color = axis.title.take().and_then(|title| title.color);
        axis.title = text.filter(|text| !text.is_empty()).map(|text| {
            let mut title = axis_defaults::axis_title(text, channel, &axis.ticks);
            title.color = color.or(title.color);
            title
        });
    }
}

/// Vega-Lite's `mergeTitle`: equal or empty titles collapse.
fn merge_texts(first: String, second: String) -> String {
    if first == second || second.is_empty() {
        first
    } else if first.is_empty() {
        second
    } else {
        format!("{first}, {second}")
    }
}

fn channel_title(
    encoding: &Map<String, Value>,
    channel: &str,
    secondary: &str,
    composite_value: bool,
) -> Result<ChannelTitle, String> {
    let definition = |name: &str| encoding.get(name).and_then(Value::as_object);
    let main = definition(channel);
    // A constant `value` is a pixel position and has no scale.
    let main = main.filter(|main| {
        ["field", "aggregate", "datum"]
            .iter()
            .any(|key| main.contains_key(*key))
    });
    let Some(main) = main else {
        return Ok(ChannelTitle::Absent);
    };
    match main.get("axis") {
        Some(Value::Null) => return Ok(ChannelTitle::Absent),
        Some(Value::Object(axis)) => match axis.get("title") {
            Some(Value::Null) => {
                return Ok(ChannelTitle::Text {
                    text: None,
                    explicit: true,
                });
            }
            Some(Value::String(text)) => {
                return Ok(ChannelTitle::Text {
                    text: Some(text.clone()),
                    explicit: true,
                });
            }
            _ => {}
        },
        _ => {}
    }
    let main_title = own_title(main, channel)?;
    let main_field = default_title(main);
    if composite_value {
        // Box plots and error marks title their value axis themselves.
        return Ok(ChannelTitle::Text {
            text: main_title.unwrap_or(main_field),
            explicit: true,
        });
    }
    let end = definition(secondary).filter(|end| !super::bin::is_derived_end(main, end));
    let end_title = match end {
        Some(end) => own_title(end, secondary)?,
        None => None,
    };
    let filled = |title: &Option<Option<String>>| {
        title
            .clone()
            .flatten()
            .filter(|title: &String| !title.is_empty())
    };
    Ok(match (filled(&main_title), filled(&end_title)) {
        (Some(first), Some(second)) => ChannelTitle::Text {
            explicit: first == second,
            text: Some(merge_texts(first, second)),
        },
        (Some(text), None) => ChannelTitle::Text {
            text: Some(text),
            explicit: true,
        },
        (None, Some(text)) => ChannelTitle::Text {
            text: Some(text),
            explicit: false,
        },
        (None, None) => {
            if let Some(text) = main_title {
                ChannelTitle::Text {
                    text,
                    explicit: true,
                }
            } else if let Some(text) = end_title {
                ChannelTitle::Text {
                    text,
                    explicit: false,
                }
            } else {
                let mut titles: Vec<String> = main_field.into_iter().collect();
                if let Some(title) = end.and_then(default_title)
                    && !titles.contains(&title)
                {
                    titles.push(title);
                }
                ChannelTitle::Fields(titles)
            }
        }
    })
}

/// The channel's own `title`: `Some(None)` for an explicit `null`.
fn own_title(
    definition: &Map<String, Value>,
    channel: &str,
) -> Result<Option<Option<String>>, String> {
    match definition.get("title") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(text)) => Ok(Some(Some(text.clone()))),
        Some(value) => Err(format!(
            "encoding.{channel}.title must be a string, got {}",
            super::json_value_type(value)
        )),
    }
}

/// Vega-Lite's `defaultTitle` of a field definition. Bins and time units are already
/// part of the derived field's name.
fn default_title(definition: &Map<String, Value>) -> Option<String> {
    let field = plain_field(definition);
    match definition.get("aggregate") {
        Some(Value::String(op)) if op == "count" => Some("Count of Records".to_owned()),
        Some(Value::String(op)) => {
            let mut letters = op.chars();
            let first = letters.next()?.to_ascii_uppercase();
            Some(format!("{first}{} of {}", letters.as_str(), field?))
        }
        Some(Value::Object(extreme)) => {
            let (op, by) = ["argmax", "argmin"]
                .iter()
                .find_map(|op| Some((&op[3..], extreme.get(*op)?.as_str()?)))?;
            Some(format!("{} for {op} {by}", field?))
        }
        _ => field,
    }
}

fn plain_field(definition: &Map<String, Value>) -> Option<String> {
    Some(definition.get("field")?.as_str()?.to_owned())
}

/// The value channel of a box plot or error mark.
fn composite_value_channel(
    top: &Map<String, Value>,
    encoding: &Map<String, Value>,
) -> Option<&'static str> {
    if !matches!(
        super::read_mark_name(top),
        Some("boxplot" | "errorbar" | "errorband")
    ) {
        return None;
    }
    let orient = top.get("mark").and_then(|mark| mark.get("orient"));
    match orient.and_then(Value::as_str) {
        Some("horizontal") => return Some("x"),
        Some("vertical") => return Some("y"),
        _ => {}
    }
    let quantitative =
        |channel: &str| super::channel_type(encoding, channel) == Some("quantitative");
    let ranged = ["x2", "xError"]
        .iter()
        .any(|key| encoding.contains_key(*key));
    Some(if quantitative("x") && (ranged || !quantitative("y")) {
        "x"
    } else {
        "y"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn titles(encoding: Value) -> [Option<String>; 2] {
        text(&AxisTitles::from_unit(&json!({"mark": "bar", "encoding": encoding})).unwrap())
    }

    fn text(titles: &AxisTitles) -> [Option<String>; 2] {
        [&titles.x, &titles.y].map(|title| match title {
            ChannelTitle::Absent => None,
            ChannelTitle::Fields(titles) => Some(titles.join(", ")),
            ChannelTitle::Text { text, .. } => text.clone(),
        })
    }

    fn some(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    /// Expected values come from Vega-Lite 6.5's compiled axes.
    #[test]
    fn default_titles_name_the_field_and_its_aggregate() {
        assert_eq!(
            titles(json!({"x": {"field": "c"}, "y": {"field": "a", "aggregate": "mean"}})),
            [some("c"), some("Mean of a")]
        );
        assert_eq!(
            titles(json!({
                "x": {"field": "a", "aggregate": {"argmax": "b"}},
                "y": {"aggregate": "count"}
            })),
            [some("a for max b"), some("Count of Records")]
        );
        assert_eq!(
            titles(json!({"x": {"value": 10}, "y": {"datum": 3}})),
            [None, some("")]
        );
    }

    #[test]
    fn ranged_channels_join_both_titles() {
        let x = |x: Value, x2: Value| titles(json!({"x": x, "x2": x2}))[0].clone();
        assert_eq!(
            x(json!({"field": "s"}), json!({"field": "e"})),
            some("s, e")
        );
        assert_eq!(x(json!({"field": "s"}), json!({"field": "s"})), some("s"));
        assert_eq!(
            x(
                json!({"field": "s", "title": "S"}),
                json!({"field": "e", "title": "E"})
            ),
            some("S, E")
        );
        assert_eq!(
            x(json!({"field": "s", "title": "S"}), json!({"field": "e"})),
            some("S")
        );
        assert_eq!(
            x(json!({"field": "s"}), json!({"field": "e", "title": "E"})),
            some("E")
        );
        assert_eq!(
            x(
                json!({"field": "v (binned)", "bin": "binned"}),
                json!({"field": "v (binned end)"})
            ),
            some("v (binned)")
        );
    }

    #[test]
    fn axis_title_wins_over_the_channel_title() {
        assert_eq!(
            titles(json!({
                "x": {"field": "c", "title": "C", "axis": {"title": null}},
                "y": {"field": "a", "title": "A", "axis": {"title": "AX"}}
            })),
            [None, some("AX")]
        );
        assert_eq!(
            titles(json!({"x": {"field": "c", "title": null}, "y": {"field": "a", "axis": null}})),
            [None, None]
        );
        let error = AxisTitles::from_unit(
            &json!({"mark": "bar", "encoding": {"x": {"field": "c", "title": 3}}}),
        )
        .unwrap_err();
        assert!(error.contains("encoding.x.title must be a string"));
    }

    #[test]
    fn layers_merge_the_titles_of_a_shared_axis() {
        let y = |channel: Value| {
            AxisTitles::from_unit(&json!({"mark": "bar", "encoding": {"y": channel}})).unwrap()
        };
        let merged = |first: Value, second: Value| text(&y(first).merge(y(second)))[1].clone();
        let a = || json!({"field": "a"});
        let b = |title: Value| json!({"field": "b", "title": title});
        assert_eq!(merged(a(), a()), some("a"));
        assert_eq!(merged(a(), json!({"field": "b"})), some("a, b"));
        assert_eq!(merged(a(), b(json!("B!"))), some("B!"));
        assert_eq!(
            merged(json!({"field": "a", "title": "A!"}), b(json!("B!"))),
            some("A!, B!")
        );
        // An explicit null removes the title, whichever layer it is on.
        assert_eq!(merged(a(), b(Value::Null)), None);
        assert_eq!(merged(b(Value::Null), a()), None);
        assert_eq!(
            merged(json!({"field": "a", "title": "A!"}), b(Value::Null)),
            None
        );
        assert_eq!(merged(json!({"datum": 3}), a()), some("a"));
        assert_eq!(merged(json!({"value": 3}), a()), some("a"));
    }

    #[test]
    fn a_composite_mark_titles_its_value_axis_explicitly() {
        let unit = |mark: &str, y: Value| {
            AxisTitles::from_unit(&json!({"mark": mark, "encoding": {
                "x": {"field": "c", "type": "nominal"}, "y": y, "y2": {"field": "e"}
            }}))
            .unwrap()
        };
        let band = unit("errorband", json!({"field": "a", "type": "quantitative"}));
        assert_eq!(text(&band), [some("c"), some("a")]);
        let line = AxisTitles::from_unit(&json!({"mark": "line", "encoding": {
            "x": {"field": "c", "type": "nominal"}, "y": {"field": "a", "aggregate": "mean"}
        }}))
        .unwrap();
        assert_eq!(text(&line.merge(band)), [some("c"), some("a")]);
    }
}
