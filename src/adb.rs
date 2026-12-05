use crate::model::{
    AdbDevice, AndroidApp, AudioStream, CallLogEntry, ContactEntry, DeviceKeyAction, DeviceState,
    DeviceTelemetry, MediaSessionInfo, NotificationItem, QuickToggle, SmsMessage, ToolStatus,
    TransportKind,
};
use crate::tools::quiet_cmd;
use anyhow::{anyhow, bail, Context, Result};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

pub fn run_adb(adb: &Path, args: &[&str]) -> Result<String> {
    let out = quiet_cmd(adb)
        .args(args)
        .output()
        .with_context(|| format!("failed to execute {}", adb.display()))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if !out.status.success() {
        let msg = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            format!("adb exited with {}", out.status)
        };
        bail!("{msg}");
    }
    Ok(stdout)
}

pub fn run_adb_shell(adb: &Path, serial: &str, shell_args: &[&str]) -> Result<String> {
    let mut args = Vec::with_capacity(shell_args.len() + 3);
    args.push("-s");
    args.push(serial);
    args.push("shell");
    args.extend_from_slice(shell_args);
    run_adb(adb, &args)
}

/// Wake an asleep phone and dismiss an unsecured swipe keyguard so virtual displays render
/// instead of showing a black frame.
pub fn wake_and_dismiss_keyguard(adb: &Path, serial: &str) {
    let _ = run_adb_shell(adb, serial, &["input", "keyevent", "KEYCODE_WAKEUP"]);
    let _ = run_adb_shell(adb, serial, &["wm", "dismiss-keyguard"]);
}

/// Fast check (~30ms) of whether Android's PowerManager is currently awake (`mWakefulness=Awake`).
pub fn is_device_awake(adb: &Path, serial: &str) -> Option<bool> {
    let out = run_adb_shell(adb, serial, &["dumpsys", "power"]).ok()?;
    for line in out.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("mWakefulness=") {
            return Some(v.eq_ignore_ascii_case("Awake"));
        }
    }
    None
}

pub const COMPANION_PACKAGE: &str = "com.androiddesk.companion";
const BUNDLED_COMPANION_APK: &[u8] = include_bytes!("../assets/runtime/android-desk-companion.apk");

pub fn is_companion_installed(adb: &Path, serial: &str) -> bool {
    run_adb_shell(adb, serial, &["pm", "path", COMPANION_PACKAGE])
        .map(|s| s.contains("package:"))
        .unwrap_or(false)
}

pub fn install_companion_apk(adb: &Path, serial: &str) -> Result<()> {
    let dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("android-desk");
    std::fs::create_dir_all(&dir).context("failed to create cache directory for companion APK")?;
    let apk_path = dir.join("android-desk-companion.apk");
    std::fs::write(&apk_path, BUNDLED_COMPANION_APK)
        .context("failed to write bundled companion APK")?;

    let path_str = apk_path.to_string_lossy().to_string();
    let out = run_adb(adb, &["-s", serial, "install", "-r", &path_str])?;
    if !out.contains("Success") {
        bail!("ADB install did not report Success: {}", out.trim());
    }
    // Launch companion once so the bridge service starts immediately
    let _ = open_companion_app(adb, serial);
    Ok(())
}

pub fn uninstall_companion_apk(adb: &Path, serial: &str) -> Result<()> {
    let out = run_adb(adb, &["-s", serial, "uninstall", COMPANION_PACKAGE])?;
    if !out.contains("Success") {
        bail!("Uninstall failed: {}", out.trim());
    }
    Ok(())
}

pub fn open_companion_app(adb: &Path, serial: &str) -> Result<()> {
    wake_and_dismiss_keyguard(adb, serial);
    run_adb_shell(
        adb,
        serial,
        &[
            "am",
            "start",
            "-n",
            "com.androiddesk.companion/.MainActivity",
        ],
    )?;
    Ok(())
}

pub fn ping_companion(adb: &Path, serial: &str) -> Result<()> {
    run_adb_shell(
        adb,
        serial,
        &[
            "am",
            "start-foreground-service",
            "-a",
            "com.androiddesk.companion.PING",
            "-n",
            "com.androiddesk.companion/.BridgeService",
        ],
    )?;
    Ok(())
}

pub fn list_devices(adb: &Path) -> Result<Vec<AdbDevice>> {
    let out = run_adb(adb, &["devices", "-l"])?;
    let mut devices = parse_devices_output(&out);
    for dev in &mut devices {
        if dev.state.is_ready() {
            populate_device_meta(adb, dev);
        }
    }
    Ok(devices)
}

fn populate_device_meta(adb: &Path, dev: &mut AdbDevice) {
    if let Ok(rel) = run_adb_shell(adb, &dev.serial, &["getprop", "ro.build.version.release"]) {
        let t = rel.trim();
        if !t.is_empty() {
            dev.android_version = Some(t.to_string());
        }
    }
    if let Ok(sdk) = run_adb_shell(adb, &dev.serial, &["getprop", "ro.build.version.sdk"]) {
        if let Ok(v) = sdk.trim().parse::<u32>() {
            dev.sdk_int = Some(v);
        }
    }
    if dev.model.is_empty() || dev.model == dev.serial {
        if let Ok(model) = run_adb_shell(adb, &dev.serial, &["getprop", "ro.product.model"]) {
            let t = model.trim();
            if !t.is_empty() {
                dev.model = t.to_string();
            }
        }
    }
    dev.wifi_ip = detect_wifi_ip(adb, &dev.serial);
}

