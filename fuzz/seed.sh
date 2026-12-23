#!/usr/bin/env bash
# Copies seed inputs from the repo's fixtures into fuzz/corpus/<target>/.
# Usage: fuzz/seed.sh <render_svg|render_png|font>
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
  font)
    cp "$root"/crates/fulgur-chart/tests/fixtures/fonts/*.tt? "$out/"
    ;;
  *)
    echo "unknown target: $target" >&2
    exit 2
    ;;
esac
echo "$(ls "$out" | wc -l) inputs in $out"
