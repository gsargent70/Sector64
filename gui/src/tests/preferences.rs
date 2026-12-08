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
    app.out_dir = "/tmp/out".into();
    app.vice_dir = "/opt/vice/bin".into();
    app.drive.dir = "/opt/opencbm".into();
    eframe::App::save(&mut app, &mut store);
    let app = App::new(&[], Some(&store));
    assert_eq!(app.text_size.size, 1.3);
    assert!(app.show_preview && app.dual && app.hide_toolbar);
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
    app.out_dir = "/tmp/out".into();
    app.vice_dir = "/opt/vice".into();
    app.drive.dir = "/opt/cbm".into();
    app.updates.cadence = update::Cadence::Weekly;
    app.recent = vec!["/tmp/a.d64".into()];
    app.basic.text = "10 PRINT".into();
    app.reset_appearance();
    assert_eq!(app.text_size.size, 1.0);
    assert!(!app.show_preview && !app.dual && !app.hide_toolbar);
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
