//! Editing disks and archives: adding, copying, renaming, undo, new disks, dialogs.

use super::*;

#[test]
fn f5_copies_into_the_other_panes_disk_or_archive() {
    let mut app = app_with_disk();
    app.dual = true;
    app.add("ONE".into(), &[1, 8, 0]);
    app.add("TWO".into(), &[1, 8, 1]);
    app.pane.marked.extend([0, 1]);
    // Nothing open in the other pane yet.
    app.apply(Act::CopyToPane);
    assert!(app.status.contains("in the other pane to copy into"));

    // Into a blank disk: one undo step there, nothing changed here.
    app.apply(Act::FocusOther);
    app.apply(Act::Create);
    app.apply(Act::FocusOther);
    app.pane.marked.extend([0, 1]);
    app.apply(Act::CopyToPane);
    assert_eq!(app.status, "Copied 2 files to the other pane");
    let back: Vec<_> = app.back.nodes.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(back, ["ONE", "TWO"]);
    assert!(app.back.is_dirty());
    assert_eq!(app.back.undo.len(), 1);
    assert_eq!(names(&app), ["ONE", "TWO"]);
    // Copying again clashes on the names.
    app.pane.marked.extend([0]);
    app.apply(Act::CopyToPane);
    assert!(app.status.starts_with("Nothing copied; skipped \"ONE\""));

    // Into a new archive, with the bytes and type.
    app.apply(Act::FocusOther);
    app.pane.disk.as_mut().unwrap().dirty = false; // or it asks first
    app.apply(Act::NewArchive);
    app.apply(Act::FocusOther);
    app.apply(Act::Select(1));
    app.apply(Act::CopyToPane);
    let stage = app.back.archive.as_ref().unwrap();
    assert_eq!(
        (stage[0].name.as_str(), &stage[0].data[..]),
        ("TWO", &[1, 8, 1][..])
    );
}

#[test]
fn compare_rows_select_the_file_in_both_panes() {
    let mut app = app_with_disk();
    app.dual = true;
    app.add("A".into(), &[1, 8, 0]);
    app.add("B".into(), &[1, 8, 1]);
    app.apply(Act::FocusOther);
    app.apply(Act::Create);
    app.add("B".into(), &[1, 8, 2]);
    // The focused pane is now the right one.
    app.pane.marked.insert(0);
    app.apply(Act::CompareSelect(Some(1), Some(0)));
    assert_eq!((app.back.selected, app.pane.selected), (Some(1), Some(0)));
    assert!(app.pane.marked.is_empty());
    // A file on one side only leaves the other pane's selection alone.
    app.apply(Act::CompareSelect(Some(0), None));
    assert_eq!((app.back.selected, app.pane.selected), (Some(0), Some(0)));

    let rows = sector64::compare::compare(&compare_items(&app.back), &compare_items(&app.pane));
    let s = sector64::compare::summarize(&rows);
    assert_eq!(s.to_string(), "1 differ, 1 only on the left");
    let note = rows[1].status.describe([Some("prg"), Some("prg")]);
    assert_eq!(
        (rows[1].status.mark(), note.as_str()),
        ("*", "differs from byte 2")
    );
}

#[test]
fn compare_shows_a_differing_files_bytes_side_by_side() {
    let mut app = app_with_disk();
    app.dual = true;
    let a: Vec<u8> = (0..=255).collect();
    let mut b = a.clone();
    b[0x52] = 0xEA;
    app.add("CODE".into(), &a);
    app.add("SAME".into(), &[1, 8, 1]);
    app.apply(Act::FocusOther);
    app.apply(Act::Create);
    app.add("CODE".into(), &b);
    app.add("SAME".into(), &[1, 8, 1]);
    app.windows.set(Win::Compare, true);
    app.compare_bytes = Some((0, 0));
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run(input(), |ctx| app.frame_ui(ctx));
    for _ in 0..3 {
        out = ctx.run(input(), |ctx| app.frame_ui(ctx));
    }
    let texts = drawn_texts(&out);
    let has = |want: &str| texts.iter().any(|(t, _)| t.contains(want));
    assert!(has("1 byte differs"), "{texts:?}");
    assert!(has("… 64 matching bytes from 000000"));
    assert!(has("000050  50 51 52 53"));
    assert!(has("| 50 51 EA 53"));
    // The view fits the screen.
    let (_, rect) = texts.iter().find(|(t, _)| t.contains("000050")).unwrap();
    assert!(rect.right() <= 1280.0, "{rect:?}");
    assert_eq!(app.compare_bytes, Some((0, 0)));

    // Once the files match, the byte view closes by itself.
    app.pane.nodes[0].data = Ok(a.clone());
    let _ = ctx.run(input(), |ctx| app.frame_ui(ctx));
    assert_eq!(app.compare_bytes, None);
    // Closing Compare forgets it too.
    app.compare_bytes = Some((0, 0));
    app.windows.set(Win::Compare, false);
    let _ = ctx.run(input(), |ctx| app.frame_ui(ctx));
    assert_eq!(app.compare_bytes, None);
}

#[test]
fn compare_copies_the_missing_files_either_way() {
    let names = |p: &Pane| p.nodes.iter().map(|n| n.name.clone()).collect::<Vec<_>>();
    let mut app = app_with_disk();
    app.dual = true;
    for name in ["A", "BOTH", "C"] {
        app.add(name.into(), &[1, 8, 0]);
    }
    app.apply(Act::FocusOther);
    app.apply(Act::Create);
    app.add("BOTH".into(), &[1, 8, 9]);
    app.add("D".into(), &[1, 8, 0]);

    // The right pane has the focus, so this copies into it.
    let undo = app.pane.undo.len();
    app.apply(Act::CopyMissing(true));
    assert_eq!(app.status, "Copied 2 files to the right pane");
    assert_eq!(names(&app.pane), ["BOTH", "D", "A", "C"]);
    assert_eq!(names(&app.back), ["A", "BOTH", "C"]);
    assert_eq!(app.pane.nodes[0].data.as_deref(), Ok(&[1, 8, 9][..]));
    // One Undo takes all of them back.
    assert_eq!(app.pane.undo.len(), undo + 1);
    app.apply(Act::Undo);
    assert_eq!(names(&app.pane), ["BOTH", "D"]);

    // Into the unfocused left pane, then the same with the focus there.
    app.apply(Act::CopyMissing(false));
    assert_eq!(app.status, "Copied \"D\" to the left pane");
    assert_eq!(names(&app.back), ["A", "BOTH", "C", "D"]);
    app.apply(Act::FocusOther);
    app.apply(Act::CopyMissing(true));
    assert_eq!(names(&app.back), ["BOTH", "D", "A", "C"]);
    let rows = sector64::compare::compare(&compare_items(&app.pane), &compare_items(&app.back));
    let s = sector64::compare::summarize(&rows);
    assert_eq!((s.same, s.differ, s.only_left + s.only_right), (3, 1, 0));

    // A read-only pane is left alone.
    app.back.disk = None;
    app.back.nodes.clear();
    app.apply(Act::CopyMissing(true));
    assert!(app.status.starts_with("Open a disk"), "{}", app.status);
}

