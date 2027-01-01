//! Vega-Lite's default titles of axes, legends and facets (`defaultTitle`), such as
//! `"Mean of price"`, and the members of `config` that change them: `countTitle` and
//! `fieldTitle`.

use super::timeunit::{ColorTimeKeys, unit_title};
use serde_json::{Map, Value};
use std::borrow::Cow;

/// `config.fieldTitle`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Style {
    /// `Mean of price`.
    #[default]
    Verbal,
    /// `MEAN(price)`.
    Functional,
    /// `price`.
    Plain,
}

/// How the fields of a spec are called.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::frontend) struct FieldTitles {
    /// `config.countTitle`; `None` for no title.
    count: Option<String>,
    style: Style,
}

impl Default for FieldTitles {
    fn default() -> Self {
        Self {
            count: Some("Count of Records".to_owned()),
            style: Style::default(),
        }
    }
}

impl FieldTitles {
    /// Take the members out of the `config` of a whole spec.
    pub(super) fn take(config: &mut Map<String, Value>) -> Result<Self, String> {
        let mut titles = Self::default();
        match config.remove("countTitle") {
            None => {}
            Some(Value::Null) => titles.count = None,
            Some(Value::String(title)) => titles.count = Some(title),
            Some(_) => return Err("config.countTitle must be a string".to_owned()),
        }
        titles.style = match config.remove("fieldTitle") {
            None | Some(Value::Null) => Style::Verbal,
            Some(Value::String(style)) if style == "verbal" => Style::Verbal,
            Some(Value::String(style)) if style == "functional" => Style::Functional,
            Some(Value::String(style)) if style == "plain" => Style::Plain,
            Some(_) => {
                return Err(
                    "config.fieldTitle must be \"verbal\", \"functional\" or \"plain\"".to_owned(),
                );
            }
        };
        Ok(titles)
    }

    /// The default title of a field definition. `keys` says what the derived fields of
    /// time units stand for, once there are any.
    pub(super) fn title(
        &self,
        definition: &Map<String, Value>,
        keys: Option<&ColorTimeKeys>,
    ) -> Option<String> {
        let source = Source::of(definition, keys);
        if source
            .field
            .as_deref()
            .is_some_and(super::fields::is_constant)
        {
            return Some(String::new());
        }
        let title = match self.style {
            Style::Verbal => self.verbal(definition, &source),
            Style::Functional => source.functional(definition),
            Style::Plain => source.field.map(Cow::into_owned),
        };
        // A line break in a name starts no line: only the titles of a spec have lines.
        title.map(|title| title.replace('\n', " "))
    }

    fn verbal(&self, definition: &Map<String, Value>, source: &Source<'_>) -> Option<String> {
        let aggregate = definition.get("aggregate");
        if aggregate.and_then(Value::as_str) == Some("count") {
            return self.count.clone();
        }
        let field = source.field.as_deref()?;
        if source.binned {
            return Some(format!("{field} (binned)"));
        }
        if let Some(unit) = &source.unit {
            return Some(format!("{field} ({unit})"));
        }
        if let Some((op, by)) = aggregate.and_then(extreme) {
            return Some(format!("{field} for {} {by}", &op[3..]));
        }
        match aggregate {
            Some(Value::String(op)) => {
                let mut letters = op.chars();
                let first = letters.next()?.to_ascii_uppercase();
                Some(format!("{first}{} of {field}", letters.as_str()))
            }
            _ => Some(field.to_owned()),
        }
    }
}

/// The `argmax` or `argmin` of an aggregate, and its field.
fn extreme(aggregate: &Value) -> Option<(&'static str, &str)> {
    ["argmax", "argmin"]
        .into_iter()
        .find_map(|op| Some((op, aggregate.get(op)?.as_str()?)))
}

/// What a field definition says before its bins and time units became fields.
struct Source<'a> {
    field: Option<Cow<'a, str>>,
    binned: bool,
    /// Such as `year-month`.
    unit: Option<String>,
}

