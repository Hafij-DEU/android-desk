<div align="center">

<img src="assets/android-desk-256.png" width="112" alt="Android Desk icon">

# Android Desk

**Your Android phone as a desktop on your PC.**

Open phone apps in their own resizable windows, run a full virtual desktop, or mirror the screen.
DeX-style, written in Rust, powered by scrcpy 3.x and ADB.

[![Release](https://img.shields.io/github/v/release/Hafij-DEU/android-desk?label=release&color=2563eb)](https://github.com/Hafij-DEU/android-desk/releases/latest)
[![Build](https://github.com/Hafij-DEU/android-desk/actions/workflows/release.yml/badge.svg)](https://github.com/Hafij-DEU/android-desk/actions/workflows/release.yml)
![Rust](https://img.shields.io/badge/Rust-egui-orange?logo=rust)
![Platforms](https://img.shields.io/badge/runs%20on-Linux%20%7C%20Windows-informational)
![License: MIT](https://img.shields.io/badge/license-MIT-green)

<img src="docs/screenshots/app-drawer.png" alt="Android Desk app drawer with phone apps" width="900">

<br>

### Promo Video

<a href="https://github.com/Hafij-DEU/android-desk/releases/download/v0.7.3/android-desk-promo.mp4">
  <img src="docs/screenshots/promo-preview.webp" alt="Android Desk promo video preview" width="720">
</a>

<sub>▶ <a href="https://github.com/Hafij-DEU/android-desk/releases/download/v0.7.3/android-desk-promo.mp4">Watch full 40s promo video with audio (720p MP4)</a></sub>

</div>

## Highlights

- **Apps in windows.** Each Android app opens in its own desktop window on a scrcpy virtual
  display, with audio and a real keyboard (UHID). Or keep them as tabs inside Android Desk (App Group).
- **Virtual desktop and mirror.** A full Android desktop at the size you choose, or a mirror of the
  phone screen.
- **App drawer.** Real app names and icons, instant search, pinned apps on the taskbar, optional
  system apps, launch on the phone, force-stop.
- **Taskbar like a PC.** Back / Home / Recents, pinned apps, calls, messages, notifications,
  battery and clock.
- **Quick settings.** Wi-Fi, Bluetooth, mobile data, airplane mode, rotation, location, screen
  recording, volume mixer and media controls.
- **USB or Wi-Fi.** One click switches a USB phone to Wi-Fi ADB; Android 11+ Wireless Debugging
  pairing, recent endpoints and auto-reconnect.
- **Several phones.** Save devices, rename them and switch with `Ctrl` + `Alt` + `←` / `→`.
- **Window sizes.** Phone, Compact, HD, Tablet and FHD presets, plus your own.

## Screenshots

| Devices and Wi-Fi | Quick settings | Settings |
|---|---|---|
| <img src="docs/screenshots/devices.png" alt="Multi-device manager" width="300"> | <img src="docs/screenshots/quick-settings.png" alt="Quick settings panel" width="300"> | <img src="docs/screenshots/settings.png" alt="Settings window" width="300"> |

## No phone app needed

Android Desk works with plain ADB: turn on **USB debugging** (or Wireless Debugging) on the phone and
connect. Nothing has to be installed on the phone.

### Optional: Android Desk Companion

A small companion app (about 30 KB) is included for one extra feature: **mirror and touch control
over Wi-Fi with USB debugging turned off**. Install it from Android Desk (Wi-Fi button on the taskbar →
Install Companion App) or download `android-desk-companion.apk` from the release, then use **Connect Mirror** with the
phone's IP address. Skip it if you use ADB.

## Install

Download from the [latest release](https://github.com/Hafij-DEU/android-desk/releases/latest).

**Ubuntu / Debian**

```bash
sudo apt install ./android-desk_<version>_amd64.deb
```

**Fedora / openSUSE:** the `.rpm` from the release.

**Windows 10/11:** `setup.exe`, or the portable `.zip`.

scrcpy and its server are bundled. On Linux the `.deb` pulls in the `adb` package; the Windows
build ships `adb.exe` too.

## Requirements

- A phone with Android 10 or newer (virtual displays need it) and USB debugging on.
- Linux (X11 or Wayland) or Windows 10/11.

## Build from source

```bash
cargo build --release
./target/release/android-desk --check   # show the detected adb / scrcpy and connected phones
./target/release/android-desk
```

Linux build needs `libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev pkg-config nasm`.
Packages: `packaging/build-deb.sh`, `packaging/build-rpm.sh`, `packaging/windows/installer.iss`.
Releases are built by GitHub Actions on every `v*` tag.

Settings live in `~/.config/android-desk/config.json`.

## Credits

Built on [scrcpy](https://github.com/Genymobile/scrcpy) (Apache 2.0) and
[egui](https://github.com/emilk/egui). Third-party licences: `packaging/THIRD_PARTY_LICENSES.txt`.

## Privacy

Once a day the app tells the developer that one more device uses it, so the number of users is known. It sends four things: the app's name, its version, the system and a code. The code is a hash of the app, the month and the device's own machine number, so it cannot be turned back into a device and is a different one every month. No name, account, file or address is sent or stored. A new device waits 24 hours before the first time. Turn it off with **Count this device** in **Settings**.

## License

MIT