fn detect_wifi_ip(adb: &Path, serial: &str) -> Option<String> {
    if let Ok(out) = run_adb_shell(adb, serial, &["ip", "route"]) {
        if let Some(ip) = parse_wifi_ip_from_route(&out) {
            return Some(ip);
        }
    }
    if let Ok(out) = run_adb_shell(adb, serial, &["ip", "-f", "inet", "addr", "show", "wlan0"]) {
        if let Some(ip) = parse_wifi_ip_from_addr(&out) {
            return Some(ip);
        }
    }
    None
}

pub fn parse_devices_output(out: &str) -> Vec<AdbDevice> {
    let mut result = Vec::new();
    for line in out.lines().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('*') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        let Some(raw_state) = parts.next() else {
            continue;
        };
        let state = match raw_state {
            "device" => DeviceState::Device,
            "unauthorized" => DeviceState::Unauthorized,
            "offline" => DeviceState::Offline,
            other => DeviceState::Other(other.to_string()),
        };

        let mut model = String::new();
        let mut product = String::new();
        for kv in parts {
            if let Some(v) = kv.strip_prefix("model:") {
                model = v.replace('_', " ");
            } else if let Some(v) = kv.strip_prefix("product:") {
                product = v.to_string();
            }
        }
        if model.is_empty() {
            model = serial.to_string();
        }

        let transport = if serial.contains(':') || serial.contains("_adb-tls-connect") {
            TransportKind::Wifi
        } else {
            TransportKind::Usb
        };

        result.push(AdbDevice {
            serial: serial.to_string(),
            state,
            model,
            product,
            transport,
            android_version: None,
            sdk_int: None,
            wifi_ip: None,
        });
    }
    result
}

pub fn parse_wifi_ip_from_route(out: &str) -> Option<String> {
    for line in out.lines() {
        if !line.contains("wlan") && !line.contains("src ") {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        for pair in tokens.windows(2) {
            if pair[0] == "src" && is_ipv4(pair[1]) && !pair[1].starts_with("127.") {
                return Some(pair[1].to_string());
            }
        }
    }
    None
}

pub fn parse_wifi_ip_from_addr(out: &str) -> Option<String> {
    for line in out.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("inet ") {
            if let Some(cidr) = rest.split_whitespace().next() {
                let ip = cidr.split('/').next().unwrap_or("");
                if is_ipv4(ip) && !ip.starts_with("127.") {
                    return Some(ip.to_string());
                }
            }
        }
    }
    None
}

fn is_ipv4(s: &str) -> bool {
    let mut parts = s.split('.');
    let mut count = 0;
    for p in parts.by_ref() {
        if p.parse::<u8>().is_err() {
            return false;
        }
        count += 1;
    }
    count == 4
}

/// Lists installed apps on the device. Prefers `scrcpy --list-apps` (gives real localized
/// app labels without installing any companion APK), falling back to `adb shell pm list packages`.
pub fn list_apps(tools: &ToolStatus, serial: &str, include_system: bool) -> Result<Vec<AndroidApp>> {
    if let (Some(scrcpy), Some(adb)) = (&tools.scrcpy_path, &tools.adb_path) {
        if tools.scrcpy_supports_vd {
            let mut cmd = quiet_cmd(scrcpy);
            cmd.args(["-s", serial, "--list-apps"]).env("ADB", adb);
            if let Some(srv) = &tools.scrcpy_server_path {
                cmd.env("SCRCPY_SERVER_PATH", srv);
            }
            if let Ok(out) = cmd.output() {
                if out.status.success() {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let parsed = parse_scrcpy_list_apps(&stdout, include_system);
                    if !parsed.is_empty() {
                        return Ok(parsed);
                    }
                }
            }
        }
    }

    let adb = tools
        .adb_path
        .as_ref()
        .ok_or_else(|| anyhow!("ADB not found"))?;
    let mut apps = Vec::new();
    if let Ok(user_out) = run_adb_shell(adb, serial, &["pm", "list", "packages", "-3"]) {
        apps.extend(parse_pm_packages(&user_out, false));
    }
    if include_system {
        if let Ok(sys_out) = run_adb_shell(adb, serial, &["pm", "list", "packages", "-s"]) {
            apps.extend(parse_pm_packages(&sys_out, true));
        }
    }
    apps.sort_by(|a, b| {
        a.label
            .to_lowercase()
            .cmp(&b.label.to_lowercase())
            .then_with(|| a.package.cmp(&b.package))
    });
    Ok(apps)
}

pub fn parse_scrcpy_list_apps(out: &str, include_system: bool) -> Vec<AndroidApp> {
    let mut apps = Vec::new();
    let mut seen = HashSet::new();
    for line in out.lines() {
        let trimmed = line.trim();
        let (is_system, rest) = if let Some(r) = trimmed.strip_prefix("* ") {
            (true, r.trim())
        } else if let Some(r) = trimmed.strip_prefix("- ") {
            (false, r.trim())
        } else {
            continue;
        };
        if is_system && !include_system {
            continue;
        }
        // Format: "<App Name>   <package.name>" (last whitespace-separated token is package).
        let Some((left, pkg)) = rest.rsplit_once(char::is_whitespace) else {
            continue;
        };
        let pkg = pkg.trim();
        let label = left.trim();
        if !validate_package_name(pkg) || !seen.insert(pkg.to_string()) {
            continue;
        }
        let clean_label = if label.is_empty() {
            pretty_name_from_package(pkg)
        } else {
            label.to_string()
        };
        apps.push(AndroidApp {
            package: pkg.to_string(),
            label: clean_label,
            is_system,
        });
    }
    apps.sort_by(|a, b| {
        a.label
            .to_lowercase()
            .cmp(&b.label.to_lowercase())
            .then_with(|| a.package.cmp(&b.package))
    });
    apps
}