impl<'a> Source<'a> {
    fn of(definition: &'a Map<String, Value>, keys: Option<&'a ColorTimeKeys>) -> Self {
        let field = definition.get("field").and_then(Value::as_str);
        let bin = definition.get("bin").unwrap_or(&Value::Null);
        let given = |binned, unit, field: Option<&'a str>| Self {
            field: field.map(Cow::Borrowed),
            binned,
            unit,
        };
        if let Some((field, unit)) = field.and_then(super::color_dates::source) {
            return given(false, unit, Some(field));
        }
        if let Some(field) = field.and_then(super::color_bins::source) {
            return given(true, None, Some(field));
        }
        // Derived time units have a type. Other views may hold a number of the same name.
        let is_dated = matches!(
            definition.get("type").and_then(Value::as_str),
            Some("temporal" | "ordinal" | "nominal")
        );
        if let Some(field) = field
            && is_dated
            && let Some(keys) = keys
            && let Some(unit) = keys.unit(field)
            && let Some((source, _)) = keys.source(field)
        {
            return given(false, Some(unit.title()), Some(source));
        }
        // Bins that come with the data say nothing about the field.
        let binned = match bin {
            Value::Bool(bin) => *bin,
            Value::Object(bin) => bin.get("binned") != Some(&Value::Bool(true)),
            _ => false,
        };
        let unit = definition
            .get("timeUnit")
            .and_then(|unit| unit.as_str().or_else(|| unit.get("unit")?.as_str()));
        given(binned, unit.and_then(unit_title), field)
    }

    fn functional(&self, definition: &Map<String, Value>) -> Option<String> {
        let aggregate = definition.get("aggregate");
        let field = self.field.as_deref();
        if let Some((op, by)) = aggregate.and_then(extreme) {
            return Some(format!("{} for {op}({by})", field?));
        }
        let function = match (aggregate.and_then(Value::as_str), &self.unit) {
            (Some(op), _) => op.to_ascii_uppercase(),
            (None, Some(unit)) => unit.replace('-', "").to_ascii_uppercase(),
            (None, None) if self.binned => "BIN".to_owned(),
            (None, None) => return field.map(str::to_owned),
        };
        // Vega-Lite writes the missing field of a count like this.
        Some(format!("{function}({})", field.unwrap_or("undefined")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn title(config: Value, definition: Value) -> Option<String> {
        let mut config = config.as_object().unwrap().clone();
        let titles = FieldTitles::take(&mut config).unwrap();
        assert!(config.is_empty());
        titles.title(definition.as_object().unwrap(), None)
    }

    #[test]
    fn the_three_styles_name_fields_like_vega_lite() {
        for (definition, verbal, functional, plain) in [
            (json!({"field": "a"}), "a", "a", "a"),
            (
                json!({"field": "a", "aggregate": "mean"}),
                "Mean of a",
                "MEAN(a)",
                "a",
            ),
            (
                json!({"field": "a", "bin": true}),
                "a (binned)",
                "BIN(a)",
                "a",
            ),
            (
                json!({"field": "a", "bin": {"maxbins": 5}}),
                "a (binned)",
                "BIN(a)",
                "a",
            ),
            (json!({"field": "a", "bin": "binned"}), "a", "a", "a"),
            (
                json!({"field": "a", "bin": {"binned": true, "step": 2}}),
                "a",
                "a",
                "a",
            ),
            (
                json!({"field": "a", "timeUnit": "yearmonth"}),
                "a (year-month)",
                "YEARMONTH(a)",
                "a",
            ),
            (
                json!({"field": "a", "aggregate": {"argmax": "b"}}),
                "a for max b",
                "a for argmax(b)",
                "a",
            ),
        ] {
            let styled = |style: &str| title(json!({"fieldTitle": style}), definition.clone());
            assert_eq!(styled("verbal").as_deref(), Some(verbal), "{definition}");
            assert_eq!(styled("functional").as_deref(), Some(functional));
            assert_eq!(styled("plain").as_deref(), Some(plain));
        }
    }

    #[test]
    fn counts_have_a_title_of_their_own() {
        let count = || json!({"aggregate": "count"});
        assert_eq!(title(json!({}), count()).unwrap(), "Count of Records");
        assert_eq!(title(json!({"countTitle": "N"}), count()).unwrap(), "N");
        assert_eq!(title(json!({"countTitle": null}), count()), None);
        assert_eq!(title(json!({"fieldTitle": "plain"}), count()), None);
        assert_eq!(
            title(
                json!({"fieldTitle": "functional", "countTitle": "N"}),
                count()
            )
            .unwrap(),
            "COUNT(undefined)"
        );
    }

    #[test]
    fn unknown_styles_are_errors() {
        for (config, name) in [
            (json!({"countTitle": 3}), "config.countTitle"),
            (json!({"fieldTitle": "short"}), "config.fieldTitle"),
        ] {
            let error = FieldTitles::take(&mut config.as_object().unwrap().clone()).unwrap_err();
            assert!(error.contains(name), "{error}");
        }
    }
}
