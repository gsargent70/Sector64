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
    app.regular_font = true;
    app.out_dir = "/tmp/out".into();
    app.vice_dir = "/opt/vice/bin".into();
    app.drive.dir = "/opt/opencbm".into();
    app.vice_each_new = true;
    eframe::App::save(&mut app, &mut store);
    let app = App::new(&[], Some(&store));
    assert_eq!(app.text_size.size, 1.3);
    assert!(app.show_preview && app.dual && app.hide_toolbar);
    assert!(app.builtin_font && app.regular_font && app.vice_each_new);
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
    assert!(!app.regular_font, "the C64 look stays the default");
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
    app.regular_font = true;
    app.out_dir = "/tmp/out".into();
    app.vice_dir = "/opt/vice".into();
    app.drive.dir = "/opt/cbm".into();
    app.updates.cadence = update::Cadence::Weekly;
    app.recent = vec!["/tmp/a.d64".into()];
    app.basic.text = "10 PRINT".into();
    app.reset_appearance();
    assert_eq!(app.text_size.size, 1.0);
    assert!(!app.show_preview && !app.dual && !app.hide_toolbar);
    assert!(!app.builtin_font && !app.regular_font);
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
        "APPEARANCE",
        "WINDOWS",
        "FOLDERS",
        "Reset Appearance",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want} missing: {texts:?}");
    }
    // The last heading is a scroll away in a window this tall.
    let tall = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 1100.0),
        )),
        ..Default::default()
    };
    for last in [false, true] {
        let out = ctx.run(tall.clone(), |ctx| app.frame_ui(ctx));
        let shown = drawn_texts(&out).iter().any(|(t, _)| t == "UPDATES");
        assert!(shown || !last, "UPDATES missing");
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
    assert_eq!(app.font_loaded, Some((false, false)));
}

/// How each text in `out` containing `what` was drawn: the font families
/// it used.
fn families_of(out: &egui::FullOutput, what: &str) -> Vec<egui::FontFamily> {
    fn walk(shape: &egui::Shape, what: &str, acc: &mut Vec<egui::FontFamily>) {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(what) => {
                let sections = &t.galley.job.sections;
                acc.extend(sections.iter().map(|s| s.format.font_id.family.clone()));
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, what, acc)),
            _ => {}
        }
    }
    let mut acc = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, what, &mut acc);
    }
    acc
}

/// How wide `text` is in `style`, and the glyphs' places in the font
/// texture, which tell one font from another.
fn laid_out(ctx: &egui::Context, style: egui::TextStyle, text: &str) -> (f32, Vec<[u16; 2]>) {
    let font = style.resolve(&ctx.style());
    let g = ctx.fonts(|f| f.layout_no_wrap(text.into(), font, Color32::WHITE));
    let glyphs = g.rows.iter().flat_map(|r| &r.glyphs);
    (g.size().x, glyphs.map(|c| c.uv_rect.min).collect())
}

/// APP-47: with the Regular interface font, the menus and windows are in
/// an ordinary font and what's on the disk stays in the C64 one; with the
/// C64 font (the default) there's one look for all of it.
#[test]
fn the_regular_font_changes_the_interface_but_not_the_disk() {
    use egui::{FontFamily, TextStyle};
    const ALL: &str = "Open… — Ctrl+K ⚠ ✓ ▸ LOAD\"$\",8";
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let mut app = app_with_disk();
    app.add("HELLO".into(), &[1, 2, 3]);
    app.pane.selected = Some(0);
    app.show_preview = true;
    frames(&mut app, &ctx);
    let c64 = laid_out(&ctx, TextStyle::Monospace, ALL);
    for style in [TextStyle::Body, TextStyle::Button, fixed_text()] {
        assert_eq!(laid_out(&ctx, style.clone(), ALL), c64, "{style:?}");
    }

    // Switched as a user does, in the Settings window.
    app.windows.set(Win::Settings, true);
    frames(&mut app, &ctx);
    click_text(&ctx, &mut app, "Regular");
    assert!(app.regular_font);
    app.windows.set(Win::Settings, false);
    app.windows.set(Win::Help, true);
    let out = frames(&mut app, &ctx);
    let width = |style, text| laid_out(&ctx, style, text).0;
    assert!(width(TextStyle::Body, "iiii") < width(TextStyle::Body, "MMMM"));
    // Columns still line up, in a font that isn't the C64's.
    assert_eq!(width(fixed_text(), "iiii"), width(fixed_text(), "MMMM"));
    assert!(width(fixed_text(), "MMMM") < width(TextStyle::Monospace, "MMMM"));
    for (text, family) in [
        ("File", FontFamily::Proportional),
        ("Filter:", FontFamily::Proportional),
        (
            "THE PETSCII FONT",
            fixed_text().resolve(&ctx.style()).family,
        ),
        ("HELLO", FontFamily::Monospace),
        ("BLK", FontFamily::Monospace),
        (&app.pane.title, FontFamily::Monospace),
        ("01 02 03", FontFamily::Monospace),
    ] {
        let drawn = families_of(&out, text);
        assert!(drawn.contains(&family), "{text}: {drawn:?}");
    }
    assert!(!families_of(&out, "File").contains(&FontFamily::Monospace));

    // And back: the C64 look again, the same as before.
    app.regular_font = false;
    frames(&mut app, &ctx);
    for style in [TextStyle::Body, TextStyle::Button, fixed_text()] {
        assert_eq!(laid_out(&ctx, style.clone(), ALL).0, c64.0, "{style:?}");
    }
}

