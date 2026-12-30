//! Layout: columns, narrow windows, menus, panes, focus and keys.

use super::*;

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
fn sector64_x11_values() {
    use std::ffi::OsStr;
    assert!(!force_x11(None));
    assert!(!force_x11(Some(OsStr::new(""))));
    assert!(!force_x11(Some(OsStr::new("0"))));
    assert!(force_x11(Some(OsStr::new("1"))));
    assert!(force_x11(Some(OsStr::new("yes"))));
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
            &[
                "Preview",
                "Dual Panes",
                "Picture Gallery",
                "Disk Map",
                "Full Screen",
            ],
        ),
        (
            "Tools",
            &[
                "Validate / Repair",
                "Disk Health…",
                "Identify…",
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
            ("help", app.windows.is_open(Win::Help)),
            ("sector", app.windows.is_open(Win::Sector)),
            ("map", app.windows.is_open(Win::Map)),
            ("find", app.windows.is_open(Win::Find)),
        ]
        .into_iter()
        .filter(|w| w.1)
        .map(|w| w.0)
        .collect::<Vec<_>>()
    };
    let mut app = app_with_disk();
    for w in [Win::Help, Win::Sector, Win::Map, Win::Find] {
        app.windows.set(w, true);
    }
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
    app.windows.set(Win::Basic, true);
    app.windows.set(Win::Find, true);
    app.basic.typing = true;
    esc(&mut app);
    assert!(app.windows.is_open(Win::Basic) && app.windows.is_open(Win::Find));
    app.basic.typing = false;
    esc(&mut app);
    assert!(!app.windows.is_open(Win::Basic) && app.windows.is_open(Win::Find));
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

/// Every window in `Win::ESC_ORDER` closes with Esc, one per press, in
/// that order, wherever its open state is kept.
#[test]
fn esc_closes_every_window_in_the_registrys_order() {
    let ctx = egui::Context::default();
    let mut app = app_with_disk();
    app.add("ONE".into(), b"\x01\x08\x00");
    app.apply(Act::Select(0));
    // Compare needs a listing on both sides.
    let mut other = app_with_disk();
    other.add("TWO".into(), b"\x01\x08\x00");
    std::mem::swap(&mut app.back, &mut other.pane);
    app.apply(Act::HexEdit);
    app.apply(Act::Health);
    app.pane.opened_path = Some("disk.d64".into());
    app.apply(Act::Identify);
    app.updates.show = true;
    app.drive.show = true;
    app.apply(Act::Export);
    app.apply(Act::Collection);
    app.apply(Act::Ultimate);
    for w in Win::ESC_ORDER {
        if !app.is_open(w) {
            app.windows.set(w, true);
        }
    }
    let _ = ctx.run(Default::default(), |ctx| app.frame_ui(ctx));
    let open = |app: &App| -> Vec<Win> {
        Win::ESC_ORDER
            .into_iter()
            .filter(|&w| app.is_open(w))
            .collect()
    };
    assert_eq!(open(&app), Win::ESC_ORDER, "every window opened");
    for k in 1..=Win::ESC_ORDER.len() {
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
        assert_eq!(open(&app), Win::ESC_ORDER[k..], "after {k} presses");
    }
}

/// The start screen says what Sector64 is for and has its two first
/// steps as buttons: Open… (the main one) and New Disk…, which opens the
/// New Disk dialog.
#[test]
fn the_start_screen_has_open_and_new_disk_buttons() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let mut app = App::default();
    let out = frames(&mut app, &ctx);
    let texts: Vec<String> = drawn_texts(&out).into_iter().map(|t| t.0).collect();
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Commodore disk images and archives")),
        "{texts:?}"
    );
    assert!(texts.iter().any(|t| t == "Open…"), "{texts:?}");
    assert!(!app.show_new_disk);
    click_text(&ctx, &mut app, "New Disk…");
    assert!(app.show_new_disk, "New Disk… opens the dialog");
}