#[test]
fn copying_a_long_archive_name_twice_is_refused() {
    let node = Node {
        name: "A NAME LONGER THAN SIXTEEN".into(),
        badge: "prg".into(),
        detail: String::new(),
        blocks: 0,
        data: Ok(vec![1, 8, 0]),
        shown: None,
        record_len: 0,
    };
    let mut disk = Disk::format("D", "D1");
    copy_bytes(&mut disk, &node).unwrap();
    assert!(copy_bytes(&mut disk, &node).is_err());
    assert_eq!(disk.directory().unwrap().len(), 1);
}

#[test]
fn relaying_a_disk_is_one_undo_step() {
    let mut app = App::default();
    app.apply(Act::Relay);
    assert_eq!(app.status, "Open a disk image to re-lay it");

    let mut app = app_with_disk();
    app.add("ONE".into(), &[1; 600]);
    app.add("TWO".into(), &[2; 600]);
    let undo = app.pane.undo.len();
    app.apply(Act::Relay);
    assert_eq!(
        app.status,
        "Every file is already laid out as the drive lays it out"
    );
    assert_eq!(app.pane.undo.len(), undo, "nothing done, nothing to undo");

    // Scratch ONE: THREE takes its slot, fills its gap and runs on past
    // TWO.
    let disk = &mut app.pane.disk.as_mut().unwrap().disk;
    disk.scratch("ONE").unwrap();
    disk.write_file("THREE", FileType::Prg, &[3; 254 * 10])
        .unwrap();
    app.pane.refresh();
    let before = app.pane.disk.as_ref().unwrap().disk.as_bytes().to_vec();
    let undo = app.pane.undo.len();
    app.apply(Act::Relay);
    assert!(
        app.status.starts_with("Re-laid the disk ("),
        "{}",
        app.status
    );
    assert!(app.pane.is_dirty());
    assert_eq!(app.pane.undo.len(), undo + 1);
    assert_eq!(
        names(&app),
        ["THREE", "TWO"],
        "the directory keeps its order"
    );
    assert_eq!(app.pane.nodes[0].data.as_ref().unwrap(), &vec![3; 254 * 10]);
    app.apply(Act::Undo);
    assert_eq!(app.pane.disk.as_ref().unwrap().disk.as_bytes(), before);
}

#[test]
fn validating_offers_repairs_as_one_undo_step() {
    let mut app = app_with_disk();
    app.add("ONE".into(), &[1; 600]);
    app.apply(Act::Validate);
    assert!(app.windows.is_open(Win::Validation) && !app.validation_bad);
    assert!(app.repair.choices.is_empty());

    // Break ONE's chain after its first block.
    let disk = &mut app.pane.disk.as_mut().unwrap().disk;
    let e = disk.find_entry("ONE").unwrap().unwrap();
    disk.block_mut(e.first_track, e.first_sector).unwrap()[0] = 99;
    let broken = disk.as_bytes().to_vec();
    // The window's list is out of date, so it's only checked again.
    app.apply(Act::Repair);
    assert_eq!(app.pane.disk.as_ref().unwrap().disk.as_bytes(), broken);
    assert!(app.validation_bad, "{}", app.validation);
    let undo = app.pane.undo.len();
    app.apply(Act::Repair);
    assert_eq!(app.status, "Repaired the disk (1 fix)");
    assert_eq!(app.pane.nodes[0].data.as_ref().unwrap().len(), 254);
    assert!(app.pane.is_dirty());
    // What's left is the cut-off blocks, which aren't damage.
    assert!(!app.validation_bad, "{}", app.validation);
    assert_eq!(app.repair.choices.len(), 1);
    assert_eq!(app.pane.undo.len(), undo + 1);
    app.apply(Act::Undo);
    assert_eq!(app.pane.disk.as_ref().unwrap().disk.as_bytes(), broken);
}

#[test]
fn a_rel_files_side_sectors_are_repaired_as_one_undo_step() {
    let mut app = app_with_disk();
    let records: Vec<u8> = (0..200 * 60).map(|i| (i % 249) as u8).collect();
    let disk = &mut app.pane.disk.as_mut().unwrap().disk;
    disk.write_rel("CARDS", 60, &records).unwrap();
    let e = disk.find_entry("CARDS").unwrap().unwrap();
    disk.block_mut(e.side_track, e.side_sector).unwrap().fill(0);
    let broken = disk.as_bytes().to_vec();
    app.apply(Act::Validate);
    let offered: Vec<String> = app
        .repair
        .choices
        .iter()
        .map(|c| c.fix.to_string())
        .collect();
    assert_eq!(
        offered,
        ["\"CARDS\": write its side sectors again (its side sectors don't list its data blocks)"]
    );
    assert!(app.repair.choices[0].apply);
    assert!(fix_tip(&app.repair.choices[0].fix).starts_with("no record is changed"));
    let undo = app.pane.undo.len();
    app.apply(Act::Repair);
    assert_eq!(app.status, "Repaired the disk (1 fix)");
    assert!(app.repair.choices.is_empty() && !app.validation_bad);
    let disk = &app.pane.disk.as_ref().unwrap().disk;
    let e = disk.find_entry("CARDS").unwrap().unwrap();
    assert!(disk.read_rel(&e).unwrap().records.concat() == records);
    assert_eq!(app.pane.undo.len(), undo + 1);
    app.apply(Act::Undo);
    assert_eq!(app.pane.disk.as_ref().unwrap().disk.as_bytes(), broken);
}