/// APP-47: every character the interface's own text uses is in the
/// ordinary font too, so none shows as an empty box.
#[test]
fn the_regular_font_has_every_character_the_interface_uses() {
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let mut app = App {
        regular_font: true,
        ..App::default()
    };
    frames(&mut app, &ctx);
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut used = std::collections::BTreeSet::new();
    for e in std::fs::read_dir(src).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_some_and(|x| x == "rs") {
            let text = std::fs::read_to_string(path).unwrap();
            let code = text.lines().filter(|l| !l.trim_start().starts_with("//"));
            used.extend(code.flat_map(str::chars).filter(|c| !c.is_ascii()));
        }
    }
    used.extend(MANUAL.chars().filter(|c| !c.is_ascii()));
    assert!(used.contains(&'…'), "found the sources");
    for style in [egui::TextStyle::Body, fixed_text()] {
        let font = style.resolve(&ctx.style());
        let missing: Vec<char> = used
            .iter()
            .copied()
            .filter(|&c| !ctx.fonts(|f| f.has_glyph(&font, c)))
            .collect();
        assert!(missing.is_empty(), "{style:?} lacks {missing:?}");
    }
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

/// Hand test 21: on a computer without C64 Pro Mono the window draws in
/// the built-in C64 font, and Export Directory ▸ Picture (PNG) works. The
/// test runs itself again in a child process that can't find the font:
/// its home folder is empty and fontconfig has no font folders.
#[test]
fn without_c64_pro_mono_the_built_in_font_is_used() {
    const CHILD: &str = "S64_NO_FONT_CHILD";
    if std::env::var_os(CHILD).is_some() {
        assert!(find_c64_font().is_none(), "C64 Pro Mono was found");
        let ctx = egui::Context::default();
        apply_c64_theme(&ctx);
        let mut app = app_with_disk();
        app.add("HELLO".into(), b"\x01\x08hi");
        frames(&mut app, &ctx);
        assert!(app.font_builtin, "the built-in font stands in");
        assert_eq!(&*c64_font_bytes(app.font_builtin), BUILTIN_FONT);
        // The C64 font's PETSCII characters are there to draw.
        let font = egui::FontId::monospace(16.0);
        assert!(ctx.fonts(|f| f.has_glyph(&font, petscii_glyph(0x41).unwrap())));
        assert!(ctx.fonts(|f| f.has_glyph(&font, petscii_glyph(0xA6).unwrap())));
        // The picture is the one the built-in font draws.
        let dir = crate::test_temp::dir("s64-nofont");
        std::fs::create_dir_all(&dir).unwrap();
        app.export_directory(DirExport::Png, &dir.join("found.png"));
        app.builtin_font = true;
        frames(&mut app, &ctx);
        app.export_directory(DirExport::Png, &dir.join("chosen.png"));
        let found = std::fs::read(dir.join("found.png")).unwrap();
        assert!(found.starts_with(b"\x89PNG"), "{}", app.status);
        assert_eq!(found, std::fs::read(dir.join("chosen.png")).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let home = crate::test_temp::dir("s64-nofont-home");
    std::fs::create_dir_all(&home).unwrap();
    let conf = home.join("fonts.conf");
    std::fs::write(
        &conf,
        "<?xml version=\"1.0\"?>\n<fontconfig></fontconfig>\n",
    )
    .unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::preferences::without_c64_pro_mono_the_built_in_font_is_used",
            "--test-threads=1",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .env("HOME", &home)
        .env("XDG_DATA_HOME", home.join("share"))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("FONTCONFIG_FILE", &conf)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && text.contains("1 passed"),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&home);
}

/// APP-22: a theme picked in Settings recolours the window at once, icons
/// too, is kept, and Reset Appearance goes back to C64 blue. An unknown one
/// (from a newer version) is C64 blue.
#[test]
fn a_theme_recolours_the_window_and_is_kept() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let mut app = app_with_disk();
    let _ = frames(&mut app, &ctx);
    let old_icons = app.icons.as_ref().unwrap().folder.id();
    app.windows.set(Win::Settings, true);
    click_text(&ctx, &mut app, "C64 blue");
    click_text(&ctx, &mut app, "Light");
    assert_eq!(app.theme, Theme::Light);
    let _ = frames(&mut app, &ctx);
    let light = Theme::Light.colors();
    assert_eq!(ctx.style().visuals.panel_fill, light.bg);
    assert_eq!(c64::text(), light.text);
    assert_ne!(app.icons.as_ref().unwrap().folder.id(), old_icons);

    let mut store = MemStorage::default();
    eframe::App::save(&mut app, &mut store);
    assert_eq!(App::new(&[], Some(&store)).theme, Theme::Light);
    eframe::Storage::set_string(&mut store, "theme", "\"Mauve\"".into());
    assert_eq!(App::new(&[], Some(&store)).theme, Theme::C64);

    click_text(&ctx, &mut app, "Reset Appearance");
    let _ = frames(&mut app, &ctx);
    assert_eq!(
        ctx.style().visuals.panel_fill,
        Theme::C64.colors().bg,
        "back to blue"
    );
}

