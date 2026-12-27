//! The BASIC editor's tools (EDIT-09): Renumber, Find and Replace, and the
//! code kept after a listed program.

use super::*;

/// A program with machine code after its BASIC: `10 SYS2064`, three bytes
/// to spare, then the code at $0810.
fn stub_with_code() -> Vec<u8> {
    let mut prg = tokenize("10 SYS2064\n", BasicDialect::V2, None)
        .unwrap()
        .prg;
    prg.extend([0xEA, 0xEA, 0xEA, 0xA9, 0x07, 0x60]);
    prg
}

fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn renumbering_the_text_changes_the_jumps_and_keeps_the_comments() {
    let text = ";menu.prg ==1001==\n5 GOSUB 7:GOTO 99\n; the end\n7 RETURN\n";
    let (new, note) = renumber_text(text, BasicDialect::V2, None, 100, 10).unwrap();
    assert_eq!(
        new,
        ";menu.prg ==1001==\n; the end\n100 GOSUB 110:GOTO 99\n110 RETURN\n"
    );
    assert_eq!(
        note,
        "Renumbered 2 lines; 1 jump changed. Left alone: line 100 (was 5) jumps to 99, which isn't in the program"
    );
    // The heading still says where it loads.
    let made = tokenize(&new, BasicDialect::V2, None).unwrap();
    assert_eq!(made.load_address, 0x1001);
    // Text that doesn't tokenize, and numbers that won't do, say why.
    let e = renumber_text("PRINT\n", BasicDialect::V2, None, 10, 10).unwrap_err();
    assert!(e.contains("there's no line number"), "{e}");
    let e = renumber_text(text, BasicDialect::V2, None, 63999, 10).unwrap_err();
    assert!(e.contains("the last line would be 64009"), "{e}");

    // In the editor: one Undo button's worth, and the text counts as changed.
    let mut ed = BasicEditor::default();
    ed.set_text("1 GOTO 2\n2 GOTO 1\n".into(), None);
    ed.renumber = ("100".into(), " 5 ".into());
    ed.renumber_now();
    assert_eq!(ed.text, "100 GOTO 105\n105 GOTO 100\n");
    assert_eq!(ed.note, "Renumbered 2 lines; 2 jumps changed");
    assert!(ed.modified && ed.before.is_some());
    assert_eq!(ed.check().as_ref().unwrap().lines, 2);
    ed.undo_tool();
    assert_eq!(ed.text, "1 GOTO 2\n2 GOTO 1\n");
    assert!(ed.before.is_none());
    for bad in [("", "10"), ("10", "x"), ("70000", "1")] {
        ed.renumber = (bad.0.into(), bad.1.into());
        ed.renumber_now();
        assert!(ed.note.starts_with("Renumber needs"), "{}", ed.note);
    }
    ed.renumber = ("10".into(), "0".into());
    ed.renumber_now();
    assert_eq!(ed.note, "Can't renumber: the step can't be 0");
    assert_eq!(ed.text, "1 GOTO 2\n2 GOTO 1\n");
}

#[test]
fn find_goes_round_and_replace_takes_one_or_all() {
    let text = "10 print £:PRINT\n20 Print\n";
    assert_eq!(find_next(text, "print", 0, false), Some((3, 8)));
    assert_eq!(find_next(text, "print", 4, false), Some((11, 16)));
    assert_eq!(find_next(text, "print", 17, false), Some((20, 25)));
    assert_eq!(find_next(text, "print", 21, false), Some((3, 8)));
    assert_eq!(find_next(text, "PRINT", 0, true), Some((11, 16)));
    assert_eq!(find_next(text, "input", 0, false), None);
    assert_eq!(find_next(text, "", 0, false), None);
    assert_eq!(
        replace_all(text, "PRINT", "?", false),
        ("10 ? £:?\n20 ?\n".to_string(), 3)
    );
    assert_eq!(replace_all(text, "PRINT", "?", true).1, 1);
    // Matches don't overlap.
    assert_eq!(
        replace_all("AAAAA", "AA", "B", true),
        ("BBA".to_string(), 2)
    );

    let mut ed = BasicEditor::default();
    ed.set_text(text.into(), None);
    ed.find = "print".into();
    ed.replace = "?".into();
    // Replace with nothing selected only finds the first.
    ed.replace_one();
    assert_eq!((ed.text.as_str(), ed.select), (text, Some((3, 8))));
    // Then it replaces that one and selects the next.
    ed.replace_one();
    assert_eq!(ed.text, "10 ? £:PRINT\n20 Print\n");
    assert_eq!(ed.select, Some((7, 12)));
    assert!(ed.modified);
    ed.undo_tool();
    assert_eq!(ed.text, text);
    ed.replace_all();
    assert_eq!(ed.text, "10 ? £:?\n20 ?\n");
    assert_eq!(ed.note, "Replaced 3 of \"print\"");
    ed.undo_tool();
    assert_eq!(ed.text, text);
    // Round to the top, and nothing to find.
    ed.cursor = (25, 25);
    ed.find_next();
    assert_eq!(
        (ed.select, ed.note.as_str()),
        (Some((3, 8)), "Found from the top again")
    );
    ed.find = "input".into();
    ed.find_next();
    assert_eq!(ed.note, "\"input\" isn't in the program");
    ed.replace_all();
    assert_eq!(ed.note, "\"input\" isn't in the program");
    ed.find.clear();
    ed.replace_all();
    assert_eq!(ed.note, "Type what to find first");
    assert_eq!(ed.text, text);
}

