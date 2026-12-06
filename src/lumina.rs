//! Glass look from Harbor Settings (Personalisation › Glass effects).
//!
//! Android Desk reads the same files as every other Harbor-styled app
//! (spec: ~/Music/apps/glass-theme/PLANNER-SPEC.md):
//!
//! 1. `~/.config/harbor/glass-android-desk`: a `key=value` block is this app's
//!    own glass; missing, empty, `global` or `harbor` follows Global.
//! 2. Global: Fusion Desk's `glass-*` GSettings when Fusion Desk is installed
//!    (Lumina keys from `glass-global` if Fusion Desk is older than v49),
//!    else `~/.config/harbor/glass-global`.
//!
//! Harbor Settings only exists on Linux. Without `~/.config/harbor` (and
//! without Fusion Desk) `Harbor::resolve` returns `None` and the app keeps
//! its own Frosted Glass / Solid setting.

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SCOPE_FILE: &str = "glass-android-desk";
const FUSION_SCHEMA: &str = "org.gnome.shell.extensions.fusion-desk";
const FUSION_UUID: &str = "fusion-desk@hafij-deu.github.io";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    Off,
    Soft,
    Strong,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Colours {
    Aurora,
    Sunset,
    Ocean,
    Candy,
    Forest,
    Accent,
    Custom,
}

impl Colours {
    /// Same three colours as Harbor Settings and planner_glass.py.
    fn set(self) -> Option<[[u8; 3]; 3]> {
        Some(match self {
            Colours::Aurora => [[0xec, 0x48, 0x99], [0x8b, 0x5c, 0xf6], [0x38, 0xbd, 0xf8]],
            Colours::Sunset => [[0xf9, 0x73, 0x16], [0xec, 0x48, 0x99], [0x8b, 0x5c, 0xf6]],
            Colours::Ocean => [[0x06, 0xb6, 0xd4], [0x3b, 0x82, 0xf6], [0x63, 0x66, 0xf1]],
            Colours::Candy => [[0xf4, 0x72, 0xb6], [0xa7, 0x8b, 0xfa], [0x34, 0xd3, 0x99]],
            Colours::Forest => [[0x22, 0xc5, 0x5e], [0x14, 0xb8, 0xa6], [0x0e, 0xa5, 0xe9]],
            Colours::Accent | Colours::Custom => return None,
        })
    }
}

/// The glass values Android Desk uses (a subset of Harbor's `Glass`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Glass {
    pub effect: Effect,
    /// Style PLANNER = Lumina Glass; any other style is plain frosted glass.
    pub lumina: bool,
    /// Percent, 10-100.
    pub opacity: u8,
    pub colourful: bool,
    pub colours: Colours,
    pub colour: [u8; 3],
    /// Percent, 20-100.
    pub intensity: u8,
}

impl Default for Glass {
    /// Fusion Desk's defaults.
    fn default() -> Self {
        Glass {
            effect: Effect::Strong,
            lumina: false,
            opacity: 75,
            colourful: false,
            colours: Colours::Aurora,
            colour: [0x8b, 0x5c, 0xf6],
            intensity: 70,
        }
    }
}

impl Glass {
    pub fn on(&self) -> bool {
        self.effect != Effect::Off
    }

    /// Lumina Glass is the look to paint.
    pub fn is_lumina(&self) -> bool {
        self.on() && self.lumina
    }

    /// Lumina Colourful's three colours (None = Calm).
    pub fn lumina_rgb(&self) -> Option<[[u8; 3]; 3]> {
        if !self.colourful {
            return None;
        }
        self.colours.set().or_else(|| {
            Some(triad(if self.colours == Colours::Accent {
                gnome_accent()
            } else {
                self.colour
            }))
        })
    }

    /// One `key=value` pair (Fusion Desk or file text). Same rules as
    /// Harbor: numbers clamp, names in any case, colour needs `#rrggbb`.
    /// Keys Android Desk does not use (rim, glare, ...) count as used.
    fn set(&mut self, key: &str, value: &str) -> bool {
        let v = value.trim().trim_matches('\'');
        let up = v.to_ascii_uppercase();
        let number = |lo: u16, hi: u16| v.parse::<u16>().ok().map(|n| n.clamp(lo, hi) as u8);
        match key.trim().trim_start_matches("glass-") {
            "effect" => match up.as_str() {
                "OFF" => self.effect = Effect::Off,
                "SOFT" => self.effect = Effect::Soft,
                "STRONG" => self.effect = Effect::Strong,
                _ => return false,
            },
            "style" => match up.as_str() {
                "PLANNER" => self.lumina = true,
                "CLEAR" | "FROSTED" | "GEL" | "TINTED" | "SMOKE" | "HALO" | "GLOW" => {
                    self.lumina = false
                }
                _ => return false,
            },
            "opacity" => match number(10, 100) {
                Some(n) => self.opacity = n,
                None => return false,
            },
            "lumina" => match up.as_str() {
                "CALM" => self.colourful = false,
                "COLOURFUL" => self.colourful = true,
                _ => return false,
            },
            "lumina-colours" => {
                self.colours = match up.as_str() {
                    "AURORA" => Colours::Aurora,
                    "SUNSET" => Colours::Sunset,
                    "OCEAN" => Colours::Ocean,
                    "CANDY" => Colours::Candy,
                    "FOREST" => Colours::Forest,
                    "ACCENT" => Colours::Accent,
                    "CUSTOM" => Colours::Custom,
                    _ => return false,
                }
            }
            "lumina-colour" => {
                match v
                    .strip_prefix('#')
                    .filter(|h| h.len() == 6 && h.is_ascii())
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                {
                    Some(n) => self.colour = [(n >> 16) as u8, (n >> 8) as u8, n as u8],
                    None => return false,
                }
            }
            "lumina-intensity" => match number(20, 100) {
                Some(n) => self.intensity = n,
                None => return false,
            },
            "material" | "rim" | "glare" | "shadow" | "light-follows" | "style-strength"
            | "shine-strength" | "rim-strength" | "glare-strength" | "shadow-strength"
            | "light-strength" => {}
            _ => return false,
        }
        true
    }

