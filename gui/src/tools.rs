//! Tool windows: disk map, Find in Files, sector editor, validation and Compare Panes.

use crate::*;

/// One file the Find window matched.
pub(crate) struct FindHit {
    /// Its row in the listing, and its name then (to notice a changed list).
    pub(crate) node: usize,
    pub(crate) name: String,
    pub(crate) badge: String,
    /// Whether the name itself matches (text searches only).
    pub(crate) in_name: bool,
    /// The first few match offsets, and how many there are in all.
    pub(crate) offsets: Vec<usize>,
    pub(crate) total: usize,
    /// Whether its matches can be shown in the Sector Editor (a plain file
    /// on a disk image).
    pub(crate) on_disk: bool,
}

/// How many offsets the Find window lists per file.
pub(crate) const FIND_OFFSETS: usize = 24;

/// The Find window: the query, the last search's results, and the match
/// the hex preview highlights.
#[derive(Default)]
pub(crate) struct FindState {
    pub(crate) query: String,
    /// Search for hex bytes (`true`) or text.
    pub(crate) hex: bool,
    /// Matches open in the Sector Editor instead of the preview.
    pub(crate) in_sector: bool,
    pub(crate) hits: Vec<FindHit>,
    /// What the last search found (or why it couldn't run).
    pub(crate) summary: String,
    /// How long a match is, for the highlight.
    pub(crate) len: usize,
    /// Which listing the results are for (see `App::sector_source`).
    pub(crate) source: String,
    /// The match the hex preview highlights: (row, offset, length).
    pub(crate) mark: Option<(usize, usize, usize)>,
    /// Scroll the preview to the mark on the next frame.
    pub(crate) scroll: bool,
    /// Put the keyboard in the query box on the next frame.
    pub(crate) focus: bool,
}

/// One-line totals for the disk map's header.
pub(crate) fn map_summary(map: &BlockMap) -> String {
    let (free, file, sys, orphan, conflict) = map.counts();
    let total = free + file + sys + orphan + conflict;
    let mut s = format!("{total} blocks · {file} in files · {sys} DOS · {free} free");
    if orphan > 0 {
        s += &format!(" · {orphan} allocated but unused");
    }
    if conflict > 0 {
        s += &format!(" · {conflict} in conflict");
    }
    s
}

/// A disk-map block's fill colour: files by type (the selected one bright),
/// the DOS's blocks in the accent, free blocks dark.
pub(crate) fn block_color(
    map: &BlockMap,
    block: &sector64::MapBlock,
    selected: Option<usize>,
) -> Color32 {
    match block.status() {
        BlockStatus::Free if block.bam == BamState::Unknown => c64::stripe(),
        BlockStatus::Free => c64::well(),
        BlockStatus::File(i) if Some(i) == selected => c64::bright(),
        BlockStatus::File(i) => badge_color(map.files[i].file_type.mnemonic()),
        BlockStatus::System => c64::accent(),
        BlockStatus::Orphan => c64::orphan(),
        BlockStatus::Conflict => c64::warn(),
    }
}

/// The hover text for one block of the disk map.
pub(crate) fn block_tooltip(map: &BlockMap, track: u8, sector: u8) -> String {
    let Some(b) = map.get(track, sector) else {
        return String::new();
    };
    let mut lines = vec![format!("Track {track}, sector {sector}")];
    let describe = |i: usize| {
        let e = &map.files[i];
        let chain = &map.chains[i];
        let pos = chain
            .iter()
            .position(|&x| x == (track, sector))
            .map_or(0, |p| p + 1);
        format!(
            "\"{}\" {} · block {pos} of {}",
            e.name,
            e.file_type.mnemonic().to_uppercase(),
            chain.len()
        )
    };
    match b.owner {
        Owner::File(i) => lines.push(describe(i)),
        Owner::System => lines.push("DOS: header, BAM or directory".into()),
        Owner::None => lines.push(
            match b.bam {
                BamState::Allocated => "Allocated in the BAM, but nothing uses it",
                BamState::Free => "Free",
                BamState::Unknown => "Unused (the BAM doesn't cover this track)",
            }
            .into(),
        ),
    }
    if b.shared {
        for (i, chain) in map.chains.iter().enumerate() {
            if b.owner != Owner::File(i) && chain.contains(&(track, sector)) {
                lines.push(format!("⚠ also used by {}", describe(i)));
            }
        }
    } else if b.owner != Owner::None && b.bam == BamState::Free {
        lines.push("⚠ in use, but free in the BAM: a new file could overwrite it".into());
    }
    lines.join("\n")
}

/// What was done in the disk map this frame.
#[derive(Default)]
pub(crate) struct MapClick {
    /// The file whose block was clicked, to select it.
    pub(crate) select: Option<usize>,
    /// The block to open in the Sector Editor.
    pub(crate) open: Option<(u8, u8)>,
    /// A block to mark used (`true`) or free in the BAM.
    pub(crate) bam: Option<(u8, u8, bool)>,
}

/// Whether a block's BAM bit can be changed from the map: not the DOS's
/// own blocks (header, BAM, directory), and only where the BAM covers it.
pub(crate) fn bam_editable(b: &sector64::MapBlock) -> bool {
    b.owner != Owner::System && b.bam != BamState::Unknown
}

