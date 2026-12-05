use crate::model::ToolStatus;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Create a `Command` that suppresses console windows on Windows and closes stdin.
pub fn quiet_cmd(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn detect_tools(adb_override: Option<&str>, scrcpy_override: Option<&str>) -> ToolStatus {
    let mut status = ToolStatus::default();

    if let Some((path, version)) = find_adb(adb_override) {
        status.adb_path = Some(path);
        status.adb_version = Some(version);
    }

    if let Some((path, server_path, version, source)) = find_scrcpy(scrcpy_override) {
        status.scrcpy_supports_vd = parse_scrcpy_major(&version).is_some_and(|maj| maj >= 3);
        status.scrcpy_path = Some(path);
        status.scrcpy_server_path = server_path
            .or_else(|| crate::embedded::ensure_bundled_scrcpy_server().ok());
        status.scrcpy_version = Some(version);
        status.scrcpy_source_label = Some(source);
    } else if let Ok(bundled_srv) = crate::embedded::ensure_bundled_scrcpy_server() {
        // Standalone fallback: even with zero external scrcpy/Extendo binary, App Group
        // (In-App) mode runs 100% natively in Rust using the embedded 89 KB scrcpy-server.
        status.scrcpy_supports_vd = true;
        status.scrcpy_server_path = Some(bundled_srv);
        status.scrcpy_version = Some(format!(
            "{} (built-in)",
            crate::embedded::BUNDLED_SCRCPY_SERVER_VERSION
        ));
        status.scrcpy_source_label = Some("Built-in Rust engine".to_string());
    }

    status
}

fn find_adb(override_path: Option<&str>) -> Option<(PathBuf, String)> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = override_path.filter(|s| !s.trim().is_empty()) {
        candidates.push(PathBuf::from(p.trim()));
    }
    if let Some(env_p) = std::env::var_os("ANDROID_DESK_ADB") {
        candidates.push(PathBuf::from(env_p));
    }

    let bin = if cfg!(windows) { "adb.exe" } else { "adb" };
    if let Some(dir) = exe_dir() {
        candidates.push(dir.join(bin));
        candidates.push(dir.join("runtime").join(bin));
        candidates.push(dir.join("../lib/android-desk").join(bin));
    }
    #[cfg(windows)]
    {
        if let Some(local) = dirs::data_local_dir() {
            candidates.push(local.join("Android/Sdk/platform-tools").join(bin));
        }
        candidates.push(PathBuf::from(r"C:\Program Files\Android Desk").join(bin));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join("Android/Sdk/platform-tools").join(bin));
    }
    #[cfg(not(windows))]
    {
        candidates.push(PathBuf::from("/usr/bin/adb"));
        candidates.push(PathBuf::from("/usr/local/bin/adb"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|d| d.join(bin)));
    }
    candidates.dedup();

    for cand in candidates {
        if !cand.is_file() {
            continue;
        }
        if let Ok(out) = quiet_cmd(&cand).arg("version").output() {
            if out.status.success() {
                let first_line = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .next()
                    .unwrap_or("adb")
                    .trim()
                    .to_string();
                return Some((cand, first_line));
            }
        }
    }
    None
}

fn find_scrcpy(override_path: Option<&str>) -> Option<(PathBuf, Option<PathBuf>, String, String)> {
    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();

    if let Some(p) = override_path.filter(|s| !s.trim().is_empty()) {
        candidates.push((PathBuf::from(p.trim()), "Custom override"));
    }
    if let Some(env_p) = std::env::var_os("ANDROID_DESK_SCRCPY") {
        candidates.push((PathBuf::from(env_p), "Env ANDROID_DESK_SCRCPY"));
    }

    let bin = if cfg!(windows) {
        "scrcpy.exe"
    } else {
        "scrcpy"
    };
    let extendo_bin = if cfg!(windows) {
        "extendo-mirror.exe"
    } else {
        "extendo-mirror"
    };

    if let Some(dir) = exe_dir() {
        candidates.push((dir.join(bin), "Bundled (Android Desk)"));
        candidates.push((dir.join("runtime").join(bin), "Bundled (Android Desk)"));
        candidates.push((dir.join("../lib/android-desk").join(bin), "Bundled (Android Desk)"));
    }
    #[cfg(not(windows))]
    {
        candidates.push((
            PathBuf::from("/usr/lib/android-desk").join(bin),
            "Bundled (Android Desk)",
        ));
    }

    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            candidates.push((dir.join(bin), "System PATH"));
        }
    }

    #[cfg(not(windows))]
    {
        candidates.push((PathBuf::from("/usr/bin/scrcpy"), "System /usr/bin"));
        candidates.push((PathBuf::from("/usr/local/bin/scrcpy"), "System /usr/local"));
        // Automatically reuse Extendo's bundled scrcpy 3.x binary when installed on the machine.
        candidates.push((
            PathBuf::from("/usr/lib/extendo").join(extendo_bin),
            "Extendo mirror engine",
        ));
    }

    #[cfg(windows)]
    {
        if let Some(local) = dirs::data_local_dir() {
            candidates.push((local.join("Extendo").join(extendo_bin), "Extendo mirror engine"));
        }
        candidates.push((
            PathBuf::from(r"C:\Program Files\Extendo").join(extendo_bin),
            "Extendo mirror engine",
        ));
    }

    let mut seen: Vec<PathBuf> = Vec::new();
    for (cand, source) in candidates {
        if seen.contains(&cand) || !cand.is_file() {
            continue;
        }
        seen.push(cand.clone());

        let Ok(out) = quiet_cmd(&cand).arg("--version").output() else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        let version = String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("scrcpy")
            .split('<')
            .next()
            .unwrap_or("scrcpy")
            .trim()
            .to_string();

        let server_path = cand
            .parent()
            .map(|d| d.join("scrcpy-server"))
            .filter(|p| p.is_file());

        return Some((cand, server_path, version, source.to_string()));
    }
    None
}

pub fn parse_scrcpy_major(version_line: &str) -> Option<u32> {
    // Handles formats like "scrcpy 3.3.4" or "3.1"
    for token in version_line.split_whitespace() {
        let first = token.split('.').next()?;
        if let Ok(major) = first.parse::<u32>() {
            return Some(major);
        }
    }
    None
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scrcpy_major_versions() {
        assert_eq!(parse_scrcpy_major("scrcpy 3.3.4"), Some(3));
        assert_eq!(parse_scrcpy_major("scrcpy 2.7"), Some(2));
        assert_eq!(parse_scrcpy_major("4.0.1"), Some(4));
        assert_eq!(parse_scrcpy_major("unknown"), None);
    }
}
