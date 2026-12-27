#!/bin/bash
# Called by Xcode: builds the Rust converter for the device or simulator being built for.
set -euo pipefail
cd "$SRCROOT/../.."
case "$PLATFORM_NAME" in
  iphonesimulator) target=aarch64-apple-ios-sim ;;
  *) target=aarch64-apple-ios ;;
esac
export PATH="$HOME/.cargo/bin:$PATH"
# Xcode points these at the iOS SDK, which breaks build scripts that run on the Mac.
env -u SDKROOT -u LIBRARY_PATH cargo build --profile mobile --locked -p dropfold-mobile --target "$target" --target-dir target/mobile
mkdir -p "$BUILT_PRODUCTS_DIR/rust"
cp "target/mobile/$target/mobile/libdropfold.a" "$BUILT_PRODUCTS_DIR/rust/"
