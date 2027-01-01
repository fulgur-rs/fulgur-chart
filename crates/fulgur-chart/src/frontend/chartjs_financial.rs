//! chartjs-chart-financial 0.2.1 `candlestick` / `ohlc` charts.
//!
//! The plugin's controllers extend the bar controller: each datum `{x, o, h, l, c}` sits on
//! a time index scale like a floating bar from `l` to `h`, and its element draws the open /
//! close marks over that bar. This module rewrites such a chart into a bar chart of
//! floating `[l, h]` bars with the plugin's scale overrides written in wherever the spec
//! leaves them unset, and keeps the open / close values for the series
//! ([`FinancialTable`]).
//!
//! The plugin turns `parsing` off, so `x` must be a number (epoch milliseconds) and the
//! prices numbers. Mixing other dataset types, an `indexAxis: "y"` chart and non-time index
//! scales are not supported.

use serde_json::{Map, Value};

use crate::color::parse_color;
use crate::ir::{Color, FinancialColors, FinancialKind, FinancialSeries};

/// `FinancialElement.defaults.backgroundColors`.
const DEFAULT_FILL: FinancialColors = FinancialColors {
    up: Color {
        r: 75,
        g: 192,
        b: 192,
        a: 0.5,
    },
    down: Color {
        r: 255,
        g: 99,
        b: 132,
        a: 0.5,
    },
    unchanged: Color {
        r: 201,
        g: 203,
        b: 207,
        a: 0.5,
    },
};

/// `FinancialElement.defaults.borderColors`.
const DEFAULT_BORDER: FinancialColors = FinancialColors {
    up: Color {
        r: 75,
        g: 192,
        b: 192,
        a: 1.0,
    },
    down: Color {
        r: 255,
        g: 99,
        b: 132,
        a: 1.0,
    },
    unchanged: Color {
        r: 201,
        g: 203,
        b: 207,
        a: 1.0,
    },
};

/// `CandlestickElement.defaults.borderWidth`.
const CANDLESTICK_BORDER_WIDTH: f64 = 1.0;

/// Dataset keys the financial elements read (or accept and ignore, as the plugin does for
/// the OHLC arm options it reads from the element instead of its options).
const FINANCIAL_KEYS: &[&str] = &[
    "borderColors",
    "backgroundColors",
    "lineWidth",
    "armLength",
    "armLengthRatio",
];

/// The element option keys read from `options.elements.candlestick` / `.ohlc`.
const ELEMENT_KEYS: &[&str] = &["borderColors", "backgroundColors", "borderWidth"];

/// Each dataset's financial data, data label texts by time slot and the data index of the
/// datum at each slot (the datalabels plugin orders labels by it).
pub(super) struct FinancialTable(Vec<Option<FinancialEntry>>);

type FinancialEntry = (FinancialSeries, Vec<Option<String>>, Vec<usize>);

impl FinancialTable {
    /// The entry of dataset `index`, once.
    pub(super) fn take(&mut self, index: usize) -> Option<FinancialEntry> {
        self.0.get_mut(index).and_then(Option::take)
    }
}

/// The financial element kind a chart type names.
pub(super) fn kind_of(chart_type: Option<&str>) -> Option<FinancialKind> {
    match chart_type {
        Some("candlestick") => Some(FinancialKind::Candlestick),
        Some("ohlc") => Some(FinancialKind::Ohlc),
        _ => None,
    }
}

/// One datum read with parsing off.
struct Datum {
    /// The datalabels default formatter's text of the datum object.
    text: Option<String>,
    x: f64,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
}

