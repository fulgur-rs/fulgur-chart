//! `config.range`: the colors and symbols of scales that name none of their own.
//!
//! The colors travel with the color channels, under [`COLORS_KEY`], to the scales that
//! `vegalite_color_range.rs` makes of them: which of them counts follows from the type of the
//! field and the mark. The symbols become the `scale.range` of `shape` channels.

use serde_json::{Map, Value};

use super::color_range::DEFAULT_RANGES;

const MAX_DEPTH: usize = 64;

/// The colors of `config.range` in a color channel.
pub(super) const COLORS_KEY: &str = "\u{0}range";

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
    // How many there are, and more for long ones.
    let size = |values: &Value| {
        let listed = values.get("scheme").unwrap_or(values).as_array();
        let size = |value: &Value| 1 + value.as_str().map_or(0, str::len) / 64;
        listed.map_or(1, |listed| listed.iter().map(size).sum())
    };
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

/// The units of a view.
struct Units {
    count: usize,
    draw_maps: bool,
}

impl Units {
    fn add(&mut self, other: Self) {
        self.count += other.count;
        self.draw_maps |= other.draw_maps;
    }
}

impl Writer {
    fn charge(&mut self, size: usize) -> Result<(), String> {
        self.written = self.written.saturating_add(size);
        if self.written > self.most {
            return Err(format!(
                "the views take more than max_total_data_points ({}) colors and symbols from \
                 config.range",
                self.most
            ));
        }
        Ok(())
    }

    fn write(&mut self, node: &mut Value, depth: usize) -> Result<Units, String> {
        let Some(node) = node.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
            return Ok(Units {
                count: 1,
                draw_maps: false,
            });
        };
        let mark = node.get("mark");
        let mark = mark.map(|mark| mark.get("type").unwrap_or(mark));
        let mut units = Units {
            count: 0,
            draw_maps: mark.and_then(Value::as_str) == Some("geoshape"),
        };
        for operator in ["layer", "hconcat", "vconcat", "concat"] {
            let views = node.get_mut(operator).and_then(Value::as_array_mut);
            for view in views.into_iter().flatten() {
                units.add(self.write(view, depth + 1)?);
            }
        }
        if let Some(view) = node.get_mut("spec") {
            units.add(self.write(view, depth + 1)?);
        }
        units.count = units.count.max(1);
        // Each unit below gets a copy of what it inherits.
        if let Some(Value::Object(encoding)) = node.get_mut("encoding") {
            self.write_channels(encoding, &units)?;
        }
        Ok(units)
    }

    fn write_channels(
        &mut self,
        encoding: &mut Map<String, Value>,
        units: &Units,
    ) -> Result<(), String> {
        for channel in ["color", "fill", "stroke"] {
            // A constant color has no scale.
            let has_scale = encoding
                .get(channel)
                .is_some_and(super::channels::reads_field);
            if has_scale
                && let Some(Value::Object(channel)) = encoding.get_mut(channel)
                && let Some(colors) = self.colors.clone()
            {
                self.charge(self.colors_size.saturating_mul(units.count))?;
                channel.insert(COLORS_KEY.to_owned(), colors);
            }
        }
        let Some(Value::Object(shape)) = encoding.get_mut("shape") else {
            return Ok(());
        };
        let reads_field = shape.get("field").is_some_and(|field| !field.is_null());
        // The `shape` of maps is the column with their outlines.
        let is_outline = match shape.get("type").and_then(Value::as_str) {
            Some(kind) => kind == "geojson",
            None => units.draw_maps,
        };
        let Some(symbols) = self.symbols.clone().filter(|_| reads_field && !is_outline) else {
            return Ok(());
        };
        // Without a scale the values name the symbols.
        let scale = shape
            .entry("scale")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(scale) = scale
            && scale.get("range").is_none_or(Value::is_null)
        {
            self.charge(self.symbols_size.saturating_mul(units.count))?;
            scale.insert("range".to_owned(), symbols);
        }
        Ok(())
    }
}
