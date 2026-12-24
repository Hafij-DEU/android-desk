use crate::config::{active_preset, all_presets};
use crate::embedded::{EmbeddedControl, EmbeddedTabView, TabStatus};
use crate::model::{
    ActiveWindow, AdbDevice, AndroidApp, AudioStream, CallLogEntry, ContactEntry, DeviceKeyAction,
    DeviceTelemetry, LaunchMode, MediaSessionInfo, NotificationItem, PersistedConfig, QuickToggle,
    SmsMessage, StatusToast, ToastKind, ToolStatus, TransportKind, WindowMode, WindowPreset,
    WorkerCommand,
};
use crate::worker::BackendHandle;
use egui::{
    Align, Color32, ColorImage, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily,
    Frame, Layout, Margin, Pos2, Rect, ResizeDirection, RichText, Sense, Shadow, Stroke,
    TextureHandle, TextureOptions, Vec2, ViewportCommand,
};
use std::collections::HashMap;
use std::time::Duration;

const INTER_FONT: &[u8] = include_bytes!("../assets/Inter.ttf");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DexOverlay {
    None,
    AppDrawer,
    Recents,
    Phone,
    Messages,
    QuickPanel,
    Notifications,
    DeviceWifi,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PhoneSubTab {
    Recents,
    Contacts,
    Keypad,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppFilter {
    All,
    Pinned,
}

pub struct AndroidDeskApp {
    backend: BackendHandle,
    overlay: DexOverlay,
    search: String,
    google_query: String,
    add_device_expanded: bool,
    renaming_serial: Option<String>,
    rename_buf: String,
    phone_subtab: PhoneSubTab,
    dial_number: String,
    contact_search: String,
    sms_to: String,
    sms_body: String,
    sms_search: String,
    app_filter: AppFilter,
    icon_textures: HashMap<String, TextureHandle>,
    tab_textures: HashMap<u64, (u64, TextureHandle)>,
    active_tab_id: Option<u64>,
    last_worker_tab_id: Option<u64>,
    pointer_down_tab: Option<u64>,
    wifi_connect_input: String,
    wifi_pair_endpoint: String,
    wifi_pair_code: String,
    tcpip_port_input: String,
    new_preset_name: String,
    new_preset_w: String,
    new_preset_h: String,
    new_preset_dpi: String,
    adb_override_buf: String,
    scrcpy_override_buf: String,
    companion_ip_input: String,
    wallpaper_tex: Option<(String, TextureHandle)>,
    pending_wallpaper_pick: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    show_logs: bool,
    theme_applied: Option<ThemeKey>,
    /// Glass from Harbor Settings (None = Harbor Settings not here).
    harbor_glass: crate::lumina::Shared,
    /// A photo wallpaper is shown this frame: desktop text sits on glass.
    on_photo: bool,
    /// What's new is showing; its changes are tagged NEW when true.
    whats_new: Option<bool>,
    whats_new_checked: bool,
}

impl AndroidDeskApp {
    pub fn new(cc: &eframe::CreationContext<'_>, backend: BackendHandle) -> Self {
        install_inter_font(&cc.egui_ctx);
        backend.set_repaint_ctx(cc.egui_ctx.clone());
        let (adb_ov, scrcpy_ov, recent_wifi) = {
            let st = backend.state.lock().unwrap();
            (
                st.config.adb_override.clone().unwrap_or_default(),
                st.config.scrcpy_override.clone().unwrap_or_default(),
                st.config
                    .recent_wifi_endpoints
                    .first()
                    .cloned()
                    .unwrap_or_default(),
            )
        };

        Self {
            backend,
            overlay: DexOverlay::AppDrawer,
            search: String::new(),
            google_query: String::new(),
            add_device_expanded: false,
            renaming_serial: None,
            rename_buf: String::new(),
            phone_subtab: PhoneSubTab::Recents,
            dial_number: String::new(),
            contact_search: String::new(),
            sms_to: String::new(),
            sms_body: String::new(),
            sms_search: String::new(),
            app_filter: AppFilter::All,
            icon_textures: HashMap::new(),
            tab_textures: HashMap::new(),
            active_tab_id: None,
            last_worker_tab_id: None,
            pointer_down_tab: None,
            wifi_connect_input: recent_wifi,
            wifi_pair_endpoint: String::new(),
            wifi_pair_code: String::new(),
            tcpip_port_input: "5555".to_string(),
            new_preset_name: String::new(),
            new_preset_w: "1440".to_string(),
            new_preset_h: "900".to_string(),
            new_preset_dpi: "200".to_string(),
            adb_override_buf: adb_ov,
            scrcpy_override_buf: scrcpy_ov,
            companion_ip_input: String::new(),
            wallpaper_tex: None,
            pending_wallpaper_pick: std::sync::Arc::new(std::sync::Mutex::new(None)),
            show_logs: false,
            theme_applied: None,
            harbor_glass: crate::lumina::watch(cc.egui_ctx.clone()),
            on_photo: false,
            whats_new: None,
            whats_new_checked: false,
        }
    }

    fn apply_theme_if_needed(
        &mut self,
        ctx: &egui::Context,
        dark: bool,
        lumina: Option<LuminaLook>,
    ) {
        let key = (dark, lumina);
        if self.theme_applied == Some(key) {
            return;
        }
        self.theme_applied = Some(key);
        let mut visuals = if let Some(look) = lumina {
            lumina_visuals(dark, look)
        } else if dark {
            let mut v = egui::Visuals::dark();
            v.panel_fill = Color32::from_rgb(7, 11, 20);
            v.window_fill = Color32::from_rgba_unmultiplied(15, 20, 34, 240);
            v.extreme_bg_color = Color32::from_rgba_unmultiplied(24, 32, 52, 220);
            v.selection.bg_fill = Color32::from_rgb(56, 134, 255);
            v.widgets.inactive.bg_fill = Color32::from_rgba_unmultiplied(30, 40, 62, 200);
            v.widgets.inactive.weak_bg_fill = Color32::from_rgba_unmultiplied(30, 40, 62, 165);
            v.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(46, 61, 94, 230);
            v.widgets.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(46, 61, 94, 210);
            v.widgets.active.bg_fill = Color32::from_rgb(56, 134, 255);
            v.widgets.inactive.bg_stroke =
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(148, 175, 224, 34));
            v.widgets.hovered.bg_stroke =
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(148, 175, 224, 72));
            v
        } else {
            let mut v = egui::Visuals::light();
            v.panel_fill = Color32::from_rgb(238, 243, 252);
            v.window_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 244);
            v.extreme_bg_color = Color32::from_rgb(235, 240, 248);
            v.selection.bg_fill = Color32::from_rgb(33, 110, 245);
            v.widgets.inactive.bg_fill = Color32::from_rgba_unmultiplied(232, 237, 246, 225);
            v.widgets.inactive.weak_bg_fill = Color32::from_rgba_unmultiplied(232, 237, 246, 200);
            v.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(218, 227, 242, 245);
            v.widgets.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(218, 227, 242, 235);
            v.widgets.inactive.bg_stroke =
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(15, 23, 42, 22));
            v
        };
        visuals.widgets.inactive.corner_radius = CornerRadius::same(11);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(11);
        visuals.widgets.active.corner_radius = CornerRadius::same(11);
        visuals.widgets.open.corner_radius = CornerRadius::same(11);
        ctx.set_visuals(visuals);
    }

    fn drain_pending_icons(&mut self, ctx: &egui::Context) {
        let pending = {
            let mut st = self.backend.state.lock().unwrap();
            if st.pending_icons.is_empty() {
                return;
            }
            std::mem::take(&mut st.pending_icons)
        };
        for (pkg, decoded) in pending {
            let color_img =
                ColorImage::from_rgba_unmultiplied([decoded.width, decoded.height], &decoded.rgba);
            let handle =
                ctx.load_texture(format!("app_icon:{pkg}"), color_img, TextureOptions::LINEAR);
            self.icon_textures.insert(pkg, handle);
        }
    }

    fn save_config(&self, cfg: PersistedConfig) {
        self.backend.send(WorkerCommand::UpdateConfig(cfg));
    }

    fn harbor_now(&self) -> Option<crate::lumina::HarborGlass> {
        *self.harbor_glass.lock().unwrap()
    }

    /// The glass the app paints with now (Harbor Settings' or its own).
    fn glass_look(&self, cfg: &PersistedConfig) -> GlassLook {
        GlassLook::new(cfg, self.harbor_now())
    }

    /// The Glass buttons on the top bar and in Quick settings: flip what is
    /// shown now. While the look follows Harbor Settings, a click here hands
    /// the glass back to the app (Settings › Glass look switches it back).
    fn toggled_glass(&self, cfg: &PersistedConfig) -> PersistedConfig {
        let on = self.glass_look(cfg).on;
        let mut cfg = cfg.clone();
        if self.harbor_now().is_some() {
            cfg.follow_harbor_glass = false;
        }
        cfg.glass_ui = !on;
        cfg
    }

    fn toggle_overlay(&mut self, target: DexOverlay) {
        self.overlay = if self.overlay == target {
            DexOverlay::None
        } else {
            target
        };
    }

    fn launch_app(
        &mut self,
        serial: &str,
        package: &str,
        label: &str,
        preset: &WindowPreset,
        mode: LaunchMode,
    ) {
        match mode {
            LaunchMode::Standalone => {
                self.backend.send(WorkerCommand::LaunchAppWindow {
                    serial: serial.to_string(),
                    package: package.to_string(),
                    app_label: label.to_string(),
                    preset: preset.clone(),
                });
            }
            LaunchMode::Tabbed => {
                self.overlay = DexOverlay::None;
                self.backend.send(WorkerCommand::LaunchEmbeddedTab {
                    serial: serial.to_string(),
                    package: Some(package.to_string()),
                    title: label.to_string(),
                    preset: preset.clone(),
                });
            }
        }
    }
}

fn install_inter_font(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".to_owned(),
        FontData::from_static(INTER_FONT).into(),
    );
    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "Inter".to_owned());
    }
    ctx.set_fonts(fonts);
}

struct UiSnapshot {
    tools: ToolStatus,
    devices: Vec<AdbDevice>,
    selected_serial: Option<String>,
    selected_device: Option<AdbDevice>,
    apps: Vec<AndroidApp>,
    apps_loading: bool,
    icons_loading: bool,
    telemetry: DeviceTelemetry,
    media: MediaSessionInfo,
    notifications: Vec<NotificationItem>,
    call_log: Vec<CallLogEntry>,
    contacts: Vec<ContactEntry>,
    sms_messages: Vec<SmsMessage>,
    phone_data_loading: bool,
    sms_loading: bool,
    windows: Vec<ActiveWindow>,
    embedded_tabs: Vec<EmbeddedTabView>,
    worker_active_tab: Option<u64>,
    recording: bool,
    companion_installed: Option<bool>,
    companion_busy: bool,
    config: PersistedConfig,
    toast: Option<StatusToast>,
    activity_log: Vec<String>,
}

struct DexPalette {
    dark: bool,
    glass: bool,
    /// Bright 1px top edge on glass panels (off for Lumina Soft).
    sheen: bool,
    glass_bg: Color32,
    glass_card: Color32,
    glass_stroke: Stroke,
    dock_bg: Color32,
    dock_stroke: Stroke,
    pill_bg: Color32,
    pill_hover: Color32,
    win_btn_bg: Color32,
    win_btn_hover: Color32,
    win_btn_glyph: Color32,
    accent: Color32,
    text: Color32,
    muted: Color32,
    ok: Color32,
    warn: Color32,
    err: Color32,
    shadow: Shadow,
}

impl DexPalette {
    fn for_mode(dark: bool, glass: bool, glass_opacity: f32) -> Self {
        let op = glass_opacity.clamp(0.35, 0.95);
        if dark {
            let bg_a = if glass { (op * 235.0) as u8 } else { 248 };
            let card_a = if glass { (op * 195.0) as u8 } else { 244 };
            let dock_a = if glass { (op * 220.0) as u8 } else { 248 };
            let stroke_a = if glass { 58 } else { 28 };
            Self {
                dark: true,
                glass,
                sheen: glass,
                glass_bg: Color32::from_rgba_unmultiplied(14, 20, 36, bg_a),
                glass_card: Color32::from_rgba_unmultiplied(24, 34, 58, card_a),
                glass_stroke: Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, stroke_a)),
                dock_bg: Color32::from_rgba_unmultiplied(12, 18, 32, dock_a),
                dock_stroke: Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, stroke_a + 14)),
                pill_bg: Color32::from_rgba_unmultiplied(255, 255, 255, if glass { 22 } else { 16 }),
                pill_hover: Color32::from_rgba_unmultiplied(255, 255, 255, if glass { 40 } else { 30 }),
                win_btn_bg: Color32::from_rgba_unmultiplied(255, 255, 255, if glass { 26 } else { 18 }),
                win_btn_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 44),
                win_btn_glyph: Color32::from_rgb(220, 228, 244),
                accent: Color32::from_rgb(59, 136, 255),
                text: Color32::from_rgb(244, 247, 255),
                muted: Color32::from_rgb(158, 174, 206),
                ok: Color32::from_rgb(52, 211, 153),
                warn: Color32::from_rgb(251, 191, 36),
                err: Color32::from_rgb(248, 113, 113),
                shadow: Shadow {
                    offset: [0, 12],
                    blur: if glass { 36 } else { 26 },
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(0, 0, 0, if glass { 125 } else { 95 }),
                },
            }
        } else {
            let bg_a = if glass { (op * 230.0) as u8 } else { 250 };
            let card_a = if glass { (op * 205.0) as u8 } else { 246 };
            let dock_a = if glass { (op * 222.0) as u8 } else { 250 };
            let stroke_col = if glass {
                Color32::from_rgba_unmultiplied(255, 255, 255, 190)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 24)
            };
            Self {
                dark: false,
                glass,
                sheen: glass,
                glass_bg: Color32::from_rgba_unmultiplied(250, 252, 255, bg_a),
                glass_card: Color32::from_rgba_unmultiplied(244, 248, 255, card_a),
                glass_stroke: Stroke::new(1.0, stroke_col),
                dock_bg: Color32::from_rgba_unmultiplied(248, 251, 255, dock_a),
                dock_stroke: Stroke::new(1.0, stroke_col),
                pill_bg: Color32::from_rgba_unmultiplied(15, 23, 42, if glass { 16 } else { 13 }),
                pill_hover: Color32::from_rgba_unmultiplied(15, 23, 42, if glass { 28 } else { 24 }),
                win_btn_bg: Color32::from_rgba_unmultiplied(230, 234, 242, if glass { 190 } else { 255 }),
                win_btn_hover: Color32::from_rgb(214, 217, 224),
                win_btn_glyph: Color32::from_rgb(100, 108, 122),
                accent: Color32::from_rgb(33, 110, 245),
                text: Color32::from_rgb(15, 23, 42),
                muted: Color32::from_rgb(84, 98, 124),
                ok: Color32::from_rgb(16, 185, 129),
                warn: Color32::from_rgb(217, 119, 6),
                err: Color32::from_rgb(220, 38, 38),
                shadow: Shadow {
                    offset: [0, 10],
                    blur: if glass { 32 } else { 24 },
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(15, 23, 42, if glass { 42 } else { 28 }),
                },
            }
        }
    }
}

impl AndroidDeskApp {
    fn snapshot(&self) -> UiSnapshot {
        let st = self.backend.state.lock().unwrap();
        UiSnapshot {
            tools: st.tools.clone(),
            devices: st.devices.clone(),
            selected_serial: st.selected_serial.clone(),
            selected_device: st.selected_device().cloned(),
            apps: st.apps.clone(),
            apps_loading: st.apps_loading,
            icons_loading: st.icons_loading,
            telemetry: st.telemetry.clone(),
            media: st.media.clone(),
            notifications: st.notifications.clone(),
            call_log: st.call_log.clone(),
            contacts: st.contacts.clone(),
            sms_messages: st.sms_messages.clone(),
            phone_data_loading: st.phone_data_loading,
            sms_loading: st.sms_loading,
            windows: st.windows.clone(),
            embedded_tabs: st.embedded_tabs.clone(),
            worker_active_tab: st.active_tab_id,
            recording: st.recording,
            companion_installed: st.companion_installed,
            companion_busy: st.companion_busy,
            config: st.config.clone(),
            toast: st.toast.clone(),
            activity_log: st.activity_log.clone(),
        }
    }
}

impl eframe::App for AndroidDeskApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_pending_icons(&ctx);
        let snap = self.snapshot();
        let harbor = *self.harbor_glass.lock().unwrap();
        let look = GlassLook::new(&snap.config, harbor);
        if !self.whats_new_checked {
            self.whats_new_checked = true;
            if snap.config.last_seen_version != crate::whatsnew::VERSION {
                self.whats_new = Some(true);
                let mut cfg = snap.config.clone();
                cfg.last_seen_version = crate::whatsnew::VERSION.to_string();
                cfg.version_seen_at = crate::whatsnew::now();
                self.save_config(cfg);
            }
        }
        test_screenshot(&ctx, &mut self.overlay);
        self.apply_theme_if_needed(&ctx, snap.config.dark_mode, look.lumina);
        let pal = match look.lumina {
            Some(l) => DexPalette::lumina(snap.config.dark_mode, l),
            None => DexPalette::for_mode(snap.config.dark_mode, look.on, look.opacity),
        };

        // Sync active tab selection when a new embedded tab opens or closes
        if snap.worker_active_tab != self.last_worker_tab_id {
            self.last_worker_tab_id = snap.worker_active_tab;
            self.active_tab_id = snap.worker_active_tab;
        }
        if let Some(cur) = self.active_tab_id {
            if !snap.embedded_tabs.iter().any(|t| t.id == cur) {
                self.active_tab_id = snap.embedded_tabs.last().map(|t| t.id);
            }
        }
        self.tab_textures
            .retain(|id, _| snap.embedded_tabs.iter().any(|t| t.id == *id));

        ctx.request_repaint_after(Duration::from_secs(15));

        if let Some(tags) = self.whats_new {
            let solid = if pal.dark {
                Color32::from_rgb(18, 25, 43)
            } else {
                Color32::from_rgb(248, 250, 255)
            };
            let look = crate::whatsnew::Look {
                frame: Frame::new()
                    .fill(solid)
                    .stroke(pal.glass_stroke)
                    .corner_radius(CornerRadius::same(22))
                    .inner_margin(Margin::same(20))
                    .shadow(pal.shadow),
                text: pal.text,
                muted: pal.muted,
                card: pal.glass_card,
                border: pal.glass_stroke.color,
                accent: pal.accent,
            };
            if crate::whatsnew::show(&ctx, "Android Desk", &look, tags) {
                self.whats_new = None;
            }
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.overlay != DexOverlay::None {
            self.overlay = DexOverlay::None;
        }

        // Ctrl+Alt+Left / Right cycles connected Android devices (matching Multi-Device Manager shortcut)
        let cycle_dir = ctx.input(|i| {
            if i.modifiers.ctrl && i.modifiers.alt {
                if i.key_pressed(egui::Key::ArrowLeft) {
                    Some(-1i32)
                } else if i.key_pressed(egui::Key::ArrowRight) {
                    Some(1i32)
                } else {
                    None
                }
            } else {
                None
            }
        });
        if let Some(dir) = cycle_dir {
            if snap.devices.len() > 1 {
                let cur_idx = snap
                    .selected_serial
                    .as_deref()
                    .and_then(|s| snap.devices.iter().position(|d| d.serial == s))
                    .unwrap_or(0);
                let next_idx =
                    (cur_idx as i32 + dir).rem_euclid(snap.devices.len() as i32) as usize;
                self.backend.send(WorkerCommand::SelectDevice(Some(
                    snap.devices[next_idx].serial.clone(),
                )));
            }
        }

        // Apply any custom wallpaper image selected asynchronously from the OS file picker
        if let Ok(mut picked) = self.pending_wallpaper_pick.lock() {
            if let Some(path) = picked.take() {
                let mut cfg = snap.config.clone();
                cfg.wallpaper_image = Some(path);
                self.save_config(cfg);
            }
        }

        // Lazy-load or clear cached custom wallpaper texture
        match snap.config.wallpaper_image.as_deref() {
            Some(path) => {
                let need_load = self
                    .wallpaper_tex
                    .as_ref()
                    .is_none_or(|(cached, _)| cached != path);
                if need_load {
                    if let Ok(img) = image::open(path) {
                        // Cap max dimension to 1920px so GPU upload stays snappy
                        let img = if img.width() > 1920 || img.height() > 1920 {
                            img.thumbnail(1920, 1920)
                        } else {
                            img
                        };
                        let rgba = img.to_rgba8();
                        let (w, h) = rgba.dimensions();
                        let ci = ColorImage::from_rgba_unmultiplied(
                            [w as usize, h as usize],
                            rgba.as_raw(),
                        );
                        let tex = ctx.load_texture(
                            "dex_custom_wallpaper",
                            ci,
                            TextureOptions::LINEAR,
                        );
                        self.wallpaper_tex = Some((path.to_string(), tex));
                    }
                }
            }
            None => {
                self.wallpaper_tex = None;
            }
        }

        // Full-bleed frameless window canvas
        egui::CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                let full_rect = ui.available_rect_before_wrap();
                paint_dex_wallpaper(
                    ui.painter(),
                    full_rect,
                    pal.dark,
                    &snap.config.wallpaper_preset,
                    self.wallpaper_tex.as_ref().map(|(_, t)| t),
                    look.lumina,
                );

                // Subtle 1px frameless window border
                ui.painter().rect_stroke(
                    full_rect,
                    CornerRadius::ZERO,
                    pal.glass_stroke,
                    egui::StrokeKind::Inside,
                );

                // Interactive resize borders for frameless window
                handle_frameless_resize(&ctx, full_rect);

                // Top Header Bar (frameless chrome + circular window controls + device pill)
                let top_h = 52.0;
                let top_rect =
                    Rect::from_min_size(full_rect.min, Vec2::new(full_rect.width(), top_h));
                self.on_photo = self.wallpaper_tex.is_some();
                if self.on_photo || look.lumina.is_some() {
                    // A glass header bar keeps the title and pills readable on a photo
                    // (Lumina: the header is a near-solid bar).
                    ui.painter().rect_filled(top_rect, CornerRadius::ZERO, pal.glass_bg);
                    ui.painter().line_segment(
                        [top_rect.left_bottom(), top_rect.right_bottom()],
                        pal.glass_stroke,
                    );
                }
                self.render_frameless_header(ui, &ctx, top_rect, &snap, &pal);

                // Desktop workspace region (between header and floating bottom dock)
                let dock_reserve = 78.0;
                let work_rect = Rect::from_min_max(
                    Pos2::new(full_rect.left(), full_rect.top() + top_h),
                    Pos2::new(full_rect.right(), full_rect.bottom() - dock_reserve),
                );

                // Desktop shortcuts & ambient clock OR active Embedded Tabbed Workspace
                if self.active_tab_id.is_some() && !snap.embedded_tabs.is_empty() {
                    self.render_embedded_tab_workspace(ui, &ctx, work_rect, &snap, &pal);
                } else {
                    self.render_desktop_surface(ui, work_rect, &snap, &pal);
                }

                // Floating Overlays (App Drawer, Phone, Messages, Quick Panel, Notifications, Multi-Device, Settings)
                match self.overlay {
                    DexOverlay::None => {}
                    DexOverlay::AppDrawer => {
                        self.render_app_drawer_overlay(&ctx, work_rect, &snap, &pal);
                    }
                    DexOverlay::Recents => {
                        self.render_recents_overlay(&ctx, work_rect, &snap, &pal);
                    }
                    DexOverlay::Phone => {
                        self.render_phone_flyout(&ctx, work_rect, &snap, &pal);
                    }
                    DexOverlay::Messages => {
                        self.render_messages_flyout(&ctx, work_rect, &snap, &pal);
                    }
                    DexOverlay::QuickPanel => {
                        self.render_quick_panel_flyout(&ctx, work_rect, &snap, &pal);
                    }
                    DexOverlay::Notifications => {
                        self.render_notifications_flyout(&ctx, work_rect, &snap, &pal);
                    }
                    DexOverlay::DeviceWifi => {
                        self.render_wifi_flyout(&ctx, work_rect, &snap, &pal);
                    }
                    DexOverlay::Settings => {
                        self.render_settings_modal(&ctx, work_rect, &snap, &pal);
                    }
                }

                // Floating Detached Pill Samsung DeX Bottom Dock
                let dock_margin_x = 16.0;
                let dock_h = 56.0;
                let dock_rect = Rect::from_min_max(
                    Pos2::new(
                        full_rect.left() + dock_margin_x,
                        full_rect.bottom() - dock_h - 12.0,
                    ),
                    Pos2::new(full_rect.right() - dock_margin_x, full_rect.bottom() - 12.0),
                );
                self.render_floating_dex_dock(&ctx, dock_rect, &snap, &pal);

                // Floating Toast Banner (top-center, below header)
                if let Some(toast) = &snap.toast {
                    if toast.created_at.elapsed() < Duration::from_secs(7) {
                        render_floating_toast(&ctx, full_rect, toast, &pal);
                    }
                }
            });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.backend.shutdown();
    }
}

