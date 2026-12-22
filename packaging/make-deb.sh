#!/usr/bin/env bash
# Usage: make-deb.sh VERSION DEB_ARCH BINARY OUTDIR   (DEB_ARCH: amd64 | arm64 | armhf)
set -euo pipefail
VERSION=$1; ARCH=$2; BIN=$3; OUT=$4; HERE=$(cd "$(dirname "$0")" && pwd)
PKG=$(mktemp -d)/bridge-browser_${VERSION}_${ARCH}
# install -D is GNU-only: create the folder, then copy with the right mode
put() { mkdir -p "$(dirname "$2")"; install -m "$1" "$3" "$2"; }
put 755 "$PKG/usr/bin/bridge-browser" "$BIN"
put 644 "$PKG/usr/share/applications/bridge-browser.desktop" "$HERE/linux/bridge-browser.desktop"
put 644 "$PKG/usr/share/icons/hicolor/1024x1024/apps/bridge-browser.png" "$HERE/../assets/icon.png"
put 644 "$PKG/usr/lib/udev/rules.d/70-bridge-browser.rules" "$HERE/linux/70-bridge-browser.rules"
put 644 "$PKG/usr/share/doc/bridge-browser/README.md" "$HERE/../README.md"
mkdir -p "$PKG/DEBIAN"
cat > "$PKG/DEBIAN/control" <<CTRL
Package: bridge-browser
Version: $VERSION
Architecture: $ARCH
Maintainer: Bridge Browser <noreply@example.com>
Section: web
Priority: optional
Depends: libwebkit2gtk-4.1-0, libgtk-3-0, libudev1
Description: Kiosk web browser with a built-in device bridge
 Shows a web app with thermal printers, USB-serial, files and camera exposed to the page.
CTRL
cat > "$PKG/DEBIAN/postinst" <<'POST'
#!/bin/sh
set -e
udevadm control --reload-rules 2>/dev/null || true
udevadm trigger 2>/dev/null || true
POST
chmod 755 "$PKG/DEBIAN/postinst"
mkdir -p "$OUT"
dpkg-deb --root-owner-group --build "$PKG" "$OUT/bridge-browser_${VERSION}_${ARCH}.deb"
