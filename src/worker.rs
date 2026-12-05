use crate::adb;
use crate::config;
use crate::embedded::{EmbeddedControl, EmbeddedManager, EmbeddedTabView};
use crate::icons::{self, DecodedIcon};
use crate::model::{
    ActiveWindow, AdbDevice, AndroidApp, CallLogEntry, ContactEntry, DeviceTelemetry, LaunchMode,
    MediaSessionInfo, NotificationItem, PersistedConfig, QuickToggle, SavedDevice, SmsMessage,
    StatusToast, ToastKind, ToolStatus, TransportKind, WorkerCommand,
};
use crate::scrcpy::WindowManager;
use crate::tools::detect_tools;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct SharedState {
    pub tools: ToolStatus,
    pub devices: Vec<AdbDevice>,
    pub selected_serial: Option<String>,
    pub apps: Vec<AndroidApp>,
    pub apps_loaded_for: Option<String>,
    pub apps_loading: bool,
    pub icons_loading: bool,
    /// Decoded RGBA app logos waiting for the UI thread to upload into GPU textures.
    pub pending_icons: HashMap<String, DecodedIcon>,
    pub telemetry: DeviceTelemetry,
    pub media: MediaSessionInfo,
    pub notifications: Vec<NotificationItem>,
    pub call_log: Vec<CallLogEntry>,
    pub contacts: Vec<ContactEntry>,
    pub sms_messages: Vec<SmsMessage>,
    pub phone_data_loading: bool,
    pub sms_loading: bool,
    pub windows: Vec<ActiveWindow>,
    pub embedded_tabs: Vec<EmbeddedTabView>,
    pub active_tab_id: Option<u64>,
    pub recording: bool,
    pub companion_installed: Option<bool>,
    pub companion_busy: bool,
    pub config: PersistedConfig,
    pub toast: Option<StatusToast>,
    pub activity_log: Vec<String>,
}

impl SharedState {
    pub fn push_log(&mut self, msg: impl Into<String>) {
        self.activity_log.push(msg.into());
        if self.activity_log.len() > 80 {
            let excess = self.activity_log.len() - 80;
            self.activity_log.drain(0..excess);
        }
    }

    pub fn set_toast(&mut self, kind: ToastKind, msg: impl Into<String>) {
        let text = msg.into();
        self.push_log(text.clone());
        self.toast = Some(StatusToast {
            kind,
            message: text,
            created_at: Instant::now(),
        });
    }

    pub fn selected_device(&self) -> Option<&AdbDevice> {
        let serial = self.selected_serial.as_deref()?;
        self.devices.iter().find(|d| d.serial == serial)
    }
}

#[derive(Clone)]
pub struct BackendHandle {
    pub state: Arc<Mutex<SharedState>>,
    tx: Sender<WorkerCommand>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    stop_flag: Arc<AtomicBool>,
}

impl BackendHandle {
    pub fn spawn(initial_config: PersistedConfig) -> Self {
        let state = Arc::new(Mutex::new(SharedState {
            config: initial_config,
            ..Default::default()
        }));
        let repaint_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let wm = Arc::new(WindowManager::new());
        let em = Arc::new(EmbeddedManager::new());
        let (tx, rx) = mpsc::channel::<WorkerCommand>();

        // 1. Fast action thread: launches/closes scrcpy windows, embedded tabs, and device commands immediately.
        {
            let state_act = Arc::clone(&state);
            let repaint_act = Arc::clone(&repaint_ctx);
            let wm_act = Arc::clone(&wm);
            let em_act = Arc::clone(&em);
            let stop_act = Arc::clone(&stop_flag);
            thread::Builder::new()
                .name("android-desk-actions".to_string())
                .spawn(move || {
                    action_loop(rx, state_act, wm_act, em_act, repaint_act, stop_act);
                })
                .expect("failed to spawn action thread");
        }

        // 2. Background poller thread: devices, telemetry, notifications, and window reaping.
        {
            let state_poll = Arc::clone(&state);
            let repaint_poll = Arc::clone(&repaint_ctx);
            let wm_poll = Arc::clone(&wm);
            let em_poll = Arc::clone(&em);
            let stop_poll = Arc::clone(&stop_flag);
            thread::Builder::new()
                .name("android-desk-poller".to_string())
                .spawn(move || {
                    poll_loop(state_poll, wm_poll, em_poll, repaint_poll, stop_poll);
                })
                .expect("failed to spawn poller thread");
        }

        Self {
            state,
            tx,
            repaint_ctx,
            stop_flag,
        }
    }

    pub fn set_repaint_ctx(&self, ctx: egui::Context) {
        if let Ok(mut guard) = self.repaint_ctx.lock() {
            *guard = Some(ctx);
        }
    }

