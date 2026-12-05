use crate::adb::validate_package_name;
use crate::model::{StreamDefaults, ToolStatus, WindowPreset};
use crate::tools::quiet_cmd;
use anyhow::{anyhow, bail, Context, Result};
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_SCID: AtomicU64 = AtomicU64::new(0x1020_3040);

const REMOTE_SCRCPY_SERVER: &str = "/data/local/tmp/android-desk-scrcpy-server.jar";
const BUNDLED_SCRCPY_SERVER_BYTES: &[u8] = include_bytes!("../assets/runtime/scrcpy-server");
pub const BUNDLED_SCRCPY_SERVER_VERSION: &str = "3.3.4";

/// Materialize the embedded Apache-2.0 scrcpy-server (89 KB) into `~/.cache/android-desk/`
/// so App Group (In-App) mode works 100% standalone with zero external scrcpy/Extendo install.
pub fn ensure_bundled_scrcpy_server() -> Result<PathBuf> {
    let dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("android-desk");
    std::fs::create_dir_all(&dir).context("failed to create cache dir for scrcpy-server")?;
    let path = dir.join(format!("scrcpy-server-{BUNDLED_SCRCPY_SERVER_VERSION}.jar"));
    let need_write = std::fs::metadata(&path)
        .map(|m| m.len() != BUNDLED_SCRCPY_SERVER_BYTES.len() as u64)
        .unwrap_or(true);
    if need_write {
        std::fs::write(&path, BUNDLED_SCRCPY_SERVER_BYTES)
            .context("failed to write bundled scrcpy-server")?;
    }
    Ok(path)
}

#[derive(Clone)]
pub struct DecodedFrame {
    pub seq: u64,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabStatus {
    Connecting,
    Streaming { width: u32, height: u32 },
    Error(String),
    Closed,
}

#[derive(Debug, Clone)]
pub enum EmbeddedControl {
    Touch {
        action: u8, // 0=DOWN, 1=UP, 2=MOVE
        x: i32,
        y: i32,
        width: u16,
        height: u16,
    },
    Scroll {
        x: i32,
        y: i32,
        width: u16,
        height: u16,
        hscroll: i16,
        vscroll: i16,
    },
    Text(String),
    Keycode {
        keycode: u32,
    },
    BackOrScreenOn,
    /// scrcpy 3.x SC_CONTROL_MSG_TYPE_SET_DISPLAY_POWER (10): turns ONLY the physical phone
    /// panel off (false) or on (true) while keeping Android awake & virtual displays live.
    SetDisplayPower(bool),
    StartApp(String),
}

#[derive(Clone)]
pub struct EmbeddedTabView {
    pub id: u64,
    pub serial: String,
    pub package: Option<String>,
    pub title: String,
    pub preset_summary: String,
    pub frame: Arc<Mutex<Option<DecodedFrame>>>,
    pub status: Arc<Mutex<TabStatus>>,
    pub ctrl_tx: Sender<EmbeddedControl>,
}

impl EmbeddedTabView {
    pub fn send_control(&self, msg: EmbeddedControl) {
        let _ = self.ctrl_tx.send(msg);
    }
}

struct ManagedTab {
    view: EmbeddedTabView,
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    adb_path: PathBuf,
    serial: String,
    port: u16,
}

impl ManagedTab {
    fn shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut c) = guard.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        if self.port != 0 {
            let _ = quiet_cmd(&self.adb_path)
                .args([
                    "-s",
                    &self.serial,
                    "forward",
                    "--remove",
                    &format!("tcp:{}", self.port),
                ])
                .output();
        }
    }
}

pub struct EmbeddedManager {
    tabs: Arc<Mutex<HashMap<u64, ManagedTab>>>,
}

