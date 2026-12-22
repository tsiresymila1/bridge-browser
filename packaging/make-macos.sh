#!/usr/bin/env bash
# Usage: make-macos.sh VERSION BINARY OUTDIR  ->  OUTDIR/BridgeBrowser-VERSION-macos-arm64.dmg
set -euo pipefail
VERSION=$1; BIN=$2; OUT=$3; HERE=$(cd "$(dirname "$0")" && pwd)
APP="$OUT/Bridge Browser.app"; ICONSET=$(mktemp -d)/icon.iconset
rm -rf "$APP" && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/bridge-browser"
cp "$HERE/../assets/icon.icns" "$APP/Contents/Resources/icon.icns"
sed "s/__VERSION__/$VERSION/g" "$HERE/macos/Info.plist" > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
# unsigned build: quarantine would block launch, so ad-hoc sign the bundle (no Apple developer ID here)
codesign --force --deep --sign - "$APP"
DMG="$OUT/BridgeBrowser-$VERSION-macos-arm64.dmg"
STAGE=$(mktemp -d); cp -R "$APP" "$STAGE/"; ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "Bridge Browser $VERSION" -srcfolder "$STAGE" -ov -format UDZO "$DMG"
echo "$DMG"