/// Rewrites a `candlestick` / `ohlc` chart into a bar chart of floating `[l, h]` bars.
pub(super) fn rewrite(
    value: &mut Value,
    kind: FinancialKind,
    strict: bool,
    // The most dataset × timestamp slots the chart may build (every dataset gets a slot
    // per timestamp of the chart): the caller's `max_total_data_points`. The guard's own
    // limits apply to the result afterwards.
    max_grid_cells: usize,
) -> Result<FinancialTable, String> {
    let type_name = match kind {
        FinancialKind::Candlestick => "candlestick",
        FinancialKind::Ohlc => "ohlc",
    };
    let Some(root) = value.as_object_mut() else {
        return Err("chart spec must be an object".to_string());
    };
    root.insert("type".to_string(), Value::String("bar".to_string()));
    let options = object_entry(root, "options", "options")?;
    if options.get("indexAxis").and_then(Value::as_str) == Some("y") {
        return Err(format!(
            "{type_name} チャートは indexAxis: \"y\" に未対応です"
        ));
    }
    // The financial elements read `elements.candlestick` / `elements.ohlc`, never the
    // bar defaults this chart is drawn with.
    let element_scope = match options.remove("elements") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(mut elements)) => {
            // The other financial type's defaults are read by no element here.
            if let Some(other) = elements.remove(other_type(type_name)) {
                check_ignored_element_scope(
                    &other,
                    &format!("options.elements.{}", other_type(type_name)),
                    strict,
                )?;
            }
            let scope = match elements.remove(type_name) {
                None | Some(Value::Null) => Map::new(),
                Some(Value::Object(scope)) => scope,
                Some(_) if strict => {
                    return Err(format!("options.elements.{type_name} must be an object"));
                }
                Some(_) => Map::new(),
            };
            if strict {
                if let Some(key) = elements.keys().next() {
                    return Err(format!(
                        "options.elements.{key} is not supported for {type_name} charts"
                    ));
                }
                if let Some(key) = scope
                    .keys()
                    .find(|key| !ELEMENT_KEYS.contains(&key.as_str()))
                {
                    return Err(format!(
                        "options.elements.{type_name}.{key} is not supported"
                    ));
                }
            }
            scope
        }
        Some(_) if strict => return Err("options.elements must be an object".to_string()),
        Some(_) => Map::new(),
    };
    // The rest of the chart's option scopes the elements resolve through
    // (`datasetElementScopeKeys`): `datasets.<type>.elements.<type>`, `datasets.<type>`,
    // `elements.<type>` (above) and the options themselves.
    let (type_elements_scope, type_scope) = take_dataset_type_scope(options, type_name, strict)?;
    let mut root_scope = Map::new();
    for key in ELEMENT_KEYS {
        // A `null` stops resolution here too.
        if let Some(value) = options.get(*key) {
            root_scope.insert((*key).to_string(), value.clone());
        }
    }
    // Only the financial elements read these here.
    for key in ELEMENT_KEYS.iter().chain(FINANCIAL_KEYS) {
        options.remove(*key);
    }
    let option_scopes: Vec<(&Scope, String)> = vec![
        (
            &type_elements_scope,
            format!("options.datasets.{type_name}.elements.{type_name}"),
        ),
        (&type_scope, format!("options.datasets.{type_name}")),
        (&element_scope, format!("options.elements.{type_name}")),
        (&root_scope, "options".to_string()),
    ];
    // The plugin turns parsing off and the data are read here, so the bar parser must not
    // see the flag.
    take_parsing_flag(options, "options.parsing", type_name, strict)?;
    let x_bounds = apply_scale_overrides(options, type_name, strict)?;
    let x_suggested = match options
        .get("scales")
        .and_then(|scales| scales.get("x"))
        .and_then(Value::as_object)
    {
        Some(x) => super::time_scale_suggested_bounds(x, "options.scales.x", strict)?,
        None => (None, None),
    };
    let timeseries = options
        .get("scales")
        .and_then(|scales| scales.get("x"))
        .and_then(|x| x.get("type"))
        .and_then(Value::as_str)
        == Some("timeseries");

    let data = object_entry(root, "data", "data")?;
    if data.get("labels").is_some_and(|labels| !labels.is_null()) {
        if strict {
            return Err(format!(
                "data.labels is not supported for {type_name} charts (each datum carries x)"
            ));
        }
        data.remove("labels");
    }
    let datasets = match data.get_mut("datasets") {
        Some(Value::Array(datasets)) => datasets,
        Some(Value::Null) | None => return Ok(FinancialTable(Vec::new())),
        Some(_) => return Err("data.datasets must be an array".to_string()),
    };

    let mut series_data: Vec<Vec<Option<Datum>>> = Vec::with_capacity(datasets.len());
    let mut styles = Vec::with_capacity(datasets.len());
    let mut hidden = Vec::with_capacity(datasets.len());
    for (index, dataset) in datasets.iter_mut().enumerate() {
        let path = format!("data.datasets[{index}]");
        let Some(dataset) = dataset.as_object_mut() else {
            return Err(format!("{path} must be an object"));
        };
        match dataset.remove("type") {
            None | Some(Value::Null) => {}
            Some(Value::String(t)) if t == type_name => {}
            Some(other) => {
                return Err(format!(
                    "{path}.type: {type_name} チャートに別の種類の dataset ({other}) は混ぜられません"
                ));
            }
        }
        // The plugin's overrides name the `x` and `y` scales only; datasets on other scale
        // ids are not supported.
        for (key, id) in [("xAxisID", "x"), ("yAxisID", "y")] {
            match dataset.get(key) {
                None | Some(Value::Null) => {}
                Some(Value::String(name)) if name == id => {}
                Some(_) if strict => {
                    return Err(format!(
                        "{path}.{key}: {type_name} チャートは scale \"{id}\" のみ対応です"
                    ));
                }
                Some(_) => {
                    dataset.remove(key);
                }
            }
        }
        take_parsing_flag(dataset, &format!("{path}.parsing"), type_name, strict)?;
        series_data.push(read_data(dataset.get("data"), &path, strict)?);
        styles.push(read_style(dataset, &path, &option_scopes, kind, strict)?);
        hidden.push(dataset.get("hidden").is_some_and(super::json_truthy));
        if !strict
            && kind == FinancialKind::Ohlc
            && dataset
                .get("borderWidth")
                .is_some_and(|width| !width.is_null() && !width.is_number())
        {
            // Lenient mode reads an unusable width as unset; the bar parser would reject it.
            dataset.remove("borderWidth");
        }
        for key in FINANCIAL_KEYS {
            dataset.remove(*key);
        }
        // The legend box takes the element's resolved border width, element scope included.
        // (The OHLC controller's `defaults.datasets` bar percentages land under a key no
        // dataset reads, so OHLC bars keep the bar controller's sizes.)
        // An element-scope 0 stays 0 there: the legend skips a 0 px outline, while the
        // candles draw 1 px.
        // The legend reads the resolved value through `toPadding` (`+value || 0`): `null`,
        // `0` and text that is no number give no outline.
        if kind == FinancialKind::Candlestick {
            let nearest = std::iter::once(&*dataset)
                .chain(option_scopes.iter().map(|(scope, _)| *scope))
                .find_map(|scope| scope.get("borderWidth"));
            let width = match nearest {
                None => CANDLESTICK_BORDER_WIDTH,
                Some(value) => Some(js_number(value))
                    .filter(|w| w.is_finite())
                    .unwrap_or(0.0),
            };
            dataset.insert("borderWidth".to_string(), Value::from(width));
        }
    }

    // The time scale's table holds the visible datasets' timestamps (`getMatchingVisibleMetas`);
    // each bar sits at its own x.
    let mut xs: Vec<f64> = series_data
        .iter()
        .zip(&hidden)
        .filter(|(_, hidden)| !**hidden)
        .flat_map(|(data, _)| data.iter().flatten())
        .map(|datum| datum.x)
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    // `FinancialController.getMinMax` gives a visible dataset with fewer than two data the
    // range `0..1` on the time scale too. The timeseries table then runs from the lowest
    // to the highest end (`buildLookupTable` adds both ends and drops the timestamps past
    // them); a user bound replaces the end on its side. (A `time` scale snaps its data
    // ticks to real timestamps instead; only the value range is widened there.)
    // A hidden dataset takes no part (`getMatchingVisibleMetas`).
    let short: Vec<bool> = series_data
        .iter()
        .zip(&hidden)
        .map(|(data, hidden)| data.len() < 2 && !hidden)
        .collect();
    let mut placeholder_bounds = None;
    if timeseries && short.contains(&true) {
        let long = series_data
            .iter()
            .zip(&short)
            .zip(&hidden)
            .filter(|((_, short), hidden)| !**short && !**hidden)
            .flat_map(|((data, _), _)| data.iter().flatten())
            .map(|datum| datum.x)
            .filter(|x| x.is_finite());
        // `determineDataLimits` starts from the suggested bounds, each on its own side.
        let (low, high) = long.fold((0.0_f64, 1.0_f64), |(low, high), x| {
            (low.min(x), high.max(x))
        });
        let low = x_suggested
            .0
            .filter(|x| x.is_finite())
            .map_or(low, |x| low.min(x));
        let high = x_suggested
            .1
            .filter(|x| x.is_finite())
            .map_or(high, |x| high.max(x));
        let (mut low, mut high) = (x_bounds.0.unwrap_or(low), x_bounds.1.unwrap_or(high));
        // `Scale.getMinMax`: a user bound the data range crosses pulls the other end to it.
        // (With both bounds set it reads no data.)
        let one_bound = x_bounds.0.is_some() != x_bounds.1.is_some();
        if one_bound && x_bounds.1.is_some() && low > high {
            low = high;
        }
        if one_bound && x_bounds.0.is_some() && low > high {
            high = low;
        }
        // `TimeScale.determineDataLimits` keeps the scale at least 1 ms wide.
        let (low, high) = (low.min(high - 1.0), (low + 1.0).max(high));
        xs.retain(|&x| x >= low && x <= high);
        xs.insert(0, low);
        xs.push(high);
        xs.dedup();
        // The scale's own bounds move with them (both ends are on the table already).
        if x_bounds.0.is_some() || x_bounds.1.is_some() {
            placeholder_bounds = Some((low, high));
        }
    }
    // Every dataset gets a slot per timestamp, so bound the grid before building it.
    if datasets.len().saturating_mul(xs.len()) > max_grid_cells {
        return Err(format!(
            "{type_name}: {} datasets × {} timestamps exceed {max_grid_cells} data slots",
            datasets.len(),
            xs.len()
        ));
    }
    let position = |x: f64| xs.binary_search_by(|probe| probe.total_cmp(&x)).ok();

    let mut table = Vec::with_capacity(series_data.len());
    for (((dataset, data), (border, fill, border_width)), placeholder_range) in
        datasets.iter_mut().zip(series_data).zip(styles).zip(short)
    {
        let mut bars = vec![Value::Null; xs.len()];
        let mut open = vec![f64::NAN; xs.len()];
        let mut close = vec![f64::NAN; xs.len()];
        let mut outside_x_bounds = vec![false; xs.len()];
        // chartjs-plugin-datalabels formats the plugin's datum objects, not the bars.
        let mut texts = vec![None; xs.len()];
        let mut draw_order = vec![usize::MAX; xs.len()];
        for (data_index, datum) in data.into_iter().enumerate() {
            let Some(datum) = datum else {
                continue;
            };
            let Some(at) = position(datum.x) else {
                continue;
            };
            texts[at] = datum.text;
            draw_order[at] = data_index;
            bars[at] = Value::Array(vec![Value::from(datum.low), Value::from(datum.high)]);
            open[at] = datum.open;
            close[at] = datum.close;
            // `FinancialController.getMinMax` reads the value range from the data with
            // `min <= x < max` only.
            outside_x_bounds[at] = x_bounds.0.is_some_and(|min| datum.x < min)
                || x_bounds.1.is_some_and(|max| datum.x >= max);
        }
        if let Some(dataset) = dataset.as_object_mut() {
            dataset.insert("data".to_string(), Value::Array(bars));
        }
        table.push(Some((
            FinancialSeries {
                kind,
                open,
                close,
                outside_x_bounds,
                placeholder_range,
                border,
                fill,
                border_width,
            },
            texts,
            draw_order,
        )));
    }
    data_labels(root, &xs);
    if let Some((low, high)) = placeholder_bounds
        && let Some(x) = root
            .get_mut("options")
            .and_then(|options| options.get_mut("scales"))
            .and_then(|scales| scales.get_mut("x"))
            .and_then(Value::as_object_mut)
    {
        x.insert("min".to_string(), Value::from(low));
        x.insert("max".to_string(), Value::from(high));
    }
    Ok(FinancialTable(table))
}