pub fn parse_pm_packages(out: &str, is_system: bool) -> Vec<AndroidApp> {
    let mut apps = Vec::new();
    let mut seen = HashSet::new();
    for line in out.lines() {
        let Some(pkg) = line.trim().strip_prefix("package:") else {
            continue;
        };
        let pkg = pkg.trim();
        if !validate_package_name(pkg) || !seen.insert(pkg.to_string()) {
            continue;
        }
        apps.push(AndroidApp {
            package: pkg.to_string(),
            label: pretty_name_from_package(pkg),
            is_system,
        });
    }
    apps
}

pub fn pretty_name_from_package(pkg: &str) -> String {
    let known = match pkg {
        "com.whatsapp" => Some("WhatsApp"),
        "com.google.android.youtube" => Some("YouTube"),
        "com.android.chrome" => Some("Chrome"),
        "org.telegram.messenger" => Some("Telegram"),
        "com.instagram.android" => Some("Instagram"),
        "com.spotify.music" => Some("Spotify"),
        "com.discord" => Some("Discord"),
        "com.android.settings" => Some("Settings"),
        "com.google.android.gm" => Some("Gmail"),
        "com.google.android.apps.maps" => Some("Google Maps"),
        "com.google.android.apps.photos" => Some("Google Photos"),
        "com.google.android.apps.docs" => Some("Google Drive"),
        "org.mozilla.firefox" => Some("Firefox"),
        "com.brave.browser" => Some("Brave"),
        "io.github.hafijbge.meshdrop" => Some("MeshDrop"),
        "io.github.hafijbge.extendo" => Some("Extendo"),
        _ => None,
    };
    if let Some(name) = known {
        return name.to_string();
    }

    let parts: Vec<&str> = pkg.split('.').collect();
    let candidate = parts
        .iter()
        .rev()
        .find(|seg| !matches!(**seg, "android" | "app" | "mobile" | "client" | "free"))
        .copied()
        .unwrap_or(pkg);

    let mut chars = candidate.chars();
    match chars.next() {
        None => pkg.to_string(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

pub fn fetch_telemetry(adb: &Path, serial: &str) -> DeviceTelemetry {
    let mut t = DeviceTelemetry::default();
    if let Ok(batt) = run_adb_shell(adb, serial, &["dumpsys", "battery"]) {
        parse_battery_dumpsys(&batt, &mut t);
    }
    if let Ok(power) = run_adb_shell(adb, serial, &["dumpsys", "power"]) {
        for line in power.lines() {
            if let Some(val) = line.trim().strip_prefix("mWakefulness=") {
                t.screen_awake = Some(val.eq_ignore_ascii_case("Awake"));
                break;
            }
        }
    }
    if let Ok(audio) = run_adb_shell(adb, serial, &["dumpsys", "audio"]) {
        parse_audio_dumpsys(&audio, &mut t);
    }
    // Batch all Quick Settings states in a single fast shell invocation.
    let qs_cmd = "echo wifi=$(settings get global wifi_on); \
                  echo bt=$(settings get global bluetooth_on); \
                  echo data=$(settings get global mobile_data); \
                  echo air=$(settings get global airplane_mode_on); \
                  echo rot=$(settings get system accelerometer_rotation); \
                  echo loc=$(settings get secure location_mode)";
    if let Ok(qs) = run_adb_shell(adb, serial, &[qs_cmd]) {
        parse_quick_settings_output(&qs, &mut t);
    }
    t
}

pub fn parse_quick_settings_output(out: &str, t: &mut DeviceTelemetry) {
    for line in out.lines() {
        let trimmed = line.trim();
        if let Some(v) = trimmed.strip_prefix("wifi=") {
            t.wifi_on = parse_setting_bool(v);
        } else if let Some(v) = trimmed.strip_prefix("bt=") {
            t.bluetooth_on = parse_setting_bool(v);
        } else if let Some(v) = trimmed.strip_prefix("data=") {
            t.mobile_data_on = parse_setting_bool(v);
        } else if let Some(v) = trimmed.strip_prefix("air=") {
            t.airplane_on = parse_setting_bool(v);
        } else if let Some(v) = trimmed.strip_prefix("rot=") {
            t.auto_rotate_on = parse_setting_bool(v);
        } else if let Some(v) = trimmed.strip_prefix("loc=") {
            t.location_on = v.trim().parse::<u32>().ok().map(|m| m > 0);
        }
    }
}

fn parse_setting_bool(raw: &str) -> Option<bool> {
    match raw.trim() {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}

pub fn apply_quick_toggle(
    adb: &Path,
    serial: &str,
    toggle: QuickToggle,
    current: &DeviceTelemetry,
) -> Result<&'static str> {
    match toggle {
        QuickToggle::Wifi => {
            let next = !current.wifi_on.unwrap_or(true);
            run_adb_shell(adb, serial, &["svc", "wifi", if next { "enable" } else { "disable" }])?;
            Ok(if next { "Wi-Fi enabled" } else { "Wi-Fi disabled" })
        }
        QuickToggle::Bluetooth => {
            let next = !current.bluetooth_on.unwrap_or(false);
            run_adb_shell(
                adb,
                serial,
                &["svc", "bluetooth", if next { "enable" } else { "disable" }],
            )?;
            Ok(if next { "Bluetooth enabled" } else { "Bluetooth disabled" })
        }
        QuickToggle::Mute => {
            send_key(adb, serial, DeviceKeyAction::VolumeMute)?;
            Ok("Toggled mute")
        }
        QuickToggle::MobileData => {
            let next = !current.mobile_data_on.unwrap_or(false);
            run_adb_shell(
                adb,
                serial,
                &["svc", "data", if next { "enable" } else { "disable" }],
            )?;
            Ok(if next { "Mobile data enabled" } else { "Mobile data disabled" })
        }
        QuickToggle::Airplane => {
            let next = !current.airplane_on.unwrap_or(false);
            run_adb_shell(
                adb,
                serial,
                &[
                    "cmd",
                    "connectivity",
                    "airplane-mode",
                    if next { "enable" } else { "disable" },
                ],
            )?;
            Ok(if next { "Airplane mode ON" } else { "Airplane mode OFF" })
        }
        QuickToggle::AutoRotate => {
            let next = !current.auto_rotate_on.unwrap_or(false);
            run_adb_shell(
                adb,
                serial,
                &[
                    "settings",
                    "put",
                    "system",
                    "accelerometer_rotation",
                    if next { "1" } else { "0" },
                ],
            )?;
            Ok(if next { "Auto-rotate ON" } else { "Auto-rotate OFF" })
        }
        QuickToggle::Location => {
            let next = !current.location_on.unwrap_or(false);
            run_adb_shell(
                adb,
                serial,
                &[
                    "settings",
                    "put",
                    "secure",
                    "location_mode",
                    if next { "3" } else { "0" },
                ],
            )?;
            Ok(if next { "Location ON" } else { "Location OFF" })
        }
        QuickToggle::Screen => {
            let awake = current.screen_awake.unwrap_or(true);
            send_key(
                adb,
                serial,
                if awake {
                    DeviceKeyAction::Sleep
                } else {
                    DeviceKeyAction::WakeUp
                },
            )?;
            Ok(if awake { "Phone screen off" } else { "Phone screen awake" })
        }
        QuickToggle::Record => Ok("Handled by WindowManager"),
    }
}

pub fn parse_battery_dumpsys(out: &str, t: &mut DeviceTelemetry) {
    let mut ac = false;
    let mut usb = false;
    let mut wireless = false;
    let mut status_code: Option<u32> = None;

    for line in out.lines() {
        let trimmed = line.trim();
        if let Some(v) = trimmed.strip_prefix("level:") {
            if let Ok(n) = v.trim().parse::<u8>() {
                t.battery_level = Some(n.min(100));
            }
        } else if let Some(v) = trimmed.strip_prefix("temperature:") {
            if let Ok(tenths) = v.trim().parse::<f32>() {
                t.temperature_c = Some(tenths / 10.0);
            }
        } else if let Some(v) = trimmed.strip_prefix("AC powered:") {
            ac = v.trim().eq_ignore_ascii_case("true");
        } else if let Some(v) = trimmed.strip_prefix("USB powered:") {
            usb = v.trim().eq_ignore_ascii_case("true");
        } else if let Some(v) = trimmed.strip_prefix("Wireless powered:") {
            wireless = v.trim().eq_ignore_ascii_case("true");
        } else if let Some(v) = trimmed.strip_prefix("status:") {
            status_code = v.trim().parse::<u32>().ok();
        }
    }
    t.charging = ac || usb || wireless || matches!(status_code, Some(2));
}

pub fn parse_audio_dumpsys(out: &str, t: &mut DeviceTelemetry) {
    let mut section: Option<AudioStream> = None;
    let mut cur_max: Option<u32> = None;
    let mut cur_val: Option<u32> = None;

    let flush = |sec: Option<AudioStream>,
                 val: Option<u32>,
                 max: Option<u32>,
                 t: &mut DeviceTelemetry| {
        if let (Some(s), Some(v), Some(m)) = (sec, val, max) {
            if m > 0 {
                match s {
                    AudioStream::Media => t.volume_media = Some((v.min(m), m)),
                    AudioStream::Ring => t.volume_ring = Some((v.min(m), m)),
                    AudioStream::Alarm => t.volume_alarm = Some((v.min(m), m)),
                }
            }
        }
    };

    for line in out.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("- STREAM_") {
            flush(section, cur_val, cur_max, t);
            cur_max = None;
            cur_val = None;
            section = if rest.starts_with("MUSIC:") {
                Some(AudioStream::Media)
            } else if rest.starts_with("RING:") {
                Some(AudioStream::Ring)
            } else if rest.starts_with("ALARM:") {
                Some(AudioStream::Alarm)
            } else {
                None
            };
            continue;
        }
        if section.is_none() {
            continue;
        }
        if let Some(v) = trimmed.strip_prefix("Muted:") {
            if matches!(section, Some(AudioStream::Media)) {
                t.muted = v.trim().eq_ignore_ascii_case("true");
            }
        } else if let Some(v) = trimmed.strip_prefix("Max:") {
            cur_max = v.trim().parse::<u32>().ok();
        } else if let Some(v) = trimmed.strip_prefix("Current:") {
            // Examples:
            // "2 (speaker): 8, 40000000 (default): 8"
            // "40000000 (default): 12"
            let mut chosen: Option<u32> = None;
            for entry in v.split(',') {
                if let Some((dev_part, num_part)) = entry.rsplit_once(':') {
                    if let Ok(n) = num_part.trim().parse::<u32>() {
                        if dev_part.contains("speaker") || dev_part.contains("default") {
                            chosen = Some(n);
                            if dev_part.contains("speaker") {
                                break;
                            }
                        } else if chosen.is_none() {
                            chosen = Some(n);
                        }
                    }
                }
            }
            if chosen.is_some() {
                cur_val = chosen;
            }
        }
    }
    flush(section, cur_val, cur_max, t);
}

pub fn fetch_media_session(adb: &Path, serial: &str) -> MediaSessionInfo {
    match run_adb_shell(adb, serial, &["dumpsys", "media_session"]) {
        Ok(out) => parse_media_session_dumpsys(&out),
        Err(_) => MediaSessionInfo::default(),
    }
}

pub fn parse_media_session_dumpsys(out: &str) -> MediaSessionInfo {
    let mut best: Option<MediaSessionInfo> = None;
    let mut current: Option<MediaSessionInfo> = None;
    let mut current_active = false;

    let commit = |cur: &mut Option<MediaSessionInfo>,
                  active: bool,
                  best: &mut Option<MediaSessionInfo>| {
        if let Some(info) = cur.take() {
            if !info.title.is_empty() || !info.package.is_empty() {
                let replace = match best {
                    None => active || info.playing || !info.title.is_empty(),
                    Some(prev) => {
                        (info.playing && !prev.playing)
                            || (active && !prev.playing && prev.title.is_empty())
                    }
                };
                if replace {
                    *best = Some(info);
                }
            }
        }
    };

    for line in out.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("package=")
            || (trimmed.contains("package=") && trimmed.contains("userId="))
        {
            commit(&mut current, current_active, &mut best);
            current_active = false;
            if let Some(pkg) = extract_token_value(trimmed, "package=") {
                current = Some(MediaSessionInfo {
                    package: pkg.to_string(),
                    ..Default::default()
                });
            }
            continue;
        }

        if let Some(cur) = current.as_mut() {
            if trimmed.starts_with("active=") {
                current_active = trimmed.contains("active=true");
            } else if trimmed.starts_with("state=PlaybackState") {
                // Android PlaybackState: STATE_PLAYING = 3
                if trimmed.contains("state=3") || trimmed.contains("state=PLAYING") {
                    cur.playing = true;
                }
            } else if let Some(desc_idx) = trimmed.find("description=") {
                let desc = trimmed[desc_idx + "description=".len()..].trim();
                let parts: Vec<&str> = desc.split(", ").collect();
                let clean = |s: &str| {
                    let t = s.trim();
                    if t.eq_ignore_ascii_case("null") {
                        String::new()
                    } else {
                        t.to_string()
                    }
                };
                if let Some(title) = parts.first() {
                    cur.title = clean(title);
                }
                if let Some(artist) = parts.get(1) {
                    cur.artist = clean(artist);
                }
                if let Some(album) = parts.get(2) {
                    cur.album = clean(album);
                }
            }
        }
    }
    commit(&mut current, current_active, &mut best);
    best.unwrap_or_default()
}

pub fn fetch_notifications(adb: &Path, serial: &str) -> Vec<NotificationItem> {
    if let Ok(out) = run_adb_shell(adb, serial, &["dumpsys", "notification", "--noredact"]) {
        let items = parse_notifications_dumpsys(&out);
        if !items.is_empty() {
            return items;
        }
    }
    if let Ok(out) = run_adb_shell(adb, serial, &["dumpsys", "notification"]) {
        return parse_notifications_dumpsys(&out);
    }
    Vec::new()
}

pub fn parse_notifications_dumpsys(out: &str) -> Vec<NotificationItem> {
    let mut items: Vec<NotificationItem> = Vec::new();
    let mut seen: BTreeMap<(String, String, String), ()> = BTreeMap::new();

    let mut cur_id = String::new();
    let mut cur_pkg = String::new();
    let mut cur_title = String::new();
    let mut cur_text = String::new();
    let mut cur_clearable = true;
    let mut in_record = false;

    let flush = |in_rec: &mut bool,
                 id: &mut String,
                 pkg: &mut String,
                 title: &mut String,
                 text: &mut String,
                 clearable: &mut bool,
                 seen: &mut BTreeMap<(String, String, String), ()>,
                 items: &mut Vec<NotificationItem>| {
        if *in_rec && !pkg.is_empty() && (!title.is_empty() || !text.is_empty()) {
            let key = (pkg.clone(), title.clone(), text.clone());
            if seen.insert(key, ()).is_none() {
                items.push(NotificationItem {
                    id: id.clone(),
                    app_name: pretty_name_from_package(pkg),
                    package: pkg.clone(),
                    title: title.clone(),
                    text: text.clone(),
                    clearable: *clearable,
                });
            }
        }
        *in_rec = false;
        id.clear();
        pkg.clear();
        title.clear();
        text.clear();
        *clearable = true;
    };

    for line in out.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("NotificationRecord(") {
            flush(
                &mut in_record,
                &mut cur_id,
                &mut cur_pkg,
                &mut cur_title,
                &mut cur_text,
                &mut cur_clearable,
                &mut seen,
                &mut items,
            );
            in_record = true;
            if let Some(pkg) = extract_token_value(trimmed, "pkg=") {
                cur_pkg = pkg.to_string();
            }
            if let Some(key) = extract_token_value(trimmed, "key=") {
                cur_id = key.to_string();
            }
            continue;
        }
        if !in_record {
            continue;
        }
        if trimmed.starts_with("android.title=") {
            cur_title = clean_notification_value(trimmed.trim_start_matches("android.title="));
        } else if trimmed.starts_with("android.text=") {
            cur_text = clean_notification_value(trimmed.trim_start_matches("android.text="));
        } else if trimmed.starts_with("android.bigText=") && cur_text.is_empty() {
            cur_text = clean_notification_value(trimmed.trim_start_matches("android.bigText="));
        } else if trimmed.starts_with("isClearable=") {
            cur_clearable = trimmed.contains("true");
        }
    }
    flush(
        &mut in_record,
        &mut cur_id,
        &mut cur_pkg,
        &mut cur_title,
        &mut cur_text,
        &mut cur_clearable,
        &mut seen,
        &mut items,
    );

    items.truncate(40);
    items
}