/// Draw the disk map: a legend, any chain faults, then a grid with a column
/// per track and a row per sector. A click selects the file whose block it
/// is, or with `bam_edit` marks the block used or free; a double-click
/// opens it in the Sector Editor; a right-click offers both (BAM changes
/// only when `writable`).
pub(crate) fn disk_map_ui(
    ui: &mut egui::Ui,
    map: &BlockMap,
    selected: Option<usize>,
    bam_edit: bool,
    writable: bool,
) -> MapClick {
    let mut out = MapClick::default();
    let tracks = map.tracks.len();
    let rows = map.tracks.iter().map(Vec::len).max().unwrap_or(0);
    if tracks == 0 || rows == 0 {
        ui.label("(this disk has no blocks to map)");
        return out;
    }

    // Legend.
    // Each swatch stays on the same line as its label when the legend wraps.
    let swatch = |ui: &mut egui::Ui, colors: &[Color32], text: &str| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for &c in colors {
                let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 1.0, c);
            }
            ui.label(egui::RichText::new(text).color(c64::text_dim()));
        });
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        swatch(
            ui,
            &[c64::prg(), c64::seq(), c64::usr(), c64::rel()],
            "files by type",
        );
        swatch(ui, &[c64::bright()], "selected");
        swatch(ui, &[c64::accent()], "DOS");
        swatch(ui, &[c64::well()], "free");
        swatch(ui, &[c64::orphan()], "allocated, unused");
        swatch(ui, &[c64::warn()], "conflict");
    });
    for p in map.problems.iter().take(8) {
        ui.label(egui::RichText::new(format!("⚠ {p}")).color(c64::warn()));
    }
    if map.problems.len() > 8 {
        ui.label(
            egui::RichText::new(format!("… and {} more", map.problems.len() - 8))
                .color(c64::warn()),
        );
    }
    ui.add_space(4.0);

    // Cell size: fit the tracks across, within reason; tall CMD-native tracks
    // (256 sectors) get short rows and scroll.
    let font = egui::FontId::monospace(10.0);
    let (label_w, head_h) = (24.0, 14.0);
    let fit = ((ui.available_width() - label_w - 16.0) / tracks as f32).floor();
    let cell_w = fit.clamp(6.0, 18.0);
    let cell_h = if rows > 64 { 6.0 } else { cell_w.min(14.0) };
    let gap = if cell_w >= 8.0 { 1.0 } else { 0.0 };
    // Label every track when the widest number fits, else every 2nd, 5th or
    // 10th (the C64 font is wide).
    let label_px = ui.fonts(|f| f.glyph_width(&font, '0')) * tracks.to_string().len() as f32 + 4.0;
    let every = [1usize, 2, 5, 10]
        .into_iter()
        .find(|&k| cell_w * k as f32 >= label_px)
        .unwrap_or(10);
    let row_every = if rows > 64 { 16 } else { 5 };

    egui::ScrollArea::both()
        .id_salt("disk_map_scroll")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            // Room on the right for half of the last track's label.
            let size = egui::vec2(
                label_w + tracks as f32 * cell_w + label_px / 2.0,
                head_h + rows as f32 * cell_h,
            );
            let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
            let painter = ui.painter_at(rect);
            let origin = rect.min + egui::vec2(label_w, head_h);
            let cell_at = |t: usize, s: usize| {
                egui::Rect::from_min_size(
                    origin + egui::vec2(t as f32 * cell_w, s as f32 * cell_h),
                    egui::vec2(cell_w - gap, cell_h - gap),
                )
            };

            // Track 1 is labelled too, unless it would crowd track 2's label.
            for t in (1..=tracks).filter(|&t| t % every == 0 || (t == 1 && every != 2)) {
                let x = origin.x + (t as f32 - 0.5) * cell_w;
                painter.text(
                    egui::pos2(x, rect.min.y),
                    egui::Align2::CENTER_TOP,
                    t.to_string(),
                    font.clone(),
                    c64::text_dim(),
                );
            }
            for s in (0..rows).step_by(row_every) {
                let y = origin.y + (s as f32 + 0.5) * cell_h;
                painter.text(
                    egui::pos2(origin.x - 4.0, y),
                    egui::Align2::RIGHT_CENTER,
                    s.to_string(),
                    font.clone(),
                    c64::text_dim(),
                );
            }

            let hovered = resp.hover_pos().and_then(|p| {
                let (dx, dy) = (p.x - origin.x, p.y - origin.y);
                if dx < 0.0 || dy < 0.0 {
                    return None;
                }
                let (t, s) = ((dx / cell_w) as usize, (dy / cell_h) as usize);
                map.tracks.get(t)?.get(s)?;
                Some((t as u8 + 1, s as u8))
            });
            let owner_of = |(t, s): (u8, u8)| match map.get(t, s).map(|b| b.owner) {
                Some(Owner::File(i)) => Some(i),
                _ => None,
            };
            let hovered_file = hovered.and_then(owner_of);

            for (t, row) in map.tracks.iter().enumerate() {
                for (s, b) in row.iter().enumerate() {
                    painter.rect_filled(cell_at(t, s), 1.0, block_color(map, b, selected));
                }
            }
            // Outline the hovered file's whole chain, so its spread shows.
            if let Some(i) = hovered_file {
                for &(t, s) in &map.chains[i] {
                    let r = cell_at(t as usize - 1, s as usize).expand(0.5);
                    painter.rect_stroke(r, 1.0, egui::Stroke::new(1.5, c64::bright()));
                }
            }
            if let Some((t, s)) = hovered {
                let r = cell_at(t as usize - 1, s as usize).expand(1.0);
                painter.rect_stroke(r, 1.0, egui::Stroke::new(2.0, c64::bright()));
            }

            // The block a click would change in the BAM, and to what.
            let toggle = |(t, s): (u8, u8)| {
                let b = map.get(t, s)?;
                bam_editable(b).then_some((t, s, b.bam != BamState::Allocated))
            };
            if resp.clicked() {
                if bam_edit && writable {
                    out.bam = hovered.and_then(toggle);
                } else {
                    out.select = hovered_file;
                }
            }
            if resp.double_clicked() && !bam_edit {
                out.open = hovered;
            }
            // The right-clicked block, kept while its menu is open.
            let menu_id = ui.make_persistent_id("disk_map_menu_block");
            if resp.secondary_clicked() {
                if let Some(b) = hovered {
                    ui.data_mut(|d| d.insert_temp(menu_id, b));
                }
            }
            let menu_block: Option<(u8, u8)> = ui.data(|d| d.get_temp(menu_id));
            resp.context_menu(|ui| {
                let Some((t, s)) = menu_block else {
                    ui.close_menu();
                    return;
                };
                ui.label(
                    egui::RichText::new(format!("Track {t}, sector {s}")).color(c64::text_dim()),
                );
                let to = toggle((t, s));
                let label = match to {
                    Some((.., true)) => "Mark Used in BAM",
                    _ => "Mark Free in BAM",
                };
                let why = if !writable {
                    "this disk is read-only"
                } else {
                    "the DOS's own blocks stay used, and the BAM doesn't cover every track"
                };
                if ui
                    .add_enabled(writable && to.is_some(), egui::Button::new(label))
                    .on_disabled_hover_text(why)
                    .clicked()
                {
                    out.bam = to;
                    ui.close_menu();
                }
                if ui.button("Open in Sector Editor").clicked() {
                    out.open = Some((t, s));
                    ui.close_menu();
                }
            });
            if let Some((t, s)) = hovered {
                let how = if bam_edit && writable {
                    match toggle((t, s)) {
                        Some((.., true)) => "click to mark it used in the BAM",
                        Some(_) => "click to mark it free in the BAM",
                        None => "the DOS's own blocks stay used",
                    }
                } else {
                    "double-click to open it in the Sector Editor"
                };
                let tip = block_tooltip(map, t, s) + &format!("\n({how})");
                resp.on_hover_text_at_pointer(tip);
            }
        });
    out
}