impl AndroidDeskApp {
    fn render_frameless_header(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let ready_dev = snap.selected_device.as_ref().filter(|d| d.state.is_ready());
        let preset = active_preset(&snap.config);
        let backend = self.backend.clone();
        let current_overlay = self.overlay;

        // Background drag region for moving / double-click maximizing the frameless window
        let drag_resp = ui.interact(rect, egui::Id::new("header_drag_bg"), Sense::click_and_drag());
        if drag_resp.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
        } else if drag_resp.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        let inner = rect.shrink2(Vec2::new(16.0, 8.0));
        let mut next_overlay: Option<DexOverlay> = None;
        let mut toggle_theme = false;
        let mut toggle_glass = false;
        let glass_on_now = self.glass_look(&snap.config).on;
        let mut new_launch_mode: Option<LaunchMode> = None;
        let mut hide_tabs = false;
        let mut close_tab_id: Option<u64> = None;
        let mut pop_out_tab: Option<(EmbeddedTabView, WindowPreset)> = None;
        let mut resize_tab: Option<(EmbeddedTabView, WindowPreset)> = None;

        let active_tab = self
            .active_tab_id
            .and_then(|id| snap.embedded_tabs.iter().find(|t| t.id == id))
            .cloned();
        let phone_asleep = snap.telemetry.screen_awake == Some(false);

        // Explicit non-overlapping left and right rects (mathematically cannot collide)
        let right_w = if active_tab.is_some() {
            580.0_f32.min(inner.width() * 0.56)
        } else {
            218.0
        };
        let right_rect = Rect::from_min_max(
            Pos2::new((inner.right() - right_w).max(inner.left()), inner.top()),
            inner.max,
        );
        let left_rect = Rect::from_min_max(
            inner.min,
            Pos2::new((right_rect.left() - 10.0).max(inner.left()), inner.bottom()),
        );

        ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.label(
                    RichText::new("Android Desk")
                        .size(14.5)
                        .strong()
                        .color(pal.text),
                );
                ui.add_space(6.0);

                let (dot_color, dev_text) = match &snap.selected_device {
                    Some(d) if d.state.is_ready() => {
                        let batt = snap
                            .telemetry
                            .battery_level
                            .map(|b| {
                                let ch = if snap.telemetry.charging { "+" } else { "" };
                                format!(" · {b}%{ch}")
                            })
                            .unwrap_or_default();
                        (
                            pal.ok,
                            format!(
                                "{} · {}{}",
                                truncate_str(&d.model, 16),
                                d.transport.label(),
                                batt
                            ),
                        )
                    }
                    Some(d) => (pal.warn, format!("{} ({})", d.model, d.state.label())),
                    None => (pal.muted, "Connect phone".to_string()),
                };

