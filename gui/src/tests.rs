//! Unit tests and headless whole-UI tests for the GUI.

use super::*;

/// Run `f` inside one egui frame of a `width`-wide screen, so font
/// metrics and the screen size are available.
fn in_frame<R>(width: f32, f: impl FnOnce(&egui::Context) -> R) -> R {
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, 700.0),
        )),
        ..Default::default()
    };
    let mut out = None;
    let mut f = Some(f);
    let _ = ctx.run(input, |ctx| {
        if let Some(f) = f.take() {
            out = Some(f(ctx));
        }
    });
    out.unwrap()
}

fn sample_cols() -> [Cols; 3] {
    let disk = Cols {
        detail_chars: 7, // "162 BLK"
        size_digits: 5,
        has_errors: false,
        name_chars: 16,
    };
    let arc = Cols {
        detail_chars: 22, // "19374 BYTES  huffman+rle"
        size_digits: 5,
        has_errors: false,
        name_chars: 16,
    };
    let broken = Cols {
        detail_chars: 0,
        size_digits: 2,
        has_errors: true,
        name_chars: 16,
    };
    [disk, arc, broken]
}

#[test]
fn list_columns_never_overlap_at_any_width() {
    let cw = 10.0;
    let left = 8.0;
    for cols in sample_cols() {
        let mut shown_before = 0;
        for w in (0..2000).step_by(5) {
            let right = left + w as f32;
            let p = place_cols(left, right, cw, cols);
            let mut shown = 0;
            if let Some(sx) = p.status_x {
                shown += 1;
                assert!(sx + cols.size_chars() as f32 * cw <= right + 0.01);
                if let Some(dx) = p.detail_x {
                    shown += 1;
                    assert!(dx + cols.detail_chars as f32 * cw <= sx);
                    assert!(p.name_end <= dx);
                } else {
                    assert!(p.name_end <= sx);
                }
                // A column is only shown with a minimum-length name
                // beside it (after the 6-char type badge).
                assert!(p.name_end - (left + 6.0 * cw) >= MIN_NAME_CHARS as f32 * cw - 0.01);
            } else {
                assert!(p.detail_x.is_none());
                assert!(p.name_end <= right);
            }
            // Widening the row never hides a column.
            assert!(
                shown >= shown_before,
                "width {w}: columns went {shown_before} → {shown}"
            );
            shown_before = shown;
        }
        assert_eq!(shown_before, if cols.detail_chars > 0 { 2 } else { 1 });
    }
}

#[test]
fn preview_pane_fits_hex_lines_and_gives_way_to_the_list() {
    let dump = hexdump(&[0x41; 64], 64);
    let line = dump.lines().map(|l| l.chars().count()).max().unwrap();
    for cols in sample_cols() {
        let mut last = 0.0;
        for screen in (400..3000).step_by(20) {
            let screen = screen as f32;
            let (pane, cw) = in_frame(screen, |ctx| {
                let cw = ctx.fonts(|f| f.glyph_width(&egui::FontId::monospace(16.0), '0'));
                (
                    preview_width(ctx, PreviewMode::Hex, &dump, Some("STARFALL.GAME"), cols),
                    cw,
                )
            });
            let want_min = line as f32 * cw;
            let floor = 20.0 * cw;
            // Never wider than a full hex line needs (plus chrome).
            assert!(pane <= want_min + 120.0, "screen {screen}: pane {pane}");
            // Never narrower than the floor.
            assert!(
                pane >= floor,
                "screen {screen}: pane {pane} < floor {floor}"
            );
            // Wide screens: the whole hex line fits.
            let list_full = cols.row_chars_with_name(16, true, true) as f32 * cw + 80.0;
            if screen >= want_min + 120.0 + list_full {
                assert!(
                    pane >= want_min,
                    "screen {screen}: pane {pane} < line {want_min}"
                );
            }
            // Widening the window never shrinks the pane.
            assert!(pane >= last);
            last = pane;
        }
    }
}

#[test]
fn text_preview_is_forty_columns_wide() {
    let cols = sample_cols()[0];
    let (pane, cw) = in_frame(2400.0, |ctx| {
        let cw = ctx.fonts(|f| f.glyph_width(&egui::FontId::monospace(16.0), '0'));
        (
            preview_width(ctx, PreviewMode::Text, "HELLO", Some("README"), cols),
            cw,
        )
    });
    assert!(pane >= TEXT_PREVIEW_COLS as f32 * cw);
    assert!(pane <= (TEXT_PREVIEW_COLS + 12) as f32 * cw);
}

#[test]
#[cfg(unix)] // the expected strings are Unix absolute paths
fn remember_recent_dedupes_and_caps() {
    let mut list = Vec::new();
    for i in 0..12 {
        remember_recent(&mut list, Path::new(&format!("/disks/{i}.d64")));
    }
    assert_eq!(list.len(), RECENT_MAX);
    assert_eq!(list[0], "/disks/11.d64");
    assert_eq!(list[RECENT_MAX - 1], "/disks/2.d64");
    // Re-opening an older file moves it to the front, once.
    remember_recent(&mut list, Path::new("/disks/5.d64"));
    assert_eq!(list[0], "/disks/5.d64");
    assert_eq!(list.iter().filter(|p| *p == "/disks/5.d64").count(), 1);
    assert_eq!(list.len(), RECENT_MAX);
    // Relative paths are stored absolute, so they still work from
    // another working directory.
    remember_recent(&mut list, Path::new("rel.d64"));
    assert!(Path::new(&list[0]).is_absolute());
}

