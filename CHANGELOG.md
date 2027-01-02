# Changelog

このプロジェクトの主な変更点を記録します。
フォーマットは [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) に従い、
バージョニングは [Semantic Versioning](https://semver.org/lang/ja/) に従います。

## [Unreleased]

## [0.3.1](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.3.0...fulgur-chart-cli-v0.3.1) - 2027-01-02

### Other

- updated the following local packages: fulgur-chart

### Changed

- SVG の出力上限を指定する `InputLimits::max_svg_bytes` を追加しました。全フィールドを明示する構造体リテラルにはこのフィールドを追加してください。
- `render_chart_with_limits` とフォント指定版は、既定で 32 MiB を超える SVG をエラーにします。大きな出力が必要な場合は `max_svg_bytes` を変更できます。戻り値が `String` の既存 API は従来どおりです。

## [0.3.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.2.0...fulgur-chart-cli-v0.3.0) - 2027-01-02

### Added

- [**breaking**] turn the `vegalite` feature off by default

### Other

- say that Vega-Lite needs the vegalite feature in examples and packages

## [0.15.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.14.0...fulgur-chart-v0.15.0) - 2027-01-02

### Added

- [**breaking**] turn the `vegalite` feature off by default

### Other

- say that Vega-Lite needs the vegalite feature in examples and packages

## [0.2.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.21...fulgur-chart-cli-v0.2.0) - 2027-01-01

### Added

- [**breaking**] put Vega-Lite input behind a default-on `vegalite` feature
- *(cli)* load Vega-Lite data.url from local JSON files
- *(vegalite)* support config.range for colors and symbols
- *(vegalite)* name the bins of colors with a discrete type
- *(vegalite)* keep axes to the range, add tests, docs and an example
- *(vega-lite)* draw bars on temporal axes on a time scale
- *(vegalite)* sort numbers into classes with quantize, quantile and threshold
- *(vegalite)* take looks of overlays and linear gradients
- *(vegalite)* draw error bars and bands with Vega-Lite's default looks
- *(vegalite)* fill and move lines, opacity fields on ranged marks, distributions in expressions
- *(vegalite)* defaults of marks in config, title frame, one-axis bars
- *(vegalite)* outline and background of views (config.view, view)
- *(vega-lite)* color scales
- *(vegalite)* place, stack and aggregate text and point marks
- *(vegalite)* config.scale and descending sorts of continuous scales
- *(vegalite)* take axis defaults from config.axis and its relatives
- *(vegalite)* draw log, pow, sqrt and symlog position scales and clamp
- *(vegalite)* draw facets with rows, columns and headers
- *(chartjs)* root options.color colors the legend; accept options.font
- *(chartjs)* options.elements and root colors as dataset defaults
- *(layout)* expose the rendered chart size without rendering
- *(chartjs)* draw indexAxis "y" line charts horizontally
- *(chartjs)* horizontal (indexAxis "y") bar + line mixed charts
- *(vegalite)* interpolate and tension on line and area marks
- *(vegalite)* pie labels from a layer of arc and text marks
- *(vegalite)* arc theta2, order and Vega-Lite stack order
- *(vegalite)* arc radius and radius2 encodings and theta.stack
- *(vegalite)* arc innerRadius, outerRadius, padAngle and cornerRadius
- *(vegalite)* strokeWidth fields on line marks
- *(vegalite)* shape on point marks with symbol legends
- *(vegalite)* strokeDash on line marks with dashed legend strokes
- *(vegalite)* stack bars and areas in Vega-Lite's color order; support encoding.order
- *(vegalite)* support encoding.detail on line, area and trail
- *(vegalite)* constant value encodings for mark style channels
- *(vegalite)* honor mark color/fill/stroke/opacity/strokeWidth/filled
- *(vegalite)* title objects, background and description on every unit mark
- *(vegalite)* support color legend orient, title and visibility
- *(vegalite)* support axis titles, grid, domain and number formats
- *(vegalite)* support quantitative position scales
- *(vegalite)* support encoding timeUnit
- *(vegalite)* support bin on x / y (histograms) and bin: "binned"
- *(vegalite)* add stderr/product/ci/argmin/argmax aggregates and horizontal bar aggregation
- *(vegalite)* support ranged bars, rects and areas via x2/y2
- *(vegalite)* support grouped bars via xOffset/yOffset
- *(vegalite)* support horizontal bar charts
- *(vegalite)* add tick mark support
- *(vegalite)* support one-axis ranged rules
- *(vegalite)* support rule marks
- *(vegalite)* add text mark example and cross-runtime tests
- *(vegalite)* add composition examples and docs
- *(vegalite)* support SVG image marks
- *(vegalite)* implement trail mark
- add Vega-Lite square mark size encoding
- *(chart)* support Chart.js temporal scales

### Fixed

- *(cli)* keep the dataset name check and fast text parsing beside data.url
- *(cli)* compile URL data loading for wasm32
- *(vegalite)* ranges in layers with box plots, stepped compositions and fitted views
- *(vega-lite)* bars over time after review
- *(vegalite)* share quantiles once, join legends in any order and fill error bar ticks
- *(vegalite)* keep zero off the axis along range areas and bands, report fields that split composite marks
- *(vegalite)* keep legend shapes and text sizes with defaults of marks
- *(vegalite)* keep defaults of marks to what Vega draws, bound their cost
- *(vegalite)* draw facet views over their shared axes, check view.style
- *(vegalite)* all bins in facets, clamp of sizes, descending sort of text
- *(vegalite)* follow the last orient and offset of the axis defaults
- *(vegalite)* check shared log scales together, clamp any number, round powers as d3
- *(vegalite)* keep aggregated areas of a facet continuous
- *(chartjs)* boxplot statistics and drawing follow chartjs-chart-boxplot
- *(vegalite)* match Vega-Lite's symbol colors, out-of-range values and config defaults in legends
- *(vegalite)* match Vega's corner legends, text limits and dashed symbols
- *(vegalite)* match the sort ops Vega-Lite allows and defaults to
- *(vegalite)* stack time-unit arc colors by date and accept shared theta2/radius2 on labels
- *(vegalite)* bound pie label text and accept the shared order channel
- *(vegalite)* rank shapes by sorted values and share legends
- *(vegalite)* reject timeUnit on strokeDash
- *(vegalite)* reject dash integers a double cannot hold
- *(vegalite)* reject dash fields mixing types under one label
- *(vegalite)* dash by sorted values, shared strokeDash legend, strict constants
- *(vegalite)* honour time-unit orders in strict compositions; share normalized numeric colors
- *(vegalite)* areas reject sparse detail groups too; reword the detail error and README
- *(vegalite)* treat a null detail as absent and name detail in sparse-data errors
- *(vegalite)* drop a color field overridden by an encoding fill/stroke value
- *(vegalite)* filled:false only moves color to the outline
- *(vegalite)* let encoding fill/stroke beat a color field; keep hollow legend swatches visible
- *(vegalite)* reject gradient legends and document config.legend
- *(vegalite)* align axis schema and layout with the renderer
- *(vegalite)* reject axis lines the layouts do not draw yet
- *(vegalite)* let an explicit zero widen a scale domain
- *(vegalite)* keep timeUnit sort directions off marks without sort
- *(vegalite)* give sortable layers the timeUnit order beside rules
- *(vegalite)* require a type beside timeUnit where temporal is not accepted
- *(vegalite)* sort timeUnit labels by date for explicit directions
- *(vegalite)* encode quantitative timeUnit channels as epoch milliseconds
- *(vegalite)* accept only Vega-Lite time units and bound derived values
- *(vegalite)* treat null timeUnit settings as omitted
- *(vegalite)* reject timeUnit on geoshape
- *(vegalite)* uncolored bars sum field sorts like the unit parser
- *(vegalite)* independent per-channel sort defaults; offset sort must match color
- *(vegalite)* address sort review findings
- *(vegalite)* reject bar stack on the band channel in strict mode
- *(vegalite)* stack color bars by default and center bar bands
- *(cli)* don't block on FIFOs during install and check effective exec access
- *(cli)* verify staged file identity before installing batch outputs
- *(cli)* open staged input before truncating; force staged file to 0600
- *(cli)* overwrite existing batch outputs in place instead of renaming
- *(cli)* stage replaced outputs owner-only and keep the destination group
- *(cli)* bound batch staging name and preserve output permissions
- *(cli)* stage batch outputs on disk, refuse symlinks, resolve argv0 via PATH
- *(cli)* distinguish native and qemu worker launches
- *(cli)* respect inherited Jsonnet worker limits
- *(cli)* use cross runner for Jsonnet worker
- *(cli)* launch Jsonnet worker under QEMU
- *(cli)* account for macOS worker VM baseline
- *(cli)* preserve Windows Jsonnet worker output
- *(cli)* bound Jsonnet evaluation resources
- *(line)* match Chart.js dense-line drawing and inspect geometry
- *(vegalite)* reject ambiguous rule categories
- *(vegalite)* resolve text mark scales and limits
- *(vegalite)* align image mark schema and rendering
- bound geoshape projection rendering
- address geoshape projection edge cases

### Other

- complete the data.url example and name what --data-root leaves out
- Support Vega-Lite legend and facet titles of several lines
- Report the bins that ticks cannot draw, and end ticks without a direction at zero
- Support aggregates, time units and bins on ticks in Vega-Lite charts
- Support aggregates for the looks and ends of bars and the color of rules in Vega-Lite charts
- Support bins of sizes, opacities, stroke widths and angles in Vega-Lite charts
- Color Vega-Lite marks by the bins of a field
- Color Vega-Lite lines, areas, rules and ticks by numbers and dates
- Merge remote-tracking branch 'origin/main' into claude/project-thread-qh10h9
- Color Vega-Lite marks by dates on a continuous scale
- Merge remote-tracking branch 'origin/main' into claude/project-thread-qh10h9
- Fix the outline of hollow bars without a stroke and on rounded stacks
- Draw Vega-Lite bars and ranged rects with filled false
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' and address review comments
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge pull request #515 from fulgur-rs/claude/project-thread-fp51rw
- Merge pull request #507 from fulgur-rs/claude/project-thread-qh10h9
- Copy only the constants a layer reads, and keep the paints of facets on one scale
- Keep constants out of sorts, stacks and titles, and give each paint its scale
- Merge remote-tracking branch 'origin/main' into claude/project-thread-qh10h9
- Fix the bars, constants and schemas that the review found
- Merge remote-tracking branch 'origin/main' into claude/project-thread-qh10h9
- README, tests and constant colors in the schema
- Merge pull request #499 from fulgur-rs/claude/project-thread-qh10h9
- Merge remote-tracking branch 'origin/main' into HEAD
- Merge pull request #482 from fulgur-rs/claude/project-thread-qh10h9
- Follow Vega-Lite in selection values, rule starts and rounded layers
- Support Vega-Lite discrete and temporal position scales
- Merge branch 'main' into claude/project-thread-q6boyr
- Merge remote-tracking branch 'origin/main' into claude/project-thread-qh10h9
- Merge pull request #465 from fulgur-rs/claude/project-thread-fp51rw
- Merge branch 'main' into claude/project-thread-fp51rw
- Merge pull request #462 from fulgur-rs/claude/project-thread-q6boyr
- Require as, meter the rates of averages and read every part of a window
- Support the Vega-Lite transforms that aggregate, reorder and reshape records
- Match chartjs-chart-treemap 5 layout and defaults for Chart.js treemaps
- Merge pull request #446 from fulgur-rs/claude/project-thread-5fqsc6
- update the Vega-Lite legend options
- update the Vega-Lite legend options
- Merge pull request #439 from fulgur-rs/claude/project-thread-5fqsc6
- Merge pull request #437 from fulgur-rs/claude/project-thread-qgxe1b
- Merge pull request #438 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #435 from fulgur-rs/claude/project-thread-l7fe1k
- Merge pull request #433 from fulgur-rs/claude/project-thread-0u5ovl
- Merge pull request #423 from fulgur-rs/claude/project-thread-qgxe1b
- Merge main into the composition frame branch
- Merge main into the composition frame branch
- Merge branch 'main' into claude/project-thread-xtsjah
- Merge pull request #429 from fulgur-rs/claude/project-thread-5ty8gl
- Merge remote-tracking branch 'origin/main' into stack3
- Merge remote-tracking branch 'origin/main' into stack3
- Merge pull request #418 from fulgur-rs/claude/project-thread-l7fe1k
- Merge pull request #424 from fulgur-rs/claude/project-thread-w30roa
- Merge pull request #419 from fulgur-rs/claude/project-thread-5ty8gl
- Merge remote-tracking branch 'origin/main' into claude/project-thread-5ty8gl
- Merge main into the composed legends branch
- Merge main into the composed legends branch
- Merge main into claude/project-thread-l7fe1k
- Merge branch 'main' into claude/project-thread-xtsjah
- Merge branch 'main' into claude/project-thread-xtsjah
- matrix draws no legend; datalabels keep their own default colors
- Apply whole-image overrides to Vega-Lite lines and measure inspect with its font
- Measure output-size overrides with the rendering font
- Size Vega-Lite views like Vega-Lite
- Make geoshape rendering an optional `geo` feature
- Merge remote-tracking branch 'origin/main' into claude/project-thread-5ty8gl
- Merge origin/main into aggregate branch
- Merge pull request #243 from fulgur-rs/claude/sec-materialization
- Merge pull request #248 from fulgur-rs/claude/sec-informational
- *(cli)* gate ScratchDir to unix (only unix tests use it)
- *(cli)* isolate restrictive-umask batch test in a unique RAII scratch dir
- *(cli)* keep the restrictive-umask child's coverage profile out of the merge set
- *(cli)* run the restrictive-umask batch test through the cargo runner
- Merge pull request #206 from fulgur-rs/fix/fulgur-chart-qyrr-title-font-limits
- *(vegalite)* include size encoding in support list
- *(vegalite)* document errorbar and errorband marks
- cover Vega-Lite geoshape rendering on native and wasm
- add violin examples and golden coverage

## [0.14.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.13.2...fulgur-chart-v0.14.0) - 2027-01-01

### Added

- [**breaking**] put Vega-Lite input behind a default-on `vegalite` feature
- *(cli)* load Vega-Lite data.url from local JSON files
- *(vega-lite)* draw bars on temporal axes on a time scale
- *(vegalite)* sort numbers into classes with quantize, quantile and threshold
- *(vegalite)* take looks of overlays and linear gradients
- *(vegalite)* draw error bars and bands with Vega-Lite's default looks
- *(vegalite)* defaults of marks in config, title frame, one-axis bars
- *(vegalite)* outline and background of views (config.view, view)
- *(vegalite)* number and date formats of the config, legend format
- *(vega-lite)* color scales
- *(vegalite)* place, stack and aggregate text and point marks
- *(vegalite)* config.scale and descending sorts of continuous scales
- *(vegalite)* take axis defaults from config.axis and its relatives
- *(vegalite)* draw log, pow, sqrt and symlog position scales and clamp
- *(vegalite)* draw facets with rows, columns and headers
- *(vegalite)* add lookup, density, quantile, regression, loess and sample transforms
- *(chartjs)* options.elements and root colors as dataset defaults
- *(chartjs)* radar points and lines take the line dataset options
- *(chartjs)* struck-through legend entries for hidden datasets
- *(chartjs)* leave hidden datasets out of the chart
- *(chartjs)* dataset clip on line charts
- *(chartjs)* borderCapStyle and borderJoinStyle on dataset lines
- *(chartjs)* point marker geometry follows drawPoint, add pointRotation
- *(chartjs)* per-point pointRadius and pointStyle arrays
- *(chartjs)* point marker colors and outline widths
- *(chartjs)* bar grouped and skipNull options
- *(chartjs)* bar base and borderSkipped options
- *(chartjs)* floating bars ([start, end] bar data)
- *(chartjs)* object data and parsing keys on bar/line charts
- *(chartjs)* draw chartjs-plugin-datalabels static options on bar and line charts
- *(chartjs)* category scale min/max and labels
- *(chartjs)* mix scatter and bubble datasets into bar and line charts
- *(chartjs)* mix scatter, bubble and line datasets on point charts
- *(chartjs)* draw indexAxis "y" line charts horizontally
- *(chartjs)* stacked bar + line mixed charts
- *(vegalite)* text format, multi-line labels and limit on text marks
- *(vegalite)* share discrete point and text positions with bar layers
- *(vegalite)* place point, circle, square and text marks on discrete and temporal positions
- *(vegalite)* point and line overlays on line and area marks
- *(vegalite)* natural and catmull-rom curves on ranged areas
- *(vegalite)* interpolate and tension on line and area marks
- *(vegalite)* pie labels from a layer of arc and text marks
- *(vegalite)* arc theta2, order and Vega-Lite stack order
- *(vegalite)* arc radius and radius2 encodings and theta.stack
- *(vegalite)* arc innerRadius, outerRadius, padAngle and cornerRadius
- *(vegalite)* strokeWidth fields on line marks
- *(vegalite)* shape on point marks with symbol legends
- *(vegalite)* strokeDash on line marks with dashed legend strokes
- *(vegalite)* stack bars and areas in Vega-Lite's color order; support encoding.order
- *(vegalite)* support encoding.detail on line, area and trail
- *(vegalite)* constant value encodings for mark style channels
- *(vegalite)* honor mark color/fill/stroke/opacity/strokeWidth/filled
- *(vegalite)* title objects, background and description on every unit mark
- *(vegalite)* support color legend orient, title and visibility
- *(vegalite)* support axis titles, grid, domain and number formats
- *(vegalite)* support quantitative position scales
- *(vegalite)* support encoding timeUnit
- *(vegalite)* support bin on x / y (histograms) and bin: "binned"
- *(vegalite)* add stderr/product/ci/argmin/argmax aggregates and horizontal bar aggregation
- *(vegalite)* support encoding.sort and sort discrete scales ascending
- *(vegalite)* support ranged bars, rects and areas via x2/y2
- *(vegalite)* support grouped bars via xOffset/yOffset
- *(vegalite)* support horizontal bar charts
- *(vegalite)* add tick mark support
- *(vegalite)* support one-axis ranged rules
- *(vegalite)* support rule marks
- *(vegalite)* add text mark example and cross-runtime tests
- *(vegalite)* support text marks in layers
- *(vegalite)* render coordinate text marks
- *(vegalite)* parse text mark labels
- *(vegalite)* add composition examples and docs
- *(vegalite)* render layer and concat compositions
- *(vegalite)* resolve composition scales
- *(vegalite)* expand nested composition specs
- *(vegalite)* add recursive composition schema
- *(vegalite)* support SVG image marks
- *(layout)* render errorband paths
- *(layout)* add errorbar Scene geometry
- *(vegalite)* normalize error mark input
- *(vegalite)* add error mark statistics
- *(vegalite)* define error mark schemas and IR
- *(vegalite)* implement trail mark
- *(chartjs)* reserve shared title and subtitle margins
- *(scene)* support translated primitive groups
- *(chartjs)* map independent title and subtitle IR
- *(chartjs)* type title and subtitle options
- *(chartjs)* support sankey chart-level parsing
- add Vega-Lite square mark size encoding
- *(bar)* honor x-axis offset false
- *(vegalite)* support point size encoding
- support pie rotation and circumference
- integrate violin model and input guards
- render vertical and horizontal violin charts
- parse QuickChart violin chart inputs
- *(wasm)* add no-default-font build
- *(mixed)* decimate large line datasets
- *(chart)* support Chart.js temporal scales
- *(chartjs)* support linear axis tick options
- *(chartjs)* support line dataset styles
- *(chartjs)* support monotone cubic interpolation
- *(chartjs)* support pie arc geometry options
- *(chartjs)* support per-dataset bar border radius
- *(chartjs)* add per-dataset bar geometry options
- *(chartjs)* support area fill targets
- *(chartjs)* support mixed dataset ordering
- support Chart.js legend styling
- *(chartjs)* support logarithmic scatter and bubble axes

### Fixed

- define the disabled-feature message in every build
- *(cli)* keep the dataset name check and fast text parsing beside data.url
- *(vega-lite)* keep the error for offsets in pixels on bars at plain dates
- *(vega-lite)* offsets at plain dates, axes beside empty bars, and cost of band positions
- *(vega-lite)* bars over time after review
- *(vegalite)* see time units and bins in the sources of quantiles
- *(vegalite)* tell the sources of shared quantiles apart by data and steps
- *(vegalite)* count shared quantiles once per source, not per table
- *(vegalite)* share quantiles once, join legends in any order and fill error bar ticks
- *(vegalite)* sort by number texts as Vega-Lite does without a stack
- *(vegalite)* see every way to sort by a channel with number texts
- *(vegalite)* keep the text of fields that something is sorted by
- *(vegalite)* stop at the nearest definition of an untyped position
- *(vegalite)* keep the inherited field of a position that gets its type
- *(vegalite)* keep legend shapes and text sizes with defaults of marks
- *(vegalite)* keep defaults of marks to what Vega draws, bound their cost
- *(vegalite)* draw facet views over their shared axes, check view.style
- *(vegalite)* config formats on the shared axes of layers, counts and bins
- *(vegalite)* name derived bins per view, not by field name
- *(vega-lite)* read color scales after the position types
- *(vega-lite)* find the stacks of bars without position types
- *(vega-lite)* allow a domainMid beside different domains
- *(vega-lite)* legends of views without a color scale, painted ties
- *(vega-lite)* color scales of shared views, alpha and greys
- *(vegalite)* stack labels by dates and rank them by what they show
- *(vegalite)* keep labels on the scales and in the order of their marks
- *(vegalite)* all bins in facets, clamp of sizes, descending sort of text
- *(vegalite)* start shared axes over once their side is known
- *(vegalite)* follow the last orient and offset of the axis defaults
- *(vegalite)* limit log ticks and keep tiny and single log domains
- *(vegalite)* check shared log scales together, clamp any number, round powers as d3
- *(vegalite)* keep null headers of facets in the schema, accept angle in spec
- *(vegalite)* keep null headers in the schema, count samples and ellipses of facets
- *(vegalite)* bound the marks a facet sums up, follow argmax to its record
- *(vegalite)* decide the parts of a facet by its summaries, tighten its limits
- *(vegalite)* bound facet header texts and fonts, infer the type of summaries
- *(vegalite)* keep the empty parts of a facet with sorted scales
- *(vegalite)* which parts a facet has with filters and own layer data
- *(vegalite)* keep aggregated areas of a facet continuous
- *(vegalite)* looks, areas, legends and densities in the parts of a facet
- *(vegalite)* reject lookups only where a view changes the values
- *(vegalite)* reject lookups in values that a view converts
- *(chartjs)* boxplot statistics and drawing follow chartjs-chart-boxplot
- *(vegalite)* cut long titles of concatenated views at a given size
- *(vegalite)* keep untyped numbers of ranged marks continuous when dropping missing values
- *(vegalite)* keep missing categories of untyped axes and their data order
- *(vegalite)* ignore nulls when an untyped bar infers its orientation
- *(vegalite)* size untyped aggregates as continuous when values are missing
- *(chartjs)* single radial tick keeps the unrounded resolved range
- *(chartjs)* a single radial tick keeps the resolved range
- *(chartjs)* keep scales.r domain beside unreadable style values; angle lines ignore grid.color
- *(vegalite)* size nested concatenations with legends once per level
- *(vegalite)* keep composed legends within the room of their views
- *(vegalite)* keep internal sort keys apart from the data
- *(vegalite)* keep the data inside the nice domain
- *(vegalite)* round tick indices without moving large integers
- *(chartjs)* treat null element values as unset in strict mode
- *(chartjs)* type element defaults a dataset value hides in strict mode
- *(chartjs)* apply line options when a bar root draws only line datasets
- *(chartjs)* let scatter and radar lines take line element defaults in strict mode
- *(chartjs)* step and span line datasets of mixed charts
- *(chartjs)* bound the bytes element defaults copy into datasets
- *(chartjs)* bubbles without r take the element point radius
- *(chartjs)* count hidden pie rings against max_series; clip layered overlays apart
- *(chartjs)* always clip curved lines at hard bounds; count step corners
- *(chartjs)* keep log values below the minimum at their own position
- *(chartjs)* skip radar points without values; keep hidden-only legends
- *(chartjs)* limit clipped values in pixels only; keep clip:null in the schema
- *(chartjs)* guard radar markers and hidden legend entries; count square caps
- *(chartjs)* count miter join tips when deciding to clip a dataset
- *(chartjs)* limit clipped pixels like getPixelForDecimal; cache fill escape scan
- *(chartjs)* clip fills toward out-of-range targets, align pie options with hidden rings
- *(layout)* let the dataset clip cut styled line caps
- *(chartjs)* horizontal line clips take Chart.js scale ends
- *(chartjs)* label-valued scale bounds also clip styled lines
- *(chartjs)* clip styled category and horizontal lines at explicit bounds
- *(chartjs)* clip styled scatter/mixed lines and check bubble cap/join
- *(chartjs)* strict mode rejects pointRotation on bar datasets
- *(chartjs)* stroke stroke-only point shapes as one path
- *(guard)* zero-radius markers cost nothing in the marker area budget
- *(guard)* charge each marker its own indexed outline width
- *(chartjs)* zero-width stars, mixed point legends, outline area budget
- *(chartjs)* legends read the first datum's point colors
- *(chartjs)* point-style legends take the point fill
- *(chartjs)* scatter and bubble legend swatches take the point colors
- *(chartjs)* report point colors in the model, skip single values in the color budget
- *(chartjs)* count point colors in the color budget, skip zero-width stroke-only points
- *(chartjs)* skipNull bars paint last to first and cache their slots
- *(chartjs)* minBarLength measures a bar before the plot clips it
- *(chartjs)* minimum-length stack values come from the unclipped head
- *(chartjs)* horizontal zero floating bars start at the ordered stack
- *(chartjs)* vertical zero bars start at the ordered visual stack
- *(chartjs)* stacked visual values join the sum of their own sign
- *(chartjs)* middle uses declared indices, cache stack ends, keep base direction
- *(chartjs)* floating bars round corners and stack zero ends in order
- *(chartjs)* category min/max keeps floating bar starts with their ends
- *(chartjs)* floating bar review fixes
- *(layout)* value-stacked stack-fill targets bridge absent categories
- *(layout)* stepped stack-fill targets bridge like Chart.js interpolate
- *(layout)* satisfy clippy needless_range_loop
- *(layout)* stack-fill targets bridge absent categories
- *(chartjs)* default x/y parsing keys read the property directly
- *(chartjs)* parsing paths read canonical array indices and string code units
- *(chartjs)* line object values read arrays like +raw
- *(schema)* keyed chart.js data keep insertion order
- *(chartjs)* lenient parsing:false keeps the original datum in label texts
- *(chartjs)* bound object-data expansion, read escaped parsing keys, label from original datum, strict checks by resolved keys
- *(chartjs)* unpositioned non-numeric index objects, full label texts under explicit default keys, keyed objects in schema
- *(chartjs)* keyed data rewritten by parsing keys keeps JS key order and indexed label texts
- *(chartjs)* window the absent-category mask with an index scale's min/max
- *(chartjs)* read numeric strings in object data like a linear scale
- *(datalabels)* null options, display-only checks on other charts, label line budget, updated hard-bound tests
- *(datalabels)* accept null options in strict mode, resolve padding like toPadding, order labels by dataset index
- *(model)* report the colors a windowed series is drawn with
- *(chartjs)* read a repeated numeric label bound as a category index
- *(chartjs)* keep dataset colors when the category range drops values
- *(chartjs)* add bound labels before parsing and skip repeated labels
- *(chartjs)* window violin samples with the category range
- *(chartjs)* keep the first y scale's beginAtZero off undeclared extra scales
- *(chartjs)* derive beginAtZero per extra value scale like Chart.js
- *(chartjs)* parse mixed point data like Chart.js and check each point's value scale
- *(chartjs)* reject numeric x scales on category point charts
- *(chartjs)* honor bubble pointStyle and reject log scales on category point charts
- *(chartjs)* keep spanGaps and stepped on line charts with point datasets
- *(chartjs)* hide values past the labels a dataset was parsed with
- *(chartjs)* reject scatter and bubble datasets on stacked category charts
- *(guard)* guard scatter and bubble datasets on category charts
- *(chartjs)* keep bubble line options ignored outside strict mode
- *(chartjs)* apply pointStyle to bubble datasets on point charts
- *(chartjs)* choose point-chart line styles by dataset type
- *(guard)* size point-chart markers per dataset type
- *(chartjs)* clip edge bars of a horizontal time index without offset
- *(model)* use the horizontal index offset for a time index axis
- *(chartjs)* center and clip edge bars of horizontal mixed charts without index offset
- *(chartjs)* keep horizontal line fills and model geometry in step with the lines
- *(chartjs)* step horizontal line fills like their lines
- *(chartjs)* keep spanGaps and stepped on horizontal line charts
- *(raster)* draw glyphs at each run's variation coordinates
- *(text)* shape at the variable-font default and scale huge sizes
- *(text)* never wrap shaped labels past the line box width
- *(guard)* reject value-stacked mixed charts on temporal value axes
- *(chartjs)* grow zero mixed bars down on scales below zero
- *(chartjs)* place bars by raw stack id, sum by stack || type
- *(chartjs)* carry minBarLength into later stacked mixed datasets
- *(chartjs)* empty stack ids and stack fills in stacked mixed charts
- *(chartjs)* stacked mixed zero values and border radius
- *(vegalite)* budget text lines, repeated fonts and the ellipsis
- *(vegalite)* keep overridden color fields off the base mark; temporal overlay fills
- *(vegalite)* keep the color encoding that line and point overlays share
- *(vegalite)* an encoded fill and fillOpacity reach a line's point overlay
- *(vegalite)* point and line overlays keep their own color and take encoded fill opacity
- *(vegalite)* overlays ignore the line or area mark's own opacity
- *(layout)* report the drawn marker radius in line point geometry
- *(layout)* keep stacked missing-value gaps when overlays are layered
- *(vegalite)* keep explicit fillOpacity and draw overlays above every area
- *(layout)* keep frame grid paths out of layered line marks
- *(vegalite)* keep ranged-area interpolate and closed area subpaths
- *(vegalite)* resolve category sorts by radius before taking the channel out
- *(vegalite)* tell a field named count() apart from a field-less count theta
- *(vegalite)* reject duplicate categories in radius-only arc rings
- *(vegalite)* accept a shared field-less count theta on arc text layers
- *(vegalite)* accept stack on theta counts and repeated rows under theta aggregates
- *(vegalite)* label zero arc slices and reject duplicate unstacked categories
- *(vegalite)* keep unstacked theta angles finite for huge values
- *(vegalite)* keep milliseconds in time-unit arc stack keys
- *(vegalite)* drop a shared text channel from the arc of a labelled pie
- *(vegalite)* build pie labels in data paint order
- *(vegalite)* paint arcs in data order and match text layers' inherited data
- *(vegalite)* halve radius positions only on overflow
- *(vegalite)* index arc labels once, keep huge arc values finite, optional schema keys
- *(vegalite)* keep polar text layer paint order and per-view time-unit dates
- *(vegalite)* stack time-unit arc colors by date and accept shared theta2/radius2 on labels
- *(vegalite)* bound pie label text and accept the shared order channel
- *(vegalite)* space-separated arc paths for the raster backend
- *(vegalite)* clamp arc pad asin/acos like d3-shape
- *(vegalite)* rank dashes and shapes by the parsed series names
- *(vegalite)* default symbol size and size legend for shapes
- *(vegalite)* size non-circle shapes like the square mark
- *(vegalite)* rank shapes by sorted values and share legends
- *(vegalite)* reject any color.sort with a same-field shape
- *(vegalite)* check wide integers under arbitrary_precision
- *(vegalite)* reject timeUnit on strokeDash
- *(line)* keep hidden-point geometry a Chart.js-only rule
- *(vegalite)* reject dash integers a double cannot hold
- *(vegalite)* match dash ranks across number spellings
- *(vegalite)* reject dash fields mixing types under one label
- *(vegalite)* rank dashes by the raw field values
- *(vegalite)* dash by sorted values, shared strokeDash legend, strict constants
- *(vegalite)* strokeDash review fixes
- *(vegalite)* unify integral float categories at any magnitude; check each view's stack
- *(vegalite)* stack temporal colors mixing epoch numbers and dates by time
- *(vegalite)* share time-unit label dates per data table
- *(vegalite)* share time-unit date maps per table; normalize geoshape numeric colors; numbers compare numerically
- *(vegalite)* honour time-unit orders in strict compositions; share normalized numeric colors
- *(vegalite)* total order for mixed stack values; scope time-unit keys to their views
- *(vegalite)* always sort stacks by value; accept order on a time-unit color's field
- *(vegalite)* stack temporal colors by timestamp whatever their sort
- *(vegalite)* stack time-unit colors by their derived dates
- *(vegalite)* take the stack order from the color domain unless color.sort is custom
- *(vegalite)* compare stack values by their JSON type, not their label
- *(vegalite)* sort stacks by color values, independently of color.sort
- *(vegalite)* group numerically equal category values (1 and 1.0) together
- *(vegalite)* areas reject sparse detail groups too; reword the detail error and README
- *(vegalite)* treat a null detail as absent and name detail in sparse-data errors
- *(vegalite)* check inherited fill/stroke before composed legends; keep explicit null in the typed schema
- *(vegalite)* let an encoding color value override a null mark fill/stroke
- *(vegalite)* check composed color legends per leaf after inheritance
- *(vegalite)* honor explicit null fill/stroke and accept legends on overridden colors in layers
- *(vegalite)* drop an overridden color encoding before legends and composition aggregation
- *(vegalite)* drop a color field overridden by an encoding fill/stroke value
- *(vegalite)* filled:false only moves color to the outline
- *(vegalite)* let encoding fill/stroke beat a color field; keep hollow legend swatches visible
- *(vegalite)* accept integer-valued decimal title font weights
- *(layout)* keep side-title padding on the canvas edge and stack Vega subtitles below
- *(vegalite)* reject gradient legends and document config.legend
- *(layout)* keep a squeezed x title inside the canvas and edge pads off the plot
- *(layout)* keep the plot on the canvas under very wide y labels
- accept a null axis titleFontSize and keep scatter plot width positive
- *(layout)* let the x title band shrink to nothing on tiny canvases
- *(schema)* reject axis formats and histogram axes the renderer rejects
- *(layout)* keep a wide first scatter x label inside the canvas
- *(layout)* keep a positive plot height under a huge x-axis title
- *(vegalite)* align axis schema and layout with the renderer
- *(layout)* grow the x-axis title band with its font size
- *(vegalite)* reject axis lines the layouts do not draw yet
- *(vegalite)* let an explicit zero widen a scale domain
- *(vegalite)* treat null x2/y2 as omitted when taking scales
- *(layout)* honour explicit scales on temporal line y ticks
- *(vegalite)* reject scales on non-quantitative point channels
- *(schema)* accept position scales on field-less counts
- *(vegalite)* keep timeUnit sort directions off marks without sort
- *(vegalite)* give sortable layers the timeUnit order beside rules
- *(vegalite)* reject a null type beside timeUnit where temporal is not accepted
- *(vegalite)* require a type beside timeUnit where temporal is not accepted
- *(vegalite)* sort timeUnit labels by date for explicit directions
- *(vegalite)* encode quantitative timeUnit channels as epoch milliseconds
- *(vegalite)* accept only Vega-Lite time units and bound derived values
- *(vegalite)* treat null timeUnit settings as omitted
- *(vegalite)* skip timeUnit sorts on range areas
- *(vegalite)* reject timeUnit on geoshape
- *(vegalite)* skip timeUnit sorts on temporal line, area and trail views
- *(vegalite)* only add timeUnit sorts where the drawing marks read them
- *(vegalite)* treat a null ranged bar orient as omitted
- *(vegalite)* keep divided bin steps within a fractional maxbins
- *(vegalite)* sort ranged colors in compositions; type value aggregates
- *(vegalite)* cap the bin step search; drop unbinned rows in layers
- *(vegalite)* check the row limit before dropping unbinned records
- *(vegalite)* drop unbinned records before aggregating; accept bar orient
- *(vegalite)* keep an explicit null color sort on ranged marks
- *(vegalite)* stop the bin step search when the base cannot advance it
- *(vegalite)* order ranged bar and rect colors ascending by default
- *(vegalite)* rank stacked histogram colors by the summed measure
- *(vegalite)* explicit stack, overflow-safe normalize and color sort for histograms
- *(vegalite)* honor stack on the value axis of histogram bars
- *(schema)* accept raw binned rects in the public Vega-Lite schema
- *(vegalite)* bin the tables the inheriting unit views actually use
- *(vegalite)* bin only the layer tables that inherit the binned channel
- *(vegalite)* keep bin endpoints out of layer children that re-encode the channel
- *(vegalite)* stack colored histogram bars and bound bin preprocessing
- *(vegalite)* keep the final partial bin and reject bin field collisions
- *(vegalite)* scope bins to each view's data, require base > 1, bin-capable y in x ranges
- *(vegalite)* skip the bar orientation check for ranged (binned) bars
- *(vegalite)* resolve horizontal-bar sorts from the aggregated axis
- *(vegalite)* reject bars aggregated against their orientation; keep stderr finite
- *(vegalite)* bound ci0/ci1 aggregate bootstrap work
- *(vegalite)* keep arg-extreme measures with colliding names apart
- *(vegalite)* keep mixed integer and float categories in a total order
- *(vegalite)* order large integer categories exactly
- *(vegalite)* count sorts ignore their field
- *(vegalite)* an all-null sum sort ranks as zero
- *(vegalite)* compare parsed offset and color sorts
- *(vegalite)* only the stacked value channel sums in sort defaults
- *(vegalite)* the sorted channel is never the stacked measure
- *(vegalite)* stacked sort default reads only the value channel's stack
- *(vegalite)* distinct sorts count equal numbers once
- *(vegalite)* uncolored bars sum field sorts like the unit parser
- *(vegalite)* keep temporal line/area/trail composition domains unsorted
- *(vegalite)* sort composition domains only for marks that sort standalone
- *(vegalite)* grouped bars without color follow the offset sort
- *(vegalite)* independent per-channel sort defaults; offset sort must match color
- *(vegalite)* per-channel sorts for arc and pre-aggregation, typed distinct keys
- *(vegalite)* horizontal bars use the y sort; order mixed-type domains by kind
- *(vegalite)* per-channel sorts, keep rule-like composition domains unsorted
- *(vegalite)* defer encoding sorts past aggregation, count null in distinct sorts
- *(vegalite)* treat offset-grouped bars as unstacked when sorting
- *(vegalite)* honor a disabled stack when precomputing sort orders
- *(vegalite)* address sort review findings
- *(schema)* keep sort on a horizontal bar's y after the aggregate merge
- *(vegalite)* rank string values and untyped stacked measures in sorts
- *(vegalite)* require x for range areas and accept a null x2 in the typed schema
- *(vegalite)* skip the dense categorical-bar budget for ranged bars
- *(vegalite)* align composed range areas with their parser and band x
- *(vegalite)* align composed ranged bars/rects with their parser and band x
- *(vegalite)* keep crossing range-area boundaries and zero on both composed axes
- *(vegalite)* accept range-area endpoints in either order and keep zero when composed
- *(vegalite)* accept null and composed bar offset channels
- *(vegalite)* infer horizontal bar scale types in shared composition scales
- *(vegalite)* reject bar stack on the band channel in strict mode
- *(vegalite)* swap composition scale domains for horizontal bars
- *(vegalite)* keep explicit null bar stack across schema round-trip
- *(vegalite)* overflow-safe bar normalize and typed bar stack schema
- *(vegalite)* keep bar band offset within shared x scales
- *(vegalite)* stack color bars by default and center bar bands
- escape SVG path data and ignore inherited Builder format
- *(chartjs)* bound dataset fill layout work
- *(vegalite)* include fallback font in text budget
- *(vegalite)* bound text font expansion
- *(vegalite)* bound sparse bar expansion
- *(line)* match Chart.js dense-line drawing and inspect geometry
- *(vegalite)* update tick schema and clippy
- *(vegalite)* reject tick category type collisions
- *(vegalite)* preflight composed tick domains
- *(vegalite)* honor shared tick scales
- *(vegalite)* include rule endpoints in category checks
- *(vegalite)* reject ambiguous rule categories
- *(vegalite)* bound rule stroke dash expansion
- *(vegalite)* validate composed rule leaves strictly
- *(vegalite)* honor rule endpoint and style semantics
- *(vegalite)* resolve text mark scales and limits
- *(vegalite)* render boxplot axis and outlier styles
- use clippy-compatible path chunks
- preserve nested composition legends
- satisfy clippy lint in composition test
- satisfy current clippy lint
- align Vega-Lite composition layers
- *(vegalite)* keep shared guides and composite marks
- *(vegalite)* preserve composition legend resolution
- *(vegalite)* satisfy composition clippy checks
- *(vegalite)* reject Unicode whitespace in image URLs
- *(vegalite)* align image mark schema and rendering
- *(vegalite)* address PR review feedback
- *(vegalite)* resolve error mark review findings
- *(chartjs)* bound dataset borderDash length
- *(violin)* bound offscreen geometry for extreme strokes
- *(vegalite)* compact trail storage and refresh wasm schema
- *(chartjs)* resolve CI lint and wasm formatting
- *(chartjs)* address title review findings
- *(scene)* intersect group and clipped-circle masks
- *(chartjs)* bound title and subtitle text
- *(scene)* preserve translated clipped circles
- *(vegalite)* guard stacked area dimensions
- *(vegalite)* prioritize area point rejection
- *(vegalite)* reject point overlays on area
- *(vegalite)* constrain point size schema type
- normalize pie angles and skip empty labels
- render overfull pie circumferences
- align violin groups with temporal categories
- count empty violin groups in input limits
- preserve horizontal violin timeseries scale
- honor violin axis scales and raster bounds
- retain large violin stroke extents
- preserve violin strokes at hard bounds
- clip violin rendering to plot bounds
- *(wasm)* enforce slim font behavior
- *(mixed)* align labels with decimated marker radius
- *(chart)* address temporal review findings
- *(chart)* preserve exact compact tick decimals
- *(chart)* use scientific labels for tiny compact ticks
- *(chart-server)* preserve compact tick precision
- *(chartjs)* bound tick label rendering
- *(chartjs)* preserve stepSize tick spacing
- *(chartjs)* honor linear tick option semantics
- *(chartjs)* scope default tick limit to chartjs axes
- *(chartjs)* retain markers when showLine is false
- *(chartjs)* preserve permissive bar parsing
- *(chartjs)* align cubic mode null validation
- *(chartjs)* cover mixed monotone interpolation
- *(chartjs)* preserve stacked line gaps
- *(chartjs)* honor stacked line value axis
- *(layout)* include stacked lines in log domains
- *(vegalite)* reject ignored interpolate on categorical area
- *(chartjs)* handle narrow arc and cutout boundaries
- *(chartjs)* preserve finite cutout schema boundary
- *(chartjs)* align pie corner limits and cutout schema
- *(chartjs)* skip arcs for oversized pie spacing
- *(schema)* restrict pie arc options to pie charts
- *(chartjs)* ignore clipped stack tails when rounding
- *(chartjs)* validate bar radius only on bar datasets
- *(chartjs)* satisfy clippy for rounded bars
- *(chartjs)* preserve rounded stack endpoints
- *(chartjs)* skip min lengths outside axis bounds
- *(chartjs)* carry minimum bar length through stacks
- *(chartjs)* place short bar labels by value sign
- *(chartjs)* keep mixed dataset bar slots aligned
- *(chartjs)* align fills to target series geometry
- *(chartjs)* align area fills with line geometry
- *(chartjs)* accept fractional dataset order
- center horizontal legend title baseline
- keep styled legend text out of prim storage
- *(chartjs)* widen degenerate log domains downward
- *(chartjs)* support stacked logarithmic bars
- *(layout)* skip clipped stacked bar labels
- *(layout)* clip data to hard axis bounds
- *(chartjs)* honor axis min and max bounds

### Other

- complete the data.url example and name what --data-root leaves out
- Merge pull request #601 from fulgur-rs/claude/project-thread-qh10h9
- Merge remote-tracking branch 'origin/main' into claude/project-thread-qh10h9
- Keep line breaks out of default Vega-Lite titles
- Support Vega-Lite legend and facet titles of several lines
- Merge pull request #598 from fulgur-rs/claude/project-thread-qh10h9
- Merge remote-tracking branch 'origin/main' into claude/project-thread-qh10h9
- Keep legends horizontal whichever view leaves the side to the config
- Count the views of a facet with data, and keep the direction of the first legend
- Size shared color bars by the first view that has the legend
- Merge pull request #593 from fulgur-rs/claude/project-thread-qh10h9
- Merge pull request #592 from fulgur-rs/claude/project-thread-5ty8gl
- a boxplot's log range joins the user and suggested bounds first
- a boxplot's log range follows LogarithmicScale at 0 and one value
- a boxplot draws on a logarithmic value scale
- Merge pull request #590 from fulgur-rs/claude/project-thread-5ty8gl
- size the y category labels unrotated for auto-skip
- a horizontal chart auto-skips its category labels
- a bar chart's time axis draws its grid between the ticks
- reserve label room for a lone category at the scale edge
- a lone horizontal category spans its scale over one value for annotations
- horizontal bars honour y.offset false; a lone category sits at the scale start
- Merge pull request #585 from fulgur-rs/claude/project-thread-qh10h9
- draw the y axis lines after every x grid line
- tidy the y axis border docs and snapshot headers
- vertical value scales draw their border line
- Chart.js financial: a root null option stops resolution too
- Chart.js financial: a null option stops resolution; text widths convert as JS numbers
- Merge pull request #583 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #579 from fulgur-rs/claude/project-thread-qh10h9
- Chart.js financial: order data labels by each datum's index in its own dataset
- Chart.js financial: chartjs-plugin-datalabels on candlestick / ohlc charts
- Chart.js financial: null dataset scopes pass strict mode as they pass the schema
- Chart.js financial: own options schema with the financial option scopes
- Document what the Chart.js parser limits cover
- Add chartjs::parse_with_limits; the financial data slot cap follows max_total_data_points
- Use the Scope alias throughout; check up colors layer under the nearest scope
- Name the option scope type
- Resolve Chart.js financial element options through datasets.<type> and the root options
- Merge pull request #576 from fulgur-rs/claude/project-thread-5ty8gl
- Skip the crossing rule when both user x bounds are set
- Resolve user x bounds crossing the financial placeholder range as Chart.js does
- Read a financial datum at -0 as timestamp 0
- Apply each suggested x bound to its own end of the financial placeholder range
- Merge remote-tracking branch 'origin/main' into claude/project-thread-5ty8gl
- Financial placeholder range: log y a decade below the max; suggested x bounds widen the table ends
- Keep financial time scales off the 0..1 table ends; assert the clipped short candle
- Span Chart.js financial scales 0..1 for datasets with fewer than two data
- Cap Chart.js category y labels of matrix charts by maxTicksLimit; list matrix model colors by datum
- Follow date-fns month differences and year labels; sample time y labels
- Look up kept time y ticks by binary search
- Auto-skip reversed Chart.js time y axes in drawn order
- Lay out reversed Chart.js time x labels in drawn order
- Read chart labels on the time scales of scatter charts
- Fit a Chart.js time y axis to the labels auto-skip keeps
- Tick Chart.js time axes of scatter charts like TimeScale
- Merge pull request #570 from fulgur-rs/claude/project-thread-5ty8gl
- Bin overlaid lines after their transform, and read null options
- Bin the numbers of a layer before its own transform
- Register the tests of colors from bins
- Keep records without a number when colors come from bins
- Color Vega-Lite marks by the bins of a field
- Merge pull request #569 from fulgur-rs/perf/vegalite-row-pipeline
- *(vegalite)* cover the shared records of repeated and aggregated views
- *(vegalite)* name bins once and count distinct values only for that sort
- *(vegalite)* lend the views of a composition their data instead of a copy each
- *(vegalite)* read the records of composed and aggregated views without copying them
- Round bounded linear ticks out to the widened spacing
- Merge pull request #565 from fulgur-rs/test/single-binary
- Merge pull request #564 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #561 from fulgur-rs/claude/project-thread-qh10h9
- Reject number text whose spelling only some channels can keep
- Read number text as numbers where other channels need it
- Reject blank text as the color of a trail
- Keep the quantiles and transforms of path colors written as text
- Color Vega-Lite lines, areas, rules and ticks by numbers and dates
- Merge pull request #560 from fulgur-rs/claude/project-thread-qh10h9
- Merge pull request #559 from fulgur-rs/claude/project-thread-5ty8gl
- Test that one annotation takes a scope that many could not
- Let an element scope's type pick the drawn shape, as the plugin does
- Keep an annotation's type when filling from its element scope
- Bound element scope copies and check their scale ids
- Read chartjs-plugin-annotation element scopes
- Shadow curved-line heads and box/ellipse labels like the plugin
- Draw chartjs-plugin-annotation shadows
- Merge pull request #555 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #554 from fulgur-rs/claude/project-thread-fp51rw
- Take the range of any view an axis merges with, and set the widths of lines by category
- Set the ranges of sizes, opacities and widths in config.scale
- Merge pull request #547 from fulgur-rs/claude/project-thread-fp51rw
- Draw chartjs-plugin-annotation on scatter and bubble charts
- Stroke a flat ellipse annotation as a line like canvas
- Draw pointStyle false as a circle and start dashes where the plugin does
- Draw point, ellipse and polygon annotations like chartjs-plugin-annotation
- Test that display:false takes a scale out of the side box count
- Chart.js legend: only display:false hides a scale from vBoxMaxWidth
- Clarify the stretched marker doc and test rectRounded and rotated lines
- Chart.js legend: pointStyleWidth stretches the dataset's point style
- Merge pull request #546 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #543 from fulgur-rs/claude/project-thread-qh10h9
- Merge pull request #545 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #541 from fulgur-rs/claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' and address review comments
- Merge pull request #526 from fulgur-rs/claude/project-thread-qh10h9
- Merge pull request #527 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #521 from fulgur-rs/claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge branch 'main' of https://github.com/fulgur-rs/fulgur-chart into claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge pull request #518 from fulgur-rs/claude/project-thread-fp51rw
- Merge pull request #514 from fulgur-rs/claude/project-thread-5ty8gl
- Gate datalabels SVG assertions on the default font
- Outline bold datalabels around the emboldened glyph; keep tiny blur kernels finite
- Scale datalabels shadows by the alpha of what casts them; harden the blur
- Cast Chart.js datalabels text shadows with textShadowBlur and textShadowColor
- Publish datalabels textStrokeColor and textStrokeWidth in the Chart.js schema
- Outline Chart.js datalabels text with textStrokeColor and textStrokeWidth
- Publish datalabels display 'auto' and named labels in the Chart.js schema
- Skip the bounds shortcut for zero-size datalabels frames at any rotation
- Copy only the datalabels options labels read; match the plugin on zero-size frames
- Hide overlapping Chart.js datalabels with display 'auto' and draw named labels
- Place Chart.js pie, doughnut and polarArea datalabels with the plugin's arc positioner
- Label scatter points past the axis range where they would be
- Draw chartjs-plugin-datalabels labels on scatter, bubble and radar charts
- Merge pull request #509 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #506 from fulgur-rs/claude/project-thread-fp51rw
- Merge pull request #502 from fulgur-rs/claude/project-thread-fp51rw
- *(vegalite)* build the keys of the axis title tests field by field
- *(vegalite)* derived bins in the unit tests of axis titles
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge pull request #503 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #499 from fulgur-rs/claude/project-thread-qh10h9
- Merge remote-tracking branch 'origin/main' into HEAD
- Merge pull request #497 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #494 from fulgur-rs/claude/project-thread-qh10h9
- Merge pull request #482 from fulgur-rs/claude/project-thread-qh10h9
- Merge pull request #491 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #489 from fulgur-rs/claude/project-thread-fp51rw
- Merge pull request #486 from fulgur-rs/claude/project-thread-fp51rw
- Merge pull request #483 from fulgur-rs/claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Clip paths over bins, and keep the colors of reordered bars
- Take both kinds of scales on the continuous x of paths
- Merge remote-tracking branch 'origin/main' into claude/project-thread-fp51rw
- Follow Vega-Lite in selection values, rule starts and rounded layers
- Support Vega-Lite discrete and temporal position scales
- Merge pull request #477 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #471 from fulgur-rs/claude/project-thread-q6boyr
- Merge remote-tracking branch 'origin/main' into claude/project-thread-q6boyr
- Merge branch 'main' into claude/project-thread-q6boyr
- Merge branch 'main' of https://github.com/fulgur-rs/fulgur-chart into claude/project-thread-q6boyr
- Merge pull request #468 from fulgur-rs/claude/project-thread-5ty8gl
- Parse and filter extra x scale datasets as linear
- Merge main: drop the removed vega_overhang field
- Merge remote-tracking branch 'origin/main' into claude/project-thread-5ty8gl
- Merge pull request #465 from fulgur-rs/claude/project-thread-fp51rw
- Merge pull request #467 from fulgur-rs/claude/project-thread-3bbant
- Merge remote-tracking branch 'origin/main' into pr2
- Merge remote-tracking branch 'origin/main' into pr2
- Require as, meter the rates of averages and read every part of a window
- Use a transform that stays unsupported in the tests of errors
- Merge remote-tracking branch 'origin/main' into claude/project-thread-3bbant
- Support the Vega-Lite transforms that aggregate, reorder and reshape records
- Keep values, gaps and ranges of datasets on scales that do not stack
- Keep unset stacked per scale on line charts; check temporal stacking per scale
- Stack each Chart.js value scale by its own stacked setting
- Center default Chart.js bars in their slot like Chart.js
- publish data as a schema alternative to tree; round like Math.round
- Skip treemap cells whose pixels are not finite
- Match chartjs-chart-treemap 5 layout and defaults for Chart.js treemaps
- count hidden datasets, first-render line overflow, negative radii
- keep room for overflowing points (layout.autoPadding)
- Cut doughnut rotation extents at one turn like Chart.js
- Size Chart.js pie and doughnut rings like DoughnutController
- Draw Chart.js line tension curves with splineCurve control points
- Honor ticks.major.enabled: false when auto-skipping log axes
- Drop a needless borrow
- Format scientific labels from the shortest decimal of the value
- Intl digits for formatted log labels, titled model axes
- Format reversed log axes in the reversed tick order
- Log axes: overflow fallback, reversed autoSkip, merged ticks.format
- Run log autoSkip even when every tick fits
- Regenerate log ticks over the widened bounds like Chart.js layout
- Ignore non-positive log bounds, match V8 Math.pow and Intl digits
- Chart.js logarithmic ticks, labels and digit grouping
- Offset the category grid of vertical boxplot and violin charts
- Keep the axis border on the global border color; offset horizontal violin grid
- Chart.js category grid offset and axis border color
- Merge pull request #448 from fulgur-rs/claude/project-thread-5ty8gl
- Financial charts: element-scope borderWidth 0 leaves the legend unoutlined
- Financial charts: legend box uses the resolved border width
- Financial charts: keep an explicit x.stacked false
- Financial charts: keep y scale type check, name element scope in errors
- Financial charts: unstacked y with stack ids, per-member color scopes
- Financial charts: clip by stroke extent, keep log positions below min
- Financial charts: no data labels yet
- Merge main; financial charts accept parsing: false and keep timestamps
- Merge remote-tracking branch 'origin/main' into claude/project-thread-5ty8gl
- Financial charts: read low / high back by value
- Financial charts: only the x and y scales
- Financial charts: datasets stay on the x / y scales
- Financial charts: numeric x bounds only, no stacked scales
- Financial charts: visible-only time axis, x-bounded value range, grid cap
- candlestick and OHLC charts (chartjs-chart-financial)
- Generate every time step up to Chart.js's limit
- Offset the time index scale of bar charts by default
- Keep a lone time bound when there is no data
- rebaseline instrbench on main's CI numbers
- Merge remote-tracking branch 'origin/main' into claude/project-thread-5ty8gl
- Honor maxTicksLimit in auto-skip and keep data ticks to data
- Keep only the tick length on a time axis without ticks
- Fix empty time axes, timeseries tables and even major spacing
- Port Chart.js time scale ticks, labels and offsets
- Merge pull request #442 from fulgur-rs/claude/project-thread-5ty8gl
- Map annotation values past a log scale minimum without flooring
- Skip annotation types fulgur does not draw instead of drawing lines
- Resolve annotation options in the plugin's order and widen time index scales
- Merge remote-tracking branch 'origin/main' into claude/project-thread-5ty8gl
- Draw chartjs-plugin-annotation line, box and label annotations
- Merge pull request #437 from fulgur-rs/claude/project-thread-qgxe1b
- Merge pull request #438 from fulgur-rs/claude/project-thread-5ty8gl
- Stretch point-style legend markers to pointStyleWidth
- Clip a chart with a canvas-wide legend at the canvas, not the title viewport
- Format the legend layout test
- Chart.js legend: clip thick outlines, refit chart-area legends to their span
- Lay out Chart.js legends like the Chart.js legend box
- Merge pull request #433 from fulgur-rs/claude/project-thread-0u5ovl
- Merge pull request #423 from fulgur-rs/claude/project-thread-qgxe1b
- Merge main into the composition frame branch
- Merge remote-tracking branch 'origin/main' into claude/project-thread-jko38t
- Merge branch 'main' into claude/project-thread-6gyn9k
- Merge pull request #417 from fulgur-rs/claude/project-thread-xtsjah
- Merge pull request #430 from fulgur-rs/claude/project-thread-l7fe1k
- Merge pull request #429 from fulgur-rs/claude/project-thread-5ty8gl
- Colors plugin standing down: empty or unparsed colors take the default
- Colors plugin off: treat null colors as unset, grey boxplot/violin
- Colors plugin: recolor horizontal violins, grey outlabeled pies when off
- Colors plugin: review fixes
- support the Colors plugin options and its palette counter
- Merge pull request #419 from fulgur-rs/claude/project-thread-5ty8gl
- Merge remote-tracking branch 'origin/main' into claude/project-thread-5ty8gl
- Merge main into the composed legends branch
- Merge main into the composed legends branch
- Merge main into claude/project-thread-l7fe1k
- Merge branch 'main' into claude/project-thread-xtsjah
- Leave the view all the room a fitting title does not need
- Cut titles that squeeze the view and check config.padding always
- Keep an output size from failing on a title past the image limit
- Report framing errors when the chart size is checked
- Check the framed image size and keep views from shrinking under titles
- Merge the legends of main into the fitted canvas
- Merge branch 'main' into claude/project-thread-qgxe1b
- Merge branch 'main' into claude/project-thread-qgxe1b
- Merge branch 'main' into claude/project-thread-l7fe1k
- Merge branch 'main' into claude/project-thread-l7fe1k
- Merge pull request #399 from fulgur-rs/claude/project-thread-qgxe1b
- Expect a nested layer's step on every view of the shared scale
- Check where bars start in the view and how wide grouped steps are
- Share view sizes and steps along shared Vega-Lite scales
- Size ranged bars and rects from the shared band
- Fill shared bands with layered bars and draw bars in upper layers
- Follow offset-bar padding in boxplot, rect, tick and error-mark layers
- Place Vega-Lite bars and lines on band and point scales
- Size untyped position fields as nominal, like Vega-Lite
- Keep a nested concat's own shared counts when the parent shares other channels
- Keep a nested layer's first step request when it is resized
- Carry shared concat sizing into nested concats, steps and independent layers
- Size concat views from their shared discrete domains
- Offset nested layer plots by their title and gutter when fitting
- Redistribute concat sizes past the minimum; honor caller limits; fit arcs in concats
- Treat null position channels as missing when sizing views
- Grow probes clamped to 1 px; resolve oversized compositions for overrides
- Compare composition sizes up to float error only
- Reject output sizes a composition cannot shrink to
- Resize whole Vega-Lite compositions to requested output sizes
- Keep fitting layers whose probe plots don't overlap yet
- Grow clamped canvases geometrically; keep title bands in inspect sizes
- Measure inspect geometry on the resolved canvas; validate server overrides last
- Leave unresolvable views alone under partial output overrides
- Fit nested layers in their cell and size views like the renderers count
- Pass resolved step sizes to mark parsers and count x2/y2 categories
- Keep nested layer outer sizes and accept step sizes in the typed schema
- Apply whole-image overrides to Vega-Lite lines and measure inspect with its font
- Size untyped numeric fields as continuous and keep title bands on resolve
- Size layer views by the shared domain and accept step sizes in compositions
- Measure output-size overrides with the rendering font
- Update geoshape expectations for the Vega-Lite view size
- Size Vega-Lite views like Vega-Lite
- Always clip curved Chart.js lines
- Count a hidden first ring's colors toward the color limit
- Clip curved lines at hard x bounds too
- Keep a hidden first ring's colors in pie legends
- dataset clip variant of the label-bound cap test
- *(layout)* share the Chart.js overflow helpers with line.rs
- Merge pull request #393 from fulgur-rs/claude/project-thread-5ty8gl
- update instrbench baseline for outlined line points
- update membench baseline for outlined line points
- *(chartjs)* limit the skipNull slot table to the labelled categories
- *(chartjs)* keep running stack sums for zero and floating bars
- *(layout)* bridge value-stacked fill targets once per series
- *(chartjs)* build datalabel texts only when labels are shown
- *(datalabels)* measure with the test font so the suite runs without default-font
- *(chartjs)* make the category window value-scale test tell full from windowed data
- move vegalite temporal_line_tests below the items it follows
- Merge pull request #379 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #378 from fulgur-rs/claude/geo-optional-feature
- Fail an explicit geoshape golden update without the geo feature
- Make geoshape rendering an optional `geo` feature
- Size canvas time-axis edge room from the ticks drawn over the plot
- Size time-axis edge room from the formatted tick labels
- Reserve aligned edge room for time x labels
- Support Chart.js ticks.align on horizontal and vertical axes
- Support Chart.js ticks.mirror and ticks.crossAlign on vertical axes
- Reserve glyph rise and full right overhang in plot-area scenes
- Measure every kept label for plot-area edge room
- Fit every edge label in plot-area scenes; floor negative-rotation band
- Keep the whole turned label band in plot-area scenes
- Keep turned Chart.js edge labels inside plot-area scenes
- Rotate and auto-skip Chart.js category x labels
- Keep the tick length in Chart.js label spacing when the grid is hidden
- Update the memory baseline and WASM stamp fixture for tick marks
- Support Chart.js ticks.padding and draw tick marks by default
- Fit a vertical mixed chart's y scale to its data when no bar dataset uses it
- Widen negative-grace scales over the data in inspect models, sparklines, error marks and violins
- Build negative-grace ticks over the shrunk range and keep the data in view
- Support Chart.js scale grace on linear axes
- Round and label zero bars the way minBarLength grows them
- Swap horizontal edge-label padding on a reversed value axis
- Follow reversed scales in mixed bar labels and scatter edge padding
- Place bar data labels at the visual end on reversed scales
- Format the reverse tests
- Grow minBarLength and round bar ends along a reversed value scale
- Support Chart.js scale reverse on value and scatter axes
- Merge pull request #362 from fulgur-rs/claude/project-thread-5ty8gl
- Keep plot-area sized plots below a top legend
- Keep large vertical tick labels inside plot-area sized scenes
- Reserve tick label room before the x title band
- Keep large tick labels clear of the legend and title, and on horizontal bars
- Keep large vertical tick labels inside the canvas
- Support Chart.js scale display and tick label display, color and font size
- *(chartjs)* check the clip spans the whole plot
- Merge pull request #358 from fulgur-rs/claude/project-thread-5ty8gl
- Merge pull request #355 from fulgur-rs/claude/project-thread-5ty8gl
- *(raster)* share one measurer and skip font memcmp in render_text
- *(raster)* collection faces keep advance and outline on one location
- *(raster)* huge text sizes rasterize at the requested size
- Merge origin/main (chartjs bar painting, utoipa 6) into shodo branch
- Merge origin/main into shodo text measurement branch
- Place stacked bars by stack id across value axes
- Count scales created by undeclared yAxisIDs when picking the stacking scale
- Take chart-wide stacking from the first value scale a dataset uses
- Keep the line plot its minimum width after edge label room
- Ignore unused value scales in the strict stacking agreement
- Treat null scales as absent; degrade temporal extra scales leniently
- Take value stacking from the first declared y scale
- Limit implicit stack fills to lines on the same value axis
- Parse extra-axis values as numbers; keep plot width beside right axes
- Borrow the target axis scale when resolving fill points
- Stack both value axes in the per-axis stack test
- Map fill targets through their own axis; require shared stacking
- Support Chart.js multi-axis value scales
- Check time-unit text mark positions, not only tick order
- Cap shared color unions by max_series; tighten the array budget test
- Budget text array lines as they are formatted; sort time-unit text positions
- Stop shared domain unions at max_categories while merging
- Bound shared position domains before copying them
- Share the formatted text budget across composition children
- Check shared category labels and text line extents
- Check formatted text bytes as each label is made
- Tighten text line budgets and lineBreak arrays
- Note why an empty text ellipsis uses the default
- Give temporal point and text layers a time domain
- Bound and index point-scale categories
- *(vegalite)* check the area's own fill, not any red in the SVG
- *(vegalite)* check the overlays are drawn before checking their style
- *(vegalite)* use as_chunks for pixel iteration
- *(vegalite)* check arc slices in WebP output too
- *(vegalite)* render the constant-symbol size legend
- use sort_by_key
- collapse nested if in stack comparator
- Merge pull request #329 from fulgur-rs/claude/project-thread-5ty8gl
- *(vegalite)* pass the stacked flag into composition sorting
- Merge remote-tracking branch 'origin/main' into claude/project-thread-5ty8gl
- *(vegalite)* cover boolean and non-string bar stack values
- Merge pull request #243 from fulgur-rs/claude/sec-materialization
- Merge pull request #240 from fulgur-rs/claude/sec-vega-composition-legends
- Merge pull request #248 from fulgur-rs/claude/sec-informational
- Merge pull request #247 from fulgur-rs/claude/sec-svg-path-node-proto
- *(svg)* cover path-data escaping for every path primitive
- Bound composition-wide Vega-Lite stroke dash expansion
- Bound Vega-Lite stroke dash expansion
- Bound nested group clip-mask memory
- *(frontend)* reuse decoded JSON and avoid repeated strict parsing
- *(line)* retain Chart.js fast-path license notice
- Merge pull request #206 from fulgur-rs/fix/fulgur-chart-qyrr-title-font-limits
- use bundled test font without default font
- Merge pull request #218 from fulgur-rs/feat/fulgur-chart-gth-rule
- *(vegalite)* simplify rule line test type
- use embedded font in no-font builds
- Merge pull request #212 from fulgur-rs/perf/linear-stacked-endpoints
- *(bar)* detect stacked endpoints in a single reverse pass
- *(vegalite)* include size encoding in support list
- *(vegalite)* document errorbar and errorband marks
- *(vegalite)* add error mark examples and goldens
- *(vegalite)* refresh temporal trail golden
- *(vegalite)* index trail sparse validation
- *(vegalite)* aggregate trail data in one pass
- *(raster)* skip redundant nested clip masks
- *(chartjs)* cover title and subtitle rendering
- Merge pull request #202 from fulgur-rs/feat/kjx-tick-fields
- Merge pull request #201 from fulgur-rs/feat/fulgur-chart-312-geoshape
- share RGBA fixture with Rust
- add decimated sparkline fixture
- cover horizontal linear baseline at hard bounds
- stabilize vertical log stack fixture
- cover vertical stacked log labels
- *(scale)* centralize log axis tick adaptation
- cover temporal line logarithmic y axis
- allow targeted golden PNG updates
- *(bar)* limit stacked endpoint scan to category
- box violin clip rectangle
- satisfy workspace clippy checks
- add violin examples and golden coverage
- *(chart)* reduce temporal parser allocations
- box optional dataset line styles
- *(chartjs)* assert monotone ignores tension
- *(chartjs)* cover stacked fill target gaps
- *(chartjs)* keep pie options allocation compact
- *(chartjs)* cover pie geometry edge paths
- *(chartjs)* assert parsed bar geometry values
- Reuse stack domain accumulators
- Add Chart.js stack group IDs
- *(chartjs)* skip empty dataset area fills
- *(chartjs)* index area fill target ranges
- *(chartjs)* cache span gap fill targets
- *(chartjs)* scan fill geometry linearly

## [0.1.21](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.20...fulgur-chart-cli-v0.1.21) - 2026-08-30

### Other

- *(vegalite)* end-to-end stacked area coverage + example

## [0.13.2](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.13.1...fulgur-chart-v0.13.2) - 2026-08-30

### Added

- *(vegalite)* parse mark:"area", wire stacked + Series.area
- *(schema)* Vega-Lite area mark types (temporal + categorical)
- *(layout)* stacked area geometry (line.rs)
- *(layout)* stacked y-domain for ChartKind::Line
- *(layout)* render logarithmic x-axis for horizontal bar
- *(layout)* render logarithmic y-axis (major/minor grid, log-aware labels)
- *(num)* add fmt_num_log for wide-magnitude logarithmic tick labels
- *(layout)* compute logarithmic axis domain (zero substitution, negative exclusion)
- *(scale)* add log_ticks (major/minor decade tick generation)
- *(frontend)* parse scales.{x,y}.type=logarithmic into ScaleKind, mask negatives
- *(schema)* accept options.scales.{x,y}.type as an opaque string
- *(ir)* add ScaleKind::{Linear,Logarithmic} to AxisSpec (no behavior change)
- *(chart)* render gapped and stepped line series
- *(chartjs)* parse line gap and step options
- *(chartjs)* draw categorical x-axis grids
- *(line)* add monotone interpolation
- *(layout)* render temporal Vega-Lite axes
- *(vegalite)* convert temporal lines to positioned IR
- *(schema)* type Vega-Lite temporal line options
- *(vegalite)* add deterministic temporal scales
- *(ir)* add positioned line contracts
- *(schema)* accept documented Chart.js v1-noop axis fields
- *(layout)* apply axis styling to scatter/bar-horizontal/boxplot
- *(layout)* render x-axis title and expand plot bottom
- *(layout)* render y-axis title (rotated) and expand plot_left
- *(layout)* honor AxisBorder and grid.draw_ticks in draw_frame
- *(layout)* honor AxisGrid display/color/line_width in draw_frame
- *(chartjs)* wire scales.{x,y}.{title,grid,border} into IR
- *(chartjs)* add axis_title_from/axis_grid_from/axis_border_from helpers
- *(scene)* add dash pattern support to Prim::Line
- *(ir)* add AxisTitle/AxisGrid/AxisBorder sub-structs
- *(schema)* swap AxisOptions title/grid to typed structs, add border
- *(schema)* add typed AxisTitle/GridLine/AxisBorder options

### Fixed

- *(line)* apply series step_mode to stacked area's near edge too
- *(vegalite)* strict mode must reject background/config on categorical area
- *(vegalite)* note is_area/temporal_line ordering is not load-bearing
- *(vegalite)* temporal area strict mode must accept title/scale
- *(layout)* document log-scale + stacked Line/Area gap, file tracker
- *(schema)* document why MarkAreaObject stays a single type
- *(layout)* stacked data-label OOB panic and line_points/build parity
- *(layout)* correct value_domain stacked-branch comment
- *(ir)* correct stacked doc-comment citation, tighten two assertions
- *(clippy)* replace chunks_exact(4) with as_chunks for clippy 1.98
- *(ci)* satisfy Rust 1.98 Clippy
- *(scale)* cap log_ticks_within tick count with MAX_TICK_INTERVALS
- *(scale)* cap log_ticks tick count with MAX_TICK_INTERVALS
- *(chartjs)* map logarithmic axes against the tight data domain, not decade-rounded ticks (P1)
- *(chartjs)* address 3 log-scale review findings on PR #144
- *(layout)* treat zero as a gap (not a floor-clamped point) on logarithmic lines
- *(layout)* apply beginAtZero to logarithmic axes when min sits on a decade boundary
- *(layout)* make data-label formatting scale-aware for logarithmic axes
- *(layout)* honor suggested_min/suggested_max when a log axis has no positive data
- *(num)* switch fmt_num_log to scientific notation beyond a magnitude threshold
- *(layout)* dim minor gridlines on logarithmic axes for readability
- *(frontend)* reject logarithmic value axis combined with stacked bars
- *(model)* report logarithmic axes correctly in ChartModel introspection
- *(layout)* compute stacked horizontal data-label midpoint in pixel space
- *(layout)* correct false invariant in log_value_domain overflow comment
- *(scale)* correct misleading overflow comment on log_ticks exponent clamp, document invariants
- *(chartjs)* keep narrow horizontal plots inside canvas
- *(chartjs)* preserve horizontal plot width for narrow layouts
- *(chartjs)* handle horizontal tick edge padding
- *(chartjs)* keep horizontal tick labels inside canvas
- *(chart)* align stepped geometry and allocation
- *(chart)* correct stepped line corners
- *(chartjs)* reject ignored line options
- *(chartjs)* reject line options for mixed charts
- *(chart)* omit duplicate stepped vertices
- *(chartjs)* scope line options to line roots
- *(vegalite)* retain scatter x grids
- *(chartjs)* address categorical grid reviews
- *(chartjs)* retain grid for empty category tick
- *(chartjs)* draw horizontal bar x-axis border
- *(temporal)* select millisecond ticks by target
- *(scale)* align deduplicated tick steps
- *(model)* align supported legend counts
- *(layout)* contain aligned plot titles
- *(scale)* expand extreme singletons inward
- *(temporal)* bound generated ticks
- *(guard)* validate effective marker radii
- *(layout)* scope legend title activation
- *(vegalite)* require temporal color fields
- *(vegalite)* validate line types in both modes
- *(raster)* bound marker geometry safely
- *(guard)* validate per-point radii
- *(guard)* bound explicit point radii
- *(raster)* normalize text rotation angles
- *(raster)* render rotated text
- *(scale)* interpolate extreme pixel ranges safely
- *(scale)* map extreme mixed domains safely
- *(vegalite)* validate temporal config container
- *(layout)* match D3 monotone tangents
- *(vegalite)* guard group labels before cloning
- *(vegalite)* validate temporal axis config
- *(scale)* bound Vega tick fallbacks
- *(scale)* preserve tiny Vega domains
- *(model)* omit irregular temporal step
- *(render)* preserve caller input limits
- *(layout)* contain PlotArea chart titles
- *(layout)* contain centered PlotArea x titles
- *(vegalite)* validate temporal view config
- *(vegalite)* validate temporal channel titles
- *(vegalite)* preserve temporal axis semantics
- *(vegalite)* validate non-strict grid option
- *(layout)* contain first temporal tick label
- *(line)* offset labels by marker radius
- *(vegalite)* format numeric groups like ECMAScript
- *(vegalite)* canonicalize numeric color groups
- *(vegalite)* break numeric color order ties
- *(vegalite)* preserve typed color groups
- *(vegalite)* sort numeric color domains
- *(vegalite)* reject non-finite temporal aggregates
- *(vegalite)* accept nullable temporal options
- *(layout)* contain tall PlotArea legends
- *(layout)* avoid temporal coordinate overflow
- *(vegalite)* require strict line color fields
- *(schema)* split temporal and categorical lines
- *(vegalite)* close scene boundary gaps
- *(vegalite)* address second review round
- *(vegalite)* address temporal line review gaps
- *(model)* scope plot area expansion to lines
- *(vegalite)* close temporal review gaps
- *(model)* preserve categorical line dimensions
- *(layout)* scope temporal legend titles
- *(vegalite)* bound strict validation errors
- *(layout)* 逆転ドメインは hard bound を基準に展開する
- *(layout)* データ欠如時の片側 suggestion と f64::MAX 近傍の縮退を扱う
- *(layout)* 動径比率をオーバーフロー安全にし hard max の境界リングを補う
- *(chartjs)* 非 radial チャートの scales.r を kind 確定まで生値で保持する
- *(layout)* 動径ドメイン解決を共通化し hard bound と縮退の扱いを chart.js に揃える
- *(layout)* 動径ドメインを「側ごと」に解決し hard bound を優先する
- *(raster)* fall back to solid when dash pattern exceeds tiny-skia limit
- *(raster)* double odd-length stroke dash to match SVG semantics
- *(layout)* align Y-title Start/End to Chart.js semantics (bottom-to-top read)
- *(chartjs)* allow non-x/y scale axes in non-strict mode
- *(schema)* allow unmodeled Chart.js scale fields in non-strict mode
- *(chartjs)* allow border under strict mode + strengthen axis options test

### Other

- cargo fmt
- Merge remote-tracking branch 'origin/main' into feat/vegalite-stacked-area
- *(vegalite)* end-to-end stacked area coverage + example
- *(layout)* cover the stacked area near-edge polygon close
- *(ir)* add stacked field to ChartKind::Line
- *(scale)* satisfy cargo fmt for log_ticks guard test
- *(chartjs)* update log_value_domain's begin_at_zero doc for the general decade-floor rule
- *(scale)* rename log_ticks test to match what it actually verifies
- *(golden)* add bar_logarithmic golden PNG regression case
- *(frontend)* pin scatter log-scope exclusion, tighten radial type-key error assertion
- *(frontend)* integration-level coverage for logarithmic scale parsing
- *(layout)* update stale Task-12-pending comment now that model.rs handles the sentinel
- *(scale)* update ValueScale::Log doc now that Task 9 makes it reachable
- *(num)* strengthen fmt_num_log tests per code review
- *(layout)* fix value_domain doc contract, cite fulgur-chart-bap, add widen test
- *(scale)* pin log_ticks structural invariants (bracketing, ascending order, exact powers of ten)
- *(scale)* fix MAX_LOG_DECADES value in log_ticks clamp comment (308, not 309)
- *(frontend)* cover logarithmic scale scoping for Line and Mixed chart kinds
- *(scale)* remove internal plan task-number reference from ValueScale doc comment
- *(scale)* wrap LinearScale in ValueScale (no-op for linear path)
- *(ir)* note which chart kinds consume AxisSpec.scale_kind
- *(chart)* distinguish cubic paths from grids
- *(chart)* avoid copying unstepped area points
- *(chart)* cover stepped line edge cases
- *(chartjs)* verify line option schema parity
- *(chart)* restore pie golden scope
- *(chartjs)* batch categorical x grids
- *(chartjs)* strengthen horizontal border assertions
- *(chartjs)* update horizontal bar border snapshots
- cover final patch boundaries
- strengthen final review boundaries
- *(guard)* restore marker radius boundaries
- *(layout)* cover complete legend activation frame
- *(vegalite)* cover temporal color field types
- *(raster)* cover invalid circle bounds
- *(ir)* update radial fixture after rebase
- *(vegalite)* update D3 monotone snapshot
- *(layout)* pin equal-spacing monotone path
- *(vegalite)* cover defensive scale fallbacks
- *(render)* clarify limits validation scope
- *(layout)* assert PlotArea legend text anchors
- *(vegalite)* cover typed color ordering
- *(vegalite)* cover nullable x channel type
- *(vegalite)* close review patch coverage
- *(vegalite)* cover temporal review boundaries
- *(legend)* assert right legend entries
- *(vegalite)* close dogfood patch coverage
- *(vegalite)* satisfy final clippy gate
- *(vegalite)* cover temporal dogfood parity
- *(bench)* gate PNG memory allocations
- *(bench)* define PNG memory targets
- *(radial)* 両側 hard で矛盾するドメイン指定をカバー
- Merge branch 'main' into feat/6z6-radial-scale
- Merge pull request #136 from fulgur-rs/feat/s7o-axis-styling
- final polish
- *(chartjs)* axis title/grid/border integration fixtures
- *(raster)* assert dashed line rasterizes different pixels from solid
- *(ir)* swap AxisSpec title/grid to typed sub-structs, add border
- *(schema)* cover camelCase deserialization for GridLineOptions

## [0.1.20](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.19...fulgur-chart-cli-v0.1.20) - 2026-07-14

### Other

- updated the following local packages: fulgur-chart

### Added

- *(sankey)* accept `dataset.parsing: false` as a no-op (chartjs-chart-sankey compat)

## [0.1.19](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.18...fulgur-chart-cli-v0.1.19) - 2026-07-11

### Other

- release

## [0.13.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.12.0...fulgur-chart-v0.13.0) - 2026-07-11

### Added

- *(sankey)* dataset.parsing for from/to/flow key remap
- *(sankey)* per-link color / colorFrom / colorTo overrides
- *(sankey)* accept hoverColorFrom/hoverColorTo as no-op
- *(vegalite)* add parse_with_limits API for caller-supplied InputLimits
- *(layout)* implement vega_rect grid renderer
- *(vegalite)* strict validation for mark: "rect"
- *(vegalite)* aggregate mean/sum for rect color channel
- *(vegalite)* nominal color for mark: "rect" + parse_rect_kind extraction
- *(vegalite)* parse mark: "rect" with quantitative color
- *(schema)* add Rect variant to Vega-Lite JSON Schema
- *(ir)* add ChartKind::VegaRect variant for Vega-Lite rect mark
- *(vegalite)* add Circle variant to JSON Schema (mark: "circle")
- *(vegalite)* accept `mark: "circle"` in frontend parser
- *(chart)* add decimate_segments with per-segment budget proration (fulgur-chart-vzd)
- *(chart)* decimate huge sparklines (single-segment, auto-on)
- *(chart)* advertise decimation in sparkline JSON schema (parity)
- *(scene)* add has_opaque_background() predicate (a7c)

### Fixed

- *(sankey)* collapse hoverColor if-let nesting for clippy
- *(sankey)* parsing-mapped color-key collision short-circuits color read
- *(sankey)* strict-validate parsing keys, treat null per-link color as absent
- *(vegalite)* reject non-string rect axis/color type hints in strict
- *(vegalite)* tighten strict type validation and schema for rect
- *(vegalite)* three-tier mean fallback for extreme cancellation
- *(vegalite)* address Codex round-4 review on PR #126
- *(vegalite)* add pre-allocation guard in build_rect for oversized inputs
- *(vegalite)* address Codex round-2 review on PR #126
- *(vegalite)* address AI review feedback on PR #126
- *(vegalite)* reject quantitative color with non-numeric values + polish
- *(vegalite)* apply mark-specific encoding allow-list in strict mode
- *(vegalite)* forbid extra properties on object-form mark specs
- *(vegalite)* accept `{"type": "<mark>"}` object form in all mark schemas
- *(chart)* widen LTTB budget multiply to u64 to avoid wasm32 overflow (fulgur-chart-vzd)
- *(chart)* prorate LTTB samples across gap segments (fulgur-chart-vzd)

### Other

- *(sankey)* tighten strict-typo assertion to require unknown key name
- *(vegalite)* snapshot golden for mark: "rect" heatmap
- *(vegalite)* pin unknown-mark fall-through under strict + add plan
- *(vegalite)* tighten strict allow-list review nits
- Merge pull request #124 from fulgur-rs/feat/vl-circle-mark
- *(vegalite)* pin structural shape rejection + tighten circle SVG smoke
- *(vegalite)* add SVG smoke test for mark: "circle"
- *(vegalite)* switch circle section comment to English + doc VlCircleEncoding
- *(chart)* add sparkline_large cases to membench baseline
- *(chart)* add sparkline_large decimation cases
- *(chart)* strengthen sparkline decimation tests (area fire-path, bezier-count proxy, rename)
- *(raster)* explain why f32 coverage comparison is sound (a7c review)
- pin opaque-bg zero-partial-alpha invariant (a7c)
- *(webp)* skip alpha demultiply scan on opaque background (a7c)
- *(png)* skip alpha demultiply scan on opaque background (a7c)

## [0.1.19](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.18...fulgur-chart-cli-v0.1.19) - 2026-07-10

### Other

- release

## [0.13.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.12.0...fulgur-chart-v0.13.0) - 2026-07-10

### Added

- *(sankey)* dataset.parsing for from/to/flow key remap
- *(sankey)* per-link color / colorFrom / colorTo overrides
- *(sankey)* accept hoverColorFrom/hoverColorTo as no-op
- *(vegalite)* add parse_with_limits API for caller-supplied InputLimits
- *(layout)* implement vega_rect grid renderer
- *(vegalite)* strict validation for mark: "rect"
- *(vegalite)* aggregate mean/sum for rect color channel
- *(vegalite)* nominal color for mark: "rect" + parse_rect_kind extraction
- *(vegalite)* parse mark: "rect" with quantitative color
- *(schema)* add Rect variant to Vega-Lite JSON Schema
- *(ir)* add ChartKind::VegaRect variant for Vega-Lite rect mark
- *(vegalite)* add Circle variant to JSON Schema (mark: "circle")
- *(vegalite)* accept `mark: "circle"` in frontend parser
- *(chart)* add decimate_segments with per-segment budget proration (fulgur-chart-vzd)
- *(chart)* decimate huge sparklines (single-segment, auto-on)
- *(chart)* advertise decimation in sparkline JSON schema (parity)
- *(scene)* add has_opaque_background() predicate (a7c)

### Fixed

- *(sankey)* collapse hoverColor if-let nesting for clippy
- *(sankey)* parsing-mapped color-key collision short-circuits color read
- *(sankey)* strict-validate parsing keys, treat null per-link color as absent
- *(vegalite)* reject non-string rect axis/color type hints in strict
- *(vegalite)* tighten strict type validation and schema for rect
- *(vegalite)* three-tier mean fallback for extreme cancellation
- *(vegalite)* address Codex round-4 review on PR #126
- *(vegalite)* add pre-allocation guard in build_rect for oversized inputs
- *(vegalite)* address Codex round-2 review on PR #126
- *(vegalite)* address AI review feedback on PR #126
- *(vegalite)* reject quantitative color with non-numeric values + polish
- *(vegalite)* apply mark-specific encoding allow-list in strict mode
- *(vegalite)* forbid extra properties on object-form mark specs
- *(vegalite)* accept `{"type": "<mark>"}` object form in all mark schemas
- *(chart)* widen LTTB budget multiply to u64 to avoid wasm32 overflow (fulgur-chart-vzd)
- *(chart)* prorate LTTB samples across gap segments (fulgur-chart-vzd)

### Other

- *(sankey)* tighten strict-typo assertion to require unknown key name
- *(vegalite)* snapshot golden for mark: "rect" heatmap
- *(vegalite)* pin unknown-mark fall-through under strict + add plan
- *(vegalite)* tighten strict allow-list review nits
- Merge pull request #124 from fulgur-rs/feat/vl-circle-mark
- *(vegalite)* pin structural shape rejection + tighten circle SVG smoke
- *(vegalite)* add SVG smoke test for mark: "circle"
- *(vegalite)* switch circle section comment to English + doc VlCircleEncoding
- *(chart)* add sparkline_large cases to membench baseline
- *(chart)* add sparkline_large decimation cases
- *(chart)* strengthen sparkline decimation tests (area fire-path, bezier-count proxy, rename)
- *(raster)* explain why f32 coverage comparison is sound (a7c review)
- pin opaque-bg zero-partial-alpha invariant (a7c)
- *(webp)* skip alpha demultiply scan on opaque background (a7c)
- *(png)* skip alpha demultiply scan on opaque background (a7c)

## [0.1.19](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.18...fulgur-chart-cli-v0.1.19) - 2026-07-08

### Other

- updated the following local packages: fulgur-chart

### Added

- *(decimate)* sparkline を間引き対象に追加 (単一セグメント・auto-on、`decimation.enabled:false` で無効化)
- *(decimate)* JSON schema の SparklineOptions に plugins.decimation を追加 (schema↔strict parity)

### Fixed

- *(matrix)* `options.plugins.datalabels` を matrix の schema 契約から除外 (`MatrixPlugins` 導入)。matrix は datalabels を描画しないため、schema 受理→strict 拒否のパリティ破れを解消 (sankey #87 と同型)
- *(decimate)* LTTB の samples 予算をセグメント長で按分し、gap 多数セグメント時の per-segment 予算超過を解消 (合計を samples+3×セグメント数 以下に上限化)

## [0.1.18](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.17...fulgur-chart-cli-v0.1.18) - 2026-07-01

### Added

- *(png)* 既定圧縮をライブラリ全体で Balanced に統一

### Other

- release

## [0.12.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.11.5...fulgur-chart-v0.12.0) - 2026-07-01

### Added

- *(decimate)* threshold 超過 line のマーカーを既定抑制 (pointRadius で復活)
- *(decimate)* line::build に間引きを配線 (セグメント先行分割)
- *(decimate)* JSON schema に DecimationPlugin を追加 (CommonPlugins/BarPlugins)
- *(decimate)* strict parser で options.plugins.decimation を許可
- *(decimate)* chartjs frontend で decimation を parse し IR へ解決
- *(decimate)* 設定型と発動判定 resolve / 単一セグメント間引き decimate_one を追加
- *(decimate)* LTTB デシメーションを追加
- *(decimate)* 列ごと min/max デシメーションを追加
- *(raster)* stamp cache を描画ループへ配線 + フォールバック
- *(raster)* 手書き premultiplied source-over blit
- *(raster)* B=8 サブピクセル stamp ビルダ(fill+stroke)
- *(raster)* 連続均一マーカー run 検出
- *(png)* 既定圧縮をライブラリ全体で Balanced に統一
- *(png)* demultiply 高速化 + 圧縮プリセット (fast/balanced/high)

### Fixed

- *(decimate)* Codex 指摘に対応 (単点gapのマーカー保持 / matrix schema↔strict parity)
- *(raster)* 巨大な有限座標での blit 桁あふれを i64 計算で回避 (codex review)
- *(raster)* AI レビュー対応 — 堅牢性4点
- AI レビュー対応 — compression を起動時設定に、ほか

### Other

- release
- *(decimate)* membench baseline を更新 (line_large_decimated 追加, 現行 alloc を反映)
- *(decimate)* line_points の doc コメントを修正 (build はレンダ点を独立計算・間引き)
- *(decimate)* bench 変種を追加し CHANGELOG に互換性乖離を記載
- *(decimate)* 決定性・no-op サニティ・SVG↔PNG 一致・新規 golden を追加
- *(decimate)* gap あり巨大系列の間引き回帰テストを追加し LTTB の per-segment samples を明記
- *(decimate)* schema の algorithm を enum 化し value レベルの parity を閉じる
- *(decimate)* resolve の戻り値検証を強化し lttb dispatch テストとコメントを追加
- *(raster)* WebP validly 検証を実デコードまで強化 (coderabbit review)
- Merge remote-tracking branch 'origin/main' into perf/raster-stamp-cache
- *(raster)* レビュー対応 — WebP stamp 経路の決定性 + scale=2 許容テスト
- *(raster)* stamp 経路の決定性ゲート(native↔wasm)
- Merge pull request #100 from fulgur-rs/perf/png-demultiply-fast

## [0.1.18](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.17...fulgur-chart-cli-v0.1.18) - 2026-07-01

### Added

- *(png)* 既定圧縮をライブラリ全体で Balanced に統一

## [0.12.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.11.5...fulgur-chart-v0.12.0) - 2026-07-01

### Added

- *(decimate)* threshold 超過 line のマーカーを既定抑制 (pointRadius で復活)
- *(decimate)* line::build に間引きを配線 (セグメント先行分割)
- *(decimate)* JSON schema に DecimationPlugin を追加 (CommonPlugins/BarPlugins)
- *(decimate)* strict parser で options.plugins.decimation を許可
- *(decimate)* chartjs frontend で decimation を parse し IR へ解決
- *(decimate)* 設定型と発動判定 resolve / 単一セグメント間引き decimate_one を追加
- *(decimate)* LTTB デシメーションを追加
- *(decimate)* 列ごと min/max デシメーションを追加
- *(raster)* stamp cache を描画ループへ配線 + フォールバック
- *(raster)* 手書き premultiplied source-over blit
- *(raster)* B=8 サブピクセル stamp ビルダ(fill+stroke)
- *(raster)* 連続均一マーカー run 検出
- *(png)* 既定圧縮をライブラリ全体で Balanced に統一
- *(png)* demultiply 高速化 + 圧縮プリセット (fast/balanced/high)

### Fixed

- *(decimate)* Codex 指摘に対応 (単点gapのマーカー保持 / matrix schema↔strict parity)
- *(raster)* 巨大な有限座標での blit 桁あふれを i64 計算で回避 (codex review)
- *(raster)* AI レビュー対応 — 堅牢性4点
- AI レビュー対応 — compression を起動時設定に、ほか

### Other

- *(decimate)* membench baseline を更新 (line_large_decimated 追加, 現行 alloc を反映)
- *(decimate)* line_points の doc コメントを修正 (build はレンダ点を独立計算・間引き)
- *(decimate)* bench 変種を追加し CHANGELOG に互換性乖離を記載
- *(decimate)* 決定性・no-op サニティ・SVG↔PNG 一致・新規 golden を追加
- *(decimate)* gap あり巨大系列の間引き回帰テストを追加し LTTB の per-segment samples を明記
- *(decimate)* schema の algorithm を enum 化し value レベルの parity を閉じる
- *(decimate)* resolve の戻り値検証を強化し lttb dispatch テストとコメントを追加
- *(raster)* WebP validly 検証を実デコードまで強化 (coderabbit review)
- Merge remote-tracking branch 'origin/main' into perf/raster-stamp-cache
- *(raster)* レビュー対応 — WebP stamp 経路の決定性 + scale=2 許容テスト
- *(raster)* stamp 経路の決定性ゲート(native↔wasm)
- Merge pull request #100 from fulgur-rs/perf/png-demultiply-fast

### Added

- line/area: 巨大データ（点数 > プロット幅×4）を既定で自動デシメーション（min-max）＋
  マーカー抑制。Chart.js は decimation を既定無効にするため出力が異なる（意図的な互換性乖離）。
  無効化は `options.plugins.decimation.enabled=false`、マーカー復活は `pointRadius` 明示。
  `algorithm` は `min-max`（既定）/ `lttb`。

## [0.1.17](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.16...fulgur-chart-cli-v0.1.17) - 2026-06-28

### Other

- Merge pull request #87 from fulgur-rs/feat/sankey
- Merge pull request #88 from fulgur-rs/feat/webp

## [0.11.5](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.11.4...fulgur-chart-v0.11.5) - 2026-06-28

### Added

- add render_chart_to_webp() lossless via image crate

### Fixed

- revert is_finite() guard — let +Inf scale hit area error per contract
- demultiply alpha before WebP encode, add axis limit check, fix scale Inf
- use English error messages and remove redundant as_deref()

### Other

- Merge pull request #87 from fulgur-rs/feat/sankey
- extract scene_to_pixmap() for PNG/WebP sharing
- add image crate dependency for WebP encoding

## [0.1.16](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.15...fulgur-chart-cli-v0.1.16) - 2026-06-28

### Fixed

- *(clippy)* allow mutable_key_type for FxHashSet<IStr> in stdlib patch
- *(security)* address AI review feedback on Jsonnet sandbox

### Security

- *(cli)* sandbox Jsonnet imports and disable std.parseYaml

## [0.1.15](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.14...fulgur-chart-cli-v0.1.15) - 2026-06-28

### Added

- *(cli)* support .jsonnet files in batch mode and add syntax-error tests
- *(cli)* add Jsonnet support to inspect subcommand
- *(cli)* auto-detect .jsonnet extension and evaluate via jrsonnet
- *(cli)* reject --jsonnet with file path (use .jsonnet extension instead)
- *(cli)* add --jsonnet flag and evaluate_jsonnet_snippet for stdin

### Fixed

- *(lint)* collapse nested if in CLI (clippy::collapsible_if)
- *(cli)* address Codex Review feedback
- *(cli)* guard --jsonnet in batch mode, fix tempdir isolation, add inspect flag test

### Other

- *(cli)* replace non-runnable Jsonnet stdin example
- *(cli)* fix Jsonnet help inaccuracies
- *(cli)* improve --help for Jsonnet input
- Merge pull request #82 from fulgur-rs/feat/jsonnet-input
- *(cli)* verify .jsonnet import resolution and .libsonnet direct input rejection
- *(cli)* add jrsonnet-evaluator dependency

## [0.11.4](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.11.3...fulgur-chart-v0.11.4) - 2026-06-28

### Fixed

- *(lint)* collapse nested if blocks (clippy::collapsible_if)

### Other

- Merge pull request #82 from fulgur-rs/feat/jsonnet-input

## [0.1.14](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.13...fulgur-chart-cli-v0.1.14) - 2026-06-27

### Other

- add wordCloud to supported chart types in README

## [0.11.3](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.11.2...fulgur-chart-v0.11.3) - 2026-06-27

### Added

- *(layout)* implement wordcloud archimedean spiral placement
- *(frontend)* add wordCloud parser
- *(guard)* add wordcloud word count and label byte validation
- *(schema)* add WordCloudSpec and schema roundtrip test
- *(ir)* add WordEntry and ChartKind::WordCloud
- *(scene)* add rotate_deg to Prim::Text for SVG transform support

### Fixed

- *(wordcloud)* reject multiple datasets explicitly
- *(wordcloud)* address coderabbit review
- *(wordcloud)* address AI review feedback
- *(wordcloud)* handle +90deg vertical, clarify step_idx intent
- *(guard)* tighten PCT_LEN_BOUND from 32 to 3 to avoid false positives
- *(guard)* use struct-init syntax in tests to satisfy clippy field_reassign_with_default
- *(guard)* reject outlabeledPie when aggregate expanded outlabel text exceeds limit

### Other

- *(wordcloud)* improve coverage for guard, strict mode, and layout
- add wordCloud to supported chart types in README
- *(wordcloud)* verify example spec renders end-to-end
- *(wordcloud)* add render tests and example spec
- add WordCloud stub arms to fix exhaustive match build errors
- *(svg)* add rotate_deg transform test; note raster unsupported
- *(guard)* pre-analyze outlabel template once to avoid O(N×T) in validator

## [0.1.13](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.12...fulgur-chart-cli-v0.1.13) - 2026-06-25

### Other

- updated the following local packages: fulgur-chart

## [0.1.12](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.11...fulgur-chart-cli-v0.1.12) - 2026-06-25

### Other

- updated the following local packages: fulgur-chart

## [0.1.11](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.10...fulgur-chart-cli-v0.1.11) - 2026-06-24

### Fixed

- *(schema)* add treemap variant to ChartJsSpec; README type list

### Other

- release
- Merge pull request #63 from fulgur-rs/feat/chart-cli-npm-publish
- Merge pull request #62 from fulgur-rs/feat/treemap-chart
- *(treemap)* document tree/key/groups shape and key requirement

## [0.11.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.10.0...fulgur-chart-v0.11.0) - 2026-06-24

### Added

- *(layout)* implement squarified treemap with depth color, captions, labels
- *(frontend)* parse treemap type with tree/key/groups hierarchy
- *(ir)* add TreeNode, Series.tree, ChartKind::Treemap

### Fixed

- *(treemap)* drop unsupported legend option (Codex)
- *(treemap)* handle non-finite areas; drop backgroundColor (Codex)
- *(treemap)* overflow-safe squarify; tighter caption threshold; drop border opts (Codex)
- *(treemap)* cap numeric tree rows; keep children when group cell too short (Codex)
- *(guard)* accept treemap leaf at exactly max depth (coderabbit)
- *(treemap)* address AI review (DoS guards, schema/strict parity, perf)
- *(schema)* add treemap variant to ChartJsSpec; README type list
- *(treemap)* cap groups depth to prevent parser stack overflow (DoS); guard short-rect captions

### Other

- release
- Merge pull request #63 from fulgur-rs/feat/chart-cli-npm-publish
- Merge pull request #62 from fulgur-rs/feat/treemap-chart
- *(treemap)* document tree/key/groups shape and key requirement
- *(render)* add treemap end-to-end render and snapshot tests

## [0.1.11](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.10...fulgur-chart-cli-v0.1.11) - 2026-06-24

### Fixed

- *(schema)* add treemap variant to ChartJsSpec; README type list

### Other

- Merge pull request #63 from fulgur-rs/feat/chart-cli-npm-publish
- Merge pull request #62 from fulgur-rs/feat/treemap-chart
- *(treemap)* document tree/key/groups shape and key requirement

## [0.11.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.10.0...fulgur-chart-v0.11.0) - 2026-06-24

### Added

- *(layout)* implement squarified treemap with depth color, captions, labels
- *(frontend)* parse treemap type with tree/key/groups hierarchy
- *(ir)* add TreeNode, Series.tree, ChartKind::Treemap

### Fixed

- *(treemap)* drop unsupported legend option (Codex)
- *(treemap)* handle non-finite areas; drop backgroundColor (Codex)
- *(treemap)* overflow-safe squarify; tighter caption threshold; drop border opts (Codex)
- *(treemap)* cap numeric tree rows; keep children when group cell too short (Codex)
- *(guard)* accept treemap leaf at exactly max depth (coderabbit)
- *(treemap)* address AI review (DoS guards, schema/strict parity, perf)
- *(schema)* add treemap variant to ChartJsSpec; README type list
- *(treemap)* cap groups depth to prevent parser stack overflow (DoS); guard short-rect captions

### Other

- Merge pull request #63 from fulgur-rs/feat/chart-cli-npm-publish
- Merge pull request #62 from fulgur-rs/feat/treemap-chart
- *(treemap)* document tree/key/groups shape and key requirement
- *(render)* add treemap end-to-end render and snapshot tests

## [0.1.10](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.9...fulgur-chart-cli-v0.1.10) - 2026-06-23

### Other

- updated the following local packages: fulgur-chart

## [0.1.9](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.8...fulgur-chart-cli-v0.1.9) - 2026-06-22

### Other

- add crates.io badge for the fulgur-chart library crate
- add Codecov coverage reporting for the Rust core

## [0.9.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.8.0...fulgur-chart-v0.9.0) - 2026-06-22

### Added

- split Bar.stacked into placement_stacked + value_stacked
- *(wasm)* drop usvg/resvg, depend on tiny-skia directly

### Fixed

- address AI review feedback

### Other

- add crates.io badge for the fulgur-chart library crate
- add Codecov coverage reporting for the Rust core
- cargo fmt common.rs (matches! macro wrap)
- cargo fmt (matches! macro line-length wrap)

## [0.1.8](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.7...fulgur-chart-cli-v0.1.8) - 2026-06-22

### Other

- release
- clarify stacked detection follows the index axis

## [0.8.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.7.0...fulgur-chart-v0.8.0) - 2026-06-22

### Fixed

- *(line)* fix label index mismatch and gap handling after filter_map
- *(compat)* address review P2 issues (chart-wide colors, legend, missing pts)
- exclude is_progress from colors_plugin_skips (review)
- *(compat)* align color and axis defaults with chart.js v4 behavior
- *(scatter)* fmt, assert_eq upgrades, add suggested_max tests

### Other

- release
- Merge pull request #41 from fulgur-rs/feat/compat-colors-axes-fix
- fix rustfmt and clippy lint in compat color/axis fix
- Merge pull request #37 from fulgur-rs/feat/geometry-compat
- Merge pull request #38 from fulgur-rs/feat/scatter-axis-domain-tests
- *(scatter)* axis_domain の suggestedMin/Max 単体テストを追加

## [0.1.8](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.7...fulgur-chart-cli-v0.1.8) - 2026-06-22

### Other

- clarify stacked detection follows the index axis

## [0.8.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.7.0...fulgur-chart-v0.8.0) - 2026-06-22

### Fixed

- *(line)* fix label index mismatch and gap handling after filter_map
- *(compat)* address review P2 issues (chart-wide colors, legend, missing pts)
- exclude is_progress from colors_plugin_skips (review)
- *(compat)* align color and axis defaults with chart.js v4 behavior
- *(scatter)* fmt, assert_eq upgrades, add suggested_max tests

### Other

- Merge pull request #41 from fulgur-rs/feat/compat-colors-axes-fix
- fix rustfmt and clippy lint in compat color/axis fix
- Merge pull request #37 from fulgur-rs/feat/geometry-compat
- Merge pull request #38 from fulgur-rs/feat/scatter-axis-domain-tests
- *(scatter)* axis_domain の suggestedMin/Max 単体テストを追加

## [0.1.7](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.6...fulgur-chart-cli-v0.1.7) - 2026-06-22

### Other

- updated the following local packages: fulgur-chart

## [0.1.6](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.5...fulgur-chart-cli-v0.1.6) - 2026-06-21

### Other

- release

## [0.6.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.5.1...fulgur-chart-v0.6.0) - 2026-06-21

### Other

- release
- Merge pull request #29 from fulgur-rs/refactor/remove-svg-to-png
- remove svg_to_png in favour of raster_direct

## [0.1.6](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.5...fulgur-chart-cli-v0.1.6) - 2026-06-21

### Other

- updated the following local packages: fulgur-chart

## [0.1.5](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.4...fulgur-chart-cli-v0.1.5) - 2026-06-21

### Fixed

- *(readme)* use absolute URLs for crates.io image links

### Other

- Merge pull request #27 from fulgur-rs/fix/readme-crates-io-image-links

## [0.5.1](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.5.0...fulgur-chart-v0.5.1) - 2026-06-21

### Fixed

- *(readme)* use absolute URLs for crates.io image links

### Other

- Merge pull request #27 from fulgur-rs/fix/readme-crates-io-image-links

## [0.1.4](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.3...fulgur-chart-cli-v0.1.4) - 2026-06-21

### Other

- updated the following local packages: fulgur-chart

## [0.1.3](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.2...fulgur-chart-cli-v0.1.3) - 2026-06-21

### Added

- *(gauge)* add Gauge/RadialGauge variants to JSON schema

### Fixed

- *(gauge)* reject plugins.legend for gauge/radialGauge in schema + strict
- address AI review feedback on gauge/radialGauge

### Other

- apply rustfmt to CLI help attributes
- *(cli)* add examples and exit-code docs to --help
- Merge pull request #22 from fulgur-rs/feat/gauge-radialgauge
- *(gauge)* add example specs, README and CHANGELOG entries
- update README with new chart types, CLI options, and Ruby binding

## [0.4.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.3.0...fulgur-chart-v0.4.0) - 2026-06-21

### Added

- *(gauge)* add Gauge/RadialGauge variants to JSON schema
- *(gauge)* strict unknown-key validation + options.theme support
- *(gauge)* value label with rounded background
- *(gauge)* semicircle color zones + needle
- *(gauge)* radialGauge rounded caps + center value text
- *(gauge)* radialGauge track ring + clamped value arc
- *(gauge)* add deterministic ring_segment_path helper
- *(gauge)* add RadialGauge/Gauge ChartKind, dedicated parse path, layout scaffold
- add sparkline to chart_type_name in model.rs
- add layout/sparkline.rs and dispatch in mod.rs
- parse "sparkline" type to ChartKind::Sparkline
- add ChartKind::Sparkline variant to ir
- *(scene)* add stroke/stroke_width to Prim::Circle; update all callers

### Fixed

- *(gauge)* reject plugins.legend for gauge/radialGauge in schema + strict
- *(gauge)* broadcast scalar zone color; reject dataset borders in strict
- *(gauge)* adapt to Series.box_points and Prim::Circle stroke after rebase
- address AI review feedback on gauge/radialGauge
- *(num)* fmt_num never emits inf for huge finite values
- *(schema)* gauge plugins expose only title/legend (no datalabels) to match parser
- *(gauge)* scale radialGauge center value with inner radius for QuickChart fidelity
- *(gauge)* keep value label on-canvas by reserving a bottom label band
- *(gauge)* center value text baseline must scale with rendered size
- address Codex review P2 feedback on sparkline
- address AI review feedback
- *(scatter)* correct stroke fallback to rgba(0,0,0,0.1) when backgroundColor is set
- *(svg)* align Circle stroke attr order with Path; add stroke SVG test
- *(scatter)* derive stroke from backgroundColor when borderColor is absent

### Other

- Merge pull request #22 from fulgur-rs/feat/gauge-radialgauge
- *(gauge)* document strict validator as intentional lenient union; drop unused param
- *(gauge)* add example specs, README and CHANGELOG entries
- *(gauge)* edge cases, determinism, snapshots, PNG regression
- *(gauge)* name needle/cutout constants; guard non-finite needle value
- update README with new chart types, CLI options, and Ruby binding
- harden sparkline Z/C assertions per coderabbit feedback
- add render_sparkline tests with snapshot
- *(svg)* write Circle attrs directly to output, avoid temp allocation
- apply rustfmt
- *(scatter)* add missing test for no-backgroundColor + no-borderColor case

### Added

- `gauge` チャートタイプ（QuickChart 互換の chartjs-gauge）に対応。累積閾値から成る
  半円の色帯ゾーン + value を指す針 + 値ラベルを描画。`options.needle` /
  `options.valueLabel` で設定でき、JS の `valueLabel.formatter` は丸めた数値で代替。
- `radialGauge` チャートタイプ（QuickChart 互換の radial-gauge）に対応。トラックリング上に
  value まで塗りつぶす全円の弧 + 中央の値テキストを描画。`options.domain` / `trackColor` /
  `centerPercentage` / `roundedCorners` で設定でき、JS の `centerArea.text` は丸めた数値で代替。

## [0.1.2](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.1...fulgur-chart-cli-v0.1.2) - 2026-06-21

### Other

- updated the following local packages: fulgur-chart

## [0.1.1](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-cli-v0.1.0...fulgur-chart-cli-v0.1.1) - 2026-06-20

### Added

- *(progress)* add Progress variant to JSON schema
- auto-detect DSL when --dsl is omitted
- add detect_dsl for DSL auto-detection

### Fixed

- address review feedback on inspect model + compat tooling
- *(progress)* expose progressBar alias in JSON schema
- *(progress)* address AI review feedback
- suppress dead_code warning on detect_dsl (wired in next task)

### Other

- Merge remote-tracking branch 'origin/main' into feat/chartjs-compat-uob
- *(progress)* add example spec, README and CHANGELOG entries
- bypass SVG string for PNG rendering via direct tiny-skia scene renderer
- add readme and documentation fields to Cargo.toml
- add missing doc comments to bring coverage above 80%
- use IgnoredAny in detect_dsl to avoid full JSON allocation
- cargo fmt
- CLI integration tests for DSL auto-detection
- cargo fmt

### Security

- add InputLimits struct and series×categories product check
- add input limits to prevent DoS from untrusted specs

## [0.2.0](https://github.com/fulgur-rs/fulgur-chart/compare/fulgur-chart-v0.1.0...fulgur-chart-v0.2.0) - 2026-06-20

### Added

- *(compat)* address review feedback — cartesian axes, role-aware cross-check, error handling
- *(compat)* semantic diff engine + cross-language rgba fixture
- *(model)* attach linear/category axes for cartesian charts
- *(model)* build meta/series/counts from IR
- *(model)* add chart model module with rgba normalization
- add palette_background_color with alpha=0.5 (mirrors chart.js v4)
- *(scale)* add suggestedMin/suggestedMax to AxisSpec and wire to value_domain
- *(frontend)* parse matrix chart type from chartjs JSON
- *(schema)* add MatrixSpec types to chartjs schema
- *(ir)* add ChartKind::Matrix and layout/matrix stub
- apply Vega-Lite default theme (Tableau10) to Vega-Lite specs

### Fixed

- *(model)* cover ChartKind::Progress in chart_type_name
- pie fill alpha=1.0 to match chart.js v4 colorizeDoughnutDataset
- remove alpha multipliers in renderers; fill alpha now set by resolve_colors
- resolve_colors uses alpha=0.5 for fill, 1.0 for stroke (chart.js v4)
- align scatter and stacked-bar domains with chart.js
- address Codex follow-up comments and CI fmt
- parameterize value_domain and fix horizontal bar begin_at_zero
- address AI review feedback on nice-ticks PR
- *(scale)* wire suggested_min/max to scatter axis_domain and add value_domain tests
- *(scale)* align nice_ticks target_count with chart.js maxTicksLimit=11 (10 intervals)
- *(frontend)* wire border_color to Series.stroke in parse_matrix
- address AI review feedback
- *(frontend)* detect matrix type before strict key check
- *(frontend)* align label field naming in MatrixRawDataset
- *(schema)* align MatrixDataset with other dataset types
- *(raster_direct)* arc_segment alpha should use d/4 not d/2
- CI format check and publish dry-run failures

### Other

- Merge remote-tracking branch 'origin/main' into feat/chartjs-compat-uob
- *(model)* share ir::color_at, drop dead fmt_alpha branch, pin scatter/horizontal snapshots
- *(model)* pin inspect model snapshots for bar/pie/line
- cargo fmt
- strengthen cycle test to compare full Color equality
- add vegalite domainMin/Max note and scale.rs regenerate command
- *(scale)* add chart.js v4 compatibility pin tests for nice_ticks
- *(scale)* clarify nice_ticks target_count semantics and fix stale comment
- apply cargo fmt to ir.rs and frontend_chartjs.rs
- *(matrix)* add render tests and snapshot
- *(pie)* rustfmt the regression test assertions
- *(pie)* pin chart.js-conformant start angle and clockwise direction
- glyph path cache + x-axis label auto-skip
- bypass SVG string for PNG rendering via direct tiny-skia scene renderer
- add readme and documentation fields to Cargo.toml
- cargo fmt

### Security

- add InputLimits struct and series×categories product check
- add input limits to prevent DoS from untrusted specs

### Added

- `progress` チャートタイプ（QuickChart 互換のプログレスバー）に対応。角丸トラック
  + ソリッド前景、中央のパーセンテージ表示、任意の 2 つ目 dataset による per-bar の
  max 上書きをサポート。

## [0.1.0] - 2026-06-17

### Added

- 棒グラフ（縦 / 横）・折れ線グラフ・エリアチャート・円グラフ・ドーナツグラフに対応。
- chart.js v4 互換のデータ専用・静的サブセットの入力に対応。
- SVG / PNG の出力に対応（PNG は `--scale` で解像度倍率を指定可能）。
- `render` サブコマンドを持つ CLI（ファイル / 標準入力・標準出力のパイプ、`--strict`）。
- 決定的な出力（同一入力なら byte-identical）。
- Noto Sans JP フォントを同梱（システムフォントは読み込まない）。

[0.1.0]: https://github.com/fulgur-rs/fulgur-chart/releases/tag/v0.1.0
