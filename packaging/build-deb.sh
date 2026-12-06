#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')"
TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/android-desk-target}"
BIN="$TARGET_DIR/release/android-desk"

# Always build: cargo only recompiles what changed. Reusing an existing
# binary packaged an old build as 0.9.0 and 0.9.1.
echo "Building release binary..."
(cd "$ROOT" && CARGO_TARGET_DIR="$TARGET_DIR" cargo build --release)

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

mkdir -p \
  "$STAGE/DEBIAN" \
  "$STAGE/usr/bin" \
  "$STAGE/usr/lib/android-desk" \
  "$STAGE/usr/share/applications" \
  "$STAGE/usr/share/doc/android-desk" \
  "$STAGE/usr/share/pixmaps" \
  "$STAGE/usr/share/icons/hicolor/128x128/apps" \
  "$STAGE/usr/share/icons/hicolor/256x256/apps" \
  "$STAGE/usr/share/icons/hicolor/scalable/apps"

install -m 755 "$BIN" "$STAGE/usr/bin/android-desk"
install -m 755 "$ROOT/assets/runtime/scrcpy" "$STAGE/usr/lib/android-desk/scrcpy"
install -m 644 "$ROOT/assets/runtime/scrcpy-server" "$STAGE/usr/lib/android-desk/scrcpy-server"
install -m 644 "$ROOT/assets/runtime/android-desk-companion.apk" "$STAGE/usr/lib/android-desk/android-desk-companion.apk"
install -m 644 "$ROOT/packaging/THIRD_PARTY_LICENSES.txt" "$STAGE/usr/share/doc/android-desk/THIRD_PARTY_LICENSES.txt"
install -m 644 "$ROOT/packaging/android-desk.desktop" "$STAGE/usr/share/applications/android-desk.desktop"
install -m 644 "$ROOT/packaging/android-desk.svg" "$STAGE/usr/share/icons/hicolor/scalable/apps/android-desk.svg"
install -m 644 "$ROOT/assets/android-desk-128.png" "$STAGE/usr/share/icons/hicolor/128x128/apps/android-desk.png"
install -m 644 "$ROOT/assets/android-desk-256.png" "$STAGE/usr/share/icons/hicolor/256x256/apps/android-desk.png"
install -m 644 "$ROOT/assets/android-desk-256.png" "$STAGE/usr/share/pixmaps/android-desk.png"

INSTALLED_KB="$(du -sk "$STAGE/usr" | awk '{print $1}')"

cat > "$STAGE/DEBIAN/control" <<EOF
Package: android-desk
Version: $VERSION
Section: utils
Priority: optional
Architecture: amd64
Installed-Size: $INSTALLED_KB
Depends: libc6, libgl1, libxkbcommon0, adb
Recommends: libsdl2-2.0-0
Maintainer: Md Hafijur Rahman <mdhafijur.rahman@ogr.deu.edu.tr>
Description: DeX-style Android desktop workspace built in Rust
 Run Android apps in resizable desktop windows, manage USB and wireless ADB,
 control volume/media, and view phone notifications without installing an APK.
EOF

mkdir -p "$ROOT/dist"
OUT="$ROOT/dist/android-desk_${VERSION}_amd64.deb"
dpkg-deb --root-owner-group --build "$STAGE" "$OUT"
ls -lh "$OUT"