                let pill_resp = Frame::new()
                    .fill(if current_overlay == DexOverlay::DeviceWifi {
                        pal.accent
                    } else {
                        pal.pill_bg
                    })
                    .stroke(pal.glass_stroke)
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (dot_r, _) =
                                ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                            ui.painter().circle_filled(
                                dot_r.center(),
                                3.6,
                                if current_overlay == DexOverlay::DeviceWifi {
                                    Color32::WHITE
                                } else {
                                    dot_color
                                },
                            );
                            ui.label(
                                RichText::new(dev_text).size(12.0).color(
                                    if current_overlay == DexOverlay::DeviceWifi {
                                        Color32::WHITE
                                    } else {
                                        pal.text
                                    },
                                ),
                            );
                        });
                    })
                    .response
                    .interact(Sense::click());
                if pill_resp.on_hover_text("Devices & Wireless ADB").clicked() {
                    next_overlay = Some(DexOverlay::DeviceWifi);
                }

                ui.add_space(6.0);

                // Always-visible Standalone vs App Group mode switch right in the top bar
                for mode in [LaunchMode::Standalone, LaunchMode::Tabbed] {
                    let lbl = match mode {
                        LaunchMode::Standalone => "Standalone",
                        LaunchMode::Tabbed => "App Group",
                    };
                    if ui
                        .add(segment_pill(lbl, snap.config.launch_mode == mode, pal))
                        .on_hover_text(match mode {
                            LaunchMode::Standalone => "Open apps in separate OS windows",
                            LaunchMode::Tabbed => {
                                "Open apps inside Android Desk with the tablet-style App Group bar"
                            }
                        })
                        .clicked()
                    {
                        new_launch_mode = Some(mode);
                    }
                }

                ui.add_space(6.0);

                if let Some(dev) = ready_dev {
                    if snap.tools.scrcpy_supports_vd
                        && ui
                            .add(header_action_pill("Virtual Desktop", true, pal))
                            .clicked()
                    {
                        match snap.config.launch_mode {
                            LaunchMode::Standalone => {
                                backend.send(WorkerCommand::LaunchVirtualDesktop {
                                    serial: dev.serial.clone(),
                                    preset: preset.clone(),
                                });
                            }
                            LaunchMode::Tabbed => {
                                backend.send(WorkerCommand::LaunchEmbeddedTab {
                                    serial: dev.serial.clone(),
                                    package: None,
                                    title: "Virtual Desktop".to_string(),
                                    preset: preset.clone(),
                                });
                            }
                        }
                    }
                    if snap.tools.scrcpy_path.is_some()
                        && ui
                            .add(header_action_pill("Mirror", false, pal))
                            .clicked()
                    {
                        backend.send(WorkerCommand::LaunchFullMirror {
                            serial: dev.serial.clone(),
                            device_model: dev.model.clone(),
                        });
                    }
                }
            });
        });

        ui.scope_builder(egui::UiBuilder::new().max_rect(right_rect), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                if circular_window_btn(ui, WindowBtnKind::Close, pal, is_maximized)
                    .on_hover_text("Close")
                    .clicked()
                {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                if circular_window_btn(ui, WindowBtnKind::Maximize, pal, is_maximized)
                    .on_hover_text(if is_maximized { "Restore" } else { "Maximize" })
                    .clicked()
                {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                }
                if circular_window_btn(ui, WindowBtnKind::Minimize, pal, is_maximized)
                    .on_hover_text("Minimize")
                    .clicked()
                {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }

                ui.add_space(4.0);

                if circular_theme_btn(ui, pal)
                    .on_hover_text(if pal.dark {
                        "Switch to Light Frost"
                    } else {
                        "Switch to DeX Dark"
                    })
                    .clicked()
                {
                    toggle_theme = true;
                }

                if ui
                    .add(segment_pill("Glass", glass_on_now, pal))
                    .on_hover_text("Toggle Frosted Glass UI (adjust transparency in Settings)")
                    .clicked()
                {
                    toggle_glass = true;
                }

                // Compact active-app format & screen controls tucked cleanly into the top bar
                // so the Android app gets full vertical height above the Ubuntu-style bottom taskbar.
                if let Some(tab) = &active_tab {
                    ui.add_space(6.0);
                    let (sep_r, _) =
                        ui.allocate_exact_size(Vec2::new(2.0, 20.0), Sense::hover());
                    ui.painter().line_segment(
                        [
                            Pos2::new(sep_r.center().x, sep_r.top()),
                            Pos2::new(sep_r.center().x, sep_r.bottom()),
                        ],
                        pal.glass_stroke,
                    );
                    ui.add_space(4.0);

                    if ui
                        .add(segment_pill("×", false, pal))
                        .on_hover_text("Close active app")
                        .clicked()
                    {
                        close_tab_id = Some(tab.id);
                    }
                    if ui
                        .add(segment_pill("Desktop", false, pal))
                        .on_hover_text("Return to desktop (apps stay running in taskbar)")
                        .clicked()
                    {
                        hide_tabs = true;
                    }
                    if let Some(dev) = ready_dev {
                        if ui
                            .add(segment_pill(
                                if phone_asleep { "Wake" } else { "Phone Off" },
                                phone_asleep,
                                pal,
                            ))
                            .on_hover_text(if phone_asleep {
                                "Wake phone"
                            } else {
                                "Turn off physical phone OLED/LCD while Android Desk stays live"
                            })
                            .clicked()
                        {
                            if phone_asleep {
                                backend.send(WorkerCommand::WakeDevice {
                                    serial: dev.serial.clone(),
                                    keep_phone_screen_off: false,
                                });
                            } else {
                                tab.send_control(EmbeddedControl::SetDisplayPower(false));
                            }
                        }
                    }
                    // Single smart orientation toggle: show Portrait when in Landscape, and Landscape when in Portrait
                    let is_portrait = tab
                        .preset_summary
                        .split('@')
                        .next()
                        .and_then(|dims| dims.trim().split_once('x'))
                        .and_then(|(w, h)| {
                            Some(w.trim().parse::<u32>().ok()? < h.trim().parse::<u32>().ok()?)
                        })
                        .unwrap_or(false);
                    let (target_lbl, target_fmt) = if is_portrait {
                        (
                            "Landscape",
                            WindowPreset {
                                id: "desktop_hd".into(),
                                name: "Landscape HD".into(),
                                width: 1280,
                                height: 720,
                                dpi: 180,
                                builtin: true,
                            },
                        )
                    } else {
                        (
                            "Portrait",
                            WindowPreset {
                                id: "phone".into(),
                                name: "Phone Portrait".into(),
                                width: 540,
                                height: 960,
                                dpi: 220,
                                builtin: true,
                            },
                        )
                    };
                    if ui
                        .add(segment_pill(target_lbl, false, pal))
                        .on_hover_text(format!(
                            "Switch to {} ({})",
                            target_fmt.name,
                            target_fmt.summary()
                        ))
                        .clicked()
                    {
                        resize_tab = Some((tab.clone(), target_fmt));
                    }
                    if snap.tools.scrcpy_path.is_some()
                        && ui
                            .add(segment_pill("Pop Out", false, pal))
                            .on_hover_text(format!(
                                "Open {} in its own standalone OS window",
                                tab.title
                            ))
                            .clicked()
                    {
                        let current_fmt = if is_portrait {
                            WindowPreset {
                                id: "phone".into(),
                                name: "Phone Portrait".into(),
                                width: 540,
                                height: 960,
                                dpi: 220,
                                builtin: true,
                            }
                        } else {
                            preset.clone()
                        };
                        pop_out_tab = Some((tab.clone(), current_fmt));
                    }
                }
            });
        });

        if let Some(target) = next_overlay {
            self.toggle_overlay(target);
        }
        if let Some(mode) = new_launch_mode {
            let mut cfg = snap.config.clone();
            cfg.launch_mode = mode;
            self.save_config(cfg);
        }
        if toggle_theme {
            let mut cfg = snap.config.clone();
            cfg.dark_mode = !cfg.dark_mode;
            self.save_config(cfg);
        }
        if toggle_glass {
            let cfg = self.toggled_glass(&snap.config);
            self.save_config(cfg);
        }
        if let Some((tab, pop_preset)) = pop_out_tab {
            if let Some(pkg) = tab.package {
                backend.send(WorkerCommand::LaunchAppWindow {
                    serial: tab.serial,
                    package: pkg,
                    app_label: tab.title,
                    preset: pop_preset,
                });
            } else {
                backend.send(WorkerCommand::LaunchVirtualDesktop {
                    serial: tab.serial,
                    preset: pop_preset,
                });
            }
            backend.send(WorkerCommand::CloseEmbeddedTab(tab.id));
        }
        if let Some((tab, new_preset)) = resize_tab {
            backend.send(WorkerCommand::ResizeEmbeddedTab {
                id: tab.id,
                serial: tab.serial,
                package: tab.package,
                title: tab.title,
                preset: new_preset,
            });
        }
        if let Some(id) = close_tab_id {
            backend.send(WorkerCommand::CloseEmbeddedTab(id));
        }
        if hide_tabs {
            self.active_tab_id = None;
        }
    }

    fn render_floating_dex_dock(
        &mut self,
        ctx: &egui::Context,
        dock_rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        let ready_dev = snap.selected_device.as_ref().filter(|d| d.state.is_ready());
        let current_overlay = self.overlay;
        let backend = self.backend.clone();
        let icon_textures = &self.icon_textures;

        let mut toggle_target: Option<DexOverlay> = None;
        let mut focus_tab_id: Option<u64> = None;
        let mut close_tab_id: Option<u64> = None;
        let mut pop_out_tab: Option<EmbeddedTabView> = None;
        let mut launch_pinned: Option<(String, String)> = None;
        let mut go_home_desktop = false;
        let current_active_tab = self.active_tab_id;
        let preset = active_preset(&snap.config);

        // Pinned favorite apps for the centered Ubuntu-style taskbar group
        let pinned_apps: Vec<&AndroidApp> = if !snap.config.pinned_packages.is_empty() {
            snap.apps
                .iter()
                .filter(|a| snap.config.pinned_packages.contains(&a.package))
                .take(5)
                .collect()
        } else {
            let defaults = [
                "com.brave.browser",
                "com.android.chrome",
                "com.whatsapp",
                "com.google.android.youtube",
                "com.android.settings",
            ];
            defaults
                .iter()
                .filter_map(|p| snap.apps.iter().find(|a| a.package == *p))
                .take(4)
                .collect()
        };

        // Running embedded tabs that are NOT already represented in pinned_apps
        let extra_tabs: Vec<&EmbeddedTabView> = snap
            .embedded_tabs
            .iter()
            .filter(|t| {
                !t.package
                    .as_deref()
                    .is_some_and(|p| pinned_apps.iter().any(|a| a.package == p))
            })
            .collect();

        egui::Area::new(egui::Id::new("dex_floating_dock"))
            .fixed_pos(dock_rect.min)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                // Allocate the exact dock outer rect so child scopes have exact bounds
                let (outer_rect, _) = ui.allocate_exact_size(dock_rect.size(), Sense::hover());
                // Paint shadow + glass pill background
                ui.painter().add(pal.shadow.as_shape(outer_rect, CornerRadius::same(22)));
                ui.painter()
                    .rect_filled(outer_rect, CornerRadius::same(22), pal.dock_bg);
                ui.painter().rect_stroke(
                    outer_rect,
                    CornerRadius::same(22),
                    pal.dock_stroke,
                    egui::StrokeKind::Inside,
                );
                if pal.glass {
                    ui.painter().line_segment(
                        [
                            Pos2::new(outer_rect.left() + 20.0, outer_rect.top() + 1.0),
                            Pos2::new(outer_rect.right() - 20.0, outer_rect.top() + 1.0),
                        ],
                        Stroke::new(
                            1.0,
                            Color32::from_rgba_unmultiplied(255, 255, 255, if pal.dark { 75 } else { 210 }),
                        ),
                    );
                }

                let inner = outer_rect.shrink2(Vec2::new(12.0, 6.0));
                let left_w = 172.0_f32.min(inner.width() * 0.25);
                let right_w = 398.0_f32.min(inner.width() * 0.42);
                let left_rect = Rect::from_min_max(
                    inner.min,
                    Pos2::new(inner.left() + left_w, inner.bottom()),
                );
                let right_rect = Rect::from_min_max(
                    Pos2::new((inner.right() - right_w).max(left_rect.right() + 8.0), inner.top()),
                    inner.max,
                );
                let center_zone = Rect::from_min_max(
                    Pos2::new(left_rect.right() + 8.0, inner.top()),
                    Pos2::new((right_rect.left() - 8.0).max(left_rect.right() + 8.0), inner.bottom()),
                );

                // 1. LEFT ZONE (Ubuntu style): App Launcher Grid + Back / Home / Recents
                ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect), |ui| {
                    ui.set_clip_rect(left_rect);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let drawer_open = current_overlay == DexOverlay::AppDrawer;
                        let (btn_rect, btn_resp) =
                            ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                        let bg = if drawer_open {
                            pal.accent
                        } else if btn_resp.hovered() {
                            pal.pill_hover
                        } else {
                            pal.pill_bg
                        };
                        ui.painter()
                            .rect_filled(btn_rect, CornerRadius::same(12), bg);
                        let dot_color = if drawer_open { Color32::WHITE } else { pal.accent };
                        let c = btn_rect.center();
                        for gx in -1..=1 {
                            for gy in -1..=1 {
                                ui.painter().circle_filled(
                                    Pos2::new(c.x + gx as f32 * 6.4, c.y + gy as f32 * 6.4),
                                    2.0,
                                    dot_color,
                                );
                            }
                        }
                        if btn_resp.on_hover_text("App Drawer").clicked() {
                            toggle_target = Some(DexOverlay::AppDrawer);
                        }

                        ui.add_space(4.0);

                        ui.add_enabled_ui(ready_dev.is_some() || current_active_tab.is_some(), |ui| {
                            let active_tab_ref = current_active_tab
                                .and_then(|id| snap.embedded_tabs.iter().find(|t| t.id == id));
                            for (kind, tip, action) in [
                                (NavGlyph::Back, "Back", DeviceKeyAction::Back),
                                (NavGlyph::Home, "Home (DeX Desktop)", DeviceKeyAction::Home),
                                (NavGlyph::Recents, "Recents Overview", DeviceKeyAction::Recents),
                            ] {
                                if dock_nav_btn(ui, kind, pal).on_hover_text(tip).clicked() {
                                    match kind {
                                        NavGlyph::Back => {
                                            if let Some(tab) = active_tab_ref {
                                                tab.send_control(EmbeddedControl::BackOrScreenOn);
                                            } else if let Some(d) = ready_dev {
                                                backend.send(WorkerCommand::SendKey {
                                                    serial: d.serial.clone(),
                                                    action,
                                                });
                                            }
                                        }
                                        NavGlyph::Home => {
                                            if current_active_tab.is_some()
                                                || current_overlay != DexOverlay::None
                                            {
                                                go_home_desktop = true;
                                            } else if let Some(d) = ready_dev {
                                                backend.send(WorkerCommand::SendKey {
                                                    serial: d.serial.clone(),
                                                    action,
                                                });
                                            }
                                        }
                                        NavGlyph::Recents => {
                                            toggle_target = Some(DexOverlay::Recents);
                                        }
                                    }
                                }
                            }
                        });
                    });
                });

                // 2. CENTER ZONE (Ubuntu Dash-to-Panel style): Centered Pinned + Running App Icons
                let icon_sz = 34.0_f32;
                let icon_gap = 8.0_f32;
                let has_right_group = !extra_tabs.is_empty() || !snap.windows.is_empty();
                let show_div = !pinned_apps.is_empty() && has_right_group;
                let total_slots =
                    pinned_apps.len() + extra_tabs.len() + snap.windows.len() + 1; // +1 for '+' button
                let group_w = (total_slots as f32 * icon_sz
                    + total_slots.saturating_sub(1) as f32 * icon_gap
                    + if show_div { 14.0 } else { 0.0 })
                    .min(center_zone.width());
                let center_rect = Rect::from_center_size(
                    Pos2::new(
                        inner.center().x.clamp(
                            center_zone.left() + group_w * 0.5,
                            (center_zone.right() - group_w * 0.5).max(center_zone.left() + group_w * 0.5),
                        ),
                        center_zone.center().y,
                    ),
                    Vec2::new(group_w, center_zone.height()),
                );

                ui.scope_builder(egui::UiBuilder::new().max_rect(center_rect), |ui| {
                    ui.set_clip_rect(center_zone);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = icon_gap;

                        // Pinned favorites (stay in place like Ubuntu pinned taskbar apps)
                        for app in &pinned_apps {
                            let existing_tab = snap
                                .embedded_tabs
                                .iter()
                                .find(|t| t.package.as_deref() == Some(app.package.as_str()));
                            let is_active = existing_tab
                                .is_some_and(|t| current_active_tab == Some(t.id));
                            let notif_count = snap
                                .notifications
                                .iter()
                                .filter(|n| n.package == app.package)
                                .count();

                            let resp = app_group_icon_slot(
                                icon_textures,
                                ui,
                                &app.package,
                                &app.label,
                                icon_sz,
                                is_active,
                                existing_tab.is_some(),
                                notif_count,
                                pal,
                            )
                            .on_hover_text(if existing_tab.is_some() {
                                format!("{} (Running · Right-click or middle-click to close)", app.label)
                            } else {
                                format!("Open {}", app.label)
                            });

                            if resp.clicked() {
                                if let Some(t) = existing_tab {
                                    focus_tab_id = Some(t.id);
                                } else {
                                    launch_pinned = Some((app.package.clone(), app.label.clone()));
                                }
                            }
                            if resp.middle_clicked() {
                                if let Some(t) = existing_tab {
                                    close_tab_id = Some(t.id);
                                }
                            }
                            if let Some(t) = existing_tab {
                                resp.context_menu(|ui| {
                                    if ui.button("Close App").clicked() {
                                        close_tab_id = Some(t.id);
                                        ui.close();
                                    }
                                    if t.package.is_some() && ui.button("Pop Out to Window").clicked() {
                                        pop_out_tab = Some(t.clone());
                                        ui.close();
                                    }
                                });
                            }
                        }

                        if show_div {
                            let (div_r, _) =
                                ui.allocate_exact_size(Vec2::new(6.0, 22.0), Sense::hover());
                            ui.painter().line_segment(
                                [
                                    Pos2::new(div_r.center().x, div_r.top() + 2.0),
                                    Pos2::new(div_r.center().x, div_r.bottom() - 2.0),
                                ],
                                pal.glass_stroke,
                            );
                        }

                        // Running open apps (embedded App Group tabs)
                        for tab in &extra_tabs {
                            let is_active = current_active_tab == Some(tab.id);
                            let pkg = tab.package.as_deref().unwrap_or("desktop");
                            let notif_count = snap
                                .notifications
                                .iter()
                                .filter(|n| n.package == pkg)
                                .count();

                            let resp = app_group_icon_slot(
                                icon_textures,
                                ui,
                                pkg,
                                &tab.title,
                                icon_sz,
                                is_active,
                                true,
                                notif_count,
                                pal,
                            )
                            .on_hover_text(format!("{} (Right-click or middle-click to close)", tab.title));

                            if resp.clicked() {
                                focus_tab_id = Some(tab.id);
                            }
                            if resp.middle_clicked() {
                                close_tab_id = Some(tab.id);
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Close App").clicked() {
                                    close_tab_id = Some(tab.id);
                                    ui.close();
                                }
                                if tab.package.is_some() && ui.button("Pop Out to Window").clicked() {
                                    pop_out_tab = Some((*tab).clone());
                                    ui.close();
                                }
                            });
                        }

                        // Running standalone OS windows
                        for win in &snap.windows {
                            let short_name = win.title.trim_start_matches("Android Desk · ");
                            let pkg = match &win.mode {
                                WindowMode::AppWindow { package, .. } => package.as_str(),
                                _ => "desktop",
                            };
                            let resp = app_group_icon_slot(
                                icon_textures,
                                ui,
                                pkg,
                                short_name,
                                icon_sz,
                                false,
                                true,
                                0,
                                pal,
                            )
                            .on_hover_text(format!("{short_name} (Standalone window · Right-click to close)"));

                            if resp.middle_clicked() {
                                backend.send(WorkerCommand::StopWindow(win.id));
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Close Window").clicked() {
                                    backend.send(WorkerCommand::StopWindow(win.id));
                                    ui.close();
                                }
                            });
                        }

                        // '+' button to open App Drawer
                        let (plus_r, plus_resp) =
                            ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                        let pbg = if plus_resp.hovered() {
                            pal.pill_hover
                        } else {
                            pal.pill_bg
                        };
                        ui.painter()
                            .rect_filled(plus_r, CornerRadius::same(10), pbg);
                        ui.painter().text(
                            plus_r.center(),
                            egui::Align2::CENTER_CENTER,
                            "+",
                            egui::FontId::proportional(17.0),
                            pal.text,
                        );
                        if plus_resp.on_hover_text("Open another app").clicked() {
                            toggle_target = Some(DexOverlay::AppDrawer);
                        }
                    });
                });

                // 3. RIGHT ZONE (Ubuntu System Tray style): Comms + Quick + Battery Pill + Bell + Clock
                ui.scope_builder(egui::UiBuilder::new().max_rect(right_rect), |ui| {
                    ui.set_clip_rect(right_rect);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        // Fixed-size painted Clock & Date so right_to_left stays flush to the right edge
                        let now = jiff::ZonedDateTime::now();
                        let time_str = now.strftime("%I:%M %p").to_string();
                        let date_str = now.strftime("%d/%m/%Y").to_string();
                        let (clk_rect, _) =
                            ui.allocate_exact_size(Vec2::new(72.0, 32.0), Sense::hover());
                        ui.painter().text(
                            Pos2::new(clk_rect.center().x, clk_rect.top() + 9.0),
                            egui::Align2::CENTER_CENTER,
                            time_str,
                            egui::FontId::proportional(11.5),
                            pal.text,
                        );
                        ui.painter().text(
                            Pos2::new(clk_rect.center().x, clk_rect.bottom() - 7.5),
                            egui::Align2::CENTER_CENTER,
                            date_str,
                            egui::FontId::proportional(9.5),
                            pal.muted,
                        );

                        let badge = if snap.notifications.is_empty() {
                            None
                        } else {
                            Some(snap.notifications.len())
                        };
                        if dock_tray_icon_btn(
                            ui,
                            TrayGlyph::Bell,
                            current_overlay == DexOverlay::Notifications,
                            badge,
                            pal,
                        )
                        .on_hover_text("Notifications")
                        .clicked()
                        {
                            toggle_target = Some(DexOverlay::Notifications);
                        }

                        // Compact Ubuntu-style green battery % pill (fixed height so it never stretches)
                        if let Some(batt) = snap.telemetry.battery_level {
                            let batt_bg = if batt <= 20 {
                                pal.err
                            } else {
                                Color32::from_rgb(34, 168, 72)
                            };
                            let (batt_r, batt_resp) =
                                ui.allocate_exact_size(Vec2::new(34.0, 22.0), Sense::hover());
                            ui.painter()
                                .rect_filled(batt_r, CornerRadius::same(7), batt_bg);
                            ui.painter().text(
                                batt_r.center(),
                                egui::Align2::CENTER_CENTER,
                                format!("{batt}%"),
                                egui::FontId::proportional(10.5),
                                Color32::WHITE,
                            );
                            let _ = batt_resp.on_hover_text(format!("Phone battery: {batt}%"));
                        }

                        if dock_tray_icon_btn(
                            ui,
                            TrayGlyph::Gear,
                            current_overlay == DexOverlay::Settings,
                            None,
                            pal,
                        )
                        .on_hover_text("Settings")
                        .clicked()
                        {
                            toggle_target = Some(DexOverlay::Settings);
                        }

                        if dock_tray_icon_btn(
                            ui,
                            TrayGlyph::Sliders,
                            current_overlay == DexOverlay::QuickPanel,
                            None,
                            pal,
                        )
                        .on_hover_text("Quick Settings & Media")
                        .clicked()
                        {
                            toggle_target = Some(DexOverlay::QuickPanel);
                        }

                        if dock_tray_icon_btn(
                            ui,
                            TrayGlyph::Wifi,
                            current_overlay == DexOverlay::DeviceWifi,
                            None,
                            pal,
                        )
                        .on_hover_text("Multi-Device Manager & Wireless ADB")
                        .clicked()
                        {
                            toggle_target = Some(DexOverlay::DeviceWifi);
                        }

                        if dock_tray_icon_btn(
                            ui,
                            TrayGlyph::Sms,
                            current_overlay == DexOverlay::Messages,
                            None,
                            pal,
                        )
                        .on_hover_text("Messages (SMS)")
                        .clicked()
                        {
                            toggle_target = Some(DexOverlay::Messages);
                            if current_overlay != DexOverlay::Messages {
                                if let Some(d) = ready_dev {
                                    backend.send(WorkerCommand::RefreshSms(d.serial.clone()));
                                }
                            }
                        }

                        if dock_tray_icon_btn(
                            ui,
                            TrayGlyph::Phone,
                            current_overlay == DexOverlay::Phone,
                            None,
                            pal,
                        )
                        .on_hover_text("Phone, Calls & Contacts")
                        .clicked()
                        {
                            toggle_target = Some(DexOverlay::Phone);
                            if current_overlay != DexOverlay::Phone {
                                if let Some(d) = ready_dev {
                                    backend.send(WorkerCommand::RefreshPhoneData(d.serial.clone()));
                                }
                            }
                        }
                    });
                });
            });

        if let Some((pkg, label)) = launch_pinned {
            if let Some(d) = ready_dev {
                backend.send(WorkerCommand::LaunchEmbeddedTab {
                    serial: d.serial.clone(),
                    package: Some(pkg),
                    title: label,
                    preset: preset.clone(),
                });
                self.overlay = DexOverlay::None;
            }
        }
        if let Some(id) = close_tab_id {
            backend.send(WorkerCommand::CloseEmbeddedTab(id));
        }
        if let Some(tab) = pop_out_tab {
            if let Some(pkg) = &tab.package {
                backend.send(WorkerCommand::LaunchAppWindow {
                    serial: tab.serial.clone(),
                    package: pkg.clone(),
                    app_label: tab.title.clone(),
                    preset,
                });
                backend.send(WorkerCommand::CloseEmbeddedTab(tab.id));
            }
        }
        if go_home_desktop {
            self.active_tab_id = None;
            self.overlay = DexOverlay::None;
        } else if let Some(tab_id) = focus_tab_id {
            self.active_tab_id = Some(tab_id);
            self.overlay = DexOverlay::None;
        }
        if let Some(target) = toggle_target {
            self.toggle_overlay(target);
        }
    }

    fn render_embedded_tab_workspace(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        // Full-height stage: App Group icons now live centered in the Ubuntu-style lower taskbar
        // and format/screen controls live cleanly in the top header bar!
        let stage_rect = rect.shrink2(Vec2::new(14.0, 4.0));

        let active_tab = self
            .active_tab_id
            .and_then(|id| snap.embedded_tabs.iter().find(|t| t.id == id))
            .or_else(|| snap.embedded_tabs.last())
            .cloned();

        let backend = self.backend.clone();

        // Active Embedded Android Display Stage
        let Some(tab) = active_tab else {
            return;
        };

        // Upload newest decoded H.264 frame to GPU texture if sequence changed
        let latest_dims = if let Ok(guard) = tab.frame.lock() {
            if let Some(frame) = guard.as_ref() {
                let need_upload = self
                    .tab_textures
                    .get(&tab.id)
                    .is_none_or(|(seq, _)| *seq != frame.seq);
                if need_upload {
                    let img = ColorImage::from_rgba_unmultiplied(
                        [frame.width, frame.height],
                        &frame.rgba,
                    );
                    if let Some((seq_slot, tex)) = self.tab_textures.get_mut(&tab.id) {
                        tex.set(img, TextureOptions::LINEAR);
                        *seq_slot = frame.seq;
                    } else {
                        let tex = ctx.load_texture(
                            format!("tab_video:{}", tab.id),
                            img,
                            TextureOptions::LINEAR,
                        );
                        self.tab_textures.insert(tab.id, (frame.seq, tex));
                    }
                }
                Some((frame.width as u32, frame.height as u32))
            } else {
                None
            }
        } else {
            None
        };

        let status = tab
            .status
            .lock()
            .map(|s| s.clone())
            .unwrap_or(TabStatus::Connecting);
        let is_companion_tab = tab.serial.starts_with("companion:");
        let device_ready = is_companion_tab
            || snap
                .selected_device
                .as_ref()
                .is_some_and(|d| d.state.is_ready());
        let stream_dead =
            !device_ready || matches!(status, TabStatus::Closed | TabStatus::Error(_));

        ui.scope_builder(egui::UiBuilder::new().max_rect(stage_rect), |ui| {
            let avail = stage_rect.shrink(6.0);
            ui.scope_builder(egui::UiBuilder::new().max_rect(avail), |ui| {
                let Some((vid_w, vid_h)) = latest_dims else {
                    let cr = CornerRadius::same(18);
                    ui.painter().add(pal.shadow.as_shape(stage_rect, cr));
                    ui.painter().rect_filled(stage_rect, cr, pal.glass_bg);
                    ui.painter().rect_stroke(
                        stage_rect,
                        cr,
                        pal.glass_stroke,
                        egui::StrokeKind::Inside,
                    );
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(avail.height() * 0.30);
                            if !device_ready {
                                ui.label(
                                    RichText::new("Phone is turned off or disconnected")
                                        .size(16.0)
                                        .strong()
                                        .color(pal.text),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("Power on or reconnect your phone via USB or Wi-Fi.")
                                        .size(12.5)
                                        .color(pal.muted),
                                );
                                ui.add_space(12.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(header_action_pill("Scan / Reconnect", true, pal))
                                        .clicked()
                                    {
                                        backend.send(WorkerCommand::RefreshDevices);
                                    }
                                    if ui
                                        .add(header_action_pill("Close App", false, pal))
                                        .clicked()
                                    {
                                        backend.send(WorkerCommand::CloseEmbeddedTab(tab.id));
                                    }
                                });
                            } else {
                                match &status {
                                    TabStatus::Connecting | TabStatus::Streaming { .. } => {
                                        ui.spinner();
                                        ui.add_space(10.0);
                                        ui.label(
                                            RichText::new(format!(
                                                "Starting {} ({})...",
                                                tab.title, tab.preset_summary
                                            ))
                                            .size(14.5)
                                            .color(pal.text),
                                        );
                                    }
                                    TabStatus::Error(err) => {
                                        ui.label(
                                            RichText::new(format!("Stream error: {err}"))
                                                .size(14.0)
                                                .color(pal.err),
                                        );
                                        ui.add_space(10.0);
                                        if ui
                                            .add(header_action_pill("Reconnect", true, pal))
                                            .clicked()
                                        {
                                            backend.send(WorkerCommand::RefreshDevices);
                                        }
                                    }
                                    TabStatus::Closed => {
                                        ui.label(
                                            RichText::new("App display closed.")
                                                .size(14.0)
                                                .color(pal.muted),
                                        );
                                        ui.add_space(10.0);
                                        if ui
                                            .add(header_action_pill("Close Tab", false, pal))
                                            .clicked()
                                        {
                                            backend.send(WorkerCommand::CloseEmbeddedTab(tab.id));
                                        }
                                    }
                                }
                            }
                        });
                    });
                    return;
                };

                if let Some((_, tex)) = self.tab_textures.get(&tab.id) {
                    let aspect = vid_w as f32 / (vid_h.max(1) as f32);
                    let mut draw_w = avail.width();
                    let mut draw_h = draw_w / aspect;
                    if draw_h > avail.height() {
                        draw_h = avail.height();
                        draw_w = draw_h * aspect;
                    }
                    let vid_rect =
                        Rect::from_center_size(avail.center(), Vec2::new(draw_w, draw_h));
                    // Sleek device-fitted bezel around the actual app aspect ratio (no giant black sidebars!)
                    let bezel = vid_rect.expand(6.0);
                    let cr = CornerRadius::same(16);
                    ui.painter().add(pal.shadow.as_shape(bezel, cr));
                    ui.painter().rect_filled(
                        bezel,
                        cr,
                        Color32::from_rgb(12, 16, 26),
                    );
                    ui.painter()
                        .rect_stroke(bezel, cr, pal.glass_stroke, egui::StrokeKind::Inside);

                    ui.painter().image(
                        tex.id(),
                        vid_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );

                    // Interactive mouse + touch + scroll + keyboard input when no foreground modal is covering
                    // and the device stream is alive (Android Desk stays active even with phone screen off).
                    if self.overlay == DexOverlay::None && !stream_dead {
                        let resp = ui.interact(
                            vid_rect,
                            egui::Id::new(("tab_canvas", tab.id)),
                            Sense::click_and_drag(),
                        );

                        let map_pt = |p: Pos2| -> (i32, i32) {
                            let nx = ((p.x - vid_rect.left()) / vid_rect.width()).clamp(0.0, 1.0);
                            let ny = ((p.y - vid_rect.top()) / vid_rect.height()).clamp(0.0, 1.0);
                            (
                                (nx * vid_w as f32) as i32,
                                (ny * vid_h as f32) as i32,
                            )
                        };

                        if resp.secondary_clicked() {
                            tab.send_control(EmbeddedControl::BackOrScreenOn);
                        }

                        let (pressed, down, released, pos, scroll_delta) = ctx.input(|i| {
                            (
                                i.pointer.primary_pressed(),
                                i.pointer.primary_down(),
                                i.pointer.primary_released(),
                                i.pointer.interact_pos(),
                                i.smooth_scroll_delta,
                            )
                        });

                        if let Some(p) = pos {
                            if pressed && vid_rect.contains(p) {
                                self.pointer_down_tab = Some(tab.id);
                                let (ax, ay) = map_pt(p);
                                tab.send_control(EmbeddedControl::Touch {
                                    action: 0,
                                    x: ax,
                                    y: ay,
                                    width: vid_w as u16,
                                    height: vid_h as u16,
                                });
                            } else if down && self.pointer_down_tab == Some(tab.id) {
                                let (ax, ay) = map_pt(p);
                                tab.send_control(EmbeddedControl::Touch {
                                    action: 2,
                                    x: ax,
                                    y: ay,
                                    width: vid_w as u16,
                                    height: vid_h as u16,
                                });
                            } else if released && self.pointer_down_tab == Some(tab.id) {
                                self.pointer_down_tab = None;
                                let (ax, ay) = map_pt(p);
                                tab.send_control(EmbeddedControl::Touch {
                                    action: 1,
                                    x: ax,
                                    y: ay,
                                    width: vid_w as u16,
                                    height: vid_h as u16,
                                });
                            }

                            if vid_rect.contains(p)
                                && (scroll_delta.x.abs() > 0.5 || scroll_delta.y.abs() > 0.5)
                            {
                                let (ax, ay) = map_pt(p);
                                let hs =
                                    ((scroll_delta.x / 120.0).clamp(-1.0, 1.0) * 16384.0) as i16;
                                let vs =
                                    ((scroll_delta.y / 120.0).clamp(-1.0, 1.0) * 16384.0) as i16;
                                tab.send_control(EmbeddedControl::Scroll {
                                    x: ax,
                                    y: ay,
                                    width: vid_w as u16,
                                    height: vid_h as u16,
                                    hscroll: hs,
                                    vscroll: vs,
                                });
                            }
                        } else if released && self.pointer_down_tab == Some(tab.id) {
                            self.pointer_down_tab = None;
                        }

                        ctx.input(|i| {
                            for ev in &i.events {
                                match ev {
                                    egui::Event::Text(text) if !text.is_empty() => {
                                        tab.send_control(EmbeddedControl::Text(text.clone()));
                                    }
                                    egui::Event::Key {
                                        key,
                                        pressed: true,
                                        modifiers,
                                        ..
                                    } if !modifiers.ctrl && !modifiers.command => {
                                        let kc = match key {
                                            egui::Key::Backspace => Some(67),
                                            egui::Key::Enter => Some(66),
                                            egui::Key::Tab => Some(61),
                                            egui::Key::ArrowUp => Some(19),
                                            egui::Key::ArrowDown => Some(20),
                                            egui::Key::ArrowLeft => Some(21),
                                            egui::Key::ArrowRight => Some(22),
                                            egui::Key::Delete => Some(112),
                                            _ => None,
                                        };
                                        if let Some(keycode) = kc {
                                            tab.send_control(EmbeddedControl::Keycode { keycode });
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        });
                    }

                    // Overlay card only when USB/Wi-Fi actually disconnects or stream stops.
                    // (When the phone screen simply turns off, the background keep-alive automatically
                    // wakes Android and darkens only the physical phone panel so Desk keeps running!)
                    if self.overlay == DexOverlay::None && stream_dead {
                        ui.painter().rect_filled(
                            vid_rect,
                            CornerRadius::same(12),
                            Color32::from_rgba_unmultiplied(10, 14, 24, 190),
                        );
                        let card_w = 390.0_f32.min(vid_rect.width() - 24.0).max(240.0);
                        let card_h = 148.0_f32;
                        let card_rect =
                            Rect::from_center_size(vid_rect.center(), Vec2::new(card_w, card_h));
                        let ccr = CornerRadius::same(18);
                        ui.painter().add(pal.shadow.as_shape(card_rect, ccr));
                        ui.painter().rect_filled(card_rect, ccr, pal.glass_bg);
                        ui.painter().rect_stroke(
                            card_rect,
                            ccr,
                            pal.glass_stroke,
                            egui::StrokeKind::Inside,
                        );
                        let inner_c = card_rect.shrink(16.0);
                        ui.scope_builder(egui::UiBuilder::new().max_rect(inner_c), |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new("Phone disconnected or powered off")
                                        .size(15.0)
                                        .strong()
                                        .color(pal.text),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(
                                        "Turn on or reconnect your phone via USB or Wi-Fi.",
                                    )
                                    .size(12.0)
                                    .color(pal.muted),
                                );
                                ui.add_space(14.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(header_action_pill("Scan / Reconnect", true, pal))
                                        .clicked()
                                    {
                                        backend.send(WorkerCommand::RefreshDevices);
                                    }
                                    if ui
                                        .add(header_action_pill("Close App", false, pal))
                                        .clicked()
                                    {
                                        backend.send(WorkerCommand::CloseEmbeddedTab(tab.id));
                                    }
                                });
                            });
                        });
                    }
                }
            });
        });
    }

    fn render_desktop_surface(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        let preset = active_preset(&snap.config);

        // Ambient One UI 7 minimal desktop clock + Media Card + Quick Search Widgets (right side)
        if self.overlay == DexOverlay::None {
            let now = jiff::ZonedDateTime::now();
            let col_w = 356.0_f32.min((rect.width() * 0.42).max(260.0));
            let col_x = rect.right() - col_w - 24.0;
            let clock_rect = Rect::from_min_size(
                Pos2::new(col_x, rect.top() + 20.0),
                Vec2::new(col_w, 92.0),
            );
            if self.on_photo {
                // On a photo the clock sits on a glass card like the widgets below it.
                let p = ui.painter();
                let time = p.layout_no_wrap(
                    now.strftime("%H:%M").to_string(),
                    egui::FontId::proportional(52.0),
                    pal.text,
                );
                let date = p.layout_no_wrap(
                    now.strftime("%A, %B %d").to_string(),
                    egui::FontId::proportional(14.0),
                    pal.muted,
                );
                let pad = Vec2::new(18.0, 10.0);
                let w = time.size().x.max(date.size().x) + pad.x * 2.0;
                let h = time.size().y + date.size().y + 2.0 + pad.y * 2.0;
                let card = Rect::from_min_size(
                    Pos2::new(clock_rect.right() - w, clock_rect.top() - 6.0),
                    Vec2::new(w, h),
                );
                paint_glass_chip(p, card, 18, pal);
                let right = card.right() - pad.x;
                p.galley(
                    Pos2::new(right - time.size().x, card.top() + pad.y),
                    time.clone(),
                    pal.text,
                );
                p.galley(
                    Pos2::new(right - date.size().x, card.top() + pad.y + time.size().y + 2.0),
                    date,
                    pal.muted,
                );
            } else {
                ui.scope_builder(egui::UiBuilder::new().max_rect(clock_rect), |ui| {
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        ui.label(
                            RichText::new(now.strftime("%H:%M").to_string())
                                .size(52.0)
                                .strong()
                                .color(pal.text),
                        );
                        ui.label(
                            RichText::new(now.strftime("%A, %B %d").to_string())
                                .size(14.0)
                                .color(pal.muted),
                        );
                    });
                });
            }

            if snap.config.show_desktop_widgets {
                let ready_dev = snap.selected_device.as_ref().filter(|d| d.state.is_ready());
                let widgets_rect = Rect::from_min_max(
                    Pos2::new(col_x, clock_rect.bottom() + 14.0),
                    Pos2::new(rect.right() - 24.0, rect.bottom() - 16.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(widgets_rect), |ui| {
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        // 1. Sleek Floating Desktop Media Player Card (Screenshot 2 style)
                        let media_bg = Color32::from_rgba_unmultiplied(15, 18, 28, 236);
                        Frame::new()
                            .fill(media_bg)
                            .stroke(Stroke::new(
                                1.0,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 28),
                            ))
                            .corner_radius(CornerRadius::same(22))
                            .shadow(pal.shadow)
                            .inner_margin(Margin::same(14))
                            .show(ui, |ui| {
                                ui.set_width((col_w - 28.0).max(220.0));
                                ui.horizontal(|ui| {
                                    // Rounded app/album square art
                                    let art_pkg = if snap.media.package.is_empty() {
                                        "com.spotify.music"
                                    } else {
                                        snap.media.package.as_str()
                                    };
                                    let art_lbl = if snap.media.title.is_empty() {
                                        "Media"
                                    } else {
                                        snap.media.title.as_str()
                                    };
                                    self.draw_app_icon(ui, art_pkg, art_lbl, 76.0, 16);
                                    ui.add_space(12.0);
                                    ui.vertical(|ui| {
                                        let title = if snap.media.title.is_empty() {
                                            "No Media Playing"
                                        } else {
                                            snap.media.title.as_str()
                                        };
                                        ui.label(
                                            RichText::new(truncate_str(title, 26))
                                                .size(14.5)
                                                .strong()
                                                .color(Color32::WHITE),
                                        );
                                        let sub = if !snap.media.artist.is_empty() {
                                            snap.media.artist.as_str()
                                        } else if !snap.media.package.is_empty() {
                                            snap.media.package.as_str()
                                        } else {
                                            "Play music or video on phone"
                                        };
                                        ui.label(
                                            RichText::new(truncate_str(sub, 30))
                                                .size(11.5)
                                                .color(Color32::from_rgb(176, 184, 204)),
                                        );
                                        ui.add_space(8.0);
                                        ui.add_enabled_ui(ready_dev.is_some(), |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 12.0;
                                                if media_ctrl_btn(ui, MediaGlyph::Prev, false)
                                                    .on_hover_text("Previous")
                                                    .clicked()
                                                {
                                                    if let Some(d) = ready_dev {
                                                        self.backend.send(WorkerCommand::SendKey {
                                                            serial: d.serial.clone(),
                                                            action: DeviceKeyAction::MediaPrev,
                                                        });
                                                    }
                                                }
                                                let play_glyph = if snap.media.playing {
                                                    MediaGlyph::Pause
                                                } else {
                                                    MediaGlyph::Play
                                                };
                                                if media_ctrl_btn(ui, play_glyph, true)
                                                    .on_hover_text("Play / Pause")
                                                    .clicked()
                                                {
                                                    if let Some(d) = ready_dev {
                                                        self.backend.send(WorkerCommand::SendKey {
                                                            serial: d.serial.clone(),
                                                            action: DeviceKeyAction::MediaPlayPause,
                                                        });
                                                    }
                                                }
                                                if media_ctrl_btn(ui, MediaGlyph::Next, false)
                                                    .on_hover_text("Next")
                                                    .clicked()
                                                {
                                                    if let Some(d) = ready_dev {
                                                        self.backend.send(WorkerCommand::SendKey {
                                                            serial: d.serial.clone(),
                                                            action: DeviceKeyAction::MediaNext,
                                                        });
                                                    }
                                                }
                                            });
                                        });
                                    });
                                });
                            });

                        ui.add_space(12.0);

                        // 2. Authentic Google Search pill (Material You / Pixel style, explicit LTR!)
                        let g_pill_bg = if pal.dark {
                            Color32::from_rgba_unmultiplied(32, 33, 36, 242)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 248)
                        };
                        let g_pill_stroke = if pal.dark {
                            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 28))
                        } else {
                            Stroke::new(1.0, Color32::from_rgba_unmultiplied(60, 64, 67, 32))
                        };
                        let g_text_col = if pal.dark {
                            Color32::from_rgb(232, 234, 237)
                        } else {
                            Color32::from_rgb(32, 33, 36)
                        };
                        let g_hint_col = if pal.dark {
                            Color32::from_rgb(154, 160, 166)
                        } else {
                            Color32::from_rgb(95, 99, 104)
                        };

                        let icon_textures = &self.icon_textures;
                        Frame::new()
                            .fill(g_pill_bg)
                            .stroke(g_pill_stroke)
                            .shadow(Shadow {
                                offset: [0, 4],
                                blur: 14,
                                spread: 0,
                                color: Color32::from_rgba_unmultiplied(0, 0, 0, if pal.dark { 75 } else { 24 }),
                            })
                            .corner_radius(CornerRadius::same(24))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                let inner_w = (col_w - 24.0).max(220.0);
                                ui.allocate_ui_with_layout(
                                    Vec2::new(inner_w, 28.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;

                                    // Left: Authentic 4-color Google 'G' (real app icon if cached, else vector 4-color G)
                                    let (gr, _) =
                                        ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                                    if let Some(tex) =
                                        icon_textures.get("com.google.android.googlequicksearchbox")
                                    {
                                        ui.painter().image(
                                            tex.id(),
                                            gr,
                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                    } else {
                                        paint_google_g_logo(ui.painter(), gr.center(), 9.5);
                                    }

                                    // Middle: High-contrast Google Search text input
                                    let input_w = (col_w - 118.0).max(110.0);
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.google_query)
                                            .frame(Frame::NONE)
                                            .text_color(g_text_col)
                                            .desired_width(input_w)
                                            .hint_text(
                                                RichText::new("Search Google")
                                                    .size(13.5)
                                                    .color(g_hint_col),
                                            ),
                                    );
                                    let submit = resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    let mut trigger_search = submit;

                                    // Right: Google 4-color Mic icon + crisp Search magnifying glass button
                                    let (mic_r, mic_resp) =
                                        ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                                    let mc = mic_r.center();
                                    // Mic capsule (Google Blue)
                                    ui.painter().rect_filled(
                                        Rect::from_center_size(
                                            Pos2::new(mc.x, mc.y - 2.5),
                                            Vec2::new(5.2, 8.8),
                                        ),
                                        CornerRadius::same(3),
                                        Color32::from_rgb(66, 133, 244),
                                    );
                                    // Mic cradle (Google Yellow/Red) & stem (Google Green)
                                    ui.painter().line_segment(
                                        [
                                            Pos2::new(mc.x - 4.5, mc.y + 1.5),
                                            Pos2::new(mc.x + 4.5, mc.y + 1.5),
                                        ],
                                        Stroke::new(1.6, Color32::from_rgb(234, 67, 53)),
                                    );
                                    ui.painter().line_segment(
                                        [
                                            Pos2::new(mc.x, mc.y + 2.5),
                                            Pos2::new(mc.x, mc.y + 6.5),
                                        ],
                                        Stroke::new(1.8, Color32::from_rgb(52, 168, 83)),
                                    );
                                    if mic_resp.on_hover_text("Open Google on phone").clicked() {
                                        if let Some(d) = ready_dev {
                                            self.backend.send(WorkerCommand::SearchGoogleOnPhone {
                                                serial: d.serial.clone(),
                                                query: self.google_query.trim().to_string(),
                                                launch_mode: snap.config.launch_mode,
                                                preset: preset.clone(),
                                            });
                                        }
                                    }

                                    let (sr, sresp) =
                                        ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                                    let sbg = if sresp.hovered() {
                                        Color32::from_rgb(51, 117, 232)
                                    } else {
                                        Color32::from_rgb(66, 133, 244)
                                    };
                                    ui.painter().circle_filled(sr.center(), 11.5, sbg);
                                    // Crisp vector magnifying glass inside the blue button
                                    let sc = sr.center() + Vec2::new(-1.0, -1.0);
                                    ui.painter().circle_stroke(
                                        sc,
                                        4.2,
                                        Stroke::new(1.7, Color32::WHITE),
                                    );
                                    ui.painter().line_segment(
                                        [sc + Vec2::new(3.0, 3.0), sc + Vec2::new(6.2, 6.2)],
                                        Stroke::new(1.8, Color32::WHITE),
                                    );
                                    if sresp.on_hover_text("Search Google on phone").clicked() {
                                        trigger_search = true;
                                    }

                                    if trigger_search && !self.google_query.trim().is_empty() {
                                        if let Some(d) = ready_dev {
                                            let q = self.google_query.trim().to_string();
                                            self.backend.send(WorkerCommand::SearchGoogleOnPhone {
                                                serial: d.serial.clone(),
                                                query: q,
                                                launch_mode: snap.config.launch_mode,
                                                preset: preset.clone(),
                                            });
                                            self.google_query.clear();
                                        }
                                    }
                                });
                            });
                    });
                });
            }
        }

        // Left-aligned desktop shortcut columns (pinned or top quick apps)
        let shortcuts_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 24.0, rect.top() + 18.0),
            Pos2::new(rect.right() - 290.0, rect.bottom() - 16.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(shortcuts_rect), |ui| {
            let desktop_apps: Vec<&AndroidApp> = if !snap.config.pinned_packages.is_empty() {
                snap.apps
                    .iter()
                    .filter(|a| snap.config.pinned_packages.contains(&a.package))
                    .collect()
            } else {
                let preferred = [
                    "com.google.android.youtube",
                    "com.android.chrome",
                    "com.brave.browser",
                    "com.google.android.gm",
                    "com.google.android.apps.maps",
                    "com.whatsapp",
                    "org.telegram.messenger",
                    "com.android.settings",
                    "com.transsion.calculator",
                    "com.hafij.apphub",
                ];
                let mut picked: Vec<&AndroidApp> = preferred
                    .iter()
                    .filter_map(|p| snap.apps.iter().find(|a| a.package == *p))
                    .collect();
                if picked.len() < 8 {
                    for app in &snap.apps {
                        if picked.len() >= 10 {
                            break;
                        }
                        if !picked.iter().any(|x| x.package == app.package) {
                            picked.push(app);
                        }
                    }
                }
                picked
            };

            if desktop_apps.is_empty() {
                return;
            }

            let tile_size = Vec2::new(92.0, 98.0);
            let max_rows = ((shortcuts_rect.height() / (tile_size.y + 8.0)).floor() as usize)
                .clamp(1, 6);

            ui.horizontal_top(|ui| {
                for col in desktop_apps.chunks(max_rows) {
                    ui.vertical(|ui| {
                        for app in col {
                            self.render_icon_tile(
                                ui,
                                app,
                                snap,
                                &preset,
                                pal,
                                tile_size,
                                52.0,
                                true,
                            );
                            ui.add_space(6.0);
                        }
                    });
                    ui.add_space(10.0);
                }
            });
        });

        // Bottom-right active windows overview card (when windows are running and no overlay is open)
        if !snap.windows.is_empty() && self.overlay == DexOverlay::None {
            let win_w = 310.0;
            let win_h = (52.0 + snap.windows.len() as f32 * 44.0).min(230.0);
            let win_rect = Rect::from_min_size(
                Pos2::new(rect.right() - win_w - 22.0, rect.bottom() - win_h - 14.0),
                Vec2::new(win_w, win_h),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(win_rect), |ui| {
                Frame::new()
                    .fill(pal.glass_bg)
                    .stroke(pal.glass_stroke)
                    .corner_radius(CornerRadius::same(18))
                    .shadow(pal.shadow)
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        let backend = self.backend.clone();
                        egui::Sides::new().show(
                            ui,
                            |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Active Windows ({})",
                                        snap.windows.len()
                                    ))
                                    .size(13.5)
                                    .strong()
                                    .color(pal.text),
                                );
                            },
                            |ui| {
                                if ui.small_button("Close All").clicked() {
                                    backend.send(WorkerCommand::StopAllWindows);
                                }
                            },
                        );
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for w in &snap.windows {
                                let short = w.title.trim_start_matches("Android Desk · ");
                                let pkg = match &w.mode {
                                    WindowMode::AppWindow { package, .. } => package.as_str(),
                                    _ => "desktop",
                                };
                                ui.horizontal(|ui| {
                                    self.draw_app_icon(ui, pkg, short, 26.0, 7);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        ui.label(
                                            RichText::new(truncate_str(short, 20))
                                                .size(12.5)
                                                .strong()
                                                .color(pal.text),
                                        )
                                        .on_hover_text(w.mode.detail());
                                        let secs = w.started_at.elapsed().as_secs();
                                        ui.label(
                                            RichText::new(format!(
                                                "{} · {:02}:{:02}",
                                                w.mode.kind_badge(),
                                                secs / 60,
                                                secs % 60
                                            ))
                                            .size(10.5)
                                            .color(pal.muted),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("×").clicked() {
                                            self.backend.send(WorkerCommand::StopWindow(w.id));
                                        }
                                    });
                                });
                                ui.add_space(4.0);
                            }
                        });
                    });
            });
        }
    }

    fn render_app_drawer_overlay(
        &mut self,
        ctx: &egui::Context,
        work_rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        let drawer_w = (work_rect.width() * 0.88).clamp(680.0, 1100.0);
        let drawer_h = (work_rect.height() * 0.92).clamp(400.0, 680.0);
        let pos = Pos2::new(
            work_rect.center().x - drawer_w * 0.5,
            work_rect.center().y - drawer_h * 0.5,
        );

        let presets = all_presets(&snap.config);
        let current_preset = active_preset(&snap.config);
        let ready_dev = snap.selected_device.as_ref().filter(|d| d.state.is_ready());

        let drawer_rect = Rect::from_min_size(pos, Vec2::new(drawer_w, drawer_h));
        show_glass_area(
            ctx,
            "dex_app_drawer",
            egui::Order::Middle,
            drawer_rect,
            24,
            20.0,
            pal,
            |ui| {

                        // Row 1: Search bar + filter pills (left) & close button (right)
                        let backend = self.backend.clone();
                        let (left_cfg, close_drawer) = egui::Sides::new().shrink_left().show(
                            ui,
                            |ui| {
                                let mut updated_cfg: Option<PersistedConfig> = None;

                                // Sleek pill search box
                                Frame::new()
                                    .fill(pal.pill_bg)
                                    .stroke(pal.glass_stroke)
                                    .corner_radius(CornerRadius::same(16))
                                    .inner_margin(Margin::symmetric(12, 6))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            paint_search_glyph(ui, pal.muted);
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.search)
                                                    .frame(Frame::NONE)
                                                    .desired_width(220.0)
                                                    .hint_text("Search apps..."),
                                            );
                                        });
                                    });

                                ui.add_space(6.0);

                                if ui
                                    .add(segment_pill(
                                        "All",
                                        self.app_filter == AppFilter::All,
                                        pal,
                                    ))
                                    .clicked()
                                {
                                    self.app_filter = AppFilter::All;
                                }
                                if ui
                                    .add(segment_pill(
                                        &format!("Pinned ({})", snap.config.pinned_packages.len()),
                                        self.app_filter == AppFilter::Pinned,
                                        pal,
                                    ))
                                    .clicked()
                                {
                                    self.app_filter = AppFilter::Pinned;
                                }
                                if ui
                                    .add(segment_pill("System", snap.config.show_system_apps, pal))
                                    .on_hover_text(
                                        "Include pre-installed / Google apps (Google, Play Store, YouTube, Settings, etc.)",
                                    )
                                    .clicked()
                                {
                                    let mut cfg = snap.config.clone();
                                    cfg.show_system_apps = !cfg.show_system_apps;
                                    if let Some(dev) = ready_dev {
                                        backend.send(WorkerCommand::RefreshApps {
                                            serial: dev.serial.clone(),
                                            include_system: cfg.show_system_apps,
                                        });
                                    }
                                    updated_cfg = Some(cfg);
                                }

                                if snap.icons_loading {
                                    ui.add_space(6.0);
                                    ui.spinner();
                                }

                                updated_cfg
                            },
                            |ui| {
                                // Window Size Quick Preset Chips
                                let mut close = false;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("×").size(15.0).color(pal.muted),
                                        )
                                        .min_size(Vec2::splat(28.0))
                                        .corner_radius(CornerRadius::same(14))
                                        .fill(pal.pill_bg),
                                    )
                                    .on_hover_text("Close drawer (Esc)")
                                    .clicked()
                                {
                                    close = true;
                                }
                                close
                            },
                        );

                        if close_drawer {
                            self.overlay = DexOverlay::None;
                        }
                        if let Some(cfg) = left_cfg {
                            self.save_config(cfg);
                        }

                        ui.add_space(10.0);

                        // Row 2: Open Mode Toggle (Standalone vs Tabbed) + Window Size Preset Chips
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Open as:").size(11.5).color(pal.muted));
                            for mode in [LaunchMode::Standalone, LaunchMode::Tabbed] {
                                let short = match mode {
                                    LaunchMode::Standalone => "Standalone",
                                    LaunchMode::Tabbed => "App Group",
                                };
                                if ui
                                    .add(segment_pill(short, snap.config.launch_mode == mode, pal))
                                    .clicked()
                                {
                                    let mut cfg = snap.config.clone();
                                    cfg.launch_mode = mode;
                                    self.save_config(cfg);
                                }
                            }

                            ui.separator();
                            ui.label(RichText::new("Size:").size(11.5).color(pal.muted));
                            for p in &presets {
                                let selected = p.id == current_preset.id;
                                let short = match p.id.as_str() {
                                    "phone" => "Phone 540×960".to_string(),
                                    "compact" => "Compact 900×700".to_string(),
                                    "desktop_hd" => "HD 1280×720".to_string(),
                                    "tablet" => "Tablet 1600×1000".to_string(),
                                    "desktop_fhd" => "FHD 1920×1080".to_string(),
                                    _ => format!("{} {}×{}", p.name, p.width, p.height),
                                };
                                if ui.add(segment_pill(&short, selected, pal)).clicked() {
                                    let mut cfg = snap.config.clone();
                                    cfg.default_preset_id = p.id.clone();
                                    self.save_config(cfg);
                                }
                            }
                        });

                        ui.add_space(12.0);

                        if ready_dev.is_none() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(70.0);
                                ui.label(
                                    RichText::new("Connect Your Android Phone")
                                        .size(19.0)
                                        .strong()
                                        .color(pal.text),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("Plug in via USB debugging or pair over Wireless ADB.")
                                        .size(13.0)
                                        .color(pal.muted),
                                );
                                ui.add_space(16.0);
                                if ui
                                    .add(header_action_pill("Open Wi-Fi & ADB Setup", true, pal))
                                    .clicked()
                                {
                                    self.overlay = DexOverlay::DeviceWifi;
                                }
                            });
                            return;
                        }

                        if snap.apps_loading && snap.apps.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(80.0);
                                ui.spinner();
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("Loading apps and icons...")
                                        .size(13.0)
                                        .color(pal.muted),
                                );
                            });
                            return;
                        }

                        let query = self.search.trim().to_lowercase();
                        let mut filtered: Vec<&AndroidApp> = snap
                            .apps
                            .iter()
                            .filter(|a| {
                                if self.app_filter == AppFilter::Pinned
                                    && !snap.config.pinned_packages.contains(&a.package)
                                {
                                    return false;
                                }
                                if query.is_empty() {
                                    true
                                } else {
                                    a.label.to_lowercase().contains(&query)
                                        || a.package.to_lowercase().contains(&query)
                                }
                            })
                            .collect();

                        filtered.sort_by(|a, b| {
                            let ap = snap.config.pinned_packages.contains(&a.package);
                            let bp = snap.config.pinned_packages.contains(&b.package);
                            bp.cmp(&ap)
                                .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
                        });

                        if filtered.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(60.0);
                                ui.label(RichText::new("No matching apps.").color(pal.muted));
                            });
                            return;
                        }

                        let grid_w = ui.available_width() - 10.0;
                        let tile_w = 110.0;
                        let tile_h = 108.0;
                        let gap = 10.0;
                        let cols = ((grid_w + gap) / (tile_w + gap)).floor().max(4.0) as usize;

                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for row in filtered.chunks(cols) {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = gap;
                                        for app in row {
                                            self.render_icon_tile(
                                                ui,
                                                app,
                                                snap,
                                                &current_preset,
                                                pal,
                                                Vec2::new(tile_w, tile_h),
                                                58.0,
                                                false,
                                            );
                                        }
                                    });
                                    ui.add_space(8.0);
                                }
                            });
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn render_icon_tile(
        &mut self,
        ui: &mut egui::Ui,
        app: &AndroidApp,
        snap: &UiSnapshot,
        preset: &WindowPreset,
        pal: &DexPalette,
        tile_size: Vec2,
        icon_px: f32,
        on_desktop: bool,
    ) {
        let is_pinned = snap.config.pinned_packages.contains(&app.package);
        let ready_serial = snap
            .selected_device
            .as_ref()
            .filter(|d| d.state.is_ready())
            .map(|d| d.serial.clone());

        let (rect, resp) = ui.allocate_exact_size(tile_size, Sense::click());

        if resp.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(16), pal.pill_hover);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(16),
                pal.glass_stroke,
                egui::StrokeKind::Inside,
            );
        }

        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.with_layout(Layout::top_down(Align::Center), |ui| {
                ui.add_space(8.0);
                self.draw_app_icon(ui, &app.package, &app.label, icon_px, 16);
                ui.add_space(6.0);
                let label_color = if on_desktop && pal.dark {
                    Color32::WHITE
                } else {
                    pal.text
                };
                if on_desktop && self.on_photo {
                    // On a photo the name sits on a small glass chip.
                    let galley = ui.painter().layout_no_wrap(
                        truncate_str(&app.label, 14),
                        egui::FontId::proportional(12.0),
                        pal.text,
                    );
                    let size = galley.size() + Vec2::new(14.0, 4.0);
                    let (chip, _) = ui.allocate_exact_size(size, Sense::hover());
                    paint_glass_chip(ui.painter(), chip, 255, pal);
                    ui.painter().galley(
                        chip.center() - galley.size() / 2.0,
                        galley,
                        pal.text,
                    );
                } else {
                    ui.label(
                        RichText::new(truncate_str(&app.label, 14))
                            .size(12.0)
                            .color(label_color),
                    );
                }
            });
        });

        if is_pinned && !on_desktop {
            ui.painter().circle_filled(
                Pos2::new(rect.right() - 12.0, rect.top() + 12.0),
                3.8,
                pal.accent,
            );
        }

        let resp = resp.on_hover_text(format!(
            "{}\n{}\nClick: Open as {} ({}×{}) · Right-click: Options",
            app.label,
            app.package,
            snap.config.launch_mode.label(),
            preset.width,
            preset.height
        ));

        if resp.clicked() {
            if let Some(serial) = &ready_serial {
                self.launch_app(
                    serial,
                    &app.package,
                    &app.label,
                    preset,
                    snap.config.launch_mode,
                );
            }
        }

        resp.context_menu(|ui| {
            if ui.button("Open in Tab (In-App)").clicked() {
                if let Some(serial) = &ready_serial {
                    self.launch_app(serial, &app.package, &app.label, preset, LaunchMode::Tabbed);
                }
                ui.close();
            }
            if ui.button("Open in Standalone Window").clicked() {
                if let Some(serial) = &ready_serial {
                    self.launch_app(
                        serial,
                        &app.package,
                        &app.label,
                        preset,
                        LaunchMode::Standalone,
                    );
                }
                ui.close();
            }
            let pin_text = if is_pinned {
                "Unpin from Desktop"
            } else {
                "Pin to Desktop"
            };
            if ui.button(pin_text).clicked() {
                let mut cfg = snap.config.clone();
                if is_pinned {
                    cfg.pinned_packages.remove(&app.package);
                } else {
                    cfg.pinned_packages.insert(app.package.clone());
                }
                self.save_config(cfg);
                ui.close();
            }
            if ui.button("Open on Phone Screen").clicked() {
                if let Some(serial) = &ready_serial {
                    self.backend.send(WorkerCommand::LaunchOnPhone {
                        serial: serial.clone(),
                        package: app.package.clone(),
                    });
                }
                ui.close();
            }
            if ui.button("Force Stop App").clicked() {
                if let Some(serial) = &ready_serial {
                    self.backend.send(WorkerCommand::ForceStopApp {
                        serial: serial.clone(),
                        package: app.package.clone(),
                    });
                }
                ui.close();
            }
        });
    }

    fn draw_app_icon(
        &self,
        ui: &mut egui::Ui,
        package: &str,
        label: &str,
        size: f32,
        radius: u8,
    ) {
        draw_app_icon_map(&self.icon_textures, ui, package, label, size, radius);
    }

    fn render_recents_overlay(
        &mut self,
        ctx: &egui::Context,
        work_rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        let w = (work_rect.width() * 0.88).clamp(620.0, 1080.0);
        let h = (work_rect.height() * 0.82).clamp(380.0, 560.0);
        let pos = Pos2::new(
            work_rect.center().x - w * 0.5,
            work_rect.center().y - h * 0.5,
        );

        let total_open = snap.embedded_tabs.len() + snap.windows.len();
        let backend = self.backend.clone();
        let icon_textures = &self.icon_textures;
        let tab_textures = &self.tab_textures;
        let mut focus_tab: Option<u64> = None;
        let mut close_overlay = false;
        let mut open_drawer = false;

        show_glass_area(
            ctx,
            "dex_recents_overlay",
            egui::Order::Foreground,
            Rect::from_min_size(pos, Vec2::new(w, h)),
            24,
            20.0,
            pal,
            |ui| {
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.label(
                            RichText::new(format!("Recent Apps ({total_open})"))
                                .size(19.0)
                                .strong()
                                .color(pal.text),
                        );
                    },
                    |ui| {
                        if ui.button("×").on_hover_text("Close (Esc)").clicked() {
                            close_overlay = true;
                        }
                        if total_open > 0
                            && ui
                                .add(segment_pill("Clear All", false, pal))
                                .on_hover_text("Close all open apps")
                                .clicked()
                        {
                            for tab in &snap.embedded_tabs {
                                backend.send(WorkerCommand::CloseEmbeddedTab(tab.id));
                            }
                            if !snap.windows.is_empty() {
                                backend.send(WorkerCommand::StopAllWindows);
                            }
                            close_overlay = true;
                        }
                    },
                );

                ui.add_space(16.0);

                if total_open == 0 {
                    ui.vertical_centered(|ui| {
                        ui.add_space(90.0);
                        ui.label(
                            RichText::new("No Recent Apps Open")
                                .size(17.0)
                                .strong()
                                .color(pal.text),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Open Android apps from the App Drawer and they will appear here with live previews.",
                            )
                            .size(12.5)
                            .color(pal.muted),
                        );
                        ui.add_space(16.0);
                        if ui
                            .add(header_action_pill("Open App Drawer", true, pal))
                            .clicked()
                        {
                            open_drawer = true;
                        }
                    });
                    return;
                }

                // Horizontal scrollable Android-style live preview cards
                let card_w = 250.0;
                let card_h = (h - 110.0).clamp(260.0, 410.0);
                egui::ScrollArea::horizontal()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 16.0;

                            // 1. Embedded In-App live preview cards
                            for tab in &snap.embedded_tabs {
                                let pkg = tab.package.as_deref().unwrap_or("desktop");
                                let is_cur = self.active_tab_id == Some(tab.id);
                                let stroke = if is_cur {
                                    Stroke::new(2.0, pal.accent)
                                } else {
                                    pal.glass_stroke
                                };
                                Frame::new()
                                    .fill(pal.glass_card)
                                    .stroke(stroke)
                                    .corner_radius(CornerRadius::same(18))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(card_w - 20.0);
                                        ui.set_height(card_h - 20.0);

                                        // Card header: real app logo + title + Close ×
                                        ui.horizontal(|ui| {
                                            draw_app_icon_map(
                                                icon_textures,
                                                ui,
                                                pkg,
                                                &tab.title,
                                                24.0,
                                                6,
                                            );
                                            ui.label(
                                                RichText::new(truncate_str(&tab.title, 18))
                                                    .size(13.5)
                                                    .strong()
                                                    .color(pal.text),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button("×")
                                                        .on_hover_text("Close app")
                                                        .clicked()
                                                    {
                                                        backend.send(
                                                            WorkerCommand::CloseEmbeddedTab(tab.id),
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                        ui.add_space(8.0);

                                        // Live video thumbnail preview (click to focus!)
                                        let preview_h = (card_h - 72.0).max(160.0);
                                        let (prect, presp) = ui.allocate_exact_size(
                                            Vec2::new(card_w - 24.0, preview_h),
                                            Sense::click(),
                                        );
                                        ui.painter().rect_filled(
                                            prect,
                                            CornerRadius::same(12),
                                            Color32::from_rgb(12, 16, 26),
                                        );
                                        if let Some((_, tex)) = tab_textures.get(&tab.id) {
                                            let sz = tex.size_vec2();
                                            let aspect = sz.x / sz.y.max(1.0);
                                            let mut dw = prect.width();
                                            let mut dh = dw / aspect;
                                            if dh > prect.height() {
                                                dh = prect.height();
                                                dw = dh * aspect;
                                            }
                                            let fit = Rect::from_center_size(
                                                prect.center(),
                                                Vec2::new(dw, dh),
                                            );
                                            ui.painter().image(
                                                tex.id(),
                                                fit,
                                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                Color32::WHITE,
                                            );
                                        } else {
                                            ui.painter().text(
                                                prect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "Loading preview...",
                                                egui::FontId::proportional(12.0),
                                                pal.muted,
                                            );
                                        }
                                        if presp.clicked() {
                                            focus_tab = Some(tab.id);
                                        }
                                    });
                            }

                            // 2. Standalone OS Window cards
                            for win in &snap.windows {
                                let short = win.title.trim_start_matches("Android Desk · ");
                                let pkg = match &win.mode {
                                    WindowMode::AppWindow { package, .. } => package.as_str(),
                                    _ => "desktop",
                                };
                                Frame::new()
                                    .fill(pal.glass_card)
                                    .stroke(pal.glass_stroke)
                                    .corner_radius(CornerRadius::same(18))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(card_w - 20.0);
                                        ui.set_height(card_h - 20.0);

                                        ui.horizontal(|ui| {
                                            draw_app_icon_map(
                                                icon_textures,
                                                ui,
                                                pkg,
                                                short,
                                                24.0,
                                                6,
                                            );
                                            ui.label(
                                                RichText::new(truncate_str(short, 18))
                                                    .size(13.5)
                                                    .strong()
                                                    .color(pal.text),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button("×")
                                                        .on_hover_text("Close window")
                                                        .clicked()
                                                    {
                                                        backend
                                                            .send(WorkerCommand::StopWindow(win.id));
                                                    }
                                                },
                                            );
                                        });
                                        ui.add_space(40.0);
                                        ui.vertical_centered(|ui| {
                                            draw_app_icon_map(
                                                icon_textures,
                                                ui,
                                                pkg,
                                                short,
                                                64.0,
                                                16,
                                            );
                                            ui.add_space(10.0);
                                            ui.label(
                                                RichText::new("Standalone Window")
                                                    .size(12.5)
                                                    .color(pal.ok),
                                            );
                                            ui.label(
                                                RichText::new(win.mode.detail())
                                                    .size(11.0)
                                                    .color(pal.muted),
                                            );
                                        });
                                    });
                            }
                        });
                    });
            },
        );

        if let Some(id) = focus_tab {
            self.active_tab_id = Some(id);
            self.overlay = DexOverlay::None;
        } else if open_drawer {
            self.overlay = DexOverlay::AppDrawer;
        } else if close_overlay {
            self.overlay = DexOverlay::None;
        }
    }

    fn render_phone_flyout(
        &mut self,
        ctx: &egui::Context,
        work_rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        let w = 410.0_f32.min(work_rect.width() - 24.0);
        let h = (work_rect.height() - 16.0).clamp(380.0, 560.0);
        let pos = Pos2::new(work_rect.right() - w - 16.0, work_rect.bottom() - h - 10.0);
        let ready_dev = snap.selected_device.as_ref().filter(|d| d.state.is_ready());
        let mut jump_to_sms: Option<String> = None;

        show_glass_area(
            ctx,
            "dex_phone_flyout",
            egui::Order::Foreground,
            Rect::from_min_size(pos, Vec2::new(w, h)),
            22,
            16.0,
            pal,
            |ui| {
                let backend = self.backend.clone();
                let mut close = false;
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.label(
                            RichText::new("Phone & Calls")
                                .size(16.0)
                                .strong()
                                .color(pal.text),
                        );
                    },
                    |ui| {
                        if ui.small_button("×").clicked() {
                            close = true;
                        }
                        if let Some(d) = ready_dev {
                            if ui.small_button("Refresh").clicked() {
                                backend.send(WorkerCommand::RefreshPhoneData(d.serial.clone()));
                            }
                        }
                    },
                );
                if close {
                    self.overlay = DexOverlay::None;
                }
                ui.add_space(8.0);

                // Live Call Answer / End Call bar
                ui.add_enabled_ui(ready_dev.is_some(), |ui| {
                    ui.horizontal(|ui| {
                        let ans = egui::Button::new(
                            RichText::new("Answer Call").size(12.0).color(Color32::WHITE),
                        )
                        .min_size(Vec2::new(112.0, 30.0))
                        .corner_radius(CornerRadius::same(12))
                        .fill(pal.ok);
                        if ui.add(ans).clicked() {
                            if let Some(d) = ready_dev {
                                backend.send(WorkerCommand::SendKey {
                                    serial: d.serial.clone(),
                                    action: DeviceKeyAction::CallAnswer,
                                });
                            }
                        }
                        let end = egui::Button::new(
                            RichText::new("End Call").size(12.0).color(Color32::WHITE),
                        )
                        .min_size(Vec2::new(96.0, 30.0))
                        .corner_radius(CornerRadius::same(12))
                        .fill(pal.err);
                        if ui.add(end).clicked() {
                            if let Some(d) = ready_dev {
                                backend.send(WorkerCommand::SendKey {
                                    serial: d.serial.clone(),
                                    action: DeviceKeyAction::CallEnd,
                                });
                            }
                        }
                    });
                });

                ui.add_space(10.0);

                // Sub-tabs: Recents | Contacts | Keypad
                ui.horizontal(|ui| {
                    for (st, lbl) in [
                        (PhoneSubTab::Recents, "Recents"),
                        (PhoneSubTab::Contacts, "Contacts"),
                        (PhoneSubTab::Keypad, "Keypad"),
                    ] {
                        if ui
                            .add(segment_pill(lbl, self.phone_subtab == st, pal))
                            .clicked()
                        {
                            self.phone_subtab = st;
                        }
                    }
                    if snap.phone_data_loading {
                        ui.spinner();
                    }
                });

                ui.add_space(10.0);

                match self.phone_subtab {
                    PhoneSubTab::Recents => {
                        if snap.call_log.is_empty() {
                            ui.label(
                                RichText::new("No recent calls loaded. Click Refresh.")
                                    .color(pal.muted),
                            );
                        } else {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                for entry in &snap.call_log {
                                    Frame::new()
                                        .fill(pal.glass_card)
                                        .corner_radius(CornerRadius::same(12))
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.vertical(|ui| {
                                                    let title = if entry.name.is_empty() {
                                                        entry.number.as_str()
                                                    } else {
                                                        entry.name.as_str()
                                                    };
                                                    ui.label(
                                                        RichText::new(truncate_str(title, 22))
                                                            .strong()
                                                            .color(pal.text),
                                                    );
                                                    let type_col = match entry.call_type {
                                                        3 => pal.err,
                                                        1 => pal.ok,
                                                        _ => pal.muted,
                                                    };
                                                    let dur = if entry.duration_secs > 0 {
                                                        format!(
                                                            " · {}m {}s",
                                                            entry.duration_secs / 60,
                                                            entry.duration_secs % 60
                                                        )
                                                    } else {
                                                        String::new()
                                                    };
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} · {}{}",
                                                            entry.type_label(),
                                                            entry.number,
                                                            dur
                                                        ))
                                                        .size(11.0)
                                                        .color(type_col),
                                                    );
                                                });
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if ui.small_button("SMS").clicked() {
                                                            jump_to_sms = Some(entry.number.clone());
                                                        }
                                                        if ui
                                                            .add_enabled(
                                                                ready_dev.is_some(),
                                                                egui::Button::new(
                                                                    RichText::new("Call")
                                                                        .size(11.5)
                                                                        .color(Color32::WHITE),
                                                                )
                                                                .fill(pal.ok)
                                                                .corner_radius(CornerRadius::same(8)),
                                                            )
                                                            .clicked()
                                                        {
                                                            if let Some(d) = ready_dev {
                                                                backend.send(
                                                                    WorkerCommand::PlaceCall {
                                                                        serial: d.serial.clone(),
                                                                        number: entry.number.clone(),
                                                                    },
                                                                );
                                                            }
                                                        }
                                                    },
                                                );
                                            });
                                        });
                                    ui.add_space(5.0);
                                }
                            });
                        }
                    }
                    PhoneSubTab::Contacts => {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.contact_search)
                                .desired_width(w - 40.0)
                                .hint_text("Search contacts or numbers..."),
                        );
                        ui.add_space(8.0);
                        let q = self.contact_search.trim().to_lowercase();
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            let mut shown = 0usize;
                            for c in &snap.contacts {
                                if !q.is_empty()
                                    && !c.name.to_lowercase().contains(&q)
                                    && !c.number.to_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                shown += 1;
                                if shown > 80 {
                                    break;
                                }
                                Frame::new()
                                    .fill(pal.glass_card)
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::symmetric(10, 7))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new(truncate_str(&c.name, 22))
                                                        .strong()
                                                        .color(pal.text),
                                                );
                                                ui.label(
                                                    RichText::new(&c.number)
                                                        .size(11.0)
                                                        .color(pal.muted),
                                                );
                                            });
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if ui.small_button("SMS").clicked() {
                                                        jump_to_sms = Some(c.number.clone());
                                                    }
                                                    if ui
                                                        .add_enabled(
                                                            ready_dev.is_some(),
                                                            egui::Button::new(
                                                                RichText::new("Call")
                                                                    .size(11.5)
                                                                    .color(Color32::WHITE),
                                                            )
                                                            .fill(pal.ok)
                                                            .corner_radius(CornerRadius::same(8)),
                                                        )
                                                        .clicked()
                                                    {
                                                        if let Some(d) = ready_dev {
                                                            backend.send(
                                                                WorkerCommand::PlaceCall {
                                                                    serial: d.serial.clone(),
                                                                    number: c.number.clone(),
                                                                },
                                                            );
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(5.0);
                            }
                            if shown == 0 {
                                ui.label(RichText::new("No matching contacts.").color(pal.muted));
                            }
                        });
                    }
                    PhoneSubTab::Keypad => {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.dial_number)
                                    .desired_width(w - 110.0)
                                    .hint_text("Enter phone number..."),
                            );
                            if ui.button("⌫").clicked() {
                                self.dial_number.pop();
                            }
                        });
                        ui.add_space(10.0);
                        let keys = [
                            ["1", "2", "3"],
                            ["4", "5", "6"],
                            ["7", "8", "9"],
                            ["*", "0", "#"],
                        ];
                        let key_w = ((w - 60.0) / 3.0).max(70.0);
                        for row in keys {
                            ui.horizontal(|ui| {
                                for k in row {
                                    let btn = egui::Button::new(
                                        RichText::new(k).size(18.0).strong().color(pal.text),
                                    )
                                    .min_size(Vec2::new(key_w, 46.0))
                                    .corner_radius(CornerRadius::same(14))
                                    .fill(pal.glass_card);
                                    if ui.add(btn).clicked() {
                                        self.dial_number.push_str(k);
                                    }
                                }
                            });
                            ui.add_space(6.0);
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let call_btn = egui::Button::new(
                                RichText::new("Call Now")
                                    .size(14.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .min_size(Vec2::new((w - 50.0) * 0.6, 40.0))
                            .corner_radius(CornerRadius::same(16))
                            .fill(pal.ok);
                            if ui
                                .add_enabled(
                                    ready_dev.is_some() && !self.dial_number.trim().is_empty(),
                                    call_btn,
                                )
                                .clicked()
                            {
                                if let Some(d) = ready_dev {
                                    backend.send(WorkerCommand::PlaceCall {
                                        serial: d.serial.clone(),
                                        number: self.dial_number.clone(),
                                    });
                                }
                            }
                            if ui
                                .add_enabled(
                                    !self.dial_number.trim().is_empty(),
                                    egui::Button::new(
                                        RichText::new("Message")
                                            .size(13.0)
                                            .color(pal.text),
                                    )
                                    .min_size(Vec2::new((w - 50.0) * 0.36, 40.0))
                                    .corner_radius(CornerRadius::same(16))
                                    .fill(pal.glass_card),
                                )
                                .clicked()
                            {
                                jump_to_sms = Some(self.dial_number.clone());
                            }
                        });
                    }
                }
            },
        );

        if let Some(num) = jump_to_sms {
            self.sms_to = num;
            self.overlay = DexOverlay::Messages;
            if let Some(d) = ready_dev {
                self.backend.send(WorkerCommand::RefreshSms(d.serial.clone()));
            }
        }
    }

    fn render_messages_flyout(
        &mut self,
        ctx: &egui::Context,
        work_rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        let w = 420.0_f32.min(work_rect.width() - 24.0);
        let h = (work_rect.height() - 16.0).clamp(380.0, 560.0);
        let pos = Pos2::new(work_rect.right() - w - 16.0, work_rect.bottom() - h - 10.0);
        let ready_dev = snap.selected_device.as_ref().filter(|d| d.state.is_ready());

        show_glass_area(
            ctx,
            "dex_messages_flyout",
            egui::Order::Foreground,
            Rect::from_min_size(pos, Vec2::new(w, h)),
            22,
            16.0,
            pal,
            |ui| {
                let backend = self.backend.clone();
                let mut close = false;
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.label(
                            RichText::new(format!("Messages ({})", snap.sms_messages.len()))
                                .size(16.0)
                                .strong()
                                .color(pal.text),
                        );
                    },
                    |ui| {
                        if ui.small_button("×").clicked() {
                            close = true;
                        }
                        if let Some(d) = ready_dev {
                            if ui.small_button("Refresh").clicked() {
                                backend.send(WorkerCommand::RefreshSms(d.serial.clone()));
                            }
                        }
                    },
                );
                if close {
                    self.overlay = DexOverlay::None;
                }
                ui.add_space(8.0);

                // Quick SMS Compose / Reply card
                Frame::new()
                    .fill(pal.glass_card)
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("To:").size(12.0).color(pal.muted));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.sms_to)
                                    .desired_width(w - 92.0)
                                    .hint_text("Phone number"),
                            );
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.sms_body)
                                    .desired_width(w - 120.0)
                                    .hint_text("Type SMS message..."),
                            );
                            let send_btn = egui::Button::new(
                                RichText::new("Send").size(12.0).color(Color32::WHITE),
                            )
                            .corner_radius(CornerRadius::same(10))
                            .fill(pal.accent);
                            if ui
                                .add_enabled(
                                    ready_dev.is_some() && !self.sms_to.trim().is_empty(),
                                    send_btn,
                                )
                                .clicked()
                            {
                                if let Some(d) = ready_dev {
                                    backend.send(WorkerCommand::ComposeSms {
                                        serial: d.serial.clone(),
                                        number: self.sms_to.clone(),
                                        body: self.sms_body.clone(),
                                    });
                                    self.sms_body.clear();
                                }
                            }
                        });
                    });

                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.sms_search)
                            .desired_width(w - 58.0)
                            .hint_text("Search SMS or OTP codes..."),
                    );
                    if snap.sms_loading {
                        ui.spinner();
                    }
                });

                ui.add_space(8.0);

                let q = self.sms_search.trim().to_lowercase();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut count = 0usize;
                    for msg in &snap.sms_messages {
                        if !q.is_empty()
                            && !msg.address.to_lowercase().contains(&q)
                            && !msg.body.to_lowercase().contains(&q)
                        {
                            continue;
                        }
                        count += 1;
                        Frame::new()
                            .fill(pal.glass_card)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&msg.address)
                                            .strong()
                                            .color(if msg.incoming { pal.accent } else { pal.ok }),
                                    );
                                    ui.label(
                                        RichText::new(if msg.incoming { "In" } else { "Sent" })
                                            .size(10.5)
                                            .color(pal.muted),
                                    );
                                    ui.with_layout(
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if ui.small_button("Reply").clicked() {
                                                self.sms_to = msg.address.clone();
                                            }
                                            if ui.small_button("Copy").clicked() {
                                                ctx.copy_text(msg.body.clone());
                                            }
                                        },
                                    );
                                });
                                ui.label(RichText::new(&msg.body).size(12.0).color(pal.text));
                            });
                        ui.add_space(6.0);
                    }
                    if count == 0 {
                        ui.label(
                            RichText::new("No SMS messages loaded. Click Refresh.")
                                .color(pal.muted),
                        );
                    }
                });
            },
        );
    }

    fn render_quick_panel_flyout(
        &mut self,
        ctx: &egui::Context,
        work_rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        let w = 368.0;
        let h = 472.0_f32.min(work_rect.height() - 16.0);
        let pos = Pos2::new(work_rect.right() - w - 18.0, work_rect.bottom() - h - 10.0);
        let ready_dev = snap.selected_device.as_ref().filter(|d| d.state.is_ready());

        show_glass_area(
            ctx,
            "dex_quick_panel",
            egui::Order::Foreground,
            Rect::from_min_size(pos, Vec2::new(w, h)),
            24,
            16.0,
            pal,
            |ui| {
                let mut close = false;
                let mut toggle_glass_qp = false;
                let glass_on_now = self.glass_look(&snap.config).on;
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.label(
                            RichText::new("Quick Settings")
                                .size(15.0)
                                .strong()
                                .color(pal.text),
                        );
                    },
                    |ui| {
                        if ui.small_button("×").clicked() {
                            close = true;
                        }
                        if ui
                            .add(segment_pill("Glass UI", glass_on_now, pal))
                            .on_hover_text("Toggle Frosted Glass UI")
                            .clicked()
                        {
                            toggle_glass_qp = true;
                        }
                    },
                );
                if toggle_glass_qp {
                    let cfg = self.toggled_glass(&snap.config);
                    self.save_config(cfg);
                }
                if close {
                    self.overlay = DexOverlay::None;
                }
                ui.add_space(10.0);

                ui.add_enabled_ui(ready_dev.is_some(), |ui| {
                    // Row 1: Two wide One UI pill toggles (Wi-Fi & Bluetooth)
                    let half_w = ((w - 42.0) * 0.5).max(140.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let wifi_on = snap.telemetry.wifi_on.unwrap_or(true);
                        let wifi_sub = if wifi_on { "On" } else { "Off" };
                        if oneui_wide_pill(ui, half_w, "Wi-Fi", wifi_sub, wifi_on, QsGlyph::Wifi, pal)
                            .clicked()
                        {
                            if let Some(d) = ready_dev {
                                self.backend.send(WorkerCommand::ToggleQuickSetting {
                                    serial: d.serial.clone(),
                                    toggle: QuickToggle::Wifi,
                                });
                            }
                        }

                        let bt_on = snap.telemetry.bluetooth_on.unwrap_or(false);
                        let bt_sub = if bt_on { "On" } else { "Off" };
                        if oneui_wide_pill(
                            ui,
                            half_w,
                            "Bluetooth",
                            bt_sub,
                            bt_on,
                            QsGlyph::Bluetooth,
                            pal,
                        )
                        .clicked()
                        {
                            if let Some(d) = ready_dev {
                                self.backend.send(WorkerCommand::ToggleQuickSetting {
                                    serial: d.serial.clone(),
                                    toggle: QuickToggle::Bluetooth,
                                });
                            }
                        }
                    });

                    ui.add_space(14.0);

                    // Row 2–4: Circular One UI Quick Toggles Grid (3 columns)
                    let tiles: [(QuickToggle, &str, bool, QsGlyph); 7] = [
                        (QuickToggle::Mute, "Mute", snap.telemetry.muted, QsGlyph::Mute),
                        (
                            QuickToggle::MobileData,
                            "Mobile Data",
                            snap.telemetry.mobile_data_on.unwrap_or(false),
                            QsGlyph::Signal,
                        ),
                        (
                            QuickToggle::Airplane,
                            "Airplane",
                            snap.telemetry.airplane_on.unwrap_or(false),
                            QsGlyph::Airplane,
                        ),
                        (
                            QuickToggle::AutoRotate,
                            "Auto Rotate",
                            snap.telemetry.auto_rotate_on.unwrap_or(false),
                            QsGlyph::Rotate,
                        ),
                        (
                            QuickToggle::Location,
                            "Location",
                            snap.telemetry.location_on.unwrap_or(false),
                            QsGlyph::Pin,
                        ),
                        (
                            QuickToggle::Screen,
                            "Screen",
                            snap.telemetry.screen_awake.unwrap_or(true),
                            QsGlyph::Screen,
                        ),
                        (
                            QuickToggle::Record,
                            if snap.recording { "Stop Rec" } else { "Record" },
                            snap.recording,
                            QsGlyph::Record,
                        ),
                    ];

                    let cell_w = (w - 36.0) / 3.0;
                    for row in tiles.chunks(3) {
                        ui.horizontal(|ui| {
                            for (toggle, label, active, glyph) in row {
                                if oneui_circle_tile(ui, cell_w, label, *active, *glyph, pal)
                                    .clicked()
                                {
                                    if let Some(d) = ready_dev {
                                        self.backend.send(WorkerCommand::ToggleQuickSetting {
                                            serial: d.serial.clone(),
                                            toggle: *toggle,
                                        });
                                    }
                                }
                            }
                        });
                        ui.add_space(10.0);
                    }

                    ui.add_space(4.0);

                    // Thick One UI Media Volume Pill Bar
                    if let Some((cur, max)) = snap.telemetry.volume_media {
                        let mut level = cur;
                        Frame::new()
                            .fill(pal.glass_card)
                            .corner_radius(CornerRadius::same(18))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("♪").size(15.0).color(pal.accent));
                                    let resp = ui.add(
                                        egui::Slider::new(&mut level, 0..=max)
                                            .show_value(true),
                                    );
                                    if resp.drag_stopped()
                                        || (resp.changed() && !resp.dragged())
                                    {
                                        if let Some(d) = ready_dev {
                                            self.backend.send(WorkerCommand::SetVolume {
                                                serial: d.serial.clone(),
                                                stream: AudioStream::Media,
                                                level,
                                            });
                                        }
                                    }
                                });
                            });
                    }

                    ui.add_space(8.0);

                    // Media Output Pill Row (toggles PC audio forwarding)
                    let audio_on = snap.config.stream.audio;
                    let out_lbl = if audio_on {
                        "Media Output · PC Speakers"
                    } else {
                        "Media Output · Phone Only"
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(out_lbl).size(12.5).color(pal.text))
                                .min_size(Vec2::new(w - 36.0, 34.0))
                                .corner_radius(CornerRadius::same(17))
                                .fill(pal.glass_card),
                        )
                        .clicked()
                    {
                        let mut cfg = snap.config.clone();
                        cfg.stream.audio = !cfg.stream.audio;
                        self.save_config(cfg);
                    }
                });
            },
        );
    }

    fn render_notifications_flyout(
        &mut self,
        ctx: &egui::Context,
        work_rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        let w = 385.0;
        let h = (work_rect.height() * 0.78).clamp(280.0, 500.0);
        let pos = Pos2::new(work_rect.right() - w - 18.0, work_rect.bottom() - h - 10.0);
        let ready_dev = snap.selected_device.as_ref().filter(|d| d.state.is_ready());
        let preset = active_preset(&snap.config);

        show_glass_area(
            ctx,
            "dex_notifications",
            egui::Order::Foreground,
            Rect::from_min_size(pos, Vec2::new(w, h)),
            22,
            16.0,
            pal,
            |ui| {
                        let backend = self.backend.clone();
                        let mut close = false;
                        egui::Sides::new().show(
                            ui,
                            |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Notifications ({})",
                                        snap.notifications.len()
                                    ))
                                    .size(15.5)
                                    .strong()
                                    .color(pal.text),
                                );
                            },
                            |ui| {
                                if ui.small_button("×").clicked() {
                                    close = true;
                                }
                                if let Some(d) = ready_dev {
                                    if ui.small_button("Refresh").clicked() {
                                        backend.send(WorkerCommand::RefreshDeviceData(
                                            d.serial.clone(),
                                        ));
                                    }
                                }
                            },
                        );
                        if close {
                            self.overlay = DexOverlay::None;
                        }
                        ui.add_space(10.0);

                        if snap.notifications.is_empty() {
                            ui.label(RichText::new("No active notifications.").color(pal.muted));
                            return;
                        }

                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for item in &snap.notifications {
                                Frame::new()
                                    .fill(pal.glass_card)
                                    .corner_radius(CornerRadius::same(14))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        let backend = self.backend.clone();
                                        let icons = &self.icon_textures;
                                        egui::Sides::new().show(
                                            ui,
                                            |ui| {
                                                draw_app_icon_map(
                                                    icons,
                                                    ui,
                                                    &item.package,
                                                    &item.app_name,
                                                    28.0,
                                                    8,
                                                );
                                                ui.label(
                                                    RichText::new(&item.app_name)
                                                        .strong()
                                                        .color(pal.accent),
                                                );
                                            },
                                            |ui| {
                                                if let Some(d) = ready_dev {
                                                    if snap.tools.scrcpy_supports_vd
                                                        && ui.small_button("Open").clicked()
                                                    {
                                                        match snap.config.launch_mode {
                                                            LaunchMode::Standalone => {
                                                                backend.send(
                                                                    WorkerCommand::LaunchAppWindow {
                                                                        serial: d.serial.clone(),
                                                                        package: item.package.clone(),
                                                                        app_label: item.app_name.clone(),
                                                                        preset: preset.clone(),
                                                                    },
                                                                );
                                                            }
                                                            LaunchMode::Tabbed => {
                                                                backend.send(
                                                                    WorkerCommand::LaunchEmbeddedTab {
                                                                        serial: d.serial.clone(),
                                                                        package: Some(
                                                                            item.package.clone(),
                                                                        ),
                                                                        title: item.app_name.clone(),
                                                                        preset: preset.clone(),
                                                                    },
                                                                );
                                                            }
                                                        }
                                                    }
                                                }
                                            },
                                        );
                                        if !item.title.is_empty() {
                                            ui.label(
                                                RichText::new(&item.title).strong().color(pal.text),
                                            );
                                        }
                                        if !item.text.is_empty() {
                                            ui.label(
                                                RichText::new(&item.text)
                                                    .size(12.0)
                                                    .color(pal.muted),
                                            );
                                        }
                                    });
                                ui.add_space(6.0);
                            }
                        });
            },
        );
    }

    fn render_wifi_flyout(
        &mut self,
        ctx: &egui::Context,
        work_rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        // Multi-Device Manager Side Drawer (Screenshot 3 style)
        let w = 430.0_f32.min(work_rect.width() - 24.0);
        let h = (work_rect.height() - 16.0).max(360.0);
        let pos = Pos2::new(work_rect.right() - w - 14.0, work_rect.top() + 8.0);

        show_glass_area(
            ctx,
            "dex_wifi_flyout",
            egui::Order::Foreground,
            Rect::from_min_size(pos, Vec2::new(w, h)),
            22,
            18.0,
            pal,
            |ui| {
                let backend = self.backend.clone();
                let mut close = false;
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Multi-Device Manager")
                                    .size(16.5)
                                    .strong()
                                    .color(pal.text),
                            );
                            ui.label(
                                RichText::new("Manage connected & saved Android devices")
                                    .size(11.5)
                                    .color(pal.muted),
                            );
                        });
                    },
                    |ui| {
                        if ui.small_button("×").clicked() {
                            close = true;
                        }
                        if ui.small_button("Refresh").clicked() {
                            backend.send(WorkerCommand::RefreshDevices);
                        }
                    },
                );
                if close {
                    self.overlay = DexOverlay::None;
                }
                ui.add_space(10.0);

                // Android Companion App: No-Debugging Wi-Fi Mirror + 1-click ADB installer
                let ready_dev = snap.selected_device.as_ref().filter(|d| d.state.is_ready());
                if self.companion_ip_input.is_empty() {
                    if let Some(ip) = ready_dev.and_then(|d| d.wifi_ip.as_deref()) {
                        self.companion_ip_input = ip.to_string();
                    }
                }
                let mut connect_no_debug = false;
                Frame::new()
                    .fill(pal.glass_card)
                    .stroke(pal.glass_stroke)
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Android Companion (No Debugging)")
                                    .size(13.0)
                                    .strong()
                                    .color(pal.text),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (badge_txt, badge_col) = if snap.companion_busy {
                                    ("Working...", pal.warn)
                                } else if snap.companion_installed == Some(true) {
                                    ("Installed", pal.ok)
                                } else {
                                    ("29 KB APK", pal.muted)
                                };
                                ui.label(
                                    RichText::new(badge_txt)
                                        .size(11.0)
                                        .strong()
                                        .color(badge_col),
                                );
                            });
                        });
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(
                                "Mirror & touch-control your phone over Wi-Fi with USB/Wireless Debugging OFF.",
                            )
                            .size(11.0)
                            .color(pal.muted),
                        );
                        ui.add_space(8.0);

                        // Direct No-Debugging Wi-Fi Mirror Connect bar (works even with ZERO ADB!)
                        ui.horizontal(|ui| {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.companion_ip_input)
                                    .hint_text("Phone IP (e.g. 192.168.1.100)")
                                    .desired_width(210.0),
                            );
                            if resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                && !self.companion_ip_input.trim().is_empty()
                            {
                                connect_no_debug = true;
                            }
                            if ui
                                .add(header_action_pill("Connect Mirror", true, pal))
                                .on_hover_text(
                                    "Connect to Android Desk Companion on port 27200 (no debugging needed)",
                                )
                                .clicked()
                            {
                                connect_no_debug = true;
                            }
                        });

                        // 1-click APK installer & tools when a device is connected via ADB
                        if let Some(dev) = ready_dev {
                            ui.add_space(8.0);
                            ui.add_enabled_ui(!snap.companion_busy, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if snap.companion_installed == Some(true) {
                                        if ui
                                            .add(header_action_pill("Open on Phone", false, pal))
                                            .clicked()
                                        {
                                            backend.send(WorkerCommand::OpenCompanion {
                                                serial: dev.serial.clone(),
                                            });
                                        }
                                        if ui
                                            .add(header_action_pill("Ping Phone", false, pal))
                                            .clicked()
                                        {
                                            backend.send(WorkerCommand::PingCompanion {
                                                serial: dev.serial.clone(),
                                            });
                                        }
                                        if ui
                                            .add(header_action_pill("Update APK", false, pal))
                                            .clicked()
                                        {
                                            backend.send(WorkerCommand::InstallCompanion {
                                                serial: dev.serial.clone(),
                                            });
                                        }
                                        if ui
                                            .add(header_action_pill("Uninstall", false, pal))
                                            .clicked()
                                        {
                                            backend.send(WorkerCommand::UninstallCompanion {
                                                serial: dev.serial.clone(),
                                            });
                                        }
                                    } else if ui
                                        .add(header_action_pill(
                                            "Install Companion App",
                                            false,
                                            pal,
                                        ))
                                        .on_hover_text(
                                            "Install Android Desk Companion directly to your connected phone",
                                        )
                                        .clicked()
                                    {
                                        backend.send(WorkerCommand::InstallCompanion {
                                            serial: dev.serial.clone(),
                                        });
                                    }
                                });
                            });
                        }
                    });
                if connect_no_debug && !self.companion_ip_input.trim().is_empty() {
                    backend.send(WorkerCommand::ConnectCompanionMirror {
                        endpoint: self.companion_ip_input.trim().to_string(),
                    });
                    self.overlay = DexOverlay::None;
                }
                ui.add_space(10.0);

                // Section header + amber "+ Add New Device" button
                let mut toggle_add = false;
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.label(
                            RichText::new("CONFIGURED DEVICES")
                                .size(11.0)
                                .strong()
                                .color(pal.muted),
                        );
                    },
                    |ui| {
                        let add_btn = egui::Button::new(
                            RichText::new(if self.add_device_expanded {
                                "Hide Setup"
                            } else {
                                "+ Add New Device"
                            })
                            .size(12.0)
                            .strong()
                            .color(Color32::from_rgb(17, 24, 39)),
                        )
                        .min_size(Vec2::new(0.0, 28.0))
                        .corner_radius(CornerRadius::same(10))
                        .fill(Color32::from_rgb(245, 179, 1));
                        if ui.add(add_btn).clicked() {
                            toggle_add = true;
                        }
                    },
                );
                if toggle_add {
                    self.add_device_expanded = !self.add_device_expanded;
                }
                ui.add_space(10.0);

                let list_h = (h - 148.0).max(160.0);
                let mut cfg_update: Option<PersistedConfig> = None;

                egui::ScrollArea::vertical()
                    .max_height(list_h)
                    .show(ui, |ui| {
                        // Configured & live devices cards
                        if snap.config.saved_devices.is_empty() && snap.devices.is_empty() {
                            Frame::new()
                                .fill(pal.glass_card)
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(14))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("No Android devices configured yet.")
                                            .color(pal.muted),
                                    );
                                    ui.label(
                                        RichText::new(
                                            "Plug in a phone via USB or click + Add New Device for Wireless ADB.",
                                        )
                                        .size(11.5)
                                        .color(pal.muted),
                                    );
                                });
                        } else {
                            for (idx, saved) in snap.config.saved_devices.iter().enumerate() {
                                let live = snap.devices.iter().find(|d| d.serial == saved.serial);
                                let is_active = snap.selected_serial.as_deref()
                                    == Some(saved.serial.as_str())
                                    && live.is_some_and(|d| d.state.is_ready());
                                let stroke = if is_active {
                                    Stroke::new(1.4, Color32::from_rgb(245, 179, 1))
                                } else {
                                    pal.glass_stroke
                                };
                                Frame::new()
                                    .fill(pal.glass_card)
                                    .stroke(stroke)
                                    .corner_radius(CornerRadius::same(14))
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            // Green Android badge
                                            let (ar, _) = ui.allocate_exact_size(
                                                Vec2::splat(30.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                ar,
                                                CornerRadius::same(8),
                                                Color32::from_rgba_unmultiplied(132, 204, 22, 34),
                                            );
                                            ui.painter().text(
                                                ar.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "A",
                                                egui::FontId::proportional(15.0),
                                                Color32::from_rgb(163, 230, 53),
                                            );
                                            ui.add_space(6.0);

                                            ui.vertical(|ui| {
                                                if self.renaming_serial.as_deref()
                                                    == Some(saved.serial.as_str())
                                                {
                                                    ui.horizontal(|ui| {
                                                        ui.add(
                                                            egui::TextEdit::singleline(
                                                                &mut self.rename_buf,
                                                            )
                                                            .desired_width(140.0),
                                                        );
                                                        if ui.small_button("Save").clicked() {
                                                            let new_name =
                                                                self.rename_buf.trim().to_string();
                                                            if !new_name.is_empty() {
                                                                let mut cfg = snap.config.clone();
                                                                if let Some(s) = cfg
                                                                    .saved_devices
                                                                    .iter_mut()
                                                                    .find(|x| {
                                                                        x.serial == saved.serial
                                                                    })
                                                                {
                                                                    s.nickname = new_name;
                                                                }
                                                                cfg_update = Some(cfg);
                                                            }
                                                            self.renaming_serial = None;
                                                        }
                                                    });
                                                } else {
                                                    ui.label(
                                                        RichText::new(&saved.nickname)
                                                            .size(13.5)
                                                            .strong()
                                                            .color(pal.text),
                                                    );
                                                }
                                                let transport = live
                                                    .map(|d| d.transport.label())
                                                    .unwrap_or("Offline");
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Desktop {idx} · {} · {transport}",
                                                        saved.serial
                                                    ))
                                                    .size(11.0)
                                                    .color(pal.muted),
                                                );
                                            });

                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button("×")
                                                        .on_hover_text("Remove device")
                                                        .clicked()
                                                    {
                                                        let mut cfg = snap.config.clone();
                                                        cfg.saved_devices
                                                            .retain(|x| x.serial != saved.serial);
                                                        cfg_update = Some(cfg);
                                                    }
                                                    if is_active {
                                                        Frame::new()
                                                            .fill(Color32::from_rgba_unmultiplied(
                                                                16, 185, 129, 44,
                                                            ))
                                                            .corner_radius(CornerRadius::same(6))
                                                            .inner_margin(Margin::symmetric(7, 3))
                                                            .show(ui, |ui| {
                                                                ui.label(
                                                                    RichText::new("ACTIVE")
                                                                        .size(10.5)
                                                                        .strong()
                                                                        .color(pal.ok),
                                                                );
                                                            });
                                                    } else if live.is_some() {
                                                        if ui.small_button("Use").clicked() {
                                                            backend.send(
                                                                WorkerCommand::SelectDevice(Some(
                                                                    saved.serial.clone(),
                                                                )),
                                                            );
                                                        }
                                                    } else if let Some(ep) = &saved.wifi_endpoint {
                                                        if ui.small_button("Connect").clicked() {
                                                            backend.send(
                                                                WorkerCommand::ConnectWifi {
                                                                    endpoint: ep.clone(),
                                                                },
                                                            );
                                                        }
                                                    }
                                                    if ui
                                                        .small_button("Rename")
                                                        .clicked()
                                                    {
                                                        self.renaming_serial =
                                                            Some(saved.serial.clone());
                                                        self.rename_buf = saved.nickname.clone();
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(6.0);
                            }
                        }

                        // Expandable Add New Device / Wireless ADB setup
                        if self.add_device_expanded || snap.devices.is_empty() {
                            ui.add_space(6.0);
                            let usb_dev = snap
                                .devices
                                .iter()
                                .find(|d| d.transport == TransportKind::Usb && d.state.is_ready());
                            Frame::new()
                                .fill(pal.glass_card)
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Switch USB Phone to Wi-Fi")
                                            .strong()
                                            .color(pal.text),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.label("Port:");
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.tcpip_port_input)
                                                .desired_width(60.0),
                                        );
                                        if ui
                                            .add_enabled(
                                                usb_dev.is_some(),
                                                header_action_pill("Enable Wi-Fi", true, pal),
                                            )
                                            .clicked()
                                        {
                                            if let Some(d) = usb_dev {
                                                let port = self
                                                    .tcpip_port_input
                                                    .trim()
                                                    .parse::<u16>()
                                                    .unwrap_or(5555);
                                                backend.send(WorkerCommand::EnableTcpipAndConnect {
                                                    serial: d.serial.clone(),
                                                    port,
                                                });
                                            }
                                        }
                                    });
                                });

                            ui.add_space(8.0);

                            Frame::new()
                                .fill(pal.glass_card)
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Connect Wi-Fi Endpoint")
                                            .strong()
                                            .color(pal.text),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.wifi_connect_input)
                                                .desired_width(185.0)
                                                .hint_text("192.168.1.100:5555"),
                                        );
                                        if ui.button("Connect").clicked() {
                                            backend.send(WorkerCommand::ConnectWifi {
                                                endpoint: self.wifi_connect_input.clone(),
                                            });
                                        }
                                        if ui.button("Drop").clicked() {
                                            backend.send(WorkerCommand::DisconnectWifi {
                                                endpoint: self.wifi_connect_input.clone(),
                                            });
                                        }
                                    });
                                });

                            ui.add_space(8.0);

                            Frame::new()
                                .fill(pal.glass_card)
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Android 11+ Wireless Pairing")
                                            .strong()
                                            .color(pal.text),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.wifi_pair_endpoint)
                                                .desired_width(160.0)
                                                .hint_text("IP:pair_port"),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.wifi_pair_code)
                                                .desired_width(84.0)
                                                .hint_text("6-digit"),
                                        );
                                        if ui.button("Pair").clicked() {
                                            backend.send(WorkerCommand::PairWifi {
                                                endpoint: self.wifi_pair_endpoint.clone(),
                                                code: self.wifi_pair_code.clone(),
                                            });
                                        }
                                    });
                                });
                        }
                    });

                if let Some(cfg) = cfg_update {
                    self.save_config(cfg);
                }

                ui.add_space(8.0);
                Frame::new()
                    .fill(pal.glass_card)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Shortcut: Ctrl + Alt + Left / Right to switch devices")
                                .size(11.0)
                                .color(pal.muted),
                        );
                    });
            },
        );
    }

    fn render_settings_modal(
        &mut self,
        ctx: &egui::Context,
        work_rect: Rect,
        snap: &UiSnapshot,
        pal: &DexPalette,
    ) {
        let w = 620.0_f32.min(work_rect.width() - 40.0);
        let h = (work_rect.height() * 0.88).clamp(380.0, 580.0);
        let pos = Pos2::new(
            work_rect.center().x - w * 0.5,
            work_rect.center().y - h * 0.5,
        );

        let mut cfg = snap.config.clone();
        let mut dirty = false;
        let harbor_now = self.harbor_now();

        show_glass_area(
            ctx,
            "dex_settings_modal",
            egui::Order::Foreground,
            Rect::from_min_size(pos, Vec2::new(w, h)),
            22,
            18.0,
            pal,
            |ui| {

                        let mut close = false;
                        egui::Sides::new().show(
                            ui,
                            |ui| {
                                ui.label(
                                    RichText::new("Android Desk Settings")
                                        .size(17.0)
                                        .strong()
                                        .color(pal.text),
                                );
                            },
                            |ui| {
                                if ui.button("×").clicked() {
                                    close = true;
                                }
                            },
                        );
                        if close {
                            self.overlay = DexOverlay::None;
                        }
                        ui.add_space(10.0);

                        egui::ScrollArea::vertical().show(ui, |ui| {
                            // Desktop Background / Wallpaper Picker
                            Frame::new()
                                .fill(pal.glass_card)
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(14))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Desktop Background")
                                            .strong()
                                            .color(pal.text),
                                    );
                                    ui.label(
                                        RichText::new(
                                            "Pick a built-in wallpaper theme or choose any PNG/JPG image from your computer.",
                                        )
                                        .size(11.5)
                                        .color(pal.muted),
                                    );
                                    ui.add_space(8.0);
                                    ui.horizontal_wrapped(|ui| {
                                        for (id, name) in [
                                            ("default", "DeX Frost"),
                                            ("ocean", "Ocean"),
                                            ("sunset", "Sunset"),
                                            ("aurora", "Aurora"),
                                            ("minimal", "Minimal"),
                                        ] {
                                            let active = cfg.wallpaper_image.is_none()
                                                && cfg.wallpaper_preset == id;
                                            if ui.add(segment_pill(name, active, pal)).clicked() {
                                                cfg.wallpaper_preset = id.to_string();
                                                cfg.wallpaper_image = None;
                                                dirty = true;
                                            }
                                        }
                                    });
                                    ui.add_space(8.0);
                                    ui.horizontal_wrapped(|ui| {
                                        if ui
                                            .add(header_action_pill("Choose Image...", true, pal))
                                            .clicked()
                                        {
                                            let slot = std::sync::Arc::clone(
                                                &self.pending_wallpaper_pick,
                                            );
                                            let ctx_clone = ctx.clone();
                                            std::thread::spawn(move || {
                                                if let Some(path) = pick_wallpaper_image_dialog() {
                                                    if let Ok(mut g) = slot.lock() {
                                                        *g = Some(path);
                                                    }
                                                    ctx_clone.request_repaint();
                                                }
                                            });
                                        }
                                        if let Some(img_path) = cfg.wallpaper_image.clone() {
                                            let short = std::path::Path::new(&img_path)
                                                .file_name()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or(&img_path);
                                            ui.label(
                                                RichText::new(truncate_str(short, 28))
                                                    .size(11.5)
                                                    .color(pal.ok),
                                            );
                                            if ui
                                                .add(header_action_pill("Clear Image", false, pal))
                                                .clicked()
                                            {
                                                cfg.wallpaper_image = None;
                                                dirty = true;
                                            }
                                        }
                                    });
                                    ui.add_space(10.0);
                                    // Glass look: Harbor Settings (Linux, when installed) or this app
                                    if let Some(h) = harbor_now {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("Glass look:")
                                                    .size(12.0)
                                                    .strong()
                                                    .color(pal.text),
                                            );
                                            if ui
                                                .add(segment_pill(
                                                    "Harbor Settings",
                                                    cfg.follow_harbor_glass,
                                                    pal,
                                                ))
                                                .on_hover_text("Use the glass set in Harbor Settings › Personalisation › Glass effects")
                                                .clicked()
                                            {
                                                cfg.follow_harbor_glass = true;
                                                dirty = true;
                                            }
                                            if ui
                                                .add(segment_pill(
                                                    "This app",
                                                    !cfg.follow_harbor_glass,
                                                    pal,
                                                ))
                                                .on_hover_text("Choose Frosted Glass or Solid here")
                                                .clicked()
                                            {
                                                cfg.follow_harbor_glass = false;
                                                dirty = true;
                                            }
                                        });
                                        if cfg.follow_harbor_glass {
                                            let g = h.glass;
                                            let what = if !g.on() {
                                                "Glass off (solid)".to_string()
                                            } else if g.is_lumina() {
                                                format!(
                                                    "Lumina Glass · {} · {}",
                                                    if g.colourful { "Colourful" } else { "Calm" },
                                                    if g.effect == crate::lumina::Effect::Soft { "Soft" } else { "Strong" },
                                                )
                                            } else {
                                                format!("Frosted glass · {}% opacity", g.opacity)
                                            };
                                            ui.add_space(4.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new(format!("Now: {what}"))
                                                        .size(11.5)
                                                        .color(pal.accent),
                                                );
                                                ui.label(
                                                    RichText::new("Change it in Harbor Settings › Personalisation › Glass effects › Per app › Android Desk.")
                                                        .size(11.5)
                                                        .color(pal.muted),
                                                );
                                            });
                                            if ui
                                                .add(header_action_pill("Open Harbor Settings", false, pal))
                                                .clicked()
                                            {
                                                open_harbor_settings();
                                            }
                                        }
                                        ui.add_space(8.0);
                                    }
                                    if harbor_now.is_none() || !cfg.follow_harbor_glass {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("UI Surface:")
                                                .size(12.0)
                                                .strong()
                                                .color(pal.text),
                                        );
                                        if ui
                                            .add(segment_pill("Frosted Glass", cfg.glass_ui, pal))
                                            .clicked()
                                        {
                                            cfg.glass_ui = true;
                                            dirty = true;
                                        }
                                        if ui
                                            .add(segment_pill("Solid", !cfg.glass_ui, pal))
                                            .clicked()
                                        {
                                            cfg.glass_ui = false;
                                            dirty = true;
                                        }
                                    });
                                    if cfg.glass_ui {
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("Glass Opacity:")
                                                    .size(11.5)
                                                    .color(pal.muted),
                                            );
                                            if ui
                                                .add(
                                                    egui::Slider::new(
                                                        &mut cfg.glass_opacity,
                                                        0.35..=0.95,
                                                    )
                                                    .custom_formatter(|v, _| {
                                                        format!("{}%", (v * 100.0).round() as i32)
                                                    }),
                                                )
                                                .changed()
                                            {
                                                dirty = true;
                                            }
                                        });
                                    }
                                    }
                                });

                            ui.add_space(8.0);

                            // App Launch Mode Setting (Standalone Windows vs Tabbed In-App)
                            Frame::new()
                                .fill(pal.glass_card)
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(14))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("App Launch Mode").strong().color(pal.text),
                                    );
                                    ui.label(
                                        RichText::new("Choose whether Android apps open as independent OS windows or embedded tabs inside Android Desk.")
                                            .size(11.5)
                                            .color(pal.muted),
                                    );
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        for mode in [LaunchMode::Standalone, LaunchMode::Tabbed] {
                                            if ui
                                                .add(segment_pill(
                                                    mode.label(),
                                                    cfg.launch_mode == mode,
                                                    pal,
                                                ))
                                                .clicked()
                                            {
                                                cfg.launch_mode = mode;
                                                dirty = true;
                                            }
                                        }
                                    });
                                });

                            ui.add_space(8.0);

                            Frame::new()
                                .fill(pal.glass_card)
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(14))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Display & Stream").strong().color(pal.text),
                                    );
                                    dirty |= ui
                                        .add(
                                            egui::Slider::new(&mut cfg.stream.bitrate_mbps, 2..=40)
                                                .text("Bitrate (Mbps)"),
                                        )
                                        .changed();
                                    dirty |= ui
                                        .add(
                                            egui::Slider::new(&mut cfg.stream.max_fps, 15..=120)
                                                .text("Max FPS"),
                                        )
                                        .changed();
                                    dirty |= ui
                                        .checkbox(&mut cfg.stream.audio, "Forward Android audio")
                                        .changed();
                                    dirty |= ui
                                        .checkbox(
                                            &mut cfg.stream.uhid_keyboard,
                                            "UHID physical keyboard input",
                                        )
                                        .changed();
                                    dirty |= ui
                                        .checkbox(
                                            &mut cfg.stream.stay_awake,
                                            "Keep phone awake while connected",
                                        )
                                        .changed();
                                    dirty |= ui
                                        .checkbox(
                                            &mut cfg.stream.turn_screen_off_on_mirror,
                                            "Turn phone screen off in Full Mirror",
                                        )
                                        .changed();
                                    dirty |= ui
                                        .checkbox(
                                            &mut cfg.stream.keep_vd_content_on_close,
                                            "Keep app alive on phone after closing window",
                                        )
                                        .changed();
                                    dirty |= ui
                                        .checkbox(
                                            &mut cfg.stream.always_on_top,
                                            "Always-on-top app windows",
                                        )
                                        .changed();
                                    dirty |= ui
                                        .checkbox(
                                            &mut cfg.auto_reconnect_wifi,
                                            "Auto-reconnect last Wi-Fi device",
                                        )
                                        .changed();
                                    dirty |= ui
                                        .checkbox(
                                            &mut cfg.show_desktop_widgets,
                                            "Show desktop media player & Google search bar",
                                        )
                                        .changed();
                                });

                            ui.add_space(8.0);

                            Frame::new()
                                .fill(pal.glass_card)
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(14))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Custom Window Size Presets")
                                            .strong()
                                            .color(pal.text),
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_preset_name)
                                                .desired_width(130.0)
                                                .hint_text("Name"),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_preset_w)
                                                .desired_width(54.0),
                                        );
                                        ui.label("×");
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_preset_h)
                                                .desired_width(54.0),
                                        );
                                        ui.label("DPI");
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_preset_dpi)
                                                .desired_width(48.0),
                                        );
                                        if ui.button("Add").clicked() {
                                            if let (Ok(pw), Ok(ph), Ok(dpi)) = (
                                                self.new_preset_w.trim().parse::<u32>(),
                                                self.new_preset_h.trim().parse::<u32>(),
                                                self.new_preset_dpi.trim().parse::<u32>(),
                                            ) {
                                                let name = self.new_preset_name.trim();
                                                if !name.is_empty()
                                                    && pw >= 320
                                                    && ph >= 320
                                                    && dpi >= 80
                                                {
                                                    let id = format!(
                                                        "custom_{}",
                                                        name.to_lowercase()
                                                            .chars()
                                                            .filter(|c| c.is_ascii_alphanumeric())
                                                            .collect::<String>()
                                                    );
                                                    cfg.custom_presets.retain(|p| p.id != id);
                                                    cfg.custom_presets.push(WindowPreset {
                                                        id,
                                                        name: name.to_string(),
                                                        width: pw,
                                                        height: ph,
                                                        dpi,
                                                        builtin: false,
                                                    });
                                                    self.new_preset_name.clear();
                                                    dirty = true;
                                                }
                                            }
                                        }
                                    });
                                    let mut del_id: Option<String> = None;
                                    for p in &cfg.custom_presets {
                                        ui.horizontal(|ui| {
                                            ui.label(format!("{} — {}", p.name, p.summary()));
                                            if ui.small_button("Delete").clicked() {
                                                del_id = Some(p.id.clone());
                                            }
                                        });
                                    }
                                    if let Some(id) = del_id {
                                        cfg.custom_presets.retain(|p| p.id != id);
                                        dirty = true;
                                    }
                                });

                            ui.add_space(8.0);

                            Frame::new()
                                .fill(pal.glass_card)
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(14))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Privacy & About").strong().color(pal.text),
                                    );
                                    dirty |= ui
                                        .checkbox(&mut cfg.count_device, crate::counter::SETTING)
                                        .changed();
                                    ui.label(
                                        RichText::new(crate::counter::SETTING_HINT)
                                            .size(11.5)
                                            .color(pal.muted),
                                    );
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "Android Desk {}",
                                                crate::whatsnew::VERSION
                                            ))
                                            .color(pal.muted),
                                        );
                                        if ui
                                            .add(header_action_pill("What's new", true, pal))
                                            .clicked()
                                        {
                                            self.whats_new =
                                                Some(crate::whatsnew::is_new(cfg.version_seen_at));
                                            self.overlay = DexOverlay::None;
                                        }
                                    });
                                });

                            ui.add_space(8.0);

                            Frame::new()
                                .fill(pal.glass_card)
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(14))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("ADB & scrcpy Engine")
                                            .strong()
                                            .color(pal.text),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "ADB: {} | scrcpy: {}",
                                            snap.tools
                                                .adb_path
                                                .as_ref()
                                                .map(|p| p.display().to_string())
                                                .unwrap_or_else(|| "missing".to_string()),
                                            snap.tools
                                                .scrcpy_version
                                                .as_deref()
                                                .unwrap_or("missing")
                                        ))
                                        .size(11.5)
                                        .color(pal.muted),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.add_sized([88.0, 18.0], egui::Label::new("ADB path:"));
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.adb_override_buf)
                                                .desired_width(320.0)
                                                .hint_text("Auto-detect"),
                                        );
                                    });
                                    ui.horizontal(|ui| {
                                        ui.add_sized([88.0, 18.0], egui::Label::new("scrcpy path:"));
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut self.scrcpy_override_buf,
                                            )
                                            .desired_width(320.0)
                                            .hint_text("Auto-detect"),
                                        );
                                    });
                                    ui.horizontal(|ui| {
                                        if ui.button("Apply Paths").clicked() {
                                            cfg.adb_override =
                                                if self.adb_override_buf.trim().is_empty() {
                                                    None
                                                } else {
                                                    Some(self.adb_override_buf.trim().to_string())
                                                };
                                            cfg.scrcpy_override =
                                                if self.scrcpy_override_buf.trim().is_empty() {
                                                    None
                                                } else {
                                                    Some(self.scrcpy_override_buf.trim().to_string())
                                                };
                                            dirty = true;
                                        }
                                        if ui.button("Re-detect").clicked() {
                                            self.backend.send(WorkerCommand::RedetectTools);
                                        }
                                        ui.checkbox(&mut self.show_logs, "Activity Log");
                                    });
                                    if self.show_logs {
                                        ui.add_space(6.0);
                                        for line in snap.activity_log.iter().rev().take(12) {
                                            ui.label(
                                                RichText::new(line)
                                                    .monospace()
                                                    .size(10.5)
                                                    .color(pal.muted),
                                            );
                                        }
                                    }
                                });
                        });
            },
        );

        if dirty {
            self.save_config(cfg);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn show_glass_area(
    ctx: &egui::Context,
    id: &'static str,
    order: egui::Order,
    rect: Rect,
    radius: u8,
    pad: f32,
    pal: &DexPalette,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Area::new(egui::Id::new(id))
        .fixed_pos(rect.min)
        .order(order)
        .show(ctx, |ui| {
            let (outer, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
            let cr = CornerRadius::same(radius);
            ui.painter().add(pal.shadow.as_shape(outer, cr));
            ui.painter().rect_filled(outer, cr, pal.glass_bg);
            ui.painter()
                .rect_stroke(outer, cr, pal.glass_stroke, egui::StrokeKind::Inside);
            if pal.sheen {
                ui.painter().line_segment(
                    [
                        Pos2::new(outer.left() + radius as f32, outer.top() + 1.0),
                        Pos2::new(outer.right() - radius as f32, outer.top() + 1.0),
                    ],
                    Stroke::new(
                        1.0,
                        Color32::from_rgba_unmultiplied(
                            255,
                            255,
                            255,
                            if pal.dark { 72 } else { 215 },
                        ),
                    ),
                );
            }
            let inner = outer.shrink(pad);
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                ui.set_clip_rect(inner);
                add_contents(ui);
            });
        });
}

