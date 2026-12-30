//! Tabs (APP-25): opening and making things never replaces what's open, and
//! each tab keeps its own disk, history and unsaved changes.

use super::*;

/// `n` disks in files of their own, each with one file named after it.
fn disks(tag: &str, n: usize) -> Vec<PathBuf> {
    let dir = scratch(tag);
    (0..n)
        .map(|i| {
            let mut d = Disk::format(&format!("DISK {i}"), "DD");
            d.write_file(&format!("FILE {i}"), FileType::Prg, &[1, 8, i as u8])
                .unwrap();
            let p = dir.join(format!("disk{i}.d64"));
            std::fs::write(&p, d.image_bytes()).unwrap();
            p
        })
        .collect()
}

/// The focused side's tabs, left to right.
fn labels(app: &App) -> Vec<String> {
    let mut v: Vec<String> = app.tabs.others.iter().map(Pane::tab_label).collect();
    v.insert(app.tabs.at, app.pane.tab_label());
    v
}

fn open_all(app: &mut App, paths: &[PathBuf]) {
    app.apply(Act::OpenFiles(paths.to_vec()));
    finish_loading(app);
}

fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::RawInput {
    egui::RawInput {
        modifiers,
        events: vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }],
        ..Default::default()
    }
}

#[test]
fn each_file_opens_in_a_tab_and_the_empty_one_is_used_first() {
    let p = disks("tabs-open", 3);
    let mut app = App::default();
    open_all(&mut app, &p);
    assert_eq!(labels(&app), ["disk0.d64", "disk1.d64", "disk2.d64"]);
    assert_eq!(names(&app), ["FILE 2"]);
    assert_eq!(app.status, "Opened 3 files");
    app.apply(Act::ShowTab(0));
    assert_eq!(names(&app), ["FILE 0"]);
    assert_eq!(labels(&app), ["disk0.d64", "disk1.d64", "disk2.d64"]);
}

#[test]
fn a_batch_says_what_didnt_open_and_goes_on() {
    let mut p = disks("tabs-bad", 2);
    p.insert(1, p[0].with_file_name("missing.d64"));
    let mut app = App::default();
    open_all(&mut app, &p);
    assert_eq!(labels(&app), ["disk0.d64", "disk1.d64"]);
    assert!(
        app.status.starts_with("Error: opened 2 of 3 files: ")
            && app.status.contains("missing.d64"),
        "{}",
        app.status
    );
}

#[test]
fn an_open_file_is_shown_not_opened_twice() {
    let p = disks("tabs-twice", 2);
    let mut app = App::default();
    open_all(&mut app, &p);
    open_all(&mut app, &p[..1]);
    assert_eq!(app.tabs.count(), 2);
    assert_eq!(names(&app), ["FILE 0"]);
    assert_eq!(app.status, "disk0.d64 is open already");

    // Unsaved changes stay.
    app.add("MINE".into(), &[1, 8]);
    app.apply(Act::ShowTab(1));
    open_all(&mut app, &p[..1]);
    assert_eq!(names(&app), ["FILE 0", "MINE"]);
    assert!(app.status.contains("unsaved changes"), "{}", app.status);

    // Without any, a file another program has changed is read again.
    app.undo();
    assert!(!app.pane.is_dirty());
    let mut d = Disk::format("NEWER", "NN");
    d.write_file("FRESH", FileType::Prg, &[1, 8]).unwrap();
    std::fs::write(&p[0], d.image_bytes()).unwrap();
    open_all(&mut app, &p[..1]);
    assert_eq!(names(&app), ["FRESH"]);
    assert_eq!(app.tabs.count(), 2);
}

#[test]
fn a_zips_disks_open_beside_its_listing() {
    let dir = scratch("tabs-zip");
    let zip = dir.join("two.zip");
    let bytes = super::opening::stored_zip(&[("a.d64", &sample_d64()), ("b.d64", &sample_d64())]);
    std::fs::write(&zip, bytes).unwrap();
    let mut app = App::default();
    app.open(&zip);
    for i in [0, 1, 0] {
        app.apply(Act::ShowTab(0));
        assert!(app.pane.zip_listing);
        app.pane.selected = Some(i);
        app.apply(Act::Activate);
    }
    assert_eq!(labels(&app), ["two.zip", "a.d64", "b.d64"]);
    assert_eq!(app.tabs.at, 1, "opened again: the tab it's in");
}