/// Draw the Find window: the query and its kind, then each matching file
/// with its match offsets as buttons.
pub(crate) fn find_ui(
    ui: &mut egui::Ui,
    f: &mut FindState,
    stale: bool,
    on_disk: bool,
    open: &mut bool,
    acts: &mut Vec<Act>,
) {
    let w = 440.0_f32.min(ui.ctx().screen_rect().width() - 60.0);
    ui.set_width(w);
    ui.horizontal(|ui| {
        ui.selectable_value(&mut f.hex, false, "TEXT")
            .on_hover_text("letters match in either case, as the C64 shows them");
        ui.selectable_value(&mut f.hex, true, "HEX")
            .on_hover_text("bytes such as A9 00 8D; ?? matches any byte");
        let hint = if f.hex {
            "e.g. A9 00 8D ?? D0"
        } else {
            "text to look for"
        };
        let edit = ui.add(
            egui::TextEdit::singleline(&mut f.query)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut f.focus) {
            edit.request_focus();
        }
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            acts.push(Act::Find);
            // Keep the keyboard here, so Enter doesn't also extract a file.
            edit.request_focus();
        }
    });
    ui.horizontal_wrapped(|ui| {
        // Wrap whole choices onto the next line, never inside one.
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        if ui.button("Find").clicked() {
            acts.push(Act::Find);
        }
        ui.label(egui::RichText::new("show in").color(c64::text_dim()));
        ui.selectable_value(&mut f.in_sector, false, "PREVIEW")
            .on_hover_text("highlight the match in the hex preview");
        ui.add_enabled_ui(on_disk, |ui| {
            ui.selectable_value(&mut f.in_sector, true, "SECTOR EDITOR")
                .on_hover_text("open the block holding the match, with the cursor on it")
                .on_disabled_hover_text("only disk images have sectors");
        });
    });
    find_results_ui(ui, f, stale, acts);
    ui.separator();
    if ui.button("Close").clicked() {
        *open = false;
    }
}

/// The Find window's summary line and its list of matching files.
pub(crate) fn find_results_ui(ui: &mut egui::Ui, f: &FindState, stale: bool, acts: &mut Vec<Act>) {
    let note = if stale {
        "Another listing is showing; Find searches it."
    } else if f.summary.is_empty() {
        "Searches every file in the listing (and, for text, their names)."
    } else {
        ""
    };
    if !note.is_empty() {
        ui.add(egui::Label::new(egui::RichText::new(note).color(c64::text_dim())).wrap());
        return;
    }
    let color = if f.summary.starts_with('⚠') {
        c64::warn()
    } else {
        c64::text_dim()
    };
    ui.add(egui::Label::new(egui::RichText::new(&f.summary).color(color)).wrap());
    if f.hits.is_empty() {
        return;
    }
    ui.separator();
    let mark = f.mark;
    egui::ScrollArea::vertical()
        .id_salt("find_results")
        .max_height(320.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for h in &f.hits {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(h.badge.to_uppercase()).color(badge_color(&h.badge)),
                    );
                    ui.label(egui::RichText::new(&h.name).color(c64::text()));
                    let mut what = Vec::new();
                    if h.in_name {
                        what.push("name".to_string());
                    }
                    if h.total > 0 {
                        what.push(format!(
                            "{} match{}",
                            h.total,
                            if h.total == 1 { "" } else { "es" }
                        ));
                    }
                    ui.label(egui::RichText::new(what.join(" · ")).color(c64::text_dim()));
                });
                if h.offsets.is_empty() {
                    continue;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(12.0);
                    for &off in &h.offsets {
                        let on = mark.is_some_and(|(n, o, _)| n == h.node && o == off);
                        let tip = if f.in_sector && h.on_disk {
                            "open the block holding it in the Sector Editor"
                        } else {
                            "show it in the hex preview"
                        };
                        if ui
                            .selectable_label(on, format!("${off:04X}"))
                            .on_hover_text(tip)
                            .clicked()
                        {
                            acts.push(Act::FindShow(h.node, off));
                        }
                    }
                    if h.total > h.offsets.len() {
                        ui.label(
                            egui::RichText::new(format!("+{} more", h.total - h.offsets.len()))
                                .color(c64::text_dim()),
                        );
                    }
                });
            }
        });
}

/// What the Sector Editor shows a block of, and what it may do to it.
pub(crate) struct SectorView<'a> {
    pub(crate) disk: &'a Disk,
    pub(crate) map: &'a BlockMap,
    /// The listing's selected file (its index in the map's files).
    pub(crate) selected: Option<usize>,
    /// Whether the disk can be changed (not a G64 or other read-only one).
    pub(crate) writable: bool,
}

/// Columns of the Sector Editor's grid, in characters: a two-digit offset,
/// sixteen bytes in hex (an extra space after the eighth), then the text.
pub(crate) const SEC_HEX0: usize = 4;
pub(crate) const SEC_TEXT0: usize = SEC_HEX0 + 16 * 3 + 1 + 2;
pub(crate) const SEC_COLS: usize = SEC_TEXT0 + 16;

/// The grid column where byte `i` of a row starts in hex.
pub(crate) fn sec_hex_col(i: usize) -> usize {
    SEC_HEX0 + i * 3 + usize::from(i >= 8)
}

/// The byte (0..16) under grid column `col` of a row, in either the hex or
/// the text part.
pub(crate) fn sec_byte_at(col: usize) -> Option<usize> {
    if (SEC_TEXT0..SEC_COLS).contains(&col) {
        return Some(col - SEC_TEXT0);
    }
    (0..16).find(|&i| (sec_hex_col(i)..sec_hex_col(i) + 2).contains(&col))
}

