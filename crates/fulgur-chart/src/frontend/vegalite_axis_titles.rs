//! Vega-Lite's titles of position axes: `axis.title`, then the channel's `title`, then a
//! default made from the field definition (`"Mean of price"`, `"Count of Records"`).
//!
//! Titles are read before aggregates are resolved, which renames the fields. Layers that
//! share an axis merge their titles as Vega-Lite does (`mergeTitleComponent`).

use super::axis_defaults;
use super::timeunit::ColorTimeKeys;
use crate::ir::{AxisSpec, ChartSpec};
use serde_json::{Map, Value};

/// The title of one channel's axis.
#[derive(Clone, Debug, Default, PartialEq)]
enum ChannelTitle {
    /// The view has no such axis.
    #[default]
    Absent,
    /// Default titles of the channel's fields, with the part of the definitions that tells
    /// them apart; layers join the distinct ones.
    Fields(Vec<(Value, String)>),
    /// A title from the spec, or `None` for no title. An `explicit` title replaces
    /// those of layers that have none.
    Text {
        text: Option<String>,
        explicit: bool,
    },
}

/// The axis titles of a view.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct AxisTitles {
    x: ChannelTitle,
    y: ChannelTitle,
}

impl AxisTitles {
    /// Take the titles out of a unit spec whose aggregates are still in place, so that no
    /// mark has to handle a channel `title` itself. Only `strict` rejects titles that are
    /// not strings, except on lines over time.
    pub(super) fn take(
        value: &mut Value,
        keys: &ColorTimeKeys,
        strict: bool,
    ) -> Result<Self, String> {
        let titles = Self::from_unit(value, keys, strict)?;
        if let Some(encoding) = value.get_mut("encoding").and_then(Value::as_object_mut) {
            for channel in ["x", "y", "x2", "y2"] {
                if let Some(channel) = encoding.get_mut(channel).and_then(Value::as_object_mut) {
                    channel.remove("title");
                }
            }
        }
        Ok(titles)
    }

