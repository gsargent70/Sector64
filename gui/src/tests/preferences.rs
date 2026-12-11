//! Edit > Settings… and the preferences it gathers (APP-33): what's kept
//! between runs, what Reset Appearance puts back, and the text size.

use super::*;

/// The look and the folders set in Settings are there after a restart;
/// settings from before APP-33 load with a new install's look; a saved
/// value that makes no sense falls back on its own.
#[test]
fn settings_are_kept_and_old_or_bad_ones_load() {
    let mut store = MemStorage::default();
    let mut app = App::new(&[], Some(&store));
    app.text_size.size = 1.3;
    app.show_preview = true;
    app.preview_mode = PreviewMode::Dis;
    app.dual = true;
    app.hide_toolbar = true;
    app.builtin_font = true;
    app.out_dir = "/tmp/out".into();
    app.vice_dir = "/opt/vice/bin".into();
    app.drive.dir = "/opt/opencbm".into();
    eframe::App::save(&mut app, &mut store);
    let app = App::new(&[], Some(&store));
    assert_eq!(app.text_size.size, 1.3);
    assert!(app.show_preview && app.dual && app.hide_toolbar && app.builtin_font);
    assert!(app.preview_mode == PreviewMode::Dis);
    assert_eq!(
        (
            app.out_dir.as_str(),
            app.vice_dir.as_str(),
            app.drive.dir.as_str()
        ),
        ("/tmp/out", "/opt/vice/bin", "/opt/opencbm")
    );

    // A settings file from before: the new install's look.
    let mut old = MemStorage::default();
    eframe::Storage::set_string(&mut old, "out_dir", "\"/tmp\"".into());
    let app = App::new(&[], Some(&old));
    assert_eq!(app.text_size, settings_ui::TextSize::default());
    assert!(!app.show_preview && app.preview_mode == PreviewMode::Hex);
    assert!(!app.hide_toolbar, "the toolbar shows");
    assert!(!app.builtin_font, "an installed C64 Pro Mono wins");
    assert_eq!(app.out_dir, "/tmp");

    // Nonsense: a NaN size, an unknown mode. Each falls back alone.
    let mut bad = MemStorage::default();
    eframe::Storage::set_string(&mut bad, "text_size", "NaN".into());
    eframe::Storage::set_string(&mut bad, "preview_mode", "\"WOBBLE\"".into());
    eframe::Storage::set_string(&mut bad, "preview_pane", "true".into());
    let app = App::new(&[], Some(&bad));
    assert_eq!(app.text_size.size, 1.0);
    assert!(app.preview_mode == PreviewMode::Hex);
    assert!(app.show_preview, "the good value still loads");
    let mut huge = MemStorage::default();
    eframe::Storage::set_string(&mut huge, "text_size", "40.0".into());
    assert_eq!(App::new(&[], Some(&huge)).text_size.size, 3.0);
}

/// Reset Appearance puts back the look only: folders, the update
/// schedule, recent files and the BASIC program stay.
#[test]
fn reset_appearance_leaves_folders_and_schedules_alone() {
    let mut app = App::default();
    app.text_size.size = 1.5;
    app.show_preview = true;
    app.preview_mode = PreviewMode::Gfx;
    app.dual = true;
    app.hide_toolbar = true;
    app.builtin_font = true;
    app.out_dir = "/tmp/out".into();
    app.vice_dir = "/opt/vice".into();
    app.drive.dir = "/opt/cbm".into();
    app.updates.cadence = update::Cadence::Weekly;
    app.recent = vec!["/tmp/a.d64".into()];
    app.basic.text = "10 PRINT".into();
    app.reset_appearance();
    assert_eq!(app.text_size.size, 1.0);
    assert!(!app.show_preview && !app.dual && !app.hide_toolbar);
    assert!(!app.builtin_font);
    assert!(app.preview_mode == PreviewMode::Hex);
    assert_eq!(app.out_dir, "/tmp/out");
    assert_eq!(app.vice_dir, "/opt/vice");
    assert_eq!(app.drive.dir, "/opt/cbm");
    assert_eq!(app.updates.cadence, update::Cadence::Weekly);
    assert_eq!(app.recent, ["/tmp/a.d64"]);
    assert_eq!(app.basic.text, "10 PRINT");
}

/// A size picked in Settings goes to egui; one the keyboard sets (egui's
/// Ctrl+Plus) comes back into the setting, so it's kept too.
#[test]
fn the_text_size_follows_settings_and_the_keyboard() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    let _ = frames(&mut app, &ctx);
    assert_eq!(ctx.zoom_factor(), 1.0);
    app.text_size.size = 1.3;
    let _ = frames(&mut app, &ctx);
    assert!((ctx.zoom_factor() - 1.3).abs() < 0.001);
    // As Ctrl+Plus does.
    ctx.set_zoom_factor(1.4);
    let _ = frames(&mut app, &ctx);
    assert!((app.text_size.size - 1.4).abs() < 0.001);
    assert_eq!(app.text_size.label(), "140%");
    assert!((ctx.zoom_factor() - 1.4).abs() < 0.001, "not pulled back");
}

