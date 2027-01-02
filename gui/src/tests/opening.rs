//! Opening files: background loads, ZIPs, Zip-Code sets, D80/D82/X64, CMD subdirectories.

use super::*;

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
    assert_eq!(app.status, "1 file in game.d64");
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

/// A ZIP of stored members, built from the ZIP layout.
pub(super) fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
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
fn d80_d82_and_x64_disks_open_editable() {
    let dir = crate::test_temp::dir("s64-d80");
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

/// A file that won't open says why in plain words, naming it: a disk
/// image's size and the sizes it could be, a missing file, a folder, an
/// unknown type, a damaged archive.
#[test]
fn a_file_that_wont_open_says_why_in_plain_words() {
    let dir = scratch("why-not");
    let write = |name: &str, bytes: &[u8]| {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    };
    let cases: Vec<(PathBuf, &[&str])> = vec![
        (
            write("short.d64", &vec![0u8; 50_000]),
            &[
                "short.d64 isn't a D64",
                "It's 50,000 bytes",
                "174,848 bytes",
            ],
        ),
        (
            write("odd.d81", &vec![0u8; 1000]),
            &["odd.d81 isn't a D81", "819,200 bytes"],
        ),
        (
            dir.join("gone.d64"),
            &["gone.d64 isn't there", "moved, renamed or deleted"],
        ),
        (
            write("notes.xyz", b"hello"),
            &["doesn't open .xyz files (notes.xyz)", "D64, D71, D81"],
        ),
        (
            write("broken.lnx", b"not a lynx archive at all"),
            &["broken.lnx looks damaged, or isn't really a .lnx file"],
        ),
    ];
    for (path, want) in cases {
        let mut app = App::default();
        app.open(&path);
        assert!(app.status.starts_with("Error: "), "{}", app.status);
        for w in want {
            assert!(app.status.contains(w), "{w:?} not in {:?}", app.status);
        }
        assert_eq!(
            app.pane.open_error.as_deref(),
            app.status.strip_prefix("Error: ")
        );
    }
    // A folder opened as a file (open_path, not the folder-to-disk route).
    let err = files::open_path(&dir).err().unwrap();
    assert!(err.contains("why-not is a folder"), "{err}");
}

/// What an empty window shows: why the last file didn't open, with Open
/// Another…; a disk with no files under its header; and a hint when a
/// disk lists no files but blocks on it are in use.
#[test]
fn an_empty_window_says_why_or_what_to_do_next() {
    let ctx = egui::Context::default();
    let texts = |app: &mut App| -> Vec<String> {
        let out = frames(app, &ctx);
        drawn_texts(&out).into_iter().map(|t| t.0).collect()
    };
    let has = |texts: &[String], want: &str| texts.iter().any(|t| t.contains(want));

    let dir = scratch("empty-window");
    let mut app = App::default();
    app.open(&dir.join("gone.d64"));
    let t = texts(&mut app);
    assert!(has(&t, "COULDN'T OPEN THAT FILE"), "{t:?}");
    assert!(has(&t, "gone.d64 isn't there"), "{t:?}");
    assert!(has(&t, "Open Another"), "{t:?}");

    // A blank disk: its header, then what to do.
    let blank = dir.join("blank.d64");
    std::fs::write(&blank, Disk::format("BLANK", "01").as_bytes()).unwrap();
    app.open(&blank);
    let t = texts(&mut app);
    assert!(app.pane.open_error.is_none());
    assert!(has(&t, "\"BLANK\""), "{t:?}");
    assert!(has(&t, "No files on this disk yet."), "{t:?}");
    assert!(!has(&t, "COULDN'T OPEN"), "{t:?}");

    // Blocks allocated in the BAM that no file owns: the directory may be
    // damaged.
    let mut disk = Disk::format("LOST", "01");
    disk.write_file("GONE", FileType::Prg, &[1; 3000]).unwrap();
    let mut bytes = disk.as_bytes().to_vec();
    // Blank the directory block (track 18, sector 1) but keep the BAM.
    let dir_block = 91_392 + 256;
    bytes[dir_block + 2..dir_block + 256].fill(0);
    let lost = dir.join("lost.d64");
    std::fs::write(&lost, bytes).unwrap();
    app.open(&lost);
    assert!(app.pane.nodes.is_empty());
    let t = texts(&mut app);
    assert!(has(&t, "blocks on it are in use"), "{t:?}");
    assert!(has(&t, "Disk Health"), "{t:?}");
}

/// A G64 or NIB named .d64 is still one: Save must not write a D64 over it.
#[test]
fn a_g64_named_d64_opens_read_only() {
    let dir = scratch("misnamed");
    let path = dir.join("really-a-g64.d64");
    let g64 = sector64::g64::from_disk(&Disk::format("RAW", "RW")).unwrap();
    std::fs::write(&path, g64).unwrap();
    let mut app = App::new(&[path.display().to_string()], None);
    finish_loading(&mut app);
    assert!(app.pane.disk.is_none() && app.pane.read_only_disk);
    assert_eq!(app.pane.map_disk().unwrap().raw_format(), Some("G64"));
}

/// A CMD image with a 1541, a 1571 and a 1581 partition, one file in each.
fn cmd_image(kind: sector64::partition::ContainerKind) -> Vec<u8> {
    let mut a = Disk::format("GAMES", "41");
    a.write_file("PACMAN", FileType::Prg, &[1; 3000]).unwrap();
    let mut b = Disk::format_d71("WORK", "71");
    b.write_file("LETTER", FileType::Seq, b"DEAR SIR").unwrap();
    let mut c = Disk::format_d81("BIG", "81");
    c.write_file("ATLAS", FileType::Prg, &[3; 9000]).unwrap();
    sector64::partition::build(kind, &[("GAMES", &a), ("WORK", &b), ("BIG", &c)]).unwrap()
}

#[test]
fn a_cmd_images_partitions_are_shown_edited_and_saved_one_at_a_time() {
    use sector64::partition::ContainerKind;
    for (kind, name) in [
        (ContainerKind::D4m, "fd.d4m"),
        (ContainerKind::Dhd, "hd.dhd"),
    ] {
        let dir = scratch(name);
        let path = dir.join(name);
        let image = cmd_image(kind);
        std::fs::write(&path, &image).unwrap();
        let mut app = App::default();
        app.open(&path);
        assert!(app.pane.disk.is_some(), "{name}: {}", app.status);
        assert_eq!(names(&app), ["PACMAN"]);

        // The picker is drawn, with the partition shown.
        let ctx = egui::Context::default();
        let texts: Vec<String> = drawn_texts(&frames(&mut app, &ctx))
            .into_iter()
            .map(|(t, _)| t)
            .collect();
        assert!(texts.iter().any(|t| t == "Partition:"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "1: GAMES (1541)"), "{texts:?}");
        let of = format!("of 3 in this {} image", kind.name());
        assert!(texts.contains(&of), "{texts:?}");

        app.apply(Act::Partition(3));
        assert_eq!(app.status, "Partition 3, \"BIG\"");
        assert_eq!(names(&app), ["ATLAS"]);
        assert_eq!(app.pane.selected, Some(0));
        assert!(!app.pane.is_dirty());
        app.add("NEW".into(), &[7; 2000]);
        assert!(app.pane.is_dirty());
        // The change stays in the image while another partition is shown.
        app.apply(Act::Partition(2));
        assert_eq!(names(&app), ["LETTER"]);
        assert!(app.pane.is_dirty());
        app.save_to(path.clone());
        assert!(app.status.starts_with("Saved "), "{}", app.status);
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(saved.len(), image.len(), "{name}: the whole image");
        let three = Disk::load_partition(saved.clone(), 3).unwrap();
        let e = three.find_entry("NEW").unwrap().unwrap();
        assert_eq!(three.read_entry(&e).unwrap(), vec![7; 2000]);
        for n in [1, 2] {
            let was = Disk::load_partition(image.clone(), n).unwrap();
            let now = Disk::load_partition(saved.clone(), n).unwrap();
            assert!(
                was.image_bytes() == now.image_bytes(),
                "{name}: partition {n}"
            );
        }

        // Saved under a plain disk's name, it's that partition alone.
        let alone = dir.join("work.d71");
        app.save_to(alone.clone());
        let d71 = std::fs::read(&alone).unwrap();
        assert_eq!(d71.len(), 349_696);
        let d = Disk::load(d71).unwrap();
        assert_eq!(d.header().unwrap().name, "WORK");
        assert!(d.partition().is_none());

        // A partition that isn't there changes nothing.
        app.apply(Act::Partition(1));
        app.apply(Act::Partition(9));
        assert_eq!(
            app.status,
            "Can't show partition 9: it has no partition 9 that holds a disk"
        );
        assert_eq!(names(&app), ["PACMAN"]);
        // Undo goes back to the image as it was, whichever partition is up.
        app.apply(Act::Partition(2));
        app.add("MORE".into(), &[5; 300]);
        app.apply(Act::Partition(1));
        app.apply(Act::Undo);
        assert_eq!(names(&app), ["LETTER"]);
        assert_eq!(
            app.pane.disk.as_ref().unwrap().disk.as_bytes(),
            &saved[..],
            "{name}"
        );
    }
}

#[test]
fn a_large_hard_drive_image_opens_read_only_and_still_switches() {
    let dir = scratch("bighd");
    let path = dir.join("big.dhd");
    let disks: Vec<Disk> = (0..42)
        .map(|i| {
            let mut d = Disk::format_d81(&format!("VOL {i}"), "81");
            d.write_file(&format!("FILE{i}"), FileType::Prg, &[i as u8; 500])
                .unwrap();
            d
        })
        .collect();
    let parts: Vec<(&str, &Disk)> = disks.iter().map(|d| ("VOLUME", d)).collect();
    let image =
        sector64::partition::build(sector64::partition::ContainerKind::Dhd, &parts).unwrap();
    assert!(image.len() > EDITABLE_IMAGE);
    std::fs::write(&path, &image).unwrap();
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
            .ends_with("(read-only: a large hard-drive image)"),
        "{}",
        app.pane.title
    );
    assert_eq!(names(&app), ["FILE0"]);
    app.apply(Act::Partition(42));
    assert_eq!(names(&app), ["FILE41"]);
    assert!(
        app.pane.title.contains("VOL 41")
            && app
                .pane
                .title
                .ends_with("(read-only: a large hard-drive image)"),
        "{}",
        app.pane.title
    );
    assert!(app.pane.read_only_disk);
}