fn clean_notification_value(raw: &str) -> String {
    let s = raw.trim();
    // Format from dumpsys: "String (Hello world)" or "SpannableString (Hello)" or "null"
    if s.eq_ignore_ascii_case("null") || s.contains("<redacted>") {
        return String::new();
    }
    if let (Some(open), Some(close)) = (s.find('('), s.rfind(')')) {
        if close > open {
            return s[open + 1..close].trim().to_string();
        }
    }
    s.to_string()
}

fn extract_token_value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let idx = line.find(key)?;
    let rest = &line[idx + key.len()..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == ')' || c == ',')
        .unwrap_or(rest.len());
    let val = &rest[..end];
    if val.is_empty() {
        None
    } else {
        Some(val)
    }
}

pub fn send_key(adb: &Path, serial: &str, action: DeviceKeyAction) -> Result<()> {
    run_adb_shell(adb, serial, &["input", "keyevent", action.keycode()])?;
    Ok(())
}

pub fn set_volume(adb: &Path, serial: &str, stream: AudioStream, level: u32) -> Result<()> {
    let stream_s = stream.stream_id().to_string();
    let level_s = level.to_string();
    // Android 10+ standard shell volume command:
    if run_adb_shell(
        adb,
        serial,
        &[
            "cmd",
            "media_session",
            "volume",
            "--stream",
            &stream_s,
            "--set",
            &level_s,
        ],
    )
    .is_ok()
    {
        return Ok(());
    }
    // Fallback for older Android builds:
    run_adb_shell(
        adb,
        serial,
        &["media", "volume", "--stream", &stream_s, "--set", &level_s],
    )?;
    Ok(())
}