    /// Parse a Harbor glass file. Returns `None` when no line was usable
    /// (the file then follows Global, like the Python apps and Settings).
    pub fn parse(text: &str) -> Option<Glass> {
        match text.trim().to_ascii_lowercase().as_str() {
            "off" => {
                return Some(Glass {
                    effect: Effect::Off,
                    ..Glass::default()
                })
            }
            "glossy" => {
                return Some(Glass {
                    effect: Effect::Soft,
                    opacity: 100,
                    ..Glass::default()
                })
            }
            "liquid" => {
                return Some(Glass {
                    opacity: 80,
                    ..Glass::default()
                })
            }
            _ => {}
        }
        let mut g = Glass::default();
        let mut used = false;
        for pair in text.split([',', '\n']).map(str::trim).filter(|p| !p.is_empty()) {
            if let Some((k, v)) = pair.split_once('=') {
                if g.set(k, v) {
                    used = true;
                    continue;
                }
            }
            eprintln!("android-desk: {SCOPE_FILE}: ignored line {pair:?}");
        }
        used.then_some(g)
    }
}

fn harbor_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("harbor"))
}

fn fusion_schema_dir() -> Option<PathBuf> {
    let dir = dirs::data_dir()?
        .join("gnome-shell/extensions")
        .join(FUSION_UUID)
        .join("schemas");
    dir.join("gschemas.compiled").exists().then_some(dir)
}

/// Fusion Desk's glass and whether it has the Lumina keys.
fn fusion_glass() -> Option<(Glass, bool)> {
    let dir = fusion_schema_dir()?;
    let out = Command::new("gsettings")
        .arg("--schemadir")
        .arg(&dir)
        .args(["list-recursively", FUSION_SCHEMA])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut g = Glass::default();
    let (mut any, mut has_lumina) = (false, false);
    for line in text.lines() {
        let mut it = line.splitn(3, ' ');
        let (Some(_), Some(key), Some(value)) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        if !key.starts_with("glass-") {
            continue;
        }
        let value = value.trim();
        let value = value
            .strip_prefix("uint32 ")
            .or_else(|| value.strip_prefix("int32 "))
            .unwrap_or(value);
        if g.set(key, value) {
            any = true;
            has_lumina |= key == "glass-lumina";
        }
    }
    any.then_some((g, has_lumina))
}

/// The desktop-wide glass (Harbor Settings' "Global").
fn global_glass(dir: &std::path::Path) -> Glass {
    let file = std::fs::read_to_string(dir.join("glass-global"))
        .ok()
        .and_then(|t| Glass::parse(&t));
    match fusion_glass() {
        Some((mut g, has_lumina)) => {
            if let (false, Some(f)) = (has_lumina, file) {
                g.colourful = f.colourful;
                g.colours = f.colours;
                g.colour = f.colour;
                g.intensity = f.intensity;
            }
            g
        }
        None => file.unwrap_or_default(),
    }
}

/// The glass Harbor Settings gives Android Desk, or `None` when Harbor
/// Settings and Fusion Desk are not on this computer.
/// `ANDROID_DESK_GLASS=key=value,...` overrides it (screenshot runs).
pub fn resolve() -> Option<Glass> {
    if let Ok(v) = std::env::var("ANDROID_DESK_GLASS") {
        return Glass::parse(&v);
    }
    let dir = harbor_dir()?;
    if !dir.is_dir() && fusion_schema_dir().is_none() {
        return None;
    }
    let own = std::fs::read_to_string(dir.join(SCOPE_FILE)).ok();
    match own.as_deref().map(str::trim) {
        None | Some("") => {}
        Some(t) if t.eq_ignore_ascii_case("global") || t.eq_ignore_ascii_case("harbor") => {}
        Some(t) => {
            if let Some(g) = Glass::parse(t) {
                return Some(g);
            }
        }
    }
    Some(global_glass(&dir))
}