#[test]
fn basic_editor_adds_lists_and_replaces() {
    let mut app = app_with_disk();
    app.basic.text = "10 PRINT \"HI\"\n20 GOTO 10\n".into();
    app.apply(Act::BasicAdd);
    assert_eq!(app.status, "Enter a name for the program");
    app.basic.name = "hello".into();
    app.basic.modified = true;
    app.apply(Act::BasicAdd);
    assert_eq!(app.status, "Added \"HELLO\" from the BASIC editor");
    assert_eq!(app.pane.selected, Some(0));
    assert!(!app.basic.modified && app.pane.is_dirty());

    // Listed back, changed and put back: one file still, one Undo each.
    app.basic = BasicEditor::default();
    app.apply(Act::BasicFromSelected);
    assert_eq!(app.basic.text, "10 PRINT \"HI\"\n20 GOTO 10\n");
    assert_eq!((app.basic.name.as_str(), app.basic.load), ("HELLO", None));
    app.basic.text.push_str("30 END\n");
    app.basic.checked = None;
    app.apply(Act::BasicAdd);
    assert_eq!(app.status, "Replaced \"HELLO\" from the BASIC editor");
    assert_eq!(names(&app), ["HELLO"]);
    let data = app.pane.nodes[0].data.as_ref().unwrap();
    assert_eq!(sector64::detokenize_basic(data).unwrap().lines, 3);
    app.apply(Act::Undo);
    let data = app.pane.nodes[0].data.as_ref().unwrap();
    assert_eq!(sector64::detokenize_basic(data).unwrap().lines, 2);

    // Nothing but a plain BASIC program is replaced.
    app.add("CODE".into(), &[0, 0xC0, 0x60]);
    app.basic.name = "CODE".into();
    app.apply(Act::BasicAdd);
    assert!(
        app.status.contains("isn't a BASIC program"),
        "{}",
        app.status
    );
    let mut stub = app.basic.check().as_ref().unwrap().prg.clone();
    stub.push(0x60);
    app.add("STUB".into(), &stub);
    app.basic.name = "STUB".into();
    app.apply(Act::BasicAdd);
    assert!(app.status.contains("machine code"), "{}", app.status);

    // Bad text is refused, saying where.
    app.basic.text = "10 {NOPE}".into();
    app.basic.checked = None;
    app.apply(Act::BasicAdd);
    assert!(
        app.status.starts_with("Error in text line 1"),
        "{}",
        app.status
    );
    assert_eq!(names(&app), ["HELLO", "CODE", "STUB"]);

    // A new archive works too.
    app.pane.disk.as_mut().unwrap().dirty = false; // or it asks first
    app.apply(Act::NewArchive);
    app.basic.set_text("10 END".into(), Some(0x1001));
    app.basic.name = "vic".into();
    app.apply(Act::BasicAdd);
    app.apply(Act::BasicAdd);
    assert_eq!(names(&app), ["VIC"]);
    let stage = app.pane.archive.as_ref().unwrap();
    assert_eq!(stage[0].data[..2], [0x01, 0x10]);
}

#[test]
fn unsaved_prompt_names_each_disk() {
    assert_eq!(
        unsaved_message(&["the open disk"]),
        "The open disk has unsaved changes."
    );
    assert_eq!(
        unsaved_message(&["this pane's disk", "the other pane's disk"]),
        "This pane's disk and the other pane's disk have unsaved changes."
    );
    assert_eq!(
        unsaved_message(&["one", "two", "three"]),
        "One, two and three have unsaved changes."
    );
}

#[test]
fn c128_programs_and_safe_file_names() {
    assert!(is_c128_load(&[0x01, 0x1C, 0]));
    assert!(is_c128_load(&[0x01, 0x40, 0]));
    assert!(!is_c128_load(&[0x01, 0x08, 0]));
    assert!(!is_c128_load(&[0x01]));
    assert_eq!(safe_file_name("my game/v2*"), "my game_v2_");
    assert_eq!(safe_file_name(".."), "program");
}

#[test]
fn host_files_take_their_type_from_their_name_or_pc64_header() {
    let get = |name: &str, bytes: &[u8]| {
        host_import(Path::new(name), bytes.to_vec(), FileType::Usr)
            .map(|f| (f.file.name, f.file.file_type, f.file.data))
    };
    assert_eq!(
        get("game.prg", b"\x01\x08"),
        Ok(("GAME".into(), FileType::Prg, vec![1, 8]))
    );
    assert_eq!(get("/x/Notes.SEQ", b"hi").map(|f| f.1), Ok(FileType::Seq));
    assert_eq!(get("a.usr", b"").map(|f| f.1), Ok(FileType::Usr));
    assert_eq!(get("old.del", b"").map(|f| f.1), Ok(FileType::Del));
    // No type in the name: the fallback, and the whole name is kept.
    assert_eq!(
        get("GAME V1.2", b"x").map(|f| (f.0, f.1)),
        Ok(("GAME V1.2".into(), FileType::Usr))
    );
    assert_eq!(
        get("a very long file name.txt", b"").map(|f| f.0.len()),
        Ok(16)
    );
    // PC64: the header's name, the extension's type, the data after it.
    let mut p00 = b"C64File\0".to_vec();
    p00.extend(b"MY NOTES\0\0\0\0\0\0\0\0");
    p00.extend([0, 0, b'h', b'i']);
    assert_eq!(
        get("mynote~1.s00", &p00),
        Ok(("MY NOTES".into(), FileType::Seq, b"hi".to_vec()))
    );
    assert_eq!(get("x.P01", &p00).map(|f| f.1), Ok(FileType::Prg));
    assert!(get("x.p00", b"not a pc64 file").is_err());
    assert!(get("x.rel", b"").is_err());
    // An .R00 without a record length can't be a REL file.
    assert!(get("x.r00", &p00).is_err());
    p00[25] = 30;
    let rel = host_import(Path::new("x.r00"), p00, FileType::Usr).unwrap();
    assert_eq!(rel.kind, sector64::build::HostKind::Rel(30));
    assert_eq!(rel.file.file_type, FileType::Rel);
    // A CVT: GEOS, named inside it.
    let mut cvt = vec![0u8; 508];
    cvt[3..9].copy_from_slice(b"GeoApp");
    cvt[9..19].fill(0xA0);
    cvt[0x1E..0x3A].copy_from_slice(b"SEQ formatted GEOS file V1.0");
    let geos = host_import(Path::new("app.cvt"), cvt, FileType::Usr).unwrap();
    assert_eq!(geos.kind, sector64::build::HostKind::Geos);
    assert_eq!(geos.file.name, "GeoApp");
    assert!(get("bad.cvt", &[0; 600]).is_err());
}

#[test]
fn adding_several_files_is_one_undo_step_and_reports_what_failed() {
    let dir = crate::test_temp::dir("s64-add-files");
    std::fs::create_dir_all(&dir).unwrap();
    let paths: Vec<PathBuf> = ["intro.prg", "readme.seq", "data.rel"]
        .iter()
        .map(|n| {
            let p = dir.join(n);
            std::fs::write(&p, [1, 8, 0]).unwrap();
            p
        })
        .collect();
    let mut app = app_with_disk();
    app.apply(Act::AddPaths(paths));
    std::fs::remove_dir_all(&dir).unwrap();
    let listed: Vec<(&str, &str)> = app
        .pane
        .nodes
        .iter()
        .map(|n| (n.name.as_str(), n.badge.as_str()))
        .collect();
    assert_eq!(listed, [("INTRO", "prg"), ("README", "seq")]);
    assert_eq!(
        app.status,
        "Added 2 files; cannot add data.rel (a REL file needs its record length: add it as a PC64 .R00 file)"
    );
    assert!(ToastKind::of(&app.status) == ToastKind::Error);
    assert_eq!(app.pane.undo.len(), 1);
    app.apply(Act::Undo);
    assert!(app.pane.nodes.is_empty());

    // Into a new archive too; a file that can't be read is named.
    let mut app = App::default();
    app.apply(Act::NewArchive);
    app.apply(Act::AddPaths(vec![dir.join("gone.prg")]));
    assert!(
        app.status.starts_with("Cannot add gone.prg ("),
        "{}",
        app.status
    );
    assert!(app.pane.undo.is_empty());
}