    fn from_unit(value: &Value, keys: &ColorTimeKeys, strict: bool) -> Result<Self, String> {
        let Some(top) = value.as_object() else {
            return Ok(Self::default());
        };
        let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
            return Ok(Self::default());
        };
        let continuous = composite_value_channel(top, encoding);
        // A line over time has always rejected titles it cannot draw.
        let strict = strict
            || matches!(super::read_mark_name(top), Some("line" | "trail"))
                && super::path::PathScale::of(encoding).is_some();
        let title = |channel: &str, secondary: &str| {
            channel_title(
                encoding,
                channel,
                takes_range(top, encoding, channel).then_some(secondary),
                continuous == Some(channel),
                keys,
                strict,
            )
        };
        Ok(Self {
            x: title("x", "x2")?,
            y: title("y", "y2")?,
        })
    }

    /// The titles of the axes that this view and a later layer share.
    pub(super) fn merge(self, other: Self) -> Self {
        Self {
            x: self.x.merge(other.x),
            y: self.y.merge(other.y),
        }
    }

    /// These titles without those of the axes not asked for.
    pub(super) fn only(self, x: bool, y: bool) -> Self {
        let keep = |title, keep: bool| if keep { title } else { ChannelTitle::Absent };
        Self {
            x: keep(self.x, x),
            y: keep(self.y, y),
        }
    }

    pub(super) fn apply_x(&self, spec: &mut ChartSpec, config: Option<&Value>) {
        if axis_defaults::is_cartesian(&spec.kind) {
            self.x.apply(&mut spec.x_axis, config);
        }
    }

    pub(super) fn apply_y(&self, spec: &mut ChartSpec, config: Option<&Value>) {
        if axis_defaults::is_cartesian(&spec.kind) {
            self.y.apply(&mut spec.y_axis, config);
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

    fn text(&self) -> Option<String> {
        match self {
            Self::Absent => None,
            Self::Fields(titles) => Some(
                titles
                    .iter()
                    .map(|(_, title)| title.clone())
                    .reduce(join_texts)
                    .unwrap_or_default(),
            ),
            Self::Text { text, .. } => text.clone(),
        }
    }

    /// `config` is the title that `config.axis` and its like set: it takes the place of the
    /// default ones.
    fn apply(&self, axis: &mut AxisSpec, config: Option<&Value>) {
        let text = match config {
            Some(title) if !self.is_explicit() && *self != Self::Absent => {
                title.as_str().map(str::to_owned)
            }
            _ => self.text(),
        };
        let color = axis.title.take().and_then(|title| title.color);
        axis.title = text.filter(|text| !text.is_empty()).map(|text| {
            let mut title = axis_defaults::axis_title(text);
            title.color = color.or(title.color);
            title
        });
    }
}

/// Vega-Lite's `mergeTitle`: equal or empty titles collapse. A title that would make the
/// merged one too long to draw is left out.
fn merge_texts(first: String, second: String) -> String {
    if first == second {
        first
    } else {
        join_texts(first, second)
    }
}

/// The same for different fields, whose titles may be equal.
fn join_texts(first: String, second: String) -> String {
    let lines = [&first, &second].map(|title| title.matches('\n').count());
    let lines: usize = lines.iter().sum();
    let fits = first.len() + 2 + second.len() + lines <= crate::guard::DEFAULT_MAX_LABEL_BYTES;
    if second.is_empty() || !(fits || first.is_empty()) {
        first
    } else if first.is_empty() {
        second
    } else {
        // The lines of an array count as titles of their own.
        format!("{first}, {second}").replace('\n', ", ")
    }
}

fn channel_title(
    encoding: &Map<String, Value>,
    channel: &str,
    secondary: Option<&str>,
    composite_value: bool,
    keys: &ColorTimeKeys,
    strict: bool,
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
            Some(title) => {
                if let Some(text) = title_text(title) {
                    return Ok(ChannelTitle::Text {
                        text: Some(text),
                        explicit: true,
                    });
                }
            }
            None => {}
        },
        _ => {}
    }
    let main_title = own_title(main, channel, strict)?;
    let default_title = |definition: &Map<String, Value>| keys.titles.title(definition, Some(keys));
    let source = super::bin::source_definition(encoding, channel);
    let main_field = default_title(source.as_ref().unwrap_or(main));
    if composite_value {
        // Box plots and error marks title their value axis themselves.
        return Ok(ChannelTitle::Text {
            text: main_title.unwrap_or(main_field),
            explicit: true,
        });
    }
    let end = secondary
        .and_then(|name| Some((name, definition(name)?)))
        // Another end may take the place of the derived one.
        .filter(|(_, end)| source.is_none() || !super::bin::is_derived_end(main, end))
        .filter(|_| !super::time_bars::covers_units(encoding, channel));
    let end_title = match end {
        Some((name, end)) => own_title(end, name, strict)?,
        None => None,
    };
    let end = end.map(|(_, end)| end);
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
                // Vega-Lite's `toFieldDefBase`.
                let named = |definition: &Map<String, Value>, title: Option<String>| {
                    let mut parts = ["field", "aggregate", "bin", "timeUnit"]
                        .map(|key| definition.get(key).cloned().unwrap_or(Value::Null));
                    if let Value::String(field) = &mut parts[0] {
                        *field = keys.unshifted(field).to_owned();
                    }
                    Some((Value::Array(parts.to_vec()), title?))
                };
                let mut titles: Vec<_> = named(main, main_field).into_iter().collect();
                if let Some(title) = end.and_then(|end| named(end, default_title(end)))
                    && !titles.contains(&title)
                {
                    titles.push(title);
                }
                ChannelTitle::Fields(titles)
            }
        }
    })
}

/// Whether the mark draws `x2` / `y2` (Vega-Lite's `getSupportedMark`). The others only
/// take the end of a field that is already binned.
fn takes_range(top: &Map<String, Value>, encoding: &Map<String, Value>, channel: &str) -> bool {
    match super::read_mark_name(top) {
        Some("circle" | "point" | "square" | "tick" | "trail") => {
            encoding.get(channel).and_then(|main| main.get("bin")) == Some(&Value::from("binned"))
        }
        Some("text") => false,
        _ => true,
    }
}

/// The text of a title: a string, or the lines of an array with line breaks between them.
pub(super) fn title_text(title: &Value) -> Option<String> {
    // A line break inside a string does not start a line in Vega.
    let line = |line: &Value| Some(line.as_str()?.replace('\n', " "));
    match title {
        Value::Array(lines) => {
            let lines: Option<Vec<String>> = lines.iter().map(line).collect();
            // Vega keeps the room of a line for an array without text.
            Some(lines?.join("\n")).map(|text| if text.is_empty() { " ".into() } else { text })
        }
        title => line(title),
    }
}

