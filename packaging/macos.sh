#!/bin/bash
# Builds Dropfold.app and its disk image into dist/.
#
#   packaging/macos.sh                       ad-hoc signed, for this Mac's processor
#   TARGETS="aarch64-apple-darwin x86_64-apple-darwin" packaging/macos.sh     universal
#   SIGN_IDENTITY="Developer ID Application: …" NOTARY_PROFILE=dropfold packaging/macos.sh
#                                            signed and notarised (needs a paid Apple account)
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
TARGETS="${TARGETS:-$(rustc -vV | sed -n 's/^host: //p')}"
APP=dist/Dropfold.app
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
export MACOSX_DEPLOYMENT_TARGET=12.0

binaries=()
for target in $TARGETS; do
  cargo build --release --locked -p dropfold --target "$target"
  binaries+=("target/$target/release/dropfold")
done

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$WORK/icon.iconset"
lipo -create "${binaries[@]}" -output "$APP/Contents/MacOS/dropfold"
sed "s/@VERSION@/${VERSION%%-*}/g; s/@FULL_VERSION@/$VERSION/g" packaging/Info.plist > "$APP/Contents/Info.plist"
plutil -lint -s "$APP/Contents/Info.plist"
for size in 16 32 128 256 512; do
  sips -z $size $size assets/icon.png --out "$WORK/icon.iconset/icon_${size}x${size}.png" > /dev/null
  sips -z $((size * 2)) $((size * 2)) assets/icon.png --out "$WORK/icon.iconset/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns "$WORK/icon.iconset" -o "$APP/Contents/Resources/icon.icns"
cp LICENSE "$APP/Contents/Resources/"

if [[ -n "${SIGN_IDENTITY:-}" ]]; then
  codesign --force --timestamp --options runtime --sign "$SIGN_IDENTITY" "$APP"
else
  codesign --force --sign - "$APP"
fi
codesign --verify --strict "$APP"
[[ "$("$APP/Contents/MacOS/dropfold" --version)" == "Dropfold $VERSION" ]]

case "$TARGETS" in
  *" "*) arch=universal ;;
  aarch64*) arch=arm64 ;;
  *) arch=x86_64 ;;
esac
DMG="dist/Dropfold-macOS-$arch.dmg"
mkdir "$WORK/image"
cp -R "$APP" "$WORK/image/"
ln -s /Applications "$WORK/image/Applications"
if [[ -z "${NOTARY_PROFILE:-}" ]]; then
  cp packaging/first-start-macos.txt "$WORK/image/Read me first.txt"
fi
hdiutil create -quiet -ov -volname Dropfold -srcfolder "$WORK/image" -format ULMO "$DMG"
if [[ -n "${SIGN_IDENTITY:-}" ]]; then
  codesign --force --timestamp --sign "$SIGN_IDENTITY" "$DMG"
fi
if [[ -n "${NOTARY_PROFILE:-}" ]]; then
  xcrun notarytool submit "$DMG" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$DMG"
fi
du -sh "$APP" "$DMG"