#[test]
fn undo_and_redo_step_through_disk_edits() {
    let mut app = app_with_disk();
    app.add("ONE".into(), b"\x01\x08");
    app.add("TWO".into(), b"\x01\x08");
    app.pane.selected = Some(0);
    app.pane.rename_to = "FIRST".into();
    app.rename();
    app.pane.selected = Some(1);
    app.delete();
    assert_eq!(names(&app), ["FIRST"]);

    app.undo(); // delete
    assert_eq!(names(&app), ["FIRST", "TWO"]);
    assert_eq!(app.status, "Undone: Deleted \"TWO\" (1 blocks freed)");
    app.undo(); // rename
    assert_eq!(names(&app), ["ONE", "TWO"]);
    app.undo(); // add TWO
    app.undo(); // add ONE
    assert!(names(&app).is_empty());
    assert!(!app.pane.is_dirty(), "back to the state that was loaded");
    app.undo();
    assert_eq!(app.status, "Nothing to undo");

    app.redo();
    app.redo();
    assert_eq!(names(&app), ["ONE", "TWO"]);
    assert!(app.pane.is_dirty());
    // A new edit drops the redo history.
    app.add("NEW".into(), b"\x01\x08");
    app.redo();
    assert_eq!(app.status, "Nothing to redo");
    assert_eq!(names(&app), ["ONE", "TWO", "NEW"]);
}

#[test]
fn f5_copies_a_rel_file_between_disks_with_new_side_sectors() {
    let mut app = app_with_disk();
    app.dual = true;
    let records: Vec<u8> = (0..40 * 500).map(|i| (i % 251) as u8).collect();
    let ed = app.pane.disk.as_mut().unwrap();
    ed.disk.write_rel("ADDRESSES", 40, &records).unwrap();
    app.pane.refresh();
    app.apply(Act::FocusOther);
    app.apply(Act::Create);
    app.apply(Act::FocusOther);
    app.pane.marked.extend([0]);
    app.apply(Act::CopyToPane);
    assert_eq!(app.status, "Copied \"ADDRESSES\" to the other pane");
    let disk = &app.back.disk.as_ref().unwrap().disk;
    let e = disk.find_entry("ADDRESSES").unwrap().unwrap();
    assert_eq!((e.file_type, e.rel_record_len), (FileType::Rel, 40));
    assert_eq!(disk.read_rel(&e).unwrap().records.concat(), records);
    assert!(disk.repair_plan().choices.is_empty());
    // One undo step takes it back off.
    app.apply(Act::FocusOther);
    app.apply(Act::Undo);
    assert!(app.pane.nodes.is_empty());
}

#[test]
fn f5_copies_archive_members_with_their_types_and_skips_rel_without_a_record_length() {
    // A read-only listing (as an archive opens) in the left pane.
    let mut app = App {
        pane: Pane {
            nodes: vec![
                Node {
                    name: "DOC".into(),
                    badge: "seq".into(),
                    detail: String::new(),
                    blocks: 0,
                    data: Ok(b"TEXT".to_vec()),
                    shown: None,
                    record_len: 0,
                },
                Node {
                    name: "DATA".into(),
                    badge: "rel".into(),
                    detail: String::new(),
                    blocks: 0,
                    data: Ok(vec![1; 10]),
                    shown: None,
                    record_len: 0,
                },
            ],
            ..Default::default()
        },
        dual: true,
        ..Default::default()
    };
    // A blank disk in the right pane.
    app.apply(Act::FocusOther);
    app.apply(Act::Create);
    app.apply(Act::FocusOther);
    app.pane.marked.extend([0, 1]);
    app.apply(Act::CopyToPane);
    assert!(app
        .status
        .ends_with("skipped \"DATA\": a REL file whose record length isn't known"));
    let disk = &app.back.disk.as_ref().unwrap().disk;
    let e = &disk.directory().unwrap()[0];
    assert_eq!((e.name.as_str(), e.file_type), ("DOC", FileType::Seq));
    assert_eq!(disk.read_entry(e).unwrap(), b"TEXT");

    // A read-only listing can't receive a copy back.
    app.apply(Act::FocusOther);
    app.apply(Act::Select(0));
    app.apply(Act::CopyToPane);
    assert!(app.status.contains("in the other pane to copy into"));
    // The disk's Undo takes the copy back off.
    app.apply(Act::Undo);
    assert!(app.pane.nodes.is_empty());
}

#[test]
fn failed_edits_are_not_recorded_and_history_is_capped() {
    let mut app = app_with_disk();
    app.pane.selected = None;
    app.delete(); // nothing selected: no change
    assert!(app.pane.undo.is_empty());
    for i in 0..UNDO_MAX + 5 {
        app.add(format!("F{i}"), b"\x01\x08");
    }
    assert_eq!(app.pane.undo.len(), UNDO_MAX);
}

/// A delete or a change of type and address that fails part way leaves the
/// disk as it was: no change without an unsaved mark or an Undo step.
#[test]
fn an_edit_that_fails_part_way_changes_nothing() {
    let mut app = app_with_disk();
    app.add("PROG".into(), &[1; 1000]);
    let ed = app.pane.disk.as_mut().unwrap();
    ed.disk.write_rel("DATA", 100, &[5; 5000]).unwrap();
    let dir = ed.disk.directory().unwrap();
    let bad = |d: &mut Disk, t, s| d.block_mut(t, s).unwrap()[..2].copy_from_slice(&[99, 0]);
    bad(&mut ed.disk, dir[0].first_track, dir[0].first_sector);
    bad(&mut ed.disk, dir[1].side_track, dir[1].side_sector);
    ed.dirty = false;
    let before = ed.disk.as_bytes().to_vec();
    app.pane.clear_history();
    app.pane.refresh();

    app.apply(Act::Select(1));
    app.apply(Act::Delete);
    assert!(app.status.starts_with("Delete failed"), "{}", app.status);
    let same = |app: &App| {
        let ed = app.pane.disk.as_ref().unwrap();
        ed.disk.as_bytes() == before && !ed.dirty && app.pane.undo.is_empty()
    };
    assert!(same(&app));

    let failed = app.edit_disk(|d| {
        d.set_type(0, FileType::Seq)?;
        d.set_load_address(0, 0xC000)?;
        Ok(((), String::new()))
    });
    assert!(failed.is_none());
    assert!(same(&app));
}