/// Writes the timestamps as the bar chart's labels.
fn data_labels(root: &mut Map<String, Value>, xs: &[f64]) {
    if let Some(Value::Object(data)) = root.get_mut("data") {
        data.insert(
            "labels".to_string(),
            Value::Array(xs.iter().map(|&x| Value::from(x)).collect()),
        );
    }
}

/// One option scope: an options object.
type Scope = Map<String, Value>;

/// Takes the element options out of `options.datasets.<type>` and its
/// `elements.<type>`: `(datasets.<type>.elements.<type>, datasets.<type>)`. Other keys stay
/// where they are, for the bar chart's own handling of `options.datasets`.
fn take_dataset_type_scope(
    options: &mut Map<String, Value>,
    type_name: &str,
    strict: bool,
) -> Result<(Scope, Scope), String> {
    let path = format!("options.datasets.{type_name}");
    if options.get("datasets").is_some_and(Value::is_null) {
        options.remove("datasets");
    }
    let Some(datasets) = options.get_mut("datasets").and_then(Value::as_object_mut) else {
        return Ok((Map::new(), Map::new()));
    };
    // No dataset of the other financial type can be in this chart.
    let other = other_type(type_name);
    if let Some(other_scope) = datasets.remove(other) {
        check_ignored_type_scope(&other_scope, &format!("options.datasets.{other}"), strict)?;
        if datasets.is_empty() {
            options.remove("datasets");
            return Ok((Map::new(), Map::new()));
        }
    }
    let Some(datasets) = options.get_mut("datasets").and_then(Value::as_object_mut) else {
        return Ok((Map::new(), Map::new()));
    };
    let Some(scope) = datasets.get_mut(type_name) else {
        return Ok((Map::new(), Map::new()));
    };
    let Some(scope) = scope.as_object_mut() else {
        if strict && !scope.is_null() {
            return Err(format!("{path} must be an object"));
        }
        datasets.remove(type_name);
        if datasets.is_empty() {
            options.remove("datasets");
        }
        return Ok((Map::new(), Map::new()));
    };
    if scope.get("elements").is_some_and(Value::is_null) {
        scope.remove("elements");
    }
    let mut elements_scope = Map::new();
    if let Some(elements) = scope.get_mut("elements").and_then(Value::as_object_mut) {
        if let Some(other) = elements.remove(other_type(type_name)) {
            check_ignored_element_scope(
                &other,
                &format!("{path}.elements.{}", other_type(type_name)),
                strict,
            )?;
        }
        match elements.remove(type_name) {
            None | Some(Value::Null) => {}
            Some(Value::Object(inner)) => {
                if strict
                    && let Some(key) = inner
                        .keys()
                        .find(|key| !ELEMENT_KEYS.contains(&key.as_str()))
                {
                    return Err(format!(
                        "{path}.elements.{type_name}.{key} is not supported"
                    ));
                }
                elements_scope = inner;
            }
            Some(_) if strict => {
                return Err(format!("{path}.elements.{type_name} must be an object"));
            }
            Some(_) => {}
        }
        if elements.is_empty() {
            scope.remove("elements");
        }
    }
    let mut type_scope = Map::new();
    for key in ELEMENT_KEYS.iter().chain(FINANCIAL_KEYS) {
        if let Some(value) = scope.remove(*key) {
            type_scope.insert((*key).to_string(), value);
        }
    }
    if scope.is_empty() {
        datasets.remove(type_name);
    }
    if datasets.is_empty() {
        options.remove("datasets");
    }
    Ok((elements_scope, type_scope))
}