#[derive(Clone, Copy)]
enum WindowBtnKind {
    Minimize,
    Maximize,
    Close,
}

/// Circular GNOME / Libadwaita style window buttons matching the user's reference mockup.
fn circular_window_btn(
    ui: &mut egui::Ui,
    kind: WindowBtnKind,
    pal: &DexPalette,
    is_maximized: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let bg = if resp.hovered() {
        match kind {
            WindowBtnKind::Close => Color32::from_rgba_unmultiplied(239, 68, 68, 215),
            _ => pal.win_btn_hover,
        }
    } else {
        pal.win_btn_bg
    };
    let fg = if resp.hovered() && matches!(kind, WindowBtnKind::Close) {
        Color32::WHITE
    } else {
        pal.win_btn_glyph
    };

    let p = ui.painter();
    let c = rect.center();
    p.circle_filled(c, 13.5, bg);
    let st = Stroke::new(1.5, fg);

    match kind {
        WindowBtnKind::Minimize => {
            p.line_segment([Pos2::new(c.x - 4.5, c.y + 2.5), Pos2::new(c.x + 4.5, c.y + 2.5)], st);
        }
        WindowBtnKind::Maximize => {
            if is_maximized {
                // Overlapping restore squares (❐)
                let front = Rect::from_min_size(Pos2::new(c.x - 4.5, c.y - 2.5), Vec2::splat(6.5));
                p.rect_stroke(front, CornerRadius::same(1), st, egui::StrokeKind::Middle);
                let back_top = Pos2::new(c.x - 2.0, c.y - 4.5);
                let back_tr = Pos2::new(c.x + 4.5, c.y - 4.5);
                let back_br = Pos2::new(c.x + 4.5, c.y + 2.0);
                p.line_segment([back_top, back_tr], st);
                p.line_segment([back_tr, back_br], st);
            } else {
                let r = Rect::from_center_size(c, Vec2::splat(8.5));
                p.rect_stroke(r, CornerRadius::same(1), st, egui::StrokeKind::Middle);
            }
        }
        WindowBtnKind::Close => {
            p.line_segment([Pos2::new(c.x - 4.0, c.y - 4.0), Pos2::new(c.x + 4.0, c.y + 4.0)], st);
            p.line_segment([Pos2::new(c.x + 4.0, c.y - 4.0), Pos2::new(c.x - 4.0, c.y + 4.0)], st);
        }
    }
    resp
}