#[test]
fn undo_after_save_marks_the_disk_unsaved() {
    let dir = crate::test_temp::dir("s64-undo");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("u.d64");
    let mut app = app_with_disk();
    app.pane.disk.as_mut().unwrap().path = Some(path.clone());
    app.add("ONE".into(), b"\x01\x08");
    app.save(false);
    assert!(!app.pane.is_dirty());
    app.undo();
    assert!(
        app.pane.is_dirty(),
        "the disk no longer matches the saved file"
    );
    app.redo();
    assert!(!app.pane.is_dirty(), "back to exactly what was saved");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn undo_works_on_a_new_archive_and_opening_clears_history() {
    let mut app = App::default();
    app.apply(Act::NewArchive);
    app.add("A".into(), b"aaa");
    app.add("B".into(), b"bbb");
    app.undo();
    assert_eq!(names(&app), ["A"]);
    app.apply(Act::NewArchive);
    assert!(app.pane.undo.is_empty() && app.pane.redo.is_empty());
    // The first one is in its own tab, history and all.
    app.apply(Act::ShowTab(0));
    assert_eq!(names(&app), ["A"]);
    app.redo();
    assert_eq!(names(&app), ["A", "B"]);
}

#[test]
fn a_new_archive_with_files_counts_as_unsaved_until_saved() {
    let mut app = App::default();
    app.apply(Act::NewArchive);
    assert!(!app.pane.is_dirty(), "an empty archive has nothing to lose");
    app.add("ONE".into(), &[1, 8, 0]);
    assert!(app.pane.is_dirty());
    assert!(app.pane.title.ends_with("(unsaved)"), "{}", app.pane.title);
    assert_eq!(
        unsaved_message(&[app.pane.unsaved_name(true, false)]),
        "The new archive has unsaved changes."
    );

    // Closing it asks first.
    app.apply(Act::CloseThisTab);
    assert!(matches!(app.confirm, Some(Confirm::CloseTab)));
    assert_eq!(app.pane.nodes.len(), 1, "nothing closed yet");
    app.confirm = None;

    // Once saved (as save_archive records it), it's clean, until it
    // changes; undoing back to what was saved makes it clean again.
    app.pane.archive_saved = app.pane.archive.clone();
    app.pane.refresh();
    assert!(!app.pane.is_dirty());
    assert!(app.pane.title.ends_with("(saved)"), "{}", app.pane.title);
    app.add("TWO".into(), &[1, 8, 1]);
    assert!(app.pane.is_dirty());
    app.apply(Act::Undo);
    assert!(!app.pane.is_dirty());

    // In dual view the prompt says which pane's archive.
    assert_eq!(app.pane.unsaved_name(true, true), "this pane's new archive");
    assert_eq!(
        app.pane.unsaved_name(false, true),
        "the other pane's new archive"
    );
    assert_eq!(
        App::default().pane.unsaved_name(false, true),
        "the other pane's disk"
    );
}

#[test]
fn ctrl_n_opens_the_new_disk_dialog_and_enter_creates_the_disk() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(520.0, 640.0));
    let key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let frame = |app: &mut App, events: Vec<egui::Event>| {
        let modifiers = match events.first() {
            Some(egui::Event::Key { modifiers, .. }) => *modifiers,
            _ => egui::Modifiers::NONE,
        };
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            modifiers,
            ..Default::default()
        };
        ctx.run(input, |ctx| app.frame_ui(ctx))
    };
    let mut app = App::default();
    let _ = frame(&mut app, vec![key(egui::Key::N, egui::Modifiers::COMMAND)]);
    assert!(app.show_new_disk);
    // It fits in a narrow window, with the cursor in the name field.
    // (egui takes a few frames to size a new window and centre it.)
    for _ in 0..3 {
        let _ = frame(&mut app, vec![]);
    }
    let out = frame(&mut app, vec![]);
    let texts = drawn_texts(&out);
    for want in [
        "NEW DISK IMAGE",
        "Disk name",
        "D81  1581, 3160 blocks free",
        "D64/40  40 tracks:",
        "SpeedDOS, 749 blocks free",
        "Create",
    ] {
        let (_, rect) = texts
            .iter()
            .find(|(t, _)| t == want)
            .unwrap_or_else(|| panic!("{want:?} isn't drawn"));
        assert!(screen.contains_rect(*rect), "{want:?} at {rect:?}");
        assert!(rect.height() < 24.0, "{want:?} wraps: {rect:?}");
    }
    assert!(ctx.wants_keyboard_input(), "the name field has the cursor");

    // Esc closes it and makes nothing.
    let _ = frame(
        &mut app,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    );
    assert!(!app.show_new_disk && app.pane.disk.is_none());

    // Enter creates the disk as set up.
    let _ = frame(&mut app, vec![key(egui::Key::N, egui::Modifiers::COMMAND)]);
    app.new_name = "GAMES".into();
    app.new_id = "G1".into();
    app.new_fmt = 5;
    let _ = frame(&mut app, vec![key(egui::Key::Enter, egui::Modifiers::NONE)]);
    assert!(!app.show_new_disk);
    let ed = app.pane.disk.as_ref().expect("a disk was created");
    let header = ed.disk.header().unwrap();
    assert_eq!((header.name.as_str(), header.id.as_str()), ("GAMES", "G1"));
    assert_eq!(ed.disk.track_count(), 80, "a D81");
    assert!(ed.dirty);
    assert!(
        app.status.starts_with("Created a blank D81 image"),
        "{}",
        app.status
    );
}

#[test]
fn new_disk_formats_say_how_many_blocks_are_free() {
    for (i, (_, about)) in NEW_DISK_FORMATS.iter().enumerate() {
        let mut app = App {
            new_fmt: i,
            ..Default::default()
        };
        app.apply(Act::Create);
        let disk = &app.pane.disk.as_ref().unwrap().disk;
        let free = disk.blocks_free().unwrap();
        assert!(
            about.ends_with(&format!(" {free} blocks free")),
            "{about}: {free}"
        );
        // FMT-26: the 40-track ones are 40 tracks, in the DOS they name.
        if NEW_DISK_FORMATS[i].0 == "D64/40" {
            assert_eq!(disk.track_count(), 40, "{about}");
            let dos = match about.split(", ").next() {
                Some("SpeedDOS") => DosFormat::Speed,
                Some("Dolphin") => DosFormat::Dolphin,
                _ => DosFormat::Cbm,
            };
            assert_eq!(disk.dos(), dos, "{about}");
        }
    }
}

#[test]
fn a_new_disk_or_archive_leaves_unsaved_changes_in_their_tab() {
    for act in [Act::Create, Act::NewArchive] {
        let mut app = app_with_disk();
        app.add("KEEP ME".into(), &[1, 8, 0]);
        assert!(app.pane.is_dirty());
        app.apply(act);
        assert!(app.confirm.is_none(), "nothing is lost, so nothing to ask");
        assert!(app.pane.nodes.is_empty());
        app.apply(Act::ShowTab(0));
        assert_eq!(names(&app), ["KEEP ME"]);
        assert!(app.pane.is_dirty());
    }
}