/// The toolbar's icons do what their menu items do: Dual Panes and
/// Preview take turns, + opens New Disk, Save is greyed with nothing to
/// save, the down arrow extracts the selection, and View > Toolbar's
/// setting hides the row.
#[test]
fn the_toolbar_buttons_work_and_it_can_be_hidden() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let mut app = App::default();
    click_icon(&ctx, &mut app, |ic| ic.panes.id());
    assert!(app.dual);
    click_icon(&ctx, &mut app, |ic| ic.eye.id());
    assert!(app.show_preview && !app.dual, "they take turns");
    click_icon(&ctx, &mut app, |ic| ic.plus.id());
    assert!(app.show_new_disk);
    app.show_new_disk = false;
    let before = app.status.clone();
    click_icon(&ctx, &mut app, |ic| ic.floppy.id());
    assert_eq!(app.status, before, "Save does nothing with no disk open");

    // Extract: the selected file goes to the Output folder.
    let dir = scratch("toolbar");
    let path = dir.join("game.d64");
    std::fs::write(&path, sample_d64()).unwrap();
    let out = dir.join("out");
    std::fs::create_dir_all(&out).unwrap();
    app.out_dir = out.display().to_string();
    app.apply(Act::OpenRecent(path));
    finish_loading(&mut app);
    app.pane.selected = Some(0);
    click_icon(&ctx, &mut app, |ic| ic.down.id());
    let n = std::fs::read_dir(&out).unwrap().count();
    assert_eq!(n, 1, "{}", app.status);

    app.hide_toolbar = true;
    let shown = frames(&mut app, &ctx);
    let folder = app.icons.as_ref().unwrap().folder.id();
    assert!(
        !drawn_images(&shown).iter().any(|(t, _)| *t == folder),
        "the toolbar's Open icon is gone"
    );
}

/// Picking an entry from a File submenu (New ▸, Open Recent ▸) closes the
/// whole File menu, as picking one of its own entries does; it stayed
/// open over the window.
#[test]
fn picking_from_a_submenu_closes_the_file_menu() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let mut app = App::default();
    click_text(&ctx, &mut app, "File");
    click_text(&ctx, &mut app, "New ▸");
    click_text(&ctx, &mut app, "Empty Archive");
    let out = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 700.0),
            )),
            ..Default::default()
        },
        |ctx| app.frame_ui(ctx),
    );
    let texts: Vec<String> = drawn_texts(&out).into_iter().map(|(t, _)| t).collect();
    assert!(
        texts.iter().any(|t| t.contains("New archive")),
        "the pick didn't happen: {texts:?}"
    );
    assert!(
        !texts
            .iter()
            .any(|t| t == "Open Recent ▸" || t == "Export Directory ▸"),
        "the File menu is still open"
    );
}

/// Ctrl+Q asks the window to close (on Linux and Windows), and the frame
/// comes back: sending the command from inside `ctx.input` deadlocked
/// the window, so it froze instead of quitting.
#[test]
fn ctrl_q_closes_the_window_without_freezing_it() {
    if cfg!(target_os = "macos") {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let ctx = egui::Context::default();
        let mut app = App::default();
        let _ = frames(&mut app, &ctx);
        let input = egui::RawInput {
            modifiers: egui::Modifiers::COMMAND,
            events: vec![egui::Event::Key {
                key: egui::Key::Q,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| app.frame_ui(ctx));
        let close = out
            .viewport_output
            .values()
            .any(|v| v.commands.contains(&egui::ViewportCommand::Close));
        let _ = tx.send(close);
    });
    let close = rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the frame froze on Ctrl+Q");
    assert!(close, "Ctrl+Q didn't ask the window to close");
}

/// APP-38: a long notice wraps inside the window instead of running off
/// its left edge, at the normal size and in a narrow window.
#[test]
fn a_long_notice_wraps_inside_the_window() {
    let ctx = egui::Context::default();
    load_c64_font(&ctx);
    apply_c64_theme(&ctx);
    let mut app = App::default();
    let long = "Couldn't open cut-short.d64: the file is 170000 bytes, shorter than \
                any D64 (174848 bytes for 35 tracks), so part of the disk is missing \
                and Sector64 won't guess at the rest of it";
    app.status = long.into();
    for width in [1280.0, 420.0] {
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 800.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run(input(), |ctx| app.frame_ui(ctx));
        for _ in 0..3 {
            out = ctx.run(input(), |ctx| app.frame_ui(ctx));
        }
        // The toast's text: drawn as one galley, apart from the status line.
        let drawn: Vec<_> = drawn_texts(&out)
            .into_iter()
            .filter(|(t, _)| t == long)
            .collect();
        assert!(!drawn.is_empty(), "the notice is drawn at {width}");
        for (_, r) in drawn {
            assert!(
                r.min.x >= 0.0 && r.max.x <= width,
                "at width {width} the notice spans {r:?}"
            );
        }
    }
}

/// APP-42: the start screen leaves its logo out when the rest doesn't fit
/// under it. Whatever the window's height, it settles on one or the other
/// rather than changing from frame to frame.
#[test]
fn the_start_screen_logo_comes_and_goes_only_with_the_window() {
    DROPS.set(Some(true));
    let mut tops = Vec::new();
    for height in (500..=900).step_by(10) {
        let ctx = egui::Context::default();
        load_font(&ctx, true, false);
        apply_c64_theme(&ctx);
        let mut app = App {
            show_preview: true,
            ..App::default()
        };
        app.text_size.size = 1.3;
        let mut top = || {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700.0, height as f32) / 1.3,
                )),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| app.frame_ui(ctx));
            drawn_texts(&out)
                .iter()
                .find(|(t, _)| t == "SECTOR64")
                .map(|(_, r)| r.min.y)
                .expect("the name is drawn")
        };
        for _ in 0..7 {
            top();
        }
        let settled = [top(), top(), top()];
        assert!(
            settled.iter().all(|y| *y == settled[0]),
            "at height {height} the name moves by itself: {settled:?}"
        );
        tops.push(settled[0]);
    }
    // Without the logo the name is nearer the top, so both were tried.
    assert!(
        tops.last().unwrap() - tops[0] > 48.0,
        "the logo is left out in a short window and shown in a tall one: {tops:?}"
    );
}

