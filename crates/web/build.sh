#!/bin/bash
# Builds the converter for the web app into site/app/. Needs wasm-bindgen-cli in the version
# that Cargo.lock names.
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT=site/app
rustup target add wasm32-unknown-unknown > /dev/null 2>&1 || true
cargo build --release --locked -p dropfold-web --target wasm32-unknown-unknown --target-dir target/wasm \
  --config 'profile.release.strip="debuginfo"'
wasm-bindgen --target web --no-typescript --out-dir "$OUT" target/wasm/wasm32-unknown-unknown/release/dropfold_web.wasm
ls -l "$OUT"/dropfold_web*
