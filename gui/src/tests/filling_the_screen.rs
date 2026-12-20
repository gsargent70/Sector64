//! Full screen (APP-48).

use super::*;
use eframe::Storage as _;
use egui::{Key, Modifiers, ViewportCommand};

/// A window that does as it's told: full screen when the last command said so.
struct Window {
    ctx: egui::Context,
    full: bool,
}

impl Window {
    fn new() -> Self {
        Window {
            ctx: egui::Context::default(),
            full: false,
        }
    }

    fn frame(&mut self, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 700.0),
            )),
            events,
            ..Default::default()
        };
        let id = input.viewport_id;
        input.viewports.entry(id).or_default().fullscreen = Some(self.full);
        let out = self.ctx.run(input, |ctx| app.frame_ui(ctx));
        for c in &out.viewport_output[&id].commands {
            if let ViewportCommand::Fullscreen(on) = c {
                self.full = *on;
            }
        }
        out
    }

    /// Press a key, hold it long enough to repeat, and let go.
    fn press(&mut self, app: &mut App, key: Key, modifiers: Modifiers) {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false, // egui works it out
            modifiers,
        };
        self.frame(app, vec![event(true)]);
        if key != Key::Escape {
            self.frame(app, vec![event(true)]);
        }
        self.frame(app, vec![event(false)]);
    }

    fn tap(&mut self, app: &mut App, key: Key) {
        self.press(app, key, Modifiers::NONE);
    }
}

#[test]
fn f11_and_alt_enter_go_full_screen_and_back() {
    let mut app = app_with_disk();
    let mut w = Window::new();
    for (key, modifiers) in [(Key::F11, Modifiers::NONE), (Key::Enter, Modifiers::ALT)] {
        w.press(&mut app, key, modifiers);
        assert!(w.full, "{key:?}");
        w.press(&mut app, key, modifiers);
        assert!(!w.full, "{key:?} again");
    }
    // Windows' own keys, and a plain Enter, do nothing to it.
    for modifiers in [
        Modifiers::NONE,
        Modifiers::SHIFT,
        Modifiers::COMMAND,
        Modifiers::ALT | Modifiers::SHIFT,
    ] {
        w.press(&mut app, Key::Enter, modifiers);
        assert!(!w.full, "{modifiers:?}");
    }
}

#[test]
fn alt_enter_does_nothing_else() {
    let dir = scratch("alt-enter");
    let mut app = app_with_disk();
    let disk = app.pane.disk.as_mut().unwrap();
    disk.disk
        .write_file("GAME", FileType::Prg, &[1, 8, 0, 0])
        .unwrap();
    app.pane.refresh();
    app.out_dir = dir.to_string_lossy().into_owned();
    app.apply(Act::Select(0));
    let files = || std::fs::read_dir(&dir).unwrap().count();
    let mut w = Window::new();
    w.press(&mut app, Key::Enter, Modifiers::ALT);
    assert!(w.full);
    assert_eq!(files(), 0, "Alt+Enter extracted the selected file");
    w.press(&mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(files(), 1, "Enter should extract it");
}

#[test]
fn the_view_menu_has_full_screen() {
    let mut app = app_with_disk();
    let mut w = Window::new();
    click_text(&w.ctx, &mut app, "View");
    click_text(&w.ctx, &mut app, "Full Screen");
    w.frame(&mut app, vec![]);
    assert!(app.status.contains("Full screen"), "{}", app.status);
}

#[test]
fn esc_leaves_full_screen_when_it_has_nothing_else_to_do() {
    let mut app = app_with_disk();
    let mut w = Window::new();
    // Not full screen: Esc does nothing.
    w.frame(&mut app, vec![]);
    w.tap(&mut app, Key::Escape);
    assert!(!w.full);
    w.tap(&mut app, Key::F11);

    // A window, Find, a menu and the filter box each take one.
    for win in [Win::Map, Win::Find] {
        app.windows.set(win, true);
        w.frame(&mut app, vec![]);
        w.frame(&mut app, vec![]);
        while app.is_open(win) {
            w.tap(&mut app, Key::Escape);
            assert!(w.full, "{win:?}");
        }
    }
    click_text(&w.ctx, &mut app, "View");
    w.frame(&mut app, vec![]);
    let open = |out: &egui::FullOutput| drawn_texts(out).iter().any(|(t, _)| t == "Disk Map");
    assert!(open(&w.frame(&mut app, vec![])), "the menu didn't open");
    w.tap(&mut app, Key::Escape);
    assert!(w.full, "Esc was for the menu");
    assert!(!open(&w.frame(&mut app, vec![])), "Esc closes the menu");

    w.tap(&mut app, Key::Escape);
    assert!(!w.full, "nothing left to close");
}

#[test]
fn the_window_keeps_its_size_from_before_full_screen() {
    let mut app = app_with_disk();
    let mut w = Window::new();
    let mut kept = MemStorage::default();
    // As eframe does: the window's size is written, then the app saves.
    let save = |app: &mut App, kept: &mut MemStorage, size: &str| {
        kept.set_string("window", size.into());
        eframe::App::save(app, kept);
        kept.get_string("window").unwrap()
    };
    assert_eq!(save(&mut app, &mut kept, "windowed"), "windowed");
    w.tap(&mut app, Key::F11);
    w.frame(&mut app, vec![]);
    assert_eq!(save(&mut app, &mut kept, "whole screen"), "windowed");
    // Saved again, it doesn't take its own answer for the window's.
    assert_eq!(save(&mut app, &mut kept, "whole screen"), "windowed");
    w.tap(&mut app, Key::F11);
    w.frame(&mut app, vec![]);
    assert_eq!(save(&mut app, &mut kept, "moved"), "moved");

    // Resized since eframe last saved: going full screen asks it to save
    // first (it checks after every frame), so the new size is the one kept.
    let mut app2 = app_with_disk();
    let mut w2 = Window::new();
    w2.frame(
        &mut app2,
        vec![egui::Event::Key {
            key: Key::F11,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert_eq!(
        eframe::App::auto_save_interval(&app2),
        std::time::Duration::ZERO
    );
    assert_eq!(save(&mut app2, &mut kept, "resized"), "resized");
    w2.frame(&mut app2, vec![]);
    assert!(w2.full);
    assert_eq!(save(&mut app2, &mut kept, "whole screen"), "resized");
    assert!(eframe::App::auto_save_interval(&app2) > std::time::Duration::from_secs(1));

    // Full screen before anything was saved in this run: the last run's size.
    let mut app = App::new(&[], Some(&kept));
    let mut w = Window::new();
    w.tap(&mut app, Key::F11);
    w.frame(&mut app, vec![]);
    assert_eq!(save(&mut app, &mut kept, "whole screen"), "resized");
    // With no size known, none is kept.
    let mut app = app_with_disk();
    let mut w = Window::new();
    w.tap(&mut app, Key::F11);
    w.frame(&mut app, vec![]);
    assert_eq!(save(&mut app, &mut kept, "whole screen"), "()");
}
