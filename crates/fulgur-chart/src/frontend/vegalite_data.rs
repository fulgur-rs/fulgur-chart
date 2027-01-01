//! Vega-Lite `data.url`: list what a spec needs, then put the loaded data into the spec.
//!
//! The library never fetches anything. A host that supports URL data
//!
//! 1. calls [`data_requests`] for the URLs a spec refers to,
//! 2. decides which of them it may load, and loads them itself,
//! 3. passes the bytes to [`resolve_data`], which checks them and rewrites every
//!    `data.url` to `data.values`, and
//! 4. parses the result with [`super::parse_value_with_limits`] as an inline spec.
//!
//! A host that skips these steps keeps the parser's refusal of `data.url`.
//!
//! Loaded data is untrusted even when its URL is not: its size, nesting and shape are
//! checked here, and the parser and [`crate::guard::validate_spec`] check its meaning as
//! they do for inline data. Loaded data is never searched for more URLs to load.

use crate::temporal::bounded_error_fragment;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt;

/// The deepest nesting `serde_json` hands to a visitor before failing on its own.
const MAX_JSON_DEPTH: usize = 126;
/// Composition nesting followed while looking for URLs. The parser's own limit is lower.
const MAX_COMPOSITION_DEPTH: usize = 128;

/// Limits on loaded data, applied before it reaches the parser.
///
/// Totals count data once for every unit view that uses it, because composition copies
/// inherited data into its views.
#[derive(Debug, Clone)]
pub struct DataLimits {
    /// Distinct URLs in one spec.
    pub max_requests: usize,
    /// Bytes of one response.
    pub max_response_bytes: usize,
    /// Bytes of all responses, once per view that uses them.
    pub max_total_bytes: usize,
    /// Rows of all data, once per view that uses them.
    pub max_rows: usize,
    /// JSON values (scalars, arrays and objects) of all responses, once per view that uses
    /// them. Checked while decoding.
    pub max_json_values: usize,
    /// Nesting of arrays and objects in one response, at most 126. Checked while decoding.
    pub max_json_depth: usize,
}

impl Default for DataLimits {
    fn default() -> Self {
        Self {
            max_requests: 32,
            max_response_bytes: 32 * 1024 * 1024,
            max_total_bytes: 64 * 1024 * 1024,
            max_rows: crate::guard::DEFAULT_MAX_TOTAL_DATA_POINTS,
            // One-member objects cost most, about 450 bytes: 450 MB for this many values.
            max_json_values: 2_000_000,
            max_json_depth: 64,
        }
    }
}

/// Data a spec needs from its host. Views that share a URL share one request.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DataRequest {
    /// The URL as written in the spec. The host resolves a relative one.
    pub url: String,
    /// Where the spec first uses it, e.g. `layer[0].data.url`.
    pub path: String,
}

/// The bytes a host loaded for one [`DataRequest`].
#[derive(Debug, Clone)]
pub struct DataResponse {
    pub bytes: Vec<u8>,
    /// The `Content-Type`, when the host knows it.
    pub content_type: Option<String>,
}

/// Responses by [`DataRequest::url`].
pub type LoadedData = BTreeMap<String, DataResponse>;

/// Why URL data could not be used.
///
/// Messages name the place in the spec and never quote the URL or the loaded data, either
/// of which may hold secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DataError {
    /// The spec's own `data` definition is wrong or unsupported.
    InvalidSpec { path: String, reason: String },
    /// The data is in a format other than JSON.
    UnsupportedFormat { path: String, format: String },
    /// A [`DataLimits`] field was exceeded.
    LimitExceeded {
        path: String,
        limit: &'static str,
        max: usize,
    },
    /// The host supplied no response for a requested URL.
    MissingResponse { path: String },
    /// The response is labelled as something that is not JSON.
    ContentTypeMismatch { path: String },
    /// The response is not usable data.
    InvalidContent { path: String, reason: ContentError },
}