/// The other financial chart type, whose option scopes no element of this chart reads.
fn other_type(type_name: &str) -> &'static str {
    if type_name == "candlestick" {
        "ohlc"
    } else {
        "candlestick"
    }
}

/// Checks the keys of an `elements.<type>` scope that this chart does not read.
fn check_ignored_element_scope(value: &Value, path: &str, strict: bool) -> Result<(), String> {
    if !strict {
        return Ok(());
    }
    match value {
        Value::Null => Ok(()),
        Value::Object(scope) => match scope
            .keys()
            .find(|key| !ELEMENT_KEYS.contains(&key.as_str()))
        {
            Some(key) => Err(format!("{path}.{key} is not supported")),
            None => Ok(()),
        },
        _ => Err(format!("{path} must be an object")),
    }
}

/// Checks the keys of a `datasets.<type>` scope that this chart does not read.
fn check_ignored_type_scope(value: &Value, path: &str, strict: bool) -> Result<(), String> {
    if !strict {
        return Ok(());
    }
    let scope = match value {
        Value::Null => return Ok(()),
        Value::Object(scope) => scope,
        _ => return Err(format!("{path} must be an object")),
    };
    for (key, value) in scope {
        if key == "elements" {
            match value {
                Value::Null => {}
                Value::Object(elements) => {
                    for (name, value) in elements {
                        if !matches!(name.as_str(), "candlestick" | "ohlc") {
                            return Err(format!("{path}.elements.{name} is not supported"));
                        }
                        check_ignored_element_scope(
                            value,
                            &format!("{path}.elements.{name}"),
                            strict,
                        )?;
                    }
                }
                _ => return Err(format!("{path}.elements must be an object")),
            }
        } else if !ELEMENT_KEYS.contains(&key.as_str()) && !FINANCIAL_KEYS.contains(&key.as_str()) {
            return Err(format!("{path}.{key} is not supported"));
        }
    }
    Ok(())
}