/// Ctrl+, opens Settings (as Edit > Settings… does), which shows each
/// heading, and Reset Appearance in it works.
#[test]
fn settings_opens_with_ctrl_comma_and_resets_the_look() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let mut app = App::default();
    let input = egui::RawInput {
        modifiers: egui::Modifiers::COMMAND,
        events: vec![egui::Event::Key {
            key: egui::Key::Comma,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.frame_ui(ctx));
    assert!(app.is_open(Win::Settings));
    let out = frames(&mut app, &ctx);
    let texts: Vec<String> = drawn_texts(&out).into_iter().map(|t| t.0).collect();
    for want in [
        "SETTINGS",
        "FOLDERS",
        "UPDATES",
        "APPEARANCE",
        "Reset Appearance",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want} missing: {texts:?}");
    }
    // Its Panes box takes turns with the preview, as View does.
    app.show_preview = true;
    click_text(&ctx, &mut app, "Two disks side by side");
    assert!(app.dual && !app.show_preview, "one or the other");
    app.out_dir = "/tmp/keep".into();
    click_text(&ctx, &mut app, "Reset Appearance");
    assert!(!app.dual);
    assert_eq!(app.out_dir, "/tmp/keep");
}

/// The saved text size wins over the zoom egui keeps in its own memory;
/// without one (settings from before APP-33), egui's zoom is kept.
#[test]
fn the_saved_text_size_wins_over_eguis_own_zoom() {
    let ctx = egui::Context::default();
    ctx.set_zoom_factor(1.1); // as egui's memory restores it
    let mut store = MemStorage::default();
    eframe::Storage::set_string(&mut store, "text_size", "1.0".into());
    let mut app = App::new(&[], Some(&store));
    let _ = frames(&mut app, &ctx);
    assert!(
        (ctx.zoom_factor() - 1.0).abs() < 0.001,
        "{}",
        ctx.zoom_factor()
    );
    assert_eq!(app.text_size.size, 1.0);

    let ctx = egui::Context::default();
    ctx.set_zoom_factor(1.3);
    let mut app = App::new(&[], Some(&MemStorage::default()));
    let _ = frames(&mut app, &ctx);
    assert!((app.text_size.size - 1.3).abs() < 0.001, "kept egui's");
}

/// Settings stays on the screen in a small window at a large text size
/// (600×400 points is a 900×600 window at 150%): its folder rows pushed it
/// past both edges.
#[test]
fn settings_fits_a_small_window_at_a_large_text_size() {
    for (w, h) in [(600.0, 400.0), (450.0, 300.0), (1280.0, 800.0)] {
        let ctx = egui::Context::default();
        load_c64_font(&ctx);
        apply_c64_theme(&ctx);
        let mut app = App {
            out_dir: "/home/someone/a/long/output/folder/name".into(),
            ..Default::default()
        };
        app.windows.set(Win::Settings, true);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        for _ in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| app.frame_ui(ctx));
        }
        let rect = ctx
            .memory(|m| m.area_rect(egui::Id::new("SETTINGS")))
            .expect("the Settings window");
        assert!(
            rect.min.x >= -0.5
                && rect.max.x <= w + 0.5
                && rect.min.y >= -0.5
                && rect.max.y <= h + 0.5,
            "{w}×{h}: the window is at {rect:?}"
        );
    }
}

/// APP-40: the font choice takes effect on the next frame, both ways,
/// and the pictures use the font the interface is drawn in.
#[test]
fn the_built_in_font_can_be_chosen_and_unchosen() {
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let mut app = App {
        builtin_font: true,
        ..App::default()
    };
    frames(&mut app, &ctx);
    assert!(app.font_builtin);
    assert_eq!(&*c64_font_bytes(app.font_builtin), BUILTIN_FONT);
    // Back to C64 Pro Mono, when it's installed.
    app.builtin_font = false;
    frames(&mut app, &ctx);
    let installed = find_c64_font();
    assert_eq!(app.font_builtin, installed.is_none());
    match installed {
        Some(b) => assert_eq!(&*c64_font_bytes(app.font_builtin), &b[..]),
        None => assert_eq!(&*c64_font_bytes(app.font_builtin), BUILTIN_FONT),
    }
    assert_eq!(app.font_loaded, Some(false));
}

/// APP-44: without vsync, an animation that asks for the next frame at once
/// gets 120 a second, and a frame that comes later than that doesn't wait.
#[cfg(target_os = "linux")]
#[test]
fn animations_do_not_draw_flat_out() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let mut pacer = FramePacer::default();
    assert_eq!(pacer.wait(now), Duration::ZERO, "the first frame");
    pacer.last = Some(now);
    assert_eq!(pacer.wait(now), FramePacer::MIN_FRAME);
    let left = pacer.wait(now + Duration::from_millis(5));
    assert!(left > Duration::ZERO && left < Duration::from_millis(4));
    assert_eq!(pacer.wait(now + Duration::from_millis(100)), Duration::ZERO);

    // Asking again straight after each frame, as the spinner does.
    let mut pacer = FramePacer::default();
    let start = Instant::now();
    for _ in 0..13 {
        pacer.pace();
    }
    assert!(start.elapsed() >= FramePacer::MIN_FRAME * 12);
}