#[test]
fn closing_shows_a_neighbour_and_keeps_the_order() {
    let p = disks("tabs-close", 4);
    let mut app = App::default();
    open_all(&mut app, &p);
    app.apply(Act::ShowTab(1));
    // One that isn't showing, on each side.
    app.apply(Act::CloseTab(3));
    app.apply(Act::CloseTab(0));
    assert_eq!(labels(&app), ["disk1.d64", "disk2.d64"]);
    assert_eq!((app.tabs.at, names(&app)), (0, vec!["FILE 1".to_string()]));
    // The showing one: the next to its right, then what's left.
    app.apply(Act::CloseThisTab);
    assert_eq!(names(&app), ["FILE 2"]);
    app.apply(Act::CloseThisTab);
    assert_eq!(app.tabs.count(), 1);
    assert!(app.pane.nothing_open());
    app.apply(Act::CloseTab(7));
}

#[test]
fn an_empty_tab_isnt_added_to_another() {
    let p = disks("tabs-empty", 1);
    let mut app = App::default();
    app.apply(Act::NewTab);
    assert_eq!(app.tabs.count(), 1);
    open_all(&mut app, &p);
    app.apply(Act::NewTab);
    app.apply(Act::ShowTab(0));
    app.apply(Act::NewTab);
    assert_eq!((app.tabs.count(), app.tabs.at), (2, 1));
    app.apply(Act::ShowTab(0));
    app.apply(Act::NewArchive);
    assert_eq!(labels(&app), ["disk0.d64", "new archive"]);
}

#[test]
fn closing_a_changed_tab_asks_and_save_first_saves_it() {
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let p = disks("tabs-save", 2);
    for (button, saved, closed) in [
        ("Cancel", false, false),
        ("Discard", false, true),
        ("💾 Save first", true, true),
    ] {
        let mut app = App::default();
        let before = std::fs::read(&p[0]).unwrap();
        open_all(&mut app, &p);
        app.apply(Act::ShowTab(0));
        app.add("MORE".into(), &[1, 8]);
        app.apply(Act::ShowTab(1));
        // Its cross, from the other tab.
        app.apply(Act::CloseTab(0));
        assert_eq!(app.tabs.at, 0, "shows what it asks about");
        assert_eq!(app.tabs.count(), 2);
        let texts = drawn_texts(&frames(&mut app, &ctx));
        assert!(
            texts
                .iter()
                .any(|(t, _)| t == "\"disk0.d64\" has unsaved changes."),
            "{button}"
        );
        click_text(&ctx, &mut app, button);
        frames(&mut app, &ctx);
        assert!(app.confirm.is_none());
        assert_eq!(app.tabs.count() == 1, closed, "{button}");
        assert_eq!(std::fs::read(&p[0]).unwrap() != before, saved, "{button}");
        if closed {
            assert_eq!(names(&app), ["FILE 1"]);
        }
    }
}

/// Quitting saves what's unsaved in every tab of both sides, the hidden
/// ones too, each into its own file.
#[test]
fn quitting_saves_every_tab_on_both_sides() {
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let p = disks("tabs-quit", 5);
    let mut app = App::default();
    let change = |app: &mut App, i: usize| {
        app.apply(Act::ShowTab(i));
        app.add("EXTRA".into(), &[1, 8]);
    };
    open_all(&mut app, &p[..3]);
    change(&mut app, 2);
    change(&mut app, 0);
    app.dual = true;
    app.apply(Act::FocusOther);
    open_all(&mut app, &p[3..]);
    change(&mut app, 1);
    change(&mut app, 0);
    assert_eq!(app.unsaved_slots().len(), 4);

    app.confirm = Some(Confirm::Quit);
    let texts = drawn_texts(&frames(&mut app, &ctx));
    assert!(texts.iter().any(|(t, _)| t
        == "\"disk3.d64\", \"disk4.d64\", \"disk0.d64\" and \"disk2.d64\" have unsaved changes."));
    click_text(&ctx, &mut app, "💾 Save first");
    assert!(app.confirm.is_none() && !app.any_unsaved());
    for (i, path) in p.iter().enumerate() {
        let d = Disk::load(std::fs::read(path).unwrap()).unwrap();
        let files: Vec<String> = d.directory().unwrap().into_iter().map(|e| e.name).collect();
        let mut want = vec![format!("FILE {i}")];
        want.extend((i != 1).then(|| "EXTRA".to_string()));
        assert_eq!(files, want, "{}", path.display());
    }
    assert_eq!(labels(&app), ["disk3.d64", "disk4.d64"]);
    assert_eq!(app.tabs.at, 0, "the tabs are where they were");
}