pub fn launch_on_phone(adb: &Path, serial: &str, package: &str) -> Result<()> {
    if !validate_package_name(package) {
        bail!("invalid Android package name: {package}");
    }
    run_adb_shell(
        adb,
        serial,
        &[
            "monkey",
            "-p",
            package,
            "-c",
            "android.intent.category.LAUNCHER",
            "1",
        ],
    )?;
    Ok(())
}

pub fn force_stop_app(adb: &Path, serial: &str, package: &str) -> Result<()> {
    if !validate_package_name(package) {
        bail!("invalid Android package name: {package}");
    }
    run_adb_shell(adb, serial, &["am", "force-stop", package])?;
    Ok(())
}

pub fn search_google_on_phone(adb: &Path, serial: &str, query: &str) -> Result<()> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return launch_on_phone(adb, serial, "com.google.android.googlequicksearchbox");
    }
    // Single-quote shell escaping so arbitrary search text cannot break `adb shell`.
    let escaped = format!("'{}'", trimmed.replace('\'', "'\\''"));
    let cmd = format!(
        "am start -a android.intent.action.WEB_SEARCH -p com.google.android.googlequicksearchbox --es query {escaped}"
    );
    if run_adb_shell(adb, serial, &[&cmd]).is_ok() {
        return Ok(());
    }
    // Fallback if Google app is disabled/missing on the phone
    let fallback = format!(
        "am start -a android.intent.action.WEB_SEARCH --es query {escaped}"
    );
    run_adb_shell(adb, serial, &[&fallback])?;
    Ok(())
}

