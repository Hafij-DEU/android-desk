//! Lumina Glass: this app's own look, saved in its own settings.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Colours {
    Aurora,
    Sunset,
    Ocean,
    Candy,
    Forest,
    Blush,
    Accent,
    Custom,
}

impl Colours {
    pub const ALL: [(Colours, &'static str); 8] = [
        (Colours::Aurora, "Aurora"),
        (Colours::Sunset, "Sunset"),
        (Colours::Ocean, "Ocean"),
        (Colours::Candy, "Candy"),
        (Colours::Forest, "Forest"),
        (Colours::Blush, "Blush"),
        (Colours::Accent, "System accent"),
        (Colours::Custom, "Custom"),
    ];
}

/// The Lumina Glass options.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Lumina {
    /// Flat frosted glass: faint rim, almost no shadow.
    pub soft: bool,
    /// Colour sets instead of the calm indigo.
    pub colourful: bool,
    pub colours: Colours,
    /// The colour of `Colours::Custom`.
    pub colour: [u8; 3],
    /// Percent, 20-100.
    pub intensity: u8,
}

impl Default for Lumina {
    fn default() -> Self {
        Self {
            soft: false,
            colourful: false,
            colours: Colours::Aurora,
            colour: [0x8b, 0x5c, 0xf6],
            intensity: 70,
        }
    }
}

impl Lumina {
    /// The three colours of Colourful; `None` is the calm look.
    pub fn rgb(&self) -> Option<[[u8; 3]; 3]> {
        self.colourful.then(|| match self.colours {
            Colours::Aurora => [[0xec, 0x48, 0x99], [0x8b, 0x5c, 0xf6], [0x38, 0xbd, 0xf8]],
            Colours::Sunset => [[0xf9, 0x73, 0x16], [0xec, 0x48, 0x99], [0x8b, 0x5c, 0xf6]],
            Colours::Ocean => [[0x06, 0xb6, 0xd4], [0x3b, 0x82, 0xf6], [0x63, 0x66, 0xf1]],
            Colours::Candy => [[0xf4, 0x72, 0xb6], [0xa7, 0x8b, 0xfa], [0x34, 0xd3, 0x99]],
            Colours::Forest => [[0x22, 0xc5, 0x5e], [0x14, 0xb8, 0xa6], [0x0e, 0xa5, 0xe9]],
            // the strong colour follows the system accent
            Colours::Blush => [[0xf4, 0x9a, 0xb0], system_accent(), [0xf2, 0xb8, 0x94]],
            Colours::Accent => triad(system_accent()),
            Colours::Custom => triad(self.colour),
        })
    }
}

/// GNOME's accent colour, read once per start; blue when unknown.
fn system_accent() -> [u8; 3] {
    static ACCENT: std::sync::OnceLock<[u8; 3]> = std::sync::OnceLock::new();
    *ACCENT.get_or_init(|| {
        let name = if cfg!(target_os = "linux") {
            std::process::Command::new("gsettings")
                .args(["get", "org.gnome.desktop.interface", "accent-color"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_owned())
                .unwrap_or_default()
        } else {
            String::new()
        };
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
    })
}

/// Three neighbouring hues around one colour.
fn triad(rgb: [u8; 3]) -> [[u8; 3]; 3] {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calm_has_no_colours_and_colourful_has_three() {
        assert_eq!(Lumina::default().rgb(), None);
        for (colours, _) in Colours::ALL {
            let look = Lumina { colourful: true, colours, ..Lumina::default() };
            assert!(look.rgb().is_some());
        }
    }

    #[test]
    fn missing_options_get_defaults() {
        let look: Lumina = serde_json::from_str(r#"{"soft":true}"#).unwrap();
        assert_eq!(look, Lumina { soft: true, ..Lumina::default() });
    }
}