/// Draw the Sector Editor: where it is and how to move, who owns the block,
/// its link, the hex grid, and Write / Revert.
pub(crate) fn sector_ui(
    ui: &mut egui::Ui,
    ed: &mut sector::SectorEditor,
    v: &SectorView,
    open: &mut bool,
    acts: &mut Vec<Act>,
) {
    use sector::{SectorEditor, SIZE};
    let disk = v.disk;
    let idle = !ed.modified();
    let busy = "write or revert your changes first";
    let g = disk.geometry();

    // The grid's font: the usual monospace, smaller if the grid wouldn't fit
    // the screen (the C64 font is wide). The window is as wide as the grid.
    let mut font = egui::TextStyle::Monospace.resolve(ui.style());
    let cw = ui.fonts(|f| f.glyph_width(&font, '0'));
    let fit = (ui.ctx().screen_rect().width() - 80.0) / (SEC_COLS as f32 * cw);
    if fit < 1.0 {
        font.size = (font.size * fit).floor().max(7.0);
    }
    let cw = ui.fonts(|f| f.glyph_width(&font, '0'));
    let rh = ui.fonts(|f| f.row_height(&font)) + 3.0;
    let size = egui::vec2(SEC_COLS as f32 * cw, 16.0 * rh);
    ui.set_max_width(size.x);

    ui.horizontal_wrapped(|ui| {
        let (mut t, mut s) = (ed.track, ed.sector);
        ui.label("Track");
        ui.add_enabled(idle, egui::DragValue::new(&mut t).range(1..=g.tracks()))
            .on_disabled_hover_text(busy);
        let last = g
            .sector_count(t)
            .map_or(0, |n| n.saturating_sub(1))
            .min(255) as u8;
        ui.label("Sector");
        ui.add_enabled(idle, egui::DragValue::new(&mut s).range(0..=last))
            .on_disabled_hover_text(busy);
        if (t, s) != (ed.track, ed.sector) {
            ed.load(disk, t, s.min(last));
        }
        let nav = |ui: &mut egui::Ui, ok: bool, text: &str, tip: &str| {
            ui.add_enabled(idle && ok, egui::Button::new(text))
                .on_hover_text(tip)
                .on_disabled_hover_text(if idle { tip } else { busy })
                .clicked()
        };
        let (tr, se) = (ed.track, ed.sector);
        let prev = SectorEditor::neighbour(disk, tr, se, -1).is_some();
        if nav(ui, prev, "◀ Prev", "the block before this one (PgUp)") {
            ed.step(disk, -1);
        }
        let next = SectorEditor::neighbour(disk, tr, se, 1).is_some();
        if nav(ui, next, "Next ▶", "the block after this one (PgDn)") {
            ed.step(disk, 1);
        }
    });
    ui.horizontal_wrapped(|ui| {
        let nav = |ui: &mut egui::Ui, ok: bool, text: &str, tip: &str| {
            ui.add_enabled(idle && ok, egui::Button::new(text))
                .on_hover_text(tip)
                .on_disabled_hover_text(if idle { tip } else { busy })
                .clicked()
        };
        let linked = matches!(ed.link(disk), Some(sector::Link::Next(..)));
        if nav(
            ui,
            linked,
            "Follow link",
            "go to the block bytes 0–1 point to",
        ) {
            ed.follow(disk);
        }
        if nav(
            ui,
            ed.can_go_back(),
            "Back",
            "return to the block you followed a link from",
        ) {
            ed.back(disk);
        }
        let first = v
            .selected
            .and_then(|i| v.map.chains.get(i))
            .and_then(|c| c.first().copied());
        if nav(
            ui,
            first.is_some(),
            "Selected file",
            "go to the first block of the file selected in the list",
        ) {
            if let Some((t, s)) = first {
                ed.jump(disk, t, s);
            }
        }
    });

    // Find: text (any C64 case) or hex bytes, anywhere on the disk, from
    // the cursor on.
    ui.horizontal_wrapped(|ui| {
        ui.label("Find");
        let hint = if ed.find_hex { "A9 ?? 8D" } else { "text" };
        let field = ui.add(
            egui::TextEdit::singleline(&mut ed.find_query)
                .desired_width(150.0)
                .hint_text(hint),
        );
        ui.selectable_value(&mut ed.find_hex, false, "TEXT")
            .on_hover_text("letters match in either case, whichever character set wrote them");
        ui.selectable_value(&mut ed.find_hex, true, "HEX")
            .on_hover_text("bytes in hex, ?? for any byte");
        // Enter in the field searches (and isn't also Extract).
        let enter = field.lost_focus()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let ready = !ed.find_query.trim().is_empty();
        let clicked = ui
            .add_enabled(idle && ready, egui::Button::new("Find next"))
            .on_hover_text("go to the next match on the disk, after the cursor (Back returns)")
            .on_disabled_hover_text(if idle { "type what to look for" } else { busy })
            .clicked();
        if (clicked || enter) && idle && ready {
            ed.find_next(disk);
        }
    });
    if !ed.find_msg.is_empty() {
        ui.label(egui::RichText::new(&ed.find_msg).color(c64::text_dim()));
    }

    // Who owns the block, and where its link goes.
    let owner = block_tooltip(v.map, ed.track, ed.sector);
    let owner: Vec<&str> = owner.lines().skip(1).collect();
    if !owner.is_empty() {
        ui.label(egui::RichText::new(owner.join(" · ")).color(c64::text_dim()));
    }
    if let Some(err) = &ed.error {
        ui.label(egui::RichText::new(format!("⚠ can't read this block: {err}")).color(c64::warn()));
        if ui.button("Close").clicked() {
            *open = false;
        }
        return;
    }
    if let Some(link) = ed.link(disk) {
        let color = if matches!(link, sector::Link::Invalid(..)) {
            c64::warn()
        } else {
            c64::text_dim()
        };
        ui.label(
            egui::RichText::new(format!("Bytes 0–1: {}", sector::describe(link))).color(color),
        );
    }
    ui.add_space(4.0);

    // The grid.
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        resp.request_focus();
        if let Some(p) = resp.interact_pointer_pos() {
            let col = ((p.x - rect.min.x) / cw) as usize;
            let row = ((p.y - rect.min.y) / rh) as usize;
            if let Some(i) = sec_byte_at(col).filter(|_| row < 16) {
                ed.place(row * 16 + i);
                // The column clicked decides what typing puts in.
                ed.text_mode = col >= SEC_TEXT0;
            }
        }
    }
    let focused = resp.has_focus();
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                resp.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    tab: false,
                    escape: false,
                },
            )
        });
        let events = ui.input(|i| i.events.clone());
        for e in events {
            match e {
                egui::Event::Text(text) if v.writable => {
                    if ed.text_mode {
                        text.chars().for_each(|c| ed.type_char(c));
                    } else {
                        text.chars()
                            .filter_map(sector::hex_digit)
                            .for_each(|d| ed.type_digit(d));
                    }
                }
                egui::Event::Key {
                    key, pressed: true, ..
                } => match key {
                    egui::Key::ArrowLeft => ed.move_cursor(-1),
                    egui::Key::Backspace if ed.text_mode => ed.move_cursor(-1),
                    egui::Key::ArrowRight => ed.move_cursor(1),
                    egui::Key::ArrowUp => ed.move_cursor(-16),
                    egui::Key::ArrowDown => ed.move_cursor(16),
                    egui::Key::Home => ed.place(ed.cursor / 16 * 16),
                    egui::Key::End => ed.place(ed.cursor / 16 * 16 + 15),
                    egui::Key::PageUp if !ed.modified() => {
                        ed.step(disk, -1);
                    }
                    egui::Key::PageDown if !ed.modified() => {
                        ed.step(disk, 1);
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    let painter = ui.painter_at(rect.expand(2.0));
    painter.rect_filled(rect.expand(2.0), 2.0, c64::well());
    let at = |col: usize, row: usize| rect.min + egui::vec2(col as f32 * cw, row as f32 * rh + 1.5);
    let cursor_fill = if focused {
        c64::accent_dim()
    } else {
        c64::stripe()
    };
    for row in 0..SIZE / 16 {
        painter.text(
            at(0, row),
            egui::Align2::LEFT_TOP,
            format!("{:02X}", row * 16),
            font.clone(),
            c64::text_dim(),
        );
        for i in 0..16 {
            let n = row * 16 + i;
            let Some(&b) = ed.buf.get(n) else { continue };
            let color = if ed.changed(n) {
                c64::orphan()
            } else if ed.in_match(n) {
                c64::bright()
            } else if n < 2 {
                c64::accent()
            } else {
                c64::text()
            };
            let (hx, tx) = (at(sec_hex_col(i), row), at(SEC_TEXT0 + i, row));
            let cell = |p: egui::Pos2, w: f32| {
                egui::Rect::from_min_size(p - egui::vec2(0.0, 1.5), egui::vec2(w, rh))
            };
            let matched = ed.in_match(n);
            if matched {
                painter.rect_filled(cell(hx, 2.0 * cw), 0.0, c64::found());
                painter.rect_filled(cell(tx, cw), 0.0, c64::found());
            }
            if n == ed.cursor {
                // The column typing goes into gets the stronger fill.
                let (hex_fill, text_fill) = if ed.text_mode {
                    (c64::stripe(), cursor_fill)
                } else {
                    (cursor_fill, c64::stripe())
                };
                painter.rect_filled(cell(hx, 2.0 * cw), 1.0, hex_fill);
                painter.rect_filled(cell(tx, cw), 1.0, text_fill);
                if ed.low_nibble {
                    let y = hx.y + rh - 2.5;
                    painter.line_segment(
                        [egui::pos2(hx.x + cw, y), egui::pos2(hx.x + 2.0 * cw, y)],
                        egui::Stroke::new(2.0, c64::bright()),
                    );
                }
            }
            painter.text(
                hx,
                egui::Align2::LEFT_TOP,
                format!("{b:02X}"),
                font.clone(),
                color,
            );
            painter.text(
                tx,
                egui::Align2::LEFT_TOP,
                sector::text_char(b).to_string(),
                font.clone(),
                color,
            );
        }
    }
    ui.add_space(4.0);

    // Where the cursor is, and Write / Revert.
    let changed = (0..SIZE).filter(|&i| ed.changed(i)).count();
    let b = ed.buf.get(ed.cursor).copied().unwrap_or(0);
    let mut info = format!("Offset ${0:02X} ({0}) = ${1:02X} ({1})", ed.cursor, b);
    if changed > 0 {
        info += &format!(
            " · {changed} byte{} changed",
            if changed == 1 { "" } else { "s" }
        );
    }
    ui.label(info);
    ui.horizontal(|ui| {
        if ui.button("Close").clicked() {
            *open = false;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let write_tip = "write the changed bytes to the disk (Undo takes them back; \
                             Save writes the disk file)";
            if ui
                .add_enabled(v.writable && changed > 0, egui::Button::new("Write"))
                .on_hover_text(write_tip)
                .on_disabled_hover_text(if v.writable {
                    "nothing has changed yet"
                } else {
                    "this disk is read-only"
                })
                .clicked()
            {
                acts.push(Act::SectorWrite);
            }
            if ui
                .add_enabled(changed > 0, egui::Button::new("Revert"))
                .on_hover_text("forget the changes typed into this block")
                .clicked()
            {
                ed.revert();
            }
        });
    });
    let hint = if v.writable {
        "Click a byte in the hex to type hex digits, or in the text to type text. \
         Arrows move; PgUp/PgDn step through blocks."
    } else {
        "This disk is read-only (view only). Arrows move; PgUp/PgDn step through blocks."
    };
    ui.label(egui::RichText::new(hint).color(c64::text_dim()));
}

/// The validation window's contents: the check's results, a checkbox per
/// fix, and the buttons.
pub(crate) fn validation_ui(
    ui: &mut egui::Ui,
    text: &str,
    bad: bool,
    plan: &mut RepairPlan,
    close: &mut bool,
    acts: &mut Vec<Act>,
) {
    let col = if bad { c64::warn() } else { c64::ok() };
    ui.add_space(2.0);
    ui.label(egui::RichText::new(text).color(col));
    if !plan.choices.is_empty() {
        ui.separator();
        ui.label(egui::RichText::new("FIXES").color(c64::accent()).strong());
        egui::ScrollArea::vertical()
            .id_salt("repair_scroll")
            .max_height(260.0)
            .show(ui, |ui| {
                for c in &mut plan.choices {
                    let tip = fix_tip(&c.fix);
                    ui.checkbox(&mut c.apply, c.fix.to_string())
                        .on_hover_text(tip);
                }
            });
    }
    for note in &plan.notes {
        ui.label(egui::RichText::new(format!("Note: {note}.")).color(c64::text_dim()));
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if !plan.choices.is_empty() {
            let n = plan.choices.iter().filter(|c| c.apply).count();
            if ui
                .add_enabled(n > 0, egui::Button::new(format!("Repair ({n})")))
                .on_hover_text("make the ticked fixes; Undo takes them all back")
                .on_disabled_hover_text("tick the fixes to make")
                .clicked()
            {
                acts.push(Act::Repair);
            }
        }
        if ui.button("Close").clicked() {
            *close = true;
        }
    });
}

/// The Disk Health window: each check, coloured by how it came out, with
/// what it found, then the signs of copy protection.
pub(crate) fn health_ui(
    ui: &mut egui::Ui,
    report: &sector64::health::HealthReport,
    close: &mut bool,
) {
    use sector64::health::Level;
    // The verdict first, then each check.
    if report.protection.is_empty() {
        ui.label(egui::RichText::new("No signs of copy protection.").color(c64::ok()));
    } else {
        ui.label(
            egui::RichText::new("SIGNS OF COPY PROTECTION")
                .color(c64::accent())
                .strong(),
        );
        for p in &report.protection {
            ui.indent(p.as_str(), |ui| ui.label(format!("• {p}")));
        }
        ui.label(
            egui::RichText::new("Signs, not proof: damage can look the same.")
                .color(c64::text_dim()),
        );
    }
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("health_scroll")
        // What's left of the window's height, less Close's row, so Close
        // stays on a short screen.
        .max_height(380.0_f32.min(ui.available_height() - 40.0).max(40.0))
        .show(ui, |ui| {
            for c in &report.checks {
                let (mark, col) = match c.level {
                    Level::Good => ("✓", c64::ok()),
                    Level::Note => ("•", c64::text()),
                    Level::Warning => ("⚠", c64::warn()),
                };
                ui.label(
                    egui::RichText::new(format!("{mark} {}: {}", c.title, c.summary)).color(col),
                );
                ui.indent(c.title, |ui| {
                    for d in &c.details {
                        ui.label(
                            egui::RichText::new(d)
                                .text_style(fixed_text())
                                .color(c64::text_dim()),
                        );
                    }
                });
            }
        });
    ui.add_space(6.0);
    if ui.button("Close").clicked() {
        *close = true;
    }
}

/// The files in a listing that decode as pictures (by load address and
/// length, as the PIC preview detects them), in listing order.
pub(crate) fn gallery_pictures(nodes: &[Node]) -> Vec<(usize, sector64::Picture)> {
    nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| {
            let data = n.data.as_ref().ok()?;
            Some((i, sector64::picture::decode(data)?))
        })
        .collect()
}

