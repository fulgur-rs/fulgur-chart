# Benchmarks

Three bench targets measure rendering performance for representative chart cases
(small + synthetic-large), generated in `cases.rs`.

## Speed (`render`) — report-only

criterion times the E2E pipeline (JSON → SVG, JSON → PNG). It never gates CI:
wall-clock on shared runners is too noisy. CI archives `target/criterion`.

The `frontend` group measures JSON-to-IR parsing separately for normal and
strict inputs, using the same error classification as language bindings. Run it
with `cargo bench -p fulgur-chart --bench render -- frontend`.

The `vegalite_wide` group measures a generated 3,201-row layered bar/text chart
with twelve unencoded columns. It reports JSON-to-SVG, JSON-to-IR, and plain
JSON decoding separately. Run it with
`cargo bench -p fulgur-chart --bench render --features vegalite -- vegalite_wide`.

```bash
cargo bench -p fulgur-chart --bench render            # full run
cargo bench -p fulgur-chart --bench render -- --test  # quick smoke (each case once)
```

## Raster work estimates

To print a CSV table of the nine scene metrics as percentages of their reference
values, run the library test with captured output enabled:

```bash
cargo test -p fulgur-chart --lib --features vegalite representative_scene_percentages -- --show-output
```

The test runs the shared benchmark cases through layout, plus a dashed line
with area fill and labeled treemaps at 2× scale. The `vegalite` feature adds
facet and repeat cases. Dense lines, markers and a shadow are measured directly
as scene primitives so layout cannot simplify the input geometry.

Each row must stay within 100% on every metric, and the corpus must exercise
all nine metrics. These are estimates of the requested scene before rendering
fallbacks. The test does not allocate an output image or measure elapsed time.

## Memory (`membench`) — deterministic gate

dhat measures allocation bytes for the E2E JSON-to-SVG and JSON-to-PNG paths
of every representative case, compared against the committed
`membench_baseline.json`. SVG entries keep the case name; `_png` identifies PNG
entries. CI fails if any target exceeds the baseline by more than the threshold
(default +25%).

```bash
# Print current numbers
cargo bench -p fulgur-chart --bench membench --features dhat-heap

# Gate against the baseline (what CI runs)
cargo bench -p fulgur-chart --bench membench --features dhat-heap -- --check

# Custom threshold
cargo bench -p fulgur-chart --bench membench --features dhat-heap -- --check --threshold 30
```

### Updating the baseline

When an intentional change alters allocations (including adding/removing a case),
regenerate and commit the baseline:

```bash
cargo bench -p fulgur-chart --bench membench --features dhat-heap -- --update
git add crates/fulgur-chart/benches/membench_baseline.json
```

The numbers are deterministic for a fixed compiler, but `std`'s allocation
patterns can shift across Rust releases, and CI runs on a floating `stable`
toolchain. The default +25% threshold absorbs normal drift; if a toolchain bump
ever pushes a case over it without a real regression, regenerate the baseline
with `--update` and commit.

The `dhat-heap` feature is required for `membench` (it installs the dhat global
allocator); `required-features` keeps dhat out of normal builds and tests.

## Instructions (`instrbench`) — deterministic gate

cachegrind (`valgrind --tool=cachegrind --cache-sim=no`) counts the
instructions each target executes: the same targets as `membench`, every case
as SVG and as PNG. Each target runs in its own process, and a no-op run that
does only the shared setup (font registration, shaping context) is subtracted,
so the number is the cost of that one render. Instruction counts don't depend
on runner load, so unlike the criterion bench this can gate CI: it fails if any
target exceeds `instrbench_baseline.json` by more than the threshold (default
+10%). Run-to-run noise is about 0.01%.

Needs `valgrind` on PATH (Linux; `apt-get install valgrind`). A full run takes
under a minute.

```bash
# Print current numbers
cargo bench -p fulgur-chart --bench instrbench

# Gate against the baseline (what CI runs)
cargo bench -p fulgur-chart --bench instrbench -- --check

# Only targets whose name contains a substring, custom threshold
cargo bench -p fulgur-chart --bench instrbench -- --check --filter line --threshold 15
```

### Updating the baseline

When a change intentionally costs more instructions (a new feature, a new
case), or a speed-up lands and you want the gate to hold the gain, regenerate
and commit:

```bash
cargo bench -p fulgur-chart --bench instrbench -- --update
git add crates/fulgur-chart/benches/instrbench_baseline.json
```

Counts are deterministic for a fixed compiler but shift across Rust releases
(small SVG targets moved about 10% between rustc 1.97 and 1.100). The committed
baseline comes from CI's `stable` toolchain, so run `--update` with the same
rustc that CI uses, or copy the numbers from the CI `perf` job's table. If a
toolchain bump alone pushes a target over the threshold, regenerate the
baseline.

### Profiling a target

To see where the instructions go, run one target under callgrind and annotate:

```bash
cargo bench -p fulgur-chart --bench instrbench --no-run   # prints the binary path
valgrind --tool=callgrind --callgrind-out-file=cg.out \
  target/release/deps/instrbench-<hash> --run-one line_large_png
callgrind_annotate cg.out | head -40
```

Target names are those in the baseline JSON; `__noop` runs only the setup.
