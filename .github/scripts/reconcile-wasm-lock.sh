#!/usr/bin/env bash
# Updates only the fulgur-chart path dependency in the WASM binding's Cargo.lock
# and fails if any registry crate changed. Run from crates/bindings/wasm.
set -euo pipefail

before="$(grep '^checksum = ' Cargo.lock | sort)"
cargo update -p fulgur-chart
after="$(grep '^checksum = ' Cargo.lock | sort)"
if [ "$before" != "$after" ]; then
  echo "ERROR: reconciling fulgur-chart drifted registry crates from the committed Cargo.lock." >&2
  echo "Update crates/bindings/wasm/Cargo.lock in a reviewed commit instead." >&2
  diff <(printf '%s\n' "$before") <(printf '%s\n' "$after") >&2 || true
  exit 1
fi
