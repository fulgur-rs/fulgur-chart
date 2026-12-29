#!/usr/bin/env bash
# Copies seed inputs from the repo's fixtures into fuzz/corpus/<target>/.
# Usage: fuzz/seed.sh <render_svg|render_png|vegalite_data|font>
set -euo pipefail
target="${1:?usage: seed.sh <target>}"
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/fuzz/corpus/$target"
mkdir -p "$out"
case "$target" in
  render_svg | render_png)
    find "$root/crates/fulgur-chart/tests/fixtures" "$root/examples" -name '*.json' -print0 |
      while IFS= read -r -d '' f; do cp "$f" "$out/seed-$(sha1sum "$f" | cut -c1-16)"; done
    ;;
  vegalite_data)
    printf '[{"a":"p","b":1},{"a":"q","b":2.5e0,"c":null}]' > "$out/seed-rows"
    printf '{"rows":[{"a":"p","b":-1}],"more":[true,[],{}]}' > "$out/seed-property"
    printf '{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"n":1},"geometry":{"type":"Point","coordinates":[1,2]}}]}' > "$out/seed-geojson"
    ;;
  font)
    cp "$root"/crates/fulgur-chart/tests/fixtures/fonts/*.tt? "$out/"
    ;;
  *)
    echo "unknown target: $target" >&2
    exit 2
    ;;
esac
echo "$(ls "$out" | wc -l) inputs in $out"
