//! How Vega-Lite writes numbers and dates that have no `format` of their own:
//! `config.numberFormat`, `config.normalizedNumberFormat` and `config.timeFormat`.

use crate::d3format::NumberFormat;
use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Value};

/// The formats of a whole spec. In lenient mode, one that is unusable is an error only
/// where something is written in it.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::frontend) struct FormatConfig {
    /// For the numbers of axes, legends, texts and headers.
    pub(super) number: Option<String>,
    /// For axes of `stack: "normalize"`.
    pub(super) normalized: Option<String>,
    /// For the dates of texts and headers without a time unit.
    pub(super) time: Option<String>,
}

impl Default for FormatConfig {
    fn default() -> Self {
        Self {
            number: None,
            normalized: Some(".0%".to_owned()),
            time: None,
        }
    }
}

impl FormatConfig {
    /// Take the members out of the `config` of a whole spec.
    pub(super) fn take(config: &mut Map<String, Value>, strict: bool) -> Result<Self, String> {
        let mut formats = Self::default();
        for (key, slot) in [
            ("numberFormat", &mut formats.number),
            ("normalizedNumberFormat", &mut formats.normalized),
            ("timeFormat", &mut formats.time),
        ] {
            *slot = match config.remove(key) {
                None => continue,
                Some(Value::Null) => None,
                Some(Value::String(format)) => Some(format).filter(|format| !format.is_empty()),
                Some(_) if !strict => continue,
                Some(_) => return Err(format!("config.{key} must be a string")),
            };
            let Some(format) = slot.as_deref().filter(|_| strict) else {
                continue;
            };
            if key == "timeFormat" {
                crate::temporal::validate_time_format("config.timeFormat", format, true)?;
            } else {
                NumberFormat::parse(format).map_err(|error| {
                    let format = bounded_error_fragment(format);
                    format!("config.{key} {format}: {error}")
                })?;
            }
        }
        Ok(formats)
    }

    pub(super) fn number_format(&self) -> Option<NumberFormat> {
        NumberFormat::parse(self.number.as_deref()?).ok()
    }

    pub(super) fn time_format(&self) -> Option<String> {
        self.time.clone()
    }

    /// The format of a field definition whose text is not on an axis or a legend.
    pub(super) fn of_text(
        &self,
        definition: &Map<String, Value>,
        format_type: Option<&str>,
    ) -> Option<&str> {
        let given = |key: &str| {
            definition
                .get(key)
                .is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
        };
        match definition.get("type").and_then(Value::as_str) {
            _ if given("timeUnit") => None,
            // The numbers of a bin, whatever its type.
            _ if given("bin") && definition["bin"] != "binned" => self.number.as_deref(),
            _ if format_type == Some("time") => self.time.as_deref(),
            Some("quantitative") => self.number.as_deref(),
            Some("temporal") => self.time.as_deref(),
            None if given("aggregate") => self.number.as_deref(),
            _ => None,
        }
    }

    /// Write the formats into the text channels of all views that have none.
    pub(super) fn write_texts(&self, spec: &mut Value) {
        if self.number.is_none() && self.time.is_none() {
            return;
        }
        let mut views = vec![spec];
        while let Some(view) = views.pop() {
            let Some(view) = view.as_object_mut() else {
                continue;
            };
            for (key, value) in view {
                match key.as_str() {
                    "encoding" => {
                        let text = value.get_mut("text").and_then(Value::as_object_mut);
                        if let Some(text) = text
                            && ["field", "aggregate"]
                                .iter()
                                .any(|key| text.contains_key(*key))
                            && text.get("format").is_none_or(Value::is_null)
                            && let format_type = text.get("formatType").and_then(Value::as_str)
                            && let Some(format) = self.of_text(text, format_type)
                        {
                            text.insert("format".to_owned(), format.into());
                        }
                    }
                    "layer" | "hconcat" | "vconcat" | "concat" => {
                        views.extend(value.as_array_mut().into_iter().flatten());
                    }
                    "spec" => views.push(value),
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn take(config: Value) -> Result<FormatConfig, String> {
        FormatConfig::take(&mut config.as_object().unwrap().clone(), true)
    }

    #[test]
    fn only_valid_formats_are_taken() {
        let formats = take(json!({"numberFormat": "$,.2f", "timeFormat": "%Y"})).unwrap();
        assert_eq!(formats.number.as_deref(), Some("$,.2f"));
        assert_eq!(formats.normalized.as_deref(), Some(".0%"));
        assert_eq!(formats.time.as_deref(), Some("%Y"));
        let none = take(json!({"normalizedNumberFormat": null, "numberFormat": ""})).unwrap();
        assert_eq!((none.number, none.normalized), (None, None));
        for (key, value) in [
            ("numberFormat", json!(3)),
            ("numberFormat", json!("zz")),
            ("normalizedNumberFormat", json!(".x.")),
            ("timeFormat", json!({})),
        ] {
            let mut config = Map::new();
            config.insert(key.to_owned(), value);
            assert!(FormatConfig::take(&mut config.clone(), false).is_ok());
            let error = FormatConfig::take(&mut config, true).unwrap_err();
            assert!(error.contains(key), "{error}");
        }
    }

    #[test]
    fn texts_of_all_views_without_a_format_get_one() {
        let text = json!({"field": "a", "type": "quantitative"});
        let own = json!({"field": "a", "type": "quantitative", "format": "d"});
        let mut spec = json!({
            "encoding": {"text": text},
            "layer": [{"encoding": {"text": own}}, {"encoding": {"text": text}}],
        });
        take(json!({"numberFormat": ".1f"}))
            .unwrap()
            .write_texts(&mut spec);
        assert_eq!(spec["encoding"]["text"]["format"], ".1f");
        assert_eq!(spec["layer"][0]["encoding"]["text"]["format"], "d");
        assert_eq!(spec["layer"][1]["encoding"]["text"]["format"], ".1f");
    }
}