#[test]
fn any_listing_change_forgets_what_was_worked_out_from_the_old_one() {
    let mut app = app_with_disk();
    app.add("ONE".into(), &[1, 8, 0]);
    app.add("TWO".into(), &[1, 8, 1]);
    let stale = |app: &mut App| {
        app.pane.hex_cache = Some((0, PreviewMode::Hex, None, "old".into()));
        app.pane.map_cache = app.pane.map_disk().map(Disk::block_map);
        app.pane.marked.insert(1);
    };
    let forgotten = |app: &App| {
        app.pane.hex_cache.is_none() && app.pane.map_cache.is_none() && app.pane.marked.is_empty()
    };
    // An edit, an undo, and starting something new all go through refresh.
    stale(&mut app);
    app.add("THREE".into(), &[1, 8, 2]);
    assert!(forgotten(&app));
    stale(&mut app);
    app.apply(Act::Undo);
    assert!(forgotten(&app));
    app.pane.disk.as_mut().unwrap().dirty = false;
    stale(&mut app);
    app.apply(Act::NewArchive);
    assert!(forgotten(&app));

    // A read-only disk (G64, D2M) opened before is gone too, so the disk
    // map doesn't show it behind a new archive or disk.
    for act in [Act::NewArchive, Act::Create] {
        let mut app = App::default();
        app.pane.ro_disk = Some(Disk::format("OLD", "01"));
        app.pane.read_only_disk = true;
        app.apply(act);
        assert!(app.pane.ro_disk.is_none());
    }
}

#[test]
fn directory_editing_moves_locks_separates_and_renames_the_disk() {
    let mut app = app_with_disk();
    for n in ["A", "B", "C"] {
        app.add(n.into(), &[1, 8, 0]);
    }
    let names = |app: &App| {
        app.pane
            .nodes
            .iter()
            .map(|n| n.name.clone())
            .collect::<Vec<_>>()
    };

    // Alt+Down moves the selected file, which stays selected.
    app.pane.selected = Some(0);
    let ctx = egui::Context::default();
    let alt_down = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::ALT,
        }],
        modifiers: egui::Modifiers::ALT,
        ..Default::default()
    };
    let _ = ctx.run(alt_down, |ctx| app.frame_ui(ctx));
    assert_eq!(names(&app), ["B", "A", "C"]);
    assert_eq!(app.pane.selected, Some(1));
    app.apply(Act::MoveEntry(false));
    app.apply(Act::MoveEntry(false)); // already first: nothing happens
    assert_eq!(names(&app), ["A", "B", "C"]);
    app.apply(Act::Undo);
    assert_eq!(names(&app), ["B", "A", "C"]);

    // Not while sorted: the order on screen isn't the directory's.
    app.pane.sort = Some((SortKey::Name, true));
    app.apply(Act::MoveEntry(true));
    assert!(app.status.contains("directory order"), "{}", app.status);
    assert_eq!(names(&app), ["B", "A", "C"]);
    app.pane.sort = None;

    // Lock the marked files; again unlocks them.
    app.pane.marked.extend([0, 2]);
    app.apply(Act::ToggleLock);
    assert_eq!(app.status, "Locked 2 files");
    let locked = |app: &App| {
        let d = app.pane.disk.as_ref().unwrap().disk.directory().unwrap();
        d.iter().map(|e| e.locked).collect::<Vec<_>>()
    };
    assert_eq!(locked(&app), [true, false, true]);
    assert!(app.pane.nodes[0].detail.ends_with('<'));
    assert_eq!(app.pane.marked.len(), 2, "the marks survive");
    app.apply(Act::ToggleLock);
    assert_eq!(locked(&app), [false, false, false]);

    // A separator goes after the selected file and is selected.
    app.pane.marked.clear();
    app.pane.selected = Some(0);
    app.apply(Act::AddSeparator);
    assert_eq!(names(&app)[..2], ["B", "----------------"]);
    assert_eq!(app.pane.selected, Some(1));
    assert_eq!(app.pane.nodes[1].data.as_deref(), Ok(&[][..]));

    // The Disk Name dialog starts from the disk's name and ID.
    app.apply(Act::OpenDiskName);
    assert!(app.show_disk_name);
    assert_eq!(
        (app.disk_name.as_str(), app.disk_id.as_str()),
        ("UNDO TEST", "UT")
    );
    app.disk_name = "GAMES".into();
    app.disk_id = "G1".into();
    app.apply(Act::SetHeader);
    let h = app.pane.disk.as_ref().unwrap().disk.header().unwrap();
    assert_eq!((h.name.as_str(), h.id.as_str()), ("GAMES", "G1"));
    assert!(app.pane.title.contains("GAMES"), "{}", app.pane.title);
    app.apply(Act::Undo);
    let h = app.pane.disk.as_ref().unwrap().disk.header().unwrap();
    assert_eq!(h.name, "UNDO TEST");
}

#[test]
fn a_new_archive_reorders_too() {
    let mut app = App::default();
    app.apply(Act::NewArchive);
    app.add("ONE".into(), &[1]);
    app.add("TWO".into(), &[2]);
    app.pane.selected = Some(1);
    app.apply(Act::MoveEntry(false));
    let names: Vec<_> = app.pane.nodes.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["TWO", "ONE"]);
    assert_eq!(app.pane.selected, Some(0));
    app.apply(Act::Undo);
    assert_eq!(app.pane.nodes[0].name, "ONE");
}

#[test]
fn name_edit_puts_deletes_and_pads() {
    let mut raw = [0xA0; 16];
    raw[..3].copy_from_slice(b"ABC");
    let mut ed = NameEdit::new(4, raw);
    assert_eq!((ed.len, ed.cursor), (3, 3));
    ed.put(0x61); // a graphics character
    ed.put(0xA0); // the padding byte can't go in a name
    assert_eq!(&ed.raw()[..5], &[b'A', b'B', b'C', 0x61, 0xA0]);
    ed.cursor = 1;
    ed.delete();
    assert_eq!(&ed.raw()[..4], &[b'A', b'C', 0x61, 0xA0]);
    ed.backspace();
    assert_eq!((&ed.raw()[..3], ed.cursor), (&[b'C', 0x61, 0xA0][..], 0));
    ed.backspace(); // nothing before the cursor
    ed.move_cursor(true);
    ed.move_cursor(true);
    ed.move_cursor(true);
    assert_eq!(ed.cursor, 2, "not past the end of the name");
    for _ in 0..20 {
        ed.put(b'X');
    }
    assert_eq!((ed.len, ed.cursor), (16, 16), "16 at most");
    assert_eq!(typed_name_byte('q'), Some(b'Q'));
    assert_eq!(typed_name_byte('{'), None);
}

