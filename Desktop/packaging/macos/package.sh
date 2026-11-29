#!/usr/bin/env bash
# Builds a universal (Apple silicon + Intel) "Neuro Karaoke Player.app" and packs it into
#   dist/NeuroKaraokePlayer-<version>-macos.dmg                  any Mac
#   dist/NeuroKaraokePlayer-<version>-macos-apple-silicon.zip    the app for Apple silicon only
#                                                                (half the size)
# Run on macOS with the Xcode command line tools
# and `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.
#
# The app is signed ad hoc only. Developer ID signing and notarization belong in the release CI
# (without them Gatekeeper asks users to allow the app in System Settings first).
# Info.plist declares the neurokaraoke:// link (Discord sign-in); macOS learns it once the app
# is in Applications or has been opened.
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
source packaging/release-env.sh
if command -v rustup >/dev/null; then
    rustup target add aarch64-apple-darwin x86_64-apple-darwin
fi
for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --release --locked -p nk-app --target "$target"
done

app="dist/Neuro Karaoke Player.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/neurokaraoke" \
    target/aarch64-apple-darwin/release/neurokaraoke \
    target/x86_64-apple-darwin/release/neurokaraoke
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"

iconset="$(mktemp -d)/neurokaraoke.iconset"
mkdir -p "$iconset"
src=crates/nk-app/assets/icon-256.png
for size in 16 32 128 256; do
    sips -z "$size" "$size" "$src" --out "$iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    if [ "$double" -le 256 ]; then
        sips -z "$double" "$double" "$src" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
    fi
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/neurokaraoke.icns"

codesign --force --deep --sign - "$app"
dmg="dist/NeuroKaraokePlayer-$version-macos.dmg"
rm -f "$dmg"
hdiutil create -volname "Neuro Karaoke Player" -srcfolder "$app" -ov -format UDZO "$dmg"
echo "$dmg"

# The same app with only the Apple silicon binary, zipped the way Finder does.
silicon="$(mktemp -d)/Neuro Karaoke Player.app"
cp -R "$app" "$silicon"
cp target/aarch64-apple-darwin/release/neurokaraoke "$silicon/Contents/MacOS/neurokaraoke"
codesign --force --deep --sign - "$silicon"
zip="dist/NeuroKaraokePlayer-$version-macos-apple-silicon.zip"
rm -f "$zip"
ditto -c -k --keepParent "$silicon" "$zip"
echo "$zip"