/// Removes a `parsing` option. `false` is what the plugin sets itself; other values would
/// read the data through keys, which the plugin's data do not use.
fn take_parsing_flag(
    object: &mut Map<String, Value>,
    path: &str,
    type_name: &str,
    strict: bool,
) -> Result<(), String> {
    match object.remove("parsing") {
        None | Some(Value::Null | Value::Bool(false)) => Ok(()),
        Some(_) if strict => Err(format!(
            "{path}: {type_name} チャートは parsing: false のみ対応です"
        )),
        Some(_) => Ok(()),
    }
}

/// The object at `key`, inserted when missing.
fn object_entry<'a>(
    parent: &'a mut Map<String, Value>,
    key: &str,
    path: &str,
) -> Result<&'a mut Map<String, Value>, String> {
    let entry = parent
        .entry(key.to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if entry.is_null() {
        *entry = Value::Object(Map::new());
    }
    entry
        .as_object_mut()
        .ok_or_else(|| format!("{path} must be an object"))
}

/// `FinancialController.overrides.scales`, under the options the spec sets itself: a
/// `timeseries` x scale with offset bars and data ticks, and a linear y scale (the bar
/// controller's `beginAtZero` does not apply).
/// Returns the x scale's `min` / `max` in epoch milliseconds, read by the time scale
/// (`TimeScale.parse`: dates, `time.parser`, `time.round`).
fn apply_scale_overrides(
    options: &mut Map<String, Value>,
    type_name: &str,
    strict: bool,
) -> Result<(Option<f64>, Option<f64>), String> {
    let scales = object_entry(options, "scales", "options.scales")?;
    // The plugin's overrides name the `x` and `y` scales only; other scales are not
    // supported (a dataset would land on the first of them).
    let others: Vec<String> = scales
        .keys()
        .filter(|id| !matches!(id.as_str(), "x" | "y"))
        .cloned()
        .collect();
    if strict && let Some(id) = others.first() {
        return Err(format!(
            "options.scales.{id}: {type_name} チャートは scale x / y のみ対応です"
        ));
    }
    for id in others {
        scales.remove(&id);
    }
    let x_stacked_false = scales
        .get("x")
        .and_then(|x| x.get("stacked"))
        .is_some_and(|stacked| *stacked == Value::Bool(false));
    // `FinancialController.getMinMax` replaces stacking, which is not supported here.
    for axis in ["x", "y"] {
        if let Some(scale) = scales.get_mut(axis).and_then(Value::as_object_mut)
            && let Some(stacked) = scale.remove("stacked")
            && strict
            && !matches!(stacked, Value::Null | Value::Bool(false))
        {
            return Err(format!(
                "options.scales.{axis}.stacked is not supported for {type_name} charts"
            ));
        }
    }
    // An explicit `x.stacked: false` still counts a slot per dataset in `_getStacks`
    // (datasets naming one stack id then share the first one's slot).
    if let Some(x) = x_stacked_false
        .then(|| scales.get_mut("x"))
        .flatten()
        .and_then(Value::as_object_mut)
    {
        x.insert("stacked".to_string(), Value::Bool(false));
    }
    // Dataset `stack` ids still group bars into slots (`_getStacks`), but must not stack
    // the values: an explicit unstacked y scale keeps the bar path from stacking them.
    object_entry(scales, "y", "options.scales.y")?
        .insert("stacked".to_string(), Value::Bool(false));
    let x = object_entry(scales, "x", "options.scales.x")?;
    match x.get("type").and_then(Value::as_str) {
        None => {
            x.insert("type".to_string(), Value::from("timeseries"));
        }
        Some("time" | "timeseries") => {}
        Some(other) => {
            return Err(format!(
                "options.scales.x.type: {type_name} チャートの x 軸は time / timeseries のみ対応です ({other})"
            ));
        }
    }
    x.entry("offset").or_insert(Value::Bool(true));
    // The plugin's chart types carry no `grid.offset`, unlike the bar type the chart becomes.
    object_entry(x, "grid", "options.scales.x.grid")?
        .entry("offset")
        .or_insert(Value::Bool(false));
    // `TimeScale.parse` still reads and rounds the scale's own bounds with parsing off.
    // They are kept as epoch milliseconds, so the axis and the value range below
    // (`FinancialController.getMinMax`) use the same numbers once `time.round` is gone.
    // `round: false` is Chart.js's default (no rounding); read it as unset.
    if let Some(time) = x.get_mut("time").and_then(Value::as_object_mut)
        && time.get("round") == Some(&Value::Bool(false))
    {
        time.remove("round");
    }
    let bounds = super::time_scale_bounds(x, "options.scales.x", strict)?;
    for (key, bound) in [("min", bounds.0), ("max", bounds.1)] {
        if let Some(millis) = bound {
            x.insert(key.to_string(), Value::from(millis));
        }
    }
    // With parsing off the data keep their timestamps; `time.round` would round them.
    if let Some(time) = x.get_mut("time").and_then(Value::as_object_mut) {
        time.remove("round");
    }
    let ticks = object_entry(x, "ticks", "options.scales.x.ticks")?;
    ticks.entry("source").or_insert_with(|| Value::from("data"));
    ticks.entry("maxRotation").or_insert_with(|| Value::from(0));
    ticks.entry("autoSkip").or_insert(Value::Bool(true));
    ticks
        .entry("autoSkipPadding")
        .or_insert_with(|| Value::from(75));
    let major = object_entry(ticks, "major", "options.scales.x.ticks.major")?;
    major.entry("enabled").or_insert(Value::Bool(true));

    let y = object_entry(scales, "y", "options.scales.y")?;
    y.entry("type").or_insert_with(|| Value::from("linear"));
    y.entry("beginAtZero").or_insert(Value::Bool(false));
    Ok(bounds)
}

