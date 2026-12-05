use crate::adb::validate_package_name;
use crate::model::{ActiveWindow, StreamDefaults, ToolStatus, WindowMode, WindowPreset};
use crate::tools::quiet_cmd;
use anyhow::{anyhow, bail, Context, Result};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

struct ManagedSession {
    info: ActiveWindow,
    child: Child,
    logs: Arc<Mutex<Vec<String>>>,
    has_audio: bool,
}

#[derive(Debug, Clone)]
pub struct WindowExit {
    pub title: String,
    pub exit_code: Option<i32>,
    pub elapsed: Duration,
    pub error_line: Option<String>,
}

pub struct WindowManager {
    sessions: Arc<Mutex<HashMap<u64, ManagedSession>>>,
    recorder: Arc<Mutex<Option<(Child, std::path::PathBuf)>>>,
}

impl WindowManager {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
            recorder: Arc::new(Mutex::new(None)),
        }
    }

    pub fn is_recording(&self) -> bool {
        let mut guard = self.recorder.lock().unwrap();
        if let Some((child, _)) = guard.as_mut() {
            if matches!(child.try_wait(), Ok(Some(_))) {
                *guard = None;
                return false;
            }
            return true;
        }
        false
    }

    pub fn toggle_recording(&self, tools: &ToolStatus, serial: &str) -> Result<(bool, String)> {
        let mut guard = self.recorder.lock().unwrap();
        if let Some((mut child, path)) = guard.take() {
            // Stop gracefully on Unix (SIGINT lets scrcpy finalize MP4 header) or kill.
            #[cfg(unix)]
            {
                let pid = child.id().to_string();
                let _ = std::process::Command::new("kill")
                    .args(["-INT", &pid])
                    .status();
                for _ in 0..20 {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            return Ok((false, format!("Saved recording to {}", path.display())));
        }

        let scrcpy = tools
            .scrcpy_path
            .as_ref()
            .ok_or_else(|| anyhow!("scrcpy not found for screen recording"))?;
        let dir = dirs::video_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(std::env::temp_dir)
            .join("AndroidDesk");
        let _ = std::fs::create_dir_all(&dir);
        let stamp = jiff::ZonedDateTime::now()
            .strftime("%Y%m%d_%H%M%S")
            .to_string();
        let out_path = dir.join(format!("AndroidDesk_{stamp}.mp4"));

        let mut cmd = quiet_cmd(scrcpy);
        cmd.args([
            "-s",
            serial,
            "--no-playback",
            "--no-control",
            &format!("--record={}", out_path.display()),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        if let Some(adb) = &tools.adb_path {
            cmd.env("ADB", adb);
        }
        if let Some(srv) = &tools.scrcpy_server_path {
            cmd.env("SCRCPY_SERVER_PATH", srv);
        }
        let child = cmd.spawn().context("failed to start scrcpy recording")?;
        *guard = Some((child, out_path.clone()));
        Ok((true, format!("Recording to {}", out_path.display())))
    }

    fn device_already_has_audio(&self, serial: &str) -> bool {
        let guard = self.sessions.lock().unwrap();
        guard
            .values()
            .any(|s| s.info.serial == serial && s.has_audio)
    }

    pub fn launch_app_window(
        &self,
        tools: &ToolStatus,
        stream: &StreamDefaults,
        serial: &str,
        package: &str,
        app_label: &str,
        preset: &WindowPreset,
    ) -> Result<ActiveWindow> {
        if !validate_package_name(package) {
            bail!("Invalid Android package name: {package}");
        }
        if !tools.scrcpy_supports_vd {
            bail!("Virtual display app windows require scrcpy 3.0 or newer");
        }
        let mut effective_stream = stream.clone();
        if effective_stream.audio && self.device_already_has_audio(serial) {
            // Avoid Android audio capture conflicts when opening a 2nd+ DeX window simultaneously.
            effective_stream.audio = false;
        }
        let title = format!("Android Desk · {app_label}");
        let args = build_app_window_args(serial, package, &title, preset, &effective_stream);
        let mode = WindowMode::AppWindow {
            package: package.to_string(),
            app_label: app_label.to_string(),
            preset_name: preset.name.clone(),
            display_spec: preset.display_spec(),
        };
        self.spawn_scrcpy(tools, serial, title, mode, args, effective_stream.audio)
    }

    pub fn launch_virtual_desktop(
        &self,
        tools: &ToolStatus,
        stream: &StreamDefaults,
        serial: &str,
        preset: &WindowPreset,
    ) -> Result<ActiveWindow> {
        if !tools.scrcpy_supports_vd {
            bail!("Virtual desktop display requires scrcpy 3.0 or newer");
        }
        let mut effective_stream = stream.clone();
        if effective_stream.audio && self.device_already_has_audio(serial) {
            effective_stream.audio = false;
        }
        let title = format!("Android Desk · Desktop ({})", preset.name);
        let args = build_virtual_desktop_args(serial, &title, preset, &effective_stream);
        let mode = WindowMode::VirtualDesktop {
            preset_name: preset.name.clone(),
            display_spec: preset.display_spec(),
        };
        self.spawn_scrcpy(tools, serial, title, mode, args, effective_stream.audio)
    }

    pub fn launch_full_mirror(
        &self,
        tools: &ToolStatus,
        stream: &StreamDefaults,
        serial: &str,
        device_model: &str,
    ) -> Result<ActiveWindow> {
        let mut effective_stream = stream.clone();
        if effective_stream.audio && self.device_already_has_audio(serial) {
            effective_stream.audio = false;
        }
        let title = format!("Android Desk · {device_model}");
        let args = build_full_mirror_args(serial, &title, &effective_stream);
        self.spawn_scrcpy(
            tools,
            serial,
            title,
            WindowMode::FullMirror,
            args,
            effective_stream.audio,
        )
    }

    fn spawn_scrcpy(
        &self,
        tools: &ToolStatus,
        serial: &str,
        title: String,
        mode: WindowMode,
        args: Vec<String>,
        has_audio: bool,
    ) -> Result<ActiveWindow> {
        let scrcpy = tools
            .scrcpy_path
            .as_ref()
            .ok_or_else(|| anyhow!("scrcpy not found. Install scrcpy 3.x or set its path in Settings."))?;

        let mut cmd = quiet_cmd(scrcpy);
        cmd.args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        if let Some(adb) = &tools.adb_path {
            cmd.env("ADB", adb);
        }
        if let Some(server) = &tools.scrcpy_server_path {
            cmd.env("SCRCPY_SERVER_PATH", server);
        }
        cmd.env("EXTENDO_NAVBAR", "0");

        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to launch {}", scrcpy.display()))?;
        let pid = child.id();
        let id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
        let logs = Arc::new(Mutex::new(Vec::new()));

        if let Some(stdout) = child.stdout.take() {
            spawn_log_reader(stdout, Arc::clone(&logs));
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_log_reader(stderr, Arc::clone(&logs));
        }

        let info = ActiveWindow {
            id,
            serial: serial.to_string(),
            title,
            mode,
            pid,
            started_at: Instant::now(),
            log_tail: Vec::new(),
        };

        let mut guard = self.sessions.lock().unwrap();
        guard.insert(
            id,
            ManagedSession {
                info: info.clone(),
                child,
                logs,
                has_audio,
            },
        );
        Ok(info)
    }

    /// Reaps exited windows and returns `(active_windows, newly_exited_windows)`.
    pub fn snapshot(&self) -> (Vec<ActiveWindow>, Vec<WindowExit>) {
        let mut guard = self.sessions.lock().unwrap();
        let mut dead = Vec::new();
        let mut active = Vec::new();
        let mut exits = Vec::new();

        for (id, sess) in guard.iter_mut() {
            match sess.child.try_wait() {
                Ok(Some(status)) => {
                    dead.push(*id);
                    let err_line = sess.logs.lock().ok().and_then(|lines| {
                        lines
                            .iter()
                            .rev()
                            .find(|l| l.contains("ERROR:") || l.contains("Exception") || l.contains("failed"))
                            .cloned()
                            .or_else(|| lines.last().cloned())
                    });
                    exits.push(WindowExit {
                        title: sess.info.title.clone(),
                        exit_code: status.code(),
                        elapsed: sess.info.started_at.elapsed(),
                        error_line: err_line,
                    });
                }
                Ok(None) | Err(_) => {
                    let mut snap = sess.info.clone();
                    if let Ok(lines) = sess.logs.lock() {
                        snap.log_tail = lines.clone();
                    }
                    active.push(snap);
                }
            }
        }
        for id in dead {
            guard.remove(&id);
        }

        active.sort_by_key(|w| w.id);
        (active, exits)
    }

    pub fn stop_window(&self, id: u64) -> bool {
        let mut guard = self.sessions.lock().unwrap();
        if let Some(mut sess) = guard.remove(&id) {
            let _ = sess.child.kill();
            let _ = sess.child.wait();
            return true;
        }
        false
    }

    pub fn stop_all(&self) -> usize {
        let mut guard = self.sessions.lock().unwrap();
        let count = guard.len();
        for (_, mut sess) in guard.drain() {
            let _ = sess.child.kill();
            let _ = sess.child.wait();
        }
        count
    }
}

impl Drop for WindowManager {
    fn drop(&mut self) {
        let _ = self.stop_all();
        if let Ok(mut guard) = self.recorder.lock() {
            if let Some((mut child, _)) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

fn spawn_log_reader<R: std::io::Read + Send + 'static>(reader: R, logs: Arc<Mutex<Vec<String>>>) {
    thread::spawn(move || {
        let buf = BufReader::new(reader);
        for line in buf.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(mut guard) = logs.lock() {
                guard.push(trimmed.to_string());
                if guard.len() > 25 {
                    let excess = guard.len() - 25;
                    guard.drain(0..excess);
                }
            }
        }
    });
}

pub fn build_app_window_args(
    serial: &str,
    package: &str,
    title: &str,
    preset: &WindowPreset,
    stream: &StreamDefaults,
) -> Vec<String> {
    let mut args = common_scrcpy_args(serial, title, stream);
    args.push(format!("--new-display={}", preset.display_spec()));
    args.push(format!("--start-app=+{package}"));
    if stream.keep_vd_content_on_close {
        args.push("--no-vd-destroy-content".to_string());
    }
    args
}

pub fn build_virtual_desktop_args(
    serial: &str,
    title: &str,
    preset: &WindowPreset,
    stream: &StreamDefaults,
) -> Vec<String> {
    let mut args = common_scrcpy_args(serial, title, stream);
    args.push(format!("--new-display={}", preset.display_spec()));
    if stream.keep_vd_content_on_close {
        args.push("--no-vd-destroy-content".to_string());
    }
    args
}

pub fn build_full_mirror_args(serial: &str, title: &str, stream: &StreamDefaults) -> Vec<String> {
    let mut args = common_scrcpy_args(serial, title, stream);
    if stream.turn_screen_off_on_mirror {
        args.push("--turn-screen-off".to_string());
    }
    args
}

fn common_scrcpy_args(serial: &str, title: &str, stream: &StreamDefaults) -> Vec<String> {
    let mut args = vec![
        "-s".to_string(),
        serial.to_string(),
        format!("--window-title={title}"),
        format!("--video-bit-rate={}M", stream.bitrate_mbps.clamp(2, 60)),
        format!("--max-fps={}", stream.max_fps.clamp(15, 120)),
        "--shortcut-mod=lalt,lsuper".to_string(),
    ];
    if !stream.audio {
        args.push("--no-audio".to_string());
    }
    if stream.uhid_keyboard {
        args.push("--keyboard=uhid".to_string());
    }
    if stream.stay_awake {
        args.push("--stay-awake".to_string());
    }
    if stream.always_on_top {
        args.push("--always-on-top".to_string());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::builtin_presets;

    #[test]
    fn builds_virtual_display_app_args() {
        let preset = builtin_presets()[1].clone(); // 900x700/200
        let stream = StreamDefaults::default();
        let args = build_app_window_args(
            "16dfb3ff",
            "com.whatsapp",
            "Android Desk · WhatsApp",
            &preset,
            &stream,
        );
        assert!(args.contains(&"--new-display=900x700/200".to_string()));
        assert!(args.contains(&"--start-app=+com.whatsapp".to_string()));
        assert!(args.contains(&"--keyboard=uhid".to_string()));
        assert!(args.contains(&"--stay-awake".to_string()));
        assert!(!args.contains(&"--no-audio".to_string()));
    }

    #[test]
    fn builds_full_mirror_args_with_screen_off_and_no_audio() {
        let stream = StreamDefaults {
            audio: false,
            turn_screen_off_on_mirror: true,
            always_on_top: true,
            ..Default::default()
        };
        let args = build_full_mirror_args("ABC", "Mirror", &stream);
        assert!(args.contains(&"--no-audio".to_string()));
        assert!(args.contains(&"--turn-screen-off".to_string()));
        assert!(args.contains(&"--always-on-top".to_string()));
    }
}