fn circular_theme_btn(ui: &mut egui::Ui, pal: &DexPalette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let bg = if resp.hovered() {
        pal.win_btn_hover
    } else {
        pal.win_btn_bg
    };
    let p = ui.painter();
    let c = rect.center();
    p.circle_filled(c, 13.5, bg);
    let st = Stroke::new(1.5, pal.win_btn_glyph);
    if pal.dark {
        // Sun icon
        p.circle_stroke(c, 3.6, st);
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            let (s, cs) = a.sin_cos();
            p.line_segment(
                [
                    Pos2::new(c.x + cs * 5.6, c.y + s * 5.6),
                    Pos2::new(c.x + cs * 7.4, c.y + s * 7.4),
                ],
                st,
            );
        }
    } else {
        // Crescent moon
        p.circle_filled(c, 5.2, pal.win_btn_glyph);
        p.circle_filled(Pos2::new(c.x + 2.6, c.y - 1.8), 4.6, bg);
    }
    resp
}

#[derive(Clone, Copy)]
enum NavGlyph {
    Back,
    Home,
    Recents,
}

fn dock_nav_btn(ui: &mut egui::Ui, kind: NavGlyph, pal: &DexPalette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    if resp.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(10), pal.accent);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(10), pal.pill_hover);
    }
    let p = ui.painter();
    let c = rect.center();
    let fg = if resp.is_pointer_button_down_on() {
        Color32::WHITE
    } else {
        pal.text
    };
    let st = Stroke::new(1.7, fg);
    match kind {
        NavGlyph::Back => {
            p.line_segment([Pos2::new(c.x + 2.5, c.y - 5.0), Pos2::new(c.x - 3.0, c.y)], st);
            p.line_segment([Pos2::new(c.x - 3.0, c.y), Pos2::new(c.x + 2.5, c.y + 5.0)], st);
        }
        NavGlyph::Home => {
            p.circle_stroke(c, 5.2, st);
        }
        NavGlyph::Recents => {
            let r = Rect::from_center_size(c, Vec2::splat(10.0));
            p.rect_stroke(r, CornerRadius::same(2), st, egui::StrokeKind::Middle);
        }
    }
    resp
}