/// Save As under a plain disk's name writes the partition shown to a file of
/// its own; the image stays open, unsaved changes and all.
#[test]
fn saving_a_partition_alone_leaves_the_image_open_and_unsaved() {
    let dir = scratch("cmd-alone");
    let path = dir.join("fd.d4m");
    let image = cmd_image(sector64::partition::ContainerKind::D4m);
    std::fs::write(&path, &image).unwrap();
    let mut app = App::default();
    app.open(&path);
    app.add("NEW".into(), &[7; 2000]);
    app.apply(Act::Partition(3));
    let alone = dir.join("big.d81");
    app.save_to(alone.clone());
    let d81 = std::fs::read(&alone).unwrap();
    assert_eq!(d81.len(), 819_200);
    assert_eq!(
        app.status,
        format!(
            "Saved partition 3 as {}; fd.d4m still has unsaved changes",
            alone.display()
        )
    );
    assert!(app.pane.is_dirty());
    assert_eq!(app.pane.undo.len(), 1);

    // Save goes to the image, whichever partition shows.
    app.apply(Act::Partition(1));
    app.apply(Act::Save);
    assert!(std::fs::read(&alone).unwrap() == d81);
    assert!(!app.pane.is_dirty());
    let saved = std::fs::read(&path).unwrap();
    assert_eq!(saved.len(), image.len());
    let one = Disk::load_partition(saved, 1).unwrap();
    assert!(one.find_entry("NEW").unwrap().is_some());
}

