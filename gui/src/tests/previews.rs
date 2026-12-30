//! The preview pane and the files it shows: hex, text, BASIC, graphics, pictures, SID, CRT.

use super::*;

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
    let mut him = vec![0x00, 0x40, 0x00, 0x50, 0xF2, 0x7F];
    him.resize(3000, 1);
    let why = pic_failure(&him, None);
    assert!(why.contains("packed Hires Manager picture"), "{why}");
    assert_eq!(c64_color(6), c64::bg());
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
         080D  EE 20 D0  INC EXTCOL\n\
         0810  60        RTS\n"
    );
    // A loop's start gets a label; an address inside an instruction is
    // that label plus how far in.
    assert_eq!(
        dis_preview(&[0x00, 0xC0, 0xCA, 0xD0, 0xFD, 0x4C, 0x04, 0xC0], true),
        "; loads at $C000\n\
         LC000:\n\
         C000  CA        DEX\n\
         C001  D0 FD     BNE LC000\n\
         LC003:\n\
         C003  4C 04 C0  JMP LC003+1\n"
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
    // All $11 packed: an Amica Paint picture.
    let amica = [&[0x00, 0x40][..], &[0xC2, 0, 0x11].repeat(40), &[0xC2, 0]].concat();
    app.add("AMICA".into(), &amica);
    let found: Vec<_> = gallery_pictures(&app.pane.nodes)
        .into_iter()
        .map(|(i, p)| (app.pane.nodes[i].name.clone(), p.format))
        .collect();
    assert_eq!(
        found,
        [
            ("KOALA PIC".to_string(), PicFormat::Koala),
            ("ART".to_string(), PicFormat::ArtStudio),
            ("AMICA".to_string(), PicFormat::AmicaPaint),
        ]
    );

    app.dual = true;
    app.apply(Act::ToggleGallery);
    assert!(app.windows.is_open(Win::Gallery));
    app.apply(Act::ShowPicture(2));
    assert_eq!(app.pane.selected, Some(2));
    assert!(app.preview_mode == PreviewMode::Pic);
    assert!(app.show_preview && !app.dual);
    app.apply(Act::ToggleGallery);
    assert!(!app.windows.is_open(Win::Gallery) && app.gallery.is_none());
}

#[test]
fn hex_preview_highlights_the_match_in_both_columns() {
    let data: Vec<u8> = (0u8..40).collect();
    let dump = hexdump(&data, 64);
    let job = hex_marked_layout(&dump, 7, 3, egui::FontId::monospace(10.0), Color32::WHITE);
    let marked: String = job
        .sections
        .iter()
        .filter(|s| s.format.background == c64::accent_dim())
        .map(|s| &job.text[s.byte_range.clone()])
        .collect::<Vec<_>>()
        .join("|");
    // Bytes 7, 8 and 9 (across the gap after the eighth), then their text.
    assert_eq!(marked, "07|08|09|...");
    assert_eq!(job.text, dump);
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
    assert!(dis.contains("STA SIGVOL"), "{dis}");

    // Anything else says why there's nothing to show.
    assert!(sid_preview(&[0x01, 0x08, 0, 0]).starts_with("(not a SID music file"));
    assert!(sid_preview(b"PSID").contains("damaged or cut short"));
}