#[test]
fn the_name_characters_dialog_types_into_a_name_and_writes_it() {
    let ctx = egui::Context::default();
    let mut app = app_with_disk();
    app.add("GAME".into(), &[1, 8, 0]);
    app.apply(Act::AddSeparator); // first, nothing selected
    app.pane.selected = Some(0);
    app.apply(Act::OpenNameChars);
    let ed = app.name_edit.as_mut().expect("open");
    assert_eq!((ed.index, ed.len), (0, 16), "a separator fills its name");
    ed.bytes = [0xA0; 16];
    ed.len = 0;
    ed.cursor = 0;
    ed.put(0x60); // a horizontal-line graphic
    let key = |key, pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let frame = |app: &mut App, events| {
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| app.frame_ui(ctx),
        );
    };
    // Typing adds to the name; Delete edits it rather than scratching the
    // selected entry.
    frame(&mut app, vec![egui::Event::Text("gm".into())]);
    frame(
        &mut app,
        vec![
            key(egui::Key::Backspace, true),
            key(egui::Key::Backspace, false),
        ],
    );
    frame(
        &mut app,
        vec![key(egui::Key::Delete, true), key(egui::Key::Delete, false)],
    );
    assert_eq!(app.pane.nodes.len(), 2, "nothing deleted");
    assert_eq!(
        &app.name_edit.as_ref().unwrap().raw()[..3],
        &[0x60, b'G', 0xA0]
    );
    frame(&mut app, vec![key(egui::Key::Enter, true)]);
    assert!(app.name_edit.is_none());
    let disk = &app.pane.disk.as_ref().unwrap().disk;
    let e = &disk.directory().unwrap()[0];
    assert_eq!(&e.name_raw[..3], &[0x60, b'G', 0xA0]);
    assert_eq!(e.file_type, sector64::FileType::Del, "still the separator");
    assert_eq!(app.status, "Changed the name of entry #1");
    app.apply(Act::Undo);
    let disk = &app.pane.disk.as_ref().unwrap().disk;
    assert_eq!(disk.directory().unwrap()[0].name, "----------------");

    // Esc closes it without writing.
    app.apply(Act::OpenNameChars);
    app.name_edit.as_mut().unwrap().put(b'Z');
    frame(&mut app, vec![key(egui::Key::Escape, true)]);
    assert!(app.name_edit.is_none());
    let disk = &app.pane.disk.as_ref().unwrap().disk;
    assert_eq!(disk.directory().unwrap()[0].name, "----------------");
}

#[test]
fn add_boot_menu_puts_menu_first_and_says_what_it_lists() {
    let mut app = app_with_disk();
    app.apply(Act::AddBootMenu);
    assert_eq!(
        app.status,
        "Cannot add a boot menu: there are no programs on this disk"
    );
    app.add("GAME".into(), &[1, 8, 0, 0]);
    app.add("TOOL".into(), &[0, 0xC0, 0x60]);
    app.apply(Act::AddBootMenu);
    assert_eq!(app.status, "Added a boot menu listing 2 program(s)");
    assert_eq!(app.pane.nodes[0].name, "MENU");
    assert_eq!(app.pane.selected, Some(0));
    let listing = basic_preview(app.pane.nodes[0].data.as_ref().unwrap(), None);
    assert!(listing.contains("DATA \"GAME\",2049"), "{listing}");
    app.apply(Act::AddBootMenu);
    assert!(
        app.status.contains("already a file named \"MENU\""),
        "{}",
        app.status
    );
    app.apply(Act::Undo);
    assert_eq!(app.pane.nodes[0].name, "GAME");
}

#[test]
fn type_and_address_dialog_changes_a_file_on_a_disk_or_new_archive() {
    let mut app = app_with_disk();
    app.add("GAME".into(), &[0x01, 0x08, 0xEA]);
    app.add("BYTE".into(), &[7]);
    app.pane.selected = Some(0);
    app.apply(Act::OpenFileProps);
    let p = app.file_props.as_mut().expect("open");
    assert_eq!(
        (p.type_sel, p.addr.as_str(), p.was),
        (0, "$0801", Some(0x0801))
    );
    p.type_sel = 2; // USR
    p.addr = "pizza".into();
    app.apply(Act::SetFileProps);
    assert!(app.status.contains("isn't an address"), "{}", app.status);
    assert!(app.file_props.is_some(), "still open to fix");
    app.file_props.as_mut().unwrap().addr = "$C000".into();
    app.apply(Act::SetFileProps);
    assert_eq!(app.status, "\"GAME\" is now USR, loading at $C000");
    assert_eq!(app.pane.nodes[0].badge, "usr");
    assert_eq!(
        app.pane.nodes[0].data.as_deref(),
        Ok(&[0x00, 0xC0, 0xEA][..])
    );
    app.apply(Act::Undo);
    assert_eq!(app.pane.nodes[0].badge, "prg");
    assert_eq!(
        app.pane.nodes[0].data.as_deref(),
        Ok(&[0x01, 0x08, 0xEA][..])
    );

    // A one-byte file has no address to change; its type still does.
    app.pane.selected = Some(1);
    app.apply(Act::OpenFileProps);
    assert_eq!(app.file_props.as_ref().unwrap().was, None);
    app.file_props.as_mut().unwrap().type_sel = 1;
    app.apply(Act::SetFileProps);
    assert_eq!(app.status, "\"BYTE\" is now SEQ");

    // A new archive too.
    let mut app = App::default();
    app.apply(Act::NewArchive);
    app.add("ONE".into(), &[0x01, 0x08]);
    app.pane.selected = Some(0);
    app.apply(Act::OpenFileProps);
    app.file_props.as_mut().unwrap().addr = "4096".into();
    app.apply(Act::SetFileProps);
    assert_eq!(app.pane.archive.as_ref().unwrap()[0].data, [0x00, 0x10]);
}

#[test]
fn text_files_go_in_as_petscii_seqs_and_come_back_out_as_text() {
    let dir = scratch("text");
    let path = dir.join("Read Me.txt");
    let text = "Hello, C64!\nSecond line\n";
    std::fs::write(&path, text).unwrap();
    let mut app = App {
        out_dir: dir.join("out").display().to_string(),
        ..app_with_disk()
    };
    std::fs::create_dir_all(dir.join("out")).unwrap();
    app.apply(Act::AddPaths(vec![path]));
    let n = &app.pane.nodes[0];
    assert_eq!((n.name.as_str(), n.badge.as_str()), ("READ ME", "seq"));
    assert_eq!(
        n.data.as_deref().unwrap()[..6],
        [0xC8, 0x45, 0x4C, 0x4C, 0x4F, b',']
    );
    app.pane.selected = Some(0);
    app.apply(Act::ExtractText);
    let back = std::fs::read_to_string(dir.join("out").join("READ ME.txt")).unwrap();
    assert_eq!(back, text);
    assert!(app.status.starts_with("Wrote "), "{}", app.status);
}

