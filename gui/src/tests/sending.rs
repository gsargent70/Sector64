//! Tools > Send to Ultimate… (TOOL-04), against the fake device in
//! `ultimate::tests`.

use super::*;
use crate::ultimate::tests::ultimate as fake_ultimate;
use crate::ultimate::Mode;
use crate::ultimate_ui::Send;

/// Run frames until the request in flight is answered.
fn answered(app: &mut App, ctx: &egui::Context) -> Vec<String> {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        assert!(std::time::Instant::now() < until, "no answer");
        let out = frames(app, ctx);
        if !app.ultimate.busy() {
            return drawn_texts(&out).into_iter().map(|(t, _)| t).collect();
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn the_window_tests_runs_and_mounts_on_the_device() {
    let (address, seen) = fake_ultimate("secret", false);
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let mut app = app_with_disk();
    let prg = b"\x01\x08\x0b\x08\x0a\x00\x9e2061\x00\x00\x00\x60".to_vec();
    app.add("GAME".into(), &prg);
    app.add("NOTES".into(), b"\x01\x08more");
    app.pane.selected = Some(0);

    app.apply(Act::Ultimate);
    assert!(app.is_open(Win::Ultimate));
    app.ultimate.address = address;
    app.ultimate.password = "secret".into();

    click_text(&ctx, &mut app, "Test");
    let texts = answered(&mut app, &ctx);
    let said = "C64 Ultimate, firmware 1.2.1, named c64u answered";
    assert_eq!(app.status, said);
    assert!(texts.iter().any(|t| t == said), "{texts:?}");

    click_text(&ctx, &mut app, "Run \"GAME\"");
    answered(&mut app, &ctx);
    assert_eq!(app.status, "Sent \"GAME\" to the Ultimate to run");

    // The disk as it is now, unsaved edits and all, in the drive chosen.
    app.ultimate.drive = 'b';
    app.ultimate.mode = Mode::Unlinked;
    click_text(&ctx, &mut app, "Mount \"UNDO TEST\"");
    answered(&mut app, &ctx);
    assert_eq!(app.status, "Put \"UNDO TEST\" in the Ultimate's drive B");

    let seen = seen.lock().unwrap().clone();
    let paths: Vec<&str> = seen.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/v1/info",
            "/v1/runners:run_prg",
            "/v1/drives/b:mount?type=d64&mode=unlinked"
        ]
    );
    assert!(seen.iter().all(|s| s.password.as_deref() == Some("secret")));
    assert!(seen[1].body == prg);
    let sent = Disk::load(seen[2].body.clone()).unwrap();
    let dir = sent.directory().unwrap();
    let names: Vec<&str> = dir.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["GAME", "NOTES"]);
    assert_eq!(
        sent.read_file(dir[0].first_track, dir[0].first_sector)
            .unwrap(),
        prg
    );

    // Esc closes it.
    app.close_window(Win::Ultimate);
    assert!(!app.is_open(Win::Ultimate));
}

#[test]
fn the_address_is_kept_and_the_password_is_not() {
    let mut app = app_with_disk();
    app.ultimate.address = "c64u".into();
    app.ultimate.password = "secret".into();
    app.ultimate.drive = 'b';
    app.ultimate.mode = Mode::Unlinked;
    let mut kept = MemStorage::default();
    eframe::App::save(&mut app, &mut kept);
    assert!(
        kept.0.values().all(|v| !v.contains("secret")),
        "the password was saved"
    );
    let again = App::new(&[], Some(&kept));
    assert_eq!(again.ultimate.address, "c64u");
    assert_eq!(again.ultimate.password, "");
    assert_eq!(
        (again.ultimate.drive, again.ultimate.mode),
        ('b', Mode::Unlinked)
    );
    // Settings from before the window existed.
    let fresh = App::new(&[], Some(&MemStorage::default()));
    assert_eq!(
        (fresh.ultimate.address.as_str(), fresh.ultimate.drive),
        ("", 'a')
    );
}

#[test]
fn what_cant_be_sent_is_said_without_asking_the_device() {
    let (address, seen) = fake_ultimate("", false);
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.ultimate.address = address.clone();

    // Nothing open.
    app.ultimate_send(Send::Run);
    assert_eq!(
        app.status,
        "Select a program (a PRG file) to run on the Ultimate"
    );
    app.ultimate_send(Send::Mount);
    assert_eq!(
        app.status,
        "Open a disk image to put in the Ultimate's drive"
    );

    // A SEQ file isn't a program; an 8050 disk doesn't go in its drives.
    let mut app = app_with_disk();
    app.ultimate.address = address;
    app.add_type = 1;
    app.add("TEXT".into(), b"hello");
    app.pane.selected = Some(0);
    app.ultimate_send(Send::Run);
    assert_eq!(
        app.status,
        "Select a program (a PRG file) to run on the Ultimate"
    );
    app.pane.disk.as_mut().unwrap().disk = Disk::format_d80("BIG", "80");
    app.pane.refresh();
    app.ultimate_send(Send::Mount);
    assert_eq!(
        app.status,
        "An Ultimate's drives don't take an 8050 or 8250 disk"
    );

    // No address, or one that isn't.
    let mut app = app_with_disk();
    app.ultimate_send(Send::Mount);
    assert!(app.status.starts_with("Enter the Ultimate's address first"));
    app.ultimate.address = "not an address".into();
    app.ultimate_send(Send::Test);
    assert!(app.status.contains("isn't an address"), "{}", app.status);
    assert!(!app.ultimate.busy());
    assert!(seen.lock().unwrap().is_empty(), "nothing was sent");

    // The window says the same, in its own line.
    app.apply(Act::Ultimate);
    let out = frames(&mut app, &ctx);
    let texts: Vec<String> = drawn_texts(&out).into_iter().map(|(t, _)| t).collect();
    assert!(
        texts.iter().any(|t| t.contains("isn't an address")),
        "{texts:?}"
    );
}

#[test]
fn a_device_that_refuses_or_isnt_there_is_reported() {
    let (address, _) = fake_ultimate("secret", false);
    let ctx = egui::Context::default();
    let mut app = app_with_disk();
    app.ultimate.address = address;
    app.ultimate_send(Send::Mount);
    answered(&mut app, &ctx);
    assert_eq!(
        app.status,
        "The Ultimate refused: its network password is missing or wrong"
    );
    assert_eq!(app.ultimate.result, Some(Err(app.status.clone())));

    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    app.ultimate.address = closed.local_addr().unwrap().to_string();
    drop(closed);
    app.ultimate_send(Send::Test);
    answered(&mut app, &ctx);
    assert!(
        app.status.starts_with("Couldn't reach the Ultimate ("),
        "{}",
        app.status
    );
}
