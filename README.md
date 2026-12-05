# Android Desk

A lightweight, open-source, DeX-style Android desktop workspace written in **Rust (`egui`/`eframe`)**, powered by **scrcpy 3.x** virtual displays and **ADB** — with **zero companion APK required**.

## Features
- **Multi-window Android Apps (DeX mode):** Launch individual Android apps in independent resizable desktop windows via `scrcpy --new-display=<WxH/DPI> --start-app=+<pkg>` with audio and UHID keyboard support.
- **Virtual Desktop & Full Phone Mirror:** Open a standalone Android virtual desktop display or mirror your full phone screen.
- **App Drawer:** Real Android app names via `scrcpy --list-apps` (with automatic `adb shell pm list packages` fallback), instant search, Pinned apps, optional system apps, launch-on-phone, and force-stop.
- **USB & Wireless ADB:** One-click `adb tcpip 5555` + Wi-Fi connect from USB, Android 11+ Wireless Debugging pairing (`adb pair`), direct Wi-Fi connect, recent endpoints, and optional auto-reconnect.
- **Controls, Media & Telemetry:** Live battery/charging/temperature, screen wake state, Media/Ring/Alarm volume mixer, navigation/power keys, active media playback controls, and ADB notification viewer with one-click app launch.
- **Window Size Presets:** Built-in presets (`Phone Portrait`, `Compact Window`, `Desktop HD`, `Tablet Landscape`, `Desktop FHD`) plus custom user presets persisted to `~/.config/android-desk/config.json`.
- **Smart Binary Discovery:** Automatically detects `adb` and `scrcpy 3.x` in `PATH` or reuses `/usr/lib/extendo/extendo-mirror` (with its sibling `scrcpy-server`).

## Usage
```bash
# Check detected ADB/scrcpy binaries and connected devices
cargo run -- --check

# Launch the desktop workspace UI
cargo run --release
```