/// APP-39: with nothing open and the preview pane on, the start screen's
/// text stays left of the pane (it ran under it at 130%).
#[test]
fn the_start_screen_stays_clear_of_the_preview_pane() {
    for (recent, drops) in [(false, false), (false, true), (true, false), (true, true)] {
        DROPS.set(Some(drops));
        for width in [700.0, 900.0, 1280.0] {
            let ctx = egui::Context::default();
            load_c64_font(&ctx);
            apply_c64_theme(&ctx);
            let mut app = App {
                show_preview: true,
                ..App::default()
            };
            app.text_size.size = 1.3;
            if recent {
                app.recent = vec!["/tmp/a very long name for a recent disk image.d64".into()];
            }
            let input = || egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 800.0) / 1.3,
                )),
                ..Default::default()
            };
            let mut out = ctx.run(input(), |ctx| app.frame_ui(ctx));
            for _ in 0..3 {
                out = ctx.run(input(), |ctx| app.frame_ui(ctx));
            }
            let texts = drawn_texts(&out);
            let pane_left = texts
                .iter()
                .find(|(t, _)| t.starts_with("PREVIEW"))
                .map(|(_, r)| r.min.x)
                .expect("the preview pane is drawn");
            // The bottom panel starts at its "Open:" label.
            let bottom = texts
                .iter()
                .find(|(t, _)| t.starts_with("Open:"))
                .map(|(_, r)| r.min.y)
                .expect("the bottom panel is drawn");
            let start: Vec<_> = texts
                .iter()
                .filter(|(t, r)| {
                    r.min.y > 40.0
                        && (t.contains("Commodore disk images")
                            || t == "SECTOR64"
                            || t.contains("drop a disk")
                            || t == "Open…"
                            || t == "New Disk…")
                })
                .collect();
            assert_eq!(
                start.iter().any(|(t, _)| t.contains("drop a disk")),
                drops,
                "at {width} (recent {recent}) the drop hint"
            );
            for button in ["Open…", "New Disk…"] {
                assert!(
                    start.iter().any(|(t, _)| t == button),
                    "at {width} (recent {recent}) {button} isn't drawn"
                );
            }
            for (t, r) in start {
                assert!(
                    r.max.x <= pane_left,
                    "at {width} (recent {recent}) {t:?} ends at {} under the pane at {pane_left}",
                    r.max.x
                );
                assert!(
                    r.max.y <= bottom,
                    "at {width} (recent {recent}) {t:?} runs under the bottom panel"
                );
            }
        }
    }
}