/// What is wrong with the content of a response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ContentError {
    InvalidUtf8,
    /// Not one JSON document. Line and column count from 1.
    InvalidJson {
        line: usize,
        column: usize,
    },
    /// `data.format.property` names nothing in the document.
    PropertyNotFound,
    /// Neither an array of rows nor an object.
    NotRows,
    /// The row at this index is not an object.
    RowNotObject {
        row: usize,
    },
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8 => f.write_str("the response is not valid UTF-8"),
            Self::InvalidJson { line, column } => write!(
                f,
                "the response is not valid JSON (line {line}, column {column})"
            ),
            Self::PropertyNotFound => {
                f.write_str("data.format.property names nothing in the response")
            }
            Self::NotRows => f.write_str("the data is not an array of rows"),
            Self::RowNotObject { row } => write!(f, "row {row} of the data is not an object"),
        }
    }
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSpec { path, reason } => write!(f, "{path}: {reason}"),
            Self::UnsupportedFormat { path, format } => {
                write!(f, "{path}: {format} data is not supported; use JSON")
            }
            Self::LimitExceeded { path, limit, max } => {
                write!(f, "{path}: the data exceeds {limit} ({max})")
            }
            Self::MissingResponse { path } => write!(f, "{path}: the data was not loaded"),
            Self::ContentTypeMismatch { path } => {
                write!(f, "{path}: the response's content type is not JSON")
            }
            Self::InvalidContent { path, reason } => write!(f, "{path}: {reason}"),
        }
    }
}

impl std::error::Error for DataError {}

/// The URLs `spec` needs, in the order it first uses them.
///
/// Empty when the spec has no `data.url`. A spec that has one but that the parser could
/// not draw anyway is an error, so that nothing is loaded for it.
pub fn data_requests(spec: &Value, limits: &DataLimits) -> Result<Vec<DataRequest>, DataError> {
    let plan = Plan::new(spec, limits)?;
    Ok(plan
        .sources
        .into_iter()
        .map(|source| DataRequest {
            url: source.url,
            path: source.path,
        })
        .collect())
}

/// Check `loaded` and replace every `data.url` in `spec` with `data.values`.
///
/// `loaded` holds a response for each URL that [`data_requests`] lists. A spec without
/// `data.url` is returned as it is.
pub fn resolve_data(
    mut spec: Value,
    loaded: LoadedData,
    limits: &DataLimits,
) -> Result<Value, DataError> {
    let plan = Plan::new(&spec, limits)?;
    let mut documents = decode_sources(&plan.sources, loaded, limits)?;
    let mut rows = 0usize;
    for (index, reference) in plan.references.iter().enumerate() {
        let source = &plan.sources[reference.source];
        let invalid = |reason| DataError::InvalidContent {
            path: reference.path.clone(),
            reason,
        };
        let part = select(&mut documents[reference.source], &reference.property)
            .ok_or_else(|| invalid(ContentError::PropertyNotFound))?;
        rows = rows.saturating_add(
            row_count(part)
                .map_err(invalid)?
                .saturating_mul(reference.views),
        );
        if rows > limits.max_rows {
            return Err(exceeded(&reference.path, "max_rows", limits.max_rows));
        }
        let values = if source.last_reference == index {
            part.take()
        } else {
            part.clone()
        };
        let data = spec
            .pointer_mut(&reference.pointer)
            .and_then(Value::as_object_mut)
            .expect("the plan was made from this spec");
        data.shift_remove("url");
        data.shift_remove("format");
        data.insert("values".into(), values);
    }
    Ok(spec)
}

fn exceeded(path: &str, limit: &'static str, max: usize) -> DataError {
    DataError::LimitExceeded {
        path: path.to_owned(),
        limit,
        max,
    }
}

/// Every `data.url` of a spec, and the distinct URLs behind them.
#[derive(Default)]
struct Plan {
    sources: Vec<DataSource>,
    references: Vec<Reference>,
}

struct DataSource {
    url: String,
    /// The first reference's path.
    path: String,
    /// Unit views that use the response.
    views: usize,
    last_reference: usize,
}

/// One `data` object with a `url`.
struct Reference {
    source: usize,
    /// JSON pointer to the `data` object.
    pointer: String,
    /// Path of its `url` for messages.
    path: String,
    property: Vec<String>,
    /// Unit views that use this data, at least 1.
    views: usize,
}