/// The Picture Gallery window: a thumbnail of each picture, framed in its
/// border colour where it has one, with its name and format. Clicking one
/// selects the file and shows it in the PIC preview.
pub(crate) fn gallery_ui(
    ui: &mut egui::Ui,
    gallery: &Gallery,
    selected: Option<usize>,
    acts: &mut Vec<Act>,
) {
    if gallery.pics.is_empty() {
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!(
                    "No pictures here. The gallery shows files by these programs, found \
                         by where they load and how long they are: {}.",
                    sector64::PicFormat::ALL.map(|f| f.name()).join(", ")
                ))
                .color(c64::text_dim()),
            )
            .wrap(),
        );
        return;
    }
    ui.label(
        egui::RichText::new(format!(
            "{} picture{}; click one to show it in the preview",
            gallery.pics.len(),
            if gallery.pics.len() == 1 { "" } else { "s" }
        ))
        .color(c64::text_dim()),
    );
    let thumb = egui::vec2(160.0, 100.0);
    egui::ScrollArea::vertical()
        .id_salt("gallery_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                for p in &gallery.pics {
                    let chosen = selected == Some(p.node);
                    let frame = egui::Frame::none()
                        .fill(p.border.map_or(c64::well(), c64_color))
                        .inner_margin(egui::Margin::same(4.0))
                        .stroke(egui::Stroke::new(
                            2.0,
                            if chosen {
                                c64::bright()
                            } else {
                                c64::accent_dim()
                            },
                        ));
                    // Its whole width is asked for at once, so a row ends
                    // where the next one wouldn't fit, rather than taking
                    // what's left and growing the window past it.
                    let cell = egui::vec2(thumb.x + 12.0, thumb.y + 60.0);
                    ui.allocate_ui(cell, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(thumb.x + 12.0);
                            let resp = frame
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Image::new((p.tex.id(), thumb))
                                            .sense(egui::Sense::click()),
                                    )
                                })
                                .inner;
                            let caption = ui.add(
                                egui::Label::new(egui::RichText::new(&p.name).color(if chosen {
                                    c64::bright()
                                } else {
                                    c64::text()
                                }))
                                .truncate()
                                .sense(egui::Sense::click()),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(p.format.name())
                                        .small()
                                        .color(c64::text_dim()),
                                )
                                .truncate(),
                            );
                            if resp.clicked() || caption.clicked() {
                                acts.push(Act::ShowPicture(p.node));
                            }
                            resp.on_hover_text(format!("{} ({})", p.name, p.format.name()));
                        })
                    });
                }
            });
        });
}

