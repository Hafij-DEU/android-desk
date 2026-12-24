use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceState {
    Device,
    Unauthorized,
    Offline,
    Other(String),
}

impl DeviceState {
    pub fn label(&self) -> &str {
        match self {
            DeviceState::Device => "Ready",
            DeviceState::Unauthorized => "Unauthorized",
            DeviceState::Offline => "Offline",
            DeviceState::Other(s) => s.as_str(),
        }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self, DeviceState::Device)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportKind {
    Usb,
    Wifi,
}

impl TransportKind {
    pub fn label(self) -> &'static str {
        match self {
            TransportKind::Usb => "USB",
            TransportKind::Wifi => "Wi-Fi",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    pub state: DeviceState,
    pub model: String,
    pub product: String,
    pub transport: TransportKind,
    pub android_version: Option<String>,
    pub sdk_int: Option<u32>,
    pub wifi_ip: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeviceTelemetry {
    pub battery_level: Option<u8>,
    pub charging: bool,
    pub temperature_c: Option<f32>,
    pub screen_awake: Option<bool>,
    pub volume_media: Option<(u32, u32)>,
    pub volume_ring: Option<(u32, u32)>,
    pub volume_alarm: Option<(u32, u32)>,
    pub wifi_on: Option<bool>,
    pub bluetooth_on: Option<bool>,
    pub mobile_data_on: Option<bool>,
    pub airplane_on: Option<bool>,
    pub auto_rotate_on: Option<bool>,
    pub location_on: Option<bool>,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickToggle {
    Wifi,
    Bluetooth,
    Mute,
    MobileData,
    Airplane,
    AutoRotate,
    Location,
    Screen,
    Record,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedDevice {
    pub serial: String,
    pub nickname: String,
    #[serde(default)]
    pub wifi_endpoint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidApp {
    pub package: String,
    pub label: String,
    pub is_system: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationItem {
    pub id: String,
    pub package: String,
    pub app_name: String,
    pub title: String,
    pub text: String,
    pub clearable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallLogEntry {
    pub number: String,
    pub name: String,
    pub call_type: u8, // 1=Incoming, 2=Outgoing, 3=Missed
    pub duration_secs: u32,
}

impl CallLogEntry {
    pub fn type_label(&self) -> &'static str {
        match self.call_type {
            1 => "Incoming",
            2 => "Outgoing",
            3 => "Missed",
            5 => "Rejected",
            _ => "Call",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactEntry {
    pub name: String,
    pub number: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmsMessage {
    pub address: String,
    pub incoming: bool,
    pub body: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaSessionInfo {
    pub package: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WindowPreset {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    #[serde(default)]
    pub builtin: bool,
}

impl WindowPreset {
    pub fn display_spec(&self) -> String {
        format!("{}x{}/{}", self.width, self.height, self.dpi)
    }

    pub fn summary(&self) -> String {
        format!("{}x{} @ {} DPI", self.width, self.height, self.dpi)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StreamDefaults {
    pub bitrate_mbps: u32,
    pub max_fps: u32,
    pub audio: bool,
    pub uhid_keyboard: bool,
    pub stay_awake: bool,
    pub turn_screen_off_on_mirror: bool,
    pub keep_vd_content_on_close: bool,
    pub always_on_top: bool,
}

impl Default for StreamDefaults {
    fn default() -> Self {
        Self {
            bitrate_mbps: 12,
            max_fps: 60,
            audio: true,
            uhid_keyboard: true,
            stay_awake: true,
            turn_screen_off_on_mirror: false,
            keep_vd_content_on_close: false,
            always_on_top: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum LaunchMode {
    #[default]
    Standalone,
    Tabbed,
}

impl LaunchMode {
    pub fn label(self) -> &'static str {
        match self {
            LaunchMode::Standalone => "Standalone Windows",
            LaunchMode::Tabbed => "App Group (In-App)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedConfig {
    pub pinned_packages: BTreeSet<String>,
    pub custom_presets: Vec<WindowPreset>,
    pub default_preset_id: String,
    pub recent_wifi_endpoints: Vec<String>,
    pub stream: StreamDefaults,
    pub dark_mode: bool,
    pub show_system_apps: bool,
    pub auto_reconnect_wifi: bool,
    #[serde(default)]
    pub launch_mode: LaunchMode,
    #[serde(default)]
    pub saved_devices: Vec<SavedDevice>,
    #[serde(default = "default_true")]
    pub show_desktop_widgets: bool,
    #[serde(default = "default_wallpaper")]
    pub wallpaper_preset: String,
    #[serde(default)]
    pub wallpaper_image: Option<String>,
    #[serde(default = "default_true")]
    pub glass_ui: bool,
    #[serde(default = "default_glass_opacity")]
    pub glass_opacity: f32,
    /// Take the glass look from Harbor Settings (Personalisation › Glass
    /// effects › Android Desk) when Harbor Settings is on this computer.
    #[serde(default = "default_true")]
    pub follow_harbor_glass: bool,
    /// See counter.rs.
    #[serde(default = "default_true")]
    pub count_device: bool,
    /// The version whose What's new was shown, and when that was (seconds since 1970).
    #[serde(default)]
    pub last_seen_version: String,
    #[serde(default)]
    pub version_seen_at: u64,
    pub adb_override: Option<String>,
    pub scrcpy_override: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_wallpaper() -> String {
    "default".to_string()
}

fn default_glass_opacity() -> f32 {
    0.68
}

impl Default for PersistedConfig {
    fn default() -> Self {
        Self {
            pinned_packages: BTreeSet::new(),
            custom_presets: Vec::new(),
            default_preset_id: "compact".to_string(),
            recent_wifi_endpoints: Vec::new(),
            stream: StreamDefaults::default(),
            dark_mode: true,
            show_system_apps: true,
            auto_reconnect_wifi: false,
            launch_mode: LaunchMode::Standalone,
            saved_devices: Vec::new(),
            show_desktop_widgets: true,
            wallpaper_preset: default_wallpaper(),
            wallpaper_image: None,
            glass_ui: true,
            glass_opacity: default_glass_opacity(),
            follow_harbor_glass: true,
            count_device: true,
            last_seen_version: String::new(),
            version_seen_at: 0,
            adb_override: None,
            scrcpy_override: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowMode {
    FullMirror,
    VirtualDesktop {
        preset_name: String,
        display_spec: String,
    },
    AppWindow {
        package: String,
        app_label: String,
        preset_name: String,
        display_spec: String,
    },
}

impl WindowMode {
    pub fn kind_badge(&self) -> &'static str {
        match self {
            WindowMode::FullMirror => "Mirror",
            WindowMode::VirtualDesktop { .. } => "Desktop",
            WindowMode::AppWindow { .. } => "App",
        }
    }

    pub fn detail(&self) -> String {
        match self {
            WindowMode::FullMirror => "Full phone display".to_string(),
            WindowMode::VirtualDesktop {
                preset_name,
                display_spec,
            } => format!("{preset_name} ({display_spec})"),
            WindowMode::AppWindow {
                package,
                preset_name,
                display_spec,
                ..
            } => format!("{package} · {preset_name} ({display_spec})"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActiveWindow {
    pub id: u64,
    pub serial: String,
    pub title: String,
    pub mode: WindowMode,
    pub pid: u32,
    pub started_at: Instant,
    pub log_tail: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ToolStatus {
    pub adb_path: Option<PathBuf>,
    pub adb_version: Option<String>,
    pub scrcpy_path: Option<PathBuf>,
    pub scrcpy_server_path: Option<PathBuf>,
    pub scrcpy_version: Option<String>,
    pub scrcpy_supports_vd: bool,
    pub scrcpy_source_label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone)]
pub struct StatusToast {
    pub kind: ToastKind,
    pub message: String,
    pub created_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKeyAction {
    Back,
    Home,
    Recents,
    WakeUp,
    Sleep,
    VolumeMute,
    MediaPlayPause,
    MediaNext,
    MediaPrev,
    CallAnswer,
    CallEnd,
}

impl DeviceKeyAction {
    pub fn keycode(self) -> &'static str {
        match self {
            DeviceKeyAction::Back => "KEYCODE_BACK",
            DeviceKeyAction::Home => "KEYCODE_HOME",
            DeviceKeyAction::Recents => "KEYCODE_APP_SWITCH",
            DeviceKeyAction::WakeUp => "KEYCODE_WAKEUP",
            DeviceKeyAction::Sleep => "KEYCODE_SLEEP",
            DeviceKeyAction::VolumeMute => "KEYCODE_VOLUME_MUTE",
            DeviceKeyAction::MediaPlayPause => "KEYCODE_MEDIA_PLAY_PAUSE",
            DeviceKeyAction::MediaNext => "KEYCODE_MEDIA_NEXT",
            DeviceKeyAction::MediaPrev => "KEYCODE_MEDIA_PREVIOUS",
            DeviceKeyAction::CallAnswer => "KEYCODE_CALL",
            DeviceKeyAction::CallEnd => "KEYCODE_ENDCALL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioStream {
    Media,
    Ring,
    Alarm,
}

impl AudioStream {
    pub fn stream_id(self) -> u32 {
        match self {
            AudioStream::Media => 3,
            AudioStream::Ring => 2,
            AudioStream::Alarm => 4,
        }
    }
}

#[derive(Debug, Clone)]
pub enum WorkerCommand {
    RedetectTools,
    RefreshDevices,
    SelectDevice(Option<String>),
    RefreshApps {
        serial: String,
        include_system: bool,
    },
    RefreshDeviceData(String),
    LaunchAppWindow {
        serial: String,
        package: String,
        app_label: String,
        preset: WindowPreset,
    },
    LaunchVirtualDesktop {
        serial: String,
        preset: WindowPreset,
    },
    LaunchFullMirror {
        serial: String,
        device_model: String,
    },
    LaunchEmbeddedTab {
        serial: String,
        package: Option<String>,
        title: String,
        preset: WindowPreset,
    },
    CloseEmbeddedTab(u64),
    ResizeEmbeddedTab {
        id: u64,
        serial: String,
        package: Option<String>,
        title: String,
        preset: WindowPreset,
    },
    StopWindow(u64),
    StopAllWindows,
    LaunchOnPhone {
        serial: String,
        package: String,
    },
    ForceStopApp {
        serial: String,
        package: String,
    },
    SendKey {
        serial: String,
        action: DeviceKeyAction,
    },
    WakeDevice {
        serial: String,
        keep_phone_screen_off: bool,
    },
    SetVolume {
        serial: String,
        stream: AudioStream,
        level: u32,
    },
    ToggleQuickSetting {
        serial: String,
        toggle: QuickToggle,
    },
    SearchGoogleOnPhone {
        serial: String,
        query: String,
        launch_mode: LaunchMode,
        preset: WindowPreset,
    },
    RefreshPhoneData(String),
    RefreshSms(String),
    PlaceCall {
        serial: String,
        number: String,
    },
    ComposeSms {
        serial: String,
        number: String,
        body: String,
    },
    EnableTcpipAndConnect {
        serial: String,
        port: u16,
    },
    ConnectWifi {
        endpoint: String,
    },
    PairWifi {
        endpoint: String,
        code: String,
    },
    DisconnectWifi {
        endpoint: String,
    },
    InstallCompanion {
        serial: String,
    },
    UninstallCompanion {
        serial: String,
    },
    OpenCompanion {
        serial: String,
    },
    PingCompanion {
        serial: String,
    },
    ConnectCompanionMirror {
        endpoint: String,
    },
    UpdateConfig(PersistedConfig),
    Shutdown,
}