pub fn validate_phone_number(raw: &str) -> Result<String> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '(' | ')'))
        .collect();
    if cleaned.is_empty()
        || cleaned.len() > 32
        || !cleaned
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '+' | '*' | '#'))
    {
        bail!("Invalid phone number: {}", raw.trim());
    }
    Ok(cleaned)
}

pub fn place_call(adb: &Path, serial: &str, number: &str) -> Result<()> {
    let clean = validate_phone_number(number)?;
    let uri = format!("tel:{clean}");
    if run_adb_shell(adb, serial, &["am", "start", "-a", "android.intent.action.CALL", "-d", &uri])
        .is_ok()
    {
        return Ok(());
    }
    run_adb_shell(adb, serial, &["am", "start", "-a", "android.intent.action.DIAL", "-d", &uri])?;
    Ok(())
}

pub fn compose_sms(adb: &Path, serial: &str, number: &str, body: &str) -> Result<()> {
    let clean = validate_phone_number(number)?;
    let trimmed = body.trim();
    let escaped_body = format!("'{}'", trimmed.replace('\'', "'\\''"));
    let cmd = if trimmed.is_empty() {
        format!("am start -a android.intent.action.SENDTO -d smsto:{clean}")
    } else {
        format!(
            "am start -a android.intent.action.SENDTO -d smsto:{clean} --es sms_body {escaped_body}"
        )
    };
    run_adb_shell(adb, serial, &[&cmd])?;
    Ok(())
}

pub fn fetch_call_log(adb: &Path, serial: &str) -> Vec<CallLogEntry> {
    let cmd = "content query --uri content://call_log/calls --projection number:name:type:duration --sort 'date DESC'";
    match run_adb_shell(adb, serial, &[cmd]) {
        Ok(out) => parse_call_log_output(&out),
        Err(_) => Vec::new(),
    }
}

pub fn parse_call_log_output(out: &str) -> Vec<CallLogEntry> {
    let mut entries = Vec::new();
    for line in out.lines() {
        let Some(rest) = line.trim().strip_prefix("Row:") else {
            continue;
        };
        let Some(num_idx) = rest.find("number=") else {
            continue;
        };
        let after_num = &rest[num_idx + "number=".len()..];
        let (number, rem) = split_content_field(after_num, ", name=");
        let (raw_name, rem) = split_content_field(rem, ", type=");
        let (type_s, rem) = split_content_field(rem, ", duration=");
        let dur_s = rem.trim();
        let name = if raw_name.is_empty() || raw_name.eq_ignore_ascii_case("NULL") {
            String::new()
        } else {
            raw_name.to_string()
        };
        if !number.is_empty() {
            entries.push(CallLogEntry {
                number: number.to_string(),
                name,
                call_type: type_s.parse::<u8>().unwrap_or(0),
                duration_secs: dur_s.parse::<u32>().unwrap_or(0),
            });
            if entries.len() >= 40 {
                break;
            }
        }
    }
    entries
}

pub fn fetch_contacts(adb: &Path, serial: &str) -> Vec<ContactEntry> {
    let cmd = "content query --uri content://com.android.contacts/data/phones --projection display_name:data1";
    match run_adb_shell(adb, serial, &[cmd]) {
        Ok(out) => parse_contacts_output(&out),
        Err(_) => Vec::new(),
    }
}