/// A CMD image that already has a plain disk's name is saved whole.
#[test]
fn a_cmd_image_named_as_a_plain_disk_is_saved_whole() {
    let path = scratch("cmd-as-d81").join("fd.d81");
    let image = cmd_image(sector64::partition::ContainerKind::D4m);
    std::fs::write(&path, &image).unwrap();
    let mut app = App::default();
    app.open(&path);
    app.add("NEW".into(), &[7; 2000]);
    app.apply(Act::Save);
    assert_eq!(std::fs::read(&path).unwrap().len(), image.len());
    assert!(!app.pane.is_dirty());
}

/// The same where the path isn't UTF-8.
#[cfg(target_os = "linux")]
#[test]
fn a_cmd_image_at_a_path_that_isnt_utf8_is_saved_whole() {
    use std::os::unix::ffi::OsStrExt;
    let path = scratch("cmd-not-utf8").join(std::ffi::OsStr::from_bytes(b"f\xffd.d81"));
    let image = cmd_image(sector64::partition::ContainerKind::D4m);
    std::fs::write(&path, &image).unwrap();
    let mut app = App::default();
    app.open(&path);
    app.add("NEW".into(), &[7; 2000]);
    app.apply(Act::Save);
    assert_eq!(std::fs::read(&path).unwrap().len(), image.len());
    assert!(!app.pane.is_dirty());
}