#[derive(Clone, Copy)]
enum TrayGlyph {
    Phone,
    Sms,
    Wifi,
    Sliders,
    Bell,
    Gear,
}

fn dock_tray_icon_btn(
    ui: &mut egui::Ui,
    kind: TrayGlyph,
    active: bool,
    badge: Option<usize>,
    pal: &DexPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    let bg = if active {
        pal.accent
    } else if resp.hovered() {
        pal.pill_hover
    } else {
        pal.pill_bg
    };
    let fg = if active { Color32::WHITE } else { pal.text };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(11), bg);
    let c = rect.center();
    let st = Stroke::new(1.6, fg);

    match kind {
        TrayGlyph::Phone => {
            // Crisp handset glyph
            let pts = vec![
                Pos2::new(c.x - 5.5, c.y - 5.0),
                Pos2::new(c.x - 2.5, c.y - 6.0),
                Pos2::new(c.x - 1.0, c.y - 2.5),
                Pos2::new(c.x - 2.5, c.y - 1.0),
                Pos2::new(c.x + 1.0, c.y + 2.5),
                Pos2::new(c.x + 2.5, c.y + 1.0),
                Pos2::new(c.x + 6.0, c.y + 2.5),
                Pos2::new(c.x + 5.0, c.y + 5.5),
                Pos2::new(c.x + 1.0, c.y + 5.5),
                Pos2::new(c.x - 5.5, c.y - 1.0),
                Pos2::new(c.x - 5.5, c.y - 5.0),
            ];
            p.add(egui::Shape::line(pts, st));
        }
        TrayGlyph::Sms => {
            let bubble = Rect::from_center_size(Pos2::new(c.x, c.y - 1.0), Vec2::new(13.0, 10.0));
            p.rect_stroke(bubble, CornerRadius::same(3), st, egui::StrokeKind::Middle);
            p.line_segment(
                [Pos2::new(c.x - 3.5, c.y + 4.0), Pos2::new(c.x - 5.5, c.y + 7.0)],
                st,
            );
            p.line_segment(
                [Pos2::new(c.x - 5.5, c.y + 7.0), Pos2::new(c.x - 0.5, c.y + 4.0)],
                st,
            );
        }
        TrayGlyph::Wifi => {
            p.circle_filled(Pos2::new(c.x, c.y + 4.5), 1.6, fg);
            paint_arc(p, Pos2::new(c.x, c.y + 4.5), 5.0, -2.4, -0.74, st);
            paint_arc(p, Pos2::new(c.x, c.y + 4.5), 9.0, -2.35, -0.79, st);
        }
        TrayGlyph::Sliders => {
            for (dy, knob_x) in [(-4.0, -2.5), (0.0, 3.0), (4.0, -1.0)] {
                p.line_segment([Pos2::new(c.x - 6.5, c.y + dy), Pos2::new(c.x + 6.5, c.y + dy)], st);
                p.circle_filled(Pos2::new(c.x + knob_x, c.y + dy), 2.1, fg);
            }
        }
        TrayGlyph::Bell => {
            let body = Rect::from_center_size(Pos2::new(c.x, c.y - 0.5), Vec2::new(9.5, 10.5));
            p.rect_stroke(body, CornerRadius::same(4), st, egui::StrokeKind::Middle);
            p.line_segment([Pos2::new(c.x - 6.5, c.y + 4.8), Pos2::new(c.x + 6.5, c.y + 4.8)], st);
            p.circle_filled(Pos2::new(c.x, c.y + 6.5), 1.4, fg);
        }
        TrayGlyph::Gear => {
            p.circle_stroke(c, 4.2, st);
            for i in 0..6 {
                let a = i as f32 * std::f32::consts::FRAC_PI_3;
                let (s, cs) = a.sin_cos();
                p.line_segment(
                    [
                        Pos2::new(c.x + cs * 5.4, c.y + s * 5.4),
                        Pos2::new(c.x + cs * 7.2, c.y + s * 7.2),
                    ],
                    st,
                );
            }
        }
    }

    if let Some(count) = badge {
        let bpos = Pos2::new(rect.right() - 5.0, rect.top() + 5.0);
        p.circle_filled(bpos, 6.5, pal.accent);
        let txt = if count > 9 {
            "9+".to_string()
        } else {
            count.to_string()
        };
        p.text(
            bpos,
            egui::Align2::CENTER_CENTER,
            txt,
            egui::FontId::proportional(8.5),
            Color32::WHITE,
        );
    }

    resp
}