/// What a fix does, and what to think about before making it.
pub(crate) fn fix_tip(fix: &Fix) -> &'static str {
    match fix {
        Fix::EndDirectory { .. } => {
            "entries after the break are lost; their files' blocks stay allocated"
        }
        Fix::EndFile { .. } => "the rest of the file is already cut off and can't be found",
        Fix::RemoveFile { .. } => {
            "blocks that only this file uses are freed; untick it if the entry is there on purpose"
        }
        Fix::SplitFile { .. } => {
            "each file gets its own copy, so deleting one can't damage the other"
        }
        Fix::RebuildRel { cut: true, .. } => {
            "records past the break can't be found; the side sectors are made new for what's left"
        }
        Fix::RebuildRel { .. } => {
            "no record is changed: the list a drive finds records by is made new from the file's \
             own blocks"
        }
        Fix::MendGeos { vlir: true, .. } => {
            "only the records named are cut short or emptied; the others, the icon and the \
             description stay as they are"
        }
        Fix::MendGeos { .. } => "the rest of the file is already cut off and can't be found",
        Fix::MarkUsed { .. } => "otherwise the next file written could overwrite them",
        Fix::FreeLost { .. } => {
            "they may be lost parts of broken files, or data a protected game hides: \
             untick it if you want to keep them"
        }
        Fix::Recount { .. } => "the number of free blocks is worked out again",
    }
}

