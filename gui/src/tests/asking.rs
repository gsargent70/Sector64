//! File windows (APP-45): the window keeps drawing while one is open, takes
//! no input meanwhile, and what waited for the answer happens after it.

use super::*;

/// The unsaved-changes question, put up as Open would.
fn unsaved(path: Option<PathBuf>) -> App {
    let mut app = app_with_disk();
    app.pane.disk.as_mut().unwrap().path = path;
    app.add("ONE".into(), b"\x01\x08");
    assert!(app.pane.is_dirty());
    app
}

/// Asking opens no file window in tests; frames go on, and only the answer
/// does what was asked for.
#[test]
fn frames_go_on_while_a_file_window_is_open() {
    let dir = crate::test_temp::dir("s64-ask");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.d64");
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);

    let mut app = unsaved(None);
    app.apply(Act::Save);
    let out = frames(&mut app, &ctx);
    assert_eq!(app.asking.as_ref().map(|a| a.pick), Some(Pick::Save));
    assert!(
        drawn_texts(&out)
            .iter()
            .any(|(t, _)| t.contains("Choose where to save")),
        "the window says what it's waiting for"
    );
    assert!(app.pane.is_dirty());

    // Cancelled: nothing saved, nothing lost, and it can be asked again.
    app.answer(vec![]);
    frames(&mut app, &ctx);
    assert!(app.asking.is_none() && app.pane.is_dirty() && !path.exists());

    app.apply(Act::Save);
    app.answer(vec![path.clone()]);
    assert!(!app.pane.is_dirty());
    assert_eq!(app.pane.disk.as_ref().unwrap().path, Some(path.clone()));
    assert_eq!(std::fs::read(&path).unwrap().len(), 174_848);
}