impl EmbeddedManager {
    pub fn new() -> Self {
        Self {
            tabs: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn launch_tab(
        &self,
        tools: &ToolStatus,
        stream: &StreamDefaults,
        serial: &str,
        package: Option<&str>,
        title: String,
        preset: &WindowPreset,
        repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    ) -> Result<EmbeddedTabView> {
        let adb = tools
            .adb_path
            .clone()
            .ok_or_else(|| anyhow!("ADB not found"))?;
        let (server_jar, server_ver) = match tools.scrcpy_server_path.clone() {
            Some(p) if p.is_file() => (
                p,
                extract_scrcpy_version(tools.scrcpy_version.as_deref())
                    .unwrap_or_else(|| BUNDLED_SCRCPY_SERVER_VERSION.to_string()),
            ),
            _ => (
                ensure_bundled_scrcpy_server()?,
                BUNDLED_SCRCPY_SERVER_VERSION.to_string(),
            ),
        };

        if let Some(pkg) = package {
            if !validate_package_name(pkg) {
                bail!("Invalid Android package name: {pkg}");
            }
        }

        // Check if the phone screen is currently off/asleep. If so, wake Android so SurfaceFlinger
        // renders the virtual display, then turn ONLY the physical phone panel back off after
        // handshake so Android Desk works seamlessly even while the phone screen stays dark!
        let was_asleep = crate::adb::is_device_awake(&adb, serial) == Some(false);
        crate::adb::wake_and_dismiss_keyguard(&adb, serial);

        // Push scrcpy-server jar once to /data/local/tmp
        let push_out = quiet_cmd(&adb)
            .args([
                "-s",
                serial,
                "push",
                &server_jar.to_string_lossy(),
                REMOTE_SCRCPY_SERVER,
            ])
            .output()
            .context("failed to push scrcpy-server")?;
        if !push_out.status.success() {
            bail!(
                "adb push scrcpy-server failed: {}",
                String::from_utf8_lossy(&push_out.stderr).trim()
            );
        }

        // Reserve a free local TCP port and forward to a unique scrcpy abstract socket
        let port = pick_free_port()?;
        let scid = (NEXT_SCID.fetch_add(1, Ordering::Relaxed) & 0x7FFF_FFFF) as u32;
        let scid_hex = format!("{scid:08x}");

        let fwd_out = quiet_cmd(&adb)
            .args([
                "-s",
                serial,
                "forward",
                &format!("tcp:{port}"),
                &format!("localabstract:scrcpy_{scid_hex}"),
            ])
            .output()
            .context("adb forward failed")?;
        if !fwd_out.status.success() {
            bail!(
                "adb forward failed: {}",
                String::from_utf8_lossy(&fwd_out.stderr).trim()
            );
        }

        let bps = (stream.bitrate_mbps.clamp(2, 24) as u64) * 1_000_000;
        let fps = stream.max_fps.clamp(15, 60);
        let mut shell_cmd = format!(
            "CLASSPATH={REMOTE_SCRCPY_SERVER} app_process / com.genymobile.scrcpy.Server {server_ver} \
             scid={scid_hex} cleanup=false tunnel_forward=true audio=false control=true power_on=true \
             video_codec=h264 video_codec_options=profile=1 video_bit_rate={bps} max_fps={fps} new_display={}",
            preset.display_spec()
        );
        if stream.stay_awake {
            shell_cmd.push_str(" stay_awake=true");
        }
        if stream.keep_vd_content_on_close {
            shell_cmd.push_str(" vd_destroy_content=false");
        }

        let child = quiet_cmd(&adb)
            .args(["-s", serial, "shell", &shell_cmd])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("failed to spawn scrcpy-server on device")?;

        let id = NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed);
        let frame = Arc::new(Mutex::new(None));
        let status = Arc::new(Mutex::new(TabStatus::Connecting));
        let stop = Arc::new(AtomicBool::new(false));
        let child_arc = Arc::new(Mutex::new(Some(child)));
        let (ctrl_tx, ctrl_rx) = mpsc::channel::<EmbeddedControl>();

        let view = EmbeddedTabView {
            id,
            serial: serial.to_string(),
            package: package.map(str::to_string),
            title,
            preset_summary: preset.summary(),
            frame: Arc::clone(&frame),
            status: Arc::clone(&status),
            ctrl_tx,
        };

        let managed = ManagedTab {
            view: view.clone(),
            stop: Arc::clone(&stop),
            child: Arc::clone(&child_arc),
            adb_path: adb,
            serial: serial.to_string(),
            port,
        };
        self.tabs.lock().unwrap().insert(id, managed);

        let start_pkg = package.map(|p| format!("+{p}"));
        let turn_screen_off = stream.turn_screen_off_on_mirror || was_asleep;

        // Spawn decoder + control thread
        thread::Builder::new()
            .name(format!("android-desk-tab-{id}"))
            .spawn(move || {
                run_embedded_stream(
                    port,
                    start_pkg,
                    turn_screen_off,
                    stop,
                    frame,
                    status,
                    ctrl_rx,
                    repaint_ctx,
                );
            })
            .ok();

        Ok(view)
    }

    /// Connect directly to the Android Desk Companion app over Wi-Fi (port 27200) with ZERO ADB
    /// and ZERO USB/Wireless Debugging enabled on the phone.
    pub fn launch_companion_mirror(
        &self,
        endpoint: &str,
        title: String,
        repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    ) -> Result<EmbeddedTabView> {
        let trimmed = endpoint.trim();
        if trimmed.is_empty() {
            bail!("Enter the phone's Wi-Fi IP address shown in the Android Desk Companion app");
        }
        let target = if trimmed.contains(':') {
            trimmed.to_string()
        } else {
            format!("{trimmed}:27200")
        };

        let id = NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed);
        let frame = Arc::new(Mutex::new(None));
        let status = Arc::new(Mutex::new(TabStatus::Connecting));
        let stop = Arc::new(AtomicBool::new(false));
        let (ctrl_tx, ctrl_rx) = mpsc::channel::<EmbeddedControl>();

        let view = EmbeddedTabView {
            id,
            serial: format!("companion:{target}"),
            package: None,
            title,
            preset_summary: "No-Debug Wi-Fi".to_string(),
            frame: Arc::clone(&frame),
            status: Arc::clone(&status),
            ctrl_tx,
        };

        let managed = ManagedTab {
            view: view.clone(),
            stop: Arc::clone(&stop),
            child: Arc::new(Mutex::new(None)),
            adb_path: PathBuf::new(),
            serial: view.serial.clone(),
            port: 0,
        };
        self.tabs.lock().unwrap().insert(id, managed);

        thread::Builder::new()
            .name(format!("android-desk-companion-{id}"))
            .spawn(move || {
                run_companion_mirror_stream(
                    target,
                    stop,
                    frame,
                    status,
                    ctrl_rx,
                    repaint_ctx,
                );
            })
            .ok();

        Ok(view)
    }