/// A pane's files as the comparison sees them.
pub(crate) fn compare_items(p: &Pane) -> Vec<CompareItem<'_>> {
    p.nodes
        .iter()
        .map(|n| CompareItem {
            name: &n.name,
            kind: &n.badge,
            data: n.data.as_deref().ok(),
        })
        .collect()
}

/// The colour of a Compare row.
pub(crate) fn compare_colour(status: CompareStatus) -> Color32 {
    match status {
        CompareStatus::Same | CompareStatus::Unreadable => c64::text_dim(),
        CompareStatus::Differs(_) => c64::warn(),
        CompareStatus::OnlyLeft | CompareStatus::OnlyRight => c64::orphan(),
    }
}

/// How many rows of a hex diff the Compare window draws at most.
pub(crate) const HEX_DIFF_ROWS: usize = 4096;

/// One line of the Compare byte view: a 16-byte row as `OFFSET  left
/// hex | right hex`, the bytes that differ on a red fill (a byte one file
/// lacks shows as blanks on the fill), or a run of matching rows left out
/// as a dim `… N matching bytes` line.
fn hex_diff_piece(
    job: &mut egui::text::LayoutJob,
    piece: &sector64::compare::HexPiece,
    font: &egui::FontId,
) {
    use sector64::compare::HexPiece;
    let plain = egui::TextFormat::simple(font.clone(), c64::text());
    let dim = egui::TextFormat::simple(font.clone(), c64::text_dim());
    let marked = egui::TextFormat {
        background: c64::differs(),
        ..egui::TextFormat::simple(font.clone(), c64::bright())
    };
    match piece {
        HexPiece::Same { offset, rows } => {
            job.append(
                &format!("        … {} matching bytes from {offset:06X}", rows * 16),
                0.0,
                dim,
            );
        }
        HexPiece::Row(row) => {
            job.append(&format!("{:06X}  ", row.offset), 0.0, dim.clone());
            for (n, side) in [&row.left, &row.right].into_iter().enumerate() {
                if n == 1 {
                    job.append("| ", 0.0, dim.clone());
                }
                for (i, b) in side.iter().enumerate() {
                    if i == 8 {
                        job.append(" ", 0.0, plain.clone());
                    }
                    let text = b.map_or("  ".to_string(), |b| format!("{b:02X}"));
                    let fmt = if row.differs(i) { &marked } else { &plain };
                    job.append(&text, 0.0, fmt.clone());
                    job.append(" ", 0.0, plain.clone());
                }
            }
        }
    }
}

/// The line after the last row drawn, when there are more.
fn hex_diff_more(job: &mut egui::text::LayoutJob, pieces: usize, font: &egui::FontId) {
    job.append(
        &format!("… and {} more rows", pieces - HEX_DIFF_ROWS),
        0.0,
        egui::TextFormat::simple(font.clone(), c64::text_dim()),
    );
}

/// The hex diff of two files, kept between frames (egui's frame cache,
/// keyed by both files' bytes) so a large file isn't compared again on
/// every frame.
#[derive(Default)]
struct HexDiffs;

impl
    egui::util::cache::ComputerMut<(&[u8], &[u8]), std::sync::Arc<Vec<sector64::compare::HexPiece>>>
    for HexDiffs
{
    fn compute(
        &mut self,
        (a, b): (&[u8], &[u8]),
    ) -> std::sync::Arc<Vec<sector64::compare::HexPiece>> {
        std::sync::Arc::new(sector64::compare::hex_diff(a, b, 1))
    }
}

