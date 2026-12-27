#!/bin/bash
# Builds the converter for the web app into site/app/. Needs wasm-bindgen-cli in the version
# that Cargo.lock names, and uses wasm-opt when it is installed.
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT=site/app
rustup target add wasm32-unknown-unknown > /dev/null 2>&1 || true
cargo build --release --locked -p dropfold-web --target wasm32-unknown-unknown --target-dir target/wasm \
  --config 'profile.release.strip="debuginfo"'
wasm-bindgen --target web --no-typescript --out-dir "$OUT" target/wasm/wasm32-unknown-unknown/release/dropfold_web.wasm
if command -v wasm-opt > /dev/null; then
  wasm-opt -O3 --all-features "$OUT/dropfold_web_bg.wasm" -o "$OUT/dropfold_web_bg.wasm"
fi
ls -l "$OUT"/dropfold_web*
