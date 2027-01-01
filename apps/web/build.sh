#!/usr/bin/env bash
# Builds the browser version into a folder for pim-server (PIM_WEB).
#   nix develop .#web -c apps/web/build.sh [folder, default target/web/site]
# Needs Rust with the wasm32-unknown-unknown target, clang, and the
# wasm-bindgen program in the version Cargo.lock names.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=${1:-target/web/site}
# Its own target folder: other builds don't have to wait for this one.
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-target/web}
cargo build --release --locked -p pim-web --target wasm32-unknown-unknown ${PIM_WEB_FEATURES:+--features "$PIM_WEB_FEATURES"}
rm -rf "$out.new"
mkdir -p "$out.new"
wasm-bindgen --target web --no-typescript --out-dir "$out.new" "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/pim_web.wasm"
cp apps/web/src/* "$out.new/"
cp packaging/tenebrary.svg "$out.new/icon.svg"
gzip -9 -k "$out.new"/*.{wasm,js,css,html}
rm -rf "$out"
mv "$out.new" "$out"
du -h "$out"/*.wasm "$out"/*.wasm.gz