impl Plan {
    fn new(spec: &Value, limits: &DataLimits) -> Result<Self, DataError> {
        let mut plan = Self::default();
        plan.visit(spec, "", "", None, 1, 0, limits)?;
        for (index, reference) in plan.references.iter_mut().enumerate() {
            // The dataset would replace the loaded rows, which the parser refuses for a `url`.
            let name = spec
                .pointer(&reference.pointer)
                .and_then(|data| data.get("name")?.as_str())
                .filter(|name| !name.is_empty());
            let datasets = spec.get("datasets").and_then(Value::as_object);
            if let Some(name) = name
                && datasets.is_some_and(|datasets| datasets.contains_key(name))
            {
                let name = bounded_error_fragment(name);
                return Err(DataError::InvalidSpec {
                    path: reference.path.clone(),
                    reason: format!("cannot have the name of datasets.{name}"),
                });
            }
            // Data that every child overrides is still loaded and stored once.
            reference.views = reference.views.max(1);
            let source = &mut plan.sources[reference.source];
            source.views = source.views.saturating_add(reference.views);
            source.last_reference = index;
        }
        Ok(plan)
    }

    /// `inherited` is the reference whose data `node` uses unless it has its own. An outer
    /// `repeat` draws `node` `copies` times.
    #[allow(clippy::too_many_arguments)]
    fn visit(
        &mut self,
        node: &Value,
        pointer: &str,
        path: &str,
        inherited: Option<usize>,
        copies: usize,
        depth: usize,
        limits: &DataLimits,
    ) -> Result<(), DataError> {
        let Some(node) = node.as_object() else {
            return Ok(());
        };
        if depth > MAX_COMPOSITION_DEPTH {
            return Err(DataError::InvalidSpec {
                path: path.trim_end_matches('.').to_owned(),
                reason: "the composition is nested too deeply".into(),
            });
        }
        let effective = match node.get("data") {
            // A repeated view with `null` still gets the outer data.
            None | Some(Value::Null) => inherited,
            Some(Value::Object(data)) if data.contains_key("url") => {
                Some(self.add_reference(data, pointer, path, limits)?)
            }
            Some(_) => None,
        };
        let mut is_unit = true;
        for operator in ["layer", "hconcat", "vconcat", "concat"] {
            let Some(children) = node.get(operator).and_then(Value::as_array) else {
                continue;
            };
            is_unit = false;
            for (index, child) in children.iter().enumerate() {
                self.visit(
                    child,
                    &format!("{pointer}/{operator}/{index}"),
                    &format!("{path}{operator}[{index}]."),
                    effective,
                    copies,
                    depth + 1,
                    limits,
                )?;
            }
        }
        if let Some(spec) = node.get("spec") {
            is_unit = false;
            let fields = |list: &Value| list.as_array().map_or(1, Vec::len);
            let views = match node.get("repeat") {
                Some(Value::Object(lists)) => {
                    lists.values().map(fields).fold(1, usize::saturating_mul)
                }
                Some(repeat) => fields(repeat),
                // The views of a facet divide the records, but those of the whole stay too.
                None => 2,
            };
            self.visit(
                spec,
                &format!("{pointer}/spec"),
                &format!("{path}spec."),
                effective,
                copies.saturating_mul(views),
                depth + 1,
                limits,
            )?;
        }
        if is_unit && let Some(reference) = effective {
            // Facet channels keep the records of the whole too. They do nothing in a layer.
            let is_layer = pointer.rsplit('/').nth(1) == Some("layer");
            let is_facet = !is_layer
                && ["row", "column", "facet"].iter().any(|channel| {
                    let definition = node.get("encoding").and_then(|all| all.get(channel));
                    definition.is_some_and(|definition| !definition.is_null())
                });
            let copies = if is_facet {
                copies.saturating_mul(2)
            } else {
                copies
            };
            let views = &mut self.references[reference].views;
            *views = views.saturating_add(copies);
        }
        Ok(())
    }

