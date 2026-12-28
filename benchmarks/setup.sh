#!/bin/bash
# Prepares apps/ for run.py: the two released apps, and the Tauri twin built from this folder.
# Needs an Apple silicon Mac with Xcode's command line tools, Rust, and ffmpeg for "run.py convert".
set -euo pipefail
cd "$(dirname "$0")"
releases=https://github.com/najathi/airdrop-compress/releases/download
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
rm -rf apps && mkdir -p apps/app-old apps/app-new apps/app-tauri

fetch() { # address, folder
  mkdir "$work/$2.mounted"
  curl -fsSL -o "$work/$2.dmg" "$releases/$1"
  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/$2.mounted" "$work/$2.dmg"
  cp -R "$work/$2.mounted"/*.app "apps/$2/"
  hdiutil detach -quiet "$work/$2.mounted"
}
fetch v2.1.1/AirDrop-Compress-2.1.1-arm64.dmg app-old
fetch v3.1.0/Dropfold-macOS-universal.dmg app-new

(cd tauri-app && cargo build --release --locked --features custom-protocol)

# The twin gets the same app folder as Dropfold, with its own program and name.
twin="apps/app-tauri/Dropfold Tauri.app"
cp -R apps/app-new/Dropfold.app "$twin"
rm "$twin/Contents/MacOS/"*
cp "${CARGO_TARGET_DIR:-tauri-app/target}/release/dropfold-tauri" "$twin/Contents/MacOS/"
plist="$twin/Contents/Info.plist"
plutil -replace CFBundleExecutable -string dropfold-tauri "$plist"
plutil -replace CFBundleIdentifier -string dev.profilefirst.dropfold-tauri "$plist"
plutil -replace CFBundleName -string "Dropfold Tauri" "$plist"
plutil -replace CFBundleDisplayName -string "Dropfold Tauri" "$plist"
codesign --force --sign - "$twin"

swiftc -O probe.swift -o probe
echo "Ready. Next: python3 run.py start"