    pub fn send(&self, cmd: WorkerCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn shutdown(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        let _ = self.tx.send(WorkerCommand::Shutdown);
    }
}

fn request_repaint(ctx_holder: &Arc<Mutex<Option<egui::Context>>>) {
    if let Ok(guard) = ctx_holder.lock() {
        if let Some(ctx) = guard.as_ref() {
            ctx.request_repaint();
        }
    }
}

fn action_loop(
    rx: mpsc::Receiver<WorkerCommand>,
    state: Arc<Mutex<SharedState>>,
    wm: Arc<WindowManager>,
    em: Arc<EmbeddedManager>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    stop_flag: Arc<AtomicBool>,
) {
    loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(WorkerCommand::Shutdown) => {
                stop_flag.store(true, Ordering::SeqCst);
                wm.stop_all();
                em.close_all();
                break;
            }
            Ok(cmd) => {
                handle_command(cmd, &state, &wm, &em, &repaint_ctx);
                sync_windows(&state, &wm);
                request_repaint(&repaint_ctx);
            }
            Err(RecvTimeoutError::Timeout) => {
                if stop_flag.load(Ordering::SeqCst) {
                    wm.stop_all();
                    em.close_all();
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                stop_flag.store(true, Ordering::SeqCst);
                wm.stop_all();
                em.close_all();
                break;
            }
        }
    }
}

fn poll_loop(
    state: Arc<Mutex<SharedState>>,
    wm: Arc<WindowManager>,
    em: Arc<EmbeddedManager>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    stop_flag: Arc<AtomicBool>,
) {
    redetect_tools(&state);
    refresh_devices(&state);
    auto_load_selected(&state, &repaint_ctx);
    request_repaint(&repaint_ctx);

    let mut last_win_tick = Instant::now();
    let mut last_awake_tick = Instant::now();
    let mut last_dev_tick = Instant::now();
    let mut last_data_tick = Instant::now();
    let mut last_reconnect_tick = Instant::now();

    while !stop_flag.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(400));
        if stop_flag.load(Ordering::SeqCst) {
            break;
        }
        let now = Instant::now();
        let mut changed = false;

        if now.duration_since(last_win_tick) >= Duration::from_secs(1) {
            last_win_tick = now;
            if sync_windows(&state, &wm) {
                changed = true;
            }
        }

        // Keep Android Desk live even when the user turns off / locks the phone's physical screen:
        // If Android enters mWakefulness=Asleep while embedded tabs or DeX windows are active,
        // automatically wake Android's display pipeline and immediately darken ONLY the phone's
        // physical OLED/LCD panel via scrcpy SET_DISPLAY_POWER(false) so Android Desk keeps streaming!
        if now.duration_since(last_awake_tick) >= Duration::from_millis(1600) {
            last_awake_tick = now;
            let tabs = em.snapshot();
            let (has_windows, adb_path, serial) = {
                let st = state.lock().unwrap();
                (
                    !st.windows.is_empty(),
                    st.tools.adb_path.clone(),
                    tabs.first()
                        .map(|t| t.serial.clone())
                        .or_else(|| {
                            st.selected_device()
                                .filter(|d| d.state.is_ready())
                                .map(|d| d.serial.clone())
                        }),
                )
            };
            if !tabs.is_empty() || has_windows {
                if let (Some(adb_bin), Some(ser)) = (adb_path, serial) {
                    if adb::is_device_awake(&adb_bin, &ser) == Some(false) {
                        adb::wake_and_dismiss_keyguard(&adb_bin, &ser);
                        thread::sleep(Duration::from_millis(180));
                        for tab in tabs.iter().filter(|t| t.serial == ser) {
                            tab.send_control(EmbeddedControl::SetDisplayPower(false));
                            if let Some(pkg) = &tab.package {
                                tab.send_control(EmbeddedControl::StartApp(format!("+{pkg}")));
                            }
                        }
                        if let Ok(mut st) = state.lock() {
                            st.telemetry.screen_awake = Some(true);
                        }
                        changed = true;
                    }
                }
            }
        }

        if now.duration_since(last_dev_tick) >= Duration::from_secs(3) {
            last_dev_tick = now;
            if refresh_devices(&state) {
                auto_load_selected(&state, &repaint_ctx);
                changed = true;
            }
        }

        if now.duration_since(last_data_tick) >= Duration::from_secs(8) {
            last_data_tick = now;
            if let Some(serial) = ready_selected_serial(&state) {
                refresh_device_data(&state, &serial);
                changed = true;
            }
        }

        if now.duration_since(last_reconnect_tick) >= Duration::from_secs(15) {
            last_reconnect_tick = now;
            if try_auto_reconnect(&state, &repaint_ctx) {
                changed = true;
            }
        }

        if changed {
            request_repaint(&repaint_ctx);
        }
    }
}

