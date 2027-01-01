//! `config.range`: the colors and symbols of scales that name none of their own.
//!
//! The colors travel with the color channels, under [`DEFAULTS_KEY`], to the scales that
//! `vegalite_color_range.rs` makes of them: which of them counts follows from the type of the
//! field and the mark. The symbols travel likewise with `shape` (`vegalite_shape.rs`).

use serde_json::{Map, Value};

use super::color_range::DEFAULT_RANGES;

const MAX_DEPTH: usize = 64;

/// The colors of `config.range` in a color channel, or its symbols in `shape`.
pub(super) const DEFAULTS_KEY: &str = "\u{0}range";

/// Take `config.range` out of the spec and give it to the channels.
pub(super) fn write_defaults(
    spec: &mut Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    let range = spec
        .get_mut("config")
        .and_then(Value::as_object_mut)
        .and_then(|config| config.remove("range"));
    let Some(range) = range.filter(|range| !range.is_null()) else {
        return Ok(());
    };
    let Value::Object(mut range) = range else {
        return Err("config.range must be an object".into());
    };
    let symbols = range.remove("symbol").filter(|symbols| !symbols.is_null());
    if let Some(symbols) = &symbols {
        let listed = symbols.as_array().filter(|symbols| !symbols.is_empty());
        let listed = listed.ok_or("config.range.symbol must be an array of symbols")?;
        super::shape::check_symbols(listed, "config.range.symbol")?;
    }
    if strict {
        super::check_object(&range, &DEFAULT_RANGES, "config.range")?;
    }
    // Vega knows other names, which no scale of a Vega-Lite spec reads.
    range.retain(|name, colors| DEFAULT_RANGES.contains(&name.as_str()) && !colors.is_null());
    for (name, colors) in &mut range {
        super::color_range::tidy_default(name, colors)?;
    }
    let mut writer = Writer {
        colors_size: range.values().map(size).sum(),
        symbols_size: symbols.as_ref().map_or(0, size),
        colors: (!range.is_empty()).then(|| range.into()),
        symbols,
        written: 0,
        most: limits.max_total_data_points,
    };
    writer.write(spec, 0).map(drop)
}

struct Writer {
    colors: Option<Value>,
    symbols: Option<Value>,
    colors_size: usize,
    symbols_size: usize,
    /// How many colors and symbols the channels hold by now.
    written: usize,
    most: usize,
}

impl Writer {
    /// Returns how many units there are in `node`.
    fn write(&mut self, node: &mut Value, depth: usize) -> Result<usize, String> {
        let Some(node) = node.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
            return Ok(1);
        };
        let mut units = 0;
        for operator in ["layer", "hconcat", "vconcat", "concat"] {
            let views = node.get_mut(operator).and_then(Value::as_array_mut);
            for view in views.into_iter().flatten() {
                units += self.write(view, depth + 1)?;
            }
        }
        if let Some(view) = node.get_mut("spec") {
            units += self.write(view, depth + 1)?;
        }
        let units = units.max(1);
        // Each unit below gets a copy of what it inherits.
        if let Some(Value::Object(encoding)) = node.get_mut("encoding") {
            self.write_channels(encoding, units)?;
        }
        Ok(units)
    }

    fn write_channels(
        &mut self,
        encoding: &mut Map<String, Value>,
        units: usize,
    ) -> Result<(), String> {
        for (channels, defaults, size) in [
            (
                &["color", "fill", "stroke"][..],
                &self.colors,
                self.colors_size,
            ),
            (&["shape"], &self.symbols, self.symbols_size),
        ] {
            let Some(defaults) = defaults else {
                continue;
            };
            for channel in channels {
                // A constant has no scale.
                let channel = encoding.get_mut(*channel);
                if let Some(channel) =
                    channel.filter(|channel| super::channels::reads_field(channel))
                    && let Some(channel) = channel.as_object_mut()
                {
                    self.written = self.written.saturating_add(size.saturating_mul(units));
                    check(self.written, self.most)?;
                    channel.insert(DEFAULTS_KEY.to_owned(), defaults.clone());
                }
            }
        }
        Ok(())
    }
}

/// How many colors and symbols of `config.range` the channels in `node` hold.
pub(super) fn count_defaults(node: &Value, depth: usize) -> usize {
    let Some(node) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return 0;
    };
    let channels = node.get("encoding").and_then(Value::as_object);
    let channels = channels.into_iter().flat_map(Map::values);
    let held = channels.filter_map(|channel| channel.get(DEFAULTS_KEY));
    let held: usize = held
        .map(|defaults| match defaults {
            Value::Object(range) => range.values().map(size).sum(),
            symbols => size(symbols),
        })
        .sum();
    let views = ["layer", "hconcat", "vconcat", "concat"]
        .iter()
        .filter_map(|operator| node.get(*operator)?.as_array())
        .flatten();
    let views = views.chain(node.get("spec"));
    held + views
        .map(|view| count_defaults(view, depth + 1))
        .sum::<usize>()
}

/// Check how many colors and symbols the channels hold.
pub(super) fn check(count: usize, most: usize) -> Result<(), String> {
    if count <= most {
        return Ok(());
    }
    Err(format!(
        "the views take more than max_total_data_points ({most}) colors and symbols from \
         config.range"
    ))
}

/// How many colors or symbols there are in a member of `config.range`, and more for long ones.
fn size(values: &Value) -> usize {
    let listed = values.get("scheme").unwrap_or(values).as_array();
    let size = |value: &Value| 1 + value.as_str().map_or(0, str::len) / 64;
    listed.map_or(1, |listed| listed.iter().map(size).sum())
}