    fn add_reference(
        &mut self,
        data: &Map<String, Value>,
        pointer: &str,
        path: &str,
        limits: &DataLimits,
    ) -> Result<usize, DataError> {
        let url_path = format!("{path}data.url");
        let invalid = |reason: &str| DataError::InvalidSpec {
            path: url_path.clone(),
            reason: reason.into(),
        };
        let url = data["url"]
            .as_str()
            .filter(|url| !url.is_empty())
            .ok_or_else(|| invalid("must be a non-empty string"))?;
        if data.contains_key("values") {
            return Err(invalid("cannot be combined with data.values"));
        }
        let property = parse_format(data.get("format"), url, path)?;
        let source = match self.sources.iter().position(|source| source.url == url) {
            Some(source) => source,
            None if self.sources.len() >= limits.max_requests => {
                return Err(exceeded(&url_path, "max_requests", limits.max_requests));
            }
            None => {
                self.sources.push(DataSource {
                    url: url.to_owned(),
                    path: url_path.clone(),
                    views: 0,
                    last_reference: 0,
                });
                self.sources.len() - 1
            }
        };
        self.references.push(Reference {
            source,
            pointer: format!("{pointer}/data"),
            path: url_path,
            property,
            views: 0,
        });
        Ok(self.references.len() - 1)
    }
}

/// Check that `data.format` (or else the URL's extension) means JSON, and return the keys
/// of `format.property`.
fn parse_format(format: Option<&Value>, url: &str, path: &str) -> Result<Vec<String>, DataError> {
    let invalid = |key: &str, reason: &str| DataError::InvalidSpec {
        path: format!("{path}data.format{key}"),
        reason: reason.into(),
    };
    let unsupported = |format: &str| DataError::UnsupportedFormat {
        path: format!("{path}data.url"),
        format: bounded_error_fragment(format),
    };
    let empty = Map::new();
    let format = match format {
        None | Some(Value::Null) => &empty,
        Some(format) => format
            .as_object()
            .ok_or_else(|| invalid("", "must be an object"))?,
    };
    match format.get("type") {
        None | Some(Value::Null) => {
            if let Some(extension) = other_format_extension(url) {
                return Err(unsupported(extension));
            }
        }
        Some(Value::String(name)) if name == "json" => {}
        Some(Value::String(name)) => return Err(unsupported(name)),
        Some(_) => return Err(invalid(".type", "must be a string")),
    }
    // Any other key (`parse`, ...) would change the data.
    if let Some(key) = format
        .keys()
        .find(|key| *key != "type" && *key != "property")
    {
        return Err(invalid(
            &format!(".{}", bounded_error_fragment(key)),
            "is not supported",
        ));
    }
    match format.get("property") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(property)) if property.is_empty() => Ok(Vec::new()),
        Some(Value::String(property)) => Ok(property.split('.').map(str::to_owned).collect()),
        Some(_) => Err(invalid(".property", "must be a string")),
    }
}

/// The format a URL's file extension names, when that is not JSON. Unknown extensions
/// count as JSON, Vega-Lite's default.
fn other_format_extension(url: &str) -> Option<&'static str> {
    let path = url.split(['?', '#']).next()?;
    let (_, extension) = path.rsplit('/').next()?.rsplit_once('.')?;
    ["csv", "tsv", "topojson"]
        .into_iter()
        .find(|name| extension.eq_ignore_ascii_case(name))
}

/// Check every response's size and label, then decode them within the shared budget.
fn decode_sources(
    sources: &[DataSource],
    mut loaded: LoadedData,
    limits: &DataLimits,
) -> Result<Vec<Value>, DataError> {
    let mut total_bytes = 0usize;
    for source in sources {
        let path = &source.path;
        let response = loaded
            .get(&source.url)
            .ok_or_else(|| DataError::MissingResponse { path: path.clone() })?;
        if !response.content_type.as_deref().is_none_or(may_be_json) {
            return Err(DataError::ContentTypeMismatch { path: path.clone() });
        }
        let bytes = response.bytes.len();
        if bytes > limits.max_response_bytes {
            return Err(exceeded(
                path,
                "max_response_bytes",
                limits.max_response_bytes,
            ));
        }
        total_bytes = total_bytes.saturating_add(bytes.saturating_mul(source.views));
        if total_bytes > limits.max_total_bytes {
            return Err(exceeded(path, "max_total_bytes", limits.max_total_bytes));
        }
    }
    let used_values = Cell::new(0);
    sources
        .iter()
        .map(|source| {
            // Taking the response frees its bytes once decoded.
            let response = loaded.remove(&source.url).expect("checked above");
            decode(&response.bytes, source, &used_values, limits)
        })
        .collect()
}

