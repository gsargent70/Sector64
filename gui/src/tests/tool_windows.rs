//! Tool windows: disk health, sector editor, find, disk map, convert, undelete, hex editor, VICE.

use super::*;

#[test]
fn disk_health_opens_on_a_disk_and_says_why_not_without_one() {
    let mut app = App::default();
    app.apply(Act::Health);
    assert!(app.health.is_none());
    assert_eq!(app.status, "Open a disk image to check its health");

    let mut app = app_with_disk();
    app.add("ONE".into(), &[1, 8, 0]);
    app.apply(Act::Health);
    let report = app.health.as_ref().unwrap();
    assert_eq!(report.worst(), sector64::health::Level::Good);
    assert!(report.protection.is_empty());
}

#[test]
fn vice_load_names_are_typeable_with_wildcards_for_the_rest() {
    let raw = |b: &[u8]| {
        let mut r = [0xA0u8; 16];
        r[..b.len()].copy_from_slice(b);
        r
    };
    assert_eq!(vice_load_name(&raw(b"GAME V1.2")), "game v1.2");
    assert_eq!(vice_load_name(&raw(b"A\"B,C:D")), "a?b?c?d");
    // Shifted letters, graphics and control codes can't be typed.
    assert_eq!(vice_load_name(&raw(&[b'X', 0xC1, 0x5C, 0x0D])), "x???");
    assert_eq!(vice_load_name(&raw(b"")), "*");
    assert_eq!(vice_load_name(&[b'Z'; 16]), "z".repeat(16));
}