pub fn parse_contacts_output(out: &str) -> Vec<ContactEntry> {
    let mut contacts = Vec::new();
    let mut seen = HashSet::new();
    for line in out.lines() {
        let Some(rest) = line.trim().strip_prefix("Row:") else {
            continue;
        };
        let Some(name_idx) = rest.find("display_name=") else {
            continue;
        };
        let after_name = &rest[name_idx + "display_name=".len()..];
        let (name, num_raw) = split_content_field(after_name, ", data1=");
        let number = num_raw.trim();
        let name = name.trim();
        if !name.is_empty()
            && !number.is_empty()
            && !number.eq_ignore_ascii_case("NULL")
            && seen.insert((name.to_lowercase(), number.to_string()))
        {
            contacts.push(ContactEntry {
                name: name.to_string(),
                number: number.to_string(),
            });
        }
    }
    contacts.sort_by_key(|a| a.name.to_lowercase());
    contacts
}

pub fn fetch_sms(adb: &Path, serial: &str) -> Vec<SmsMessage> {
    let cmd = "content query --uri content://sms --projection address:type:body --sort 'date DESC'";
    match run_adb_shell(adb, serial, &[cmd]) {
        Ok(out) => parse_sms_output(&out),
        Err(_) => Vec::new(),
    }
}

pub fn parse_sms_output(out: &str) -> Vec<SmsMessage> {
    let mut msgs = Vec::new();
    for line in out.lines() {
        let Some(rest) = line.trim().strip_prefix("Row:") else {
            continue;
        };
        let Some(addr_idx) = rest.find("address=") else {
            continue;
        };
        let after_addr = &rest[addr_idx + "address=".len()..];
        let (address, rem) = split_content_field(after_addr, ", type=");
        let (type_s, body_raw) = split_content_field(rem, ", body=");
        let body = body_raw.trim();
        if !address.is_empty() && !body.is_empty() {
            msgs.push(SmsMessage {
                address: address.trim().to_string(),
                incoming: type_s.trim() == "1",
                body: body.to_string(),
            });
            if msgs.len() >= 40 {
                break;
            }
        }
    }
    msgs
}

fn split_content_field<'a>(s: &'a str, delim: &str) -> (&'a str, &'a str) {
    match s.find(delim) {
        Some(idx) => (&s[..idx], &s[idx + delim.len()..]),
        None => (s, ""),
    }
}

pub fn enable_tcpip(adb: &Path, serial: &str, port: u16) -> Result<String> {
    let port_s = port.to_string();
    run_adb(adb, &["-s", serial, "tcpip", &port_s])
}

pub fn connect_wifi(adb: &Path, endpoint: &str) -> Result<String> {
    let ep = validate_wifi_endpoint(endpoint)?;
    let out = run_adb(adb, &["connect", &ep])?;
    if out.to_lowercase().contains("failed") || out.to_lowercase().contains("cannot connect") {
        bail!("{}", out.trim());
    }
    Ok(out.trim().to_string())
}

pub fn pair_wifi(adb: &Path, endpoint: &str, code: &str) -> Result<String> {
    let ep = validate_wifi_endpoint(endpoint)?;
    let trimmed_code = code.trim();
    if trimmed_code.len() != 6 || !trimmed_code.chars().all(|c| c.is_ascii_digit()) {
        bail!("Pairing code must be a 6-digit number");
    }
    let out = run_adb(adb, &["pair", &ep, trimmed_code])?;
    if out.to_lowercase().contains("failed") {
        bail!("{}", out.trim());
    }
    Ok(out.trim().to_string())
}

pub fn disconnect_wifi(adb: &Path, endpoint: &str) -> Result<String> {
    let ep = validate_wifi_endpoint(endpoint)?;
    let out = run_adb(adb, &["disconnect", &ep])?;
    Ok(out.trim().to_string())
}

pub fn validate_package_name(pkg: &str) -> bool {
    if pkg.len() < 3 || pkg.len() > 256 || !pkg.contains('.') {
        return false;
    }
    pkg.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && !pkg.starts_with('.')
        && !pkg.ends_with('.')
        && !pkg.contains("..")
}