/// A dataset's data as the plugin reads it with parsing off. `None` entries draw nothing.
fn read_data(data: Option<&Value>, path: &str, strict: bool) -> Result<Vec<Option<Datum>>, String> {
    let items = match data {
        Some(Value::Array(items)) => items,
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(_) => return Err(format!("{path}.data must be an array")),
    };
    items
        .iter()
        .enumerate()
        .map(|(position, item)| {
            let item_path = format!("{path}.data[{position}]");
            let Some(object) = item.as_object() else {
                if strict {
                    return Err(format!(
                        "{item_path}: {{x, o, h, l, c}} のオブジェクトを指定してください"
                    ));
                }
                return Ok(None);
            };
            let number = |key: &str| object.get(key).and_then(Value::as_f64);
            match (
                number("x"),
                number("o"),
                number("h"),
                number("l"),
                number("c"),
            ) {
                (Some(x), Some(open), Some(high), Some(low), Some(close)) => Ok(Some(Datum {
                    text: super::chartjs_parsing::datum_label_text(item),
                    // -0 is the same timestamp as 0 (`total_cmp` would tell them apart).
                    x: x + 0.0,
                    open,
                    high,
                    low,
                    close,
                })),
                _ if strict => Err(format!(
                    "{item_path}: x (epoch ミリ秒) と o / h / l / c は数値で指定してください"
                )),
                _ => Ok(None),
            }
        })
        .collect()
}

