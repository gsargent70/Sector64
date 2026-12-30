//! Debug builds only: put the window into a given state at startup, for
//! screenshots and reviews without clicks or keystrokes. Not compiled into
//! release builds.
//!
//! `SECTOR64_DEBUG` is a `;`-separated list, applied once the file given on
//! the command line has loaded:
//! `dual` · `regular` (the interface font) · `preview` · `mode=hex|text|basic|gfx|dis|pic|sid` · `select=N`
//! · `show=open|drive|help|map|sector|find|basic|basiclist|compare|validate|health|identify|export|collection|`
//! `undelete|gallery|newdisk|updates|hex|settings` · `collection=TEXT` (its search) · `filter=TEXT` · `status=TEXT` · `zoom=1.3` (text size)
//! · `theme=Light` · `tab=N` (show that tab) · `fullscreen=N` (back to a window after N seconds)
//! · `grow=N` (turn the preview on after N seconds and off after 2N).

use crate::*;

/// The actions still to apply, read from `SECTOR64_DEBUG` once.
#[derive(Default)]
pub(crate) struct DebugHooks {
    pending: Option<Vec<String>>,
    /// When to leave full screen again.
    windowed_at: Option<std::time::Instant>,
    /// When to turn the preview on or off, the next one last.
    preview_at: Vec<std::time::Instant>,
}

impl DebugHooks {
    pub(crate) fn from_env() -> Self {
        DebugHooks {
            pending: std::env::var("SECTOR64_DEBUG")
                .ok()
                .map(|v| v.split(';').map(|s| s.trim().to_string()).collect()),
            windowed_at: None,
            preview_at: Vec::new(),
        }
    }
}

impl App {
    /// Apply the startup actions once the opening file has loaded.
    pub(crate) fn debug_hooks(&mut self, ctx: &egui::Context) {
        if let Some(at) = self.debug.windowed_at {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            if std::time::Instant::now() >= at {
                self.debug.windowed_at = None;
                self.toggle_full_screen(ctx);
            }
        }
        if let Some(&at) = self.debug.preview_at.last() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            if std::time::Instant::now() >= at {
                self.debug.preview_at.pop();
                self.toggle_preview();
            }
        }
        if self.loading.is_some() {
            return;
        }
        let Some(list) = self.debug.pending.take() else {
            return;
        };
        for item in list {
            let (key, value) = item.split_once('=').unwrap_or((item.as_str(), ""));
            match key {
                "dual" => self.dual = true,
                "regular" => self.regular_font = true,
                "preview" => self.show_preview = true,
                "mode" => {
                    self.show_preview = true;
                    self.preview_mode = match value {
                        "text" => PreviewMode::Text,
                        "basic" => PreviewMode::Basic,
                        "gfx" => PreviewMode::Gfx,
                        "dis" => PreviewMode::Dis,
                        "pic" => PreviewMode::Pic,
                        "sid" => PreviewMode::Sid,
                        _ => PreviewMode::Hex,
                    }
                }
                "select" => {
                    if let Ok(n) = value.parse::<usize>() {
                        self.apply(Act::Select(n));
                    }
                }
                "theme" => self.theme = Theme::from_name(value).unwrap_or_default(),
                "tab" => {
                    if let Ok(n) = value.parse::<usize>() {
                        self.apply(Act::ShowTab(n));
                    }
                }
                "filter" => {
                    self.pane.filter = value.to_string();
                    self.pane.refresh();
                }
                "status" => self.status = value.to_string(),
                "collection" => self.collection.query = value.to_string(),
                "fullscreen" => {
                    self.toggle_full_screen(ctx);
                    let after = std::time::Duration::from_secs(value.parse().unwrap_or(3600));
                    self.debug.windowed_at = Some(std::time::Instant::now() + after);
                }
                "grow" => {
                    let n = std::time::Duration::from_secs(value.parse().unwrap_or(3));
                    let now = std::time::Instant::now();
                    self.debug.preview_at = vec![now + 2 * n, now + n];
                }
                "zoom" => {
                    if let Ok(z) = value.parse::<f32>() {
                        self.text_size.size = z;
                    }
                }
                "show" => match value {
                    "drive" => self.drive.show = true,
                    "open" => self.apply(Act::OpenDialog),
                    "settings" => self.windows.set(Win::Settings, true),
                    "help" => self.windows.set(Win::Help, true),
                    "map" => self.windows.set(Win::Map, true),
                    "sector" => self.windows.set(Win::Sector, true),
                    "find" => self.windows.set(Win::Find, true),
                    "basic" => self.windows.set(Win::Basic, true),
                    // The selected program listed in it, renumbered.
                    "basiclist" => {
                        self.windows.set(Win::Basic, true);
                        self.apply(Act::BasicFromSelected);
                        self.basic.renumber_now();
                    }
                    "compare" => self.windows.set(Win::Compare, true),
                    "validate" => self.apply(Act::Validate),
                    "health" => self.apply(Act::Health),
                    "collection" => self.apply(Act::Collection),
                    "export" => self.apply(Act::Export),
                    "ultimate" => self.apply(Act::Ultimate),
                    "identify" => self.apply(Act::Identify),
                    "undelete" => self.windows.set(Win::Undelete, true),
                    "gallery" => self.windows.set(Win::Gallery, true),
                    "newdisk" => self.show_new_disk = true,
                    "updates" => self.updates.show = true,
                    "hex" => self.apply(Act::HexEdit),
                    _ => eprintln!("SECTOR64_DEBUG: unknown window {value}"),
                },
                _ => eprintln!("SECTOR64_DEBUG: unknown action {item}"),
            }
        }
    }
}