/// A new disk that has no file is asked about while its tab is hidden, and
/// the answer goes to that disk.
#[test]
fn save_first_asks_where_a_hidden_new_disk_goes() {
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let dir = scratch("tabs-hidden");
    let mut app = App::default();
    for name in ["ONE", "TWO"] {
        app.new_name = name.into();
        app.apply(Act::Create);
    }
    app.confirm = Some(Confirm::Quit);
    app.start_save_first(&ctx);
    app.answer(vec![dir.join("two.d64")]);
    frames(&mut app, &ctx);
    app.answer(vec![dir.join("one.d64")]);
    frames(&mut app, &ctx);
    assert!(app.confirm.is_none() && !app.any_unsaved());
    for name in ["one", "two"] {
        let d = Disk::load(std::fs::read(dir.join(name).with_extension("d64")).unwrap()).unwrap();
        assert_eq!(d.header().unwrap().name, name.to_uppercase());
    }
    assert_eq!(labels(&app), ["one.d64", "two.d64"]);
}

#[test]
fn the_keys_change_open_and_close_tabs() {
    use egui::{Key, Modifiers};
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let p = disks("tabs-keys", 3);
    let mut app = App::default();
    open_all(&mut app, &p);
    let press = |app: &mut App, k, m| {
        let _ = ctx.run(key(k, m), |ctx| app.frame_ui(ctx));
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
        app.tabs.at
    };
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    assert_eq!(press(&mut app, Key::Tab, ctrl), 0, "round to the first");
    assert_eq!(press(&mut app, Key::Tab, ctrl | Modifiers::SHIFT), 2);
    assert_eq!(press(&mut app, Key::PageUp, ctrl), 1);
    assert_eq!(press(&mut app, Key::PageDown, ctrl), 2);
    press(&mut app, Key::W, ctrl);
    assert_eq!(labels(&app), ["disk0.d64", "disk1.d64"]);
    press(&mut app, Key::T, ctrl);
    assert_eq!(labels(&app), ["disk0.d64", "disk1.d64", "empty"]);
    // In a text field Ctrl+W is the field's.
    press(&mut app, Key::W, ctrl);
    app.windows.set(Win::Find, true);
    app.find.focus = true;
    for _ in 0..3 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
    }
    assert!(ctx.wants_keyboard_input(), "Find's field has the keyboard");
    press(&mut app, Key::W, ctrl);
    assert_eq!(app.tabs.count(), 2);
}

/// Changes typed in the Sector Editor for one new disk never go to another:
/// neither has a file to tell them apart by.
#[test]
fn unwritten_block_edits_dont_follow_to_another_new_disk() {
    let mut app = App::default();
    app.apply(Act::Create);
    app.apply(Act::Create);
    let second = app.sector_source();
    app.apply(Act::ShowTab(0));
    assert_ne!(app.sector_source(), second);
}

/// What's drawn: no strip for one tab; for several, every name in view at
/// any width, and a click shows that one or closes it.
#[test]
fn the_strip_shows_with_two_tabs_and_takes_clicks() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let p = disks("tabs-strip", 3);
    let mut app = App::default();
    open_all(&mut app, &p[..1]);
    let has = |app: &mut App, name: &str| {
        drawn_texts(&frames(app, &ctx))
            .iter()
            .any(|(t, _)| t == name)
    };
    assert!(!has(&mut app, "disk0.d64"), "one tab needs no strip");
    open_all(&mut app, &p[1..]);
    app.add("NEW".into(), &[1, 8]);
    assert!(has(&mut app, "• disk2.d64"), "unsaved changes show");
    click_text(&ctx, &mut app, "disk0.d64");
    assert_eq!(app.tabs.at, 0);
    // The cross at its right end.
    click_found(&ctx, &mut app, |out, _| {
        let (_, r) = drawn_texts(out)
            .into_iter()
            .find(|(t, _)| t == "disk1.d64")
            .unwrap();
        egui::Rect::from_center_size(
            egui::pos2(r.right() + 12.0, r.center().y),
            egui::vec2(2.0, 2.0),
        )
    });
    assert_eq!(labels(&app), ["disk0.d64", "disk2.d64"]);
}