/// APP-08: turning the preview or Dual Panes on widens a window that's too
/// narrow, to the screen's width at most; turning it off gives the width
/// back; browsing never moves it.
#[test]
fn the_window_widens_for_the_preview_and_gives_the_width_back() {
    /// A desktop: one screen, a window that does as it's asked.
    struct Desk {
        ctx: egui::Context,
        at: egui::Pos2,
        size: egui::Vec2,
        screen: f32,
        tells_place: bool,
        maximized: bool,
        obeys: bool,
        asked: usize,
    }
    impl Desk {
        fn frames(&mut self, app: &mut App) {
            for _ in 0..3 {
                let rect = egui::Rect::from_min_size(self.at, self.size);
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                    ..Default::default()
                };
                let info = input.viewports.entry(egui::ViewportId::ROOT).or_default();
                info.monitor_size = Some(egui::vec2(self.screen, 1080.0));
                info.maximized = Some(self.maximized);
                if self.tells_place {
                    info.inner_rect = Some(rect);
                    info.outer_rect = Some(rect.expand2(egui::vec2(4.0, 0.0)));
                }
                let out = self.ctx.run(input, |ctx| app.frame_ui(ctx));
                for c in &out.viewport_output[&egui::ViewportId::ROOT].commands {
                    match c {
                        egui::ViewportCommand::InnerSize(s) => {
                            self.asked += 1;
                            if self.obeys {
                                self.size = *s;
                            }
                        }
                        egui::ViewportCommand::OuterPosition(p) => {
                            self.at = *p + egui::vec2(4.0, 0.0);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    let desk = |screen: f32| {
        let ctx = egui::Context::default();
        load_c64_font(&ctx);
        apply_c64_theme(&ctx);
        Desk {
            ctx,
            at: egui::pos2(404.0, 50.0),
            size: egui::vec2(700.0, 500.0),
            screen,
            tells_place: true,
            maximized: false,
            obeys: true,
            asked: 0,
        }
    };

    // A big screen: wide enough for both, and back.
    let mut d = desk(4000.0);
    let mut app = app_with_disk();
    app.preview_mode = PreviewMode::Text;
    d.frames(&mut app);
    assert_eq!(d.asked, 0, "not as it starts");
    app.toggle_preview();
    d.frames(&mut app);
    let text = d.size.x;
    assert!(text > 1000.0 && text < 1700.0, "{text}");
    assert_eq!((d.size.y, d.at.x), (500.0, 404.0));
    // Browsing, and another mode, leave it alone.
    app.pane.selected = Some(0);
    app.preview_mode = PreviewMode::Hex;
    d.frames(&mut app);
    assert_eq!(d.asked, 1);
    // From the preview to two panes, then off: the first width comes back.
    app.toggle_dual();
    d.frames(&mut app);
    assert!(d.size.x >= text);
    app.toggle_dual();
    d.frames(&mut app);
    assert_eq!(d.size.x, 700.0);

    // Kept over a restart.
    app.toggle_preview();
    d.frames(&mut app);
    assert!(d.size.x > 1500.0, "a hex line: {}", d.size.x);
    let mut store = MemStorage::default();
    eframe::App::save(&mut app, &mut store);
    let mut app = App::new(&[], Some(&store));
    let n = d.asked;
    d.frames(&mut app);
    assert_eq!(d.asked, n);
    app.toggle_preview();
    d.frames(&mut app);
    assert_eq!(d.size.x, 700.0);

    // Resized by hand meanwhile: left as it is.
    app.toggle_preview();
    d.frames(&mut app);
    d.size.x = 1234.0;
    app.toggle_preview();
    d.frames(&mut app);
    assert_eq!(d.size.x, 1234.0);

    // A small screen: its whole width, moved left to fit, and back.
    let mut d = desk(1280.0);
    let mut app = app_with_disk();
    d.frames(&mut app);
    app.toggle_preview();
    d.frames(&mut app);
    assert_eq!((d.at.x, d.size.x), (4.0, 1272.0), "with its edges");
    app.toggle_preview();
    d.frames(&mut app);
    assert_eq!((d.at.x, d.size.x), (404.0, 700.0));

    // Wide enough already, maximized, or a desktop that doesn't obey.
    let mut d = desk(4000.0);
    d.size.x = 3000.0;
    d.frames(&mut app);
    app.toggle_preview();
    d.frames(&mut app);
    app.toggle_preview();
    d.frames(&mut app);
    d.size.x = 700.0;
    d.maximized = true;
    app.toggle_dual();
    d.frames(&mut app);
    app.toggle_dual();
    d.frames(&mut app);
    assert_eq!(d.asked, 0);
    d.maximized = false;
    d.obeys = false;
    app.toggle_dual();
    d.frames(&mut app);
    app.toggle_dual();
    d.frames(&mut app);
    assert_eq!((d.asked, d.size.x), (1, 700.0));
    // Where the desktop doesn't say where the window is (Wayland).
    d.obeys = true;
    d.tells_place = false;
    app.toggle_dual();
    d.frames(&mut app);
    assert!(d.size.x > 1000.0 && d.at.x == 404.0);
}