#[test]
fn the_code_after_a_listed_program_goes_back_where_it_was() {
    let whole = stub_with_code();
    let mut app = app_with_disk();
    app.add("GAME".into(), &whole);
    app.apply(Act::Select(0));
    app.apply(Act::BasicFromSelected);
    assert_eq!(app.basic.text, "10 SYS2064\n");
    assert_eq!(
        app.status,
        "Listed \"GAME\" in the BASIC editor; the 6 bytes after its BASIC are kept, to go back at $080D"
    );
    assert_eq!(app.basic.tail_fit(), Some(Ok(0)));
    assert_eq!(app.basic.program().unwrap(), whole);

    // A shorter program: the gap is filled, the code hasn't moved.
    app.basic.text = "1 SYS2064\n".into();
    app.basic.checked = None;
    assert_eq!(app.basic.tail_fit(), Some(Ok(0)));
    app.basic.text = "1 END\n".into();
    app.basic.checked = None;
    assert_eq!(app.basic.tail_fit(), Some(Ok(4)));
    app.apply(Act::BasicAdd);
    assert_eq!(app.status, "Replaced \"GAME\" from the BASIC editor");
    let data = app.pane.nodes[0].data.clone().unwrap();
    assert_eq!(data.len(), whole.len());
    assert_eq!(data[data.len() - 6..], whole[whole.len() - 6..]);
    assert_eq!(sector64::basic::tail(&data).unwrap().1.len(), 10);
    app.apply(Act::Undo);
    assert_eq!(app.pane.nodes[0].data.as_ref().unwrap(), &whole);

    // A longer one would push the code along: refused, the disk as it was.
    app.basic.text = "10 SYS2064:REM X\n".into();
    app.basic.checked = None;
    assert_eq!(app.basic.tail_fit(), Some(Err(4)));
    app.apply(Act::BasicAdd);
    assert_eq!(
        app.status,
        "the BASIC is 4 bytes too long: the code after it has to stay at $080D"
    );
    assert_eq!(app.pane.nodes[0].data.as_ref().unwrap(), &whole);

    // The settings keep the code with the text.
    let mut kept = MemStorage::default();
    eframe::App::save(&mut app, &mut kept);
    let again = App::new(&[], Some(&kept));
    assert_eq!(
        again.basic.tail,
        Some((0x080D, whole[whole.len() - 6..].to_vec()))
    );
    assert_eq!(again.basic.text, "10 SYS2064:REM X\n");

    // Without the code, the editor still won't replace a program that has
    // some; other text starts with none.
    app.basic.tail = None;
    app.apply(Act::BasicAdd);
    assert!(app.status.contains("machine code"), "{}", app.status);
    app.apply(Act::BasicFromSelected);
    assert!(app.basic.tail.is_some());
    app.basic.set_text("10 END\n".into(), None);
    assert_eq!((app.basic.tail.clone(), app.basic.tail_fit()), (None, None));
    let mut kept = MemStorage::default();
    eframe::App::save(&mut app, &mut kept);
    assert_eq!(App::new(&[], Some(&kept)).basic.tail, None);
    assert_eq!(restored_tail(Some((1, "zz".into()))), None);
    assert_eq!(restored_tail(Some((1, "0a1".into()))), None);
}

