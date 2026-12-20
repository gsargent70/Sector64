//! Full screen: F11, Alt+Enter and View > Full Screen (APP-48).

use crate::*;

/// Where eframe keeps the window's size and place (its own key, written just
/// before `App::save` runs).
const WINDOW_KEY: &str = "window";

#[derive(Default)]
pub(crate) struct FullScreen {
    /// The window fills the screen, as of this frame.
    pub(crate) on: bool,
    /// Last frame, something was open or had the keyboard that Esc closes or
    /// leaves: a menu, a text field. They let go of it before this frame can
    /// tell.
    esc_taken: bool,
    /// The window's size and place when it last wasn't full screen, as
    /// eframe saves them.
    windowed: Option<String>,
    /// Going full screen once eframe has saved the window as it is now, or
    /// after this many more frames if it doesn't (no storage).
    going: Option<u8>,
    /// eframe saved since `going` was set.
    saved: bool,
}

/// How long eframe waits between saves, unless it's asked for one now.
const SAVE_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

impl App {
    /// At the start of a frame: switch if one of the keys was pressed. The
    /// keys are taken out of the input, so Alt+Enter doesn't also extract the
    /// selected file or press a button; a held key counts once.
    pub(crate) fn full_screen_keys(&mut self, ctx: &egui::Context) {
        self.full_screen.on = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let mut toggles = false;
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = e
                else {
                    return true;
                };
                let ours = match key {
                    egui::Key::F11 => modifiers.is_none(),
                    egui::Key::Enter => modifiers.matches_exact(egui::Modifiers::ALT),
                    _ => false,
                };
                toggles |= ours && !repeat;
                !ours
            });
        });
        if toggles {
            self.toggle_full_screen(ctx);
        }
        if let Some(left) = self.full_screen.going {
            if self.full_screen.saved || left <= 1 {
                self.full_screen.going = None;
                self.full_screen.on = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            } else {
                self.full_screen.going = Some(left - 1);
                ctx.request_repaint();
            }
        }
    }

    /// Going full screen waits a frame, for eframe to save the window's size
    /// and place first: its last save can be 30 seconds old.
    pub(crate) fn toggle_full_screen(&mut self, ctx: &egui::Context) {
        // A second press before it happened: stay as it is.
        if self.full_screen.going.take().is_some() {
            return;
        }
        if self.full_screen.on {
            // So a second press before the window has changed goes back.
            self.full_screen.on = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            return;
        }
        self.full_screen.going = Some(2);
        self.full_screen.saved = false;
        ctx.request_repaint();
        self.status = format!("Full screen: {} leaves it", full_screen_key());
    }

    /// How soon eframe should save: at once when going full screen.
    pub(crate) fn save_interval(&self) -> std::time::Duration {
        if self.full_screen.going.is_some() {
            std::time::Duration::ZERO
        } else {
            SAVE_EVERY
        }
    }

    /// Esc was pressed and no window was open for it to close: leave full
    /// screen, unless it was for a menu or a text field.
    pub(crate) fn esc_leaves_full_screen(&mut self, ctx: &egui::Context) {
        if self.full_screen.on && !self.full_screen.esc_taken {
            self.toggle_full_screen(ctx);
        }
    }

    /// At the end of a frame: note what the next Esc would be for.
    pub(crate) fn note_esc_taken(&mut self, ctx: &egui::Context) {
        // Menus and lists that drop down are drawn in front; so are the
        // notices at the top right, which Esc does nothing to.
        let notices = egui::Id::new("toasts");
        self.full_screen.esc_taken = ctx.wants_keyboard_input()
            || self.name_edit.is_some()
            || self.confirm.is_some()
            || ctx.memory(|m| {
                m.any_popup_open()
                    || m.areas()
                        .visible_layer_ids()
                        .iter()
                        .any(|l| l.order == egui::Order::Foreground && l.id != notices)
            });
    }

    /// Keep the size the window had before it went full screen: eframe has
    /// just saved the screen's, and the next start would open that big.
    pub(crate) fn save_window_size(&mut self, storage: &mut dyn eframe::Storage) {
        if !self.full_screen.on {
            self.full_screen.windowed = storage.get_string(WINDOW_KEY);
            self.full_screen.saved = true;
        } else if storage.get_string(WINDOW_KEY).is_some() {
            // With nothing to go back to, "()" is eframe's "not known", and
            // the window opens at its usual size.
            let size = self.full_screen.windowed.clone();
            storage.set_string(WINDOW_KEY, size.unwrap_or_else(|| "()".into()));
        }
    }

    /// The window's size as the last run left it.
    pub(crate) fn restore_window_size(&mut self, storage: &dyn eframe::Storage) {
        self.full_screen.windowed = storage.get_string(WINDOW_KEY);
    }
}

/// The key the menu and the notice name. macOS keeps F11 for itself (it
/// shows the desktop).
pub(crate) fn full_screen_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "Option+Return"
    } else {
        "F11"
    }
}