fn handle_command(
    cmd: WorkerCommand,
    state: &Arc<Mutex<SharedState>>,
    wm: &Arc<WindowManager>,
    em: &Arc<EmbeddedManager>,
    repaint_ctx: &Arc<Mutex<Option<egui::Context>>>,
) {
    match cmd {
        WorkerCommand::RedetectTools => {
            redetect_tools(state);
            state
                .lock()
                .unwrap()
                .set_toast(ToastKind::Info, "Re-checked ADB and scrcpy binaries");
        }
        WorkerCommand::RefreshDevices => {
            refresh_devices(state);
            auto_load_selected(state, repaint_ctx);
        }
        WorkerCommand::SelectDevice(serial) => {
            {
                let mut st = state.lock().unwrap();
                st.selected_serial = serial;
                st.telemetry = DeviceTelemetry::default();
                st.media = MediaSessionInfo::default();
                st.notifications.clear();
            }
            auto_load_selected(state, repaint_ctx);
        }
        WorkerCommand::RefreshApps {
            serial,
            include_system,
        } => {
            spawn_app_and_icon_loader(
                Arc::clone(state),
                Arc::clone(repaint_ctx),
                serial,
                include_system,
            );
        }
        WorkerCommand::RefreshDeviceData(serial) => {
            let state_bg = Arc::clone(state);
            let repaint_bg = Arc::clone(repaint_ctx);
            thread::spawn(move || {
                refresh_device_data(&state_bg, &serial);
                request_repaint(&repaint_bg);
            });
        }
        WorkerCommand::LaunchAppWindow {
            serial,
            package,
            app_label,
            preset,
        } => {
            let (tools, stream) = {
                let st = state.lock().unwrap();
                (st.tools.clone(), st.config.stream.clone())
            };
            if let Some(adb_bin) = &tools.adb_path {
                adb::wake_and_dismiss_keyguard(adb_bin, &serial);
            }
            match wm.launch_app_window(&tools, &stream, &serial, &package, &app_label, &preset) {
                Ok(win) => {
                    state.lock().unwrap().set_toast(
                        ToastKind::Success,
                        format!("Opened {} ({}) [PID {}]", app_label, preset.summary(), win.pid),
                    );
                }
                Err(e) => {
                    state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Launch failed: {e}"));
                }
            }
        }
        WorkerCommand::LaunchVirtualDesktop { serial, preset } => {
            let (tools, stream) = {
                let st = state.lock().unwrap();
                (st.tools.clone(), st.config.stream.clone())
            };
            match wm.launch_virtual_desktop(&tools, &stream, &serial, &preset) {
                Ok(win) => {
                    state.lock().unwrap().set_toast(
                        ToastKind::Success,
                        format!(
                            "Opened Virtual Desktop ({}) [PID {}]",
                            preset.summary(),
                            win.pid
                        ),
                    );
                }
                Err(e) => {
                    state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Virtual Desktop failed: {e}"));
                }
            }
        }
        WorkerCommand::LaunchFullMirror {
            serial,
            device_model,
        } => {
            let (tools, stream) = {
                let st = state.lock().unwrap();
                (st.tools.clone(), st.config.stream.clone())
            };
            match wm.launch_full_mirror(&tools, &stream, &serial, &device_model) {
                Ok(win) => {
                    state.lock().unwrap().set_toast(
                        ToastKind::Success,
                        format!("Mirroring {} [PID {}]", device_model, win.pid),
                    );
                }
                Err(e) => {
                    state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Mirror failed: {e}"));
                }
            }
        }
        WorkerCommand::LaunchEmbeddedTab {
            serial,
            package,
            title,
            preset,
        } => {
            let (tools, stream) = {
                let st = state.lock().unwrap();
                (st.tools.clone(), st.config.stream.clone())
            };
            match em.launch_tab(
                &tools,
                &stream,
                &serial,
                package.as_deref(),
                title.clone(),
                &preset,
                Arc::clone(repaint_ctx),
            ) {
                Ok(tab) => {
                    let mut st = state.lock().unwrap();
                    st.embedded_tabs = em.snapshot();
                    st.active_tab_id = Some(tab.id);
                    st.set_toast(
                        ToastKind::Success,
                        format!("Opened {} in tab ({})", title, preset.summary()),
                    );
                }
                Err(e) => {
                    state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Tab launch failed: {e}"));
                }
            }
        }
        WorkerCommand::CloseEmbeddedTab(id) => {
            if em.close_tab(id) {
                let mut st = state.lock().unwrap();
                st.embedded_tabs = em.snapshot();
                if st.active_tab_id == Some(id) {
                    st.active_tab_id = st.embedded_tabs.last().map(|t| t.id);
                }
                st.set_toast(ToastKind::Info, "Closed embedded tab");
            }
        }
        WorkerCommand::ResizeEmbeddedTab {
            id,
            serial,
            package,
            title,
            preset,
        } => {
            let (tools, stream) = {
                let st = state.lock().unwrap();
                (st.tools.clone(), st.config.stream.clone())
            };
            let _ = em.close_tab(id);
            // Give Android a brief moment to destroy the previous virtual display cleanly.
            thread::sleep(Duration::from_millis(280));
            match em.launch_tab(
                &tools,
                &stream,
                &serial,
                package.as_deref(),
                title.clone(),
                &preset,
                Arc::clone(repaint_ctx),
            ) {
                Ok(tab) => {
                    let mut st = state.lock().unwrap();
                    st.embedded_tabs = em.snapshot();
                    st.active_tab_id = Some(tab.id);
                    st.set_toast(
                        ToastKind::Info,
                        format!("Switched {} to {}", title, preset.summary()),
                    );
                }
                Err(e) => {
                    state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Format switch failed: {e}"));
                }
            }
        }
        WorkerCommand::StopWindow(id) => {
            if wm.stop_window(id) {
                state
                    .lock()
                    .unwrap()
                    .set_toast(ToastKind::Info, format!("Closed window #{id}"));
            }
        }
        WorkerCommand::StopAllWindows => {
            let count = wm.stop_all();
            state
                .lock()
                .unwrap()
                .set_toast(ToastKind::Info, format!("Closed {count} active window(s)"));
        }
        WorkerCommand::LaunchOnPhone { serial, package } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            if let Some(adb_bin) = adb_path {
                match adb::launch_on_phone(&adb_bin, &serial, &package) {
                    Ok(()) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Success, format!("Launched {package} on phone")),
                    Err(e) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Launch on phone failed: {e}")),
                }
            }
        }
        WorkerCommand::ForceStopApp { serial, package } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            if let Some(adb_bin) = adb_path {
                match adb::force_stop_app(&adb_bin, &serial, &package) {
                    Ok(()) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Info, format!("Force-stopped {package}")),
                    Err(e) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Force-stop failed: {e}")),
                }
            }
        }
        WorkerCommand::SendKey { serial, action } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            if let Some(adb_bin) = adb_path {
                if let Err(e) = adb::send_key(&adb_bin, &serial, action) {
                    state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Key action failed: {e}"));
                }
            }
        }
        WorkerCommand::WakeDevice {
            serial,
            keep_phone_screen_off,
        } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            if let Some(adb_bin) = adb_path {
                adb::wake_and_dismiss_keyguard(&adb_bin, &serial);
                thread::sleep(Duration::from_millis(250));
                let tabs = em.snapshot();
                for tab in tabs.iter().filter(|t| t.serial == serial) {
                    if let Some(pkg) = &tab.package {
                        tab.send_control(EmbeddedControl::StartApp(format!("+{pkg}")));
                    }
                    if keep_phone_screen_off {
                        tab.send_control(EmbeddedControl::SetDisplayPower(false));
                    }
                }
                {
                    let mut st = state.lock().unwrap();
                    st.telemetry.screen_awake = Some(true);
                    st.set_toast(
                        ToastKind::Success,
                        if keep_phone_screen_off {
                            "Resumed display (phone physical screen kept off)"
                        } else {
                            "Phone woken up"
                        },
                    );
                }
                let state_bg = Arc::clone(state);
                let repaint_bg = Arc::clone(repaint_ctx);
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(450));
                    refresh_device_data(&state_bg, &serial);
                    request_repaint(&repaint_bg);
                });
            }
        }
        WorkerCommand::SetVolume {
            serial,
            stream,
            level,
        } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            if let Some(adb_bin) = adb_path {
                if let Err(e) = adb::set_volume(&adb_bin, &serial, stream, level) {
                    state.lock().unwrap().set_toast(
                        ToastKind::Error,
                        format!("Volume update failed: {e}"),
                    );
                }
            }
        }
        WorkerCommand::ToggleQuickSetting { serial, toggle } => {
            if matches!(toggle, QuickToggle::Screen) {
                let (adb_path, awake) = {
                    let st = state.lock().unwrap();
                    (st.tools.adb_path.clone(), st.telemetry.screen_awake.unwrap_or(true))
                };
                let active_tabs: Vec<EmbeddedTabView> = em
                    .snapshot()
                    .into_iter()
                    .filter(|t| t.serial == serial)
                    .collect();
                if awake && !active_tabs.is_empty() {
                    // Turn ONLY the physical phone display panel off via scrcpy SET_DISPLAY_POWER
                    // so Android stays awake and virtual displays in Android Desk never go black!
                    for tab in &active_tabs {
                        tab.send_control(EmbeddedControl::SetDisplayPower(false));
                    }
                    state.lock().unwrap().set_toast(
                        ToastKind::Info,
                        "Phone physical screen off (Android Desk stays live)",
                    );
                    return;
                }
                if !awake {
                    if let Some(adb_bin) = adb_path {
                        adb::wake_and_dismiss_keyguard(&adb_bin, &serial);
                        for tab in &active_tabs {
                            if let Some(pkg) = &tab.package {
                                tab.send_control(EmbeddedControl::StartApp(format!("+{pkg}")));
                            }
                        }
                        {
                            let mut st = state.lock().unwrap();
                            st.telemetry.screen_awake = Some(true);
                            st.set_toast(ToastKind::Success, "Phone screen awake");
                        }
                        let state_bg = Arc::clone(state);
                        let repaint_bg = Arc::clone(repaint_ctx);
                        thread::spawn(move || {
                            thread::sleep(Duration::from_millis(400));
                            refresh_device_data(&state_bg, &serial);
                            request_repaint(&repaint_bg);
                        });
                    }
                    return;
                }
            }
            if matches!(toggle, QuickToggle::Record) {
                let tools = state.lock().unwrap().tools.clone();
                match wm.toggle_recording(&tools, &serial) {
                    Ok((active, msg)) => {
                        let mut st = state.lock().unwrap();
                        st.recording = active;
                        st.set_toast(ToastKind::Success, msg);
                    }
                    Err(e) => {
                        state
                            .lock()
                            .unwrap()
                            .set_toast(ToastKind::Error, format!("Recording error: {e}"));
                    }
                }
                return;
            }
            let (adb_path, current) = {
                let st = state.lock().unwrap();
                (st.tools.adb_path.clone(), st.telemetry.clone())
            };
            if let Some(adb_bin) = adb_path {
                match adb::apply_quick_toggle(&adb_bin, &serial, toggle, &current) {
                    Ok(msg) => {
                        state.lock().unwrap().set_toast(ToastKind::Info, msg);
                        let state_bg = Arc::clone(state);
                        let repaint_bg = Arc::clone(repaint_ctx);
                        thread::spawn(move || {
                            thread::sleep(Duration::from_millis(350));
                            refresh_device_data(&state_bg, &serial);
                            request_repaint(&repaint_bg);
                        });
                    }
                    Err(e) => {
                        state
                            .lock()
                            .unwrap()
                            .set_toast(ToastKind::Error, format!("Toggle failed: {e}"));
                    }
                }
            }
        }
        WorkerCommand::SearchGoogleOnPhone {
            serial,
            query,
            launch_mode,
            preset,
        } => {
            let (tools, stream) = {
                let st = state.lock().unwrap();
                (st.tools.clone(), st.config.stream.clone())
            };
            if let Some(adb_bin) = &tools.adb_path {
                if let Err(e) = adb::search_google_on_phone(adb_bin, &serial, &query) {
                    state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Google search failed: {e}"));
                    return;
                }
            }
            // Also open Google app in the user's preferred mode so results are visible in Android Desk
            let pkg = "com.google.android.googlequicksearchbox";
            match launch_mode {
                LaunchMode::Tabbed => {
                    if let Ok(tab) = em.launch_tab(
                        &tools,
                        &stream,
                        &serial,
                        Some(pkg),
                        "Google".to_string(),
                        &preset,
                        Arc::clone(repaint_ctx),
                    ) {
                        let mut st = state.lock().unwrap();
                        st.embedded_tabs = em.snapshot();
                        st.active_tab_id = Some(tab.id);
                    }
                }
                LaunchMode::Standalone => {
                    let _ = wm.launch_app_window(&tools, &stream, &serial, pkg, "Google", &preset);
                }
            }
            state.lock().unwrap().set_toast(
                ToastKind::Success,
                format!("Searched \"{}\" in phone's Google app", query.trim()),
            );
        }
        WorkerCommand::RefreshPhoneData(serial) => {
            let adb_path = {
                let mut st = state.lock().unwrap();
                st.phone_data_loading = true;
                st.tools.adb_path.clone()
            };
            let state_bg = Arc::clone(state);
            let repaint_bg = Arc::clone(repaint_ctx);
            thread::spawn(move || {
                if let Some(adb_bin) = adb_path {
                    let calls = adb::fetch_call_log(&adb_bin, &serial);
                    let contacts = adb::fetch_contacts(&adb_bin, &serial);
                    let mut st = state_bg.lock().unwrap();
                    st.call_log = calls;
                    st.contacts = contacts;
                    st.phone_data_loading = false;
                } else {
                    state_bg.lock().unwrap().phone_data_loading = false;
                }
                request_repaint(&repaint_bg);
            });
        }
        WorkerCommand::RefreshSms(serial) => {
            let adb_path = {
                let mut st = state.lock().unwrap();
                st.sms_loading = true;
                st.tools.adb_path.clone()
            };
            let state_bg = Arc::clone(state);
            let repaint_bg = Arc::clone(repaint_ctx);
            thread::spawn(move || {
                if let Some(adb_bin) = adb_path {
                    let sms = adb::fetch_sms(&adb_bin, &serial);
                    let mut st = state_bg.lock().unwrap();
                    st.sms_messages = sms;
                    st.sms_loading = false;
                } else {
                    state_bg.lock().unwrap().sms_loading = false;
                }
                request_repaint(&repaint_bg);
            });
        }
        WorkerCommand::PlaceCall { serial, number } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            if let Some(adb_bin) = adb_path {
                match adb::place_call(&adb_bin, &serial, &number) {
                    Ok(()) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Success, format!("Calling {}...", number.trim())),
                    Err(e) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Call failed: {e}")),
                }
            }
        }
        WorkerCommand::ComposeSms {
            serial,
            number,
            body,
        } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            if let Some(adb_bin) = adb_path {
                match adb::compose_sms(&adb_bin, &serial, &number, &body) {
                    Ok(()) => state.lock().unwrap().set_toast(
                        ToastKind::Success,
                        format!("Opened SMS composer for {}", number.trim()),
                    ),
                    Err(e) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("SMS failed: {e}")),
                }
            }
        }
        WorkerCommand::EnableTcpipAndConnect { serial, port } => {
            let (adb_path, wifi_ip) = {
                let st = state.lock().unwrap();
                let ip = st
                    .devices
                    .iter()
                    .find(|d| d.serial == serial)
                    .and_then(|d| d.wifi_ip.clone());
                (st.tools.adb_path.clone(), ip)
            };
            let Some(adb_bin) = adb_path else {
                state
                    .lock()
                    .unwrap()
                    .set_toast(ToastKind::Error, "ADB binary not found");
                return;
            };
            match adb::enable_tcpip(&adb_bin, &serial, port) {
                Ok(_) => {
                    if let Some(ip) = wifi_ip {
                        let ep = format!("{ip}:{port}");
                        thread::sleep(Duration::from_millis(1200));
                        match adb::connect_wifi(&adb_bin, &ep) {
                            Ok(msg) => {
                                remember_wifi_endpoint(state, &ep);
                                refresh_devices(state);
                                state.lock().unwrap().set_toast(
                                    ToastKind::Success,
                                    format!("Wi-Fi ADB ready ({ep}): {msg}"),
                                );
                            }
                            Err(e) => state.lock().unwrap().set_toast(
                                ToastKind::Error,
                                format!("Enabled tcpip {port}, connect to {ep} failed: {e}"),
                            ),
                        }
                    } else {
                        state.lock().unwrap().set_toast(
                            ToastKind::Info,
                            format!(
                                "Enabled ADB TCP/IP on port {port}. Connect using your phone's Wi-Fi IP."
                            ),
                        );
                    }
                }
                Err(e) => state
                    .lock()
                    .unwrap()
                    .set_toast(ToastKind::Error, format!("adb tcpip failed: {e}")),
            }
        }
        WorkerCommand::ConnectWifi { endpoint } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            let Some(adb_bin) = adb_path else {
                state
                    .lock()
                    .unwrap()
                    .set_toast(ToastKind::Error, "ADB binary not found");
                return;
            };
            match adb::connect_wifi(&adb_bin, &endpoint) {
                Ok(msg) => {
                    remember_wifi_endpoint(state, endpoint.trim());
                    refresh_devices(state);
                    auto_load_selected(state, repaint_ctx);
                    state.lock().unwrap().set_toast(ToastKind::Success, msg);
                }
                Err(e) => state
                    .lock()
                    .unwrap()
                    .set_toast(ToastKind::Error, format!("Wi-Fi connect failed: {e}")),
            }
        }
        WorkerCommand::PairWifi { endpoint, code } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            let Some(adb_bin) = adb_path else {
                state
                    .lock()
                    .unwrap()
                    .set_toast(ToastKind::Error, "ADB binary not found");
                return;
            };
            match adb::pair_wifi(&adb_bin, &endpoint, &code) {
                Ok(msg) => state.lock().unwrap().set_toast(
                    ToastKind::Success,
                    format!("Paired: {msg}. Now connect with the device's wireless debugging port."),
                ),
                Err(e) => state
                    .lock()
                    .unwrap()
                    .set_toast(ToastKind::Error, format!("Wireless pairing failed: {e}")),
            }
        }
        WorkerCommand::DisconnectWifi { endpoint } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            if let Some(adb_bin) = adb_path {
                match adb::disconnect_wifi(&adb_bin, &endpoint) {
                    Ok(msg) => {
                        refresh_devices(state);
                        state.lock().unwrap().set_toast(ToastKind::Info, msg);
                    }
                    Err(e) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Disconnect failed: {e}")),
                }
            }
        }
        WorkerCommand::InstallCompanion { serial } => {
            let adb_path = {
                let mut st = state.lock().unwrap();
                st.companion_busy = true;
                st.set_toast(ToastKind::Info, "Installing Android Desk Companion APK...");
                st.tools.adb_path.clone()
            };
            request_repaint(repaint_ctx);
            let state_bg = Arc::clone(state);
            let repaint_bg = Arc::clone(repaint_ctx);
            thread::spawn(move || {
                if let Some(adb_bin) = adb_path {
                    match adb::install_companion_apk(&adb_bin, &serial) {
                        Ok(()) => {
                            let mut st = state_bg.lock().unwrap();
                            st.companion_busy = false;
                            st.companion_installed = Some(true);
                            st.set_toast(
                                ToastKind::Success,
                                "Android Desk Companion installed & started on phone",
                            );
                        }
                        Err(e) => {
                            let mut st = state_bg.lock().unwrap();
                            st.companion_busy = false;
                            st.set_toast(
                                ToastKind::Error,
                                format!("Companion install failed: {e}"),
                            );
                        }
                    }
                } else {
                    state_bg.lock().unwrap().companion_busy = false;
                }
                request_repaint(&repaint_bg);
            });
        }
        WorkerCommand::UninstallCompanion { serial } => {
            let adb_path = {
                let mut st = state.lock().unwrap();
                st.companion_busy = true;
                st.tools.adb_path.clone()
            };
            request_repaint(repaint_ctx);
            let state_bg = Arc::clone(state);
            let repaint_bg = Arc::clone(repaint_ctx);
            thread::spawn(move || {
                if let Some(adb_bin) = adb_path {
                    match adb::uninstall_companion_apk(&adb_bin, &serial) {
                        Ok(()) => {
                            let mut st = state_bg.lock().unwrap();
                            st.companion_busy = false;
                            st.companion_installed = Some(false);
                            st.set_toast(ToastKind::Info, "Android Desk Companion uninstalled");
                        }
                        Err(e) => {
                            let mut st = state_bg.lock().unwrap();
                            st.companion_busy = false;
                            st.set_toast(ToastKind::Error, format!("Uninstall failed: {e}"));
                        }
                    }
                } else {
                    state_bg.lock().unwrap().companion_busy = false;
                }
                request_repaint(&repaint_bg);
            });
        }
        WorkerCommand::OpenCompanion { serial } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            if let Some(adb_bin) = adb_path {
                match adb::open_companion_app(&adb_bin, &serial) {
                    Ok(()) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Info, "Opened Android Desk Companion on phone"),
                    Err(e) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Could not open companion: {e}")),
                }
            }
        }
        WorkerCommand::PingCompanion { serial } => {
            let adb_path = state.lock().unwrap().tools.adb_path.clone();
            if let Some(adb_bin) = adb_path {
                match adb::ping_companion(&adb_bin, &serial) {
                    Ok(()) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Success, "Pinged phone via Companion"),
                    Err(e) => state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Ping failed: {e}")),
                }
            }
        }
        WorkerCommand::ConnectCompanionMirror { endpoint } => {
            match em.launch_companion_mirror(
                &endpoint,
                format!("Phone ({})", endpoint.trim()),
                Arc::clone(repaint_ctx),
            ) {
                Ok(tab) => {
                    let mut st = state.lock().unwrap();
                    st.embedded_tabs = em.snapshot();
                    st.active_tab_id = Some(tab.id);
                    st.set_toast(
                        ToastKind::Success,
                        format!("Connecting No-Debug Wi-Fi Mirror to {}...", endpoint.trim()),
                    );
                }
                Err(e) => {
                    state
                        .lock()
                        .unwrap()
                        .set_toast(ToastKind::Error, format!("Mirror connect failed: {e}"));
                }
            }
        }
        WorkerCommand::UpdateConfig(cfg) => {
            let paths_changed = {
                let mut st = state.lock().unwrap();
                let changed = st.config.adb_override != cfg.adb_override
                    || st.config.scrcpy_override != cfg.scrcpy_override;
                st.config = cfg.clone();
                changed
            };
            if let Err(e) = config::save_config(&cfg) {
                state
                    .lock()
                    .unwrap()
                    .set_toast(ToastKind::Error, format!("Could not save settings: {e}"));
            }
            if paths_changed {
                redetect_tools(state);
            }
        }
        WorkerCommand::Shutdown => {}
    }
}

