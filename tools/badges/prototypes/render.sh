#!/bin/sh
# Renders the prototype sheets to build/prototypes. Run tools/badges/render.sh once first: it
# fetches Rune and applies the shape patch this builds on.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
badges=$(cd "$here/.." && pwd)
root=$(cd "$badges/../.." && pwd)
rune="$badges/vendor/rune"
example="$rune/crates/rune-fx/examples/awesome-prototypes"
mkdir -p "$example"
cp "$here/main.rs" "$badges/ui.rs" "$badges/ui.wgsl" "$badges/resolve.wgsl" "$example/"
(cd "$rune" && cargo run --release --quiet -p rune-fx --example awesome-prototypes -- --out "$root/build/prototypes")
