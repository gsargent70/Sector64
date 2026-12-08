//! The update checker (APP-26): the first-run question, checks, installs and failures.

use super::*;

#[test]
fn the_update_question_comes_once_and_the_answer_is_kept() {
    let mut store = MemStorage::default();
    let mut app = App::new(&[], Some(&store));
    assert!(app.updates.ask_now, "the first run asks");
    assert_eq!(app.updates.cadence, update::Cadence::Off);
    // Answer "Check weekly" by clicking it.
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    click_text(&ctx, &mut app, "Check weekly");
    assert!(!app.updates.ask_now);
    assert_eq!(app.updates.cadence, update::Cadence::Weekly);
    eframe::App::save(&mut app, &mut store);
    // The next start doesn't ask, and the first weekly check is a week off
    // (so no check starts here).
    let app = App::new(&[], Some(&store));
    assert!(!app.updates.ask_now && app.updates.asked);
    assert_eq!(app.updates.cadence, update::Cadence::Weekly);
    assert!(!app.updates.busy());
    // Settings from before the update checker load as before: it asks.
    let mut old = MemStorage::default();
    eframe::Storage::set_string(&mut old, "out_dir", "\"/tmp\"".into());
    let app = App::new(&[], Some(&old));
    assert!(app.updates.ask_now);
    // Tests without settings never ask or check.
    let app = App::new(&[], None);
    assert!(!app.updates.ask_now && !app.updates.busy());
}

/// Run frames, clicking the text `label` where it's drawn.
fn click_text(ctx: &egui::Context, app: &mut App, label: &str) {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
    let frame = |app: &mut App, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| app.frame_ui(ctx))
    };
    frame(app, vec![]);
    let out = frame(app, vec![]);
    let (_, at) = drawn_texts(&out)
        .into_iter()
        .find(|(t, _)| t == label)
        .unwrap_or_else(|| panic!("no \"{label}\" on screen"));
    let pos = at.center();
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(app, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(app, vec![button(false)]);
}

/// Run frames until the update checker's background work is done.
fn settle_updates(ctx: &egui::Context, app: &mut App) -> Vec<String> {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
    let started = std::time::Instant::now();
    loop {
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| app.frame_ui(ctx),
        );
        if !app.updates.busy() {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| app.frame_ui(ctx),
            );
            let _ = out;
            return drawn_texts(&ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| app.frame_ui(ctx),
            ))
            .into_iter()
            .map(|(t, _)| t)
            .collect();
        }
        let _ = out;
        assert!(started.elapsed().as_secs() < 30, "the update checker hung");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn check_for_updates_finds_installs_and_offers_a_restart() {
    use std::collections::HashMap;
    use update::tests::*;
    let (pk, sk) = test_key();
    let name = update::Platform::Linux.asset("99.0.0");
    let pkg = linux_package("99.0.0", b"new gui");
    let sig = sign(&sk, &pkg, &format!("sector64 v99.0.0 {name}"));
    let files = serve(HashMap::from([
        (format!("/dl/{name}"), (200, pkg, None)),
        (format!("/dl/{name}.minisig"), (200, sig.into_bytes(), None)),
    ]));
    let json = github_json(&files, "v99.0.0", &[&name, &format!("{name}.minisig")]);
    let api = serve(HashMap::from([(
        "/latest".to_string(),
        (200, json.into_bytes(), None),
    )]));
    let root = installed_linux("gui-flow");
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let mut app = App::new(&[], None);
    app.updates.github_url = format!("{api}/latest");
    app.updates.key = pk;
    app.updates.kind = Some(update::InstallKind::Package {
        platform: update::Platform::Linux,
        root: root.clone(),
        app: None,
    });
    click_text(&ctx, &mut app, "Help");
    click_text(&ctx, &mut app, "Check for Updates…");
    assert!(app.updates.show);
    let texts = settle_updates(&ctx, &mut app);
    assert!(
        texts.iter().any(|t| t == "Sector64 99.0.0 is out."),
        "{texts:?}"
    );
    assert!(texts.iter().any(|t| t.contains("things")), "the notes show");
    click_text(&ctx, &mut app, "Download and Install");
    let texts = settle_updates(&ctx, &mut app);
    assert!(
        texts.iter().any(|t| t.contains("99.0.0 is installed")),
        "{texts:?}"
    );
    assert_eq!(
        std::fs::read(root.join("bin/sector64-gui")).unwrap(),
        b"new gui"
    );
    // Restart Now closes the window (through the unsaved-changes check)
    // and leaves the new copy to start as this one goes.
    click_text(&ctx, &mut app, "Restart Now");
    assert_eq!(app.updates.restart, Some(root.join("bin/sector64-gui")));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn update_check_failures_and_copies_that_cant_update_say_so() {
    use std::collections::HashMap;
    use update::tests::*;
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    // The server answers with an error.
    let api = serve(HashMap::new());
    let mut app = App::new(&[], None);
    app.updates.github_url = format!("{api}/latest");
    app.apply(Act::CheckForUpdates);
    let texts = settle_updates(&ctx, &mut app);
    assert!(texts.iter().any(|t| t.contains("error 404")), "{texts:?}");
    // The same version: nothing to do.
    let json = github_json("http://x", &format!("v{}", update::VERSION), &[]);
    let api = serve(HashMap::from([(
        "/latest".to_string(),
        (200, json.into_bytes(), None),
    )]));
    app.updates.github_url = format!("{api}/latest");
    click_text(&ctx, &mut app, "Check Now");
    let texts = settle_updates(&ctx, &mut app);
    assert!(
        texts
            .iter()
            .any(|t| t.contains("You have the newest version")),
        "{texts:?}"
    );
    // A newer one for a copy built from source: the download page, and why.
    let json = github_json("http://x", "v99.0.0", &[]);
    let api = serve(HashMap::from([(
        "/latest".to_string(),
        (200, json.into_bytes(), None),
    )]));
    app.updates.github_url = format!("{api}/latest");
    app.updates.kind = Some(update::InstallKind::Elsewhere("built from source".into()));
    click_text(&ctx, &mut app, "Check Now");
    let texts = settle_updates(&ctx, &mut app);
    assert!(texts.iter().any(|t| t == "Open Download Page"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Download and Install"));
    assert!(texts
        .iter()
        .any(|t| t.contains("can't update itself: built from source")));
    // Skip This Version: automatic checks keep quiet about it from now on.
    click_text(&ctx, &mut app, "Skip This Version");
    assert_eq!(app.updates.skip, "99.0.0");
    assert!(!app.updates.show);
    app.start_update_check(true);
    settle_updates(&ctx, &mut app);
    assert!(!app.updates.show, "a skipped version doesn't pop up");
    // An automatic check that fails says nothing.
    let api = serve(HashMap::new());
    app.updates.github_url = format!("{api}/latest");
    app.start_update_check(true);
    settle_updates(&ctx, &mut app);
    assert!(!app.updates.show);
    // But a newer, unskipped version opens the window by itself.
    let json = github_json("http://x", "v99.0.1", &[]);
    let api = serve(HashMap::from([(
        "/latest".to_string(),
        (200, json.into_bytes(), None),
    )]));
    app.updates.github_url = format!("{api}/latest");
    app.start_update_check(true);
    let texts = settle_updates(&ctx, &mut app);
    assert!(app.updates.show);
    assert!(
        texts.iter().any(|t| t == "Sector64 99.0.1 is out."),
        "{texts:?}"
    );
}