fn redetect_tools(state: &Arc<Mutex<SharedState>>) {
    let (adb_ov, scrcpy_ov) = {
        let st = state.lock().unwrap();
        (st.config.adb_override.clone(), st.config.scrcpy_override.clone())
    };
    let tools = detect_tools(adb_ov.as_deref(), scrcpy_ov.as_deref());
    let mut st = state.lock().unwrap();
    st.push_log(format!(
        "ADB: {} | scrcpy: {}",
        tools
            .adb_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "missing".to_string()),
        tools
            .scrcpy_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "missing".to_string())
    ));
    st.tools = tools;
}

fn refresh_devices(state: &Arc<Mutex<SharedState>>) -> bool {
    let adb_path = state.lock().unwrap().tools.adb_path.clone();
    let Some(adb_bin) = adb_path else {
        return false;
    };
    let Ok(devices) = adb::list_devices(&adb_bin) else {
        return false;
    };

    let mut st = state.lock().unwrap();
    let changed = st.devices != devices;
    // Auto-remember every ready device in saved_devices for Multi-Device Manager
    let mut saved_changed = false;
    for d in &devices {
        if d.state.is_ready() {
            if let Some(existing) = st
                .config
                .saved_devices
                .iter_mut()
                .find(|s| s.serial == d.serial)
            {
                if d.transport == TransportKind::Wifi
                    && existing.wifi_endpoint.as_deref() != Some(d.serial.as_str())
                {
                    existing.wifi_endpoint = Some(d.serial.clone());
                    saved_changed = true;
                }
            } else {
                st.config.saved_devices.push(SavedDevice {
                    serial: d.serial.clone(),
                    nickname: d.model.clone(),
                    wifi_endpoint: if d.transport == TransportKind::Wifi {
                        Some(d.serial.clone())
                    } else {
                        d.wifi_ip.as_ref().map(|ip| format!("{ip}:5555"))
                    },
                });
                saved_changed = true;
            }
        }
    }
    if saved_changed {
        let _ = config::save_config(&st.config);
    }
    st.devices = devices;

    let valid_selection = st
        .selected_serial
        .as_ref()
        .is_some_and(|sel| st.devices.iter().any(|d| &d.serial == sel));
    if !valid_selection {
        st.selected_serial = st
            .devices
            .iter()
            .find(|d| d.state.is_ready())
            .or_else(|| st.devices.first())
            .map(|d| d.serial.clone());
    }
    changed
}