#[test]
fn vice_runs_the_selected_program_or_else_the_first() {
    let mut app = app_with_disk();
    assert_eq!(
        app.vice_plan().err().as_deref(),
        Some("there's no program on this disk to run")
    );
    app.add_type = 1; // SEQ
    app.add("NOTES".into(), b"hello");
    app.add_type = 0; // PRG
    app.add("FIRST".into(), b"\x01\x08\x00\x00");
    app.add("SECOND".into(), b"\x01\x1c\x00\x00");
    let i = |app: &App, n: &str| app.pane.nodes.iter().position(|x| x.name == n);
    app.pane.selected = i(&app, "NOTES");
    let p = app.vice_plan().unwrap();
    assert_eq!(p.program.as_deref(), Some("first"));
    assert_eq!((p.file_name.as_str(), p.c128), ("disk.d64", false));
    app.pane.selected = i(&app, "SECOND");
    let p = app.vice_plan().unwrap();
    assert_eq!((p.program.as_deref(), p.c128), (Some("second"), true));

    // From an archive listing, the selected program runs on its own.
    let mut list = App {
        pane: Pane {
            nodes: vec![Node {
                name: "DEMO/1".into(),
                badge: "prg".into(),
                detail: String::new(),
                blocks: 0,
                data: Ok(vec![0x01, 0x08, 0x00]),
                shown: None,
                record_len: 0,
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(list.vice_plan().is_err());
    list.pane.selected = Some(0);
    let p = list.vice_plan().unwrap();
    assert_eq!((p.file_name.as_str(), p.program), ("DEMO_1.prg", None));
}

#[test]
fn vice_is_found_in_the_chosen_folder_or_its_bin() {
    let d = crate::test_temp::dir("s64-vice-find");
    let bin = d.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let exe = bin.join(format!("x128{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&exe, b"").unwrap();
    assert_eq!(find_vice(&["x128"], &d.display().to_string()), Some(exe));
    assert_eq!(
        find_vice(&["no-such-emulator"], &d.display().to_string()),
        None
    );
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn sector_editor_writes_one_undoable_block() {
    let mut app = app_with_disk();
    app.add("PROG".into(), &[0x11; 300]);
    let first = app.pane.map_disk().unwrap().block_map().chains[0][0];
    // Opened from the disk map at the file's first block.
    app.apply(Act::SectorOpen(first.0, first.1));
    assert!(app.windows.is_open(Win::Sector));
    assert_eq!((app.sector.track, app.sector.sector), first);
    app.sector_sync();
    app.sector.place(2);
    app.sector.type_digit(0xA);
    app.sector.type_digit(0x9);
    // Not on the disk until Write.
    let disk = |app: &App| app.pane.disk.as_ref().unwrap().disk.clone();
    assert_eq!(disk(&app).block(first.0, first.1).unwrap()[2], 0x11);
    // Jumping elsewhere is refused while edits are staged.
    app.apply(Act::SectorOpen(18, 0));
    assert_eq!((app.sector.track, app.sector.sector), first);
    app.apply(Act::SectorWrite);
    assert_eq!(
        app.status,
        format!("Wrote track {}, sector {}", first.0, first.1)
    );
    assert_eq!(disk(&app).block(first.0, first.1).unwrap()[2], 0xA9);
    assert!(app.pane.is_dirty());
    let data = app.pane.nodes[0].data.as_ref().unwrap();
    assert_eq!(data[0], 0xA9, "the listing shows the new bytes");

    app.undo();
    assert_eq!(disk(&app).block(first.0, first.1).unwrap()[2], 0x11);
    app.sector_sync();
    assert_eq!(app.sector.buf[2], 0x11, "the editor follows the undo");
}

#[test]
fn sector_editor_drops_edits_for_another_disk_and_is_view_only_on_read_only_ones() {
    let mut app = app_with_disk();
    app.windows.set(Win::Sector, true);
    app.sector_sync();
    // A fresh editor opens on the header block.
    assert_eq!((app.sector.track, app.sector.sector), (18, 0));
    app.sector.type_digit(0);
    assert!(app.sector.modified());

    // A Zip-Code set opens read-only: the staged edits go, Write refuses.
    let dir = scratch("sector");
    for (i, part) in sector64::write_zipcode(&sample_d64())
        .unwrap()
        .iter()
        .enumerate()
    {
        std::fs::write(dir.join(format!("{}!GAME", i + 1)), part).unwrap();
    }
    app.open(&dir.join("1!GAME"));
    app.sector_sync();
    assert!(!app.sector.modified());
    assert_eq!((app.sector.track, app.sector.sector), (18, 0));
    app.sector.type_digit(1);
    app.apply(Act::SectorWrite);
    assert_eq!(
        app.status,
        "This disk is read-only, so its blocks can't be changed"
    );
}

#[test]
fn sector_grid_columns_map_back_to_bytes() {
    for i in 0..16 {
        assert_eq!(sec_byte_at(sec_hex_col(i)), Some(i));
        assert_eq!(sec_byte_at(sec_hex_col(i) + 1), Some(i));
        assert_eq!(sec_byte_at(SEC_TEXT0 + i), Some(i));
    }
    assert_eq!(sec_byte_at(0), None);
    assert_eq!(sec_byte_at(sec_hex_col(7) + 2), None);
    assert_eq!(sec_hex_col(8), sec_hex_col(7) + 4, "gap after the 8th byte");
    assert_eq!(sec_byte_at(SEC_COLS), None);
}

#[test]
fn find_searches_names_and_contents_and_shows_matches() {
    let mut app = app_with_disk();
    app.add("HELLO".into(), b"\x01\x08hello world");
    let mut big = vec![0u8; 600];
    big[300..303].copy_from_slice(&[0xA9, 0x00, 0x8D]);
    big[500..503].copy_from_slice(&[0xA9, 0x07, 0x8D]);
    app.add("CODE".into(), &big);
    app.add("OTHER".into(), b"nothing");

    app.find.query = "HELLO".into();
    app.apply(Act::Find);
    assert_eq!(app.find.hits.len(), 1);
    let h = &app.find.hits[0];
    assert!(h.in_name && h.total == 1 && h.offsets == [2]);
    assert_eq!(app.find.summary, "1 match in 1 file of 3 · 1 file by name");

    app.find.hex = true;
    app.find.query = "A9 ?? 8D".into();
    app.apply(Act::Find);
    assert_eq!(app.find.hits.len(), 1);
    assert_eq!(app.find.hits[0].offsets, [300, 500]);
    assert!(app.find.hits[0].on_disk);

    // Shown in the hex preview...
    app.apply(Act::FindShow(1, 500));
    assert_eq!(app.pane.selected, Some(1));
    assert!(app.preview_mode == PreviewMode::Hex && app.show_preview);
    assert_eq!(app.find.mark, Some((1, 500, 3)));
    assert!(app.find.scroll);

    // ...or in the Sector Editor: offset 500 is block 2, byte 2 + 246.
    app.find.in_sector = true;
    app.apply(Act::FindShow(1, 500));
    let chain = app.pane.map_disk().unwrap().block_map().chains[1].clone();
    assert!(app.windows.is_open(Win::Sector));
    assert_eq!((app.sector.track, app.sector.sector), chain[1]);
    app.sector_sync();
    assert_eq!(app.sector.cursor, 248);
    assert_eq!(&app.sector.buf[248..251], &[0xA9, 0x07, 0x8D]);

    // Bad patterns explain themselves; a changed list is noticed.
    app.find.query = "A9 0".into();
    app.apply(Act::Find);
    assert!(app.find.summary.starts_with('⚠') && app.find.hits.is_empty());
    app.find.query = "8D".into();
    app.apply(Act::Find);
    app.pane.selected = Some(0);
    app.delete();
    app.find.in_sector = false;
    app.apply(Act::FindShow(1, 302));
    assert_eq!(
        app.status,
        "The listing has changed since the search; search again"
    );
}

#[test]
fn disk_map_is_rebuilt_after_edits_and_covers_read_only_disks() {
    let mut app = app_with_disk();
    app.pane.map_cache = app.pane.map_disk().map(Disk::block_map);
    assert_eq!(app.pane.map_cache.as_ref().unwrap().files.len(), 0);
    app.add("NEW".into(), &[1u8; 600]);
    assert!(app.pane.map_cache.is_none(), "an edit drops the stale map");
    let map = app.pane.map_disk().unwrap().block_map();
    assert_eq!(map.blocks_of(0).len(), 3);
    app.pane.map_cache = Some(map);
    app.undo();
    assert!(app.pane.map_cache.is_none(), "undo drops it too");

    // A Zip-Code set opens read-only but still has a map.
    let dir = scratch("map");
    for (i, part) in sector64::write_zipcode(&sample_d64())
        .unwrap()
        .iter()
        .enumerate()
    {
        std::fs::write(dir.join(format!("{}!GAME", i + 1)), part).unwrap();
    }
    app.open(&dir.join("1!GAME"));
    assert!(app.pane.disk.is_none() && app.pane.read_only_disk);
    let map = app
        .pane
        .map_disk()
        .expect("read-only disk is mapped")
        .block_map();
    assert_eq!(map.files[0].name, "HELLO");
    // A file that can't be opened leaves the pane as it was.
    app.open(&dir.join("missing.d64"));
    assert!(
        app.status.starts_with("Error: missing.d64 isn't there"),
        "{}",
        app.status
    );
    assert!(app.pane.map_disk().is_some() && app.pane.read_only_disk);
    // Starting a new archive leaves nothing to map.
    app.apply(Act::NewArchive);
    assert!(app.pane.map_disk().is_none());
}

#[test]
fn disk_map_tooltips_and_summary() {
    let mut disk = Disk::format("TIPS", "01");
    disk.write_file("GAME", FileType::Prg, &[1u8; 600]).unwrap();
    let map = disk.block_map();
    let (t, s) = map.chains[0][1];
    assert_eq!(
        block_tooltip(&map, t, s),
        format!("Track {t}, sector {s}\n\"GAME\" PRG · block 2 of 3")
    );
    assert_eq!(
        block_tooltip(&map, 18, 0),
        "Track 18, sector 0\nDOS: header, BAM or directory"
    );
    assert_eq!(block_tooltip(&map, 35, 0), "Track 35, sector 0\nFree");
    assert_eq!(block_tooltip(&map, 99, 0), "");
    assert_eq!(
        map_summary(&map),
        "683 blocks · 3 in files · 2 DOS · 678 free"
    );

    // Point a second file's start at GAME's last block: both claim it.
    disk.write_file("COPY", FileType::Seq, &[2u8; 10]).unwrap();
    let mut bytes = disk.as_bytes().to_vec();
    let dir_off = (17 * 21 + 1) * 256; // track 18, sector 1
    let (lt, ls) = map.chains[0][2];
    bytes[dir_off + 32 + 3] = lt;
    bytes[dir_off + 32 + 4] = ls;
    let map = Disk::load(bytes).unwrap().block_map();
    let tip = block_tooltip(&map, lt, ls);
    assert!(
        tip.contains("⚠ also used by \"COPY\" SEQ · block 1 of 1"),
        "{tip}"
    );
    assert!(map_summary(&map).ends_with("· 1 allocated but unused · 1 in conflict"));
}

#[test]
fn convert_reports_what_went_across_and_what_did_not() {
    use sector64::convert::{convert_disk, convert_files, Target};
    let mut app = app_with_disk();
    app.add_type = 1; // SEQ
    app.add("NOTES".into(), b"text");
    app.add_type = 0;
    app.add("GAME".into(), &[1, 8, 0]);
    app.apply(Act::AddSeparator);
    let disk = &app.pane.disk.as_ref().unwrap().disk;
    let c = convert_disk(disk, Target::T64).unwrap();
    assert_eq!(
        convert_report("x.t64", &c),
        "Converted to x.t64: 2 files, 1 separator line(s) left out; SEQ and USR files are \
         PRG in a T64 (LNX and LBR keep the type)"
    );
    assert_eq!(
        convert_report("x.d81", &convert_disk(disk, Target::D81).unwrap()),
        "Converted to x.d81: 3 files"
    );

    // From a listing: an unreadable member is set aside with its reason.
    let mut nodes = std::mem::take(&mut app.pane.nodes);
    // (The separator went first: nothing was selected.)
    nodes[1].data = Err("bad crunch".into());
    nodes[2].badge = "lha".into(); // no type recorded: becomes a PRG
    let (files, unreadable) = listed_files(&nodes);
    assert_eq!(
        unreadable,
        [("NOTES".to_string(), "bad crunch".to_string())]
    );
    assert_eq!(
        files.iter().map(|f| f.kind).collect::<Vec<_>>(),
        ["del", "prg"]
    );
    let mut c = convert_files("LIST", &files, Target::Lnx);
    c.skipped.splice(0..0, unreadable);
    let report = convert_report("x.lnx", &c);
    assert!(
        report.ends_with("; cannot convert \"NOTES\" (bad crunch)"),
        "{report}"
    );
    assert!(ToastKind::of(&report) == ToastKind::Error);
}

#[test]
fn sector_editor_types_text_and_finds_on_the_disk() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let mut app = app_with_disk();
    app.add("NOTES".into(), b"xxxxxxxxxx A SECRET WORD xxxxxxxxxx");
    app.windows.set(Win::Sector, true);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 800.0));
    let frame = |app: &mut App, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| app.frame_ui(ctx))
    };
    let mut out = frame(&mut app, vec![]);
    for _ in 0..3 {
        out = frame(&mut app, vec![]);
    }
    let texts = drawn_texts(&out);
    assert!(texts.iter().any(|(t, _)| t == "Find next"));

    // Click byte 2 of row $10 in the text column, then type.
    // Row $10's offset label, at grid column 0: the leftmost "10" (a byte
    // of $10 is drawn as "10" too).
    let label = texts
        .iter()
        .filter(|(t, _)| t == "10")
        .map(|(_, r)| *r)
        .min_by(|a, b| a.min.x.total_cmp(&b.min.x))
        .unwrap();
    // A grid column is one glyph of the monospace font (the ink of "10" is
    // narrower than its two cells).
    // The editor shrinks its font to fit the grid on screen; do the same.
    let mut font = egui::TextStyle::Monospace.resolve(&ctx.style());
    let full = ctx.fonts(|f| f.glyph_width(&font, '0'));
    let fit = (screen.width() - 80.0) / (SEC_COLS as f32 * full);
    if fit < 1.0 {
        font.size = (font.size * fit).floor().max(7.0);
    }
    let cw = ctx.fonts(|f| f.glyph_width(&font, '0'));
    let at = egui::pos2(
        label.min.x + (SEC_TEXT0 as f32 + 2.5) * cw,
        label.center().y,
    );
    let click = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(&mut app, vec![egui::Event::PointerMoved(at)]);
    let _ = frame(&mut app, vec![click(true)]);
    let _ = frame(&mut app, vec![click(false)]);
    assert!(app.sector.text_mode, "the text column was clicked");
    assert_eq!(app.sector.cursor, 0x12);
    let _ = frame(&mut app, vec![egui::Event::Text("Hi!".into())]);
    assert_eq!(&app.sector.buf[0x12..0x15], b"HI!");
    assert_eq!(app.sector.cursor, 0x15);
    app.sector.revert();

    // Find goes to the file's block and highlights the match.
    app.sector.find_query = "secret".into();
    let d = &app.pane.disk.as_ref().unwrap().disk;
    app.sector.find_next(d);
    let notes = d.find_entry("NOTES").unwrap().unwrap();
    let h = app.sector.found.expect("found");
    assert_eq!(
        (h.track, h.sector, h.at),
        (notes.first_track, notes.first_sector, 2 + 13)
    );
    assert!(app.sector.in_match(15) && app.sector.in_match(20));
    let out = frame(&mut app, vec![]);
    assert!(
        drawn_texts(&out)
            .iter()
            .any(|(t, _)| t.starts_with("Found at track")),
        "the search says where"
    );
}

#[test]
fn run_in_vice_plays_a_sid_tune_in_vsid_wherever_it_is_listed() {
    // A .sid opened on its own.
    let dir = scratch("vsid");
    let path = dir.join("tiny.sid");
    std::fs::write(&path, tiny_sid()).unwrap();
    let mut app = App::default();
    app.open(&path);
    app.pane.selected = Some(0);
    let p = app.vice_plan().unwrap();
    assert!(p.sid && !p.c128 && p.program.is_none());
    assert_eq!(p.file_name, "Tiny Tune.sid");
    assert_eq!(vice_names(&p), ["vsid"]);

    // A tune stored on a disk plays on its own; a program there still
    // starts the disk in the C64 emulator.
    let mut app = app_with_disk();
    app.add_type = 1; // SEQ, as SID files are often kept on disks
    app.add("MY TUNE".into(), &tiny_sid());
    app.add_type = 0;
    app.add("GAME".into(), &[0x01, 0x08, 0, 0]);
    app.pane.selected = Some(0);
    let p = app.vice_plan().unwrap();
    assert!(p.sid, "the selected tune");
    assert_eq!(p.file_name, "MY TUNE.sid");
    app.pane.selected = Some(1);
    let p = app.vice_plan().unwrap();
    assert!(!p.sid && p.program.as_deref() == Some("game"));
    assert_eq!(vice_names(&p), ["x64sc", "x64"]);

    // A damaged header isn't sent to the player.
    let mut list = App {
        pane: Pane {
            nodes: vec![Node {
                name: "BROKEN".into(),
                badge: "sid".into(),
                detail: String::new(),
                blocks: 0,
                data: Ok(b"PSID".to_vec()),
                shown: None,
                record_len: 0,
            }],
            selected: Some(0),
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        list.vice_plan().err().as_deref(),
        Some("that SID file's header is damaged")
    );
    list.pane.nodes[0].data = Ok(tiny_sid());
    assert!(list.vice_plan().unwrap().sid);
}

#[test]
fn undelete_window_lists_scratched_files_and_brings_one_back() {
    let mut app = app_with_disk();
    app.add_type = 1; // SEQ
    app.add("NOTES".into(), b"text kept on the disk");
    app.add_type = 0;
    app.add("GAME".into(), &[1, 8, 0]);
    app.pane.selected = Some(0);
    app.apply(Act::Delete);
    assert_eq!(app.pane.nodes.len(), 1);

    app.windows.set(Win::Undelete, true);
    let ctx = egui::Context::default();
    let mut out = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
    for _ in 0..2 {
        out = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
    }
    let texts = drawn_texts(&out);
    for want in ["UNDELETE", "\"NOTES\"", "1 BLK", "Undelete", "SEQ"] {
        assert!(texts.iter().any(|(t, _)| t == want), "{want:?} isn't drawn");
    }

    app.undelete_type = 1; // SEQ
    app.apply(Act::Undelete(0));
    assert_eq!(app.status, "Undeleted \"NOTES\" as SEQ");
    let names: Vec<_> = app
        .pane
        .nodes
        .iter()
        .map(|n| (n.name.as_str(), n.badge.as_str()))
        .collect();
    assert_eq!(names, [("NOTES", "seq"), ("GAME", "prg")]);
    assert_eq!(
        app.pane.nodes[0].data.as_deref(),
        Ok(&b"text kept on the disk"[..])
    );
    app.apply(Act::Undo);
    assert_eq!(app.pane.nodes.len(), 1, "Undo scratches it again");

    // Esc closes the window.
    let esc = egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = ctx.run(
        egui::RawInput {
            events: vec![esc],
            ..Default::default()
        },
        |ctx| app.frame_ui(ctx),
    );
    assert!(!app.windows.is_open(Win::Undelete));
}

#[test]
fn the_directory_exports_as_petscii_text_and_a_picture() {
    let mut app = app_with_disk();
    app.add("HELLO".into(), b"\x01\x08hi");
    let dir = crate::test_temp::dir("s64-dirx");
    std::fs::create_dir_all(&dir).unwrap();

    app.export_directory(DirExport::Petscii, &dir.join("d.seq"));
    let seq = std::fs::read(dir.join("d.seq")).unwrap();
    assert!(
        seq.starts_with(b"0 \x12\"UNDO TEST       \" UT 2A\r1    \"HELLO\""),
        "{seq:?}"
    );

    app.export_directory(DirExport::Text, &dir.join("d.txt"));
    let text = std::fs::read_to_string(dir.join("d.txt")).unwrap();
    assert!(
        text.contains("\"HELLO\"") && text.contains("BLOCKS FREE."),
        "{text}"
    );

    // The picture is drawn in the C64 font: C64 Pro Mono or the built-in one.
    app.export_directory(DirExport::Png, &dir.join("d.png"));
    {
        let png = std::fs::read(dir.join("d.png")).unwrap();
        // To look at it: S64_KEEP_PNG=/some/file.png.
        if let Ok(keep) = std::env::var("S64_KEEP_PNG") {
            std::fs::write(keep, &png).unwrap();
        }
        let dec = png::Decoder::new(std::io::Cursor::new(png));
        let reader = dec.read_info().unwrap();
        let info = reader.info();
        // 40 columns and a 4-character border each side, 2 pixels a pixel;
        // the header, one file, blocks free and READY., plus the border.
        assert_eq!((info.width, info.height), ((40 + 8) * 16, (4 + 8) * 16));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_hex_editor_writes_a_file_back_as_one_undo_step() {
    let mut app = app_with_disk();
    let data: Vec<u8> = [1, 8].into_iter().chain(0..100).collect();
    app.add("CODE".into(), &data);
    app.add("OTHER".into(), &[1, 8, 9]);
    app.apply(Act::Select(0));
    app.apply(Act::HexEdit);
    assert!(app.windows.is_open(Win::Hex));
    let h = app.hex.as_mut().unwrap();
    assert!(h.is_prg && h.address(2) == Some(0x0801));
    h.place(2);
    h.type_digit(0xE);
    h.type_digit(0xA);
    h.place(h.buf.len());
    h.type_char('Z');
    app.apply(Act::HexWrite);
    assert_eq!(app.status, "Wrote 103 bytes to \"CODE\"");
    let mut want = data.clone();
    want[2] = 0xEA;
    want.push(b'Z');
    assert_eq!(app.pane.nodes[0].data.as_deref(), Ok(&want[..]));
    assert!(!app.hex.as_ref().unwrap().modified());
    assert!(app.pane.disk.as_ref().unwrap().dirty);

    // The main Undo takes the write back, and the editor follows.
    app.apply(Act::Undo);
    app.hex_sync();
    assert_eq!(app.pane.nodes[0].data.as_deref(), Ok(&data[..]));
    assert_eq!(app.hex.as_ref().unwrap().buf, data);

    // Drawn, it fits the window and shows the PRG's addresses.
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    app.hex.as_mut().unwrap().place(0x12);
    let out = frames(&mut app, &ctx);
    let texts = drawn_texts(&out);
    let has = |want: &str| texts.iter().any(|(t, _)| t.contains(want));
    assert!(has("HEX EDITOR") && has("\"CODE\""), "{texts:?}");
    assert!(has("address $0811"), "{texts:?}");
    for (t, r) in texts.iter().filter(|(t, _)| !t.trim().is_empty()) {
        assert!(r.right() <= 1280.0 && r.bottom() <= 800.0, "{t:?} at {r:?}");
    }

    // A file deleted from the pane can't be written.
    let h = app.hex.as_mut().unwrap();
    h.place(2);
    h.type_char('Q');
    app.apply(Act::Select(0));
    app.apply(Act::Delete);
    app.hex_sync();
    assert!(app.hex.as_ref().unwrap().lost);
    app.apply(Act::HexWrite);
    assert_eq!(app.status, "\"CODE\" isn't in this pane any more");
    // With those edits unwritten, another file doesn't replace them.
    app.apply(Act::Select(0));
    app.apply(Act::HexEdit);
    assert!(app
        .status
        .starts_with("Write or revert the changes to \"CODE\""));
    app.hex.as_mut().unwrap().revert();
    app.apply(Act::HexEdit);
    assert_eq!(app.hex.as_ref().unwrap().name, "OTHER");
}

#[test]
fn the_hex_editor_refuses_a_locked_file_and_edits_a_new_archive() {
    let mut app = app_with_disk();
    app.add("LOCKED".into(), &[1, 8, 1]);
    app.apply(Act::Select(0));
    app.apply(Act::ToggleLock);
    app.apply(Act::HexEdit);
    app.hex.as_mut().unwrap().type_digit(0);
    app.apply(Act::HexWrite);
    assert!(app.status.contains("locked"), "{}", app.status);
    assert_eq!(app.pane.nodes[0].data.as_deref(), Ok(&[1, 8, 1][..]));

    let mut app = App::default();
    app.apply(Act::NewArchive);
    app.add("ONE".into(), &[1, 8, 1]);
    app.apply(Act::Select(0));
    app.apply(Act::HexEdit);
    let h = app.hex.as_mut().unwrap();
    h.place(2);
    h.delete();
    app.apply(Act::HexWrite);
    assert_eq!(app.pane.archive.as_ref().unwrap()[0].data, [1, 8]);
    app.apply(Act::Undo);
    assert_eq!(app.pane.archive.as_ref().unwrap()[0].data, [1, 8, 1]);
}

#[test]
fn the_disk_map_marks_blocks_used_or_free_as_undo_steps() {
    let mut app = app_with_disk();
    app.add("FILE".into(), &[1, 8, 1]);
    let blocks_free = |app: &App| app.pane.disk.as_ref().unwrap().disk.blocks_free().unwrap();
    let before = blocks_free(&app);
    app.apply(Act::BamSet(1, 0, true));
    assert_eq!(app.status, "Marked track 1, sector 0 used in the BAM");
    assert_eq!(blocks_free(&app), before - 1);
    assert_eq!(app.pane.undo.len(), 2);
    app.apply(Act::Undo);
    assert_eq!(blocks_free(&app), before);

    // Freeing a file's block says who still uses it.
    let map = app.pane.disk.as_ref().unwrap().disk.block_map();
    let (t, s) = map.chains[0][0];
    app.apply(Act::BamSet(t, s, false));
    assert!(
        app.status
            .ends_with("\"FILE\" still uses it, so a new file could overwrite it"),
        "{}",
        app.status
    );
    assert_eq!(blocks_free(&app), before + 1);

    // The DOS's blocks stay used.
    app.apply(Act::BamSet(18, 0, false));
    assert!(app.status.contains("the DOS's own"), "{}", app.status);
    assert_eq!(blocks_free(&app), before + 1);

    // Drawn with Edit BAM on, the map says what a click does.
    app.windows.set(Win::Map, true);
    app.map_bam_edit = true;
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let texts = drawn_texts(&frames(&mut app, &ctx));
    assert!(texts.iter().any(|(t, _)| t == "Edit BAM"), "{texts:?}");
    assert!(texts
        .iter()
        .any(|(t, _)| t.starts_with("Click a block to mark it used or free")));
}

/// DISK-16: the open file's checksums, and its name in the DAT chosen.
#[test]
fn identify_names_the_open_file_from_a_dat() {
    let dir = scratch("identify");
    let path = dir.join("mystery.d64");
    let disk = Disk::format("MYSTERY", "MY");
    std::fs::write(&path, disk.as_bytes()).unwrap();
    let sums = sector64::dat::Sums::of(disk.as_bytes());
    let dat = dir.join("c64.dat");
    let listing = |name: &str, crc: &str| {
        format!("clrmamepro (\n name \"C64 disks\"\n)\ngame (\n name \"{name}\"\n rom ( name \"{name}.d64\" size 174848 crc {crc} )\n)\n")
    };
    std::fs::write(&dat, listing("Known Game (1985)", &sums.crc32_hex())).unwrap();

    let ctx = egui::Context::default();
    let mut app = App::new(&[], None);
    app.apply(Act::Identify);
    assert!(app.identify.is_none());
    assert_eq!(app.status, "Open a file to identify it");
    let mut app = App::new(&[path.display().to_string()], None);
    finish_loading(&mut app);
    app.apply(Act::Identify);
    let shown = |app: &mut App| -> Vec<String> {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.identify.as_ref().unwrap().answer.is_none() {
            assert!(std::time::Instant::now() < until, "it never answered");
            std::thread::sleep(std::time::Duration::from_millis(10));
            let _ = frames(app, &ctx);
        }
        let out = frames(app, &ctx);
        drawn_texts(&out).into_iter().map(|(t, _)| t).collect()
    };
    let has = |texts: &[String], what: &str| texts.iter().any(|t| t.contains(what));
    // With no DAT, the checksums.
    let texts = shown(&mut app);
    assert!(has(&texts, &sums.sha1_hex()) && has(&texts, &sums.md5_hex()));
    assert!(has(&texts, "Choose a DAT file"));
    assert!(!has(&texts, "Not in the DAT"));

    app.use_dat(&dat);
    let texts = shown(&mut app);
    assert!(has(&texts, "✓ Known Game (1985).d64"), "{texts:?}");
    assert!(has(&texts, "listed in C64 disks"));
    // The DAT is remembered.
    let mut store = MemStorage::default();
    eframe::App::save(&mut app, &mut store);
    assert_eq!(
        App::new(&[], Some(&store)).dat_path,
        dat.display().to_string()
    );

    std::fs::write(&dat, listing("Other", "00000000")).unwrap();
    app.identify();
    assert!(has(&shown(&mut app), "Not in the DAT"));
    app.use_dat(&path);
    let texts = shown(&mut app);
    assert!(has(&texts, "isn't a DAT file"), "{texts:?}");
    assert!(!has(&texts, "Not in the DAT"));
    click_text(&ctx, &mut app, "Forget");
    assert!(app.dat_path.is_empty());
    assert!(has(&shown(&mut app), "Choose a DAT file"));
}

/// Export for a Device copies a folder on its own thread, reports what it
/// left out, and remembers its choices.
#[test]
fn export_copies_a_folder_for_a_device() {
    let dir = scratch("export");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("in/sub")).unwrap();
    let image = Disk::format("ONE", "01").image_bytes().to_vec();
    std::fs::write(dir.join("in/one.d64"), &image).unwrap();
    std::fs::write(dir.join("in/sub/two.d64"), &image).unwrap();
    std::fs::write(dir.join("in/bad.d64"), b"short").unwrap();

    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let mut app = app_with_disk();
    app.pane.opened_path = Some(dir.join("in/one.d64").display().to_string());
    app.apply(Act::Export);
    assert!(app.is_open(Win::Export));
    assert_eq!(app.export.from, dir.join("in").display().to_string());
    app.export.to = dir.join("out").display().to_string();
    app.export.device = sector64::device::Device::Pi1541;
    app.export.start();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut texts = Vec::new();
    while app.export.busy() || texts.is_empty() {
        assert!(std::time::Instant::now() < until);
        let out = frames(&mut app, &ctx);
        if !app.export.busy() {
            texts = drawn_texts(&out).into_iter().map(|(t, _)| t).collect();
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let counts = "2 written, 0 there already, 1 left out";
    assert_eq!(app.status, format!("Exported for Pi1541: {counts}"));
    assert!(texts.iter().any(|t| *t == format!("Done: {counts}.")));
    assert!(texts.iter().any(|t| t.starts_with("bad.d64 was left out")));
    assert!(std::fs::read(dir.join("out/1541/sub/two.d64")).unwrap() == image);

    let saved = app.export.saved();
    let mut again = App::default();
    again.export.restore(saved.clone());
    assert_eq!(again.export.saved(), saved);

    // Esc closes the window; a folder that's gone is said plainly.
    app.esc_closes_front_window();
    assert!(!app.is_open(Win::Export));
    std::fs::remove_dir_all(&dir).unwrap();
    app.export.start();
    while app.export.busy() {
        assert!(std::time::Instant::now() < until);
        frames(&mut app, &ctx);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        app.status.starts_with("Export failed: there's no folder"),
        "{}",
        app.status
    );
}

/// The second program runs in the VICE the first one opened, and nobody
/// else can get at that VICE. Needs `x64sc`; skipped without it.
#[cfg(unix)]
#[test]
fn a_second_run_uses_the_vice_thats_open() {
    use std::os::unix::fs::PermissionsExt as _;
    let Some(real) = find_vice(&["x64sc"], "") else {
        eprintln!("skipping: x64sc (VICE) not found on PATH");
        return;
    };
    // A stand-in that runs the real one with no window or sound, and its own
    // settings. (Not with `-logfile`: VICE 3.10 often crashes as it starts.)
    let dir = scratch("vice-reuse");
    let fake = dir.join("x64sc");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\ncd '{0}'\necho \"$@\" >>args\nunset DISPLAY WAYLAND_DISPLAY\n\
             export HOME='{0}' XDG_CONFIG_HOME='{0}' XDG_STATE_HOME='{0}'\n\
             exec '{1}' -console -sounddev dummy -warp \"$@\"\n",
            dir.display(),
            real.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();

    let ctx = egui::Context::default();
    let mut app = app_with_disk();
    app.vice_dir = dir.display().to_string();
    app.add("FIRST".into(), b"\x01\x08\x00\x00");
    app.add("SECOND".into(), b"\x01\x08\x00\x00");
    let started = || {
        let args = std::fs::read_to_string(dir.join("args")).unwrap_or_default();
        args.lines().count()
    };
    let run = |app: &mut App, row: usize, vices: usize| {
        app.pane.selected = Some(row);
        app.run_vice();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while started() < vices {
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        while !app.vice_asks.is_empty() {
            assert!(std::time::Instant::now() < until);
            frames(app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    run(&mut app, 0, 1);
    assert_eq!(app.status, "Running \"FIRST\" in VICE (C64)");
    run(&mut app, 1, 1);
    let (status, runs) = (app.status.clone(), app.vice_runs.len());
    let args = std::fs::read_to_string(dir.join("args")).unwrap();
    let port = args.split("127.0.0.1:").nth(1).unwrap();
    let port: u16 = port.split_whitespace().next().unwrap().parse().unwrap();
    let open_port = std::net::TcpStream::connect(("127.0.0.1", port)).is_ok();
    let folders = app.vice_runs[0].dirs.clone();

    // With that VICE gone, the next run starts another.
    let stop = |app: &mut App, i: usize| {
        let child = &mut app.vice_runs[i].child;
        child.kill().unwrap();
        child.wait().unwrap();
    };
    stop(&mut app, 0);
    run(&mut app, 0, 2);
    let after = (app.status.clone(), app.vice_runs.len());
    let cleaned = folders.iter().all(|d| !d.exists());
    // And each has its own when Settings says so.
    app.vice_each_new = true;
    run(&mut app, 1, 3);
    let each = app.vice_runs.len();
    for i in 0..each {
        stop(&mut app, i);
        app.vice_runs[i].remove_dirs();
    }
    let args = std::fs::read_to_string(dir.join("args")).unwrap();

    assert_eq!(status, "Running \"SECOND\" in the VICE that's open (C64)");
    assert_eq!((runs, folders.len()), (1, 2));
    assert!(!open_port, "the port is closed once Sector64 is connected");
    assert_eq!(after, ("Running \"FIRST\" in VICE (C64)".into(), 1));
    assert!(cleaned, "a closed VICE's folders are removed");
    assert_eq!(each, 2);
    assert_eq!(args.lines().count(), 3);
    assert!(!args.lines().last().unwrap().contains("monitor"), "{args}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Collection window catalogs a folder, finds a file by name, opens its
/// disk with the file selected, and has the catalog again the next time.
#[test]
fn a_collection_is_searched_and_its_files_opened() {
    use collection_ui::View;
    let dir = scratch("collection");
    let app_file = dir.join("settings/collection.s64cat");
    std::fs::create_dir_all(dir.join("c64/new")).unwrap();
    let mut d = Disk::format("GAMES", "01");
    for name in ["LOADER", "ELITE", "HISCORES"] {
        d.write_file(name, FileType::Prg, name.as_bytes()).unwrap();
    }
    for name in ["c64/games.d64", "c64/new/copy.d64"] {
        std::fs::write(dir.join(name), d.as_bytes()).unwrap();
    }
    std::fs::write(dir.join("c64/bad.d64"), b"short").unwrap();

    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let settle = |app: &mut App| -> Vec<String> {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            assert!(std::time::Instant::now() < until);
            let out = frames(app, &ctx);
            if !app.collection.busy() && app.loading.is_none() {
                return drawn_texts(&out).into_iter().map(|t| t.0).collect();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let mut app = App::default();
    app.collection.file = dir.join("settings/collection.s64cat");
    app.apply(Act::Collection);
    settle(&mut app);
    app.collection.folder = dir.join("c64").display().to_string();
    app.collection.update();
    app.collection.query = "elite".into();
    let texts = settle(&mut app);
    let summary = "3 images, 6 files, 1 can't be read. Updated: 3 read, 0 gone";
    assert!(texts.iter().any(|t| t == summary), "{texts:?}");
    let list = |app: &App| -> Vec<String> {
        let rows = app.collection.rows.iter();
        rows.map(|r| r.text.replace('\\', "/")).collect()
    };
    assert_eq!(
        list(&app),
        [
            "ELITE            prg      5  games.d64",
            "ELITE            prg      5  new/copy.d64"
        ]
    );

    // Opened from the list: the window goes, and the file is selected.
    click_text(&ctx, &mut app, "ELITE            prg      5  games.d64");
    click_text(&ctx, &mut app, "Open");
    settle(&mut app);
    assert!(!app.is_open(Win::Collection));
    let chosen = app.pane.selected.map(|i| app.pane.nodes[i].name.as_str());
    assert_eq!(chosen, Some("ELITE"), "{}", app.status);

    // The next time Sector64 starts, the catalog is there.
    let mut app = App::default();
    app.collection.file = dir.join("settings/collection.s64cat");
    app.collection.view = View::SameImages;
    app.apply(Act::Collection);
    settle(&mut app);
    assert_eq!(app.collection.folder, dir.join("c64").display().to_string());
    assert_eq!(
        list(&app),
        [
            "2 with the same 3 files:",
            "  games.d64",
            "  new/copy.d64 (identical to the first)"
        ]
    );
    app.collection.view = View::SameFiles;
    settle(&mut app);
    assert_eq!(app.collection.rows.len(), 9);
    app.collection.view = View::Unread;
    settle(&mut app);
    assert!(list(&app)[0].starts_with("bad.d64: "), "{:?}", list(&app));

    // Its drive unplugged: said, and the catalog kept.
    std::fs::rename(dir.join("c64"), dir.join("away")).unwrap();
    app.collection.update();
    settle(&mut app);
    assert!(matches!(&app.collection.said, Some(Err(e)) if e.contains("cannot read")));
    assert_eq!(app.collection.rows.len(), 1);

    // Another folder takes its place only when there's something in it.
    let saved = || std::fs::read_to_string(&app_file).unwrap();
    let before = saved();
    std::fs::create_dir(dir.join("empty")).unwrap();
    app.collection.folder = dir.join("empty").display().to_string();
    app.collection.update();
    settle(&mut app);
    assert!(matches!(&app.collection.said, Some(Err(_))));
    assert!(saved() == before);
    assert_eq!(app.collection.folder, dir.join("c64").display().to_string());

    // A catalog that can't be read is put by, not written over.
    std::fs::write(&app_file, "sector64-catalog 9\nfrom the future\n").unwrap();
    let mut app = App::default();
    app.collection.file = app_file.clone();
    app.apply(Act::Collection);
    settle(&mut app);
    assert!(matches!(&app.collection.said, Some(Err(e)) if e.contains("newer Sector64")));
    app.collection.folder = dir.join("away").display().to_string();
    app.collection.update();
    settle(&mut app);
    assert!(saved().contains("ELITE"));
    let old = std::fs::read_to_string(app_file.with_extension("old")).unwrap();
    assert!(old.contains("from the future"));
}

/// Several runs on their way at once: each answer belongs to the VICE that
/// was asked, and what one turns down goes to the other that's open.
#[cfg(unix)]
#[test]
fn answers_belong_to_the_vice_that_was_asked() {
    let dir = scratch("vice_answers");
    let exe = PathBuf::from("/no/such/x64sc");
    let start = |n: usize| {
        Box::new(ViceStart {
            plan: VicePlan {
                file_name: String::new(),
                program: None,
                c128: false,
                sid: false,
                what: format!("GAME {n}"),
            },
            exe: exe.clone(),
            dir: dir.join(n.to_string()),
            target: format!("game{n}").into(),
        })
    };
    let run = |line| ViceRun {
        child: std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap(),
        exe: exe.clone(),
        dirs: vec![],
        line: Some(line),
    };
    let ctx = egui::Context::default();
    let mut app = App::default();
    let (line, first) = ViceLine::fake();
    app.vice_runs.push(run(line));
    for n in 1..=3 {
        app.send_vice(start(n));
    }
    let (line, second) = ViceLine::fake();
    app.vice_runs.push(run(line));
    let asked: Vec<_> = first.try_iter().collect();
    assert_eq!(asked.len(), 3);
    asked[0].1.send(true).unwrap();
    asked[1].1.send(false).unwrap();
    asked[2].1.send(false).unwrap();
    app.poll_vice(&ctx);
    let sent: Vec<_> = second.try_iter().collect();
    assert_eq!(app.vice_runs[0].dirs, [dir.join("1")]);
    assert!(app.vice_runs[0].line.is_none() && app.vice_runs[1].line.is_some());
    let names: Vec<_> = sent.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(names, ["game2", "game3"]);
    sent.iter().for_each(|s| s.1.send(true).unwrap());
    app.poll_vice(&ctx);
    assert_eq!(app.vice_runs[1].dirs, [dir.join("2"), dir.join("3")]);
    assert_eq!(app.vice_runs.len(), 2);
    for r in &mut app.vice_runs {
        r.child.kill().unwrap();
        r.child.wait().unwrap();
        r.dirs.clear();
    }
}

/// Hand test 30: on a small screen and a large one, the Disk Health
/// window fits on the screen, the verdict is the first thing in it, and
/// Close can be reached; Esc closes it (`esc_closes_every_window_…`).
#[test]
fn disk_health_fits_small_and_large_screens_with_the_verdict_first() {
    // A D64 with read errors in its error table, for a long report.
    let mut d = Disk::format("ERRORS", "ER");
    d.write_file("GAME", FileType::Prg, &[7; 20000]).unwrap();
    let mut bytes = d.as_bytes().to_vec();
    let mut errors = vec![1u8; 683];
    for (i, e) in errors.iter_mut().enumerate().skip(30).step_by(17) {
        *e = [20, 21, 22, 23, 27][i % 5];
    }
    bytes.extend(errors);
    for size in [egui::vec2(480.0, 360.0), egui::vec2(1600.0, 1000.0)] {
        let mut app = App {
            pane: Pane {
                disk: Some(EditDisk {
                    disk: Disk::load(bytes.clone()).unwrap(),
                    path: None,
                    dirty: false,
                }),
                ..Default::default()
            },
            ..Default::default()
        };
        app.pane.refresh();
        app.apply(Act::Health);
        let report = app.health.as_ref().unwrap();
        assert!(
            !report.protection.is_empty(),
            "the report has a verdict to give"
        );
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let mut out = None;
        for _ in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            out = Some(ctx.run(input, |ctx| app.frame_ui(ctx)));
        }
        let window = ctx
            .memory(|m| m.area_rect(egui::Id::new("DISK HEALTH")))
            .expect("the Disk Health window");
        assert!(screen.contains_rect(window), "{window:?} on {size:?}");
        let texts: Vec<(String, egui::Rect)> = drawn_texts(&out.unwrap())
            .into_iter()
            .filter(|(_, r)| window.contains_rect(*r))
            .collect();
        let title = texts.iter().find(|(t, _)| t == "DISK HEALTH").unwrap().1;
        let first = texts
            .iter()
            .filter(|(_, r)| r.min.y > title.max.y)
            .min_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
            .unwrap();
        assert_eq!(first.0, "SIGNS OF COPY PROTECTION", "on {size:?}");
        let close = texts.iter().find(|(t, _)| t == "Close");
        assert!(close.is_some(), "Close is on screen at {size:?}");
    }
}

/// A 1280 × 800 frame of the whole window with `events`.
fn big_frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| app.frame_ui(ctx))
}

/// The quickest of ten frames, after three to settle: what a frame costs
/// when nothing else gets in the way.
fn fastest_frame(ctx: &egui::Context, app: &mut App) -> std::time::Duration {
    for _ in 0..3 {
        big_frame(ctx, app, vec![]);
    }
    (0..10)
        .map(|_| {
            let t = std::time::Instant::now();
            big_frame(ctx, app, vec![]);
            t.elapsed()
        })
        .min()
        .unwrap()
}

/// `size` bytes, and the same with every byte changed.
fn two_versions(size: usize) -> (Vec<u8>, Vec<u8>) {
    let a: Vec<u8> = (0..size).map(|i| (i * 7 % 251) as u8).collect();
    let b = a.iter().map(|x| x ^ 0x55).collect();
    (a, b)
}

/// Compare's byte view of two versions of a `size`-byte file.
fn comparing(size: usize) -> (App, egui::Context) {
    let (a, b) = two_versions(size);
    let mut app = app_with_disk();
    app.dual = true;
    app.add("BIG".into(), &a);
    app.apply(Act::FocusOther);
    app.apply(Act::Create);
    app.add("BIG".into(), &b);
    app.windows.set(Win::Compare, true);
    app.compare_bytes = Some((0, 0));
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    (app, ctx)
}

/// Hand test 28: a 100 KB file in Compare's byte view draws as much as a
/// 10 KB one (only the rows in sight; it used to lay out 4096 rows and
/// compare the files again on every frame, 32 ms a frame optimised), a
/// frame costs about the same, and scrolling reaches the last row.
#[test]
fn compare_bytes_stays_quick_on_a_large_file() {
    let rows_drawn = |out: &egui::FullOutput| {
        drawn_texts(out)
            .into_iter()
            .filter(|(t, _)| t.contains(" | "))
            .count()
    };
    let (mut small, ctx_s) = comparing(10_000);
    let (mut large, ctx_l) = comparing(100_000);
    let quick = fastest_frame(&ctx_s, &mut small);
    let slow = fastest_frame(&ctx_l, &mut large);
    let (n_small, n_large) = (
        rows_drawn(&big_frame(&ctx_s, &mut small, vec![])),
        rows_drawn(&big_frame(&ctx_l, &mut large, vec![])),
    );
    assert!(n_small > 5 && n_small < 100, "{n_small} rows drawn");
    assert_eq!(n_large, n_small, "the same rows in sight");
    assert!(
        slow < quick * 3 + std::time::Duration::from_millis(2),
        "a frame takes {slow:?} for 100 KB, {quick:?} for 10 KB"
    );

    // Scroll to the end: the last row shown, then the line saying more.
    let out = big_frame(&ctx_l, &mut large, vec![]);
    let at = drawn_texts(&out)
        .into_iter()
        .find(|(t, _)| t.starts_with("000000"))
        .expect("the first row")
        .1
        .center();
    for _ in 0..40 {
        big_frame(
            &ctx_l,
            &mut large,
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Page,
                    delta: egui::vec2(0.0, -50.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    let texts: Vec<String> = drawn_texts(&big_frame(&ctx_l, &mut large, vec![]))
        .into_iter()
        .map(|t| t.0)
        .collect();
    // 100,000 bytes are 6250 rows, all differing; 4096 are shown.
    assert!(texts.iter().any(|t| t.starts_with("00FFF0")), "{texts:?}");
    assert!(
        texts.iter().any(|t| t == "… and 2154 more rows"),
        "{texts:?}"
    );
}

/// Hand test 26: the hex editor on a 100 KB file draws as much as on a
/// 10 KB one, and a frame costs about the same, while typing too.
#[test]
fn the_hex_editor_stays_quick_on_a_large_file() {
    let editing = |size: usize| {
        let mut app = app_with_disk();
        app.add("BIG".into(), &two_versions(size).0);
        app.apply(Act::Select(0));
        app.apply(Act::HexEdit);
        let ctx = egui::Context::default();
        load_c64_font(&ctx);
        apply_c64_theme(&ctx);
        (app, ctx)
    };
    let (mut small, ctx_s) = editing(10_000);
    let (mut large, ctx_l) = editing(100_000);
    let texts = |ctx, app: &mut App| drawn_texts(&big_frame(ctx, app, vec![])).len();
    assert_eq!(texts(&ctx_l, &mut large), texts(&ctx_s, &mut small));
    let quick = fastest_frame(&ctx_s, &mut small);
    let slow = fastest_frame(&ctx_l, &mut large);
    assert!(
        slow < quick * 3 + std::time::Duration::from_millis(2),
        "a frame takes {slow:?} for 100 KB, {quick:?} for 10 KB"
    );
    // Typing half-way through: each digit and its frame.
    let typing = |ctx: &egui::Context, app: &mut App| {
        let len = app.hex.as_ref().unwrap().buf.len();
        app.hex.as_mut().unwrap().place(len / 2);
        (0..20)
            .map(|i| {
                let t = std::time::Instant::now();
                app.hex.as_mut().unwrap().type_digit(i % 16);
                big_frame(ctx, app, vec![]);
                t.elapsed()
            })
            .min()
            .unwrap()
    };
    let quick = typing(&ctx_s, &mut small);
    let slow = typing(&ctx_l, &mut large);
    assert!(
        slow < quick * 3 + std::time::Duration::from_millis(2),
        "a typed digit takes {slow:?} for 100 KB, {quick:?} for 10 KB"
    );
    let h = large.hex.as_ref().unwrap();
    assert!(
        h.modified() && h.buf.len() == 100_000,
        "typed over, not inserted"
    );
}

/// Enter in a text field is the field's: egui takes the keyboard from it in
/// that same frame, and the file selected behind it was extracted too.
#[test]
fn enter_in_a_text_field_extracts_nothing() {
    let dir = scratch("enter_in_field");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("out")).unwrap();
    let ctx = egui::Context::default();
    apply_c64_theme(&ctx);
    let enter = || egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let written = || std::fs::read_dir(dir.join("out")).unwrap().count();
    let mut app = app_with_disk();
    app.add("ONE".into(), b"\x01\x08\x00\x00");
    app.pane.selected = Some(0);
    app.out_dir = dir.join("out").display().to_string();
    app.collection.file = dir.join("collection.s64cat");
    app.apply(Act::Collection);

    for field in [
        "a file, disk or image name; * and ? work",
        "type to filter by name",
    ] {
        click_text(&ctx, &mut app, field);
        assert!(ctx.wants_keyboard_input(), "{field}: has the keyboard");
        frames_with(&ctx, &mut app, vec![enter()]);
        assert_eq!(written(), 0, "{field}: {}", app.status);
        app.collection.show = false;
    }
    // With no field in use, Enter does extract.
    frames_with(&ctx, &mut app, vec![]);
    frames_with(&ctx, &mut app, vec![enter()]);
    assert_eq!(written(), 1, "{}", app.status);
}

fn frames_with(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) {
    big_frame(ctx, app, events);
}

/// Compare's rows fill the view down to its bottom edge: egui was told of
/// taller rows than were drawn, which left part of it empty.
#[test]
fn compare_bytes_fills_its_view() {
    let (mut app, ctx) = comparing(100_000);
    for _ in 0..3 {
        big_frame(&ctx, &mut app, vec![]);
    }
    let out = big_frame(&ctx, &mut app, vec![]);
    let rows: Vec<(egui::Rect, egui::Rect)> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains(" | ") => {
                Some((t.visual_bounding_rect(), s.clip_rect))
            }
            _ => None,
        })
        .collect();
    assert!(rows.len() > 5, "{} rows", rows.len());
    let (last, view) = rows.last().unwrap();
    let pitch = rows[1].0.min.y - rows[0].0.min.y;
    let empty = view.max.y - last.max.y;
    assert!(empty < 2.0 * pitch, "{empty} px empty, rows of {pitch} px");
}

/// Quitting stops an export after the file it's on, and waits for that one,
/// so no part of a file is left on the card.
#[test]
fn quitting_lets_an_export_finish_its_file() {
    let dir = scratch("export_quit");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    let image = Disk::format("ONE", "01").image_bytes().to_vec();
    for i in 0..300 {
        std::fs::write(dir.join(format!("in/{i}.d64")), &image).unwrap();
    }
    let mut app = App::default();
    app.export.from = dir.join("in").display().to_string();
    app.export.to = dir.join("out").display().to_string();
    app.export.start();
    eframe::App::on_exit(&mut app, None);
    assert!(!app.export.busy(), "still copying as the program ends");
    let mut left = Vec::new();
    if dir.join("out").is_dir() {
        sector64::anyfile::walk(&dir.join("out"), true, &|_| true, &mut left).unwrap();
    }
    assert!(left.len() < 300, "it stopped");
    assert!(
        left.iter()
            .all(|p| p.extension().is_some_and(|e| e == "d64")),
        "{left:?}"
    );
}