fn paint_arc(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    start_rad: f32,
    end_rad: f32,
    stroke: Stroke,
) {
    let steps = 10;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = start_rad + (end_rad - start_rad) * t;
            Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius)
        })
        .collect();
    painter.add(egui::Shape::line(pts, stroke));
}

fn paint_search_glyph(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
    let c = Pos2::new(r.center().x - 1.5, r.center().y - 1.5);
    let st = Stroke::new(1.6, color);
    ui.painter().circle_stroke(c, 4.5, st);
    ui.painter()
        .line_segment([Pos2::new(c.x + 3.4, c.y + 3.4), Pos2::new(c.x + 6.8, c.y + 6.8)], st);
}

fn header_action_pill<'a>(label: &'a str, primary: bool, pal: &DexPalette) -> egui::Button<'a> {
    egui::Button::new(
        RichText::new(label)
            .size(12.0)
            .color(if primary { Color32::WHITE } else { pal.text }),
    )
    .min_size(Vec2::new(0.0, 28.0))
    .corner_radius(CornerRadius::same(14))
    .fill(if primary { pal.accent } else { pal.pill_bg })
}

fn segment_pill<'a>(label: &'a str, active: bool, pal: &DexPalette) -> egui::Button<'a> {
    egui::Button::new(
        RichText::new(label)
            .size(12.0)
            .color(if active { Color32::WHITE } else { pal.text }),
    )
    .min_size(Vec2::new(0.0, 28.0))
    .corner_radius(CornerRadius::same(14))
    .fill(if active { pal.accent } else { pal.pill_bg })
}

fn handle_frameless_resize(ctx: &egui::Context, rect: Rect) {
    let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if is_max {
        return;
    }
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let m = 6.0;
    let left = pos.x <= rect.left() + m;
    let right = pos.x >= rect.right() - m;
    let top = pos.y <= rect.top() + m;
    let bottom = pos.y >= rect.bottom() - m;

    let dir = match (left, right, top, bottom) {
        (true, _, true, _) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe)),
        (_, true, true, _) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw)),
        (true, _, _, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw)),
        (_, true, _, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe)),
        (true, _, _, _) => Some((ResizeDirection::West, CursorIcon::ResizeHorizontal)),
        (_, true, _, _) => Some((ResizeDirection::East, CursorIcon::ResizeHorizontal)),
        (_, _, true, _) => Some((ResizeDirection::North, CursorIcon::ResizeVertical)),
        (_, _, _, true) => Some((ResizeDirection::South, CursorIcon::ResizeVertical)),
        _ => None,
    };

    if let Some((resize_dir, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(resize_dir));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn app_group_icon_slot(
    textures: &HashMap<String, TextureHandle>,
    ui: &mut egui::Ui,
    package: &str,
    label: &str,
    size: f32,
    is_active: bool,
    is_running: bool,
    notif_count: usize,
    pal: &DexPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let draw_rect = if resp.hovered() {
        rect.expand(1.5)
    } else {
        rect
    };

    if let Some(tex) = textures.get(package) {
        ui.painter().image(
            tex.id(),
            draw_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        let bg = color_from_package(package);
        ui.painter()
            .rect_filled(draw_rect, CornerRadius::same(11), bg);
        let initials: String = label
            .split_whitespace()
            .take(2)
            .filter_map(|w| w.chars().next())
            .collect::<String>()
            .to_uppercase();
        ui.painter().text(
            draw_rect.center(),
            egui::Align2::CENTER_CENTER,
            if initials.is_empty() { "A" } else { &initials },
            egui::FontId::proportional(size * 0.40),
            Color32::WHITE,
        );
    }

    // Ubuntu Dash-to-Panel style indicator underneath the icon:
    // wide blue pill bar when active, compact blue dot when running in background.
    if is_active {
        let bar = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.bottom() + 4.0),
            Vec2::new(16.0, 3.2),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(2), pal.accent);
    } else if is_running {
        let dot = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.bottom() + 4.0),
            Vec2::new(6.0, 3.2),
        );
        ui.painter()
            .rect_filled(dot, CornerRadius::same(2), pal.accent);
    }

    // Red circular notification badge (matching the tablet dock screenshot!)
    if notif_count > 0 {
        let badge_c = Pos2::new(draw_rect.right() - 2.0, draw_rect.top() + 2.0);
        ui.painter()
            .circle_filled(badge_c, 7.5, Color32::from_rgb(239, 68, 68));
        let txt = if notif_count > 9 {
            "9+".to_string()
        } else {
            notif_count.to_string()
        };
        ui.painter().text(
            badge_c,
            egui::Align2::CENTER_CENTER,
            txt,
            egui::FontId::proportional(9.5),
            Color32::WHITE,
        );
    }

    resp
}

fn draw_app_icon_map(
    textures: &HashMap<String, TextureHandle>,
    ui: &mut egui::Ui,
    package: &str,
    label: &str,
    size: f32,
    radius: u8,
) {
    if let Some(tex) = textures.get(package) {
        ui.add(
            egui::Image::new(egui::load::SizedTexture::new(tex.id(), Vec2::splat(size)))
                .corner_radius(CornerRadius::same(radius)),
        );
    } else {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        let bg = color_from_package(package);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius), bg);
        let initials: String = label
            .split_whitespace()
            .take(2)
            .filter_map(|w| w.chars().next())
            .collect::<String>()
            .to_uppercase();
        let glyph = if initials.is_empty() {
            "A".to_string()
        } else {
            initials
        };
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            glyph,
            egui::FontId::proportional(size * 0.40),
            Color32::WHITE,
        );
    }
}

fn render_floating_toast(
    ctx: &egui::Context,
    full_rect: Rect,
    toast: &StatusToast,
    pal: &DexPalette,
) {
    let accent = match toast.kind {
        ToastKind::Success => pal.ok,
        ToastKind::Error => pal.err,
        ToastKind::Info => pal.accent,
    };
    egui::Area::new(egui::Id::new("dex_toast"))
        .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 56.0))
        .order(egui::Order::Tooltip)
        .show(ctx, |ui| {
            let max_w = (full_rect.width() * 0.65).max(260.0);
            Frame::new()
                .fill(pal.glass_bg)
                .stroke(Stroke::new(1.2, accent))
                .corner_radius(CornerRadius::same(16))
                .shadow(pal.shadow)
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.set_max_width(max_w);
                    ui.label(RichText::new(&toast.message).size(12.5).color(accent));
                });
        });
}

fn paint_dex_wallpaper(
    painter: &egui::Painter,
    rect: Rect,
    dark: bool,
    preset: &str,
    custom_tex: Option<&TextureHandle>,
    lumina: Option<LuminaLook>,
) {
    if let Some(look) = lumina {
        // Lumina Glass needs its coloured backdrop; a picked photo still wins,
        // under a faint lavender veil so the glass reads the same.
        if custom_tex.is_none() {
            paint_lumina_backdrop(painter, rect, dark, look);
            return;
        }
    }
    if let Some(tex) = custom_tex {
        let [tw, th] = tex.size();
        if tw > 0 && th > 0 && rect.width() > 0.0 && rect.height() > 0.0 {
            let img_aspect = tw as f32 / th as f32;
            let rect_aspect = rect.width() / rect.height();
            let uv = if img_aspect > rect_aspect {
                let keep = rect_aspect / img_aspect;
                let pad = (1.0 - keep) * 0.5;
                Rect::from_min_max(Pos2::new(pad, 0.0), Pos2::new(1.0 - pad, 1.0))
            } else {
                let keep = img_aspect / rect_aspect;
                let pad = (1.0 - keep) * 0.5;
                Rect::from_min_max(Pos2::new(0.0, pad), Pos2::new(1.0, 1.0 - pad))
            };
            painter.image(tex.id(), rect, uv, Color32::WHITE);
            // Subtle readability scrim so desktop text & dock stay crisp over bright/busy photos
            let scrim = match (lumina.is_some(), dark) {
                (true, true) => Color32::from_rgba_unmultiplied(20, 16, 40, 96),
                (true, false) => Color32::from_rgba_unmultiplied(232, 218, 255, 70),
                (false, true) => Color32::from_rgba_unmultiplied(6, 10, 20, 72),
                (false, false) => Color32::from_rgba_unmultiplied(245, 248, 255, 42),
            };
            painter.rect_filled(rect, CornerRadius::ZERO, scrim);
            return;
        }
    }

    let bands = 32;
    let band_h = rect.height() / bands as f32;
    let (top_c, mid_c, bot_c) = match (preset, dark) {
        ("ocean", true) => (
            [4.0_f32, 24.0, 44.0],
            [8.0_f32, 54.0, 76.0],
            [5.0_f32, 18.0, 34.0],
        ),
        ("ocean", false) => (
            [216.0_f32, 243.0, 252.0],
            [236.0_f32, 250.0, 255.0],
            [205.0_f32, 236.0, 248.0],
        ),
        ("sunset", true) => (
            [28.0_f32, 14.0, 38.0],
            [62.0_f32, 24.0, 56.0],
            [18.0_f32, 12.0, 30.0],
        ),
        ("sunset", false) => (
            [255.0_f32, 234.0, 224.0],
            [255.0_f32, 244.0, 236.0],
            [244.0_f32, 226.0, 246.0],
        ),
        ("aurora", true) => (
            [6.0_f32, 24.0, 22.0],
            [12.0_f32, 48.0, 46.0],
            [6.0_f32, 16.0, 24.0],
        ),
        ("aurora", false) => (
            [220.0_f32, 248.0, 238.0],
            [240.0_f32, 253.0, 248.0],
            [218.0_f32, 242.0, 248.0],
        ),
        ("minimal", true) => (
            [10.0_f32, 12.0, 16.0],
            [12.0_f32, 14.0, 18.0],
            [8.0_f32, 10.0, 14.0],
        ),
        ("minimal", false) => (
            [246.0_f32, 248.0, 251.0],
            [249.0_f32, 250.0, 252.0],
            [242.0_f32, 245.0, 249.0],
        ),
        (_, true) => (
            [7.0_f32, 11.0, 22.0],
            [14.0_f32, 23.0, 46.0],
            [6.0_f32, 9.0, 18.0],
        ),
        (_, false) => (
            [236.0_f32, 242.0, 252.0],
            [247.0_f32, 250.0, 255.0],
            [230.0_f32, 238.0, 250.0],
        ),
    };

    for i in 0..bands {
        let t = i as f32 / (bands - 1) as f32;
        let c = if t < 0.5 {
            lerp_rgb(top_c, mid_c, t * 2.0)
        } else {
            lerp_rgb(mid_c, bot_c, (t - 0.5) * 2.0)
        };
        let r = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + i as f32 * band_h),
            Pos2::new(rect.right(), rect.top() + (i + 1) as f32 * band_h + 1.0),
        );
        painter.rect_filled(r, CornerRadius::ZERO, c);
    }

    if preset == "minimal" {
        return;
    }

    // Layered soft mesh glow matching the active wallpaper preset
    let orbs = match (preset, dark) {
        ("ocean", _) => [
            (0.82, 0.22, 0.44, Color32::from_rgba_unmultiplied(6, 182, 212, 28)),
            (0.76, 0.30, 0.26, Color32::from_rgba_unmultiplied(59, 130, 246, 22)),
            (0.18, 0.80, 0.38, Color32::from_rgba_unmultiplied(20, 184, 166, 22)),
        ],
        ("sunset", _) => [
            (0.82, 0.22, 0.44, Color32::from_rgba_unmultiplied(249, 115, 22, 28)),
            (0.76, 0.30, 0.26, Color32::from_rgba_unmultiplied(236, 72, 153, 24)),
            (0.18, 0.80, 0.38, Color32::from_rgba_unmultiplied(139, 92, 246, 22)),
        ],
        ("aurora", _) => [
            (0.82, 0.22, 0.44, Color32::from_rgba_unmultiplied(16, 185, 129, 28)),
            (0.76, 0.30, 0.26, Color32::from_rgba_unmultiplied(6, 182, 212, 22)),
            (0.18, 0.80, 0.38, Color32::from_rgba_unmultiplied(52, 211, 153, 20)),
        ],
        (_, true) => [
            (0.82, 0.22, 0.44, Color32::from_rgba_unmultiplied(59, 130, 246, 26)),
            (0.76, 0.30, 0.26, Color32::from_rgba_unmultiplied(99, 102, 241, 22)),
            (0.18, 0.80, 0.38, Color32::from_rgba_unmultiplied(14, 165, 233, 18)),
        ],
        (_, false) => [
            (0.82, 0.22, 0.44, Color32::from_rgba_unmultiplied(59, 130, 246, 20)),
            (0.76, 0.30, 0.26, Color32::from_rgba_unmultiplied(129, 140, 248, 16)),
            (0.18, 0.80, 0.38, Color32::from_rgba_unmultiplied(56, 189, 248, 16)),
        ],
    };
    for (fx, fy, fr, col) in orbs {
        painter.circle_filled(
            Pos2::new(rect.left() + rect.width() * fx, rect.top() + rect.height() * fy),
            rect.height() * fr,
            col,
        );
    }
}

