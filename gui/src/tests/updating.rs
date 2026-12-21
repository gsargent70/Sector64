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

/// The first-run question waits for the start screen: never over a file
/// that has just opened, as on a first run with a file double-clicked.
#[test]
fn the_update_question_waits_while_a_file_is_open() {
    let store = MemStorage::default();
    let dir = scratch("ask-later");
    let disk = dir.join("game.d64");
    std::fs::write(&disk, Disk::format("GAME", "01").as_bytes()).unwrap();
    let ctx = egui::Context::default();
    let shown = |app: &mut App| {
        let out = frames(app, &ctx);
        drawn_texts(&out)
            .iter()
            .any(|(t, _)| t == "CHECK FOR UPDATES?")
    };
    let mut app = App::new(&[disk.display().to_string()], Some(&store));
    assert!(app.updates.ask_now && app.pane.disk.is_some());
    assert!(!shown(&mut app), "asked over the file");
    assert!(app.updates.ask_now, "still to ask");
    // APP-43: nor over why a file couldn't be opened.
    let bad = dir.join("cut-short.d64");
    std::fs::write(&bad, [0u8; 1000]).unwrap();
    let mut app = App::new(&[bad.display().to_string()], Some(&store));
    finish_loading(&mut app);
    assert!(app.pane.open_error.is_some());
    assert!(!shown(&mut app), "asked over the message");
    assert!(app.updates.ask_now, "still to ask");
    let mut app = App::new(&[], Some(&store));
    assert!(shown(&mut app), "asked on the start screen");
}

/// Hand test 23: with "Once a day" on, the first start of a day checks
/// and stays quiet when there's nothing new, a second start that day
/// doesn't check, and the next day's start checks again and shows the
/// window for a new version.
#[test]
fn once_a_day_checks_on_the_next_day_and_is_quiet_with_nothing_new() {
    use std::collections::HashMap;
    use update::tests::*;
    let answer = |tag: &str| {
        let json = github_json("http://127.0.0.1:9", tag, &[]);
        serve(HashMap::from([(
            "/latest".to_string(),
            (200, json.into_bytes(), None),
        )]))
    };
    let same = answer(&format!("v{}", update::VERSION));
    let newer = answer("v99.0.0");
    let mut store = MemStorage::default();
    eframe::set_value(&mut store, "update_asked", &true);
    eframe::set_value(&mut store, "update_cadence", &update::Cadence::Daily.code());
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let start = |store: &MemStorage, now: u64, server: &str| {
        let mut app = App::new(&[], None);
        app.init_updates_at(
            Some(store),
            now,
            format!("{server}/latest"),
            format!("{server}/itch"),
        );
        app
    };
    let day = 86_400;
    let now = update::now_secs();

    // The first start: it checks, finds this version, and says nothing.
    let mut app = start(&store, now, &same);
    assert!(app.updates.busy(), "the first start checks");
    let texts = settle_updates(&ctx, &mut app);
    assert!(
        !app.updates.show && app.updates.found.is_none(),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t.contains("CHECK FOR UPDATES")));
    assert!(app.updates.last_check >= now, "the check is remembered");
    eframe::App::save(&mut app, &mut store);

    // Later the same day: no check.
    let app = start(&store, now + 3 * 3600, &newer);
    assert!(!app.updates.busy(), "no second check the same day");

    // The next day: it checks, and the new version opens the window.
    let mut app = start(&store, now + day + 60, &newer);
    assert!(app.updates.busy(), "the next day checks");
    let texts = settle_updates(&ctx, &mut app);
    assert!(app.updates.show, "the window opens by itself");
    assert!(
        texts.iter().any(|t| t == "Sector64 99.0.0 is out."),
        "{texts:?}"
    );
}