/// A file that arrives while closing a changed tab is being asked about (a
/// floppy that has just been read, say) takes the question with it: Discard
/// must never close another tab.
#[test]
fn a_file_arriving_withdraws_the_question_about_closing() {
    let p = disks("tabs-withdraw", 1);
    let mut app = app_with_disk();
    app.add("KEEP".into(), &[1, 8]);
    app.apply(Act::CloseThisTab);
    assert!(app.confirm.is_some());
    open_all(&mut app, &p);
    assert!(app.confirm.is_none());
    assert_eq!(app.tabs.count(), 2);
    assert!(app.any_unsaved());
}

/// APP-55: a file given to a second copy opens in the first one's window,
/// which asks to come forward; Settings turns that off and on.
#[test]
fn a_file_opened_from_the_file_manager_becomes_a_tab() {
    use crate::one_copy::{find, Found, OneCopy};
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let p = disks("tabs-one-copy", 2);
    let dir = p[0].with_file_name("settings");
    let mut app = App::default();
    let Found::Free(lock) = find(&dir, &[]) else {
        panic!("nothing is running");
    };
    app.one_copy = OneCopy::start(dir.clone(), Some(lock));
    open_all(&mut app, &p[..1]);
    assert!(matches!(find(&dir, &p[1..]), Found::Handed));
    let out = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
    let sent: Vec<_> = out
        .viewport_output
        .values()
        .flat_map(|v| v.commands.clone())
        .collect();
    assert!(
        sent.contains(&egui::ViewportCommand::Focus)
            && sent.contains(&egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational
            )),
        "{sent:?}"
    );
    finish_loading(&mut app);
    assert_eq!(labels(&app), ["disk0.d64", "disk1.d64"]);

    app.windows.set(Win::Settings, true);
    let label = "Open files in the Sector64 that's running";
    click_text(&ctx, &mut app, label);
    assert!(app.separate_windows);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !matches!(find(&dir, &[]), Found::Free(_)) {
        assert!(std::time::Instant::now() < until, "still listening");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    click_text(&ctx, &mut app, label);
    assert!(!app.separate_windows);
}

/// Going to the other pane withdraws the question about closing this one:
/// Discard would close the other pane's disk instead.
#[test]
fn changing_pane_withdraws_the_question_about_closing() {
    let p = disks("tabs-pane-question", 2);
    let mut app = App::default();
    open_all(&mut app, &p[..1]);
    app.dual = true;
    app.apply(Act::FocusOther);
    open_all(&mut app, &p[1..]);
    app.add("MINE".into(), &[1, 8]);
    app.apply(Act::CloseThisTab);
    assert!(app.confirm.is_some());
    app.apply(Act::FocusOther);
    assert!(app.confirm.is_none());
}

/// One file is never open twice, whichever pane it's in and however it's
/// named: saving one copy would undo what was saved in the other.
#[test]
fn a_file_is_never_open_twice() {
    let p = disks("tabs-once", 2);
    let mut app = App::default();
    open_all(&mut app, &p[..1]);
    app.add("MINE".into(), &[1, 8]);
    // Open in the other pane: the focus goes there.
    app.dual = true;
    app.apply(Act::FocusOther);
    open_all(&mut app, &p[1..]);
    assert!(app.focus_right);
    open_all(&mut app, &p[..1]);
    assert_eq!(names(&app), ["FILE 0", "MINE"]);
    assert!(!app.focus_right);
    assert!(app.status.contains("unsaved changes"), "{}", app.status);
    // The other pane hidden: its tab comes to this one, changes and all.
    app.apply(Act::FocusOther);
    app.dual = false;
    open_all(&mut app, &p[..1]);
    assert_eq!(names(&app), ["FILE 0", "MINE"]);
    assert_eq!(labels(&app), ["disk1.d64", "disk0.d64"]);
    assert!(app.back.nothing_open() && app.back_tabs.others.is_empty());
    // Under another name for the same file.
    #[cfg(unix)]
    {
        let link = p[0].with_file_name("link.d64");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&p[0], &link).unwrap();
        open_all(&mut app, &[link]);
        assert_eq!(labels(&app), ["disk1.d64", "disk0.d64"]);
    }
}

