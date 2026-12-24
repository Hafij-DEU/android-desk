//! "What's new": a card with the last four releases, from changelog.json, which is built into the app. It
//! opens once after an update and any time from the settings.

use egui::{Align, Color32, Frame, Layout, Margin, RichText, Stroke, Vec2};

const CHANGELOG: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/changelog.json"));
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How long the newest release's changes carry the NEW tag.
const NEW_FOR: u64 = 3 * 24 * 3600;
const SHOWN: usize = 4;
const RED: Color32 = Color32::from_rgb(229, 57, 53);

#[derive(serde::Deserialize)]
struct Release {
    version: String,
    date: String,
    /// (New, Improved, Fixed or Removed; the text)
    changes: Vec<(String, String)>,
}

/// The colours of the app's own theme.
pub struct Look {
    pub frame: Frame,
    pub text: Color32,
    pub muted: Color32,
    pub card: Color32,
    pub border: Color32,
    pub accent: Color32,
}

fn releases() -> Vec<Release> {
    let all: Vec<Release> = serde_json::from_str(CHANGELOG).unwrap_or_default();
    let start = all.iter().position(|r| r.version == VERSION).unwrap_or(0);
    all.into_iter().skip(start).take(SHOWN).collect()
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Whether changes of the version first opened at `seen_at` are still tagged NEW.
pub fn is_new(seen_at: u64) -> bool {
    now().saturating_sub(seen_at) < NEW_FOR
}

fn kind_color(kind: &str) -> Color32 {
    match kind {
        "New" => Color32::from_rgb(46, 125, 50),
        "Fixed" => Color32::from_rgb(180, 95, 6),
        "Removed" => Color32::from_rgb(110, 110, 120),
        _ => Color32::from_rgb(25, 103, 210),
    }
}

fn tag(ui: &mut egui::Ui, text: &str, fill: Color32) {
    Frame::new()
        .fill(fill)
        .corner_radius(7)
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).strong().color(Color32::WHITE));
        });
}

/// Draws the card; true when it was closed. `tags`: the newest release's changes are tagged NEW.
pub fn show(ctx: &egui::Context, app: &str, look: &Look, tags: bool) -> bool {
    let screen = ctx.content_rect();
    let width = (screen.width() - 90.0).clamp(280.0, 520.0);
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::new("whats_new"))
        .frame(look.frame)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(RichText::new("What's new").size(21.0).strong().color(look.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(format!("{app} {VERSION}")).color(look.muted));
                });
            });
            ui.add_space(10.0);
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 220.0).clamp(140.0, 430.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (n, r) in releases().iter().enumerate() {
                        Frame::new()
                            .fill(look.card)
                            .stroke(Stroke::new(1.0, look.border))
                            .corner_radius(14)
                            .inner_margin(Margin::same(14))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let head = RichText::new(format!("{}   {}", r.version, r.date));
                                egui::CollapsingHeader::new(head.size(14.5).strong().color(look.text))
                                    .id_salt(("whats_new", n))
                                    .default_open(n == 0)
                                    .show_unindented(ui, |ui| {
                                        // the tags are as high as their text
                                        ui.spacing_mut().interact_size.y = 0.0;
                                        for (kind, text) in &r.changes {
                                            ui.add_space(8.0);
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 5.0;
                                                if n == 0 && tags {
                                                    tag(ui, "NEW", RED);
                                                }
                                                tag(ui, kind, kind_color(kind));
                                            });
                                            ui.add_space(2.0);
                                            ui.add(egui::Label::new(RichText::new(text).size(13.5).color(look.text)).wrap());
                                        }
                                    });
                            });
                        ui.add_space(8.0);
                    }
                });
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ok = RichText::new("Got it").strong().color(Color32::WHITE);
                let ok = egui::Button::new(ok).fill(look.accent).corner_radius(11);
                close = ui.add(ok.min_size(Vec2::new(96.0, 34.0))).clicked();
            });
        });
    close || modal.should_close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_version_has_its_entry() {
        let all: Vec<Release> = serde_json::from_str(CHANGELOG).unwrap();
        assert_eq!(all[0].version, VERSION);
        assert!(all.len() >= SHOWN);
        for r in &all {
            assert!(!r.changes.is_empty() && r.date.len() == 10);
            assert!(r.changes.iter().all(|(k, _)| ["New", "Improved", "Fixed", "Removed"].contains(&k.as_str())));
        }
        assert!(is_new(now() - NEW_FOR + 60) && !is_new(now() - NEW_FOR - 60));
    }
}