#[test]
fn rel_and_geos_files_go_into_a_new_archive_whole() {
    let mut disk = Disk::format("GEOS", "G1");
    disk.make_geos(false).unwrap();
    let records: Vec<u8> = (0..20 * 50).map(|i| i as u8).collect();
    disk.write_rel("DATA", 20, &records).unwrap();
    let mut cvt = vec![0u8; 508];
    cvt[0] = 0x83;
    cvt[3..9].copy_from_slice(b"GEODOC");
    cvt[9..19].fill(0xA0);
    cvt[0x1E..0x3A].copy_from_slice(b"PRG formatted GEOS file V1.0");
    cvt.extend_from_slice(&[5; 300]);
    disk.write_cvt(&cvt).unwrap();
    let mut src = Pane {
        disk: Some(EditDisk {
            disk,
            path: None,
            dirty: false,
        }),
        ..Default::default()
    };
    src.refresh();
    let mut dest = Pane {
        archive: Some(Vec::new()),
        ..Default::default()
    };
    let status = copy_rows(&src, &mut dest, &[0, 1], "the archive");
    assert_eq!(status, "Copied 2 files to the archive");
    let stage = dest.archive.as_ref().unwrap();
    assert_eq!(
        (stage[0].file_type, stage[0].record_len),
        (FileType::Rel, 20)
    );
    assert_eq!(stage[0].data, records);
    assert!(sector64::vlir::is_cvt(&stage[1].data));

    // From an LNX, opened as the window opens one, back onto a GEOS disk:
    // both whole again.
    let lnx = sector64::listing::read_archive("lnx", &write_lnx(stage))
        .unwrap()
        .unwrap();
    let nodes = archive_nodes(lnx.files);
    assert_eq!((nodes[0].badge.as_str(), nodes[0].record_len), ("rel", 20));
    let mut back = Disk::format("BACK", "B1");
    back.make_geos(false).unwrap();
    for node in &nodes {
        copy_bytes(&mut back, node).unwrap();
    }
    let e = back.find_entry("DATA").unwrap().unwrap();
    assert_eq!((e.file_type, e.rel_record_len), (FileType::Rel, 20));
    assert_eq!(back.read_rel(&e).unwrap().records.concat(), records);
    assert!(back.repair_plan().choices.is_empty());
    let e = back.find_entry("GEODOC").unwrap().unwrap();
    assert!(back.is_geos_file(&e));
    assert_eq!(back.read_entry(&e).unwrap(), vec![5; 300]);
}

#[test]
fn a_folder_becomes_a_disk_or_goes_onto_the_open_one() {
    let dir = crate::test_temp::dir("s64-folder");
    let _ = std::fs::remove_dir_all(&dir);
    let src = dir.join("my games");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::write(src.join("pong.prg"), b"\x01\x08pong").unwrap();
    std::fs::write(src.join("notes.txt"), b"hi").unwrap();
    std::fs::write(src.join(".DS_Store"), b"junk").unwrap();

    // Dropped (or picked) with nothing open: a new, unsaved D64.
    let mut app = App::default();
    app.apply(Act::OpenFiles(vec![src.clone()]));
    assert_eq!(names(&app), ["NOTES", "PONG"]);
    let ed = app.pane.disk.as_ref().unwrap();
    assert!(ed.dirty && ed.path.is_none());
    assert_eq!(ed.disk.header().unwrap().name, "MY GAMES");
    assert!(
        app.status
            .starts_with("Made a D64 of \"my games\": 2 file(s)"),
        "{}",
        app.status
    );
    assert!(
        app.status.contains("1 folder(s) inside left out"),
        "{}",
        app.status
    );

    // Dropped on an open disk: its files are added, one undo step.
    let mut app = app_with_disk();
    app.apply(Act::AddPaths(vec![src.clone()]));
    assert_eq!(names(&app), ["NOTES", "PONG"]);
    app.apply(Act::Undo);
    assert!(names(&app).is_empty());

    // Too much for a D64: a D81.
    let big = dir.join("big");
    std::fs::create_dir_all(&big).unwrap();
    for i in 0..3 {
        std::fs::write(big.join(format!("part{i}.prg")), vec![0u8; 80_000]).unwrap();
    }
    let mut app = App::default();
    app.apply(Act::OpenFiles(vec![big]));
    assert!(app.status.starts_with("Made a D81"), "{}", app.status);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Extracting never replaces a file: names that come out the same, and
/// files already there, get " (2)". The same file again is left as it is.
#[test]
fn extracting_never_replaces_a_file() {
    let dir = scratch("extract-clash");
    let mut app = app_with_disk();
    app.out_dir = dir.display().to_string();
    app.add("A/B".into(), b"\x01\x08one");
    app.add("A:B".into(), b"\x01\x08two");
    std::fs::write(dir.join("A_B"), b"mine").unwrap();
    let read = |n: &str| std::fs::read(dir.join(n)).unwrap();
    app.apply(Act::ExtractAll);
    assert_eq!(
        app.status,
        format!(
            "Extracted 2 file(s) to {}, 0 skipped; 2 numbered, as their names were taken",
            dir.display()
        )
    );
    assert_eq!(read("A_B"), b"mine");
    assert_eq!(read("A_B (2)"), b"\x01\x08one");
    assert_eq!(read("A_B (3)"), b"\x01\x08two");
    // Again, marked and one at a time: they're there already.
    app.pane.marked.extend([0, 1]);
    app.extract_selected();
    app.pane.marked.clear();
    app.apply(Act::Select(1));
    app.extract_selected();
    assert!(app.status.contains("A_B (3)"), "{}", app.status);
    app.extract_text();
    app.apply(Act::Select(0));
    app.extract_text();
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 5);
    assert!(dir.join("A_B.txt").exists() && dir.join("A_B (2).txt").exists());
}

/// Type and Address and Name Characters are about one row: if the list
/// changes while they're open (the mouse still works), they close rather
/// than change whichever file is there now.
#[test]
fn a_dialog_about_a_file_never_changes_another() {
    let mut app = app_with_disk();
    for n in ["ONE", "TWO", "THREE"] {
        app.add(n.into(), &[1, 8, 0]);
    }
    for (open, set) in [
        (Act::OpenFileProps, Act::SetFileProps),
        (Act::OpenNameChars, Act::SetNameRaw),
    ] {
        app.apply(Act::Select(1));
        app.apply(open);
        app.apply(Act::Select(0));
        app.apply(Act::Delete);
        let before = app.pane.disk.as_ref().unwrap().disk.as_bytes().to_vec();
        app.apply(set);
        let ed = app.pane.disk.as_ref().unwrap();
        assert!(ed.disk.as_bytes() == before, "{}", app.status);
        assert!(app.status.contains("list has changed"), "{}", app.status);
        assert!(app.file_props.is_none() && app.name_edit.is_none());
        app.apply(Act::Undo);
    }
    // And on screen, at the next frame.
    let ctx = egui::Context::default();
    app.apply(Act::Select(1));
    app.apply(Act::OpenFileProps);
    frames(&mut app, &ctx);
    assert!(app.file_props.is_some());
    app.apply(Act::Select(0));
    app.apply(Act::Delete);
    frames(&mut app, &ctx);
    assert!(app.file_props.is_none());
}

/// Saving changes no row, so what's typed in either dialog stays.
#[test]
fn saving_leaves_an_open_dialog_alone() {
    let path = scratch("save-dialog").join("a.d64");
    let mut app = app_with_disk();
    app.add("ONE".into(), &[1, 8, 0]);
    for open in [Act::OpenFileProps, Act::OpenNameChars] {
        app.apply(Act::Select(0));
        app.apply(open);
        app.save_to(path.clone());
        app.drop_stale_dialogs();
        assert!(app.file_props.is_some() != app.name_edit.is_some());
        assert_eq!(app.status, format!("Saved {}", path.display()));
        app.file_props = None;
        app.name_edit = None;
        // One left from an older list still closes.
        app.apply(Act::OpenFileProps);
        app.pane.refresh();
        app.save_to(path.clone());
        app.drop_stale_dialogs();
        assert!(app.file_props.is_none());
    }
}
