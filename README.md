# fulgur-chart

[![CI](https://github.com/fulgur-rs/fulgur-chart/actions/workflows/ci.yml/badge.svg)](https://github.com/fulgur-rs/fulgur-chart/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/fulgur-rs/fulgur-chart/graph/badge.svg)](https://codecov.io/gh/fulgur-rs/fulgur-chart)
[![crates.io: fulgur-chart](https://img.shields.io/crates/v/fulgur-chart.svg?label=fulgur-chart)](https://crates.io/crates/fulgur-chart)
[![crates.io: fulgur-chart-cli](https://img.shields.io/crates/v/fulgur-chart-cli.svg?label=fulgur-chart-cli)](https://crates.io/crates/fulgur-chart-cli)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

A CLI that generates static SVG / PNG charts from a chart.js v4–compatible JSON spec
(a side project of [Fulgur](https://github.com/fulgur-rs)).

<p align="center">
  <img src="https://raw.githubusercontent.com/fulgur-rs/fulgur-chart/main/docs/images/bar.svg" width="32%" alt="Bar chart">
  <img src="https://raw.githubusercontent.com/fulgur-rs/fulgur-chart/main/docs/images/line.svg" width="32%" alt="Line chart">
  <img src="https://raw.githubusercontent.com/fulgur-rs/fulgur-chart/main/docs/images/pie.svg" width="32%" alt="Pie chart">
</p>

## Why

Generates deterministic charts — byte-identical output for the same input — without
a browser or JavaScript. Combined with Fulgur, the resulting SVG can be embedded as
a vector graphic in a PDF. Re-generating reports in CI produces no diff, making it
easy to keep figures under version control.

## Installation

### npx (ゼロインストール)

```sh
npx @fulgur-rs/chart-cli render chart.json -o chart.svg
```

Node.js 18+ が必要。`npm install` 時（または `npx` 初回呼び出し時）に
対応プラットフォームのバイナリが optionalDependencies として自動選択される。  
`@fulgur-rs/chart-cli` が npm に未公開の場合は、下記の Cargo を使用してください。

### Cargo

```sh
cargo install fulgur-chart-cli
```

インストール後は `fulgur-chart` コマンドが使えるようになる。

### ソースからビルド (開発向け)

```sh
cargo install --path crates/fulgur-chart-cli
```

## Usage

Prepare a minimal chart.js spec (`chart.json`):

```json
{
  "type": "bar",
  "data": {
    "labels": ["Jan", "Feb", "Mar"],
    "datasets": [
      { "label": "Revenue (k$)", "data": [120, 200, 150], "backgroundColor": "#36a2eb" }
    ]
  },
  "options": {
    "plugins": { "title": { "display": true, "text": "Monthly Revenue" } }
  }
}
```

Generate SVG / PNG:

```sh
# SVG (default)
fulgur-chart render chart.json -o chart.svg

# PNG (--scale sets the resolution multiplier; 2 doubles the pixel dimensions)
fulgur-chart render chart.json -o chart.png --format png --scale 2
```

Use `-` for stdin / stdout piping:

```sh
cat chart.json | fulgur-chart render - -o - > chart.svg
```

Key options:

- `--format svg|png` — Output format. Inferred from the output extension (`.png` → png; otherwise / stdout → svg) when omitted.
- `--width <px>` / `--height <px>` — Override the whole image size. For Chart.js specs this is the size of the chart's container (default 800 × 450): as in a responsive Chart.js chart, the canvas keeps `options.aspectRatio` inside it (see below), so a bar chart in 800 × 450 is 800 × 400 and a pie is 450 × 450. Set `options.maintainAspectRatio: false` to fill the whole size. Vega-Lite specs follow Vega-Lite: their `width` / `height` size the view (plot area), 300px for a continuous scale or 20px per category for a discrete one, and the image grows around it for axes, legends and titles.
- `--scale <factor>` — PNG resolution multiplier (default 1.0).
- `--font <path>` — Replace the font used for measurement, SVG, and PNG (default: bundled Noto Sans JP).
- `--out-dir <dir>` — Output directory for batch generation (see below).
- `--dsl chartjs|vegalite` — Input DSL. Auto-detected when omitted: a top-level `mark` key selects Vega-Lite; a top-level `type` key selects chart.js.
- `--strict` — Treat unknown / unsupported keys as errors (ignored by default, except Vega-Lite definitions that would change the drawn data, which are always errors).
- `--data-root <dir>` — Directory that Vega-Lite `data.url` files are loaded from (default: the spec's directory; see [Data from local files](#data-from-local-files)).

```sh
# Override dimensions and detect unknown keys with --strict
fulgur-chart render chart.json -o chart.svg --width 1024 --height 576 --strict
```

### Batch generation

Render multiple specs at once (useful for generating report figures in CI).
Each input `X.json` is written to `<out-dir>/X.<ext>` (output is byte-identical per file).

```sh
fulgur-chart render specs/*.json --out-dir out/            # each → out/<name>.svg
fulgur-chart render specs/*.json --out-dir out/ --format png
```

### Other subcommands

```sh
# Print the JSON Schema for an input DSL (useful for validation tooling)
fulgur-chart schema --dsl chartjs
fulgur-chart schema --dsl vegalite

# Inspect the semantic model (IR + layout) for a spec — pretty JSON
fulgur-chart inspect chart.json
```

### Output size

`inspect` reports the outer size of the rendered chart, including axes, legends and
titles, as `meta.width` / `meta.height`:

```sh
fulgur-chart inspect chart.json | jq '{width: .meta.width, height: .meta.height}'
```

This can differ from `width` / `height` in the spec: for some Vega-Lite charts those
describe the plot area only. Pass the same `--font`, `--width` and `--height` as for
`render`. The size is the one at `--scale 1`, and the SVG root element carries the same
values rounded to two decimals.

When embedding the Rust crate, use `render::chart_size_with_limits` or
`render::chart_size_with_font_and_limits` to get the size without rendering, and
`ChartSize::pixel_dimensions(scale)` for the PNG/WebP pixel size.

## Supported chart types

- Bar chart (vertical / horizontal; horizontal via `options.indexAxis: "y"`)
- Stacked bar chart (`stacked: true` on the index axis: `scales.x` for vertical, `scales.y` for horizontal)
- Line chart (vertical / horizontal; horizontal via `options.indexAxis: "y"`)
- Area chart (`datasets[].fill: true` on a line dataset)
- Pie chart
- Doughnut chart
- Scatter plot (`{x, y}` point data)
- Bubble chart (`{x, y, r}` point data)
- Radar chart
- Mixed chart (per-dataset `type`, e.g. bar + line)
- Progress bar chart (QuickChart-style; horizontal fill bar with centered percentage)
- Matrix chart / heatmap (`{x, y, v}` point data; cells shaded by interpolating between two colors)
- Box plot chart (`type: "boxplot"`, chartjs-chart-boxplot: each `data` entry is an array of samples; quartiles, 1.5 IQR whiskers, outliers and the mean are computed from them)
- Violin charts (`type: "violin"` / `"horizontalViolin"`; each category contains a raw sample array, for example `[[2, 3, 4, 8], [1, 2, 5]]`)
- Gauge chart (QuickChart-style; semicircle with colored zones, needle, value label)
- Radial gauge chart (QuickChart-style; full circle fill-to-value with center value text)

## Supported chart.js subset

Supports a data-only, static subset:

- `type` — `bar` / `line` / `pie` / `doughnut` / `scatter` / `bubble` / `radar` / `matrix` / `treemap` / `boxplot` / `violin` / `horizontalViolin` / `progress` / `gauge` / `radialGauge` / `wordCloud` / `sankey` (QuickChart's `progressBar` is also accepted as an alias for `progress`)
- `data.labels`
- `data.datasets[]` — `label` / `data` (numeric array; `{x,y}` / `{x,y,r}` for scatter/bubble; `{x,y,v}` for matrix; nested `[min,q1,median,q3,max]` arrays for boxplot; nested raw sample arrays such as `[[2,3,4],[1,2,5]]` for violin). Temporal axes also accept ISO date strings and epoch milliseconds in index labels, value arrays, and scatter/bubble coordinates. Other dataset options include `backgroundColor` / `borderColor` / `borderWidth` / `fill` / `tension` / `pointRadius` / `type` (per-dataset type for mixed charts).
- For `progress` (alias `progressBar`), `datasets[0].data` holds each bar's value; an optional second dataset's `data` overrides the per-bar max (default 100). The percentage label is shown by default and can be hidden with `options.plugins.datalabels.display: false`.
- For `gauge`, `datasets[0].data` holds cumulative zone thresholds, `value` is the needle value, and `backgroundColor` is the per-zone colors (`minValue` sets the lower bound). Configure with `options.needle` / `options.valueLabel`. The value label falls back to the rounded value (JS `valueLabel.formatter` is not executed).
- For `radialGauge`, `datasets[0].data` holds a single value drawn as a fill-to-value arc on a track ring. Configure with `options.domain` / `options.trackColor` / `options.centerPercentage` / `options.roundedCorners` / `options.centerArea` (`displayText` / `fontSize`). The center value text falls back to the rounded value (JS `centerArea.text` is not executed).
- For `treemap`, `datasets[0].tree` (or `data`, its chartjs-chart-treemap 5 name) holds the hierarchical data: either a flat numeric array, or an array of objects with `key` (the numeric property to sum — **required** for object trees) and `groups` (grouping property names, outermost first) defining the nesting levels. Layout and defaults follow chartjs-chart-treemap 5: one `backgroundColor` / `borderColor` (by default the first palette color, as Chart.js's colors plugin sets it), `borderWidth` (0), `spacing` (0.5), group `captions` (`display`, `color`; shown) and leaf `labels` (`display`, `color`; hidden). The dataset `label` shows in the legend (`options.plugins.legend`); `options.plugins.title` and `options.theme` apply.
- For `wordCloud`, `data.labels` holds the words and `datasets[0].data` holds the corresponding font sizes (numeric). Words are placed like chartjs-chart-wordcloud places them (d3-cloud); `datasets[0].randomRotationSeed` picks another arrangement. `datasets[0].color` (string or string array) sets per-word fill colors. Configure rotation with `options.elements.word` (`minRotation` / `maxRotation` / `rotationSteps` / `padding`). Up to 500 words are rendered.
- For `sankey`, `datasets[0].data` holds the flow links as `{from, to, flow}` objects (node names are derived from `from` / `to`). Ribbon color is set by `colorMode`: `gradient` (default) blends `colorFrom` → `colorTo` along each link, while `from` / `to` paint a single solid color. Node columns are laid out left-to-right; tune with `nodeWidth` / `nodePadding`, `modeX` (column placement) and `size` (node height basis). Override per-node values with `labels` (display text), `priority` (vertical ordering) and `column` (forced column index). `options.plugins.title` and `options.theme` apply.
- `options.indexAxis`
- `options.elements` (`point` / `line` / `bar` / `arc`) and the root `options.backgroundColor` / `options.borderColor`: defaults for the options a dataset leaves unset, resolved like Chart.js (dataset, then `elements`, then the root). Any color there turns off the automatic palette, as Chart.js's Colors plugin does. Bar, line, scatter, bubble, radar, pie, doughnut and polarArea charts.
- `options.plugins.colors` (`enabled`, `forceOverride`; `false` turns it off): Chart.js's Colors plugin. It colors the datasets only when nothing sets a color; one palette counter runs across the datasets, so a pie's second ring continues where the first stopped, polar area slices are half transparent, and with the plugin off (or standing down) every unset color is `rgba(0,0,0,0.1)`. `forceOverride` replaces the dataset colors (arc borders keep theirs).
- The root `options.color` colors the legend labels and legend title that leave `color` unset, as in Chart.js (ticks, titles and datalabels keep their own default colors). The root `options.font` is accepted and, as in Chart.js 4, changes no text. Bar, line, scatter, bubble, radar, pie, doughnut, polarArea and matrix charts.
- `options.aspectRatio` / `options.maintainAspectRatio` (default `true`): the canvas sizing of a responsive Chart.js chart (`getMaximumSize`). The chart's `width` / `height` (or `--width` / `--height`) are its container; the canvas is as wide as the container and `width / aspectRatio` high, and where the container is lower than that, it takes the container height and the matching width. `aspectRatio: 0` keeps no ratio and fills the container, as in Chart.js. `aspectRatio` defaults to 1 for pie, doughnut, polarArea, radar and the gauges, and 2 for every other chart. `maintainAspectRatio: false` fills the container. Every chart type. The chart server keeps the requested size, since QuickChart renders non-responsive charts.
- `matrix` charts follow chartjs-chart-matrix when `options.scales.x` / `y` name a `type` (`category`, `linear`, `time`, ...) or positions are numbers: each datum is a rectangle of `width` × `height` px with `anchorX` / `anchorY`, `backgroundColor`, `borderColor`, `borderWidth` and `borderRadius`, also read from `options.elements.matrix`. With text positions and no scale type, where the plugin draws nothing, the texts become the rows and columns of a heat map shaded by `v`.
- `options.layout.padding` (a number, or `top` / `right` / `bottom` / `left` with `x` / `y` fallbacks): space kept free around the whole chart, titles and legend included, as in Chart.js. On a canvas the chart shrinks by the padding; in plot-area sizing the image grows instead. Bar, line, scatter, bubble, radar, pie, doughnut, polarArea and matrix charts.
- `options.scales.r` on radar and polarArea charts lays out like the Chart.js radial linear scale: the tick labels on their translucent backdrops, the category labels (`pointLabels`) placed around the scale, grid rings (polygons, or circles with `grid.circular`), and angle lines. Accepted: `min` / `max` / `suggestedMin` / `suggestedMax` / `beginAtZero` (radar starts at the data, polarArea at zero, as in Chart.js), `display`, `reverse`, `startAngle`, `angleLines` (`display` / `color` / `lineWidth`), `grid` (`display` / `color` / `lineWidth` / `circular`), `pointLabels` (`display` / `color` / `font` / `padding` / `centerPointLabels` / `backdropColor` / `backdropPadding`), and `ticks` (`display` / `stepSize` / `count` / `maxTicksLimit` / `precision` / `format` / `color` / `font` / `showLabelBackdrop` / `backdropColor` / `backdropPadding`).
- `options.plugins.title` / `options.plugins.legend` (`position`: top/bottom/left/right; `legend` does not apply to `gauge` / `radialGauge`)
- Chart.js charts lay out `options.plugins.legend` like the Chart.js legend box: 40 × font-size boxes outlined like the dataset (bar 0, line 3, pie and doughnut white 2px by default), 10px padding, rows that wrap at the canvas width, and columns for left / right legends, which share half the canvas width with the y scales. `maxWidth` / `maxHeight` cut the box (a top or bottom legend keeps the full width, a left or right one the full height, as in Chart.js) and clip what no longer fits. `fullSize` (default `true`) spans the canvas, title included, instead of the chart area. `rtl` runs the entries right to left; `textDirection` is accepted and changes nothing. `labels.textAlign` (`left` / `center` / `right`) and `labels.pointStyleWidth` are supported; point styles keep their shapes (an ellipse for `pointStyleWidth` is not drawn yet).
- `options.plugins.datalabels` (`display` — renders a value label at each data point)
- Line charts retain every valid point and the default markers (`pointRadius: 3`), including dense datasets. As in Chart.js 4.5.1, straight, solid lines simplify their drawing paths without changing the point data; dashed, stepped, and curved lines keep their full paths. `inspect` reports point geometry even with `pointRadius: 0`.
- `options.plugins.decimation` is accepted but has no effect on the supported line input: Chart.js requires a linear/time x axis and `parsing: false`, while this subset accepts parsed labels/value arrays, not the internal `{x,y}` line format. The `sparkline` extension retains automatic data decimation.
- `options.scales` (`stacked` — read from the index axis, matching chart.js; `suggestedMin` / `suggestedMax` and a subset of other options). Cartesian line, bar, mixed, scatter, and bubble charts accept `type: "time"` or `"timeseries"` independently on x/y. Temporal axes use UTC; `time.unit`, `minUnit`, `parser` (a bounded strftime subset), `round`, and per-unit `displayFormats` are supported.
- `options.theme` (extension; see below)

Dynamic JavaScript features (`callback` / `animation` / `interaction` / plugin scripts)
are not supported. **Unknown keys are silently ignored by default**; use `--strict` to
detect them as errors. Vega-Lite definitions that would change the drawn data if they were
dropped (unsupported `transform` steps, data-driven channels without support) are
errors in both modes.

## Themes (`options.theme`)

chart.js v4 default colors and styles are used as a baseline. `options.theme` overrides
the appearance (this is an extension key not present in chart.js itself; omit it to use
the defaults).

- `palette` — Array of color strings for automatic dataset / slice coloring
- `gridColor` / `textColor` — Grid line color / text color
- `backgroundColor` — Canvas background (transparent by default)
- `fontSize` — Base font size for labels (px)

Colors accept `#rgb` / `#rrggbb` / `rgb()` / `rgba()` / `hsl()` / `hsla()` / CSS color names.

## Vega-Lite input (`--dsl vegalite`)

Vega-Lite support is the `vegalite` Cargo feature, **off by default**; without it, Vega-Lite input
returns an error. Turn it on with `cargo install fulgur-chart-cli --features vegalite`, or
`features = ["vegalite"]` on the `fulgur-chart` dependency. The prebuilt packages (npm CLI, Node.js,
WebAssembly, Ruby) and the chart-server image are built without it, and so is the Python binding by
default; build them from source with the feature to use Vega-Lite.

With the feature, in addition to chart.js specs, a minimal Vega-Lite subset is accepted as input:

```sh
# Explicit
fulgur-chart render chart.vl.json -o chart.svg --dsl vegalite

# Auto-detected (top-level "mark" key selects Vega-Lite)
fulgur-chart render chart.vl.json -o chart.svg
```

Supported subset: `mark` (`bar` / `line` / `area` / `trail` / `point` → scatter / `circle` → scatter /
`square` → square scatter / `arc` → pie / `rect` → heatmap / `text` / `tick` / `image` / `geoshape` / `rule` / `errorbar` / `errorband`),
inline `data.values` (or a [local JSON file](#data-from-local-files) in the CLI), and `encoding` fields `x` / `y` / `color` / `theta` / `shape` / `size` / `opacity` / `url` / `text`;
`point`, `circle` and `square` take their size, opacity, stroke width and angle from the data (see
[Looks from the data](#looks-from-the-data)), while `trail` uses quantitative `size`
for a variable line width (1–4 px by default, 2 px when omitted, see [Width of trails](#width-of-trails)). `area` stacks by default when `color` is present
(`encoding.y.stack: null` to disable), matching Vega-Lite, and takes the same stacks as bars. `bar` places categories at band centers and
also stacks color series by default (`encoding.y.stack`: `"zero"` / `true`); `null` / `false` overlays the series in
the same band and `"normalize"` stacks each band's shares of its absolute total. `"center"` lines up the middles of the stacks (not with
bars side by side yet).
`mark.orient` (`"horizontal"` / `"vertical"`) sets the bar orientation; without it, a quantitative `x` with a
nominal/ordinal `y` draws horizontal bars. Horizontal bars read the stack from `encoding.x.stack`. `xOffset` (or `yOffset` for horizontal bars) draws grouped
bars; its field must match `color.field` when both are set, and without `color` all groups share one color. Geoshape accepts Feature arrays and
single Feature/FeatureCollection values directly; ordinary records put a GeoJSON Geometry,
Feature, or FeatureCollection in `encoding.shape.field`. It supports all 16 Vega-Lite v6
projections with automatic fitting, and other marks can stand on the same map (see [Maps](#maps)).
TopoJSON is not supported for geoshape.
Maps need the optional `geo` Cargo feature (`cargo install fulgur-chart-cli --features geo`,
or `features = ["geo"]` on the `fulgur-chart` dependency); without it, specs with maps return an error. The Tableau10 color
palette is applied automatically to categorical Vega-Lite encodings without a [color scale](#color-scales). Input is converted to a
shared intermediate representation, so output determinism and Fulgur integration are identical
to chart.js input.

### Missing values

`null` and missing fields follow Vega-Lite's default `invalid` mode:

- On a quantitative or temporal channel, `bar`, `point`, `text` and the other non-path marks leave
  the record out. `line`, `area` and `trail` break at a missing y or size, and keep its x on the axis.
- On a nominal or ordinal channel, the value is drawn as the category `null` (or `undefined` when the
  field is missing), sorted first.
- Series may cover different x values: a line or trail passes over an x its series has no record for,
  and a stacked area counts it as 0.
- `mark.invalid` (also in `config.mark` or `config.<mark>`) accepts `"filter"` (not on a stacked area) and the modes that
  draw the same as the default. `"show"` and `null` put the missing values of points, circles and squares
  in a single view at zero, when the axis is linear and starts there. When the data has missing values,
  the others return an error, as does `config.scale.invalid`.
- Numbers written as text (`"0.14"`, as in data read from a CSV file) are numbers for a field that only
  quantitative channels read, if all its texts are numbers. A field that an expression, a sort or a
  nominal channel reads as well stays text, which the marks report.

### Encoding aggregates

Channels can aggregate the inline records with `encoding.<channel>.aggregate`, as in Vega-Lite:
records are grouped by every non-aggregated field channel (first-seen order), and the aggregated
value is drawn in place of the field.

- **Channels:** `y` on `bar` / `line` / `area` / `trail` (`x` on a horizontal bar, whose `y` is the
  category, and on lines and trails whose `y` is no measure), `y2` / `x2`, `color`, `fill`, `opacity` and `fillOpacity` on `bar`, `x`, `y`, `x2`, `y2` and `color` on `rule`, `size` on `trail`, `x`, `y`, `color` and the [channels of numbers](#looks-from-the-data) on `point` / `circle` / `square`, `color` on `rect`, and `theta` on `arc`. `aggregate` on any
  other channel of these marks is an error. Records are grouped only by channels the mark draws
  separately (`x` / `color` / `xOffset` / `detail` for bar, or `y` / `color` / `yOffset` / `detail` for a horizontal bar, and a value or an
  end without an `aggregate`;
  `x` / `color` for line and area, and `size` as well for trail;
  `x` / `y` / `color` and the channels of numbers for point marks; the slice category for arc). Any other field channel,
  such as an arc's unused `x`, is rejected instead of being summed.
- **Operators:** `count` (no `field` needed), `valid`, `missing`, `distinct`, `sum`, `mean` /
  `average`, `median`, `q1`, `q3` (R-7 quantiles, as in Vega), `min`, `max`, `variance`,
  `variancep`, `stdev`, `stdevp`, `stderr`, `product`, `ci0` / `ci1` (95% bootstrap interval of
  the mean, with a fixed seed so renders are reproducible where Vega's are random), and
  `{"argmin": field}` / `{"argmax": field}` (the channel field of the first record with the
  smallest / largest `field`). `values` and `exponential` / `exponentialb` return an error.
- **Values:** numeric operators ignore `null` and missing values and reject non-numeric values. An
  operator with no valid value in a group (for example `mean` or `sum` of only `null`s) leaves the
  group out, or breaks a line or area there; `count` still counts the records.
- The aggregated field is named like Vega-Lite (`mean_amount`, `argmax_w_amount`, `__count`); a channel `type`, when
  given, must be `quantitative`. Aggregates also work in `layer` / `concat` views after inheritance.

```json
"encoding": {
  "x": {"field": "region", "type": "nominal"},
  "y": {"field": "amount", "type": "quantitative", "aggregate": "mean"}
}
```

See the [aggregate example](examples/specs/vegalite-aggregate.json). With `bin` on both axes, a
`rect` whose `color` is `{"aggregate": "count"}` is a two-dimensional histogram.

### Transforms

The `transform` array of a view, a layer or a concat supports `filter`, `calculate`, `aggregate`,
`joinaggregate`, `window`, `bin`, `timeUnit`, `stack`, `fold`, `flatten`, `pivot`, `impute`,
`lookup`, `density`, `quantile`, `regression` and `loess`:

```json
{
  "transform": [
    {"filter": {"field": "date", "timeUnit": "year", "range": [2010, 2012]}},
    {"calculate": "datum.price * datum.quantity", "as": "sales"},
    {"filter": "datum.sales > 100 && isValid(datum.region)"},
    {"aggregate": [{"op": "sum", "field": "sales", "as": "total"}], "groupby": ["region"]},
    {"window": [{"op": "rank", "as": "rank"}], "sort": [{"field": "total", "order": "descending"}]}
  ]
}
```

A filter is a [Vega expression](https://vega.github.io/vega/docs/expressions/), a field
predicate (`equal`, `lt`, `lte`, `gt`, `gte`, `range`, `oneOf`, `valid`, with an optional
`timeUnit`), or `and` / `or` / `not` of these. Expressions follow Vega's semantics with UTC as
the local time zone. They support the JavaScript operators except `instanceof`, the constants,
and most math, date, string, array, type and formatting functions. Regular expressions,
parameters, scale, color and data functions, `now()`, `random()` and text that `Date.parse`
cannot read are errors, and so is every function that is not implemented. So are NaN,
infinite and invalid date results in categories, text marks and most aggregates. The transforms of
one chart may allocate 512 MiB in total. A `sample` that would pick records at random, `extent`,
a `lookup` in a selection, in named data or in URL data, and a `timeUnit` with a `step`, with weeks
or with a `binned` unit are errors too. So is a `lookup` in the same values as a view that converts
a field it uses, such as text dates: Vega-Lite then looks up in the converted values.

A few results differ from Vega-Lite on purpose. A `bin` always runs in the order it is written in;
Vega-Lite may run it before a transform that makes new records, such as `aggregate`, `impute` or
`density`, and lose its result. `density` and `regression` without an `extent` read numbers in text
as numbers, where Vega joins them as text. Groups without a value to compute from give no records.
`data.format.parse: null` turns off the implicit field conversions in all views
below the data, while Vega-Lite 6.5.0 resumes them two levels down. See the
[filter and calculate example](examples/specs/vegalite-transform.json), the
[table example](examples/specs/vegalite-transform-table.json), and the
[lookup and density example](examples/specs/vegalite-density.json).

### Data sources

Besides `data.values`, the data of a view can be

- the name of one of the top-level `datasets` (`"data": {"name": "sales"}`),
- numbers that are counted out (`"data": {"sequence": {"start": 0, "stop": 10, "step": 0.5, "as": "x"}}`).

Values that are not objects, as in `"values": [3, 1, 2]`, are records with the field `data`.
`data.format.parse` tells how to read a field: `"number"`, `"string"`, `"boolean"`, `"date"`, or a
[d3 time format](https://d3js.org/d3-time-format#locale_format) such as `"date:'%d.%m.%Y'"` or
`"utc:'%d.%m.%Y'"`, which are both read as UTC. Views that read one of the `datasets` have to agree
on it. The directives `%U`, `%V`, `%W`, `%c`, `%x` and `%X`
are not supported there.

### Data from local files

The CLI loads `data.url` from local JSON files, in `render` and `inspect`:

```json
{
  "mark": "bar",
  "data": { "url": "data/sales.json", "format": { "property": "rows" } },
  "encoding": {
    "x": { "field": "month", "type": "nominal" },
    "y": { "field": "sales", "type": "quantitative" }
  }
}
```

- Relative URLs start at the spec's directory, and only regular files below that directory are read,
  after `..` and symlinks are followed. `--data-root <dir>` uses another directory instead, and is
  required for `data.url` in a spec from stdin.
- The file must hold an array of row objects. `format.property` selects one inside the document
  (`a.b` for nested keys). `geoshape` also accepts one GeoJSON object.
- CSV, TSV, TopoJSON, `format.parse` and remote URLs are errors.
- One file may have up to 32 MiB. All files of a spec together may have up to 64 MiB, 1,000,000 rows
  and 2,000,000 JSON values, counted once for every view that uses them.

A spec can draw the content of any JSON file below that directory. Before rendering a spec you do not
trust, make sure the directory holds nothing private, or point `--data-root` at one that does not.
A Jsonnet spec can also read regular files below its own directory with `import` and `importstr`, and
`--data-root` does not limit those, so keep an untrusted one in a directory that holds nothing private.

The language bindings and the server do not load `data.url`, and the published JSON Schema does not
describe it for every mark. In Rust, `frontend::vegalite::data` lists the URLs of a spec and checks and
inserts data that you load yourself.

### Layer and concat composition

`layer`, `hconcat`, and `vconcat` can combine nested views while keeping the order of marks in
the input. Layer nodes inherit inline `data.values` and `encoding` by channel; child data replaces
the inherited rows, and a child channel replaces only that channel's inherited mapping. Concat
nodes inherit data but cannot declare a shared encoding.

Layers share positional and non-positional scales and guides by default. Concat views use
independent `x` and `y` scales and axes by default, with shared color/size scales and legends.
`resolve` can select supported shared or independent scale, axis, and legend behavior; incompatible
shared domains and unsupported resolution combinations return path-qualified errors. As in
Vega-Lite, nested compositions do not inherit a `resolve`, and a concatenation has no `width` or
`height` to pass on. `arc` can be used
in concat views, but cannot share a Cartesian layer frame; `geoshape` can share a layer
with other marks (see [Maps](#maps)). Composition uses the same Scene renderer
in native and WASM builds. SVG keeps image references; PNG and WebP report the existing image-mark
unsupported error if any composed view contains an image.

The image grows around the views as for a single view. A concatenation lines the views up by their plot
areas and puts `spacing` (20) between everything drawn for one view and the next. With `--width` or
`--height` the views are scaled until the whole image has that size; a size that leaves a concatenation
no room for its views is an error.

`concat` places its views in a grid of `columns` (all views in one row when left out), and `repeat`
draws one view for each field of a list: `["a", "b"]` in such a grid, `{"row": [...], "column": [...]}`
in rows and columns, or `{"layer": [...]}` on top of each other. `{"repeat": "repeat"}` (or `"row"`,
`"column"`, `"layer"`) stands for the field name in the `field` and `sort.field` of the repeated
view; a name that is not repeated is an error. `align`, `center`, `bounds` and `spacing` work as in
Vega-Lite, with `row` and `column` values too, and `config.concat` sets the default `spacing` and
`columns`.

`facet` draws the same unit or layered view for each part of the data. `{"field": "team"}` puts the parts
one after the other in a grid of `columns`, `{"row": {...}, "column": {...}}` in rows and columns, where
a pair without data stays empty; the `row`, `column` and `facet` channels of a unit view do the same.
A definition takes `field`, `type`, `bin`, `timeUnit`, `title`, `sort` (a direction, the values in
order, or a field with an `op`) and `header`. The views share their scales and axes unless `resolve`
makes them independent. `header`, `config.header`, `headerRow`, `headerColumn` and `headerFacet` set the
texts, formats, sides and looks of titles and labels (a `title` can be an array of lines), and `config.facet` the default `spacing` and
`columns`. Transforms that read several records read those of one part, which is an error for a facet by
`bin` or `timeUnit`. A facet of a facet, concatenation or `repeat`, and `data` in the `spec` of a facet,
are errors, and so are several facets in one spec that hold more than 1,000,000 JSON values of data together.

Examples: [bar and line layer](examples/specs/vegalite-layer.json),
[nested concat with an inner layer](examples/specs/vegalite-nested-concat.json),
[repeated histograms](examples/specs/vegalite-repeat.json), and
[rows and columns with averages](examples/specs/vegalite-facet.json).

### Text marks

Text marks accept inline `data.values` and either `encoding.text.field`, `encoding.text.value`, or a
constant `mark.text`. Numbers show up to twelve digits unless `encoding.text.format` says otherwise.
`encoding.text` can also aggregate, such as `{"aggregate": "sum", "field": "v"}`. They render as standalone charts and as leaves in
Cartesian `layer` views. `encoding.color` accepts a nominal field or constant value; `encoding.size`
and `encoding.opacity` accept quantitative fields or constant values. Quantitative size fields map
font size to 8–40 px and opacity fields map to 0.3–0.8. Mark properties include `font`, `fontSize`,
`fontWeight`, `fontStyle`, `align`, `baseline`, `angle`, `dx` and `dy` (which turn with the text), and
`xOffset` and `yOffset` (which do not). All of these but `font` also take an expression over the record,
such as `{"expr": "datum.v < 0 ? 'right' : 'left'"}`.

`text`, `point`, `circle` and `square` marks need neither `x` nor `y`. Without a channel they stand at
`mark.x` or `mark.y`, else in the middle of the view, and `{"value": ...}` puts them at a number of
pixels from the left or the top, or at `"width"` or `"height"`. They stack only if `stack` is `"zero"`,
`true` or `"normalize"`: each mark then stands at the end of its part, or at `bandPosition` between
the start (0) and the end (1), so `0.5` puts a label in the middle of a segment of a stacked bar.
`detail` divides their aggregates and stacks.

Raster output uses the supplied font face for text marks. An explicit `mark.font` must match that
font's family; the bundled Noto Sans JP font also accepts `sans-serif`. Incompatible families
return an error instead of being silently ignored. SVG output retains the requested CSS family.
Titles, axes and legends are always drawn with the supplied face in raster output.

Native and WASM use the same Scene for SVG and PNG output.
See the [text mark example](examples/specs/vegalite_text.json).

### Tick marks

`tick` accepts inline `data.values` and draws one short rectangle per record. Use `orient: "horizontal"`
or `"vertical"`, and encode at least one of `x` or `y` as quantitative, temporal, nominal, or ordinal;
an omitted position is centered in the plot, and `{"value": ...}` is a number of pixels from the left or
the top, or `"width"` or `"height"`. Mark and encoding color, size, and opacity are supported.
Quantitative size fields map to the tick size range, and opacity fields map to 0.3–0.8 by default.
The length is 3/4 of the oriented discrete step unless `size` is given, whatever `config.tick.bandSize`
says, as in Vega-Lite. Along a `timeUnit` or `bin` a tick is as long as the unit or the bin, and it stands
in the middle of them. Sizes from a field on bins, and sizes along bins that the data lists
(`bin: "binned"`), are errors. `thickness` defaults to 1 px. Each position, `color`, `size` and `opacity` may
`aggregate`; the other fields and `detail` then tell the ticks apart, and the ticks are opaque by default.
Unsupported channels are rejected. Tick marks use the shared Scene in native and WASM
rendering. See the [tick mark example](examples/specs/vegalite-tick.json).

### Color scales

`encoding.color.scale` sets the colors of a field:

- `scheme`: a [color scheme of Vega](https://vega.github.io/vega/docs/schemes/), or `{"name",
  "count", "extent"}`; `range`: a list of CSS colors, or the name of a member of `config.range`.
  A field of numbers blends them (`interpolate`: `"hcl"`, the default for listed colors, or `"rgb"`).
- `domain` for numbers: `[first, last]` or `[first, middle, last]`, with `domainMin`, `domainMax`,
  `domainMid` (which makes the default colors diverge), `zero` and `clamp`.
- `domain` for other fields: the list of values, in the order of the legend. Values that are left out
  are not painted, as in Vega-Lite. On a nominal field, the list orders stacks and grouped bars too.
- `reverse` turns the colors around, and `"scale": null` takes the values as colors.

`type` sorts a field of numbers into classes that have one color each:

- `quantize`: classes of one length between the ends of the `domain`.
- `quantile`: classes with as many records each, out of the data or the numbers in `domain`.
- `threshold`: classes that begin at the numbers in `domain`.

`scheme` gives the first two five colors, or its `count`, and `range` lists the color of each class.
Their legend is a bar of blocks with the numbers between them.

`encoding.color.bin` gives each bin of a field of numbers one color, with the options of `x.bin` and
`maxbins` 6 by default. Its scale takes `scheme`, `range` and `reverse`; a `range` that is too short
starts over, as in Vega-Lite. Views with different bins cannot share the scale.

With a `type` of `"ordinal"` or `"nominal"`, the bins that hold a record are categories, as in
Vega-Lite: they take the colors of such a scale and the legend names them (`0 – 10`), with `null` for
missing numbers. An `extent` has to hold every number, and `scale.domain`, an array as `sort`,
`legend.values`, `legend.format`, and areas, box plots and error bars are errors for now. Views that
share such a scale need the same field, sort and bins.

`config.range` sets the colors of scales without a `scheme` or `range`: `category` for nominal fields,
`ordinal`, `ramp` for numbers and dates, `heatmap` for those of `rect` and `geoshape` marks, and
`diverging` with a `domainMid`. Each is a list of CSS colors or `{"scheme", "count", "extent"}`. Its
`symbol` lists the symbols of `shape` fields.

Views that share a color scale share these settings. The default colors are those of the first view.
`unionWith` is an error for now.

### Sorting discrete scales

Like Vega-Lite, discrete `x`, `y`, and `color` domains are sorted ascending by default (numbers
numerically, everything else by label). `encoding.<channel>.sort` accepts `"ascending"`,
`"descending"`, `null` (data order), an array of values (unlisted values follow in data order),
a channel name such as `"-y"` or `{"encoding": "y", "order": "descending"}`, and
`{"field", "op", "order"}` with `count`, `valid`, `distinct`, `sum`, `mean`, `median`, `min`, or
`max`. The default `op` is `sum` on bars and areas, which stack even without `color`, unless `stack` is disabled, the field splits the stacks or an `aggregate` has no field to stack by, and `min` otherwise. A scale with both `x` and `x2` (or `y` and `y2`) fields only sorts by `count`, `min` and `max`. Sorting applies to
every mark except `geoshape` and `image` (a temporal axis can only be turned around: strict mode
rejects any other `sort` on it for bars, and every `sort` for lines, areas and trails). In `layer` /
`concat`, a shared scale sorts the categories of all its views once: a `sort` that every view agrees
on is kept, `null` leaves the order to the other views, and conflicting sorts fall back to
ascending. There are two exceptions. When the views read different tables, a sort by a field is kept
only if its `op` is `count`, `min` or `max`. A view with the default order or `null` reads the rows
its mark draws, so one that aggregates, stacks or drops invalid values has a table of its own. When they read one table, a single sort whose `op` is
not `min` (such as `mean`) wins over sorts that use `min` (such as `"descending"`). Each channel
is its own scale, so two channels on one field sort independently. Grouped bars place sub-bands
in color order, so their `xOffset` / `yOffset` sort must match `color.sort`.

### Binning

`encoding.x.bin` / `encoding.y.bin` bins a quantitative field with Vega's bin algorithm:
`true` (at most 10 bins), or `{"maxbins", "step", "steps", "minstep", "base", "divide",
"extent", "nice"}`. With an aggregate on the other axis, a bar becomes a histogram:
`{"x": {"field": "v", "bin": true}, "y": {"aggregate": "count"}}`. Each bin is drawn from the zero
baseline with a 1px gap (`binSpacing`), the bin axis spans the bins exactly with ticks on bin
boundaries, and its default title is `v (binned)`. Data that is already binned uses
`"bin": "binned"` with `x2` / `y2` on the bin end, or `{"binned": true, "step": 5}` for a tick at
every bin of that size. Records without a value are left out. `anchor`
and binning other channels than these and `color` (`size`, ...) are not supported yet. See the
[histogram example](examples/specs/vegalite-histogram.json).

### Position scales

`encoding.<x|y>.scale` sets the scale of a position channel, in single views and inside layered or
concatenated ones. What it takes depends on the type of the channel:

- **Quantitative**: `domain: [first, last]` (a larger first value turns the axis around),
  `domainMin`, `domainMax`, `zero`, `nice` (a boolean or a tick count), `padding` in pixels,
  `reverse`, `clamp`, and `type`: `linear`, `log` (with `base`), `pow` (with `exponent`), `sqrt`
  or `symlog` (with `constant`). As in Vega-Lite, an explicit `domain` turns the default `nice`
  off and, unless it contains zero, the default `zero` too. A `log` scale needs data and a domain
  on one side of zero, and bars and areas on it need `stack: null`; with both a `domain` and
  `clamp: true` it takes any data.
- **Temporal**: the same without `zero`. Dates are strings, milliseconds or
  `{"year": 2024, "month": "jan"}` objects, and with a single `timeUnit` also values of it
  (`"domain": [2018, 2024]` for `year`). `nice` also takes an interval (`"month"`,
  `{"interval": "week", "step": 2}`) and `type` is `time` or `utc`, both of which are read in UTC.
- **Nominal and ordinal**: `domain` (every category in its order, also those without data),
  `type` (`band` or `point`), `padding`, `paddingInner`, `paddingOuter`, `align`, `round` and
  `reverse`.

All of them take `range`, the two ends of the scale in pixels from the left or the top of the view
(`[50, 250]`), or `rangeMin` and `rangeMax`, which each move one end: the start of the axis, which is
the bottom for numbers and dates on `y`, and its other end. Axis lines, ticks and grid lines follow the range, and the
image grows around one that leaves the view. As in Vega-Lite, `rangeMin` and `rangeMax` have no
effect next to a `range`, nor on categories in a view that is sized by steps. `scale: null` on a
quantitative channel takes its values as pixels from the left or the top and draws no axis. Bars and
areas need a stack for it on `y`. With `autosize: "fit"`, a range has to end inside the fitted view.

Views that share a scale merge these properties one by one: the first view that sets one wins, and
the scale covers every explicit `domain`.

Marks are drawn outside of a `domain` that is narrower than the data, and the image grows around
them. `clamp: true` on the scale moves them to the ends of the domain. `clip: true` on the mark
cuts them at the edges of the view. Interval selections with `bind: "scales"`, which make a chart
pan and zoom, clip the marks of their scales too. Their `value` is the first domain in a single
view and in its layers; as in Vega-Lite, concatenated and faceted views do not start with it.

Other scale types and properties, `scale: null` on other types, and a `domain` that leaves out categories of the
data are rejected for now. A field without a `type` takes it from the type of its scale.

Examples: [a fixed domain](examples/specs/vegalite-scale.json),
[a log scale](examples/specs/vegalite-scale-log.json),
[defaults for every axis](examples/specs/vegalite-axis-config.json),
[labels from expressions and formats](examples/specs/vegalite-axis-labels.json),
[conditional axes](examples/specs/vegalite-conditional-axis.json),
[bands](examples/specs/vegalite-scale-band.json),
[dates](examples/specs/vegalite-scale-time.json) and
[two panels by their ranges](examples/specs/vegalite-scale-range.json).

### Axes

Axes follow Vega's default look: 10px black labels, bold 11px titles, gray axis lines and 5px tick
marks on both sides, and light grid lines on continuous, unbinned axes only
(`"grid": true` adds them to the others). The x labels of nominal and ordinal fields
without a time unit read bottom to top, up to 180px.

Continuous axes ask for one tick per 40px. Numbers have thousands separators and as many decimals as
the tick step needs (`2,500`, `0.50`), and percents on the axis of `stack: "normalize"`. Where the
labels of a continuous or time-unit x axis would overlap, every other one is hidden while its tick
and grid line stay. The first and last labels of a continuous x axis stay inside it.

An axis title is the `title` of its channel (`null` or `""` for none), or by default names the field
as Vega-Lite does: `price`, `Mean of price`, `Count of Records`, `price (binned)`,
`date (year-month)`, or `start, end` for a ranged channel. Layers that share an axis join their
titles (`actual, forecast`). `config.countTitle` replaces `Count of Records`, and
`config.fieldTitle` changes how axes, legends and facets name fields: `"verbal"` (the default),
`"functional"` (`MEAN(price)`), or `"plain"` (`price`). An independent axis of a later layer is drawn right of or above the
view, with further ones outside it.

`encoding.<x|y>.axis` works on every mark with position axes, in single views and inside layered or
concatenated ones. `null` removes the axis. An object takes:

- the title: `title` (`null` removes it), `titleAlign`, `titleAnchor`, `titleAngle`,
  `titleBaseline`, `titleColor`, `titleFont`, `titleFontSize`, `titleFontStyle`,
  `titleFontWeight`, `titleLimit`, `titleOpacity`, `titlePadding`, `titleX`, `titleY`
- the labels: `labels`, `labelAlign`, `labelAngle`, `labelBaseline`, `labelBound`, `labelColor`,
  `labelFlush`, `labelFlushOffset`, `labelFont`, `labelFontSize`, `labelFontStyle`,
  `labelFontWeight`, `labelLimit`, `labelOffset`, `labelOpacity`, `labelOverlap`, `labelPadding`,
  `labelSeparation`, `format`, `formatType`, `labelExpr`
- the ticks: `ticks`, `tickBand`, `tickColor`, `tickCount`, `tickDash`, `tickMinStep`,
  `tickOffset`, `tickOpacity`, `tickSize`, `tickWidth`, `bandPosition`, `values`
- the lines: `domain`, `grid`, and their `...Color`, `...Dash`, `...Opacity` and `...Width`
- the place: `orient`, `offset`, `position`, `minExtent`, `maxExtent`, `zindex`

Formats are d3-format specifiers (`",.2f"`, `".0%"`, `"~s"`, `"$,d"`, ...) rendered as d3-format 3
does with its default en-US locale, including the `−` minus sign. Dates take d3-time-format
specifiers in UTC (`"%b %d, %Y"`), or an object with one for each unit (`{"year": "'%y"}`), and
without a `format` those of their `timeUnit`. `formatType: "time"` reads numbers as dates. On a
quantitative axis a number format needs a linear scale.

`labelExpr` is a [Vega expression](https://vega.github.io/vega/docs/expressions/) for the text of a
label. It has `datum.value`, `datum.label` and `datum.index` (from 0 to 1 along the ticks), and the
same functions as `filter`. An array writes several lines. A label whose expression fails on a tick
that is no value of the data keeps its default text. `tickCount` is a number or, on a time
scale, an interval (`"month"`, `{"interval": "day", "step": 5}`). An interval that needs more than
1,000 ticks gives way to the default ticks.

The look of the grid lines (`gridColor`, `gridDash`, `gridOpacity`, `gridWidth`), of the tick marks
(also `tickSize`) and of the labels (`labelColor`, `labelFont...`, `labelAlign`, `labelBaseline`,
`labelOffset`, `labelOpacity`, `labelPadding`) can depend on the tick:
`"gridColor": {"condition": {"test": "datum.value === 0", "value": "black"}, "value": "#ddd"}`. The
first of several conditions that holds decides. A `test` is an expression like `labelExpr`, or a
predicate on one of its fields (`{"field": "value", "timeUnit": "month", "equal": 1}`). `null` draws
no line or text. As in Vega, a conditional `labelOpacity` has no effect on an axis that thins out its
labels.

Layers that share an axis merge these properties one by one, and the first layer that sets one wins.

`config.axis` sets the defaults of these properties for all axes, except `format`, `formatType`,
`labelExpr` and `values`. `axisX` and `axisY`, then `axisBottom`, `axisTop`, `axisLeft` and `axisRight`, then
`axisDiscrete`, `axisBand`, `axisPoint`, `axisQuantitative` and `axisTemporal`, and last those of
one channel (`axisXBand`, `axisYQuantitative`, ...) each override the ones before. As in Vega-Lite,
a condition is only used from `axisX` or `axisY` if they set the property, not from a side.
`disable: true` leaves out the axes. A `title` in `axis`, `axisX`, `axisY` or a side only removes the titles, even
if it is a text, as in Vega-Lite. Only the `config` of the whole spec counts, not one inside a view.

`config.numberFormat` is the [d3 format](https://d3js.org/d3-format) of numbers on axes, legends,
texts and facet headers that have no `format` of their own, and `config.normalizedNumberFormat` that
of the axis of `stack: "normalize"` (`.0%` by default). `config.timeFormat` is the format of dates
without a time unit in texts and facet headers. It does not change axes, as in Vega-Lite, and not yet
the dates of legends. Strict mode rejects an unusable format, and lenient mode only where something
is written in it.

`config.scale` sets the defaults of scales: `bandPaddingInner` and `bandPaddingOuter`,
`barBandPaddingInner`, `tickBandPaddingInner` and `rectBandPaddingInner` for one kind of mark,
`bandWithNestedOffsetPaddingInner` and `bandWithNestedOffsetPaddingOuter` for groups of an offset
channel, `pointPadding`, `continuousPadding`, `zero`, `xReverse`, `clamp`, and `round` on discrete
scales. `clamp` also counts for the scales of sizes, opacities, and angles. The ranges of scales of
numbers start from `minOpacity` and `maxOpacity`, `minSize` and `maxSize` (point, circle, and square
marks), and `minStrokeWidth` and `maxStrokeWidth` (also the widths of trails); on text and tick marks
a changed range is an error. The rest has no effect yet and is rejected in strict mode, except
`invalid`.
`sort: "descending"` on a quantitative or temporal `x` or `y` reverses the scale, except for box
plots, error bars, and error bands, which reject it.

### Titles, padding, background, and description

Every unit (single-view) mark takes a top-level `title`, `padding`, `background`, and
`description`, as in Vega-Lite. `title` is a string, an array of lines, or an object with `text`, `subtitle`, `anchor`
(`start`, `middle`, `end`), `orient` (`top`, `bottom`, `left`, `right`), `color`, `font`, `fontSize`,
`fontStyle`, `fontWeight`, `subtitleColor`, `subtitleFont`, `subtitleFontSize`, `subtitleFontStyle`,
`subtitleFontWeight`, `offset`, and `subtitlePadding`. Titles use Vega's defaults: a 13px bold black title and a 12px black subtitle,
anchored in the middle of the view, `offset` 4 and `subtitlePadding` 3. A title longer than the
chart widens the image. `padding` (or `config.padding`) is the space around everything drawn, 5 px
by default: a number, or an object with `left`, `top`, `right`, and `bottom` (0 when left out).
`background` fills the whole canvas,
and `description` is accepted and not drawn. `frame` puts the title along the view (`"group"`) or along
everything drawn, axes and legends included (`"bounds"`). By default it is the view for a title in the
middle, and everything for one at the `start` or `end`. Other title properties (`dx`, `limit`,
...) are rejected for now.

Layered and concatenated views take the same titles on every node, and `padding` and `background` at the
top level. The title of a concatenation spans everything drawn below it and starts at its left edge by
default. A layer shows one title: its own, or else the first one among its views.

A view without a `width` or `height` takes the sizes in `config.view`: `continuousWidth` /
`continuousHeight` (300), `discreteWidth` / `discreteHeight` (pixels or `{"step": n}`), and `step` (20).
They also apply to every view of a layered or concatenated spec.

Every unit view and layer with an `x` or `y` channel has a 1px `#ddd` outline, as in Vega; pies and maps have
none. `config.view` changes it, and `view` on a unit view or a layer does so for one view, pies included:
`stroke` (`null` for none), `strokeWidth`, `strokeOpacity`, `strokeDash`, `strokeDashOffset`, `strokeCap`,
`strokeJoin`, `strokeMiterLimit`, `fill` and `fillOpacity` for the background, `opacity`, and `cornerRadius`.
`clip: true` cuts off everything outside the view, its axes and titles included. `view.style` is `"cell"` for
the look of `config.view` or `"view"` for none; strict mode rejects other styles. Expressions are rejected.

Unit views and layers also take `autosize` (or `config.autosize`): `"pad"` (default) grows the image around the
view, `"fit"`, `"fit-x"` and `"fit-y"` shrink the view into the given size, and `"none"` makes no room
for axes, legends, and titles. `contains: "padding"` counts the padding as part of the size. A `width`
or `height` of `"container"` has no page element to measure, so it is the default continuous size with
the padding included, as in Vega without a container. Concatenations accept `autosize` but always grow
around their views, and a `"container"` view inside a layer or concatenation has just that default size.

### Mark styles

Mark definitions take Vega-Lite's style properties, including inside layers and concatenated
views. `bar`, `area`, and `trail` take `color`, `fill`, `opacity`, and `fillOpacity`. `line` takes
`color`, `stroke`, `opacity`, `strokeOpacity`, and `strokeWidth`, `fill` and `fillOpacity` for the shape that
it encloses. `point`, `circle`, and `square`
take all of these, `size` (square pixels), `angle` (degrees) and `filled` (`filled: false` moves `color` to the outline; an explicit `fill` still draws). `fill` and `stroke` win over `color`, opacities multiply, and a
`color` encoding field wins over `mark.color` but not over `mark.fill` (or `mark.stroke` on lines, hollow symbols and rules). The same channels also take a constant
`{"value": ...}` in `encoding`, which wins over the mark property of the same name as in Vega-Lite
(a `fill` of the mark, or the `stroke` of lines, still wins over an encoding `color`, and an encoding `fill` (filled
marks) or `stroke` (lines and hollow symbols) value drops a `color` field). `fill: null` on filled marks and
`stroke: null` on lines and hollow symbols draw nothing there. `tooltip` is accepted and
ignored. A `line` also takes `xOffset` and `yOffset`, which move it but not its points. The `color` or `fill` of a
`bar`, `area` or `trail` can be a linear gradient, whose ends go from 0 to 1 over each shape:
`{"gradient": "linear", "x1": 1, "y1": 1, "x2": 1, "y2": 0, "stops": [{"offset": 0, "color": "white"}, ...]}`.
Radial gradients, and gradients on binned or ranged bars, are not supported yet. `line` on areas and `point` on lines and areas draw a line or
points over the path; an object holds their own properties, such as `"line": {"color": "darkgreen"}`,
but not yet over stacked areas. Ignored
too are the channels `tooltip`, `href`, `description` and `key`, except in strict mode, but on
`errorbar`, `errorband` and `boxplot` a field that would split the groups of the mark is an error. Other
mark properties (`shape`, `strokeDash` on bars, ...) are rejected in strict mode for
now.

`config.mark` holds defaults for all marks, `config.bar`, `config.line`, ... for those of a type, and
`config.style` looks by name, which marks take with `"style": "name"` or a list of names; every mark also has
the style named as its type. The mark's own properties win, then styles (the last one first), then the type,
then `config.mark`. As in Vega-Lite, some of `config.mark` never counts, because the marks have defaults of
their own: `color` on texts and rules, `size` on all marks, `strokeWidth` and `shape` on points, circles and
squares, and `font` on texts. Offsets only count on the mark. The symbols of a legend take
`strokeWidth`, `strokeDash`, `strokeOpacity` and `fillOpacity` from `config`, but `opacity` from the mark.
A default that a mark cannot draw is ignored, which strict mode rejects, and so are the defaults of `bar`,
`rule`, ... for the parts of box plots, error bars and error bands and for the points and lines over lines
and areas. Only the `config` of the whole spec counts, not one inside a view. See the
[example](examples/specs/vegalite-mark-config.json).

`point`, `circle`, `square` and `text` marks take `x` and `y` without a `type` for categories if the field
holds text. Bars with a measure on one axis and nothing on the other share a single band.

Bars, ranged or not, and ranged rects also take:

- `size` (bars, in pixels), and `width` (of vertical marks) or `height` (of horizontal ones): pixels, or
  `{"band": 0.7}` as a share of the band. `binSpacing` is the gap between the bars of bins
  (an error on bars over time units for now).
- `cornerRadius`, `cornerRadiusTopLeft`, `cornerRadiusTopRight`, `cornerRadiusBottomRight`,
  `cornerRadiusBottomLeft`, and on bars `cornerRadiusEnd` for the end that shows the value. A stack
  is rounded as a whole.
- `stroke`, `strokeWidth` and `strokeOpacity` for an outline, which each record has on its own.
- `filled: false`, on bars and on rects with `x2` or `y2`: the outline takes the color, and the inside stays
  empty without a `fill`. The outline can read a `stroke` field then. Gradients, a `fill` or `fillOpacity`
  that reads the data, and a `condition` of the color on rounded stacks are errors beside it.
- `xOffset`, `yOffset`, `x2Offset` and `y2Offset`, which move the ends of the mark in pixels.

`encoding` takes constants (`{"value": ...}`) for `size`, `stroke`, `strokeWidth` and `strokeOpacity`
of these marks, too.

A bar with `y2` (or `x2`) and numbers or times on its other axis stands across them, 5 px wide unless
`size` or `width` is given. Over bins, with an aggregate on that axis or with the matching `orient` it
runs along that axis from zero instead.

### Constants and nested fields

`{"datum": 300}` puts a `rule`, `text`, `tick`, `point`, `circle` or `square` at a value of the scale, and
`"color": {"datum": "Average"}` (or a `fill`, `stroke`, `xOffset` or `yOffset`) gives a view a place on
the scale it shares with others: layered bars with different offsets stand side by side. Numbers are
quantitative and other constants nominal unless `type` says otherwise; an offset has to be nominal text.
A field such as `"record.low"` or `"values[0]"` reads into nested records, unless a column
has that very name. The title of a constant on `x` or `y` comes from `axis.title` alone. The fields of `facet`, `row` and `column` have to be plain columns.

### Looks from the data

`point`, `circle` and `square` marks take `size`, `opacity`, `fillOpacity`, `strokeOpacity`,
`strokeWidth` and `angle` from a quantitative field, an `aggregate` or a constant in `encoding`, with
Vega-Lite's default scales: areas from 4 px² to (0.95 × the smaller step)², opacities from 0.3 to
0.8, widths from 1 to 4 px and angles from 0 to 360 degrees. `scale` takes `type` (`linear`, `sqrt`
or `pow` with `exponent`), `domain`, `domainMin`, `domainMax`, `range`, `rangeMin`, `rangeMax`,
`zero`, `clamp` and `reverse`; `null` uses the numbers as they are. The types `quantize`, `quantile`
and `threshold` sort the numbers into classes with one value of `range` each, as for
[colors](#color-scales); their legend names the classes, such as `< 20` and `20 – 40`. `size`, `strokeWidth` and
`opacity` have a legend, which channels on the same field share. In layered or concatenated views,
the channels other than `size` and `opacity` need a `scale.domain`. `bin` scales the middle of each bin
of the numbers, with the options of `x.bin` and `maxbins` 6 by default (10 for `angle`), and the legend
lists the bins; the scale is `linear`, `sqrt` or `pow` then. `sort: "descending"` turns a scale around. Bars and rects with an end of their own
(`x2` or `y2`) take `opacity` and `fillOpacity` in the same way.

The looks of bars can be aggregates of their records: `"color": {"aggregate": "mean", "field": "v"}` beside
`"y": {"aggregate": "sum", "field": "v"}` colors each bar by a mean. Such a look divides no bars and orders no
stack. Where the value of the bars is not an aggregate, each of its values has a bar, and bars that no other
channel divides stand over each other. A look without a number inside a stack is an error.

A `fill` field on filled marks and a `stroke` field on lines, rules and hollow points work like `color`, and
a `fill` field on a hollow point keeps the default outline. Views that share none of `color`, `fill` and
`stroke` have color scales and legends of their own; views that mix them within a shared scale or in the layers of a facet are errors. Binned `x` and `y` draw points in the
middle of their bins.

`condition` switches a channel to a constant for the records that pass a `test` (the predicates and
expressions of `filter`), or draws a field only for them. It works on `color`, `fill`, `stroke` and
the channels above for points, on `color`, `fill`, `opacity` and `fillOpacity` for bars (the records
of one bar must agree), on `color`, `fill` and the opacities for ranged bars and rects, on `color`,
`stroke`, `opacity` and `strokeOpacity` for rules, on `color`, `size` and `opacity` for texts and on `color` for heatmaps. In
the default mode a condition on a parameter is read once with the parameter's start value: a
selection without one holds for every record unless `empty` is `false`.

### Lines on ranks, names and dates

A `line` whose `y` is nominal, ordinal or temporal connects places on two scales of any kind, as in bump
charts. `x` may be of any type and may have an `aggregate`. The line runs from left to right, or from top to
bottom if only `x` is quantitative or only `y` is temporal; `mark.orient` (`"vertical"` or `"horizontal"`)
and `encoding.order` say otherwise. `color`, `detail`, `strokeDash`, `mark.point` and `interpolate` work as
on other lines. The line breaks where `x` is missing. Missing values on the axis that the line runs along,
and `orient: "horizontal"` with a quantitative `y`, are rejected for now, and so are `area` marks on
such a `y`.

A `trail` takes such a `y` as well, and always runs from left to right.

### Width of trails

`encoding.size` sets the width of a `trail` in pixels: a quantitative field or an `aggregate`, from 1 to 4 px
by default, or `{"value": <pixels>}`. `scale` (`range`, `rangeMin`, `rangeMax`, `domain`, `zero`, `nice` and
the types `linear`, `sqrt` and `pow`), `title` and `legend` work as on points, and `scale: null` uses the
numbers as widths. Trails in several views share the scale, and a width below 0 is an error. Without `size` a trail is 2 px wide. It breaks where the size is missing. A quantitative
`color` draws one trail per number, with a color ramp as the legend. `size.sort`, `size.condition`,
`size.bin` and discrete sizes are rejected for now.

### Detail

`encoding.detail` on `line`, `trail` and `area` draws one line, trail, or stacked area per field value
without a color or a legend of its own, as in Vega-Lite. It also groups encoding-level aggregates.
Groups may cover different x values (see [Missing values](#missing-values)). On lines and trails it takes
one field or a list, divides the lines of each `color` further, and works in composed views. On areas,
`detail` together with a `color` field, and in layered or concatenated views, is rejected for now.

### Stroke dash and stroke width

`encoding.strokeDash` and `encoding.strokeWidth` on `line` marks follow Vega-Lite. A nominal or
ordinal field draws one line per value in the single mark color. `strokeDash` dashes the lines from
Vega-Lite's default range (`[1, 0]`, `[4, 2]`, `[2, 1]`, `[1, 1]`, `[1, 2, 4, 2]`, repeated) and
`strokeWidth` spreads their widths evenly over 1 to 4 px (2.5 px for a single value), both in sorted
value order; the legend shows each entry as a short stroke with the line's dash and width. Both
channels on one field share one legend. A `color` field on the same field keeps its colors in one
merged legend; strokes still follow the sorted values whatever `color.sort` says. The channel
`legend` takes the same properties as `color.legend` and styles the merged legend when `color` has
none. A constant `{"value": [...]}` or `mark.strokeDash` dashes every line, the encoding winning; a
constant `strokeWidth` is a mark style. A quantitative `strokeWidth`, a color field or the two
channels on different fields, `scale` / `sort` on the channels, `color.scale` or two legends with a
same-field channel, field values of different types with the same
label (`2` and `"2"`), integers beyond 2^53 that a double cannot hold exactly, `timeUnit` on the
channels, and fields on these channels in layered or concatenated views are rejected for now.

### Shape

`encoding.shape` on `point` marks follows Vega-Lite. A nominal or ordinal field gives each value a
symbol of Vega's default range (`circle`, `square`, `triangle-up`, `cross`, `diamond`,
`triangle-right`, `triangle-down`, `triangle-left`, repeated) in sorted value order.
`scale.domain` and `scale.range` set the values and their symbols; a value outside the domain is a
circle, and `scale: null` takes the values themselves as symbols. A constant
`{"value": "<symbol>"}` or `mark.shape` sets one symbol for every point, the encoding winning, and
`condition` chooses symbols point by point.

A symbol is one of the names above, `arrow`, `wedge`, `triangle`, `stroke`, or an SVG path such as
`"M-1,-1H1V1H-1Z"`, drawn with half the square root of the point's size as its unit. Paths take
every SVG command, up to 16,384 bytes each, and all symbols of a chart together up to 250,000
path commands.

Layered, faceted and concatenated views share one shape scale and its legend. A `color` and a
`shape` on the same field share one legend, which lists the values of the shape scale; their
`legend` options are merged as in Vega-Lite. `shape.legend` takes the same properties as
`color.legend`. `sort`, `timeUnit`, `bin` and `aggregate` on the channel, different `domain`s or
`range`s in views that share the scale, and field values of different types with the same label are
rejected for now.

### Line and area interpolate

`mark.interpolate` on `line` and `area` marks (single, layered or concatenated) takes every
Vega-Lite value: `linear`, `linear-closed`, `step`, `step-before`, `step-after`, `basis`,
`basis-open`, `basis-closed`, `cardinal`, `cardinal-open`, `cardinal-closed`, `bundle`,
`monotone` and `natural`. Curves are drawn with a port of d3-shape's curve generators, so paths
match Vega's: `monotone` is d3's `curveMonotoneX`, and `mark.tension` sets the `bundle` beta
(default 0.85) or the `cardinal` tension (default 0), as Vega does; other curves ignore it.
Area fills follow the same curve on their top and bottom edges. Other values, or a `tension`
that is not a finite number, are rejected.

### Arc marks

`arc` marks are drawn as Vega draws them: slices stack clockwise from 12 o'clock, the outer
radius defaults to half the smaller side of the plot area, and slices have no outline by default.
Every record is a slice of its own, so records of one color lie next to each other; a `theta`
with an `aggregate` draws one slice per color. Negative values stack counterclockwise from zero.
The mark (or `config.arc`) takes `color`, `fill`, `stroke`, `strokeWidth` (1 with a `stroke`),
`opacity`, `fillOpacity`, `strokeOpacity` and `filled`, and the encoding takes a constant
`{"value": ...}` for `color`, `fill`, `stroke`, `strokeWidth` and the three opacities.
`filled: false` draws the outlines in the colors of the slices. A `stroke` that reads a field,
`strokeDash` and `strokeJoin` are not supported on arcs yet.
`mark.innerRadius` (donut charts), `mark.outerRadius`, `mark.padAngle` (the gap between slices,
in radians) and `mark.cornerRadius` follow Vega's d3-shape arc geometry; `mark.radius` and
`mark.radius2` stand in for an unset `outerRadius` and `innerRadius`. Radii and corner radii take
0 to 100000 pixels, `padAngle` 0 to 2π.

`encoding.radius` (a quantitative field) sets each slice's outer radius on a `linear` or `sqrt`
scale. The scale takes `zero` (true unless `domain` is set), `domain`, `range`, `rangeMin` and
`rangeMax`; the range runs from 0 to the default outer radius. `encoding.radius2` sets inner radii
on the same scale; without it or a mark `innerRadius`, slices start at the scale's baseline.
`radius` without `theta` stacks the values as concentric rings. `theta.stack` follows
Vega-Lite: slices stack clockwise by default, but with `radius` (or `stack: false` / `null`) every
slice starts at 12 o'clock and sweeps in proportion to the largest value. `encoding.theta2` gives
each slice its own end angle on the `theta` scale, unstacked. `theta.scale` takes the same options
as that of `radius`, with a range in radians (one turn by default), and `scale: null` reads the
values as angles. With `stack: true` and a `radius` of another field, only slices of the same radius
stack on each other. Stacked slices are ordered as in
Vega-Lite: by the color values ascending (whatever `color.sort` says, which orders the legend), or by
`encoding.order` (any field, `sort` ascending or descending), or in data order without a color
field, when every slice takes the default mark color and no legend is drawn. `radius`, `theta2`
and `order` take no `aggregate`. The views of a facet share the scale of `radius`. `encoding.color.legend` styles or hides
the legend as on other marks. `thetaOffset` and `radiusOffset` on arcs are not supported yet.

A top-level `layer` of one `arc` and `text` marks draws pie labels in the arc's polar frame, as
in Vega-Lite: one label per slice, at the middle of its slice with `theta.stack: true` (which needs
the `color` and `order` of the arc on the text too; as in Vega-Lite, the labels of one color stack
in the order of their texts, not of the data, unless `order` or `color.scale.domain` is set) and else at
the angle of its own value (texts do not stack by default, unlike arcs),
`mark.radius` pixels from the centre, or on the arc's `radius` scale when the text encodes the
same `radius` field, plus `mark.radiusOffset`, then `dx` / `dy`. A `color` field colors each
label like its slice; `mark.fill` wins over it, and without it `mark.color` or black counts. Text layers take
`encoding.text` (field or value) or `mark.text`, `fontSize`, `font`, `fontWeight`, `fontStyle`,
`align` and `baseline`, and must share the arc's data, `theta` field and `order`, `theta2` and `radius2` fields. Labels count against the same text budgets as `text` marks. Such layers
inside concatenations are not supported yet.

### Stack order

Stacked `bar` and `area` marks stack their `color` series as Vega-Lite does: in descending
color order on `y` (the largest value at the baseline) and in ascending order on `x`. The stack
is sorted by the color values themselves, independently of `color.sort`, which only orders the
legend. `encoding.order` on the color field sets the direction with
its `sort` (`"ascending"` by default). An `order` on another field is rejected for now.

### Legends

A chart draws a legend for each `color` or `size` field, as in Vega-Lite: right of the plot, at
its top, under the title of the field (a string, or an array of lines). Fields without a legend title of their own use the channel
or field title. A chart without a `color` field has no color legend.

On the `color` field channel of any mark but `image` and on `size`, `legend: null` hides
the legend, and `legend` accepts `orient` (`top`, `bottom`, `left`, `right`, a corner of the plot
such as `top-left`, or `none` for a legend at `legendX` and `legendY`, each from -10,000 to 10,000,
from the top left of the plot), `title` (`null` removes it), `titleColor`, `titleFontSize`,
`labelColor`, and `labelFontSize`. The entries are arranged by `direction`, `columns`, `rowPadding`,
`columnPadding`, `offset`, `padding`, `titleLimit`, `titlePadding`, `labelLimit`, and `labelOffset`,
their symbols are set by `symbolType`, `symbolSize`, `symbolStrokeWidth`, and `symbolLimit`, and the
bar by `gradientLength` and `gradientThickness`. `clipHeight` gives every entry the same height and
cuts its symbol to it, and `titleOrient` and `titleAnchor` place the title. These numbers range from 0 to 10,000. `values` lists
the values to show, also outside the domain of the scale, `tickCount` sets about how many a size or
gradient legend labels, and `symbolFillColor`, `symbolStrokeColor`, `symbolOpacity`, and
`gradientOpacity` paint what neither the scale nor the marks do. In shared legends, the marks of the
first view that set a color or an opacity win over these options of the other views, as in Vega-Lite.
`format` is a [d3 format](https://d3js.org/d3-format) for the labels; on nominal and ordinal fields it
reads them as numbers, so texts become `NaN` as in Vega. Other legend properties
(`formatType`, ...) are rejected for now, and so are `values` and `format` on dates and bins.

`config.legend` sets the defaults of these properties for every legend, except `direction`,
`values` and `format`. There, `disable: true` hides the legends of channels without a `legend` object, `title:
null` removes the titles that come from field names, and `gradientDirection` sets the direction of
every legend. Its `labelLimit` and `labelOffset` do not reach color bars, as in Vega. Strict mode
rejects its other properties and unusable values, and lenient mode ignores them.

A quantitative `color` field and a `size`, `opacity` or `strokeWidth` on the same field share one
legend of symbols, as in Vega-Lite.

A quantitative `color` field has a gradient legend: a bar in the colors of its scale with labeled
ticks. `color.sort: "descending"` turns the scale around. Views that share such a scale and both fill
and outline their marks with it (a `point` and a `circle`) get symbols instead, as in Vega.
A `scale.scheme` of `"tableau10"` keeps its colors.

The views of a `layer`, `concat`, `hconcat`, or `vconcat` that share a scale also share its legend, which is
drawn once around the whole layer or concatenation. An explicit `title`, `orient`, or
`legend: null` of one view wins over the defaults of the others, and different titles are joined
with a comma. `resolve.legend` (or `resolve.scale`) `"independent"` gives each view its own.

### Dates

A Vega-Lite `temporal` field takes epoch milliseconds or a date string. Strings are read like
`Date.parse` in Chrome and Node.js: ISO 8601, and also forms such as `2001/01/14 21:55`,
`Jun 12 1998`, `01/31/2015` (month first) or a bare year `"1933"`. A date with no time zone is
UTC, never the time zone of the machine, so the output is the same everywhere. A string that is
not a date is an error.

A `temporal` `color` is on a continuous scale between two colors, as in Vega, which takes only two
samples of a scheme and the first two colors of a `range` for dates. With a `timeUnit`, bars and
cells take the color of the middle of the unit and the other marks that of its start. The legend is
a gradient labelled with dates (symbols for a lone `month`, `day` or `quarter`); its `format` is one
of dates, and `legend.values`, `scale.domain`, `domainMin` and `domainMax` take date strings,
milliseconds or `DateTime` objects.

A bar on a `temporal` axis stands on a time scale, as in Vega-Lite. With a `timeUnit` it covers the
unit from its start to the start of the next one, less `mark.binSpacing` (1 px); `bandPosition: 0`
centers it on the start of the unit. `xOffset` and `yOffset` split the unit. At a date without a
unit the bar is 5 px wide, or as wide as `mark.size`. For one band per date, make the field
`ordinal`.

### Time units

`encoding.<channel>.timeUnit` truncates a timestamp field (any date a temporal field takes) the
way Vega-Lite does. Units are `year`, `quarter`, `month`, `dayofyear`, `date`, `day`,
`hours`, `minutes`, `seconds`, `milliseconds`, and the combinations Vega-Lite defines
(`yearmonth`, `monthdate`, `dayhours`, `hoursminutes`, ...), with an optional `utc` prefix, or
`{"unit": ..., "utc": ...}`. A channel that cannot be temporal (a point's
`size`, an image's `x` / `y`, ...) needs an explicit `type` with a time unit. Parts the
unit leaves out come from 2012-01-01, so `month` folds every year together. A temporal channel
encodes the truncated timestamp, a quantitative one its epoch milliseconds; a nominal or ordinal channel encodes its label (`Jan`,
`Q1 2021`, `Aug 09, 2021`) (an hour alone is `07:00`) and sorts chronologically: `"ascending"` / `"descending"` order the dates, not the labels, while a custom `sort` array (which may name days and months, such as `"mon"` or `"January"`) or `null` is kept. That
generated sort only reaches channels that honour `sort`: the ones that do not, such as those of `image`,
keep the data order instead, and a `"ascending"` / `"descending"` written for them is dropped (in a `layer`, the other layers still get the order). A channel
with a time unit and no `type` is temporal, and its default title is `field (unit)`, for example
`date (year-month)`. Timestamps are read as UTC. `week` units, `step`, and time units on
`geoshape` (whose values come from GeoJSON properties) are not supported.

### Image marks

`image` requires a mark object with positive `width` and `height`, quantitative `encoding.x` and
`encoding.y`, and either a field or value in `encoding.url`. URLs must use
`http`, `https`, or `data:image`. The core keeps each URL as an SVG `<image>` reference and does
not fetch it. SVG output preserves the reference; PNG and WebP rendering return an unsupported
format error for image marks. See the [image fixture](examples/specs/vegalite-image.json).

### Rule marks

`rule` accepts inline `data.values`. A lone `encoding.x` or `encoding.y`, without its matching
secondary channel, draws a plot-spanning vertical or horizontal line. A ranged rule can use `x` / `x2`
without `y`, or `y` / `y2` without `x`; its missing orthogonal position is placed at the plot center.
When both `x` and `y` are supplied without an end, the rule runs along `mark.orient` from the baseline.
Positions can be categorical, quantitative, or temporal, a `{"datum": ...}`, or an `aggregate`:
`"y": {"aggregate": "mean", "field": "price"}` draws a line at the mean, one for each group of the
other fields (`detail` included, whose own aggregate only asks for the grouping). Rules are black and 1 px wide by default.
`mark.color`, `mark.stroke`, `mark.opacity`, `mark.strokeOpacity`, `mark.strokeWidth`, `mark.size`,
`mark.strokeDash`, `mark.clip` and the offsets, plus an `encoding.color` of a field or an aggregate, are supported. Rule
marks reject category values of different JSON types that stringify to the same label (for example,
numeric `1` and string `"1"`), including shared composition scales where a rule participates. They
can appear in Cartesian layers and share the layer's scales. See the
[rule mark example](examples/specs/vegalite-rule.json).

### Ranged bars, rects and areas

A `bar` or `rect` with `encoding.x2` or `encoding.y2` draws each record as a filled rectangle from
the primary to the secondary position, as in a gantt chart or floating bars. Positions can be
categorical, quantitative, or temporal. A categorical position fills its band (bars leave Vega-Lite's
10% band padding, rects none), a channel that is left out spans the whole axis, and a quantitative or
temporal position without its secondary channel is 5 px thick. Quantitative axes include zero and
band axes have no grid. `mark.clip`, the options of [mark styles](#mark-styles), and a categorical
`encoding.color` are supported. An `area` with `encoding.y2` fills the band between `y` and `y2`
(range area); it accepts `mark.color`, `mark.opacity`, `mark.interpolate`, and `mark.clip`. Both
ends can be an `aggregate` of the records at each `x`.
Examples: [gantt chart](examples/specs/vegalite-bar-ranged.json),
[ranged rects](examples/specs/vegalite-rect-ranged.json),
[range area with a line](examples/specs/vegalite-area-ranged.json).

### Error bars and bands

`errorbar` and `errorband` accept a string mark or an object with `type`, and require inline
`data.values` records.

- **Raw samples:** use one quantitative `x` or `y` field as the measured value. `mark.extent` accepts
  `stderr` (default; sample standard deviation divided by √n), `stdev` (sample standard deviation),
  `ci` (a 95% bootstrap interval), or `iqr` (type-7 first and third quartiles). The other positional
  channel is optional and supplies the independent coordinate; set `mark.orient` to `horizontal` or
  `vertical` if both axes are quantitative and the measured axis is ambiguous.
- **Pre-aggregated ranges:** use `encoding.x` with `x2` or `encoding.y` with `y2` for lower and upper
  endpoints. Alternatively, use `x` / `y` as the center with `xError` / `xError2` or
  `yError` / `yError2` as offsets; a missing `*Error2` channel makes the range symmetric. Raw and
  pre-aggregated inputs cannot be mixed.
- **Channels and styles:** categorical field-based `encoding.color` and `encoding.detail` split
  series; `encoding.color.value` or `mark.color` sets a constant color. Constant opacity is available
  through `mark.opacity` or `encoding.opacity.value`. `errorbar` draws `rule` by default and adds endpoint
  `ticks` when requested. `errorband` fills `band` by default (opacity 0.3) and draws `borders` when
  requested. Style objects accept `color`, `fill`, `stroke`, `opacity`, `strokeWidth`, and
  `strokeDash`; `rule` and `ticks` also accept `size`, and `ticks` accept `thickness`. As in Vega-Lite,
  rules are black and 1 pixel wide, ticks are filled at opacity 0.7 and as long as a band of the axis
  they run along, borders are 2 pixels wide, and a color or opacity in `encoding` wins over that of a
  part. Both marks support `clip` (default `true`);
  error bands also support `interpolate` and `tension`.
- **Renderers:** native SVG and PNG and the WASM binding use the same rendering scene.

Examples: [raw errorbar](examples/specs/vegalite-errorbar-raw.json),
[pre-aggregated errorbar](examples/specs/vegalite-errorbar-preaggregated.json),
[raw errorband](examples/specs/vegalite-errorband-raw.json), and
[pre-aggregated errorband](examples/specs/vegalite-errorband-preaggregated.json).
Interactive tooltips or selections are not supported.

For example, a quantitative choropleth can provide GeoJSON features directly in `data.values`:

```json
{
  "mark": "geoshape",
  "data": {
    "values": {
      "type": "FeatureCollection",
      "features": [
        {
          "type": "Feature",
          "properties": { "density": 24 },
          "geometry": {
            "type": "Polygon",
            "coordinates": [[[0, 0], [8, 0], [8, 5], [0, 5], [0, 0]]]
          }
        }
      ]
    }
  },
  "encoding": { "color": { "field": "density", "type": "quantitative" } }
}
```

The [geoshape fixture](examples/specs/vegalite_geoshape.json) demonstrates a choropleth with a
polygon hole and native/WASM rendering coverage.

### Maps

`encoding.longitude` and `encoding.latitude` place `circle`, `image`, `line`, `point`, `rule`, `square`,
`text`, `tick` and `trail` marks on a map, in degrees, as a `field`, a `datum` or a `value`. A `rule`
ends at `longitude2` and `latitude2`. They need the `geo` Cargo feature, like `geoshape`.

```json
{
  "width": 500, "height": 300,
  "projection": { "type": "albersUsa" },
  "layer": [
    { "data": { "values": [ ... ] }, "mark": { "type": "geoshape", "fill": "lightgray", "stroke": "white" } },
    {
      "data": { "values": [{ "lon": -122.4, "lat": 37.8 }, { "lon": -74, "lat": 40.7 }] },
      "mark": "circle",
      "encoding": {
        "longitude": { "field": "lon", "type": "quantitative" },
        "latitude": { "field": "lat", "type": "quantitative" }
      }
    }
  ]
}
```

- **Projection:** a view or a layer around it can set `projection`, and the inner one replaces the
  outer one. The map fits the view, with all shapes and places of the layers that share it. With a
  `scale` or a `translate` it is not fitted: it stands in the middle of the view and is cut off at its
  edges. `config.projection` has the defaults; its `scale` and `translate` do not count for fitted maps.
  As in Vega-Lite, the default is `equalEarth`, but `mercator` in layers and other views that share one map.
- **Marks:** lines join their places in the order of the data unless `order` says otherwise, and
  straight, not along the globe. Places outside of the United States stand in the top left corner with
  `albersUsa`, as in Vega; a `filter` leaves them out.
  So does a single place on a fitted map, which has no scale: set one.
  An `x` or `y` in the same `encoding` counts instead of the longitude or the latitude.
- **Shapes:** `"filled": false` draws the outlines of `geoshape` in the color, and `clip` cuts it off at the view.
- **Not supported:** `bar`, `area`, `rect` and `arc` at places, `aggregate`, `bin` and `timeUnit` on
  the longitude and the latitude, parameters in `projection`, and `sphere` and `graticule` data.

Render the categorical trail example with the CLI:

```sh
fulgur-chart render examples/specs/vegalite-trail-categorical.json -o trail.svg --dsl vegalite
```

## Ruby binding

An in-repository Ruby gem (`crates/bindings/ruby`) wraps the same rendering core via a
Rust native extension (magnus / rb-sys). It is build-from-source only (not yet published
to RubyGems) and requires a Rust toolchain.

```sh
cd crates/bindings/ruby
bundle install && bundle exec rake   # compile extension + run tests
```

```ruby
require "fulgur_chart"
svg = FulgurChart.build(spec_json).width(800).height(450).render(:svg)
png = FulgurChart.build(spec_json).scale(2.0).render(:png)
```

See [`crates/bindings/ruby/README.md`](crates/bindings/ruby/README.md) for the full API reference.

## Fulgur integration

Embed the generated SVG in HTML with `<img>` and render to PDF with Fulgur:

```html
<img src="out/bar.svg" alt="Monthly Revenue">
```

```sh
fulgur render -o report.pdf report.html
```

See [`examples/report.html`](examples/report.html) for a minimal example.
Bundling the same Noto Sans JP font on the Fulgur side ensures chart text glyphs match.

## Determinism

The same input spec always produces byte-identical output. Only the bundled Noto Sans JP
font is used; system fonts are never loaded.

## Roadmap

The following are not yet implemented (candidates for future support):

- Data labels on scatter / radar
- Mixing scatter / bubble datasets into bar / line charts
- Vega-Lite remote or CSV URL data, and the transform `extent`
- Font subsetting (binary size reduction)

## License

Code is dual-licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE).

The bundled Noto Sans JP font is distributed under the
[SIL Open Font License 1.1](crates/fulgur-chart/assets/fonts/LICENSE-NotoSansJP.txt)
and is included as-is from the upstream [notofonts / noto-cjk](https://github.com/notofonts/noto-cjk)
distribution.