/// While a file window is open, clicks, keys and dropped files do nothing,
/// but a key or button let go is let go.
#[test]
fn no_input_is_taken_while_a_file_window_is_open() {
    let key = |pressed| egui::Event::Key {
        key: egui::Key::Z,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    let button = |pressed| egui::Event::PointerButton {
        pos: egui::pos2(9.0, 9.0),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let input = || egui::RawInput {
        events: vec![
            key(true),
            key(false),
            button(true),
            button(false),
            egui::Event::PointerMoved(egui::pos2(9.0, 9.0)),
            egui::Event::Text("a".into()),
        ],
        dropped_files: vec![egui::DroppedFile::default()],
        ..Default::default()
    };
    let mut app = unsaved(None);
    let mut i = input();
    app.hold_input(&mut i);
    assert_eq!((i.events.len(), i.dropped_files.len()), (6, 1));

    app.apply(Act::Save);
    let mut i = input();
    app.hold_input(&mut i);
    assert_eq!(
        i.events,
        [key(false), button(false), egui::Event::PointerGone]
    );
    assert!(i.dropped_files.is_empty());

    // A frame without input stays without: any event makes egui draw again.
    let mut i = egui::RawInput::default();
    app.hold_input(&mut i);
    assert!(i.events.is_empty());
}

/// A file that finishes opening doesn't take the disk's place while the
/// question is about that disk.
#[test]
fn a_file_opening_waits_for_the_file_window() {
    let dir = crate::test_temp::dir("s64-ask-load");
    std::fs::create_dir_all(&dir).unwrap();
    let other = dir.join("other.d64");
    std::fs::write(&other, Disk::format("OTHER", "OT").image_bytes()).unwrap();
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let mut app = app_with_disk();
    app.apply(Act::SaveAs);
    app.start_open(other, None);
    std::thread::sleep(std::time::Duration::from_millis(300));
    frames(&mut app, &ctx);
    let title = |app: &App| app.pane.disk.as_ref().unwrap().disk.header().unwrap().name;
    assert_eq!(title(&app), "UNDO TEST");
    app.answer(vec![]);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while title(&app) != "OTHER" && std::time::Instant::now() < until {
        frames(&mut app, &ctx);
    }
    assert_eq!(title(&app), "OTHER");
}

/// Save first, with a disk that has no file yet: what was waiting happens
/// only once it's saved, and a cancelled save keeps the question and the
/// disk.
#[test]
fn save_first_waits_for_the_file_window() {
    let dir = crate::test_temp::dir("s64-ask-first");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("kept.d64");
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let mut app = unsaved(None);
    app.confirm = Some(Confirm::CloseTab);
    click_text(&ctx, &mut app, "💾 Save first");
    assert!(app.asking.is_some());
    frames(&mut app, &ctx);
    assert!(app.pane.disk.is_some(), "still waiting");

    app.answer(vec![]);
    frames(&mut app, &ctx);
    assert!(app.pane.is_dirty(), "cancelled: the disk is still there");
    assert!(matches!(app.confirm, Some(Confirm::CloseTab)));

    click_text(&ctx, &mut app, "💾 Save first");
    app.answer(vec![path.clone()]);
    frames(&mut app, &ctx);
    assert!(path.exists());
    assert!(app.confirm.is_none() && app.pane.nothing_open());
}

/// Quitting with a new disk in each pane asks for both in turn, each saved
/// to its own file, and closes only then.
#[test]
fn quitting_saves_both_panes_before_closing() {
    let dir = crate::test_temp::dir("s64-ask-quit");
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.d64"), dir.join("b.d64"));
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let closing = |out: &egui::FullOutput| {
        out.viewport_output
            .values()
            .any(|v| v.commands.contains(&egui::ViewportCommand::Close))
    };
    let run = |app: &mut App| {
        let out = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
        closing(&out)
    };
    for cancel_second in [true, false] {
        let mut app = unsaved(None);
        app.back = unsaved(None).pane;
        app.back.disk.as_mut().unwrap().disk = Disk::format("BACK", "BK");
        app.dual = true;
        app.confirm = Some(Confirm::Quit);
        click_text(&ctx, &mut app, "💾 Save first");

        app.answer(vec![a.clone()]);
        assert!(!run(&mut app), "the other pane isn't saved yet");
        assert!(app.asking.is_some(), "asks about the other pane");
        assert!(!app.pane.is_dirty() && app.back.is_dirty());

        app.answer(if cancel_second {
            vec![]
        } else {
            vec![b.clone()]
        });
        let closed = run(&mut app);
        assert_eq!(closed, !cancel_second);
        assert_eq!(app.back.is_dirty(), cancel_second);
        assert_eq!(app.confirm.is_some(), cancel_second);
        let name = |p: &Pane| p.disk.as_ref().unwrap().disk.header().unwrap().name;
        assert_eq!(
            (&*name(&app.pane), &*name(&app.back)),
            ("UNDO TEST", "BACK")
        );
    }
    let name = |p| {
        Disk::load(std::fs::read(p).unwrap())
            .unwrap()
            .header()
            .unwrap()
            .name
    };
    assert_eq!((&*name(a), &*name(b)), ("UNDO TEST", "BACK"));
}

/// Every place that asks does it without waiting on this thread: rfd's
/// waiting calls are only in `ask.rs`.
#[test]
fn only_ask_waits_for_file_windows() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut seen = 0;
    for f in std::fs::read_dir(src).unwrap() {
        let f = f.unwrap().path();
        if f.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        let waits = [
            ".pick_file()",
            ".pick_files()",
            ".pick_folder()",
            ".save_file()",
        ]
        .iter()
        .any(|w| text.contains(w));
        seen += usize::from(text.contains("rfd::FileDialog"));
        assert_eq!(waits, f.ends_with("ask.rs"), "{}", f.display());
    }
    assert!(seen > 3);
}

/// File > Make Cartridge saves a CRT of the selected program, and says why
/// when it can't be one.
#[test]
fn make_cartridge_saves_a_crt_of_the_selected_program() {
    let dir = scratch("cart");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut d = Disk::format("CARTS", "C1");
    d.write_file("GAME", FileType::Prg, &[0x00, 0xC0, 0x60])
        .unwrap();
    d.write_file("NOTES", FileType::Seq, b"text").unwrap();
    d.write_file("HIGH", FileType::Prg, &[0x00, 0xA0, 0x60])
        .unwrap();
    let mut app = app_with_disk();
    app.pane.disk.as_mut().unwrap().disk = d;
    app.pane.refresh();

    app.pane.selected = Some(1);
    app.apply(Act::MakeCartridge);
    assert!(app.asking.is_none(), "a SEQ isn't a program");
    assert!(app.status.contains("Select a program"), "{}", app.status);

    app.pane.selected = Some(2);
    app.apply(Act::MakeCartridge);
    assert!(app.asking.is_none());
    assert!(app.status.contains("loads at $A000"), "{}", app.status);

    app.pane.selected = Some(0);
    app.apply(Act::MakeCartridge);
    app.answer(vec![dir.join("game")]);
    assert_eq!(
        app.status,
        "Wrote game.crt: \"GAME\" in an 8K cartridge, started at $C000"
    );
    let crt = std::fs::read(dir.join("game.crt")).unwrap();
    assert_eq!(sector64::crt::parse_crt(&crt).unwrap().name, "GAME");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// File > Make EasyFlash takes the marked programs, or all of them, and
/// names what it leaves out.
#[test]
fn make_easyflash_saves_a_cartridge_of_many() {
    let dir = scratch("easyflash");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = app_with_disk();
    let mut d = Disk::format("GAMES", "G1");
    for (name, high) in [("ONE", 0xC0), ("TWO", 0x20), ("HIGH", 0xA0)] {
        d.write_file(name, FileType::Prg, &[0x00, high, 0x60])
            .unwrap();
    }
    d.write_file("NOTES", FileType::Seq, b"text").unwrap();
    app.pane.disk.as_mut().unwrap().disk = d;
    app.pane.refresh();
    app.apply(Act::MakeEasyFlash);
    app.answer(vec![dir.join("all")]);
    assert!(
        app.status.starts_with(
            "Wrote all.crt: 2 programs in an EasyFlash cartridge; 1 left out: \"HIGH\""
        ),
        "{}",
        app.status
    );
    let crt = sector64::crt::parse_crt(&std::fs::read(dir.join("all.crt")).unwrap()).unwrap();
    assert_eq!((crt.hardware, crt.chips.len()), (32, 4));

    app.pane.marked = [1, 3].into();
    app.apply(Act::MakeEasyFlash);
    app.answer(vec![dir.join("two.crt")]);
    assert_eq!(
        app.status,
        "Wrote two.crt: 1 program in an EasyFlash cartridge"
    );
    // A program that can't be read is named too.
    app.pane.marked = [0, 1].into();
    app.pane.nodes[0].data = Err("its chain is broken".into());
    app.apply(Act::MakeEasyFlash);
    app.answer(vec![dir.join("damaged.crt")]);
    assert!(app.status.contains("1 left out: \"ONE\""), "{}", app.status);
    app.pane.marked = [3].into();
    app.apply(Act::MakeEasyFlash);
    assert!(app.asking.is_none() && app.status.contains("None of the marked"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A name typed without its ending isn't the file the save window asked
/// about, so one already there under the full name is left alone.
#[test]
fn an_added_ending_never_replaces_a_file() {
    let dir = scratch("added-ending");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = app_with_disk();
    app.add("GAME".into(), &[0x00, 0xC0, 0x60]);
    app.pane.selected = Some(0);
    for ext in ["crt", "d81"] {
        let act = || match ext {
            "crt" => Act::MakeCartridge,
            _ => Act::ConvertTo(sector64::convert::Target::D81),
        };
        let there = dir.join(format!("game.{ext}"));
        std::fs::write(&there, b"mine").unwrap();
        app.apply(act());
        app.answer(vec![dir.join("game")]);
        assert_eq!(std::fs::read(&there).unwrap(), b"mine", "{}", app.status);
        assert!(app.status.contains("is there already"), "{}", app.status);
        // Chosen by its full name, the save window has asked.
        app.apply(act());
        app.answer(vec![there.clone()]);
        assert_ne!(std::fs::read(&there).unwrap(), b"mine", "{}", app.status);
    }
}