/// A CMD image under a name that isn't a CMD one (a backup, say) is still
/// saved whole: only a plain disk's name gets the partition alone.
#[test]
fn a_cmd_image_under_another_name_is_saved_whole() {
    let dir = scratch("cmd-other-name");
    let image = cmd_image(sector64::partition::ContainerKind::D2m);
    for name in ["backup.img", "fd.d2m.bak", "noext"] {
        let path = dir.join(name);
        std::fs::write(&path, &image).unwrap();
        let mut app = App::default();
        app.open(&path);
        assert!(app.pane.disk.is_some(), "{name}: {}", app.status);
        app.add("NEW".into(), &[7; 2000]);
        app.save_to(path.clone());
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(saved.len(), image.len(), "{name}: the whole image");
        for n in [2, 3] {
            let was = Disk::load_partition(image.clone(), n).unwrap();
            let now = Disk::load_partition(saved.clone(), n).unwrap();
            assert!(was.image_bytes() == now.image_bytes(), "{name}: {n}");
        }
    }
}

/// The Sector and Hex Editors' unwritten changes belong to the partition
/// they were made on: showing another one drops them.
#[test]
fn unwritten_block_edits_dont_follow_to_another_partition() {
    let dir = scratch("cmd-sector");
    let path = dir.join("fd.d4m");
    std::fs::write(&path, cmd_image(sector64::partition::ContainerKind::D4m)).unwrap();
    let mut app = App::default();
    app.open(&path);
    app.apply(Act::SectorOpen(18, 0));
    app.sector_sync();
    app.sector.place(2);
    app.sector.type_digit(0xF);
    assert!(app.sector.modified());

    app.apply(Act::Partition(2));
    let before = app.pane.map_disk().unwrap().block(18, 0).unwrap().to_vec();
    app.sector_sync();
    assert!(!app.sector.modified());
    assert_eq!(app.sector.buf[..], before[..]);
    app.apply(Act::SectorWrite);
    let after = app.pane.map_disk().unwrap().block(18, 0).unwrap().to_vec();
    assert!(
        after == before,
        "partition 2's header block was written over"
    );
}

/// A file of the same name, place and contents in another CMD directory
/// isn't the one the Hex Editor has open, so nothing is written to it.
#[test]
fn the_hex_editor_knows_which_directory_its_file_is_in() {
    let mut app = App::default();
    app.pane.disk = Some(EditDisk {
        disk: cmd_disk_with_subdirectories(),
        path: None,
        dirty: false,
    });
    app.pane.refresh();
    let data = app.pane.nodes[0].data.clone().unwrap();
    app.apply(Act::Select(0));
    app.apply(Act::HexEdit);
    let h = app.hex.as_mut().unwrap();
    h.place(2);
    h.type_digit(0xE);
    h.type_digit(0xA);

    // Into TOOLS, whose first file is made the very same.
    app.apply(Act::Select(1));
    app.apply(Act::Activate);
    let disk = &mut app.pane.disk.as_mut().unwrap().disk;
    disk.rewrite_entry(0, &data).unwrap();
    disk.rename("EDIT", "TOP").unwrap();
    app.pane.refresh();
    assert_eq!(app.pane.nodes[0].name, "TOP");
    app.hex_sync();
    assert!(app.hex.as_ref().unwrap().lost);
    assert!(!app.write_unwritten(), "{}", app.status);
    assert_eq!(app.pane.nodes[0].data.as_ref(), Ok(&data));

    // Back where it is, it can be.
    app.pane.disk.as_mut().unwrap().disk.leave_to_top();
    app.pane.refresh();
    app.hex_sync();
    assert!(!app.hex.as_ref().unwrap().lost);
    assert!(app.write_unwritten(), "{}", app.status);
    assert_eq!(app.pane.nodes[0].data.as_ref().unwrap()[2], 0xEA);
}
