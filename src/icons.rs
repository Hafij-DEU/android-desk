use crate::adb::validate_package_name;
use crate::tools::quiet_cmd;
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const ICON_DUMPER_DEX: &[u8] = include_bytes!("../assets/icon_dumper.dex");
const REMOTE_DEX_PATH: &str = "/data/local/tmp/android-desk-icons.dex";
const STREAM_MAGIC: &[u8] = b"ADICONS1";

#[derive(Clone)]
pub struct DecodedIcon {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub fn icon_cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("android-desk")
        .join("icons")
}

fn cache_path_for(package: &str) -> PathBuf {
    icon_cache_dir().join(format!("{package}.png"))
}

pub fn load_cached_icon(package: &str) -> Option<DecodedIcon> {
    if !validate_package_name(package) {
        return None;
    }
    let bytes = fs::read(cache_path_for(package)).ok()?;
    decode_png(&bytes)
}

pub fn decode_png(bytes: &[u8]) -> Option<DecodedIcon> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let rgba = img.to_rgba8();
    Some(DecodedIcon {
        width: rgba.width() as usize,
        height: rgba.height() as usize,
        rgba: rgba.into_raw(),
    })
}

pub fn ensure_dumper_pushed(adb: &Path, serial: &str) -> Result<()> {
    let local_dex = icon_cache_dir()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("icon_dumper.dex");
    if let Some(parent) = local_dex.parent() {
        fs::create_dir_all(parent)?;
    }
    let need_write = fs::read(&local_dex)
        .map(|existing| existing != ICON_DUMPER_DEX)
        .unwrap_or(true);
    if need_write {
        fs::write(&local_dex, ICON_DUMPER_DEX)
            .with_context(|| format!("failed to write {}", local_dex.display()))?;
    }

    let out = quiet_cmd(adb)
        .args([
            "-s",
            serial,
            "push",
            &local_dex.to_string_lossy(),
            REMOTE_DEX_PATH,
        ])
        .output()
        .context("failed to push icon dumper dex")?;
    if !out.status.success() {
        bail!(
            "adb push icon dumper failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

/// Fetches a batch of app icons from the device, writes them to the disk cache,
/// and returns decoded RGBA bitmaps.
pub fn fetch_icon_batch(
    adb: &Path,
    serial: &str,
    packages: &[String],
) -> Result<HashMap<String, DecodedIcon>> {
    let valid: Vec<&str> = packages
        .iter()
        .map(String::as_str)
        .filter(|p| validate_package_name(p))
        .collect();
    if valid.is_empty() {
        return Ok(HashMap::new());
    }

    let mut shell_cmd = format!(
        "CLASSPATH={REMOTE_DEX_PATH} app_process / IconDumper"
    );
    for pkg in &valid {
        shell_cmd.push(' ');
        shell_cmd.push_str(pkg);
    }

    let out = quiet_cmd(adb)
        .args(["-s", serial, "exec-out", &shell_cmd])
        .output()
        .context("failed to execute IconDumper via adb")?;

    let raw_icons = parse_icon_stream(&out.stdout);
    let cache_dir = icon_cache_dir();
    let _ = fs::create_dir_all(&cache_dir);

    let mut decoded = HashMap::new();
    for (pkg, png_bytes) in raw_icons {
        if let Some(icon) = decode_png(&png_bytes) {
            let _ = fs::write(cache_path_for(&pkg), &png_bytes);
            decoded.insert(pkg, icon);
        }
    }
    Ok(decoded)
}

pub fn parse_icon_stream(data: &[u8]) -> Vec<(String, Vec<u8>)> {
    let Some(magic_pos) = data
        .windows(STREAM_MAGIC.len())
        .position(|w| w == STREAM_MAGIC)
    else {
        return Vec::new();
    };

    let mut pos = magic_pos + STREAM_MAGIC.len();
    let mut results = Vec::new();

    while pos + 2 <= data.len() {
        let pkg_len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
        pos += 2;
        if pkg_len == 0 {
            break;
        }
        if pkg_len > 512 || pos + pkg_len + 4 > data.len() {
            break;
        }
        let Ok(pkg) = std::str::from_utf8(&data[pos..pos + pkg_len]) else {
            break;
        };
        let pkg = pkg.to_string();
        pos += pkg_len;

        let png_len =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        pos += 4;
        if png_len == 0 || png_len > 262_144 || pos + png_len > data.len() {
            break;
        }
        let png = data[pos..pos + png_len].to_vec();
        pos += png_len;

        if validate_package_name(&pkg) && png.starts_with(b"\x89PNG") {
            results.push((pkg, png));
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_icon_stream_with_prefix_noise() {
        let mut buf = b"some art log line\nADICONS1".to_vec();
        let pkg = b"com.example.app";
        let fake_png = b"\x89PNG\r\n\x1a\nhello";
        buf.extend_from_slice(&(pkg.len() as u16).to_be_bytes());
        buf.extend_from_slice(pkg);
        buf.extend_from_slice(&(fake_png.len() as u32).to_be_bytes());
        buf.extend_from_slice(fake_png);
        buf.extend_from_slice(&0u16.to_be_bytes());

        let parsed = parse_icon_stream(&buf);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].0, "com.example.app");
        assert_eq!(parsed[0].1, fake_png);
    }
}