#[test]
fn recent_labels_add_the_folder_only_for_clashing_names() {
    let list: Vec<String> = ["/a/games/disk.d64", "/a/tools/disk.d64", "/a/x/demo.lnx"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let labels: Vec<String> = recent_labels(&list).into_iter().map(|(l, _)| l).collect();
    assert_eq!(
        labels,
        ["disk.d64  (games)", "disk.d64  (tools)", "demo.lnx"]
    );
    assert_eq!(recent_labels(&list)[1].1, "/a/tools/disk.d64");
}

#[test]
fn gfx_preview_aligns_prg_cells_to_memory() {
    // A PRG loading at $2FFF: the first sprite boundary is $3000, one
    // byte in, which is sprite pointer $C0 in its VIC bank.
    let mut prg = vec![0xff, 0x2f, 0xaa];
    prg.extend(std::iter::repeat_n(0x80, 64 * 2));
    let (sheet, load, total) = gfx_sheet(&prg, true, GfxKind::Sprites, false, 8, 100);
    assert_eq!(
        (load, sheet.start, total, sheet.count),
        (Some(0x2fff), 3, 2, 2)
    );
    assert_eq!(
        gfx_cell_info(&sheet, load, 1),
        "sprite 1 · offset $0043\nloads at $3040 · sprite pointer $C1"
    );
    // The same bytes as a SEQ file start at byte 0 and have no address.
    let (seq, load, _) = gfx_sheet(&prg, false, GfxKind::Chars, true, 16, 3);
    assert_eq!((load, seq.start, seq.count), (None, 0, 3));
    assert_eq!(gfx_cell_info(&seq, None, 2), "char 2 · offset $0010");
    let (chars, load, _) = gfx_sheet(&prg, true, GfxKind::Chars, false, 16, 100);
    assert_eq!(
        gfx_cell_info(&chars, load, 0),
        "char 0 · offset $0003\nloads at $3000 · screen code $00"
    );
    assert_eq!(gfx_color(sector64::gfx::GAP), Color32::TRANSPARENT);
}

#[test]
fn pic_failures_say_what_was_expected() {
    let why = pic_failure(&[0x01, 0x08, 0x00], None);
    assert!(
        why.contains("Koala Painter pictures load at $6000"),
        "{why}"
    );
    assert!(why.contains("this file loads at $0801"), "{why}");
    assert_eq!(
        pic_failure(&[0x00, 0x60], Some(PicFormat::Doodle)),
        "(too short for a Doodle! picture)"
    );
    assert_eq!(c64_color(6), c64::BG);
}

#[test]
fn dis_preview_starts_at_the_sys_target() {
    // 10 SYS2061, then INC $D020 / RTS at $080D.
    let prg = [
        0x01, 0x08, 0x0B, 0x08, 0x0A, 0x00, 0x9E, 0x32, 0x30, 0x36, 0x31, 0x00, 0x00, 0x00, 0xEE,
        0x20, 0xD0, 0x60,
    ];
    assert_eq!(
        dis_preview(&prg, true),
        "; SYS 2061 → $080D (loads at $0801)\n\
         080D  EE 20 D0  INC $D020\n\
         0810  60        RTS\n"
    );
    // Without a load address, everything from $0000.
    assert_eq!(
        dis_preview(&[0xA7, 0x10], false),
        "; no load address: listed from $0000\n0000  A7 10    *LAX $10\n"
    );
    assert!(
        dis_preview(&[0x01, 0x08, 0x0B, 0x08, 0x0A, 0x00, 0x99, 0, 0, 0], true)
            .starts_with("; a BASIC program with no SYS")
    );
    let big = vec![0xEA; DIS_MAX_LINES + 5];
    assert!(dis_preview(&big, false).ends_with("(5 more bytes)\n"));
}

#[test]
fn basic_preview_lists_programs_and_flags_the_rest() {
    // 10 PRINT "HI"  (link $080D), end marker, then 2 bytes of code.
    let prg = [
        0x01, 0x08, 0x0D, 0x08, 0x0A, 0x00, 0x99, 0x20, 0x22, 0x48, 0x49, 0x22, 0x00, 0x00, 0x00,
        0xEA, 0x60,
    ];
    assert_eq!(
        basic_preview(&prg, None),
        "10 PRINT \"HI\"\n\n(followed by 2 bytes of machine code or data)"
    );
    assert_eq!(basic_preview(&prg[..15], None), "10 PRINT \"HI\"\n");
    assert!(basic_preview(b"\x00\xc0\xa9\x00\x60", None).starts_with("(not a BASIC program"));

    // 10 HIRES 0 in Simons' BASIC: detected and labelled, or listed as
    // chosen.
    let simons = [
        0x01, 0x08, 0x0C, 0x08, 0x0A, 0x00, 0x64, 0x01, 0x20, 0x30, 0x00, 0x00, 0x00,
    ];
    assert_eq!(
        basic_preview(&simons, None),
        "(listed as Simons' BASIC)\n10 HIRES 0\n"
    );
    assert_eq!(
        basic_preview(&simons, Some(BasicDialect::Simons)),
        "10 HIRES 0\n"
    );
    assert_eq!(
        basic_preview(&simons, Some(BasicDialect::V2)),
        "10 {$64}{$01} 0\n"
    );
}

/// An app with a blank, saved D64 open (as if loaded from a file).
fn app_with_disk() -> App {
    let mut app = App {
        pane: Pane {
            disk: Some(EditDisk {
                disk: Disk::format("UNDO TEST", "UT"),
                path: None,
                dirty: false,
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    app.pane.refresh();
    app
}

fn names(app: &App) -> Vec<String> {
    app.pane.nodes.iter().map(|n| n.name.clone()).collect()
}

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
fn the_gallery_finds_the_pictures_and_shows_one_in_the_preview() {
    let mut app = app_with_disk();
    // A Koala Painter file (loads at $6000, 10001 bytes after that), an
    // Art Studio one ($2000, 9009), and a PRG that's neither.
    let mut koala = vec![0x00, 0x60];
    koala.extend((0..10001u32).map(|i| (i * 7) as u8));
    let mut art = vec![0x00, 0x20];
    art.extend((0..9009u32).map(|i| (i * 3) as u8));
    app.add("KOALA PIC".into(), &koala);
    app.add("PROGRAM".into(), &[1, 8, 0, 0]);
    app.add("ART".into(), &art);
    let found: Vec<_> = gallery_pictures(&app.pane.nodes)
        .into_iter()
        .map(|(i, p)| (app.pane.nodes[i].name.clone(), p.format))
        .collect();
    assert_eq!(
        found,
        [
            ("KOALA PIC".to_string(), PicFormat::Koala),
            ("ART".to_string(), PicFormat::ArtStudio)
        ]
    );

    app.dual = true;
    app.apply(Act::ToggleGallery);
    assert!(app.show_gallery);
    app.apply(Act::ShowPicture(2));
    assert_eq!(app.pane.selected, Some(2));
    assert!(app.preview_mode == PreviewMode::Pic);
    assert!(app.show_preview && !app.dual);
    app.apply(Act::ToggleGallery);
    assert!(!app.show_gallery && app.gallery.is_none());
}

#[test]
fn tab_focus_swaps_the_panes_only_in_dual_view() {
    let mut app = app_with_disk();
    app.add("ONE".into(), &[1, 8, 0]);
    app.apply(Act::FocusOther);
    assert_eq!(names(&app), ["ONE"], "single view: nothing to focus");
    app.dual = true;
    app.apply(Act::FocusOther);
    assert!(app.focus_right && app.pane.nodes.is_empty());
    assert_eq!(app.back.nodes[0].name, "ONE");
    // Each pane keeps its own undo history.
    app.apply(Act::Undo);
    assert_eq!(app.status, "Nothing to undo");
    app.apply(Act::FocusOther);
    assert!(!app.focus_right);
    app.apply(Act::Undo);
    assert!(names(&app).is_empty());
}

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
    app.show_compare = true;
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
    app.show_compare = false;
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
    assert!(app.show_validation && !app.validation_bad);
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
    let dir = std::env::temp_dir().join(format!("s64-add-files-{}", std::process::id()));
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
    let d = std::env::temp_dir().join(format!("s64-vice-find-{}", std::process::id()));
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
fn sector_editor_writes_one_undoable_block() {
    let mut app = app_with_disk();
    app.add("PROG".into(), &[0x11; 300]);
    let first = app.pane.map_disk().unwrap().block_map().chains[0][0];
    // Opened from the disk map at the file's first block.
    app.apply(Act::SectorOpen(first.0, first.1));
    assert!(app.show_sector);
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
    app.show_sector = true;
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
    assert!(app.show_sector);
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
fn hex_preview_highlights_the_match_in_both_columns() {
    let data: Vec<u8> = (0u8..40).collect();
    let dump = hexdump(&data, 64);
    let job = hex_marked_layout(&dump, 7, 3, egui::FontId::monospace(10.0), Color32::WHITE);
    let marked: String = job
        .sections
        .iter()
        .filter(|s| s.format.background == c64::ACCENT_DIM)
        .map(|s| &job.text[s.byte_range.clone()])
        .collect::<Vec<_>>()
        .join("|");
    // Bytes 7, 8 and 9 (across the gap after the eighth), then their text.
    assert_eq!(marked, "07|08|09|...");
    assert_eq!(job.text, dump);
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

#[test]
fn undo_after_save_marks_the_disk_unsaved() {
    let dir = std::env::temp_dir().join(format!("s64-undo-{}", std::process::id()));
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
    assert!(
        matches!(app.confirm, Some(Confirm::NewArchive)),
        "asks first"
    );
    app.new_archive(); // what Discard does
    assert!(app.pane.undo.is_empty() && app.pane.redo.is_empty());
}

#[test]
fn sector64_x11_values() {
    use std::ffi::OsStr;
    assert!(!force_x11(None));
    assert!(!force_x11(Some(OsStr::new(""))));
    assert!(!force_x11(Some(OsStr::new("0"))));
    assert!(force_x11(Some(OsStr::new("1"))));
    assert!(force_x11(Some(OsStr::new("yes"))));
}

#[test]
fn packed_details_align_the_method_column() {
    let d = packed_details(
        [(6068, "lz"), (992, "lz"), (19374, "huffman+rle")]
            .into_iter()
            .map(|(n, m)| (n, m.to_string())),
    );
    assert_eq!(
        d,
        [
            " 6068 BYTES  lz",
            "  992 BYTES  lz",
            "19374 BYTES  huffman+rle"
        ]
    );
}
use sector64::FileType;

/// A fresh, empty scratch folder under the system temp dir.
fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("s64gui-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A small D64 with one file on it.
/// Run `frames` frames of the whole window at `width` × 760 and return
/// the x positions (sampled every pixel) along a line through the
/// middle that no opaque fill covers: places where whatever is behind
/// the window would show through.
fn unpainted_columns(app: &mut App, ctx: &egui::Context, width: f32) -> Vec<f32> {
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, 760.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run(input(), |ctx| app.frame_ui(ctx));
    for _ in 0..3 {
        out = ctx.run(input(), |ctx| app.frame_ui(ctx));
    }
    fn fills(shape: &egui::Shape, clip: egui::Rect, acc: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Rect(r) if r.fill.a() == 255 => {
                acc.push(r.rect.intersect(clip));
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| fills(s, clip, acc)),
            _ => {}
        }
    }
    let mut rects = Vec::new();
    for cs in &out.shapes {
        fills(&cs.shape, cs.clip_rect, &mut rects);
    }
    let y = 400.0;
    (0..width as usize)
        .map(|x| x as f32 + 0.5)
        .filter(|&x| !rects.iter().any(|r| r.contains(egui::pos2(x, y))))
        .collect()
}

#[test]
fn preview_pane_never_leaves_part_of_the_window_unpainted() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    for width in [520.0, 640.0, 760.0, 900.0, 1100.0, 1400.0] {
        for (mode, ..) in PREVIEW_MODES {
            let mut app = app_with_disk();
            app.add("A LONG FILE NAME".into(), &[0x41; 9000]);
            app.add("B".into(), &[1, 2, 3]);
            app.pane.selected = Some(0);
            app.show_preview = true;
            app.preview_mode = mode;
            let gaps = unpainted_columns(&mut app, &ctx, width);
            let label = PREVIEW_MODES.iter().find(|m| m.0 == mode).unwrap().1;
            assert!(
                gaps.is_empty(),
                "{width} px wide, {label}: unpainted from x={} to {} ({} px)",
                gaps[0],
                gaps[gaps.len() - 1],
                gaps.len()
            );
            // Nothing in the pane runs off the window's edge either.
            let panel = egui::containers::panel::PanelState::load(&ctx, "preview".into())
                .expect("the preview pane was drawn");
            assert!(
                panel.rect.max.x <= width + 0.5,
                "{width} px wide, {label}: the pane reaches x={}",
                panel.rect.max.x
            );
        }
    }
}

fn sample_d64() -> Vec<u8> {
    let mut disk = Disk::format("ZIP TEST", "ZT");
    let data: Vec<u8> = (0..5000u32).map(|i| (i * 7 % 251) as u8).collect();
    disk.write_file("HELLO", FileType::Prg, &data).unwrap();
    disk.as_bytes().to_vec()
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
        app.status.starts_with("Error: cannot read"),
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
fn zipcode_set_opens_from_any_part() {
    let d64 = sample_d64();
    let dir = scratch("zip");
    for (i, part) in sector64::write_zipcode(&d64).unwrap().iter().enumerate() {
        std::fs::write(dir.join(format!("{}!GAME", i + 1)), part).unwrap();
    }
    for n in 1..=4 {
        let got = zipcode_set(&dir.join(format!("{n}!GAME"))).expect("is a zip-code part");
        assert_eq!(got.unwrap(), d64, "opened via part {n}");
    }
    match open_path(&dir.join("3!GAME")).unwrap() {
        Opened::ReadOnlyDisk(title, nodes, _) => {
            assert!(
                title.contains("ZIP TEST") && title.contains("read-only"),
                "{title}"
            );
            assert!(nodes.iter().any(|n| n.name == "HELLO"));
        }
        _ => panic!("a Zip-Code set must open as a read-only disk"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zipcode_set_reports_a_missing_part() {
    let dir = scratch("zipmissing");
    let parts = sector64::write_zipcode(&sample_d64()).unwrap();
    for i in [0, 1, 3] {
        std::fs::write(dir.join(format!("{}!GAME", i + 1)), &parts[i]).unwrap();
    }
    let err = zipcode_set(&dir.join("1!GAME")).unwrap().unwrap_err();
    assert!(err.contains("3!GAME"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn non_zipcode_names_are_ignored() {
    for name in ["disk.d64", "5!GAME", "1!", "!GAME", "x1!GAME"] {
        assert!(zipcode_set(Path::new(name)).is_none(), "{name}");
    }
}

/// The real sample set, when present (see the repo's tests/ for the convention).
#[test]
fn zipcode_sample_set() {
    let dir = match std::env::var("SECTOR64_SAMPLES") {
        Ok(p) => PathBuf::from(p),
        Err(_) => match std::env::var("HOME") {
            Ok(h) => PathBuf::from(h).join("Downloads/Sector64 Test Files"),
            Err(_) => return,
        },
    };
    let first = dir.join("1!ZIP-CODE-2");
    if !first.is_file() {
        eprintln!("skipping: Zip-Code sample not present");
        return;
    }
    match open_path(&first).unwrap() {
        Opened::ReadOnlyDisk(title, nodes, _) => {
            assert!(title.contains("Zip-Code"), "{title}");
            assert!(!nodes.is_empty());
        }
        _ => panic!("a Zip-Code set must open as a read-only disk"),
    }
}

#[test]
fn arrow_keys_stay_inside_the_filtered_listing() {
    // Up and Down step through the rows shown, and stop at the ends.
    let order = [4, 1, 7];
    assert_eq!(step_in_order(&order, None, true), Some(0));
    assert_eq!(step_in_order(&order, Some(1), true), Some(2));
    assert_eq!(step_in_order(&order, Some(7), true), Some(2));
    assert_eq!(step_in_order(&order, Some(4), false), Some(0));
    assert_eq!(step_in_order(&order, Some(9), false), Some(0));
    assert_eq!(step_in_order(&[], Some(3), true), None);

    // These used to index past the end of the filtered list and panic.
    let ctx = egui::Context::default();
    let mut app = app_with_disk();
    for name in ["ALPHA", "BETA", "GAMMA", "DELTA"] {
        app.add(name.into(), &[1, 2, 3]);
    }
    let press = |app: &mut App, key: egui::Key| {
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.frame_ui(ctx));
    };
    app.pane.filter = "zzz".into();
    app.pane.selected = Some(0);
    press(&mut app, egui::Key::ArrowDown);
    press(&mut app, egui::Key::ArrowUp);
    app.pane.filter = "ta".into(); // BETA and DELTA
    let beta = names(&app).iter().position(|n| n == "BETA").unwrap();
    let delta = names(&app).iter().position(|n| n == "DELTA").unwrap();
    app.pane.selected = Some(delta);
    press(&mut app, egui::Key::ArrowDown);
    assert_eq!(
        app.pane.selected,
        Some(delta),
        "stays on the last row shown"
    );
    press(&mut app, egui::Key::ArrowUp);
    assert_eq!(app.pane.selected, Some(beta));
}

#[test]
fn select_all_marks_the_files_the_filter_shows() {
    let mut app = app_with_disk();
    for name in ["ALPHA", "BETA", "GAMMA", "DELTA"] {
        app.add(name.into(), &[1, 2, 3]);
    }
    app.pane.filter = "ta".into();
    app.apply(Act::SelectAll);
    let marked: Vec<String> = app
        .pane
        .marked
        .iter()
        .map(|&i| app.pane.nodes[i].name.clone())
        .collect();
    assert_eq!(marked.len(), 2);
    assert!(marked.contains(&"BETA".to_string()) && marked.contains(&"DELTA".to_string()));
    assert!(app.pane.marked.contains(&app.pane.selected.unwrap()));
    app.pane.filter.clear();
    app.apply(Act::SelectAll);
    assert_eq!(app.pane.marked.len(), 4);
}

#[test]
fn help_shows_the_manuals_shortcut_section() {
    let keys = manual_section("KEYBOARD SHORTCUTS");
    assert!(keys.contains("Ctrl+O") && keys.contains("F1"), "{keys}");
    assert!(
        !keys.contains("KEYBOARD SHORTCUTS"),
        "the heading is left out"
    );
    assert!(
        !keys.contains("SETTINGS THAT PERSIST"),
        "stops at the next section"
    );
    assert_eq!(manual_section("NO SUCH SECTION"), "");
}

/// Every text the UI drew in `out`, with where it was drawn.
fn drawn_texts(out: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
    fn walk(shape: &egui::Shape, acc: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                acc.push((t.galley.text().to_string(), t.visual_bounding_rect()))
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, acc)),
            _ => {}
        }
    }
    let mut acc = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut acc);
    }
    acc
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

    // Open, New disk and New archive all ask first.
    app.apply(Act::OpenDropped(PathBuf::from("x.d64"), 0));
    assert!(matches!(app.confirm, Some(Confirm::OpenFile(_))));
    for act in [Act::Create, Act::NewArchive] {
        app.confirm = None;
        app.apply(act);
        assert!(app.confirm.is_some());
        assert_eq!(app.pane.nodes.len(), 1, "nothing replaced yet");
    }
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
    app.new_fmt = 2;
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
        let free = app.pane.disk.as_ref().unwrap().disk.blocks_free().unwrap();
        assert!(
            about.ends_with(&format!(" {free} blocks free")),
            "{about}: {free}"
        );
    }
}

#[test]
fn a_new_disk_or_archive_asks_before_replacing_unsaved_changes() {
    for act in [Act::Create, Act::NewArchive] {
        let mut app = app_with_disk();
        app.add("KEEP ME".into(), &[1, 8, 0]);
        assert!(app.pane.is_dirty());
        app.apply(act);
        assert!(matches!(
            app.confirm,
            Some(Confirm::NewDisk | Confirm::NewArchive)
        ));
        assert_eq!(app.pane.nodes.len(), 1, "nothing replaced yet");
    }
}

#[test]
fn the_title_gives_way_to_the_menus_in_a_narrow_window() {
    // Measured, not fixed widths: the C64 font is found at run time, and a
    // machine without it (CI) draws everything narrower.
    let draw = |w: f32| {
        let ctx = egui::Context::default();
        load_c64_font(&ctx);
        apply_c64_theme(&ctx);
        let mut app = app_with_disk();
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, 640.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input(), |ctx| app.frame_ui(ctx));
        let out = ctx.run(input(), |ctx| app.frame_ui(ctx));
        drawn_texts(&out)
            .into_iter()
            .filter(|(_, r)| r.max.x <= w && r.min.y < 40.0)
            .collect::<Vec<_>>()
    };
    let find = |texts: &[(String, egui::Rect)], name: &str| {
        texts.iter().find(|(t, _)| t == name).map(|(_, r)| *r)
    };
    let menus = ["File", "Edit", "View", "Tools", "Help"];

    // Wide: the title and every menu.
    let wide = draw(1100.0);
    assert!(
        find(&wide, "SECTOR64").is_some(),
        "the title shows when there's room"
    );
    for menu in menus {
        assert!(
            find(&wide, menu).is_some(),
            "1100 px wide: {menu} is cut off"
        );
    }

    // Just too narrow for both: the title gives way and every menu shows.
    let w = find(&wide, "Help").unwrap().max.x - 1.0;
    let narrow = draw(w);
    assert!(
        find(&narrow, "SECTOR64").is_none(),
        "{w} px wide: the title stayed"
    );
    for menu in menus {
        assert!(
            find(&narrow, menu).is_some(),
            "{w} px wide: {menu} is cut off"
        );
    }
}

#[test]
fn every_menu_opens_whole_inside_a_narrow_window() {
    let menus: [(&str, &[&str]); 5] = [
        (
            "File",
            &["New ▸", "Open…", "Save As…", "Convert To ▸", "Extract All"],
        ),
        (
            "Edit",
            &[
                "Undo",
                "Redo",
                "Rename",
                "Select All",
                "Move Down",
                "Lock / Unlock",
                "Disk Name and ID…",
                "Copy to Other Pane",
            ],
        ),
        (
            "View",
            &["Preview", "Dual Panes", "Picture Gallery", "Disk Map"],
        ),
        (
            "Tools",
            &[
                "Validate / Repair",
                "Disk Health…",
                "Re-lay Disk",
                "Find in Files…",
                "Run in VICE",
            ],
        ),
        (
            "Help",
            &[
                "Manual",
                "Keyboard Shortcuts",
                "About Sector64",
                "Check for Updates…",
            ],
        ),
    ];
    let (w, h) = (520.0, 640.0);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    for (menu, items) in menus {
        let ctx = egui::Context::default();
        load_c64_font(&ctx);
        apply_c64_theme(&ctx);
        let mut app = app_with_disk();
        app.add("HELLO".into(), &[1, 2, 3]);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| app.frame_ui(ctx))
        };
        // The first frame measures the menus, the second lays them out.
        frame(&mut app, vec![]);
        let out = frame(&mut app, vec![]);
        let (_, at) = drawn_texts(&out)
            .into_iter()
            .find(|(t, _)| t == menu)
            .unwrap_or_else(|| panic!("no {menu} menu in the bar"));
        let pos = at.center();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(&mut app, vec![button(false)]);
        let out = frame(&mut app, vec![]);
        let texts = drawn_texts(&out);
        for item in items {
            let (_, r) = texts
                .iter()
                .find(|(t, _)| t == item)
                .unwrap_or_else(|| panic!("{menu} has no \"{item}\""));
            assert!(
                screen.contains_rect(*r),
                "{menu} > {item} is drawn at {r:?}, outside the {w}x{h} window"
            );
        }
    }
}

#[test]
fn ctrl_k_turns_dual_panes_on_and_off() {
    let ctx = egui::Context::default();
    let mut app = app_with_disk();
    app.show_preview = true;
    let ctrl_k = |app: &mut App| {
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::K,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
            modifiers: egui::Modifiers::COMMAND,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.frame_ui(ctx));
    };
    ctrl_k(&mut app);
    assert!(
        app.dual && !app.show_preview,
        "Dual Panes replaces the preview"
    );
    ctrl_k(&mut app);
    assert!(!app.dual);
}

#[test]
fn esc_closes_one_window_per_press_front_first() {
    let ctx = egui::Context::default();
    let esc = |app: &mut App| {
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.frame_ui(ctx));
    };
    let open = |app: &App| {
        [
            ("help", app.show_help),
            ("sector", app.show_sector),
            ("map", app.show_map),
            ("find", app.show_find),
        ]
        .into_iter()
        .filter(|w| w.1)
        .map(|w| w.0)
        .collect::<Vec<_>>()
    };
    let mut app = app_with_disk();
    (app.show_help, app.show_sector, app.show_map, app.show_find) = (true, true, true, true);
    for left in [
        &["sector", "map", "find"][..],
        &["map", "find"],
        &["find"],
        &[],
    ] {
        esc(&mut app);
        assert_eq!(open(&app), left);
    }

    // With the cursor in the BASIC editor's text, Esc only leaves the text.
    let mut app = app_with_disk();
    (app.show_basic, app.show_find) = (true, true);
    app.basic.typing = true;
    esc(&mut app);
    assert!(app.show_basic && app.show_find);
    app.basic.typing = false;
    esc(&mut app);
    assert!(!app.show_basic && app.show_find);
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
    app.show_sector = true;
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

/// A small PSID v2 file built from the format: two songs, PAL, 6581, with
/// the data's own load address ($1000), an init routine at $1000 (LDA #0 /
/// STA $D418 / RTS) and play at $1006.
fn tiny_sid() -> Vec<u8> {
    let mut h = vec![0u8; 0x7C];
    h[..4].copy_from_slice(b"PSID");
    h[4..6].copy_from_slice(&2u16.to_be_bytes());
    h[6..8].copy_from_slice(&0x7Cu16.to_be_bytes());
    h[0x0A..0x0C].copy_from_slice(&0x1000u16.to_be_bytes());
    h[0x0C..0x0E].copy_from_slice(&0x1006u16.to_be_bytes());
    h[0x0E..0x10].copy_from_slice(&2u16.to_be_bytes());
    h[0x10..0x12].copy_from_slice(&1u16.to_be_bytes());
    h[0x16..0x1F].copy_from_slice(b"Tiny Tune");
    h[0x36..0x40].copy_from_slice(b"A Composer");
    h[0x56..0x5A].copy_from_slice(b"2026");
    h[0x76..0x78].copy_from_slice(&0b01_01_00u16.to_be_bytes());
    h.extend([0x00, 0x10]); // load address $1000
    h.extend([0xA9, 0x00, 0x8D, 0x18, 0xD4, 0x60, 0x60]);
    h
}

#[test]
fn a_sid_file_opens_and_shows_its_header_and_player() {
    let dir = scratch("sid");
    let path = dir.join("tiny.sid");
    std::fs::write(&path, tiny_sid()).unwrap();
    let mut app = App::default();
    app.open(&path);
    assert_eq!(app.pane.nodes.len(), 1, "{}", app.status);
    assert_eq!(
        (
            app.pane.nodes[0].name.as_str(),
            app.pane.nodes[0].badge.as_str()
        ),
        ("Tiny Tune", "sid")
    );
    app.pane.selected = Some(0);
    app.show_preview = true;
    let ctx = egui::Context::default();
    let preview = |app: &mut App, mode| {
        app.preview_mode = mode;
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
        app.pane.hex_cache.as_ref().unwrap().3.clone()
    };
    let sid = preview(&mut app, PreviewMode::Sid);
    for want in [
        "PSID v2 music file",
        "Title     Tiny Tune",
        "Author    A Composer",
        "Songs     2 songs, starting with song 1",
        "Load      $1000-$1006 (7 bytes)",
        "Play      $1006",
        "SID chip  6581",
    ] {
        assert!(sid.contains(want), "{want:?} in:\n{sid}");
    }
    let dis = preview(&mut app, PreviewMode::Dis);
    assert!(
        dis.starts_with("; SID music: init $1000, play $1006"),
        "{dis}"
    );
    assert!(dis.contains("1000  A9 00     LDA #$00"), "{dis}");
    assert!(dis.contains("STA $D418"), "{dis}");

    // Anything else says why there's nothing to show.
    assert!(sid_preview(&[0x01, 0x08, 0, 0]).starts_with("(not a SID music file"));
    assert!(sid_preview(b"PSID").contains("damaged or cut short"));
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
fn graphics_names_draw_with_the_c64_fonts_glyphs() {
    let mut raw = [0xA0; 16];
    raw[..4].copy_from_slice(&[b'H', 0x60, 0xB0, b'.']);
    assert_eq!(petscii_glyph(0x60), Some('\u{E060}'));
    assert_eq!(petscii_glyph(0x05), None, "a control code");
    C64_FONT.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(glyph_name(&raw).as_deref(), Some("H\u{E060}\u{E0B0}."));
    // GEOS's mixed-case names (ASCII lower case, $61-$7A) are letters,
    // not graphics, in the listing.
    let mut geos = [0xA0; 16];
    geos[..8].copy_from_slice(b"ViewFont");
    assert_eq!(glyph_name(&geos), None, "plain text shows it");
    assert_eq!(sector64::petscii::field_to_string(&geos), "ViewFont");
    let mut plain = [0xA0; 16];
    plain[..2].copy_from_slice(b"OK");
    assert_eq!(glyph_name(&plain), None, "nothing to draw differently");
    // The picker draws the upper-case set: $C1-$DA are graphics there.
    assert_eq!(name_cell_text(b'A', true), "A");
    assert_eq!(name_cell_text(0xC1, true), "\u{E0C1}");
    assert_eq!(name_cell_text(0xC1, false), "C1", "hex without the font");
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

/// Run frames until a background load has finished (or 5 seconds pass).
fn finish_loading(app: &mut App) {
    let ctx = egui::Context::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.loading.is_some() {
        assert!(
            std::time::Instant::now() < deadline,
            "the load never finished"
        );
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn a_file_opens_in_the_background_and_lands_in_its_pane() {
    let dir = scratch("bgload");
    let path = dir.join("game.d64");
    std::fs::write(&path, sample_d64()).unwrap();

    // The byte counter follows the read.
    let n = std::sync::atomic::AtomicU64::new(0);
    assert_eq!(read_counted(&path, &n).unwrap().len(), 174848);
    assert_eq!(n.load(std::sync::atomic::Ordering::Relaxed), 174848);

    // Open Recent opens in the background, then the pane has it.
    let mut app = App::default();
    app.apply(Act::OpenRecent(path.clone()));
    assert!(app.loading.is_some(), "{}", app.status);
    assert!(app.status.starts_with("Loading game.d64"), "{}", app.status);
    finish_loading(&mut app);
    assert!(app.pane.disk.is_some(), "{}", app.status);
    assert!(app.status.ends_with("item(s) loaded"), "{}", app.status);
    assert_eq!(app.recent.first().map(String::as_str), path.to_str());

    // In dual view, switching panes while it loads doesn't move it.
    let mut app = App {
        dual: true,
        ..Default::default()
    };
    app.start_open(path.clone(), Some("(note)".into()));
    app.apply(Act::FocusOther);
    finish_loading(&mut app);
    assert!(
        app.pane.disk.is_none(),
        "the focused (right) pane is untouched"
    );
    assert!(
        app.back.disk.is_some(),
        "the left pane, which asked, has it"
    );
    assert!(app.status.ends_with("(note)"), "{}", app.status);

    // Cancel: the pane stays as it was, even when the thread finishes.
    let mut app = app_with_disk();
    app.add("KEEP".into(), &[1, 8, 0]);
    app.pane.disk.as_mut().unwrap().dirty = false;
    app.start_open(path, None);
    app.apply(Act::CancelLoading);
    assert!(app.loading.is_none());
    assert_eq!(app.status, "Stopped opening game.d64");
    std::thread::sleep(std::time::Duration::from_millis(200));
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
    assert_eq!(app.pane.nodes[0].name, "KEEP");
}

#[test]
fn a_slow_load_covers_the_window_with_its_progress() {
    assert_eq!(
        loading_progress(512 * 1024, 2 * 1024 * 1024),
        (0.25, "Reading 0.5 of 2.0 MB".to_string())
    );
    assert_eq!(loading_progress(10, 10).1, "Decoding…");
    // A load that has been running a while and is half read (its thread
    // never answers here).
    let (_tx, rx) = std::sync::mpsc::channel();
    let read = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(1024 * 1024));
    let mut app = app_with_disk();
    app.loading = Some(Loading {
        path: PathBuf::from("/far/away/huge.d2m"),
        rx,
        read,
        size: 2 * 1024 * 1024,
        started: std::time::Instant::now() - std::time::Duration::from_secs(1),
        right: false,
        note: None,
    });
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    let mut out = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
    for _ in 0..2 {
        out = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
    }
    let texts = drawn_texts(&out);
    for want in ["OPENING", "huge.d2m", "Reading 1.0 of 2.0 MB", "Cancel"] {
        let (_, rect) = texts
            .iter()
            .find(|(t, _)| t == want)
            .unwrap_or_else(|| panic!("{want:?} isn't drawn"));
        assert!(rect.height() < 30.0, "{want:?} wraps: {rect:?}");
    }
    // Single-key shortcuts wait: Delete doesn't scratch anything.
    app.add("STAYS".into(), &[1, 8, 0]);
    app.pane.selected = Some(0);
    let del = egui::Event::Key {
        key: egui::Key::Delete,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = ctx.run(
        egui::RawInput {
            events: vec![del],
            ..Default::default()
        },
        |ctx| app.frame_ui(ctx),
    );
    assert_eq!(app.pane.nodes.len(), 1);
    app.apply(Act::CancelLoading);
    assert!(app.loading.is_none());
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

    app.show_undelete = true;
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
    assert!(!app.show_undelete);
}

/// A ZIP of stored members, built from the ZIP layout.
fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let crc = sector64::inflate::crc32;
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let local = out.len() as u32;
        let sizes = [crc(data), data.len() as u32, data.len() as u32];
        out.extend(b"PK\x03\x04\x14\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        sizes.iter().for_each(|v| out.extend(v.to_le_bytes()));
        out.extend((name.len() as u16).to_le_bytes());
        out.extend([0, 0]);
        out.extend(name.as_bytes());
        out.extend(*data);
        central.extend(b"PK\x01\x02\x14\x00\x14\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        sizes.iter().for_each(|v| central.extend(v.to_le_bytes()));
        central.extend((name.len() as u16).to_le_bytes());
        central.extend([0; 12]);
        central.extend(local.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let (at, n) = (out.len() as u32, files.len() as u16);
    out.extend(&central);
    out.extend(b"PK\x05\x06\x00\x00\x00\x00");
    out.extend(n.to_le_bytes());
    out.extend(n.to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

#[test]
fn a_zip_with_one_disk_opens_it_read_only() {
    let dir = scratch("zip1");
    let path = dir.join("game.zip");
    std::fs::write(
        &path,
        stored_zip(&[("readme.txt", b"hi"), ("game.d64", &sample_d64())]),
    )
    .unwrap();
    let mut app = App::default();
    app.open(&path);
    assert!(
        app.pane.read_only_disk && app.pane.disk.is_none(),
        "{}",
        app.status
    );
    assert!(
        app.pane
            .title
            .ends_with("(game.d64 in game.zip, read-only)"),
        "{}",
        app.pane.title
    );
    assert_eq!(app.pane.nodes[0].name, "HELLO");
    // Saving can't write a disk image over the ZIP.
    app.apply(Act::Save);
    assert_eq!(std::fs::read(&path).unwrap()[..2], *b"PK");
}

#[test]
fn a_zip_of_several_lists_them_and_opens_one_on_double_click() {
    let dir = scratch("zip2");
    let path = dir.join("collection.zip");
    let mut damaged = stored_zip(&[("bad.prg", b"\x01\x08xyz")]);
    let at = damaged.windows(3).position(|w| w == b"xyz").unwrap();
    damaged[at] = b'X';
    std::fs::write(&path, &damaged).unwrap();
    let mut app = App::default();
    app.open(&path);
    assert_eq!(
        app.pane.nodes[0].data.as_ref().unwrap_err(),
        "it fails its CRC check"
    );

    std::fs::write(
        &path,
        stored_zip(&[
            ("disks/one.d64", &sample_d64()),
            ("disks/two.d64", &sample_d64()),
            ("notes.txt", b"some notes"),
        ]),
    )
    .unwrap();
    let mut app = App {
        out_dir: dir.display().to_string(),
        ..Default::default()
    };
    app.open(&path);
    assert!(app.pane.zip_listing);
    assert_eq!(app.pane.title, "collection.zip: ZIP archive, 3 file(s)");
    let rows: Vec<_> = app
        .pane
        .nodes
        .iter()
        .map(|n| (n.name.as_str(), n.badge.as_str(), n.detail.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("disks/one.d64", "d64", "double-click to open"),
            ("disks/two.d64", "d64", "double-click to open"),
            ("notes.txt", "", "")
        ]
    );
    // A text member extracts as usual.
    app.pane.selected = Some(2);
    app.apply(Act::Activate);
    assert_eq!(std::fs::read(dir.join("notes.txt")).unwrap(), b"some notes");
    // A disk image opens, read-only, in the pane.
    app.pane.selected = Some(1);
    app.apply(Act::Activate);
    assert!(app.pane.read_only_disk && !app.pane.zip_listing);
    assert!(
        app.pane
            .title
            .ends_with("(two.d64 in collection.zip, read-only)"),
        "{}",
        app.pane.title
    );
    assert_eq!(app.pane.opened_path.as_deref(), path.to_str());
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

/// A GEOS VLIR file lists at its whole size and extracts as NAME.cvt (it
/// used to list as 254 bytes: its record index). Uses the lharc D2M sample.
#[test]
fn geos_vlir_files_list_whole_and_extract_as_cvt() {
    let dir = match std::env::var("SECTOR64_SAMPLES") {
        Ok(p) => PathBuf::from(p),
        Err(_) => match std::env::var("HOME") {
            Ok(h) => PathBuf::from(h).join("Downloads/Sector64 Test Files"),
            Err(_) => return,
        },
    };
    let path = dir.join("cbm-prog_lharc-c-source-port.d2m");
    if !path.is_file() {
        eprintln!("skipping: lharc D2M sample not present");
        return;
    }
    let nodes = match open_path(&path).unwrap() {
        Opened::Disk(disk) => disk_nodes(&disk).1,
        Opened::ReadOnlyDisk(_, nodes, _) => nodes,
        _ => panic!("a D2M opens as a disk"),
    };
    let node = |name: &str| nodes.iter().find(|n| n.name == name).unwrap();
    let font = node("ViewFont").data.as_ref().unwrap();
    assert_eq!(font.len(), 1643);
    let cvt = sector64::parse_cvt(font).unwrap();
    assert_eq!(cvt.record_data[7].len(), 881);
    assert_eq!(extract_name("ViewFont", font), "ViewFont.cvt");
    assert_eq!(node("WrongisWrite 8.1").data.as_ref().unwrap().len(), 13057);
    // A plain file is as it was, and keeps its name.
    let plain = node("HEADER.C").data.as_ref().unwrap();
    assert_eq!(plain.len(), 19311);
    assert_eq!(extract_name("HEADER.C", plain), "HEADER.C");
}

/// A two-bank Ocean cartridge, from the CRT layout.
fn tiny_crt() -> Vec<u8> {
    let mut b = b"C64 CARTRIDGE   ".to_vec();
    b.extend(0x40u32.to_be_bytes());
    b.extend([1, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0]); // v1.0, Ocean, EXROM 0, GAME 0
    let mut name = b"TINY CART".to_vec();
    name.resize(32, 0);
    b.extend(name);
    for bank in 0u16..2 {
        b.extend(b"CHIP");
        b.extend(0x2010u32.to_be_bytes());
        b.extend(0u16.to_be_bytes());
        b.extend(bank.to_be_bytes());
        b.extend(0x8000u16.to_be_bytes());
        b.extend(0x2000u16.to_be_bytes());
        b.extend(vec![0xA0 + bank as u8; 0x2000]);
    }
    b
}

#[test]
fn a_crt_lists_its_banks_and_shows_its_hardware() {
    let dir = scratch("crt");
    let path = dir.join("tiny.crt");
    std::fs::write(&path, tiny_crt()).unwrap();
    let mut app = App::default();
    app.open(&path);
    let rows: Vec<(&str, &str)> = app
        .pane
        .nodes
        .iter()
        .map(|n| (n.name.as_str(), n.badge.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("TINY CART", "crt"),
            ("ROM BANK 00 8000-9FFF", "rom"),
            ("ROM BANK 01 8000-9FFF", "rom"),
        ],
        "{}",
        app.status
    );
    assert_eq!(
        app.pane.nodes[2].data.as_ref().unwrap(),
        &vec![0xA1; 0x2000]
    );
    app.pane.selected = Some(0);
    app.show_preview = true;
    app.preview_mode = PreviewMode::Crt;
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.frame_ui(ctx));
    let text = app.pane.hex_cache.as_ref().unwrap().3.clone();
    for want in [
        "Cartridge: \"TINY CART\"",
        "Hardware:  Ocean (ID 5)",
        "Mode:      16K game (EXROM 0, GAME 0)",
        "Chips:     2, 16 KiB in all",
        "   1  ROM     $8000  $2000",
    ] {
        assert!(text.contains(want), "{want:?} in:\n{text}");
    }
    // A bank row isn't a cartridge image; the preview says where to look.
    assert!(crt_preview(&[0xA1; 16]).contains("the first row is the whole cartridge"));

    // Extracting a bank writes its bytes under a usable name.
    app.out_dir = dir.display().to_string();
    app.pane.selected = Some(1);
    app.extract_selected();
    let bank = std::fs::read(dir.join("ROM BANK 00 8000-9FFF")).unwrap();
    assert_eq!(bank, vec![0xA0; 0x2000]);
}

#[test]
fn d80_d82_and_x64_disks_open_editable() {
    let dir = std::env::temp_dir().join(format!("s64-d80-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut d80 = Disk::format_d80("PET DISK", "80");
    d80.write_file("HELLO", FileType::Prg, &[1, 4, 0, 0])
        .unwrap();
    let mut x64 = vec![0x43, 0x15, 0x41, 0x64, 1, 2, 0, 35];
    x64.resize(64, 0);
    x64.extend_from_slice(Disk::format("WRAPPED", "64").as_bytes());
    let cases = [
        ("a.d80", d80.as_bytes().to_vec(), "disk.d80"),
        (
            "b.d82",
            Disk::format_d82("BIG", "82").as_bytes().to_vec(),
            "disk.d82",
        ),
        ("c.x64", x64, "disk.d64"),
    ];
    for (name, bytes, default) in cases {
        let p = dir.join(name);
        std::fs::write(&p, &bytes).unwrap();
        let Opened::Disk(disk) = open_path(&p).unwrap() else {
            panic!("{name} opens as an editable disk");
        };
        assert_eq!(disk.as_bytes(), &bytes[..], "{name} saves as it was");
        assert_eq!(default_disk_name(&disk), default);
    }
    let nodes = disk_nodes(&Disk::load(d80.as_bytes().to_vec()).unwrap()).1;
    assert_eq!(nodes[0].name, "HELLO");
    assert!(sector64::listing::opens("x.D80") && sector64::listing::opens("x.x64"));
    let _ = std::fs::remove_dir_all(&dir);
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

/// A CMD native disk (as tests/cmd_subdirs.rs builds one): TOP, then
/// subdirectory TOOLS holding EDIT and subdirectory DEEP.
fn cmd_disk_with_subdirectories() -> Disk {
    let mut d = vec![0u8; 1_658_880];
    let at = |t: usize, s: usize| ((t - 1) * 256 + s) * 256;
    d[at(1, 1)..at(1, 1) + 3].copy_from_slice(&[1, 34, b'H']);
    d[at(1, 1) + 4..at(1, 1) + 10].copy_from_slice(b"NESTED");
    d[at(1, 1) + 10..at(1, 1) + 20].fill(0xA0);
    d[at(1, 2) + 8] = 25; // last track
    d[at(1, 34) + 1] = 0xFF;
    for t in 1..=25usize {
        let bitmap = if t <= 7 {
            at(1, 2) + 0x20 + (t - 1) * 32
        } else {
            at(1, 3 + (t - 8) / 8) + ((t - 8) % 8) * 32
        };
        d[bitmap..bitmap + 32].fill(0xFF);
    }
    let t1 = at(1, 2) + 0x20;
    d[t1..t1 + 4].fill(0);
    d[t1 + 4] = 0x1F;
    let mut d = Disk::load(d).unwrap();
    // Where `name` is listed in the directory starting at `first`.
    let slot_of = |d: &Disk, first: (u8, u8), name: &str| {
        let (mut t, mut s) = first;
        while t != 0 {
            let b = d.block(t, s).unwrap();
            for o in (0..256).step_by(32) {
                let n: Vec<u8> = b[o + 5..o + 21]
                    .iter()
                    .copied()
                    .take_while(|&c| c != 0xA0)
                    .collect();
                if b[o + 2] != 0 && n == name.as_bytes() {
                    return (t, s, o);
                }
            }
            (t, s) = (b[0], b[1]);
        }
        panic!("{name} not found");
    };
    // Write `name` at the top, then move its entry to `dir`'s directory.
    let put = |d: &mut Disk, dir: (u8, u8), name: &str, data: &[u8]| {
        d.write_file(name, FileType::Prg, data).unwrap();
        if dir == (1, 34) {
            return (1, 34, slot_of(d, (1, 34), name).2);
        }
        let (t, s, o) = slot_of(d, (1, 34), name);
        let raw = d.block(t, s).unwrap()[o + 2..o + 32].to_vec();
        d.block_mut(t, s).unwrap()[o + 2..o + 32].fill(0);
        let b = d.block_mut(dir.0, dir.1).unwrap();
        let o = (0..256).step_by(32).find(|&o| b[o + 2] == 0).unwrap();
        b[o + 2..o + 32].copy_from_slice(&raw);
        (dir.0, dir.1, o)
    };
    // Make subdirectory `name` in the directory starting at `dir`, whose
    // header is `parent`; returns its own first directory block.
    let make_dir = |d: &mut Disk, dir: (u8, u8), parent: (u8, u8), name: &str| {
        let (t, s, o) = put(d, dir, name, &[0; 300]);
        let b = d.block_mut(t, s).unwrap();
        b[o + 2] = 0x86; // DIR, closed
        let header = (b[o + 3], b[o + 4]);
        let first = {
            let h = d.block(header.0, header.1).unwrap();
            (h[0], h[1])
        };
        let b = d.block_mut(first.0, first.1).unwrap();
        b.fill(0);
        b[1] = 0xFF;
        let h = d.block_mut(header.0, header.1).unwrap();
        h[2..].fill(0);
        h[2] = b'H';
        h[4..4 + name.len()].copy_from_slice(name.as_bytes());
        h[4 + name.len()..20].fill(0xA0);
        h[0x20..0x22].copy_from_slice(&[header.0, header.1]);
        h[0x22..0x24].copy_from_slice(&[parent.0, parent.1]);
        h[0x24..0x27].copy_from_slice(&[t, s, o as u8]);
        (first, header)
    };
    put(&mut d, (1, 34), "TOP", &[1, 8, 9]);
    let (tools, tools_header) = make_dir(&mut d, (1, 34), (1, 1), "TOOLS");
    put(&mut d, tools, "EDIT", &[2; 1000]);
    let (deep, _) = make_dir(&mut d, tools, tools_header, "DEEP");
    put(&mut d, deep, "INNER", b"\x01\x08deep");
    d
}

#[test]
fn a_cmd_subdirectory_opens_in_the_pane_and_files_are_edited_there() {
    let mut app = App {
        pane: Pane {
            disk: Some(EditDisk {
                disk: cmd_disk_with_subdirectories(),
                path: None,
                dirty: false,
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    app.pane.refresh();
    assert_eq!(names(&app), ["TOP", "TOOLS"]);
    assert!(app.pane.nodes[1]
        .data
        .as_ref()
        .unwrap_err()
        .contains("Enter"));

    // Enter on TOOLS opens it.
    app.apply(Act::Select(1));
    app.apply(Act::Activate);
    assert_eq!(names(&app), ["EDIT", "DEEP"]);
    assert!(app.pane.title.contains("   /TOOLS"), "{}", app.pane.title);
    assert_eq!(app.status, "In /TOOLS");

    // Files added, renamed and deleted go there, each one undo step.
    app.add("NOTES".into(), b"\x01\x08hello");
    assert_eq!(names(&app), ["EDIT", "DEEP", "NOTES"]);
    app.apply(Act::Select(0));
    app.pane.rename_to = "EDITOR".into();
    app.rename();
    app.apply(Act::Select(2));
    app.delete();
    assert_eq!(names(&app), ["EDITOR", "DEEP"]);
    app.apply(Act::Undo);
    assert_eq!(names(&app), ["EDITOR", "DEEP", "NOTES"]);
    let disk = &app.pane.disk.as_ref().unwrap().disk;
    let tree = disk.tree().unwrap();
    let paths: Vec<&str> = tree.iter().map(|t| t.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "TOP",
            "TOOLS",
            "TOOLS/EDITOR",
            "TOOLS/DEEP",
            "TOOLS/DEEP/INNER",
            "TOOLS/NOTES"
        ]
    );
    assert!(disk.validate().unwrap().is_clean());

    // Extract works on the rows shown: the node holds the file's bytes.
    assert_eq!(app.pane.nodes[2].data.as_ref().unwrap(), b"\x01\x08hello");

    // Down into DEEP, then Backspace (Cmd+Up on a Mac) back up twice.
    app.apply(Act::Select(1));
    app.apply(Act::Activate);
    assert_eq!(names(&app), ["INNER"]);
    assert!(
        app.pane.title.contains("   /TOOLS/DEEP"),
        "{}",
        app.pane.title
    );
    let ctx = egui::Context::default();
    let up = egui::Event::Key {
        key: if cfg!(target_os = "macos") {
            egui::Key::ArrowUp
        } else {
            egui::Key::Backspace
        },
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: if cfg!(target_os = "macos") {
            egui::Modifiers::COMMAND
        } else {
            egui::Modifiers::NONE
        },
    };
    let press_up = |app: &mut App| {
        let input = egui::RawInput {
            modifiers: match &up {
                egui::Event::Key { modifiers, .. } => *modifiers,
                _ => egui::Modifiers::NONE,
            },
            events: vec![up.clone()],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.frame_ui(ctx));
    };
    press_up(&mut app);
    assert_eq!(names(&app), ["EDITOR", "DEEP", "NOTES"]);
    assert_eq!(
        app.pane.selected,
        Some(1),
        "the subdirectory it came out of"
    );
    press_up(&mut app);
    assert_eq!(names(&app), ["TOP", "TOOLS"]);
    assert_eq!(app.pane.selected, Some(1));
    assert!(!app.pane.title.contains('/'), "{}", app.pane.title);
    // At the top it stays put, and the row is still there to open.
    press_up(&mut app);
    assert_eq!(names(&app), ["TOP", "TOOLS"]);

    // No boot menu inside a subdirectory.
    app.apply(Act::Activate);
    app.add_boot_menu();
    assert!(app.status.contains("go up to the top"), "{}", app.status);
}

#[test]
fn f5_copies_out_of_and_into_an_open_cmd_subdirectory() {
    let mut cmd = cmd_disk_with_subdirectories();
    let tools = cmd.find_entry("TOOLS").unwrap().unwrap();
    cmd.enter_subdirectory(&tools).unwrap();
    let mut src = Pane {
        disk: Some(EditDisk {
            disk: cmd,
            path: None,
            dirty: false,
        }),
        ..Default::default()
    };
    src.refresh();
    let mut d64 = Pane {
        disk: Some(EditDisk {
            disk: Disk::format("FLAT", "F1"),
            path: None,
            dirty: false,
        }),
        ..Default::default()
    };
    d64.refresh();
    // EDIT (row 0) out to the D64.
    assert_eq!(
        copy_rows(&src, &mut d64, &[0], "the D64"),
        "Copied \"EDIT\" to the D64"
    );
    let flat = &d64.disk.as_ref().unwrap().disk;
    let e = flat.find_entry("EDIT").unwrap().unwrap();
    assert_eq!(flat.read_entry(&e).unwrap(), vec![2; 1000]);
    // And back into TOOLS under another name.
    d64.disk
        .as_mut()
        .unwrap()
        .disk
        .rename_entry(0, "EDIT2")
        .unwrap();
    d64.refresh();
    assert_eq!(
        copy_rows(&d64, &mut src, &[0], "TOOLS"),
        "Copied \"EDIT2\" to TOOLS"
    );
    assert_eq!(names_of(&src), ["EDIT", "DEEP", "EDIT2"]);
    let disk = &src.disk.as_ref().unwrap().disk;
    assert!(disk.tree().unwrap().iter().any(|t| t.path == "TOOLS/EDIT2"));
    assert!(disk.validate().unwrap().is_clean());
}

fn names_of(pane: &Pane) -> Vec<String> {
    pane.nodes.iter().map(|n| n.name.clone()).collect()
}

#[test]
fn f5_copies_a_cmd_subdirectory_whole_or_flattened() {
    let pane_of = |disk: Disk| {
        let mut p = Pane {
            disk: Some(EditDisk {
                disk,
                path: None,
                dirty: false,
            }),
            ..Default::default()
        };
        p.refresh();
        p
    };
    let src = pane_of(cmd_disk_with_subdirectories());
    assert_eq!(names_of(&src), ["TOP", "TOOLS"]);

    // Onto another CMD disk, into its open TOOLS: TOOLS/TOOLS, whole.
    let mut other = cmd_disk_with_subdirectories();
    let tools = other.find_entry("TOOLS").unwrap().unwrap();
    other.enter_subdirectory(&tools).unwrap();
    let mut cmd = pane_of(other);
    let status = copy_rows(&src, &mut cmd, &[1], "the other pane");
    assert_eq!(status, "Copied 4 files to the other pane");
    assert_eq!(names_of(&cmd), ["EDIT", "DEEP", "TOOLS"]);
    let disk = &cmd.disk.as_ref().unwrap().disk;
    let paths: Vec<String> = disk.tree().unwrap().into_iter().map(|t| t.path).collect();
    assert!(
        paths.contains(&"TOOLS/TOOLS/DEEP/INNER".to_string()),
        "{paths:?}"
    );
    assert!(disk.validate().unwrap().is_clean());
    // One undo step takes the lot back off.
    assert_eq!(cmd.undo.len(), 1);
    let step = cmd.undo.pop().unwrap();
    cmd.restore(step.snapshot);
    assert_eq!(names_of(&cmd), ["EDIT", "DEEP"]);

    // Onto a D64: its files, named by their paths.
    let mut d64 = pane_of(Disk::format("FLAT", "F1"));
    copy_rows(&src, &mut d64, &[0, 1], "the D64");
    assert_eq!(names_of(&d64), ["TOP", "TOOLS/EDIT", "TOOLS/DEEP/INNER"]);

    // Into a new archive: the same.
    let mut archive = Pane {
        archive: Some(Vec::new()),
        ..Default::default()
    };
    copy_rows(&src, &mut archive, &[1], "the archive");
    archive.refresh();
    assert_eq!(names_of(&archive), ["TOOLS/EDIT", "TOOLS/DEEP/INNER"]);
}

#[test]
fn a_folder_becomes_a_disk_or_goes_onto_the_open_one() {
    let dir = std::env::temp_dir().join(format!("s64-folder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let src = dir.join("my games");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::write(src.join("pong.prg"), b"\x01\x08pong").unwrap();
    std::fs::write(src.join("notes.txt"), b"hi").unwrap();
    std::fs::write(src.join(".DS_Store"), b"junk").unwrap();

    // Dropped (or picked) with nothing open: a new, unsaved D64.
    let mut app = App::default();
    app.apply(Act::OpenDropped(src.clone(), 0));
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
    app.apply(Act::OpenDropped(big, 0));
    assert!(app.status.starts_with("Made a D81"), "{}", app.status);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_directory_exports_as_petscii_text_and_a_picture() {
    let mut app = app_with_disk();
    app.add("HELLO".into(), b"\x01\x08hi");
    let dir = std::env::temp_dir().join(format!("s64-dirx-{}", std::process::id()));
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

    // The picture needs the C64 font; without it, it says so.
    app.export_directory(DirExport::Png, &dir.join("d.png"));
    if find_c64_font().is_some() {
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
    } else {
        assert!(app.status.contains("C64 Pro Mono"), "{}", app.status);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ctrl+Up (Cmd+Up on a Mac, where it leaves a CMD subdirectory) doesn't
/// also move the selection, as a plain Up does.
#[test]
fn a_command_arrow_leaves_the_selection_alone() {
    let mut app = app_with_disk();
    app.add("ONE".into(), b"\x01\x08");
    app.add("TWO".into(), b"\x01\x08");
    app.apply(Act::Select(1));
    let ctx = egui::Context::default();
    let press = |app: &mut App, modifiers| {
        let input = egui::RawInput {
            modifiers,
            events: vec![egui::Event::Key {
                key: egui::Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.frame_ui(ctx));
    };
    press(&mut app, egui::Modifiers::COMMAND);
    assert_eq!(app.pane.selected, Some(1));
    press(&mut app, egui::Modifiers::NONE);
    assert_eq!(app.pane.selected, Some(0));
}

/// Run a few frames of the whole window at 1280 × 800 and return the last.
fn frames(app: &mut App, ctx: &egui::Context) -> egui::FullOutput {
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
    out
}

#[test]
fn the_hex_editor_writes_a_file_back_as_one_undo_step() {
    let mut app = app_with_disk();
    let data: Vec<u8> = [1, 8].into_iter().chain(0..100).collect();
    app.add("CODE".into(), &data);
    app.add("OTHER".into(), &[1, 8, 9]);
    app.apply(Act::Select(0));
    app.apply(Act::HexEdit);
    assert!(app.show_hex);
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
    app.show_map = true;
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

/// C64 Pro Mono's screen-code glyphs are the PETSCII ones: U+EE00 plus a
/// screen code draws what the PETSCII code that prints it draws, and the
/// codes from $80 are the same, reversed. Skipped without the font.
#[test]
fn the_fonts_screen_codes_match_its_petscii() {
    let Some(bytes) = find_c64_font() else {
        eprintln!("skipping: the C64 font isn't installed");
        return;
    };
    let font = ab_glyph::FontRef::try_from_slice(&bytes).unwrap();
    // Outlines rasterise a pixel or two differently at the edges of a
    // shape, so glyphs match when at most two pixels differ.
    let near = |a: [[bool; 8]; 8], b: [[bool; 8]; 8]| {
        a.iter()
            .flatten()
            .zip(b.iter().flatten())
            .filter(|(x, y)| x != y)
            .count()
            <= 2
    };
    for code in 0u8..0x80 {
        let p = sector64::screendump::screen_to_petscii(code);
        let want = crate::dirpng::glyph_bits(&font, petscii_glyph(p).unwrap());
        let normal = crate::dirpng::glyph_bits(&font, crate::dirpng::screen_glyph(code, false));
        assert!(near(normal, want), "screen code {code:02X}");
        let reversed =
            crate::dirpng::glyph_bits(&font, crate::dirpng::screen_glyph(code | 0x80, false));
        let inverse = want.map(|row| row.map(|b| !b));
        assert!(near(reversed, inverse), "screen code {:02X}", code | 0x80);
    }
    // The lower-case set has the small letters where the upper-case set
    // has capitals.
    let a = crate::dirpng::glyph_bits(&font, crate::dirpng::screen_glyph(1, false));
    let small_a = crate::dirpng::glyph_bits(&font, crate::dirpng::screen_glyph(1, true));
    assert_ne!(a, small_a);
    let big_a = crate::dirpng::glyph_bits(&font, crate::dirpng::screen_glyph(0x41, true));
    assert_eq!(a, big_a);
}

#[test]
fn a_screen_dump_previews_as_a_screen() {
    let mut app = app_with_disk();
    // "HI" in white at the top left, the rest spaces in light blue, with
    // a black border and background: 2002 bytes, not starting with 0.
    let mut dump = vec![0x20u8; 1000];
    dump[0] = 0x08;
    dump[1] = 0x09;
    let mut colours = vec![14u8; 1000];
    colours[0] = 1;
    colours[1] = 1;
    dump.extend(colours);
    dump.extend([0, 0]);
    app.add("SCREEN".into(), &dump);
    app.apply(Act::Select(0));
    app.show_preview = true;
    app.preview_mode = PreviewMode::Pic;
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let texts = drawn_texts(&frames(&mut app, &ctx));
    let has = |want: &str| texts.iter().any(|(t, _)| t.contains(want));
    let view = app.pane.pic_cache.as_ref().unwrap();
    if find_c64_font().is_none() {
        assert!(has("needs the C64 Pro Mono font"), "{texts:?}");
        return;
    }
    let (shown, _) = view.pic.as_ref().unwrap();
    assert!(has(
        "Text screen: screen codes and colours, border and background"
    ));
    assert!(has("UPPER CASE") && has("Save as PETSCII"));
    assert_eq!(shown.border, Some(0));
    // H's left stroke is white; the space beside the text is black.
    let column = |x: usize| {
        (0..8)
            .map(|y| shown.pixels[y * 320 + x])
            .collect::<Vec<_>>()
    };
    assert!(column(1).contains(&1), "{:?}", column(1));
    assert!(shown.pixels[..8 * 320]
        .iter()
        .enumerate()
        .all(|(i, &c)| c == if i % 320 < 16 { c } else { 0 }));

    // Saved as PETSCII, it's what the core makes.
    let dir = std::env::temp_dir().join(format!("s64-screen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("screen.seq");
    app.save_screen_petscii(&path);
    let want = sector64::screendump::detect(&dump)
        .unwrap()
        .to_petscii(false);
    assert_eq!(std::fs::read(&path).unwrap(), want);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Settings kept in memory, as eframe keeps them in its file.
#[derive(Default)]
struct MemStorage(std::collections::HashMap<String, String>);

impl eframe::Storage for MemStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.to_string(), value);
    }
    fn flush(&mut self) {}
}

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

/// TOOL-03: a folder of fake OpenCBM tools (shell scripts), for the Real
/// Drive jobs. Each logs its arguments to `<tool>.args` beside it.
#[cfg(unix)]
fn fake_drive_tools(tag: &str, scripts: &[(&str, &str)]) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch(tag);
    let tools = d.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    for (name, body) in scripts {
        let p = tools.join(name);
        std::fs::write(
            &p,
            format!("#!/bin/sh\necho \"$@\" > \"$(dirname \"$0\")/{name}.args\"\n{body}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let temp = d.join("temp");
    std::fs::create_dir_all(&temp).unwrap();
    (tools, temp)
}

/// Poll the drive job until it ends (at most 20 s).
#[cfg(unix)]
fn finish_drive_job(app: &mut App) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while app.drive.busy() {
        assert!(std::time::Instant::now() < until, "the job never ended");
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.drive_poll();
    }
}

/// What d64copy prints as it copies (its progress line, redrawn with
/// carriage returns, and the count at the end), with the libudev line
/// systemd 262 adds on stderr.
#[cfg(unix)]
const FAKE_D64COPY_OUTPUT: &str = r#"echo "/usr/lib/libudev.so.1: undefined symbol: keyctl" >&2
printf '\r 1:                          0%%     0/683'
printf '\r 1: *********************   3%%    21/683'
printf '\r 1: *********************               \n'
printf '\r35: *****************     100%%   683/683'
printf '\n683 blocks copied.\n'"#;

#[cfg(unix)]
#[test]
fn write_to_drive_copies_the_open_disk_with_d64copy_and_cleans_up() {
    let body = format!("cp \"$1\" \"$(dirname \"$0\")/written.d64\"\n{FAKE_D64COPY_OUTPUT}");
    let (tools, temp) = fake_drive_tools("drive-write", &[("d64copy", &body)]);
    let mut app = app_with_disk();
    app.add("GAME".into(), b"\x01\x08\x0b\x08");
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive.unit = 9;
    let (format, name) = app.drive_write_plan().unwrap();
    assert_eq!(
        (format, name.as_str()),
        (drive::Format::D64(35), "disk.d64")
    );
    app.drive_write(None);
    finish_drive_job(&mut app);
    assert_eq!(app.status, "Writing disk.d64 to drive 9: done");
    let written = std::fs::read(tools.join("written.d64")).unwrap();
    assert_eq!(
        written,
        app.pane.map_disk().unwrap().image_bytes(),
        "the disk with its unsaved file"
    );
    let args = std::fs::read_to_string(tools.join("d64copy.args")).unwrap();
    assert_eq!(args.trim(), "disk.d64 9");
    let log = app.drive.console.lock().unwrap().console.text();
    assert!(log.contains("683 blocks copied."), "{log}");
    assert!(
        log.contains("35: *****************     100%   683/683"),
        "{log}"
    );
    assert!(!log.contains("keyctl"), "{log}");
    assert!(log.ends_with("Done."), "{log}");
    assert_eq!(
        std::fs::read_dir(&temp).unwrap().count(),
        0,
        "temp folder removed"
    );
}

#[cfg(unix)]
#[test]
fn read_from_drive_saves_the_image_and_opens_it() {
    // Writes a blank D64 as the disk "read", as d64copy would.
    let blank = scratch("drive-read-src").join("blank.d64");
    std::fs::write(&blank, Disk::format("FROM DRIVE", "FD").image_bytes()).unwrap();
    let body = format!("cp '{}' \"$2\"\n{FAKE_D64COPY_OUTPUT}", blank.display());
    let (tools, temp) = fake_drive_tools("drive-read", &[("d64copy", &body)]);
    let to = temp.parent().unwrap().join("read.d64");
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    // Opening it takes over the status line.
    assert_eq!(app.status, "Loading read.d64…");
    assert_eq!(std::fs::read(&to).unwrap(), std::fs::read(&blank).unwrap());
    assert_eq!(
        std::fs::read_to_string(tools.join("d64copy.args"))
            .unwrap()
            .trim(),
        "8 disk.d64"
    );
    let loading = app.loading.as_ref().expect("the image is being opened");
    assert_eq!(loading.path, to);
    assert_eq!(
        std::fs::read_dir(&temp).unwrap().count(),
        0,
        "temp folder removed"
    );

    // With unsaved changes, it asks first.
    let mut app = app_with_disk();
    app.add("GAME".into(), b"\x01\x08");
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert!(matches!(&app.confirm, Some(Confirm::OpenFile(p)) if *p == to));
}

#[cfg(unix)]
#[test]
fn a_g64_is_read_with_nibread_then_converted_with_nibconv() {
    let (tools, temp) = fake_drive_tools(
        "drive-g64",
        &[
            (
                "nibread",
                "printf '\\n 1.0: (3:21) \\n17.0: (1:19) \\n41.0: (0:0)\\n'; echo NIB > \"$2\"",
            ),
            ("nibconv", "cat \"$1\" > \"$2\"; echo G64 >> \"$2\""),
        ],
    );
    let to = temp.parent().unwrap().join("protected.g64");
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive.read_format = drive::Format::G64;
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "NIB\nG64\n");
    let args = |t: &str| std::fs::read_to_string(tools.join(format!("{t}.args"))).unwrap();
    assert_eq!(args("nibread").trim(), "-D8 disk.nib");
    assert_eq!(args("nibconv").trim(), "disk.nib disk.g64");
}

#[cfg(unix)]
#[test]
fn a_drive_job_fails_on_the_tools_messages_even_when_they_exit_with_0() {
    let (tools, temp) = fake_drive_tools(
        "drive-fail",
        &[
            ("d64copy", "echo '[Fatal] drive 8 not present' >&2; exit 0"),
            ("nibread", "echo 'Floppy drive initialization failed'; exit 0"),
            ("cbmctrl", "echo '99, driver error,00,00'; echo 'cbmctrl: status: Resource temporarily unavailable' >&2; exit 1"),
        ],
    );
    let to = temp.parent().unwrap().join("never.d64");
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert_eq!(
        app.status,
        "Reading drive 8 into never.d64: failed: drive 8 not present"
    );
    assert!(!to.exists());
    assert!(app.loading.is_none());

    app.drive.read_format = drive::Format::G64;
    app.drive_read(to.with_extension("g64"), None);
    finish_drive_job(&mut app);
    assert!(
        app.status
            .ends_with("failed: Floppy drive initialization failed"),
        "{}",
        app.status
    );

    app.drive_run("Status of drive 9".into(), drive::status_steps(9), None);
    finish_drive_job(&mut app);
    // The last line it printed, from stdout or stderr, whichever came last.
    assert!(
        app.status
            .starts_with("Status of drive 9: failed: cbmctrl failed (exit code 1): "),
        "{}",
        app.status
    );
    let log = app.drive.console.lock().unwrap().console.text();
    assert!(log.contains("99, driver error,00,00"), "{log}");
}

#[cfg(unix)]
#[test]
fn cancel_interrupts_the_tool_so_it_can_reset_the_bus() {
    let (tools, temp) = fake_drive_tools(
        "drive-cancel",
        &[(
            "d64copy",
            "trap 'touch \"$(dirname \"$0\")/interrupted\"; exit 1' INT\n\
             printf '\\r 1: *   0%%     0/683'\n\
             while true; do sleep 0.05; done",
        )],
    );
    let mut app = app_with_disk();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive_write(None);
    assert!(app.drive.busy());
    // Wait for its first output, then cancel.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.drive.console.lock().unwrap().progress.is_none() {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.drive.cancel();
    finish_drive_job(&mut app);
    assert!(
        tools.join("interrupted").exists(),
        "it got Ctrl+C, not a kill"
    );
    assert!(app.status.contains("cancelled"), "{}", app.status);
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
}

#[test]
fn write_to_drive_names_the_tool_a_g64_needs_and_refuses_cmd_disks() {
    let mut app = app_with_disk();
    app.pane.opened_path = Some("/somewhere/Protected.G64".into());
    assert_eq!(
        app.drive_write_plan(),
        Ok((drive::Format::D64(35), "Protected.d64".to_string())),
        "an editable disk is written as a D64"
    );
    let disk = app.pane.disk.take().unwrap().disk;
    app.pane.ro_disk = Some(disk);
    app.pane.read_only_disk = true;
    assert_eq!(
        app.drive_write_plan(),
        Ok((drive::Format::G64, "Protected.g64".to_string()))
    );
    app.pane.ro_disk = None;
    app.pane.read_only_disk = false;
    app.pane.opened_path = None;
    assert!(app.drive_write_plan().unwrap_err().contains("open a disk"));
}

#[test]
fn the_real_drive_window_opens_from_tools_and_closes_with_esc() {
    let mut app = App::default();
    app.drive.show = true;
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| app.frame_ui(ctx));
    assert!(app.drive.show);
    let input = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.frame_ui(ctx));
    assert!(!app.drive.show);
}

#[cfg(unix)]
#[test]
fn a_drive_error_fails_directory_and_commands_but_status_just_shows_it() {
    // Replies as the real drive gave them; `cbmctrl` exits with 0.
    let (tools, temp) = fake_drive_tools(
        "drive-dos",
        &[(
            "cbmctrl",
            "case \"$1\" in\n\
             dir) echo '74,drive not ready,00,00' ;;\n\
             command) ;;\n\
             status) cat \"$(dirname \"$0\")/status\" ;;\n\
             esac",
        )],
    );
    let run = |app: &mut App, title: &str, steps: Vec<drive::Step>| {
        app.drive_run(title.into(), steps, None);
        finish_drive_job(app);
    };
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    std::fs::write(tools.join("status"), "21,read error,18,00\n").unwrap();
    run(&mut app, "Status of drive 8", drive::status_steps(8));
    assert_eq!(app.status, "Status of drive 8: 21,read error,18,00");
    run(&mut app, "Directory of drive 8", drive::dir_steps(8));
    assert_eq!(
        app.status,
        "Directory of drive 8: failed: the drive says 74,drive not ready,00,00"
    );
    std::fs::write(tools.join("status"), "31,syntax error,00,00\n").unwrap();
    run(&mut app, "Sending X", drive::command_steps(8, "x"));
    assert_eq!(
        app.status,
        "Sending X: failed: the drive says 31,syntax error,00,00"
    );
    std::fs::write(tools.join("status"), "00, ok,00,00\n").unwrap();
    run(
        &mut app,
        "Sending N0:TEST,01",
        drive::command_steps(8, "n0:test,01"),
    );
    assert_eq!(app.status, "Sending N0:TEST,01: 00, ok,00,00");
    let log = app.drive.console.lock().unwrap().console.text();
    assert!(log.ends_with("00, ok,00,00\nDone."), "{log}");
}

/// nibtools print with stdio and never flush: through a pipe, their lines
/// would all come at the end. A buffered C program stands in for nibread;
/// its track lines must show (and move the progress bar) while it runs.
/// Skipped without a C compiler or `stdbuf`.
#[cfg(unix)]
#[test]
fn nibtools_output_shows_as_it_comes_though_they_never_flush() {
    let (tools, temp) = fake_drive_tools("drive-buffered", &[("nibconv", "cat \"$1\" > \"$2\"")]);
    if drive::find_tool("stdbuf", "").is_none() {
        eprintln!("skipped: no stdbuf");
        return;
    }
    let halfway = tools.join("halfway");
    let src = tools.join("nibread.c");
    let program = r#"#include <stdio.h>
#include <unistd.h>
int main(int c, char **v) {
    for (int t = 1; t <= 41; t++) {
        printf("\n%4.1f: (3) 7669 [CBM OK]", (float)t);
        if (t == 20) { FILE *f = fopen(HALFWAY, "w"); fclose(f); sleep(2); }
    }
    FILE *f = fopen(v[c - 1], "w"); fputs("NIB", f); fclose(f);
    printf("\n");
    return 0;
}
"#;
    let define = format!("#define HALFWAY \"{}\"\n", halfway.display());
    std::fs::write(&src, define + program).unwrap();
    let built = std::process::Command::new("cc")
        .arg("-o")
        .arg(tools.join("nibread"))
        .arg(&src)
        .status();
    if !built.is_ok_and(|s| s.success()) {
        eprintln!("skipped: no C compiler");
        return;
    }
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive.read_format = drive::Format::G64;
    let to = temp.parent().unwrap().join("slow.g64");
    app.drive_read(to.clone(), None);
    // While it sleeps halfway, its first twenty tracks are already shown.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !halfway.exists() {
        assert!(std::time::Instant::now() < until, "it never got halfway");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    {
        let sh = app.drive.console.lock().unwrap();
        assert!(
            sh.console.text().contains("19.0: (3)"),
            "{}",
            sh.console.text()
        );
        assert!(sh.progress.is_some_and(|p| p > 0.4), "{:?}", sh.progress);
    }
    finish_drive_job(&mut app);
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "NIB");
}