/// The channel's own `title`: `Some(None)` for an explicit `null`.
fn own_title(
    definition: &Map<String, Value>,
    channel: &str,
    strict: bool,
) -> Result<Option<Option<String>>, String> {
    match definition.get("title") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(title @ (Value::String(_) | Value::Array(_))) if title_text(title).is_some() => {
            Ok(Some(title_text(title)))
        }
        Some(_) if !strict => Ok(None),
        Some(value) => Err(format!(
            "encoding.{channel}.title must be a string, got {}",
            super::json_value_type(value)
        )),
    }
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
    use super::super::bin::RANGE_KEY;
    use super::*;
    use serde_json::json;

    fn from_unit(value: &Value, strict: bool) -> Result<AxisTitles, String> {
        AxisTitles::from_unit(value, &ColorTimeKeys::default(), strict)
    }

    fn titles(encoding: Value) -> [Option<String>; 2] {
        text(&from_unit(&json!({"mark": "bar", "encoding": encoding}), true).unwrap())
    }

    fn text(titles: &AxisTitles) -> [Option<String>; 2] {
        [&titles.x, &titles.y].map(ChannelTitle::text)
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
                json!({"field": "v (binned end)", (RANGE_KEY): [0.0, 5.0, 1.0]})
            ),
            some("v (binned)")
        );
        // Such names may come with the data.
        assert_eq!(
            x(
                json!({"field": "v (binned)", "bin": "binned"}),
                json!({"field": "v (binned end)"})
            ),
            some("v (binned), v (binned end)")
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
        let error = from_unit(
            &json!({"mark": "bar", "encoding": {"x": {"field": "c", "title": 3}}}),
            true,
        )
        .unwrap_err();
        assert!(error.contains("encoding.x.title must be a string"));
    }

    #[test]
    fn titles_that_are_not_strings_fail_only_in_strict_mode() {
        let titles = |title: Value| {
            let spec = json!({"mark": "bar", "encoding": {"x": {"field": "c", "title": title}}});
            assert_eq!(
                from_unit(&spec, true).is_err(),
                !spec["encoding"]["x"]["title"].is_array()
            );
            text(&from_unit(&spec, false).unwrap())[0].clone()
        };
        assert_eq!(titles(json!(["two", "lines"])), some("two\nlines"));
        assert_eq!(titles(json!(3)), some("c"));
        assert_eq!(titles(json!({"signal": "s"})), some("c"));
    }

    #[test]
    fn an_end_channel_the_mark_does_not_draw_has_no_title() {
        let x = |mark: &str, main: Value| {
            let spec = json!({"mark": mark, "encoding": {"x": main, "x2": {"field": "e"}}});
            text(&from_unit(&spec, true).unwrap())[0].clone()
        };
        assert_eq!(x("bar", json!({"field": "s"})), some("s, e"));
        assert_eq!(x("rule", json!({"field": "s"})), some("s, e"));
        assert_eq!(x("line", json!({"field": "s"})), some("s, e"));
        for mark in ["point", "circle", "square", "tick", "trail", "text"] {
            assert_eq!(x(mark, json!({"field": "s"})), some("s"), "{mark}");
        }
        assert_eq!(
            x("point", json!({"field": "s", "bin": "binned"})),
            some("s, e")
        );
    }

    #[test]
    fn merged_titles_stay_within_the_text_limit() {
        let unit = |index: usize, title: bool| {
            let name = format!("{index}").repeat(1_500);
            let mut y = json!({"field": name});
            if title {
                y["title"] = name.into();
            }
            from_unit(&json!({"mark": "bar", "encoding": {"y": y}}), true).unwrap()
        };
        for title in [false, true] {
            let merged = (1..6).fold(AxisTitles::default(), |all, index| {
                all.merge(unit(index, title))
            });
            assert_eq!(text(&merged)[1].as_ref().unwrap().len(), 2 * 1_500 + 2);
        }
    }

    #[test]
    fn layers_merge_the_titles_of_a_shared_axis() {
        let y = |channel: Value| {
            from_unit(&json!({"mark": "bar", "encoding": {"y": channel}}), true).unwrap()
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
            from_unit(
                &json!({"mark": mark, "encoding": {
                    "x": {"field": "c", "type": "nominal"}, "y": y, "y2": {"field": "e"}
                }}),
                true,
            )
            .unwrap()
        };
        let band = unit("errorband", json!({"field": "a", "type": "quantitative"}));
        assert_eq!(text(&band), [some("c"), some("a")]);
        let line = from_unit(
            &json!({"mark": "line", "encoding": {
                "x": {"field": "c", "type": "nominal"}, "y": {"field": "a", "aggregate": "mean"}
            }}),
            true,
        )
        .unwrap();
        assert_eq!(text(&line.merge(band)), [some("c"), some("a")]);
    }
}
