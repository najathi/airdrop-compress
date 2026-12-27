#!/bin/bash
# Builds the Rust converter for each Android processor into the app's jniLibs folder.
#   apps/android/native.sh [abi…]        default: all three
set -euo pipefail
cd "$(dirname "$0")/../.."

SDK="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
NDK="$SDK/ndk/$(sed -n 's/.*ndkVersion = "\(.*\)"/\1/p' apps/android/app/build.gradle.kts)"
case "$(uname -s)" in Darwin) host=darwin-x86_64 ;; *) host=linux-x86_64 ;; esac
BIN="$NDK/toolchains/llvm/prebuilt/$host/bin"
OUT=apps/android/app/src/main/jniLibs

for abi in "${@:-arm64-v8a armeabi-v7a x86_64}"; do for abi in $abi; do
  case "$abi" in
    arm64-v8a) target=aarch64-linux-android clang=aarch64-linux-android29-clang ;;
    armeabi-v7a) target=armv7-linux-androideabi clang=armv7a-linux-androideabi29-clang ;;
    x86_64) target=x86_64-linux-android clang=x86_64-linux-android29-clang ;;
  esac
  name="$(tr 'a-z-' 'A-Z_' <<< "$target")"
  # Phones with 16 KB memory pages can load only libraries aligned to them.
  env "CARGO_TARGET_${name}_LINKER=$BIN/$clang" \
      "CARGO_TARGET_${name}_RUSTFLAGS=-Clink-arg=-Wl,-z,max-page-size=16384" \
      cargo build --profile mobile --locked -p dropfold-mobile --target "$target" --target-dir target/mobile
  mkdir -p "$OUT/$abi"
  cp "target/mobile/$target/mobile/libdropfold.so" "$OUT/$abi/"
done; done
ls -l "$OUT"/*/
