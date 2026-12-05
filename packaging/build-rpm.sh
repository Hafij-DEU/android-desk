#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')"
TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/android-desk-target}"
BIN="$TARGET_DIR/release/android-desk"

if [ ! -x "$BIN" ]; then
  echo "Building release binary..."
  (cd "$ROOT" && CARGO_TARGET_DIR="$TARGET_DIR" cargo build --release)
fi

if ! command -v rpmbuild >/dev/null 2>&1; then
  echo "rpmbuild not found. Install rpm (sudo apt install rpm / sudo dnf install rpm-build)." >&2
  exit 1
fi

TOPDIR="$(mktemp -d)"
trap 'rm -rf "$TOPDIR"' EXIT
mkdir -p "$TOPDIR"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}

cat > "$TOPDIR/SPECS/android-desk.spec" <<EOF
%global debug_package %{nil}
%define __strip /bin/true

Name:           android-desk
Version:        ${VERSION}
Release:        1%{?dist}
Summary:        DeX-style Android desktop workspace built in Rust
License:        MIT
URL:            https://github.com/Hafij-DEU/android-desk
Requires:       android-tools

%description
Open-source DeX-style Android desktop workspace built in Rust.
Run Android apps in resizable desktop windows or an Ubuntu-style App Group dock,
control calls/SMS/media/quick settings, or mirror over Wi-Fi without debugging
via the bundled Android Desk Companion APK.

%install
mkdir -p %{buildroot}/usr/bin
mkdir -p %{buildroot}/usr/lib/android-desk
mkdir -p %{buildroot}/usr/share/applications
mkdir -p %{buildroot}/usr/share/doc/android-desk
mkdir -p %{buildroot}/usr/share/pixmaps
mkdir -p %{buildroot}/usr/share/icons/hicolor/128x128/apps
mkdir -p %{buildroot}/usr/share/icons/hicolor/256x256/apps
mkdir -p %{buildroot}/usr/share/icons/hicolor/scalable/apps

install -m 755 "${BIN}" %{buildroot}/usr/bin/android-desk
install -m 755 "${ROOT}/assets/runtime/scrcpy" %{buildroot}/usr/lib/android-desk/scrcpy
install -m 644 "${ROOT}/assets/runtime/scrcpy-server" %{buildroot}/usr/lib/android-desk/scrcpy-server
install -m 644 "${ROOT}/assets/runtime/android-desk-companion.apk" %{buildroot}/usr/lib/android-desk/android-desk-companion.apk
install -m 644 "${ROOT}/packaging/THIRD_PARTY_LICENSES.txt" %{buildroot}/usr/share/doc/android-desk/THIRD_PARTY_LICENSES.txt
install -m 644 "${ROOT}/packaging/android-desk.desktop" %{buildroot}/usr/share/applications/android-desk.desktop
install -m 644 "${ROOT}/packaging/android-desk.svg" %{buildroot}/usr/share/icons/hicolor/scalable/apps/android-desk.svg"
install -m 644 "${ROOT}/assets/android-desk-128.png" %{buildroot}/usr/share/icons/hicolor/128x128/apps/android-desk.png
install -m 644 "${ROOT}/assets/android-desk-256.png" %{buildroot}/usr/share/icons/hicolor/256x256/apps/android-desk.png
install -m 644 "${ROOT}/assets/android-desk-256.png" %{buildroot}/usr/share/pixmaps/android-desk.png

%files
/usr/bin/android-desk
/usr/lib/android-desk/scrcpy
/usr/lib/android-desk/scrcpy-server
/usr/lib/android-desk/android-desk-companion.apk
/usr/share/doc/android-desk/THIRD_PARTY_LICENSES.txt
/usr/share/applications/android-desk.desktop
/usr/share/icons/hicolor/scalable/apps/android-desk.svg
/usr/share/icons/hicolor/128x128/apps/android-desk.png
/usr/share/icons/hicolor/256x256/apps/android-desk.png
/usr/share/pixmaps/android-desk.png
EOF

rpmbuild --define "_topdir $TOPDIR" --target x86_64 -bb "$TOPDIR/SPECS/android-desk.spec"

mkdir -p "$ROOT/dist"
RPM_FILE="$(find "$TOPDIR/RPMS" -name '*.rpm' | head -n1)"
OUT="$ROOT/dist/android-desk-${VERSION}-1.x86_64.rpm"
cp "$RPM_FILE" "$OUT"
ls -lh "$OUT"
