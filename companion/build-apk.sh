#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
COMP="$ROOT/companion"
SDK="${ANDROID_HOME:-$HOME/Android/Sdk}"
BT="$SDK/build-tools/35.0.0"
PLATFORM="$SDK/platforms/android-35/android.jar"
OUT_APK="$ROOT/assets/runtime/android-desk-companion.apk"

BUILD_DIR="$(mktemp -d)"
trap 'rm -rf "$BUILD_DIR"' EXIT

mkdir -p "$BUILD_DIR/res/mipmap-xxhdpi" "$BUILD_DIR/res/xml" "$BUILD_DIR/classes" "$BUILD_DIR/dex" "$BUILD_DIR/gen"
cp "$ROOT/assets/android-desk-128.png" "$BUILD_DIR/res/mipmap-xxhdpi/ic_launcher.png"
cp "$COMP/res/xml/accessibility_service_config.xml" "$BUILD_DIR/res/xml/accessibility_service_config.xml"

# 1. Compile & link Android resources into base APK
"$BT/aapt2" compile --dir "$BUILD_DIR/res" -o "$BUILD_DIR/res.zip"
"$BT/aapt2" link \
  -I "$PLATFORM" \
  --manifest "$COMP/AndroidManifest.xml" \
  --java "$BUILD_DIR/gen" \
  -o "$BUILD_DIR/unaligned.apk" \
  "$BUILD_DIR/res.zip"

# 2. Compile Java sources -> classes.dex
javac --release 11 \
  -cp "$PLATFORM" \
  -d "$BUILD_DIR/classes" \
  "$COMP/src/com/androiddesk/companion/MainActivity.java" \
  "$COMP/src/com/androiddesk/companion/BridgeService.java" \
  "$COMP/src/com/androiddesk/companion/MirrorService.java" \
  "$COMP/src/com/androiddesk/companion/TouchControlService.java"

"$BT/d8" --lib "$PLATFORM" --output "$BUILD_DIR/dex" "$BUILD_DIR/classes/com/androiddesk/companion/"*.class

# 3. Package classes.dex into APK, zipalign, and sign with persistent Android Desk debug/release key
(cd "$BUILD_DIR/dex" && zip -q "$BUILD_DIR/unaligned.apk" classes.dex)
"$BT/zipalign" -f 4 "$BUILD_DIR/unaligned.apk" "$BUILD_DIR/aligned.apk"

KEYSTORE="$HOME/.config/android-desk/companion.jks"
mkdir -p "$(dirname "$KEYSTORE")"
if [ ! -f "$KEYSTORE" ]; then
  keytool -genkeypair -v \
    -keystore "$KEYSTORE" \
    -storepass androiddesk \
    -keypass androiddesk \
    -alias androiddesk \
    -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Android Desk, OU=Companion, O=Android Desk, C=US" >/dev/null 2>&1
fi

mkdir -p "$(dirname "$OUT_APK")"
"$BT/apksigner" sign \
  --ks "$KEYSTORE" \
  --ks-key-alias androiddesk \
  --ks-pass pass:androiddesk \
  --key-pass pass:androiddesk \
  --out "$OUT_APK" \
  "$BUILD_DIR/aligned.apk"

"$BT/apksigner" verify "$OUT_APK"
ls -lh "$OUT_APK"