fn pick_wallpaper_image_dialog() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = std::process::Command::new("zenity")
            .args([
                "--file-selection",
                "--title=Choose Desktop Background",
                "--file-filter=Images | *.png *.jpg *.jpeg *.PNG *.JPG *.JPEG",
            ])
            .output()
        {
            if out.status.success() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !p.is_empty() {
                    return Some(p);
                }
            }
        }
        if let Ok(out) = std::process::Command::new("kdialog")
            .args(["--getopenfilename", ".", "*.png *.jpg *.jpeg|Images"])
            .output()
        {
            if out.status.success() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !p.is_empty() {
                    return Some(p);
                }
            }
        }
        None
    }
    #[cfg(windows)]
    {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.OpenFileDialog
$dlg.Title = 'Choose Desktop Background'
$dlg.Filter = 'Images (*.png;*.jpg;*.jpeg)|*.png;*.jpg;*.jpeg'
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $dlg.FileName }
"#;
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", script])
            .output()
            .ok()?;
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !p.is_empty() {
                return Some(p);
            }
        }
        None
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> Color32 {
    Color32::from_rgb(
        (a[0] + (b[0] - a[0]) * t) as u8,
        (a[1] + (b[1] - a[1]) * t) as u8,
        (a[2] + (b[2] - a[2]) * t) as u8,
    )
}

fn color_from_package(pkg: &str) -> Color32 {
    let palette = [
        Color32::from_rgb(37, 99, 235),
        Color32::from_rgb(16, 185, 129),
        Color32::from_rgb(124, 58, 237),
        Color32::from_rgb(234, 88, 12),
        Color32::from_rgb(219, 39, 119),
        Color32::from_rgb(14, 165, 233),
        Color32::from_rgb(202, 138, 4),
        Color32::from_rgb(79, 70, 229),
    ];
    let hash = pkg
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    palette[hash % palette.len()]
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{taken}…")
    } else {
        taken
    }
}

#[derive(Clone, Copy)]
enum MediaGlyph {
    Prev,
    Play,
    Pause,
    Next,
}

fn media_ctrl_btn(ui: &mut egui::Ui, kind: MediaGlyph, primary: bool) -> egui::Response {
    let size = if primary { 36.0 } else { 28.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let p = ui.painter();
    let c = rect.center();

    if primary {
        let bg = if resp.hovered() {
            Color32::from_rgb(216, 194, 255)
        } else {
            Color32::from_rgb(203, 179, 252) // One UI lavender circle
        };
        p.circle_filled(c, size * 0.5, bg);
    } else if resp.hovered() {
        p.circle_filled(
            c,
            size * 0.5,
            Color32::from_rgba_unmultiplied(255, 255, 255, 28),
        );
    }

    let fg = if primary {
        Color32::from_rgb(20, 18, 32)
    } else {
        Color32::WHITE
    };

    match kind {
        MediaGlyph::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - 4.0, c.y - 6.0),
                    Pos2::new(c.x - 4.0, c.y + 6.0),
                    Pos2::new(c.x + 6.5, c.y),
                ],
                fg,
                Stroke::NONE,
            ));
        }
        MediaGlyph::Pause => {
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - 3.2, c.y), Vec2::new(3.0, 12.0)),
                CornerRadius::same(1),
                fg,
            );
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + 3.2, c.y), Vec2::new(3.0, 12.0)),
                CornerRadius::same(1),
                fg,
            );
        }
        MediaGlyph::Prev => {
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - 5.0, c.y), Vec2::new(2.2, 10.5)),
                CornerRadius::same(1),
                fg,
            );
            p.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x + 5.5, c.y - 5.2),
                    Pos2::new(c.x + 5.5, c.y + 5.2),
                    Pos2::new(c.x - 2.5, c.y),
                ],
                fg,
                Stroke::NONE,
            ));
        }
        MediaGlyph::Next => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - 5.5, c.y - 5.2),
                    Pos2::new(c.x - 5.5, c.y + 5.2),
                    Pos2::new(c.x + 2.5, c.y),
                ],
                fg,
                Stroke::NONE,
            ));
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + 5.0, c.y), Vec2::new(2.2, 10.5)),
                CornerRadius::same(1),
                fg,
            );
        }
    }

    resp
}

#[derive(Clone, Copy)]
enum QsGlyph {
    Wifi,
    Bluetooth,
    Mute,
    Signal,
    Airplane,
    Rotate,
    Pin,
    Screen,
    Record,
}

fn oneui_wide_pill(
    ui: &mut egui::Ui,
    width: f32,
    title: &str,
    sub: &str,
    active: bool,
    glyph: QsGlyph,
    pal: &DexPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 56.0), Sense::click());
    let bg = if resp.hovered() {
        pal.pill_hover
    } else {
        pal.glass_card
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(28), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(28),
        pal.glass_stroke,
        egui::StrokeKind::Inside,
    );

    let circle_center = Pos2::new(rect.left() + 28.0, rect.center().y);
    let (circ_bg, icon_fg) = if active {
        (Color32::WHITE, Color32::from_rgb(17, 24, 39))
    } else {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, if pal.dark { 22 } else { 36 }),
            pal.text,
        )
    };
    p.circle_filled(circle_center, 18.0, circ_bg);
    paint_qs_glyph(p, circle_center, glyph, icon_fg);

    p.text(
        Pos2::new(rect.left() + 56.0, rect.center().y - 7.5),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(13.0),
        pal.text,
    );
    p.text(
        Pos2::new(rect.left() + 56.0, rect.center().y + 8.5),
        egui::Align2::LEFT_CENTER,
        sub,
        egui::FontId::proportional(11.0),
        pal.muted,
    );
    resp
}

fn oneui_circle_tile(
    ui: &mut egui::Ui,
    cell_w: f32,
    label: &str,
    active: bool,
    glyph: QsGlyph,
    pal: &DexPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(cell_w, 72.0), Sense::click());
    let p = ui.painter();
    let circle_c = Pos2::new(rect.center().x, rect.top() + 26.0);

    let (circ_bg, icon_fg) = if active {
        if matches!(glyph, QsGlyph::Record) {
            (Color32::from_rgb(239, 68, 68), Color32::WHITE)
        } else {
            (Color32::WHITE, Color32::from_rgb(17, 24, 39))
        }
    } else if resp.hovered() {
        (pal.pill_hover, pal.text)
    } else {
        (pal.glass_card, pal.text)
    };
    p.circle_filled(circle_c, 23.0, circ_bg);
    paint_qs_glyph(p, circle_c, glyph, icon_fg);

    p.text(
        Pos2::new(rect.center().x, rect.bottom() - 10.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.0),
        pal.text,
    );
    resp
}

fn paint_qs_glyph(p: &egui::Painter, c: Pos2, glyph: QsGlyph, fg: Color32) {
    let st = Stroke::new(1.7, fg);
    match glyph {
        QsGlyph::Wifi => {
            p.circle_filled(Pos2::new(c.x, c.y + 5.0), 1.8, fg);
            paint_arc(p, Pos2::new(c.x, c.y + 5.0), 5.5, -2.4, -0.74, st);
            paint_arc(p, Pos2::new(c.x, c.y + 5.0), 9.8, -2.35, -0.79, st);
        }
        QsGlyph::Bluetooth => {
            let pts = vec![
                Pos2::new(c.x - 4.0, c.y - 3.5),
                Pos2::new(c.x + 4.0, c.y + 3.5),
                Pos2::new(c.x, c.y + 7.5),
                Pos2::new(c.x, c.y - 7.5),
                Pos2::new(c.x + 4.0, c.y - 3.5),
                Pos2::new(c.x - 4.0, c.y + 3.5),
            ];
            p.add(egui::Shape::line(pts, st));
        }
        QsGlyph::Mute => {
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - 4.0, c.y), Vec2::new(4.0, 6.0)),
                CornerRadius::same(1),
                fg,
            );
            p.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - 2.0, c.y - 3.0),
                    Pos2::new(c.x + 3.5, c.y - 7.0),
                    Pos2::new(c.x + 3.5, c.y + 7.0),
                    Pos2::new(c.x - 2.0, c.y + 3.0),
                ],
                fg,
                Stroke::NONE,
            ));
        }
        QsGlyph::Signal => {
            for (i, h) in [4.0, 7.5, 11.0, 14.5].iter().enumerate() {
                let x = c.x - 6.0 + i as f32 * 4.0;
                p.line_segment(
                    [Pos2::new(x, c.y + 7.0), Pos2::new(x, c.y + 7.0 - h)],
                    Stroke::new(2.2, fg),
                );
            }
        }
        QsGlyph::Airplane => {
            p.line_segment([Pos2::new(c.x, c.y - 7.5), Pos2::new(c.x, c.y + 7.5)], Stroke::new(2.2, fg));
            p.line_segment([Pos2::new(c.x - 7.5, c.y + 1.0), Pos2::new(c.x + 7.5, c.y + 1.0)], Stroke::new(2.2, fg));
            p.line_segment([Pos2::new(c.x - 3.5, c.y + 6.5), Pos2::new(c.x + 3.5, c.y + 6.5)], Stroke::new(1.8, fg));
        }
        QsGlyph::Rotate => {
            paint_arc(p, c, 6.5, -2.5, 0.4, st);
            paint_arc(p, c, 6.5, 0.7, 3.4, st);
        }
        QsGlyph::Pin => {
            p.circle_stroke(Pos2::new(c.x, c.y - 2.5), 4.8, st);
            p.circle_filled(Pos2::new(c.x, c.y - 2.5), 1.8, fg);
            p.line_segment([Pos2::new(c.x - 3.5, c.y + 1.0), Pos2::new(c.x, c.y + 7.5)], st);
            p.line_segment([Pos2::new(c.x + 3.5, c.y + 1.0), Pos2::new(c.x, c.y + 7.5)], st);
        }
        QsGlyph::Screen => {
            let r = Rect::from_center_size(Pos2::new(c.x, c.y - 1.5), Vec2::new(14.0, 9.5));
            p.rect_stroke(r, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            p.line_segment([Pos2::new(c.x - 4.0, c.y + 6.0), Pos2::new(c.x + 4.0, c.y + 6.0)], st);
        }
        QsGlyph::Record => {
            p.circle_stroke(c, 7.0, st);
            p.circle_filled(c, 3.6, fg);
        }
    }
}

fn paint_google_g_logo(p: &egui::Painter, c: Pos2, r: f32) {
    let w = 2.9;
    // Red (top-left to top-right)
    paint_arc(p, c, r, -2.55, -0.58, Stroke::new(w, Color32::from_rgb(234, 67, 53)));
    // Yellow (left)
    paint_arc(p, c, r, 2.55, 3.74, Stroke::new(w, Color32::from_rgb(251, 188, 5)));
    // Green (bottom)
    paint_arc(p, c, r, 0.65, 2.55, Stroke::new(w, Color32::from_rgb(52, 168, 83)));
    // Blue (right arc + horizontal bar)
    paint_arc(p, c, r, -0.05, 0.72, Stroke::new(w, Color32::from_rgb(66, 133, 244)));
    p.line_segment(
        [Pos2::new(c.x + 0.5, c.y + 0.4), Pos2::new(c.x + r + 0.6, c.y + 0.4)],
        Stroke::new(w, Color32::from_rgb(66, 133, 244)),
    );
}

// ---------------------------------------------------------------------------
// Lumina Glass (Harbor Settings › Personalisation › Glass effects)
// Spec: ~/Music/apps/glass-theme/PLANNER-SPEC.md, palette v3 "Planner Glass":
// one violet-indigo hue family, translucent white cards with a white rim and a
// bright top edge over a lavender → periwinkle backdrop, indigo shadows.
// ---------------------------------------------------------------------------

/// Lumina options that change how a frame is painted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct LuminaLook {
    /// Glass effect Soft: flat frosted (no sheen, faint rim, almost no shadow).
    soft: bool,
    /// Lumina Colourful's three colours; None = Calm (indigo).
    colours: Option<[[u8; 3]; 3]>,
    /// Colourful backdrop tint, percent 20-100.
    intensity: u8,
}

/// What `apply_theme_if_needed` last applied.
type ThemeKey = (bool, Option<LuminaLook>);

/// The glass one frame paints with: Harbor Settings' (when it is on this
/// computer and the app follows it) or the app's own Frosted Glass setting.
#[derive(Clone, Copy, Debug)]
struct GlassLook {
    on: bool,
    /// The app's own opacity scale, 0.35-0.95.
    opacity: f32,
    lumina: Option<LuminaLook>,
}

impl GlassLook {
    fn new(cfg: &PersistedConfig, harbor: Option<crate::lumina::HarborGlass>) -> Self {
        match harbor {
            Some(h) if cfg.follow_harbor_glass => {
                let g = h.glass;
                // Harbor's 10-100 % onto the app's 35-95 % slider range
                let mut opacity = 0.35 + (g.opacity.saturating_sub(10) as f32 / 90.0) * 0.60;
                if g.effect == crate::lumina::Effect::Soft {
                    opacity = (0.5 + opacity * 0.5).min(0.95);
                }
                GlassLook {
                    on: g.on(),
                    opacity,
                    lumina: g.is_lumina().then_some(LuminaLook {
                        soft: g.effect == crate::lumina::Effect::Soft,
                        colours: h.colours,
                        intensity: g.intensity,
                    }),
                }
            }
            _ => GlassLook {
                on: cfg.glass_ui,
                opacity: cfg.glass_opacity,
                lumina: None,
            },
        }
    }
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Lumina's accent: indigo, or the middle colour of a Colourful set.
fn lumina_accent(look: LuminaLook) -> Color32 {
    match look.colours {
        Some([_, [r, g, b], _]) => Color32::from_rgb(r, g, b),
        None => Color32::from_rgb(0x63, 0x66, 0xf1),
    }
}

fn lumina_visuals(dark: bool, look: LuminaLook) -> egui::Visuals {
    let accent = lumina_accent(look);
    let mut v = if dark {
        let mut v = egui::Visuals::dark();
        v.panel_fill = Color32::from_rgb(27, 31, 69);
        v.window_fill = rgba(24, 21, 48, 0.94);
        v.extreme_bg_color = rgba(255, 255, 255, 0.06);
        v.faint_bg_color = rgba(255, 255, 255, 0.04);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(0xee, 0xed, 0xf9));
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, rgba(255, 255, 255, 0.07));
        for (w, a) in [
            (&mut v.widgets.inactive, 0.08),
            (&mut v.widgets.hovered, 0.14),
            (&mut v.widgets.open, 0.14),
        ] {
            w.bg_fill = rgba(255, 255, 255, a);
            w.weak_bg_fill = rgba(255, 255, 255, a);
            w.bg_stroke = Stroke::new(1.0, rgba(255, 255, 255, 0.14));
            w.fg_stroke = Stroke::new(1.0, Color32::from_rgb(0xd4, 0xd0, 0xff));
        }
        v.selection.bg_fill = Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            110,
        );
        v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(0xa5, 0xb4, 0xfc));
        v.hyperlink_color = Color32::from_rgb(0xa5, 0xb4, 0xfc);
        v
    } else {
        let mut v = egui::Visuals::light();
        v.panel_fill = Color32::from_rgb(220, 224, 255);
        v.window_fill = rgba(255, 255, 255, 0.94);
        v.extreme_bg_color = rgba(255, 255, 255, 0.55);
        v.faint_bg_color = rgba(255, 255, 255, 0.35);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(0x1e, 0x1b, 0x3a));
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, rgba(99, 102, 241, 0.10));
        for (w, a) in [
            (&mut v.widgets.inactive, 0.50),
            (&mut v.widgets.hovered, 0.80),
            (&mut v.widgets.open, 0.80),
        ] {
            w.bg_fill = rgba(255, 255, 255, a);
            w.weak_bg_fill = rgba(255, 255, 255, a);
            w.bg_stroke = Stroke::new(1.0, rgba(255, 255, 255, 0.90));
            w.fg_stroke = Stroke::new(1.0, Color32::from_rgb(0x43, 0x38, 0xca));
        }
        v.selection.bg_fill = Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            60,
        );
        v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(0x4f, 0x46, 0xe5));
        v.hyperlink_color = Color32::from_rgb(0x4f, 0x46, 0xe5);
        v
    };
    v.widgets.active.bg_fill = accent;
    v.widgets.active.weak_bg_fill = accent;
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.slider_trailing_fill = true;
    v.window_stroke = Stroke::new(1.0, if dark { rgba(255, 255, 255, 0.13) } else { rgba(255, 255, 255, 0.85) });
    v.window_shadow = if dark {
        Shadow { offset: [0, 12], blur: 28, spread: 0, color: rgba(0, 0, 0, 0.55) }
    } else {
        Shadow { offset: [0, 10], blur: 24, spread: 0, color: rgba(76, 61, 180, 0.30) }
    };
    v.popup_shadow = v.window_shadow;
    v
}

impl DexPalette {
    fn lumina(dark: bool, look: LuminaLook) -> Self {
        let soft = look.soft;
        let accent = lumina_accent(look);
        if dark {
            Self {
                dark: true,
                glass: true,
                sheen: !soft,
                // header / panels: near-solid ink bar; cards: translucent glass
                glass_bg: rgba(24, 21, 48, if soft { 0.88 } else { 0.80 }),
                glass_card: rgba(40, 35, 76, if soft { 0.70 } else { 0.55 }),
                glass_stroke: Stroke::new(1.0, rgba(255, 255, 255, if soft { 0.08 } else { 0.13 })),
                dock_bg: rgba(30, 26, 62, if soft { 0.86 } else { 0.76 }),
                dock_stroke: Stroke::new(1.0, rgba(255, 255, 255, if soft { 0.10 } else { 0.16 })),
                pill_bg: rgba(255, 255, 255, 0.08),
                pill_hover: rgba(255, 255, 255, 0.14),
                win_btn_bg: rgba(255, 255, 255, 0.09),
                win_btn_hover: rgba(255, 255, 255, 0.18),
                win_btn_glyph: Color32::from_rgb(0xd4, 0xd0, 0xff),
                accent,
                text: Color32::from_rgb(0xee, 0xed, 0xf9),
                muted: Color32::from_rgb(0xaa, 0xa7, 0xc8),
                ok: Color32::from_rgb(52, 211, 153),
                warn: Color32::from_rgb(251, 191, 36),
                err: Color32::from_rgb(248, 113, 113),
                shadow: Shadow {
                    offset: [0, 12],
                    blur: if soft { 10 } else { 28 },
                    spread: 0,
                    color: rgba(0, 0, 0, if soft { 0.18 } else { 0.55 }),
                },
            }
        } else {
            Self {
                dark: false,
                glass: true,
                sheen: !soft,
                glass_bg: rgba(255, 255, 255, if soft { 0.78 } else { 0.62 }),
                glass_card: rgba(255, 255, 255, if soft { 0.55 } else { 0.42 }),
                glass_stroke: Stroke::new(1.0, rgba(255, 255, 255, if soft { 0.55 } else { 0.85 })),
                dock_bg: rgba(255, 255, 255, if soft { 0.80 } else { 0.68 }),
                dock_stroke: Stroke::new(1.0, rgba(255, 255, 255, if soft { 0.60 } else { 0.90 })),
                pill_bg: rgba(255, 255, 255, 0.50),
                pill_hover: rgba(255, 255, 255, 0.80),
                win_btn_bg: rgba(255, 255, 255, 0.55),
                win_btn_hover: rgba(255, 255, 255, 0.90),
                win_btn_glyph: Color32::from_rgb(0x43, 0x38, 0xca),
                accent,
                text: Color32::from_rgb(0x1e, 0x1b, 0x3a),
                muted: Color32::from_rgb(0x5b, 0x57, 0x78),
                ok: Color32::from_rgb(16, 185, 129),
                warn: Color32::from_rgb(217, 119, 6),
                err: Color32::from_rgb(220, 38, 38),
                shadow: Shadow {
                    offset: [0, 10],
                    blur: if soft { 8 } else { 24 },
                    spread: 0,
                    color: rgba(76, 61, 180, if soft { 0.10 } else { 0.30 }),
                },
            }
        }
    }
}

/// The Lumina backdrop: lavender → periwinkle → sky (dark: ink violet → navy)
/// at about 150°; Colourful only tints it faintly with its colours.
fn paint_lumina_backdrop(painter: &egui::Painter, rect: Rect, dark: bool, look: LuminaLook) {
    let stops: [[f32; 3]; 3] = match look.colours {
        Some(cols) => {
            let k = look.intensity as f32 / 100.0;
            let (base, amt) = if dark {
                ([20.0, 16.0, 40.0], [0.09, 0.08, 0.07])
            } else {
                ([250.0, 248.0, 255.0], [0.06, 0.045, 0.055])
            };
            let mix = |col: [u8; 3], t: f32| {
                [0, 1, 2].map(|i| base[i] + (col[i] as f32 - base[i]) * t * k)
            };
            [mix(cols[0], amt[0]), mix(cols[1], amt[1]), mix(cols[2], amt[2])]
        }
        None if dark => [[26.0, 21.0, 51.0], [27.0, 31.0, 69.0], [20.0, 26.0, 58.0]],
        None => [[232.0, 218.0, 255.0], [220.0, 224.0, 255.0], [203.0, 220.0, 255.0]],
    };
    let at = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        let (a, b, u) = if t < 0.5 {
            (stops[0], stops[1], t * 2.0)
        } else {
            (stops[1], stops[2], (t - 0.5) * 2.0)
        };
        let m = |i: usize| (a[i] + (b[i] - a[i]) * u).round() as u8;
        Color32::from_rgb(m(0), m(1), m(2))
    };
    // A 150° gradient: the left edge runs ahead of the right edge.
    let mut mesh = egui::Mesh::default();
    let rows = 8;
    let skew = 0.18;
    for r in 0..=rows {
        let t = r as f32 / rows as f32;
        let y = rect.top() + rect.height() * t;
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(Pos2::new(rect.left(), y), at(t - skew));
        mesh.colored_vertex(Pos2::new(rect.right(), y), at(t + skew));
        if r > 0 {
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base, base + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Open Harbor Settings on Personalisation with the Android Desk glass scope
/// picked (index 10 of Settings' `GlassScope::ALL`).
fn open_harbor_settings() {
    let _ = std::process::Command::new("win11-settings")
        .env("WIN11_SETTINGS_VIEW", "personalisation")
        .env("WIN11_SETTINGS_GLASS_SCOPE", "10")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Test hook: `ANDROID_DESK_SCREENSHOT=out.png` saves the window after ~3 s
/// and quits; `ANDROID_DESK_OVERLAY=settings|quick|none` picks the panel.
fn test_screenshot(ctx: &egui::Context, overlay: &mut DexOverlay) {
    use std::sync::atomic::{AtomicU8, Ordering};
    static STATE: AtomicU8 = AtomicU8::new(0);
    let Ok(path) = std::env::var("ANDROID_DESK_SCREENSHOT") else {
        return;
    };
    if STATE.load(Ordering::Relaxed) == 0 {
        STATE.store(1, Ordering::Relaxed);
        *overlay = match std::env::var("ANDROID_DESK_OVERLAY").as_deref() {
            Ok("settings") => DexOverlay::Settings,
            Ok("quick") => DexOverlay::QuickPanel,
            Ok("none") => DexOverlay::None,
            _ => *overlay,
        };
    }
    let t = ctx.input(|i| i.time);
    if STATE.load(Ordering::Relaxed) == 1 && t > 3.0 {
        STATE.store(2, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
    }
    let shot = ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Screenshot { image, .. } => Some(image.clone()),
            _ => None,
        })
    });
    if let Some(image) = shot {
        let [w, h] = image.size;
        let rgba: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
        let _ = image::save_buffer(&path, &rgba, w as u32, h as u32, image::ColorType::Rgba8);
        eprintln!("android-desk: screenshot written to {path}");
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    ctx.request_repaint_after(Duration::from_millis(100));
}

/// A small glass surface for text on a photo wallpaper: soft shadow, glass
/// fill, white rim. `radius` 255 = fully round.
fn paint_glass_chip(p: &egui::Painter, rect: Rect, radius: u8, pal: &DexPalette) {
    let r = radius.min((rect.height() / 2.0) as u8);
    let cr = CornerRadius::same(r);
    let shadow = Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: pal.shadow.color.gamma_multiply(0.6),
    };
    p.add(shadow.as_shape(rect, cr));
    p.rect_filled(rect, cr, pal.glass_bg);
    p.rect_stroke(rect, cr, pal.glass_stroke, egui::StrokeKind::Inside);
}