/// The Compare window's contents: what each pane holds, a summary, and a
/// row per file saying how it compares. Clicking a row selects that file
/// in both panes; a differing file's Bytes button shows the two side by
/// side in hex below the list.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compare_ui(
    ui: &mut egui::Ui,
    panes: [&Pane; 2],
    rows: &[CompareRow],
    all: &mut bool,
    bytes: &mut Option<(usize, usize)>,
    open: &mut bool,
    acts: &mut Vec<Act>,
) {
    for (side, p) in ["LEFT ", "RIGHT"].into_iter().zip(panes) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(side).color(c64::text_dim()));
            ui.add(egui::Label::new(egui::RichText::new(&p.title).color(c64::bright())).truncate());
        });
    }
    ui.separator();
    let summary = sector64::compare::summarize(rows);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Close").clicked() {
                *open = false;
            }
            ui.checkbox(all, "Show same")
                .on_hover_text("also list the files that match on both sides");
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let colour = if summary.identical() {
                    c64::ok()
                } else {
                    c64::text()
                };
                ui.add(
                    egui::Label::new(egui::RichText::new(summary.to_string()).color(colour)).wrap(),
                );
            });
        });
    });
    ui.horizontal(|ui| {
        let buttons = [
            (true, "Copy Missing to Right", summary.only_left),
            (false, "Copy Missing to Left", summary.only_right),
        ];
        for (to_right, label, n) in buttons {
            let dest = panes[usize::from(to_right)];
            let label = match n {
                0 => label.to_string(),
                n => format!("{label} ({n})"),
            };
            let (from, to) = if to_right {
                ("left", "right")
            } else {
                ("right", "left")
            };
            let tip = if dest.editable() {
                format!("the {to} pane isn't missing any files")
            } else {
                format!("the {to} pane needs an editable disk or a new archive")
            };
            if ui
                .add_enabled(n > 0 && dest.editable(), egui::Button::new(label))
                .on_hover_text(format!(
                    "copy the files that are only on the {from} into the {to} pane"
                ))
                .on_disabled_hover_text(tip)
                .clicked()
            {
                acts.push(Act::CopyMissing(to_right));
            }
        }
    });
    ui.separator();
    let node = |side: usize, i: Option<usize>| i.and_then(|i| panes[side].nodes.get(i));
    let data = |side: usize, i: Option<usize>| node(side, i).and_then(|n| n.data.as_deref().ok());
    // The rows whose bytes can be shown: both files there and readable,
    // and their bytes differ.
    let has_bytes = |row: &CompareRow| {
        matches!(row.status, CompareStatus::Differs(d) if d.first.is_some())
            && data(0, row.left).is_some()
            && data(1, row.right).is_some()
    };
    // Forget a byte view whose files are gone or now match.
    let viewed = bytes.and_then(|(l, r)| {
        rows.iter()
            .find(|row| row.left == Some(l) && row.right == Some(r) && has_bytes(row))
    });
    if viewed.is_none() {
        *bytes = None;
    }
    let shown: Vec<&CompareRow> = rows
        .iter()
        .filter(|r| *all || r.status != CompareStatus::Same)
        .collect();
    if shown.is_empty() {
        ui.label(egui::RichText::new("No differences.").color(c64::text_dim()));
        return;
    }
    let list_height = if viewed.is_some() {
        (ui.available_height() * 0.3).max(80.0)
    } else {
        f32::INFINITY
    };
    egui::ScrollArea::vertical()
        .id_salt("compare_scroll")
        .auto_shrink([false, true])
        .max_height(list_height)
        .show(ui, |ui| {
            egui::Grid::new("compare_grid")
                .striped(true)
                .num_columns(6)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    for head in ["", "NAME", "LEFT", "RIGHT", "", ""] {
                        ui.label(egui::RichText::new(head).color(c64::text_dim()));
                    }
                    ui.end_row();
                    for row in shown {
                        let (l, r) = (node(0, row.left), node(1, row.right));
                        let kinds = [l.map(|n| n.badge.as_str()), r.map(|n| n.badge.as_str())];
                        let colour = compare_colour(row.status);
                        let note = row.status.describe(kinds);
                        ui.label(egui::RichText::new(row.status.mark()).color(colour));
                        if ui
                            .selectable_label(false, egui::RichText::new(&row.name).color(colour))
                            .on_hover_text("select it in both panes")
                            .clicked()
                        {
                            acts.push(Act::CompareSelect(row.left, row.right));
                        }
                        for n in [l, r] {
                            let size = match n.map(|n| n.data.as_ref()) {
                                Some(Ok(d)) => format!("{} B", d.len()),
                                Some(Err(_)) => "?".into(),
                                None => "—".into(),
                            };
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(size);
                                },
                            );
                        }
                        ui.label(egui::RichText::new(note).color(colour));
                        if has_bytes(row) {
                            let pair = row.left.zip(row.right);
                            let on = *bytes == pair;
                            if ui
                                .selectable_label(on, "Bytes")
                                .on_hover_text("show the two files side by side in hex")
                                .clicked()
                            {
                                *bytes = if on { None } else { pair };
                            }
                        } else {
                            ui.label("");
                        }
                        ui.end_row();
                    }
                });
        });
    let Some(row) = viewed else {
        return;
    };
    let (Some(a), Some(b)) = (data(0, row.left), data(1, row.right)) else {
        return;
    };
    ui.separator();
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button("Hide Bytes")
                .on_hover_text("close the byte view")
                .clicked()
            {
                *bytes = None;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(format!("\"{}\"", row.name)).color(c64::bright()));
                let n = sector64::compare::bytes_differing(a, b);
                let what = if n == 1 {
                    "byte differs"
                } else {
                    "bytes differ"
                };
                ui.label(
                    egui::RichText::new(format!("{n} {what}; left | right")).color(c64::text_dim()),
                );
            });
        });
    });
    // The rows' font: the usual monospace, smaller to fit the window's
    // width (the C64 font is wide), scrolling sideways below 7 px.
    const COLS: f32 = 8.0 + 2.0 * 50.0 + 2.0;
    let mut font = egui::TextStyle::Monospace.resolve(ui.style());
    let cw = ui.fonts(|f| f.glyph_width(&font, '0'));
    let fit = ui.available_width() / (COLS * cw);
    if fit < 1.0 {
        font.size = (font.size * fit).floor().max(7.0);
    }
    type Cache =
        egui::util::cache::FrameCache<std::sync::Arc<Vec<sector64::compare::HexPiece>>, HexDiffs>;
    let pieces = ui.memory_mut(|m| m.caches.cache::<Cache>().get((a, b)));
    // A row at a time, laying out only those in sight: a large file has
    // thousands, too many to lay out on every frame.
    let shown = pieces.len().min(HEX_DIFF_ROWS);
    let lines = shown + usize::from(pieces.len() > HEX_DIFF_ROWS);
    let row_h = ui.fonts(|f| f.row_height(&font));
    // No gaps between rows: set out here, since `show_rows` counts them too.
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::both()
        .id_salt("compare_bytes")
        .auto_shrink([false, true])
        .show_rows(ui, row_h, lines, |ui, range| {
            for i in range {
                let mut job = egui::text::LayoutJob::default();
                if i < shown {
                    hex_diff_piece(&mut job, &pieces[i], &font);
                } else {
                    hex_diff_more(&mut job, pieces.len(), &font);
                }
                ui.add(egui::Label::new(job).extend());
            }
        });
}

/// The Undelete window: each scratched file with its blocks and whether it
/// can come back, the type to give it, and an Undelete button for each one
/// that can.
pub(crate) fn undelete_ui(
    ui: &mut egui::Ui,
    found: &[sector64::undelete::Scratched],
    file_type: &mut usize,
    acts: &mut Vec<Act>,
    close: &mut bool,
) {
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    if found.is_empty() {
        ui.label("The directory remembers no scratched files.");
    } else {
        ui.label(
            egui::RichText::new(
                "Scratching a file frees its blocks but leaves its name in the directory. \
                 Until something is written over those blocks, it can come back.",
            )
            .color(c64::text_dim()),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Undelete as");
            for (i, t) in ["PRG", "SEQ", "USR"].iter().enumerate() {
                ui.selectable_value(file_type, i, *t);
            }
            ui.label(egui::RichText::new("(scratching erased the type)").color(c64::text_dim()));
        });
        ui.add_space(4.0);
        egui::Grid::new("undelete_grid")
            .striped(true)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                for (i, f) in found.iter().enumerate() {
                    ui.label(format!("\"{}\"", f.name));
                    ui.label(format!("{} BLK", f.blocks));
                    match &f.chain {
                        Ok(_) => {
                            if ui
                                .button("Undelete")
                                .on_hover_text("mark its blocks used and give it back its slot")
                                .clicked()
                            {
                                acts.push(Act::Undelete(i));
                            }
                        }
                        Err(why) => {
                            ui.label(
                                egui::RichText::new(format!("lost: {why}")).color(c64::warn()),
                            );
                        }
                    }
                    ui.end_row();
                }
            });
    }
    ui.add_space(8.0);
    if ui.button("Close").clicked() {
        *close = true;
    }
}