/// APP-56: a VICE palette chosen in Settings recolours the picture on show,
/// the gallery and the directory PNG, is kept without its file, and one that
/// can't be read changes nothing.
#[test]
fn a_vice_palette_recolours_pictures_and_is_kept() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let mut app = app_with_disk();
    let mut koala = vec![0x00, 0x60];
    koala.extend((0..10001u32).map(|i| (i * 7) as u8));
    app.add("KOALA PIC".into(), &koala);
    app.pane.selected = app.pane.nodes.iter().position(|n| n.name == "KOALA PIC");
    app.show_preview = true;
    app.preview_mode = PreviewMode::Pic;
    app.apply(Act::ToggleGallery);
    let _ = frames(&mut app, &ctx);
    let shown = |app: &App| {
        let pic = app.pane.pic_cache.as_ref().unwrap();
        (
            pic.pic.as_ref().unwrap().1.id(),
            app.gallery.as_ref().unwrap().pics[0].tex.id(),
        )
    };
    let before = shown(&app);
    let png = |app: &App| {
        let lines = sector64::dirlisting::ScreenLine {
            chars: b"X".to_vec(),
            reverse: vec![false],
        };
        crate::dirpng::directory_png(&c64_font_bytes(app.font_builtin), &[lines], 1).unwrap()
    };
    let old_png = png(&app);

    let dir = std::env::temp_dir().join(format!("s64-palette-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("greens.vpl");
    let text: String = (0..16).map(|i| format!("00 {:02x} 00\n", i * 16)).collect();
    std::fs::write(&file, format!("# NAME:Greens\n{text}")).unwrap();
    let bad = dir.join("bad.vpl");
    std::fs::write(&bad, "hello\n").unwrap();
    app.windows.set(Win::Settings, true);
    click_text(&ctx, &mut app, "VICE Palette…");
    app.answer(vec![bad]);
    assert!(
        app.status.contains("isn't a VICE palette"),
        "{}",
        app.status
    );
    assert_eq!(app.palette, None);
    click_text(&ctx, &mut app, "VICE Palette…");
    app.answer(vec![file]);
    std::fs::remove_dir_all(&dir).unwrap();
    let _ = frames(&mut app, &ctx);
    assert_eq!(c64_color(15), egui::Color32::from_rgb(0, 0xF0, 0));
    let after = shown(&app);
    assert!(before.0 != after.0 && before.1 != after.1, "drawn again");
    assert_ne!(png(&app), old_png);

    let mut store = MemStorage::default();
    eframe::App::save(&mut app, &mut store);
    let again = App::new(&[], Some(&store));
    assert_eq!(again.palette.as_ref().unwrap().name, "Greens");
    assert_eq!(again.palette, app.palette);

    click_text(&ctx, &mut app, "Built-in");
    let _ = frames(&mut app, &ctx);
    assert_eq!(png(&app), old_png);
    eframe::App::save(&mut app, &mut store);
    assert_eq!(App::new(&[], Some(&store)).palette, None);
}
