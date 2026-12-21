#!/usr/bin/env bash
# Builds the Rust core for Android and generates its Kotlin bindings.
# Run inside `nix develop .#android` (Gradle calls it before each build).
# PIM_RUST_PROFILE=debug for faster local builds; release otherwise.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$here/../.."
profile="${PIM_RUST_PROFILE:-release}"
abis="${PIM_ABIS:-arm64-v8a x86_64}"
targets=(); for a in $abis; do targets+=(-t "$a"); done
flag=(); [ "$profile" = release ] && flag=(--release)
cd "$root"
cargo ndk "${targets[@]}" -P 29 -o "$here/app/src/main/jniLibs" build "${flag[@]}" -p pim-ffi
# Bindings come from an unstripped host build: release libraries are
# stripped, and UniFFI reads its metadata from the symbols.
cargo build -q -p pim-ffi --lib
cargo run -q -p pim-ffi --bin uniffi-bindgen -- generate --library "$root/target/debug/libpim_ffi.so" \
  --language kotlin --no-format --out-dir "$here/app/src/main/java"
