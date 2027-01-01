# Fuzzing

[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) targets for the inputs
fulgur-chart takes from untrusted callers. Findings are panics, hangs and
runaway memory; ordinary parse or validation errors are expected.

| Target       | Input                                                                 |
|--------------|-----------------------------------------------------------------------|
| `render_svg` | Chart.js / Vega-Lite JSON → IR → SVG, default `InputLimits`           |
| `render_png` | same → PNG, default limits; the raster is scaled so its long side is ≤ 640 px |
| `vegalite_data` | the JSON behind a Vega-Lite `data.url` → `resolve_data` → parse; accepted data must equal what `serde_json` reads |
| `font`       | font bytes → family name, `FontContext`, shaping and measuring        |

The DSL is detected the way the CLI does it (top-level `mark` means Vega-Lite,
otherwise Chart.js).

## Running

Needs a nightly toolchain and `cargo install cargo-fuzz`.

```bash
cd fuzz
./seed.sh render_svg   # copy seed inputs into corpus/render_svg (git-ignored)
# ASAN_OPTIONS: see "Known issues" below.
ASAN_OPTIONS=detect_leaks=0 cargo +nightly fuzz run -O render_svg -- -max_total_time=300
```

`seed.sh` fills `corpus/<target>/` from the repo's own inputs: the test
fixtures and example specs for `render_svg` / `render_png`, and the small test
fonts for `font`. libFuzzer grows that directory as it runs; it is git-ignored.

## When it finds something

1. Reproduce: `ASAN_OPTIONS=detect_leaks=0 cargo +nightly fuzz run -O <target> artifacts/<target>/crash-…`.
2. Shrink it: `ASAN_OPTIONS=detect_leaks=0 cargo +nightly fuzz tmin -O <target> artifacts/<target>/crash-…`.
3. Fix it and add a regular `cargo test` that feeds the input in, so the fix is
   covered on stable CI too (e.g. `crates/fulgur-chart/tests/fixtures/fonts/fuzz-unshapeable.bin`).

## CI

`.github/workflows/fuzz.yml` runs every target for 60 s on pull requests that
touch the library or this directory, and for 20 minutes each on a weekly
schedule, keeping the grown corpus in the Actions cache. Crash inputs are
uploaded as the `fuzz-artifacts-<target>` artifact.

## Known issues

- Leak detection is off. `d3_geo_rs`'s clipper keeps `Rc` cycles between
  polygon intersections, so every projected polygon that crosses the
  antimeridian leaks a few hundred bytes. Turn leak detection back on once
  that is fixed.