/// JavaScript's `Number(value)` for the values a JSON option can hold (an array or object is
/// read as `NaN`).
fn js_number(value: &Value) -> f64 {
    match value {
        Value::Null => 0.0,
        Value::Bool(flag) => f64::from(u8::from(*flag)),
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Value::String(text) => {
            let text = text.trim();
            match text {
                "" => 0.0,
                "Infinity" | "+Infinity" => f64::INFINITY,
                "-Infinity" => f64::NEG_INFINITY,
                // Rust also reads `inf` / `nan` spellings JavaScript does not.
                _ if text
                    .chars()
                    .any(|c| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E')) =>
                {
                    f64::NAN
                }
                _ => text.parse().unwrap_or(f64::NAN),
            }
        }
        Value::Array(_) | Value::Object(_) => f64::NAN,
    }
}

/// A dataset's financial colors and candlestick border width.
fn read_style(
    dataset: &Map<String, Value>,
    path: &str,
    option_scopes: &[(&Scope, String)],
    kind: FinancialKind,
    strict: bool,
) -> Result<(FinancialColors, FinancialColors, f64), String> {
    // The dataset, then the chart's option scopes, nearest first, each with its path.
    let scopes: Vec<(&Map<String, Value>, &str)> = std::iter::once((dataset, path))
        .chain(
            option_scopes
                .iter()
                .map(|(scope, path)| (*scope, path.as_str())),
        )
        .collect();
    // The nearest scope that sets `key`, with the path of the value. The Chart.js resolver
    // passes over `undefined` only: a `null` stops it, and the element then draws its
    // global defaults.
    let option = |key: &str| -> (Option<&Value>, String) {
        scopes
            .iter()
            .find_map(|(scope, path)| {
                scope
                    .get(key)
                    .map(|value| (Some(value), format!("{path}.{key}")))
            })
            .unwrap_or((None, String::new()))
    };
    // Chart.js resolves the members of an object option scope by scope: the objects set
    // from the nearest scope down sit over one another, then over the defaults. (A scope
    // that sets something else is passed over.)
    let layered = |key: &str, defaults: FinancialColors| -> Result<FinancialColors, String> {
        match option(key) {
            (Some(value), _) if value.is_object() => {
                let mut colors = defaults;
                for (scope, path) in scopes.iter().rev() {
                    if let Some(value) = scope.get(key).filter(|value| value.is_object()) {
                        colors =
                            directional(Some(value), colors, &format!("{path}.{key}"), strict)?;
                    }
                }
                Ok(colors)
            }
            (value, source) => directional(value, defaults, &source, strict),
        }
    };
    let (border_colors, border_source) = option("borderColors");
    let border = match border_colors {
        // The candlestick element spreads one color over every direction; the OHLC element
        // reads `.up` / `.down` of the string and falls back to its defaults.
        Some(Value::String(text)) if kind == FinancialKind::Candlestick => {
            let color = color(text, &border_source, strict)?;
            color.map_or(DEFAULT_BORDER, |color| FinancialColors {
                up: color,
                down: color,
                unchanged: color,
            })
        }
        _ => layered("borderColors", DEFAULT_BORDER)?,
    };
    let fill = layered("backgroundColors", DEFAULT_FILL)?;
    // The candlestick element reads an unchanged body's fill from itself, never the options.
    let fill = FinancialColors {
        unchanged: DEFAULT_FILL.unchanged,
        ..fill
    };
    let (width, width_source) = option("borderWidth");
    let border_width = match width {
        None | Some(Value::Null) => CANDLESTICK_BORDER_WIDTH,
        Some(value) if strict && value.as_f64().is_none_or(|w| !w.is_finite() || w < 0.0) => {
            return Err(format!("{width_source} must be a number"));
        }
        // `ctx.lineWidth = value` converts the value to a number and ignores anything but
        // a positive finite one (`0` too), so the lines stay 1 px wide.
        Some(value) => Some(js_number(value))
            .filter(|w| w.is_finite() && *w > 0.0)
            .unwrap_or(CANDLESTICK_BORDER_WIDTH),
    };
    Ok((border, fill, border_width))
}

/// `{up, down, unchanged}` colors over `defaults`. Anything but an object keeps the defaults.
fn directional(
    value: Option<&Value>,
    defaults: FinancialColors,
    path: &str,
    strict: bool,
) -> Result<FinancialColors, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(defaults);
    };
    let Some(object) = value.as_object() else {
        // The elements read `.up` / `.down` / `.unchanged` off a string too, finding none.
        if strict && !value.is_string() {
            return Err(format!(
                "{path} must be an object of up / down / unchanged colors"
            ));
        }
        return Ok(defaults);
    };
    if strict
        && let Some(key) = object
            .keys()
            .find(|key| !matches!(key.as_str(), "up" | "down" | "unchanged"))
    {
        return Err(format!("{path}.{key} is not a financial color key"));
    }
    let pick = |key: &str, fallback: Color| -> Result<Color, String> {
        match object.get(key) {
            None | Some(Value::Null) => Ok(fallback),
            Some(Value::String(text)) => {
                Ok(color(text, &format!("{path}.{key}"), strict)?.unwrap_or(fallback))
            }
            Some(_) if strict => Err(format!("{path}.{key} must be a color string")),
            Some(_) => Ok(fallback),
        }
    };
    Ok(FinancialColors {
        up: pick("up", defaults.up)?,
        down: pick("down", defaults.down)?,
        unchanged: pick("unchanged", defaults.unchanged)?,
    })
}

fn color(text: &str, path: &str, strict: bool) -> Result<Option<Color>, String> {
    match parse_color(text) {
        Some(color) => Ok(Some(color)),
        None if strict => Err(format!("{path}: unknown color {text:?}")),
        None => Ok(None),
    }
}