fn ready_selected_serial(state: &Arc<Mutex<SharedState>>) -> Option<String> {
    let st = state.lock().unwrap();
    st.selected_device()
        .filter(|d| d.state.is_ready())
        .map(|d| d.serial.clone())
}

fn auto_load_selected(
    state: &Arc<Mutex<SharedState>>,
    repaint_ctx: &Arc<Mutex<Option<egui::Context>>>,
) {
    let Some(serial) = ready_selected_serial(state) else {
        return;
    };
    let (need_apps, include_sys) = {
        let st = state.lock().unwrap();
        (
            st.apps_loaded_for.as_deref() != Some(serial.as_str()) && !st.apps_loading,
            st.config.show_system_apps,
        )
    };
    if need_apps {
        spawn_app_and_icon_loader(
            Arc::clone(state),
            Arc::clone(repaint_ctx),
            serial.clone(),
            include_sys,
        );
    }
    refresh_device_data(state, &serial);
}

fn spawn_app_and_icon_loader(
    state: Arc<Mutex<SharedState>>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    serial: String,
    include_system: bool,
) {
    let tools = {
        let mut st = state.lock().unwrap();
        st.apps_loading = true;
        st.tools.clone()
    };
    request_repaint(&repaint_ctx);

    thread::Builder::new()
        .name("android-desk-apps".to_string())
        .spawn(move || {
            match adb::list_apps(&tools, &serial, include_system) {
                Ok(apps) => {
                    // Load any disk-cached icons immediately so logos appear right away.
                    let mut cached = HashMap::new();
                    let mut missing = Vec::new();
                    for app in &apps {
                        if let Some(icon) = icons::load_cached_icon(&app.package) {
                            cached.insert(app.package.clone(), icon);
                        } else {
                            missing.push(app.package.clone());
                        }
                    }

                    {
                        let mut st = state.lock().unwrap();
                        st.apps = apps;
                        st.apps_loaded_for = Some(serial.clone());
                        st.apps_loading = false;
                        st.pending_icons.extend(cached);
                        st.icons_loading = !missing.is_empty();
                    }
                    request_repaint(&repaint_ctx);

                    // Fetch missing app logos from the phone in small batches.
                    if !missing.is_empty() {
                        if let Some(adb_bin) = &tools.adb_path {
                            if icons::ensure_dumper_pushed(adb_bin, &serial).is_ok() {
                                for batch in missing.chunks(24) {
                                    if let Ok(fetched) =
                                        icons::fetch_icon_batch(adb_bin, &serial, batch)
                                    {
                                        if !fetched.is_empty() {
                                            let mut st = state.lock().unwrap();
                                            st.pending_icons.extend(fetched);
                                            drop(st);
                                            request_repaint(&repaint_ctx);
                                        }
                                    }
                                }
                            }
                        }
                        state.lock().unwrap().icons_loading = false;
                        request_repaint(&repaint_ctx);
                    }
                }
                Err(e) => {
                    let mut st = state.lock().unwrap();
                    st.apps_loading = false;
                    st.set_toast(ToastKind::Error, format!("Failed to load apps: {e}"));
                    drop(st);
                    request_repaint(&repaint_ctx);
                }
            }
        })
        .ok();
}