#[test]
fn the_window_shows_the_tools_and_takes_their_keys() {
    let ctx = egui::Context::default();
    let mut app = app_with_disk();
    app.add("GAME".into(), &stub_with_code());
    app.apply(Act::Select(0));
    app.apply(Act::BasicFromSelected);
    app.basic.text = "10 SYS2064\n".into();
    app.windows.set(Win::Basic, true);
    let out = frames(&mut app, &ctx);
    let shown: Vec<String> = drawn_texts(&out).into_iter().map(|(t, _)| t).collect();
    for want in [
        "Renumber from",
        "Renumber",
        "Find",
        "Replace",
        "Next",
        "All",
        "Replace on Disk",
        "1 line, 14 bytes, loads at $0801",
        "then the 6 bytes of code or data that followed it, still at $080D",
        "Leave It Out",
    ] {
        assert!(shown.iter().any(|t| t == want), "no {want:?} in {shown:?}");
    }

    // The buttons work: Renumber, then its Undo.
    click_text(&ctx, &mut app, "Renumber");
    assert_eq!(app.basic.text, "10 SYS2064\n");
    assert_eq!(app.basic.note, "Renumbered 1 line; 0 jumps changed");
    app.basic.renumber.0 = "500".into();
    click_text(&ctx, &mut app, "Renumber");
    assert_eq!(app.basic.text, "500 SYS2064\n");
    click_text(&ctx, &mut app, "Undo");
    assert_eq!(app.basic.text, "10 SYS2064\n");

    // Next selects the match in the text, which takes the keyboard.
    app.basic.find = "sys".into();
    click_text(&ctx, &mut app, "Next");
    frames(&mut app, &ctx);
    assert_eq!(app.basic.cursor, (3, 6));
    assert_eq!(
        ctx.memory(|m| m.focused()),
        Some(egui::Id::new("basic_text"))
    );
    assert!(app.basic.typing);

    // There, F3 is the next match, and Ctrl+F the editor's Find box, not
    // Find in Files.
    app.basic.text = "10 SYS2064:SYS 1\n".into();
    big(
        &ctx,
        &mut app,
        vec![key(egui::Key::F3, egui::Modifiers::NONE)],
    );
    frames(&mut app, &ctx);
    assert_eq!(app.basic.cursor, (11, 14));
    big(
        &ctx,
        &mut app,
        vec![key(egui::Key::F, egui::Modifiers::COMMAND)],
    );
    frames(&mut app, &ctx);
    assert!(!app.windows.is_open(Win::Find));
    assert_eq!(
        ctx.memory(|m| m.focused()),
        Some(egui::Id::new("basic_find"))
    );
    assert!(app.basic.typing, "single keys are left to the Find box");
    // With the keyboard elsewhere, Ctrl+F is Find in Files as before.
    ctx.memory_mut(|m| m.surrender_focus(egui::Id::new("basic_find")));
    frames(&mut app, &ctx);
    big(
        &ctx,
        &mut app,
        vec![key(egui::Key::F, egui::Modifiers::COMMAND)],
    );
    assert!(app.windows.is_open(Win::Find));

    // Too long for the code: said so, and the button is off.
    app.basic.text = "10 SYS2064:REM LONGER\n".into();
    app.basic.checked = None;
    let out = frames(&mut app, &ctx);
    let shown: Vec<String> = drawn_texts(&out).into_iter().map(|(t, _)| t).collect();
    let why = "Too long: the BASIC is 9 bytes too long: the code after it has to stay at $080D";
    assert!(shown.iter().any(|t| t == why), "{shown:?}");
    let before = app.pane.nodes[0].data.clone();
    click_text(&ctx, &mut app, "Replace on Disk");
    assert_eq!(app.pane.nodes[0].data, before);
    // Leave It Out drops the code.
    click_text(&ctx, &mut app, "Leave It Out");
    assert_eq!(app.basic.tail, None);
}

/// One frame of the whole window with `events`, the modifier keys held as
/// the first key event says.
fn big(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) {
    let modifiers = match events.first() {
        Some(egui::Event::Key { modifiers, .. }) => *modifiers,
        _ => egui::Modifiers::NONE,
    };
    let input = egui::RawInput {
        modifiers,
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.frame_ui(ctx));
}