    pub fn snapshot(&self) -> Vec<EmbeddedTabView> {
        let guard = self.tabs.lock().unwrap();
        let mut list: Vec<EmbeddedTabView> = guard.values().map(|t| t.view.clone()).collect();
        list.sort_by_key(|t| t.id);
        list
    }

    pub fn close_tab(&self, id: u64) -> bool {
        let mut guard = self.tabs.lock().unwrap();
        if let Some(tab) = guard.remove(&id) {
            tab.shutdown();
            return true;
        }
        false
    }

    pub fn close_all(&self) -> usize {
        let mut guard = self.tabs.lock().unwrap();
        let n = guard.len();
        for (_, tab) in guard.drain() {
            tab.shutdown();
        }
        n
    }
}

impl Drop for EmbeddedManager {
    fn drop(&mut self) {
        let _ = self.close_all();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_embedded_stream(
    port: u16,
    start_app: Option<String>,
    turn_screen_off: bool,
    stop: Arc<AtomicBool>,
    frame_slot: Arc<Mutex<Option<DecodedFrame>>>,
    status_slot: Arc<Mutex<TabStatus>>,
    ctrl_rx: mpsc::Receiver<EmbeddedControl>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
) {
    let addr = format!("127.0.0.1:{port}");

    // 1. Connect video socket (retry until scrcpy-server accepts and sends dummy byte 0x00)
    let mut video_sock: Option<TcpStream> = None;
    for _ in 0..60 {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        if let Ok(mut s) = TcpStream::connect(&addr) {
            let _ = s.set_read_timeout(Some(Duration::from_millis(800)));
            let mut dummy = [0u8; 1];
            if s.read_exact(&mut dummy).is_ok() {
                let _ = s.set_nodelay(true);
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                video_sock = Some(s);
                break;
            }
        }
        thread::sleep(Duration::from_millis(100));
    }

    let Some(mut vs) = video_sock else {
        set_status(&status_slot, TabStatus::Error("Timed out connecting to display stream".into()), &repaint_ctx);
        return;
    };

    // 2. Connect control socket
    let ctrl_sock = TcpStream::connect(&addr).ok();

    // 3. Read 64-byte device name + 12-byte codec header FIRST so the virtual display is ready
    let mut dev_meta = [0u8; 64];
    if let Err(e) = vs.read_exact(&mut dev_meta) {
        set_status(&status_slot, TabStatus::Error(format!("Handshake failed: {e}")), &repaint_ctx);
        return;
    }
    let mut codec_hdr = [0u8; 12];
    if let Err(e) = vs.read_exact(&mut codec_hdr) {
        set_status(&status_slot, TabStatus::Error(format!("Codec header failed: {e}")), &repaint_ctx);
        return;
    }
    let width = u32::from_be_bytes([codec_hdr[4], codec_hdr[5], codec_hdr[6], codec_hdr[7]]);
    let height = u32::from_be_bytes([codec_hdr[8], codec_hdr[9], codec_hdr[10], codec_hdr[11]]);
    set_status(&status_slot, TabStatus::Streaming { width, height }, &repaint_ctx);

    // 4. Now send SC_CONTROL_MSG_TYPE_START_APP (16) and start the control writer loop
    if let Some(mut cs) = ctrl_sock {
        let _ = cs.set_nodelay(true);
        if let Some(app_name) = start_app {
            let bytes = encode_control_msg(&EmbeddedControl::StartApp(app_name));
            let _ = cs.write_all(&bytes);
            let _ = cs.flush();
        }
        if turn_screen_off {
            let bytes = encode_control_msg(&EmbeddedControl::SetDisplayPower(false));
            let _ = cs.write_all(&bytes);
            let _ = cs.flush();
        }
        let stop_ctrl = Arc::clone(&stop);
        thread::spawn(move || {
            while !stop_ctrl.load(Ordering::SeqCst) {
                match ctrl_rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(msg) => {
                        let bytes = encode_control_msg(&msg);
                        if cs.write_all(&bytes).is_err() {
                            break;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });
    }

    let mut decoder = match Decoder::new() {
        Ok(d) => d,
        Err(e) => {
            set_status(&status_slot, TabStatus::Error(format!("H.264 decoder init failed: {e}")), &repaint_ctx);
            return;
        }
    };

    // Keep last SPS/PPS config packet to prepend before keyframes if needed
    let mut config_nal: Vec<u8> = Vec::new();
    let mut pkt_hdr = [0u8; 12];
    let mut pkt_buf: Vec<u8> = Vec::with_capacity(65536);
    let mut seq: u64 = 0;

    while !stop.load(Ordering::SeqCst) {
        match vs.read_exact(&mut pkt_hdr) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {
                continue;
            }
            Err(_) => {
                break;
            }
        }
        let pts_flags = u64::from_be_bytes([
            pkt_hdr[0], pkt_hdr[1], pkt_hdr[2], pkt_hdr[3],
            pkt_hdr[4], pkt_hdr[5], pkt_hdr[6], pkt_hdr[7],
        ]);
        let pkt_len = u32::from_be_bytes([pkt_hdr[8], pkt_hdr[9], pkt_hdr[10], pkt_hdr[11]]) as usize;
        if pkt_len == 0 || pkt_len > 16 * 1024 * 1024 {
            break;
        }
        pkt_buf.resize(pkt_len, 0);
        if vs.read_exact(&mut pkt_buf).is_err() {
            break;
        }

        let is_config = (pts_flags & (1u64 << 63)) != 0;
        let is_keyframe = (pts_flags & (1u64 << 62)) != 0;

        if is_config {
            config_nal.clear();
            config_nal.extend_from_slice(&pkt_buf);
            let _ = decoder.decode(&pkt_buf);
            continue;
        }

        let decode_res = if is_keyframe && !config_nal.is_empty() {
            let mut combined = Vec::with_capacity(config_nal.len() + pkt_buf.len());
            combined.extend_from_slice(&config_nal);
            combined.extend_from_slice(&pkt_buf);
            decoder.decode(&combined)
        } else {
            decoder.decode(&pkt_buf)
        };

        if let Ok(Some(yuv)) = decode_res {
            let (fw, fh) = yuv.dimensions();
            if fw > 0 && fh > 0 {
                let mut rgba = vec![0u8; fw * fh * 4];
                yuv.write_rgba8(&mut rgba);
                seq = seq.wrapping_add(1);
                if let Ok(mut slot) = frame_slot.lock() {
                    *slot = Some(DecodedFrame {
                        seq,
                        width: fw,
                        height: fh,
                        rgba,
                    });
                }
                if let Ok(mut st) = status_slot.lock() {
                    *st = TabStatus::Streaming {
                        width: fw as u32,
                        height: fh as u32,
                    };
                }
                if let Ok(guard) = repaint_ctx.lock() {
                    if let Some(ctx) = guard.as_ref() {
                        ctx.request_repaint();
                    }
                }
            }
        }
    }

    if !stop.load(Ordering::SeqCst) {
        set_status(&status_slot, TabStatus::Closed, &repaint_ctx);
    }
}

fn run_companion_mirror_stream(
    addr: String,
    stop: Arc<AtomicBool>,
    frame_slot: Arc<Mutex<Option<DecodedFrame>>>,
    status_slot: Arc<Mutex<TabStatus>>,
    ctrl_rx: mpsc::Receiver<EmbeddedControl>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
) {
    let Ok(sock_addr) = addr.parse::<std::net::SocketAddr>() else {
        set_status(
            &status_slot,
            TabStatus::Error(format!("Invalid IP:port address: {addr}")),
            &repaint_ctx,
        );
        return;
    };

    let Ok(mut stream) = TcpStream::connect_timeout(&sock_addr, Duration::from_secs(5)) else {
        set_status(
            &status_slot,
            TabStatus::Error(format!(
                "Could not reach {addr}. Open Android Desk Companion on phone and tap Start Wi-Fi Mirror."
            )),
            &repaint_ctx,
        );
        return;
    };
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));

    // Spawn control writer thread on a cloned handle of the same TCP socket
    if let Ok(mut write_sock) = stream.try_clone() {
        let stop_ctrl = Arc::clone(&stop);
        thread::spawn(move || {
            let mut down_pt: Option<(i32, i32, std::time::Instant)> = None;
            while !stop_ctrl.load(Ordering::SeqCst) {
                match ctrl_rx.recv_timeout(Duration::from_millis(150)) {
                    Ok(msg) => {
                        let pkt: Option<Vec<u8>> = match msg {
                            EmbeddedControl::Touch {
                                action: 0,
                                x,
                                y,
                                ..
                            } => {
                                down_pt = Some((x, y, std::time::Instant::now()));
                                None
                            }
                            EmbeddedControl::Touch {
                                action: 1,
                                x,
                                y,
                                width,
                                height,
                            } => {
                                if let Some((x1, y1, t0)) = down_pt.take() {
                                    let dist = ((x - x1).abs() + (y - y1).abs()) as u32;
                                    if dist < 14 {
                                        let mut b = Vec::with_capacity(9);
                                        b.push(0x10u8);
                                        b.extend_from_slice(&(x.clamp(0, 65535) as u16).to_be_bytes());
                                        b.extend_from_slice(&(y.clamp(0, 65535) as u16).to_be_bytes());
                                        b.extend_from_slice(&width.to_be_bytes());
                                        b.extend_from_slice(&height.to_be_bytes());
                                        Some(b)
                                    } else {
                                        let dur = (t0.elapsed().as_millis() as u16).clamp(80, 1200);
                                        let mut b = Vec::with_capacity(15);
                                        b.push(0x11u8);
                                        b.extend_from_slice(&(x1.clamp(0, 65535) as u16).to_be_bytes());
                                        b.extend_from_slice(&(y1.clamp(0, 65535) as u16).to_be_bytes());
                                        b.extend_from_slice(&(x.clamp(0, 65535) as u16).to_be_bytes());
                                        b.extend_from_slice(&(y.clamp(0, 65535) as u16).to_be_bytes());
                                        b.extend_from_slice(&width.to_be_bytes());
                                        b.extend_from_slice(&height.to_be_bytes());
                                        b.extend_from_slice(&dur.to_be_bytes());
                                        Some(b)
                                    }
                                } else {
                                    None
                                }
                            }
                            EmbeddedControl::Scroll {
                                x,
                                y,
                                width,
                                height,
                                vscroll,
                                ..
                            } => {
                                let dy = if vscroll > 0 { 160 } else { -160 };
                                let y2 = (y + dy).clamp(0, height as i32);
                                let mut b = Vec::with_capacity(15);
                                b.push(0x11u8);
                                b.extend_from_slice(&(x.clamp(0, 65535) as u16).to_be_bytes());
                                b.extend_from_slice(&(y.clamp(0, 65535) as u16).to_be_bytes());
                                b.extend_from_slice(&(x.clamp(0, 65535) as u16).to_be_bytes());
                                b.extend_from_slice(&(y2.clamp(0, 65535) as u16).to_be_bytes());
                                b.extend_from_slice(&width.to_be_bytes());
                                b.extend_from_slice(&height.to_be_bytes());
                                b.extend_from_slice(&180u16.to_be_bytes());
                                Some(b)
                            }
                            EmbeddedControl::BackOrScreenOn => Some(vec![0x12u8, 1u8]),
                            EmbeddedControl::Keycode { keycode: 3 } => Some(vec![0x12u8, 2u8]),
                            EmbeddedControl::Keycode { keycode: 187 } => Some(vec![0x12u8, 3u8]),
                            _ => None,
                        };
                        if let Some(bytes) = pkt {
                            if write_sock.write_all(&bytes).is_err() {
                                break;
                            }
                            let _ = write_sock.flush();
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });
    }

    let mut hdr = [0u8; 9];
    let mut jpeg_buf: Vec<u8> = Vec::with_capacity(65536);
    let mut seq: u64 = 0;

    while !stop.load(Ordering::SeqCst) {
        match stream.read_exact(&mut hdr) {
            Ok(()) => {}
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(_) => break,
        }
        if hdr[0] != 0x01 {
            break;
        }
        let w = u16::from_be_bytes([hdr[1], hdr[2]]) as u32;
        let h = u16::from_be_bytes([hdr[3], hdr[4]]) as u32;
        let len = u32::from_be_bytes([hdr[5], hdr[6], hdr[7], hdr[8]]) as usize;
        if len == 0 || len > 8 * 1024 * 1024 {
            break;
        }
        jpeg_buf.resize(len, 0);
        if stream.read_exact(&mut jpeg_buf).is_err() {
            break;
        }

        if let Ok(img) = image::load_from_memory_with_format(&jpeg_buf, image::ImageFormat::Jpeg) {
            let rgba = img.to_rgba8();
            let (fw, fh) = rgba.dimensions();
            seq = seq.wrapping_add(1);
            if let Ok(mut slot) = frame_slot.lock() {
                *slot = Some(DecodedFrame {
                    seq,
                    width: fw as usize,
                    height: fh as usize,
                    rgba: rgba.into_raw(),
                });
            }
            set_status(
                &status_slot,
                TabStatus::Streaming {
                    width: fw.max(w),
                    height: fh.max(h),
                },
                &repaint_ctx,
            );
        }
    }

    if !stop.load(Ordering::SeqCst) {
        set_status(&status_slot, TabStatus::Closed, &repaint_ctx);
    }
}

fn set_status(
    slot: &Arc<Mutex<TabStatus>>,
    status: TabStatus,
    repaint_ctx: &Arc<Mutex<Option<egui::Context>>>,
) {
    if let Ok(mut guard) = slot.lock() {
        *guard = status;
    }
    if let Ok(guard) = repaint_ctx.lock() {
        if let Some(ctx) = guard.as_ref() {
            ctx.request_repaint();
        }
    }
}

fn pick_free_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").context("failed to bind ephemeral port")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(port)
}

fn extract_scrcpy_version(raw: Option<&str>) -> Option<String> {
    let s = raw?;
    for tok in s.split_whitespace() {
        if tok.chars().next().is_some_and(|c| c.is_ascii_digit()) && tok.contains('.') {
            return Some(tok.to_string());
        }
    }
    None
}

pub fn encode_control_msg(msg: &EmbeddedControl) -> Vec<u8> {
    match msg {
        EmbeddedControl::Touch {
            action,
            x,
            y,
            width,
            height,
        } => {
            // scrcpy TYPE_INJECT_TOUCH_EVENT (2) = 32 bytes
            let mut b = Vec::with_capacity(32);
            b.push(2u8);
            b.push(*action);
            b.extend_from_slice(&(-1i64).to_be_bytes()); // POINTER_ID_MOUSE
            b.extend_from_slice(&x.to_be_bytes());
            b.extend_from_slice(&y.to_be_bytes());
            b.extend_from_slice(&width.to_be_bytes());
            b.extend_from_slice(&height.to_be_bytes());
            let pressure: u16 = if *action == 1 { 0 } else { 0xFFFF };
            b.extend_from_slice(&pressure.to_be_bytes());
            let action_btn: u32 = if *action == 2 { 0 } else { 1 };
            let buttons: u32 = if *action == 1 { 0 } else { 1 };
            b.extend_from_slice(&action_btn.to_be_bytes());
            b.extend_from_slice(&buttons.to_be_bytes());
            b
        }
        EmbeddedControl::Scroll {
            x,
            y,
            width,
            height,
            hscroll,
            vscroll,
        } => {
            // scrcpy TYPE_INJECT_SCROLL_EVENT (3) = 21 bytes
            let mut b = Vec::with_capacity(21);
            b.push(3u8);
            b.extend_from_slice(&x.to_be_bytes());
            b.extend_from_slice(&y.to_be_bytes());
            b.extend_from_slice(&width.to_be_bytes());
            b.extend_from_slice(&height.to_be_bytes());
            b.extend_from_slice(&hscroll.to_be_bytes());
            b.extend_from_slice(&vscroll.to_be_bytes());
            b.extend_from_slice(&0u32.to_be_bytes());
            b
        }
        EmbeddedControl::Text(text) => {
            // scrcpy TYPE_INJECT_TEXT (1) = 1 + 4 + len
            let bytes = text.as_bytes();
            let len = bytes.len().min(300);
            let mut b = Vec::with_capacity(5 + len);
            b.push(1u8);
            b.extend_from_slice(&(len as u32).to_be_bytes());
            b.extend_from_slice(&bytes[..len]);
            b
        }
        EmbeddedControl::Keycode { keycode } => {
            // Send DOWN + UP pair of scrcpy TYPE_INJECT_KEYCODE (0) = 2 * 14 bytes
            let mut b = Vec::with_capacity(28);
            for act in [0u8, 1u8] {
                b.push(0u8);
                b.push(act);
                b.extend_from_slice(&keycode.to_be_bytes());
                b.extend_from_slice(&0u32.to_be_bytes()); // repeat
                b.extend_from_slice(&0u32.to_be_bytes()); // metastate
            }
            b
        }
        EmbeddedControl::BackOrScreenOn => {
            // DOWN + UP pair of TYPE_BACK_OR_SCREEN_ON (4)
            vec![4u8, 0u8, 4u8, 1u8]
        }
        EmbeddedControl::SetDisplayPower(on) => {
            // scrcpy 3.x SC_CONTROL_MSG_TYPE_SET_DISPLAY_POWER (10): [10: u8][on: u8 (0=OFF, 1=NORMAL)]
            vec![10u8, if *on { 1u8 } else { 0u8 }]
        }
        EmbeddedControl::StartApp(name) => {
            // scrcpy 3.x SC_CONTROL_MSG_TYPE_START_APP (16): [16: u8][len: u8][utf8 bytes]
            let bytes = name.as_bytes();
            let len = bytes.len().min(255);
            let mut b = Vec::with_capacity(2 + len);
            b.push(16u8);
            b.push(len as u8);
            b.extend_from_slice(&bytes[..len]);
            b
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_scrcpy_control_packets_with_exact_lengths() {
        let touch = encode_control_msg(&EmbeddedControl::Touch {
            action: 0,
            x: 120,
            y: 340,
            width: 900,
            height: 700,
        });
        assert_eq!(touch.len(), 32);
        assert_eq!(touch[0], 2);
        assert_eq!(touch[1], 0);

        let scroll = encode_control_msg(&EmbeddedControl::Scroll {
            x: 450,
            y: 350,
            width: 900,
            height: 700,
            hscroll: 0,
            vscroll: -4096,
        });
        assert_eq!(scroll.len(), 21);
        assert_eq!(scroll[0], 3);

        let text = encode_control_msg(&EmbeddedControl::Text("hello".into()));
        assert_eq!(text.len(), 10);
        assert_eq!(text[0], 1);

        let key = encode_control_msg(&EmbeddedControl::Keycode { keycode: 66 });
        assert_eq!(key.len(), 28);
        assert_eq!(extract_scrcpy_version(Some("scrcpy 3.3.4")), Some("3.3.4".into()));

        let start = encode_control_msg(&EmbeddedControl::StartApp("+com.hafij.astraplayer".into()));
        assert_eq!(start[0], 16);
        assert_eq!(start[1], 22);
        assert_eq!(&start[2..], b"+com.hafij.astraplayer");

        assert_eq!(
            encode_control_msg(&EmbeddedControl::SetDisplayPower(false)),
            vec![10, 0]
        );
        assert_eq!(
            encode_control_msg(&EmbeddedControl::SetDisplayPower(true)),
            vec![10, 1]
        );
    }
}