/// A file that arrives for the pane that isn't focused, and is open in the
/// one that is, leaves both panes where they were.
#[test]
fn a_file_loading_for_the_other_pane_that_is_open_in_this_one_keeps_the_sides() {
    let p = disks("tabs-late", 2);
    let mut app = App::default();
    open_all(&mut app, &p[..1]);
    app.dual = true;
    app.apply(Act::FocusOther);
    open_all(&mut app, &p[1..]);
    app.start_open(p[0].clone(), None);
    app.apply(Act::FocusOther);
    finish_loading(&mut app);
    assert_eq!(names(&app), ["FILE 0"]);
    assert!(!app.focus_right);
    assert_eq!(app.back.tab_label(), "disk1.d64");
}

/// Save As onto a file that's open in another tab would leave that tab with
/// what the file used to be, to be saved over this later.
#[test]
fn saving_over_a_file_open_in_another_tab_is_refused() {
    let p = disks("tabs-save-over", 2);
    let before = std::fs::read(&p[0]).unwrap();
    let mut app = App::default();
    open_all(&mut app, &p);
    app.save_to(p[0].clone());
    assert!(app.status.contains("open in another tab"), "{}", app.status);
    assert_eq!(std::fs::read(&p[0]).unwrap(), before);
    app.apply(Act::NewArchive);
    app.add("ONE".into(), &[1, 8]);
    let t64 = p[0].with_file_name("a.t64");
    app.save_archive_to(&t64);
    assert!(app.status.starts_with("Saved"), "{}", app.status);
    open_all(&mut app, std::slice::from_ref(&t64));
    app.apply(Act::NewArchive);
    app.add("TWO".into(), &[1, 8]);
    app.save_archive_to(&t64);
    assert!(app.status.contains("open in another tab"), "{}", app.status);
}

/// Bytes typed in the Sector Editor and not written yet belong to the disk
/// that's showing, so it stays until they're written or reverted. Files
/// from the file manager wait.
#[test]
fn unwritten_block_edits_keep_their_disk_showing() {
    use crate::one_copy::{find, Found, OneCopy};
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let p = disks("tabs-block-edits", 3);
    let dir = p[0].with_file_name("settings");
    let mut app = App::default();
    let Found::Free(lock) = find(&dir, &[]) else {
        panic!("nothing is running");
    };
    app.one_copy = OneCopy::start(dir.clone(), Some(lock));
    open_all(&mut app, &p[..2]);
    app.apply(Act::SectorOpen(18, 0));
    app.sector.place(5);
    app.sector.type_digit(0xE);
    assert!(app.sector.modified());
    app.apply(Act::StepTab(true));
    app.apply(Act::ShowTab(0));
    open_all(&mut app, &p[2..]);
    assert!(matches!(find(&dir, &p[2..]), Found::Handed));
    let _ = frames(&mut app, &ctx);
    finish_loading(&mut app);
    assert_eq!(labels(&app), ["disk0.d64", "disk1.d64"]);
    assert_eq!(app.pane.tab_label(), "disk1.d64");
    assert!(app.sector.modified());
    assert!(app.status.contains("Sector Editor"), "{}", app.status);
    app.sector.revert();
    let _ = frames(&mut app, &ctx);
    finish_loading(&mut app);
    assert_eq!(app.pane.tab_label(), "disk2.d64");
}

/// The tab that shows after a filtered one is closed has its own filter.
#[test]
fn a_closed_tabs_filter_goes_with_it() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let p = disks("tabs-filter", 2);
    let mut app = App::default();
    open_all(&mut app, &p);
    app.add("MINE".into(), &[1, 8]);
    app.pane.filter = "MINE".into();
    app.apply(Act::CloseThisTab);
    click_text(&ctx, &mut app, "Discard");
    assert_eq!(app.pane.tab_label(), "disk0.d64");
    assert_eq!(app.pane.filter, "");
}