/// GNOME's accent colour, for Lumina Colourful's "System accent".
fn gnome_accent() -> [u8; 3] {
    let name = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "accent-color"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_owned())
        .unwrap_or_default();
    match name.as_str() {
        "teal" => [0x21, 0x90, 0xa4],
        "green" => [0x3a, 0x94, 0x4a],
        "yellow" => [0xc8, 0x88, 0x00],
        "orange" => [0xed, 0x5b, 0x00],
        "red" => [0xe6, 0x2d, 0x42],
        "pink" => [0xd5, 0x61, 0x99],
        "purple" => [0x91, 0x41, 0xac],
        "slate" => [0x6f, 0x83, 0x96],
        _ => [0x35, 0x84, 0xe4],
    }
}

/// Three neighbouring hues around one colour (Harbor Settings `triad`).
pub fn triad(rgb: [u8; 3]) -> [[u8; 3]; 3] {
    let [r, g, b] = rgb.map(|v| v as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let mut l = (max + min) / 2.0;
    let d = max - min;
    let mut s = if d == 0.0 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    l = l.clamp(0.45, 0.62);
    s = s.max(0.55);
    let at = |dh: f32| {
        let h = (h + dh).rem_euclid(1.0);
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - ((h * 6.0).rem_euclid(2.0) - 1.0).abs());
        let m = l - c / 2.0;
        let (r, g, b) = match (h * 6.0) as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        [r, g, b].map(|v| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8)
    };
    [at(-32.0 / 360.0), at(0.0), at(32.0 / 360.0)]
}

/// What Harbor Settings says, refreshed in the background so a change in
/// Settings restyles Android Desk within ~2 seconds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct HarborGlass {
    pub glass: Glass,
    /// Lumina Colourful's colours (resolved once per change, not per frame).
    pub colours: Option<[[u8; 3]; 3]>,
}

pub type Shared = Arc<Mutex<Option<HarborGlass>>>;

fn snapshot() -> Option<HarborGlass> {
    resolve().map(|glass| HarborGlass {
        glass,
        colours: if glass.is_lumina() { glass.lumina_rgb() } else { None },
    })
}

/// Start the watcher; the first value is read before this returns.
pub fn watch(ctx: eframe::egui::Context) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(snapshot()));
    let out = shared.clone();
    std::thread::Builder::new()
        .name("harbor-glass".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_secs(2));
            let now = snapshot();
            let mut slot = out.lock().unwrap();
            if *slot != now {
                *slot = now;
                drop(slot);
                ctx.request_repaint();
            }
        })
        .ok();
    shared
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lumina_block() {
        let g = Glass::parse("effect=STRONG\nstyle=PLANNER\nopacity=60\nlumina=COLOURFUL\nlumina-colours=OCEAN\nrim=true").unwrap();
        assert!(g.is_lumina());
        assert_eq!(g.opacity, 60);
        assert_eq!(g.lumina_rgb().unwrap()[1], [0x3b, 0x82, 0xf6]);
    }

    #[test]
    fn follow_words_and_junk_follow_global() {
        assert!(Glass::parse("nonsense").is_none());
        assert!(Glass::parse("").is_none());
        assert_eq!(Glass::parse("OFF").unwrap().effect, Effect::Off);
    }

    #[test]
    fn numbers_clamp_and_bad_colour_is_ignored() {
        let g = Glass::parse("opacity=5,lumina-intensity=900,lumina-colour=red").unwrap();
        assert_eq!(g.opacity, 10);
        assert_eq!(g.intensity, 100);
        assert_eq!(g.colour, [0x8b, 0x5c, 0xf6]);
    }

    #[test]
    fn frosted_style_is_not_lumina() {
        let g = Glass::parse("style=FROSTED").unwrap();
        assert!(g.on() && !g.is_lumina());
    }

    #[test]
    fn scope_file_then_global_then_absent() {
        let tmp = std::env::temp_dir().join(format!("ad-lumina-{}", std::process::id()));
        let cfg = tmp.join("c");
        std::fs::create_dir_all(cfg.join("harbor")).unwrap();
        std::env::set_var("XDG_CONFIG_HOME", &cfg);
        std::env::set_var("XDG_DATA_HOME", tmp.join("d"));
        std::env::remove_var("ANDROID_DESK_GLASS");
        std::fs::write(cfg.join("harbor/glass-global"), "effect=STRONG\nstyle=PLANNER\n").unwrap();
        // no own file: follows Global
        assert!(resolve().unwrap().is_lumina());
        // "global" follows too; own block wins
        std::fs::write(cfg.join("harbor/glass-android-desk"), "global").unwrap();
        assert!(resolve().unwrap().is_lumina());
        std::fs::write(cfg.join("harbor/glass-android-desk"), "effect=OFF\n").unwrap();
        assert!(!resolve().unwrap().on());
        // no Harbor folder and no Fusion Desk: the app keeps its own glass
        std::fs::remove_dir_all(cfg.join("harbor")).unwrap();
        assert!(resolve().is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