/// Whether a response with this `Content-Type` may hold JSON. Servers often send JSON
/// files with a generic type; an HTML error page is what this keeps out.
fn may_be_json(content_type: &str) -> bool {
    let essence = content_type.split(';').next().unwrap_or("").trim();
    let essence = essence.to_ascii_lowercase();
    matches!(
        essence.as_str(),
        "" | "application/json" | "text/json" | "text/plain" | "application/octet-stream"
    ) || essence.ends_with("+json")
}

fn decode(
    bytes: &[u8],
    source: &DataSource,
    used_values: &Cell<usize>,
    limits: &DataLimits,
) -> Result<Value, DataError> {
    let invalid = |reason| DataError::InvalidContent {
        path: source.path.clone(),
        reason,
    };
    let text = std::str::from_utf8(bytes).map_err(|_| invalid(ContentError::InvalidUtf8))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let budget = JsonBudget {
        used_values,
        views: source.views,
        max_values: limits.max_json_values,
        max_depth: limits.max_json_depth.min(MAX_JSON_DEPTH),
        exceeded: Cell::new(None),
    };
    let mut deserializer = serde_json::Deserializer::from_str(text);
    BoundedValue {
        budget: &budget,
        depth: 0,
    }
    .deserialize(&mut deserializer)
    .and_then(|value| deserializer.end().map(|()| value))
    .map_err(|error| match budget.exceeded.get() {
        Some((limit, max)) => exceeded(&source.path, limit, max),
        // The error's own text can quote the data.
        None => invalid(ContentError::InvalidJson {
            line: error.line(),
            column: error.column(),
        }),
    })
}

/// What decoding one response may still use.
struct JsonBudget<'a> {
    /// Shared by the responses of a spec.
    used_values: &'a Cell<usize>,
    views: usize,
    max_values: usize,
    max_depth: usize,
    /// Set when a limit, not the JSON, stops the decoding.
    exceeded: Cell<Option<(&'static str, usize)>>,
}

impl JsonBudget<'_> {
    fn check<E: serde::de::Error>(
        &self,
        within: bool,
        limit: &'static str,
        max: usize,
    ) -> Result<(), E> {
        if within {
            return Ok(());
        }
        self.exceeded.set(Some((limit, max)));
        Err(E::custom(limit))
    }
}

/// Decodes a [`Value`] as `serde_json` does, stopping as soon as the budget is used up.
#[derive(Clone, Copy)]
struct BoundedValue<'a> {
    budget: &'a JsonBudget<'a>,
    /// Arrays and objects around this value.
    depth: usize,
}

impl BoundedValue<'_> {
    /// The seed for the elements of an array or object at this place.
    fn nested<E: serde::de::Error>(self) -> Result<Self, E> {
        let max = self.budget.max_depth;
        self.budget.check(self.depth < max, "max_json_depth", max)?;
        Ok(Self {
            depth: self.depth + 1,
            ..self
        })
    }
}

impl<'de> DeserializeSeed<'de> for BoundedValue<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        let budget = self.budget;
        let used = budget.used_values.get().saturating_add(budget.views);
        budget.used_values.set(used);
        budget.check(
            used <= budget.max_values,
            "max_json_values",
            budget.max_values,
        )?;
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for BoundedValue<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_string<E>(self, value: String) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Value, A::Error> {
        let element = self.nested::<A::Error>()?;
        let mut values = Vec::new();
        while let Some(value) = sequence.next_element_seed(element)? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Value, A::Error> {
        let member = self.nested::<A::Error>()?;
        let mut values = Map::new();
        while let Some(key) = entries.next_key::<String>()? {
            let value = entries.next_value_seed(member)?;
            values.insert(key, value);
        }
        Ok(Value::Object(values))
    }
}

/// The part of a response that `format.property` names.
fn select<'a>(document: &'a mut Value, property: &[String]) -> Option<&'a mut Value> {
    property.iter().try_fold(document, |value, key| {
        value.as_object_mut()?.get_mut(key.as_str())
    })
}

/// The number of rows in `values`. An object passes for geoshape, whose data may be one
/// GeoJSON object; the other marks' parsers refuse it.
fn row_count(values: &Value) -> Result<usize, ContentError> {
    match values {
        Value::Object(_) => Ok(1),
        Value::Array(rows) => match rows.iter().position(|row| !row.is_object()) {
            Some(row) => Err(ContentError::RowNotObject { row }),
            None => Ok(rows.len()),
        },
        _ => Err(ContentError::NotRows),
    }
}