pub fn validate_wifi_endpoint(raw: &str) -> Result<String> {
    let ep = raw.trim();
    let Some((host, port_s)) = ep.rsplit_once(':') else {
        bail!("Expected host:port (for example 192.168.1.42:5555)");
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':' | b'[' | b']'))
    {
        bail!("Invalid host in endpoint: {ep}");
    }
    let port: u16 = port_s
        .parse()
        .map_err(|_| anyhow!("Invalid port in endpoint: {ep}"))?;
    if port == 0 {
        bail!("Port must be between 1 and 65535");
    }
    Ok(ep.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_adb_devices_list() {
        let sample = "\
List of devices attached
16dfb3ff               device usb:1-2 product:vayu_global model:M2102J20SG device:vayu transport_id:1
192.168.1.42:5555      device product:tecno model:TECNO_BG7 device:BG7 transport_id:2
ABCDEF1234             unauthorized usb:1-3 transport_id:3
";
        let devs = parse_devices_output(sample);
        assert_eq!(devs.len(), 3);
        assert_eq!(devs[0].serial, "16dfb3ff");
        assert_eq!(devs[0].model, "M2102J20SG");
        assert_eq!(devs[0].transport, TransportKind::Usb);
        assert_eq!(devs[0].state, DeviceState::Device);

        assert_eq!(devs[1].serial, "192.168.1.42:5555");
        assert_eq!(devs[1].model, "TECNO BG7");
        assert_eq!(devs[1].transport, TransportKind::Wifi);

        assert_eq!(devs[2].state, DeviceState::Unauthorized);
    }

    #[test]
    fn parses_scrcpy_list_apps_output() {
        let sample = "\
List of apps:
 * Settings                             com.android.settings
 - WhatsApp                             com.whatsapp
 - YouTube                              com.google.android.youtube
";
        let user_only = parse_scrcpy_list_apps(sample, false);
        assert_eq!(user_only.len(), 2);
        assert_eq!(user_only[0].label, "WhatsApp");
        assert_eq!(user_only[0].package, "com.whatsapp");
        assert_eq!(user_only[1].label, "YouTube");

        let with_sys = parse_scrcpy_list_apps(sample, true);
        assert_eq!(with_sys.len(), 3);
        assert!(with_sys.iter().any(|a| a.is_system && a.label == "Settings"));
    }

    #[test]
    fn parses_battery_and_audio_dumpsys() {
        let batt = "\
Current Battery Service state:
  AC powered: false
  USB powered: true
  Wireless powered: false
  status: 2
  level: 84
  temperature: 315
";
        let mut t = DeviceTelemetry::default();
        parse_battery_dumpsys(batt, &mut t);
        assert_eq!(t.battery_level, Some(84));
        assert!(t.charging);
        assert_eq!(t.temperature_c, Some(31.5));

        let audio = "\
- STREAM_MUSIC:
   Muted: false
   Min: 0
   Max: 15
   Current: 2 (speaker): 9, 40000000 (default): 11
- STREAM_RING:
   Min: 0
   Max: 7
   Current: 2 (speaker): 5
";
        parse_audio_dumpsys(audio, &mut t);
        assert_eq!(t.volume_media, Some((9, 15)));
        assert_eq!(t.volume_ring, Some((5, 7)));
    }

    #[test]
    fn parses_media_session_and_notifications() {
        let media = "\
Sessions Stack - have 1 sessions:
  Spotify com.spotify.music/SpotifySession (userId=0)
    ownerPid=1234, ownerUid=10123, userId=0
    package=com.spotify.music
    active=true
    state=PlaybackState {state=3, position=12345}
    metadata: size=4, description=Blinding Lights, The Weeknd, After Hours
";
        let info = parse_media_session_dumpsys(media);
        assert_eq!(info.package, "com.spotify.music");
        assert!(info.playing);
        assert_eq!(info.title, "Blinding Lights");
        assert_eq!(info.artist, "The Weeknd");
        assert_eq!(info.album, "After Hours");

        let notif = "\
  NotificationRecord(0x1234 pkg=com.whatsapp user=UserHandle{0} id=1 key=0|com.whatsapp|1|null|10123):
      android.title=String (Alice)
      android.text=String (See you at 5pm!)
      isClearable=true
";
        let items = parse_notifications_dumpsys(notif);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].app_name, "WhatsApp");
        assert_eq!(items[0].title, "Alice");
        assert_eq!(items[0].text, "See you at 5pm!");
        assert!(items[0].clearable);
    }

    #[test]
    fn validates_packages_and_endpoints() {
        assert!(validate_package_name("com.whatsapp"));
        assert!(validate_package_name("org.mozilla.firefox_beta"));
        assert!(!validate_package_name("bad;rm -rf /"));
        assert!(!validate_package_name("nodot"));

        assert!(validate_wifi_endpoint("192.168.1.42:5555").is_ok());
        assert!(validate_wifi_endpoint("192.168.1.42").is_err());
        assert!(validate_wifi_endpoint("192.168.1.42:0").is_err());
        assert!(validate_wifi_endpoint("192.168.1.42:5555;id").is_err());
    }

    #[test]
    fn parses_wifi_ip_and_pm_packages() {
        let route = "192.168.1.0/24 dev wlan0 proto kernel scope link src 192.168.1.77";
        assert_eq!(parse_wifi_ip_from_route(route).as_deref(), Some("192.168.1.77"));

        let addr = "    inet 192.168.1.88/24 brd 192.168.1.255 scope global wlan0";
        assert_eq!(parse_wifi_ip_from_addr(addr).as_deref(), Some("192.168.1.88"));

        let pm = "package:com.whatsapp\npackage:org.mozilla.firefox\n";
        let apps = parse_pm_packages(pm, false);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].label, "WhatsApp");
        assert_eq!(apps[1].label, "Firefox");

        let mut t = DeviceTelemetry::default();
        parse_quick_settings_output(
            "wifi=1\nbt=1\ndata=1\nair=0\nrot=0\nloc=3\n",
            &mut t,
        );
        assert_eq!(t.wifi_on, Some(true));
        assert_eq!(t.bluetooth_on, Some(true));
        assert_eq!(t.mobile_data_on, Some(true));
        assert_eq!(t.airplane_on, Some(false));
        assert_eq!(t.auto_rotate_on, Some(false));
        assert_eq!(t.location_on, Some(true));

        let calls = parse_call_log_output(
            "Row: 0 number=+905052957852, name=Alice, type=2, duration=10\n\
             Row: 1 number=4440724, name=NULL, type=1, duration=39\n",
        );
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].name, "Alice");
        assert_eq!(calls[1].name, "");
        assert_eq!(calls[1].duration_secs, 39);

        let sms = parse_sms_output(
            "Row: 0 address=PTTCELL, type=1, body=Your OTP is 482910\n",
        );
        assert_eq!(sms.len(), 1);
        assert!(sms[0].incoming);
        assert_eq!(sms[0].body, "Your OTP is 482910");

        let contacts = parse_contacts_output(
            "Row: 0 display_name=Arman, data1= +8801521402798\n",
        );
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].number, "+8801521402798");

        assert_eq!(validate_phone_number("+90 (505) 123-4567").unwrap(), "+905051234567");
        assert!(validate_phone_number("123;rm -rf /").is_err());
    }
}