fn refresh_device_data(state: &Arc<Mutex<SharedState>>, serial: &str) {
    let adb_path = state.lock().unwrap().tools.adb_path.clone();
    let Some(adb_bin) = adb_path else {
        return;
    };
    let telemetry = adb::fetch_telemetry(&adb_bin, serial);
    let media = adb::fetch_media_session(&adb_bin, serial);
    let notifications = adb::fetch_notifications(&adb_bin, serial);
    let companion_installed = Some(adb::is_companion_installed(&adb_bin, serial));

    let mut st = state.lock().unwrap();
    if st.selected_serial.as_deref() == Some(serial) {
        st.telemetry = telemetry;
        st.media = media;
        st.notifications = notifications;
        st.companion_installed = companion_installed;
    }
}

fn sync_windows(state: &Arc<Mutex<SharedState>>, wm: &WindowManager) -> bool {
    let (snap, exits) = wm.snapshot();
    let rec = wm.is_recording();
    let mut st = state.lock().unwrap();
    let mut changed = st.windows.len() != snap.len()
        || st.recording != rec
        || !exits.is_empty()
        || st
            .windows
            .iter()
            .zip(snap.iter())
            .any(|(a, b)| a.id != b.id || a.log_tail.len() != b.log_tail.len());
    st.windows = snap;
    st.recording = rec;

    for ex in exits {
        let failed = ex.exit_code.is_some_and(|c| c != 0) || ex.elapsed < Duration::from_secs(3);
        if failed {
            let reason = ex
                .error_line
                .unwrap_or_else(|| format!("exit code {:?}", ex.exit_code));
            st.set_toast(
                ToastKind::Error,
                format!("{} closed early: {}", ex.title, reason),
            );
            changed = true;
        }
    }
    changed
}

fn remember_wifi_endpoint(state: &Arc<Mutex<SharedState>>, endpoint: &str) {
    let mut st = state.lock().unwrap();
    st.config.recent_wifi_endpoints.retain(|e| e != endpoint);
    st.config.recent_wifi_endpoints.insert(0, endpoint.to_string());
    st.config.recent_wifi_endpoints.truncate(8);
    let _ = config::save_config(&st.config);
}

fn try_auto_reconnect(
    state: &Arc<Mutex<SharedState>>,
    repaint_ctx: &Arc<Mutex<Option<egui::Context>>>,
) -> bool {
    let (enabled, has_ready, endpoint, adb_path) = {
        let st = state.lock().unwrap();
        (
            st.config.auto_reconnect_wifi,
            st.devices.iter().any(|d| d.state.is_ready()),
            st.config.recent_wifi_endpoints.first().cloned(),
            st.tools.adb_path.clone(),
        )
    };
    if !enabled || has_ready {
        return false;
    }
    if let (Some(adb_bin), Some(ep)) = (adb_path, endpoint) {
        if adb::connect_wifi(&adb_bin, &ep).is_ok() {
            refresh_devices(state);
            auto_load_selected(state, repaint_ctx);
            return true;
        }
    }
    false
}