#[test]
fn graphics_names_draw_with_the_c64_fonts_glyphs() {
    let mut raw = [0xA0; 16];
    raw[..4].copy_from_slice(&[b'H', 0x60, 0xB0, b'.']);
    assert_eq!(petscii_glyph(0x60), Some('\u{E060}'));
    assert_eq!(petscii_glyph(0x05), None, "a control code");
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
    assert_eq!(name_cell_text(b'A'), "A");
    assert_eq!(name_cell_text(0xC1), "\u{E0C1}");
    assert_eq!(name_cell_text(0x85), "85", "a control code shows as hex");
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

/// The C64 font's screen-code glyphs are the PETSCII ones: U+EE00 plus a
/// screen code draws what the PETSCII code that prints it draws, and the
/// codes from $80 are the same, reversed. Checked for the built-in font
/// (pixel for pixel) and for C64 Pro Mono when it's installed.
#[test]
fn the_fonts_screen_codes_match_its_petscii() {
    let mut fonts = vec![(BUILTIN_FONT.to_vec(), 0)];
    match find_c64_font() {
        // Its outlines rasterise a pixel or two differently at the edges
        // of a shape, so its glyphs match when at most two pixels differ.
        Some(b) => fonts.push((b, 2)),
        None => eprintln!("C64 Pro Mono isn't installed: checking the built-in font only"),
    }
    for (bytes, slack) in fonts {
        let font = ab_glyph::FontRef::try_from_slice(&bytes).unwrap();
        let near = |a: [[bool; 8]; 8], b: [[bool; 8]; 8]| {
            a.iter()
                .flatten()
                .zip(b.iter().flatten())
                .filter(|(x, y)| x != y)
                .count()
                <= slack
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
}

/// APP-40: the built-in font draws Unscii's pixels exactly, at the same
/// place in the cell as C64 Pro Mono (rows from unscii-8.hex).
#[test]
fn the_built_in_font_draws_unsciis_pixels() {
    let font = ab_glyph::FontRef::try_from_slice(BUILTIN_FONT).unwrap();
    let bits = |rows: [u8; 8]| rows.map(|r| std::array::from_fn(|x| r & (0x80 >> x) != 0));
    let a = bits([0x18, 0x3C, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x00]); // U+0041
    let ball = bits([0x00, 0x3C, 0x7E, 0x7E, 0x7E, 0x7E, 0x3C, 0x00]); // U+25CF
    let shade = bits([0xCC, 0xCC, 0x33, 0x33, 0xCC, 0xCC, 0x33, 0x33]); // our own
    use crate::dirpng::{glyph_bits, screen_glyph};
    assert_eq!(glyph_bits(&font, 'A'), a);
    assert_eq!(glyph_bits(&font, screen_glyph(0x01, false)), a);
    assert_eq!(glyph_bits(&font, petscii_glyph(0xD1).unwrap()), ball);
    assert_eq!(glyph_bits(&font, screen_glyph(0x66, false)), shade);
    // The interface's own symbols are there (⚠ comes from egui's font).
    use ab_glyph::Font as _;
    for c in "…—·▸×•→–π✓◀▶▲▼⌘£≤►°".chars() {
        assert_ne!(font.glyph_id(c).0, 0, "{c} is missing");
    }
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
    let dir = crate::test_temp::dir("s64-screen");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("screen.seq");
    app.save_screen_petscii(&path);
    let want = sector64::screendump::detect(&dump)
        .unwrap()
        .to_petscii(false);
    assert_eq!(std::fs::read(&path).unwrap(), want);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plus_4_and_pet_programs_list_in_their_basic() {
    use BasicDialect::{V35, V4};
    for (dialect, text, note) in [
        (V35, "10 TRAP 50:PRINT RLUM(1)\n", "(listed as BASIC 3.5)\n"),
        (V4, "10 DLOAD\"MENU\"\n", "(listed as BASIC 4.0)\n"),
    ] {
        let prg = tokenize(text, dialect, None).unwrap().prg;
        assert_eq!(basic_preview(&prg, None), format!("{note}{text}"));

        // List Selected puts it in the editor in that dialect, and the editor
        // makes the same program of it; the settings keep the dialect.
        let mut app = app_with_disk();
        let disk = app.pane.disk.as_mut().unwrap();
        disk.disk.write_file("PROG", FileType::Prg, &prg).unwrap();
        app.pane.refresh();
        app.apply(Act::Select(0));
        app.basic_from_selected();
        assert_eq!((app.basic.dialect, app.basic.load), (dialect, None));
        assert_eq!(app.basic.check().as_ref().unwrap().prg, prg);
        let mut kept = MemStorage::default();
        eframe::App::save(&mut app, &mut kept);
        assert_eq!(App::new(&[], Some(&kept)).basic.dialect, dialect);
    }
    // Settings written before there were five.
    for (n, d) in [
        (0, BasicDialect::V2),
        (1, BasicDialect::V7),
        (2, BasicDialect::Simons),
    ] {
        assert_eq!(restored_dialect(n), d);
    }
}

#[test]
fn a_program_saves_as_source_from_dis() {
    let mut app = app_with_disk();
    app.add("LOOP".into(), &[0x00, 0xC0, 0xCA, 0xD0, 0xFD, 0x60]);
    app.add("TUNE".into(), &{
        let mut sid = b"PSID\0\x02\0\x7C".to_vec();
        sid.resize(0x7C, 0);
        sid.extend([0x00, 0x10, 0x60]);
        sid
    });
    app.apply(Act::Select(0));
    app.show_preview = true;
    app.preview_mode = PreviewMode::Dis;
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let texts = drawn_texts(&frames(&mut app, &ctx));
    let has = |texts: &[(String, _)], want: &str| texts.iter().any(|(t, _)| t.contains(want));
    assert!(has(&texts, "Save as Source") && has(&texts, "LC000:"));

    let dir = crate::test_temp::dir("s64-source");
    let path = dir.join("loop.asm");
    app.save_source(&path, sector64::asm::Assembler::Acme);
    let src = std::fs::read_to_string(&path).unwrap();
    assert!(src.contains("LC000           dex\n"), "{src}");
    assert!(app.status.contains("as ACME source"), "{}", app.status);

    // Not for a SID file, whose header isn't code.
    let tune = app
        .pane
        .nodes
        .iter()
        .position(|n| n.name == "TUNE")
        .unwrap();
    app.apply(Act::Select(tune));
    let texts = drawn_texts(&frames(&mut app, &ctx));
    assert!(!has(&texts, "Save as Source"));
    let _ = std::fs::remove_dir_all(dir);
}

/// Frames of the whole window on a `size` screen, the first with `events`.
fn frames_sized(
    ctx: &egui::Context,
    app: &mut App,
    size: egui::Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let input = |events| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let mut out = ctx.run(input(events), |ctx| app.frame_ui(ctx));
    for _ in 0..2 {
        out = ctx.run(input(vec![]), |ctx| app.frame_ui(ctx));
    }
    out
}

/// A Koala Painter file whose bitmap bytes come from `seed`.
fn koala(seed: u32) -> Vec<u8> {
    let mut k = vec![0x00, 0x60];
    k.extend((0..10001u32).map(|i| (i * seed) as u8));
    k
}

/// The gallery's thumbnails as drawn: each one's row, and where it is.
fn thumbnails(app: &App, out: &egui::FullOutput) -> Vec<(usize, egui::Rect)> {
    let g = app.gallery.as_ref().expect("the gallery is made");
    let drawn = drawn_images(out);
    g.pics
        .iter()
        .filter_map(|p| {
            drawn
                .iter()
                .find(|(t, _)| *t == p.tex.id())
                .map(|&(_, r)| (p.node, r))
        })
        .collect()
}

/// Hand test 31: a click on a thumbnail, as drawn, selects its file and
/// shows it in the PIC preview, from dual-pane view too.
#[test]
fn clicking_a_thumbnail_selects_it_and_shows_it_in_the_preview() {
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    let mut app = app_with_disk();
    app.add("FIRST".into(), &koala(7));
    app.add("PROGRAM".into(), &[1, 8, 0, 0]);
    app.add("SECOND".into(), &koala(3));
    app.apply(Act::Select(1));
    app.dual = true;
    app.apply(Act::ToggleGallery);
    let out = frames_sized(&ctx, &mut app, size, vec![]);
    let thumbs = thumbnails(&app, &out);
    assert_eq!(thumbs.iter().map(|t| t.0).collect::<Vec<_>>(), [0, 2]);
    let pos = thumbs[1].1.center();
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frames_sized(
        &ctx,
        &mut app,
        size,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    frames_sized(&ctx, &mut app, size, vec![button(false)]);
    assert_eq!(app.pane.selected, Some(2), "SECOND is selected");
    assert!(app.preview_mode == PreviewMode::Pic && app.show_preview);
    assert!(!app.dual, "the preview takes the second pane's place");
    assert!(app.windows.is_open(Win::Gallery), "the gallery stays open");
    // The picture is what the preview draws, at more than thumbnail size.
    let out = frames_sized(&ctx, &mut app, size, vec![]);
    let small = thumbs[1].1;
    let big = drawn_images(&out)
        .into_iter()
        .map(|(_, r)| r)
        .filter(|r| {
            r.width() > small.width() * 1.5 && (r.height() / r.width() - 0.625).abs() < 0.05
        })
        .count();
    assert!(big >= 1, "no full-size picture drawn");
}

/// Hand test 32: dragging the gallery window's corner resizes it and the
/// thumbnails flow to its new width; adding, deleting and undoing a file
/// while it's open changes the thumbnails to match.
#[test]
fn the_gallery_resizes_and_follows_the_listing() {
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    let mut app = app_with_disk();
    for (i, name) in ["ONE", "TWO", "THREE", "FOUR"].into_iter().enumerate() {
        app.add(name.into(), &koala(3 + i as u32));
    }
    app.apply(Act::ToggleGallery);
    let out = frames_sized(&ctx, &mut app, size, vec![]);
    let rows = |t: &[(usize, egui::Rect)]| {
        let mut ys: Vec<i32> = t.iter().map(|(_, r)| r.min.y.round() as i32).collect();
        ys.dedup();
        ys.len()
    };
    let before = thumbnails(&app, &out);
    assert_eq!(before.len(), 4);
    let window = |ctx: &egui::Context| {
        ctx.memory(|m| m.area_rect(egui::Id::new("PICTURE GALLERY")))
            .expect("the gallery window's place")
    };
    let wide = window(&ctx);

    // Drag the bottom-right corner 300 points left.
    let from = wide.right_bottom() - egui::vec2(2.0, 2.0);
    let to = from - egui::vec2(300.0, 0.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frames_sized(
        &ctx,
        &mut app,
        size,
        vec![egui::Event::PointerMoved(from), button(from, true)],
    );
    for step in 1..=10 {
        let at = from + (to - from) * (step as f32 / 10.0);
        frames_sized(&ctx, &mut app, size, vec![egui::Event::PointerMoved(at)]);
    }
    frames_sized(&ctx, &mut app, size, vec![button(to, false)]);
    let out = frames_sized(&ctx, &mut app, size, vec![]);
    let narrow = window(&ctx);
    assert!(
        narrow.width() < wide.width() - 200.0,
        "{wide:?} -> {narrow:?}"
    );
    let after = thumbnails(&app, &out);
    assert_eq!(app.gallery.as_ref().unwrap().pics.len(), 4);
    // The last may be scrolled out of sight now.
    assert!(after.len() >= 3, "{after:?}");
    assert!(
        rows(&after) > rows(&before),
        "fewer to a row: {before:?} -> {after:?}"
    );
    for (_, r) in &after {
        assert!(
            r.min.x >= narrow.min.x && r.max.x <= narrow.max.x,
            "{r:?} in {narrow:?}"
        );
    }

    // Add, delete and undo with it open.
    let shown = |app: &mut App| {
        let out = frames_sized(&ctx, app, size, vec![]);
        let g = app.gallery.as_ref().unwrap();
        let names: Vec<String> = g.pics.iter().map(|p| p.name.clone()).collect();
        // Those in sight are the first ones, in order.
        let drawn: Vec<String> = thumbnails(app, &out)
            .iter()
            .map(|&(node, _)| app.pane.nodes[node].name.clone())
            .collect();
        assert!(!drawn.is_empty() && names.starts_with(&drawn), "{drawn:?}");
        names
    };
    app.add("FIVE".into(), &koala(11));
    assert_eq!(shown(&mut app), ["ONE", "TWO", "THREE", "FOUR", "FIVE"]);
    app.apply(Act::Select(1));
    app.apply(Act::Delete);
    assert_eq!(shown(&mut app), ["ONE", "THREE", "FOUR", "FIVE"]);
    app.apply(Act::Undo);
    assert_eq!(shown(&mut app), ["ONE", "TWO", "THREE", "FOUR", "FIVE"]);
}

/// On a narrow screen the gallery opens inside it, its thumbnails wrapped
/// to its width (it used to put four to a row whatever the width).
#[test]
fn the_gallery_fits_a_narrow_screen() {
    let ctx = egui::Context::default();
    let size = egui::vec2(600.0, 700.0);
    let mut app = app_with_disk();
    for (i, name) in ["ONE", "TWO", "THREE", "FOUR"].into_iter().enumerate() {
        app.add(name.into(), &koala(3 + i as u32));
    }
    app.apply(Act::ToggleGallery);
    let out = frames_sized(&ctx, &mut app, size, vec![]);
    let window = ctx
        .memory(|m| m.area_rect(egui::Id::new("PICTURE GALLERY")))
        .unwrap();
    assert!(window.max.x <= size.x, "{window:?} on a {size:?} screen");
    for (_, r) in thumbnails(&app, &out) {
        assert!(r.max.x <= window.max.x, "{r:?} outside {window:?}");
    }
}
