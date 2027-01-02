//! Sector64 GUI — a native browser and editor for Commodore disk images and
//! archives.
//!
//! Opens a disk image (`.d64/.d71/.d81/.g64/.d2m`) or an archive (`.arc/.sda/
//! .lha/.lzh/.sfx/.lbr/.t64/.lnx/.p00/.wr3`), lists the contents, and extracts
//! files. For the writable sector formats (`.d64/.d71/.d81`) it is also an
//! editor: create a blank image, add host files (button or drag-and-drop),
//! rename, delete, and save. G64/D2M/archives are read-only. The `sector64`
//! engine stays dependency-free; this front-end is a separate workspace member.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod ask;
mod basic_ui;
mod collection_ui;
#[cfg(debug_assertions)]
mod debug_hooks;
mod dialogs;
mod dirpng;
mod drive;
mod drive_ui;
mod export_ui;
mod files;
mod frame;
mod fullscreen;
mod grow;
mod hexedit;
mod identify_ui;
mod listing;
#[cfg(target_os = "macos")]
mod mac;
mod one_copy;
mod outside;
mod palette;
mod preview;
mod sector;
mod settings_ui;
mod tabs;
#[cfg(test)]
mod test_temp;
#[cfg(test)]
mod tests;
mod theme;
mod toolbar;
mod tools;
mod ultimate;
mod ultimate_ui;
mod unwritten;
mod update;
mod update_ui;
mod vice;
mod widgets;
mod windows;
pub(crate) use windows::Win;

use ask::*;
use basic_ui::*;
use dialogs::*;
use files::*;
use fullscreen::*;
use hexedit::*;
use listing::*;
use preview::*;
use tabs::*;
use theme::*;
use tools::*;
use update_ui::*;
use vice::*;
use widgets::*;

use std::path::{Path, PathBuf};

use eframe::egui;
use egui::Color32;
use sector64::compare::{Item as CompareItem, Row as CompareRow, Status as CompareStatus};
use sector64::container::t64_refusal;
use sector64::repair::{Fix, RepairPlan};
use sector64::savefile;
use sector64::tokenize::{tokenize, TextProblem, Tokenized};
use sector64::{
    write_lbr, write_lnx, write_p00, write_t64, BamState, BasicDialect, BlockMap, BlockStatus,
    Disk, DosFormat, FileType, GfxKind, GfxSheet, ImportFile, Owner, PicFormat,
};

/// One listed item: name, a short type badge, a detail line, and its decoded
/// bytes (or a reason it can't be extracted).
struct Node {
    name: String,
    /// Short type mnemonic for the colour badge (e.g. "prg"); empty if none.
    badge: String,
    detail: String,
    /// Block count for sorting (disk entries); 0 when not applicable.
    blocks: u32,
    data: Result<Vec<u8>, String>,
    /// The name as drawn, when it differs from `name`: a disk entry whose
    /// name has PETSCII graphics, shown with the C64 font's glyphs. Filter,
    /// rename and matching use `name`.
    shown: Option<String>,
    /// A REL file's record length, where the listing knows it (a disk, an
    /// LNX, an R00); 0 otherwise.
    record_len: u8,
}

impl Node {
    /// A program whose bytes could be read: a PRG, or a file of an archive
    /// that doesn't record types.
    fn is_program(&self) -> bool {
        matches!(self.badge.as_str(), "prg" | "") && self.data.is_ok()
    }
}

/// An open, editable disk and where it came from.
struct EditDisk {
    disk: Disk,
    path: Option<PathBuf>,
    dirty: bool,
}

/// How many edits Undo can step back through.
const UNDO_MAX: usize = 32;

/// The editable content at one point in its history, for Undo / Redo.
enum Snapshot {
    /// An open disk image and whether it differed from the file on disk.
    Disk(Disk, bool),
    /// A new archive's staged files.
    Archive(Vec<ImportFile>),
}

/// One undoable step: the content before (on the undo stack) or after (on the
/// redo stack) an edit, and what the edit was, for the status line.
struct UndoStep {
    snapshot: Snapshot,
    label: String,
}

/// Which column the listing is sorted by.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SortKey {
    Type,
    Name,
    Blocks,
    Size,
}

/// How the preview pane renders the selected file's bytes.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum PreviewMode {
    /// Offset + hex + ASCII gutter (the default).
    #[default]
    Hex,
    /// The bytes as PETSCII text, with CR/LF as line breaks.
    Text,
    /// A BASIC program listed the way the C64's LIST shows it.
    Basic,
    /// The bytes drawn as sprites or characters.
    Gfx,
    /// The bytes disassembled as 6502 machine code.
    Dis,
    /// A paint program's bitmap picture.
    Pic,
    /// A SID music file's header: title, author, addresses, songs.
    Sid,
    /// A CRT cartridge image: its hardware, mode and chips.
    Crt,
}

/// The sprite/character sheet the GFX preview shows, and what it was drawn
/// from: (node index, kind, multicolour, cells per row).
struct GfxView {
    key: (usize, GfxKind, bool, usize),
    sheet: GfxSheet,
    tex: egui::TextureHandle,
    /// The PRG load address the cells were aligned to, if any.
    load: Option<u16>,
    /// Whole cells in the file; the sheet may show fewer.
    total: usize,
}

/// The picture the PIC preview shows, decoded when the selection or the
/// chosen format changes.
struct PicView {
    /// The file, the format asked for, the character set for a screen, and
    /// the palette it's drawn in.
    key: (usize, Option<PicFormat>, bool, palette::Rgb16),
    /// The decoded picture and its texture, or why there's none.
    pic: Result<(Shown, egui::TextureHandle), String>,
}

/// What the PIC preview shows: a paint program's picture, or a text
/// screen dump drawn with the C64 font (VIEW-12).
struct Shown {
    /// 320×200 C64 colour numbers.
    pixels: Vec<u8>,
    border: Option<u8>,
    /// What it is, for the line above it.
    what: String,
    /// The dump, when it's a text screen.
    screen: Option<sector64::screendump::ScreenDump>,
}

/// The Picture Gallery's thumbnails: every picture in the focused pane,
/// with the names it was made from, so it's made again when the listing
/// changes.
pub(crate) struct Gallery {
    names: Vec<String>,
    /// The palette they're drawn in.
    colors: palette::Rgb16,
    pics: Vec<GalleryPic>,
}

/// One picture in the gallery.
pub(crate) struct GalleryPic {
    /// Its row in the pane's listing.
    node: usize,
    name: String,
    format: PicFormat,
    border: Option<u8>,
    tex: egui::TextureHandle,
}

/// A pending action blocked by unsaved changes. (Opening and making things
/// never are: they go in a tab of their own.)
enum Confirm {
    /// Quit once the user discards changes.
    Quit,
    /// Close the focused pane's showing tab.
    CloseTab,
}

/// One open disk or archive and everything about how it's listed: the
/// files, the selection, sort and filter, undo history and preview caches.
#[derive(Default)]
struct Pane {
    /// Tells this tab from every other one opened since the start.
    id: u64,
    /// Path of the open file (shown on the "Open:" line).
    opened_path: Option<String>,
    /// The ZIP member this is, when it was opened from a ZIP's listing.
    member: Option<String>,
    /// The listing's heading (disk name and ID, or what kind of archive).
    title: String,
    nodes: Vec<Node>,
    /// Counts the times the listing was made again, so what's about one row
    /// can tell that the rows have changed.
    list: u64,
    selected: Option<usize>,
    /// Extra rows marked for a multi-file extract (Ctrl/Shift-click).
    marked: std::collections::BTreeSet<usize>,
    /// The listing is a ZIP's members, so opening one is a double-click.
    zip_listing: bool,
    /// Why the last file opened in this pane didn't open; shown in the
    /// middle of the empty pane until something opens or is made.
    open_error: Option<String>,
    /// Column sort: `(key, ascending)`; `None` is directory order.
    sort: Option<(SortKey, bool)>,
    /// Case-insensitive name filter; empty shows everything.
    filter: String,
    /// Inline rename: the row whose name is being edited, the text being
    /// typed, and whether the edit field should grab focus this frame.
    renaming: Option<usize>,
    rename_to: String,
    rename_focus: bool,
    disk: Option<EditDisk>,
    /// The listing is a read-only disk (G64, a 1581-partition D2M, a Zip-Code
    /// set): its rows carry block counts, so the BLK column applies.
    read_only_disk: bool,
    /// The read-only disk itself, kept for the disk map.
    ro_disk: Option<Disk>,
    /// The disk map, built when the window opens and dropped on every change.
    map_cache: Option<BlockMap>,
    // staging list when building a new archive
    archive: Option<Vec<ImportFile>>,
    /// What the new archive held when it was last saved, to tell whether it
    /// has unsaved changes (undo can step back to exactly what was saved).
    archive_saved: Option<Vec<ImportFile>>,
    /// Edits that Undo steps back through, newest last.
    undo: Vec<UndoStep>,
    /// Edits that Redo re-applies, newest last; cleared by any new edit.
    redo: Vec<UndoStep>,
    /// Cached rendered preview: (node index, mode it was rendered in, text).
    hex_cache: Option<(usize, PreviewMode, Option<BasicDialect>, String)>,
    /// The GFX preview's sheet, redrawn when the selection or options change.
    gfx_cache: Option<GfxView>,
    /// The PIC preview's decoded picture.
    pic_cache: Option<PicView>,
}

/// What File > Export Directory saves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DirExport {
    Png,
    Petscii,
    Text,
}

#[derive(Default)]
struct App {
    /// The open disk or archive: in dual-pane view, the focused pane, the one
    /// the menus and keys act on.
    pane: Pane,
    /// The other pane in dual-pane view. Focusing it swaps it with `pane`.
    back: Pane,
    /// The focused side's tabs that aren't showing, and the other side's.
    tabs: Tabs,
    back_tabs: Tabs,
    /// The last tab's `Pane::id`.
    last_tab: u64,
    /// Files still to open after the one that's loading.
    opening: OpenQueue,
    /// Files handed over by copies started later (APP-55).
    one_copy: one_copy::OneCopy,
    /// Files another copy handed over that haven't been opened yet.
    handed_over: Vec<PathBuf>,
    /// Files opened from the file manager get a window of their own, not a
    /// tab in the one that's open (Settings; kept).
    separate_windows: bool,
    /// Whether two panes show side by side.
    dual: bool,
    /// Whether the focused pane is the right-hand one.
    focus_right: bool,
    /// Which floating windows are open (the Esc order is `Win::ESC_ORDER`).
    windows: windows::Windows,
    /// The text size (Edit > Settings…, or Ctrl+Plus/Minus), kept.
    text_size: settings_ui::TextSize,
    /// Whether Compare lists the files that are the same on both sides as
    /// well as the differences.
    compare_all: bool,
    /// The Compare window's byte view: the left and right file (by index
    /// in each pane) shown side by side in hex.
    compare_bytes: Option<(usize, usize)>,
    // new-image controls
    new_fmt: usize, // an index into NEW_DISK_FORMATS
    new_name: String,
    new_id: String,
    // editing
    add_type: usize, // 0=prg,1=seq,2=usr
    // bottom bar
    out_dir: String,
    status: String,
    /// Last status text turned into a toast, so each change toasts once.
    last_status: String,
    /// Active transient notifications (newest first in the stack).
    toasts: Vec<Toast>,
    /// Recently opened or saved files, newest first (File ▸ Open Recent).
    recent: Vec<String>,
    /// The update checker (APP-26).
    updates: Updates,
    /// A pending confirmation (unsaved changes before open/quit).
    confirm: Option<Confirm>,
    /// "Save first" was chosen there, and is still saving.
    save_first: Option<SaveFirst>,
    /// A file window is open, or about to be.
    asking: Option<Asking>,
    /// The block the Sector Editor shows.
    sector: sector::SectorEditor,
    /// The hex editor (EDIT-15): a whole file's bytes, while it's open.
    hex: Option<HexEditor>,
    /// Screen dumps show in the lower-case character set.
    screen_lower: bool,
    /// The Disk Map's clicks mark blocks used or free in the BAM.
    map_bam_edit: bool,
    /// The Find window's search.
    find: FindState,
    /// The BASIC editor's program.
    /// The New Disk dialog is open.
    show_new_disk: bool,
    /// The Disk Name dialog is open, with the name and ID being typed.
    show_disk_name: bool,
    /// The Name Characters dialog, when it's open.
    name_edit: Option<NameEdit>,
    /// The Type and Address dialog, when it's open.
    file_props: Option<FileProps>,
    /// The pane and its list ([`Pane::list`]) those two were opened on.
    dialog_list: (u64, u64),
    disk_name: String,
    disk_id: String,
    basic: BasicEditor,
    // preview/validation pane
    /// How the preview pane renders bytes (hex or PETSCII text).
    preview_mode: PreviewMode,
    /// The BASIC dialect the BASIC preview lists in; `None` detects it.
    basic_dialect: Option<BasicDialect>,
    /// What the GFX preview draws the bytes as, and whether in multicolour.
    gfx_kind: GfxKind,
    gfx_multi: bool,
    /// The PIC preview's format (`None` detects it).
    pic_format: Option<PicFormat>,
    validation: String,
    /// Whether the last check found anything wrong, and the fixes it offers.
    validation_bad: bool,
    repair: RepairPlan,
    /// The Disk Health window's report, while it's open.
    health: Option<sector64::health::HealthReport>,
    /// The Identify window, while it's open, and the DAT file or folder it
    /// looks in (saved; empty for none).
    identify: Option<identify_ui::Identify>,
    dat_path: String,
    /// Tools > Collection.
    collection: collection_ui::Collection,
    /// File > Export for a Device.
    export: export_ui::Export,
    /// Tools > Send to Ultimate…
    ultimate: ultimate_ui::Ultimate,
    /// The type the Undelete window restores files as (0 PRG, 1 SEQ, 2 USR).
    undelete_type: usize,
    // whether the preview pane is visible (toggled from the menu bar)
    show_preview: bool,
    /// Limits the frame rate where vsync is off.
    #[cfg(target_os = "linux")]
    pacer: FramePacer,
    /// The icon row under the menus is hidden (View > Toolbar; kept).
    hide_toolbar: bool,
    /// Draw in the built-in C64 font even when C64 Pro Mono is installed
    /// (Settings; kept). APP-40.
    builtin_font: bool,
    /// Draw the interface in an ordinary font, and only what's on the disk
    /// in the C64 one (Settings; kept). APP-47.
    regular_font: bool,
    /// The colours the interface is drawn in (Settings; kept). APP-22.
    theme: Theme,
    /// The colours of pictures and C64 screens, when they aren't the
    /// built-in ones (Settings; kept). APP-56.
    palette: Option<palette::Palette>,
    /// The window widened for the preview or a second pane. APP-08.
    grow: grow::Grow,
    full_screen: FullScreen,
    /// The `builtin_font` and `regular_font` the fonts were last loaded
    /// for, so a change reloads them.
    font_loaded: Option<(bool, bool)>,
    /// The C64 font in use is the built-in one (chosen, or no C64 Pro
    /// Mono installed); pictures of PETSCII use the same one.
    font_builtin: bool,
    /// The Picture Gallery's thumbnails, once made.
    gallery: Option<Gallery>,
    // which page the Help window shows
    help_page: HelpPage,
    // button-icon textures, built lazily on the first frame
    icons: Option<Icons>,
    /// Folder holding VICE's emulators, chosen when they weren't on the PATH.
    vice_dir: String,
    /// Open another VICE for each run, not use the one that's open.
    vice_each_new: bool,
    /// Emulators started by Run in VICE.
    vice_runs: Vec<ViceRun>,
    /// What's been sent to one of them and not yet answered.
    vice_asks: Vec<ViceAsk>,
    /// The Real Drive window and its jobs (TOOL-03).
    drive: drive_ui::DriveState,
    /// A file being opened in the background.
    loading: Option<Loading>,
    /// Startup actions for screenshots (`SECTOR64_DEBUG`, debug builds).
    #[cfg(debug_assertions)]
    debug: debug_hooks::DebugHooks,
}

/// A file being read and decoded on another thread (APP-07).
struct Loading {
    path: PathBuf,
    /// The thread's result, when it has one.
    rx: std::sync::mpsc::Receiver<Result<Opened, String>>,
    /// Bytes read so far, and the file's size.
    read: std::sync::Arc<std::sync::atomic::AtomicU64>,
    size: u64,
    started: std::time::Instant,
    /// The pane it opens in (the right one, in dual view).
    right: bool,
    /// Added to the status line once it's open (dropped files left out).
    note: Option<String>,
}

/// Actions collected from the UI and applied after the frame (keeps egui
/// closures free of `&mut self` conflicts).
enum Act {
    OpenDialog,
    /// File > New > Disk Image… (Ctrl+N): the New Disk dialog.
    NewDiskDialog,
    /// Help > Check for Updates…: open the window and check now.
    CheckForUpdates,
    Select(usize),
    /// Ctrl-click: toggle this row in the multi-select set.
    ToggleMark(usize),
    /// Shift-click: mark the range from the active row to this one.
    MarkRange(usize),
    PickOutDir,
    CopiedPath,
    Sort(SortKey),
    /// Show another partition of the open CMD image.
    Partition(u8),
    ExtractSelected,
    ExtractAll,
    Create,
    AddFile,
    /// Add these host files, each typed by its extension or P00 header.
    AddPaths(Vec<PathBuf>),
    /// Move the selected entry one place up (`false`) or down the directory.
    MoveEntry(bool),
    /// Lock the selected files, or unlock them if all are locked.
    ToggleLock,
    /// Add a separator line after the selected entry.
    AddSeparator,
    /// Add a boot menu program, first on the disk.
    AddBootMenu,
    /// Open the Disk Name dialog with the disk's name and ID.
    OpenDiskName,
    /// Stop waiting for a file that's opening in the background.
    CancelLoading,
    /// Save the selected file(s) into the Output folder as readable text.
    ExtractText,
    /// File > Export Directory ▸: the listing as a C64 shows it.
    ExportDirectory(DirExport),
    /// Bring back scratched file `n` (an index into `Disk::scratched`).
    Undelete(usize),
    /// Enter or a double-click on a row: open it if it's a disk image or
    /// archive in a ZIP's listing, else extract it.
    Activate,
    /// Up out of the CMD subdirectory the pane shows.
    UpDirectory,
    /// Give the disk the name and ID typed in the Disk Name dialog.
    SetHeader,
    /// Open the Name Characters dialog on the selected entry.
    OpenNameChars,
    /// Open the Type and Address dialog on the selected file.
    OpenFileProps,
    /// Apply the Type and Address dialog.
    SetFileProps,
    /// Write the Name Characters dialog's name to its entry.
    SetNameRaw,
    /// Open these files, each in a tab.
    OpenFiles(Vec<PathBuf>),
    /// Show an empty tab.
    NewTab,
    /// Show the focused pane's tab at this place.
    ShowTab(usize),
    /// Close it.
    CloseTab(usize),
    /// Close the showing tab.
    CloseThisTab,
    /// Show the next tab to the right (`true`) or the left.
    StepTab(bool),
    /// File > New > Disk from Folder…: pick a folder.
    DiskFromFolder,
    /// Show a status message.
    /// Open a file from the recent-files list.
    OpenRecent(PathBuf),
    /// Empty the recent-files list.
    ClearRecent,
    Undo,
    Redo,
    Rename,
    Delete,
    Save,
    SaveAs,
    /// BASIC editor: load its text from a file, or from the selected program.
    BasicOpen,
    BasicFromSelected,
    /// BASIC editor: save its text to a file, or put the program on the disk.
    BasicSaveText,
    BasicAdd,
    Validate,
    /// Tools > Disk Health: check the open disk and show the report.
    Health,
    /// Tools > Identify…: the open file's checksums, looked up in a DAT.
    Identify,
    /// Tools > Re-lay Disk: write every file again, laid out as the drive
    /// lays out a new file, as one step of Undo.
    Relay,
    /// View > Picture Gallery: open or close it.
    ToggleGallery,
    /// A gallery thumbnail: select that file and show it in the PIC preview.
    ShowPicture(usize),
    /// Validation window: apply the fixes that are ticked.
    Repair,
    NewArchive,
    SaveArchiveAs,
    /// Write the focused pane's files out as a new disk or archive.
    ConvertTo(sector64::convert::Target),
    /// Make a cartridge (a CRT) of the selected program.
    MakeCartridge,
    /// Make an EasyFlash cartridge, with a menu, of the marked programs or
    /// all of them.
    MakeEasyFlash,
    /// Open the Collection window.
    Collection,
    /// Open the Export for a Device window.
    Export,
    /// Open the Send to Ultimate window.
    Ultimate,
    /// Start the open disk, or the selected program, in VICE.
    RunVice,
    /// Dual-pane view: focus the other pane.
    FocusOther,
    /// Start renaming this row in place.
    StartRename(usize),
    /// Dual-pane view: copy the chosen files into the other pane.
    CopyToPane,
    /// Compare window: select this file in the left and right panes.
    CompareSelect(Option<usize>, Option<usize>),
    /// Compare window: copy the files missing from the right pane into it
    /// (`true`), or the ones missing from the left pane (`false`).
    CopyMissing(bool),
    /// Open the Sector Editor at this track and sector.
    SectorOpen(u8, u8),
    /// Sector Editor: write its staged edits to the disk.
    SectorWrite,
    /// Open the selected file in the hex editor.
    HexEdit,
    /// Write the hex editor's bytes back to the file.
    HexWrite,
    /// Mark a block used (`true`) or free in the BAM, from the Disk Map.
    BamSet(u8, u8, bool),
    /// Save the previewed screen dump as PETSCII to print (a .seq).
    SaveScreenPetscii,
    /// Save the selected PRG as assembler source for this assembler.
    SaveSource(sector64::asm::Assembler),
    /// Find window: search the listing's files.
    Find,
    /// Mark every file the listing shows (the filter decides which).
    SelectAll,
    /// Find window: show this file's match at this offset.
    FindShow(usize, usize),
}

impl Pane {
    /// Whether add/rename/delete apply (an editable disk or a new archive).
    fn editable(&self) -> bool {
        self.disk.is_some() || self.archive.is_some()
    }

    /// The disk the map shows: the editable one or a read-only one.
    fn map_disk(&self) -> Option<&Disk> {
        self.disk
            .as_ref()
            .map(|e| &e.disk)
            .or(self.ro_disk.as_ref())
    }

    /// Whether nothing is open in this pane: no disk, archive or listing,
    /// even an empty one.
    fn nothing_open(&self) -> bool {
        !self.editable() && !self.read_only_disk && self.opened_path.is_none()
    }

    /// Whether the open disk has unsaved edits, or the new archive has files
    /// that aren't saved as they are now.
    fn is_dirty(&self) -> bool {
        self.disk.as_ref().is_some_and(|e| e.dirty) || self.archive_unsaved()
    }

    /// The new archive holds files, and they differ from what was saved.
    fn archive_unsaved(&self) -> bool {
        self.archive
            .as_ref()
            .is_some_and(|a| !a.is_empty() && self.archive_saved.as_ref() != Some(a))
    }

    /// How the unsaved-changes prompt names what this pane would lose:
    /// the focused pane (`this`) or the other one, in single or dual view.
    fn unsaved_name(&self, this: bool, dual: bool) -> &'static str {
        match (this, dual, self.archive.is_some()) {
            (true, false, false) => "the open disk",
            (true, false, true) => "the new archive",
            (true, true, false) => "this pane's disk",
            (true, true, true) => "this pane's new archive",
            (false, _, false) => "the other pane's disk",
            (false, _, true) => "the other pane's new archive",
        }
    }

    /// Node indices in display order: filtered by `filter` (case-insensitive
    /// name match), then sorted (directory order unless a sort is set).
    fn sorted_order(&self, filter: &str) -> Vec<usize> {
        let f = filter.trim().to_lowercase();
        let mut order: Vec<usize> = (0..self.nodes.len())
            .filter(|&i| f.is_empty() || self.nodes[i].name.to_lowercase().contains(&f))
            .collect();
        if let Some((key, asc)) = self.sort {
            let size = |n: &Node| n.data.as_ref().map(|d| d.len()).unwrap_or(0);
            order.sort_by(|&a, &b| {
                let (na, nb) = (&self.nodes[a], &self.nodes[b]);
                let o = match key {
                    SortKey::Type => na.badge.cmp(&nb.badge).then_with(|| na.name.cmp(&nb.name)),
                    SortKey::Name => na.name.to_uppercase().cmp(&nb.name.to_uppercase()),
                    SortKey::Blocks => na.blocks.cmp(&nb.blocks),
                    SortKey::Size => size(na).cmp(&size(nb)),
                };
                if asc {
                    o
                } else {
                    o.reverse()
                }
            });
        }
        order
    }

    /// Cycle the sort on a column: off → ascending → descending → off.
    fn cycle_sort(&mut self, key: SortKey) {
        self.sort = match self.sort {
            Some((k, true)) if k == key => Some((key, false)),
            Some((k, false)) if k == key => None,
            _ => Some((key, true)),
        };
    }

    /// Rebuild the listing from the editable disk or the archive staging list.
    fn refresh(&mut self) {
        if let Some(ed) = &self.disk {
            let (title, nodes) = disk_nodes(&ed.disk);
            let dirty = if ed.dirty { "  •modified" } else { "" };
            self.title = format!("{title}{dirty}");
            self.nodes = nodes;
        } else if let Some(stage) = &self.archive {
            let saved = self.archive_saved.as_ref() == Some(stage);
            let state = if saved { "saved" } else { "unsaved" };
            self.title = format!("New archive — {} file(s) ({state})", stage.len());
            self.nodes = stage
                .iter()
                .map(|f| Node {
                    name: f.name.clone(),
                    badge: f.file_type.mnemonic().to_string(),
                    detail: String::new(), // size is in the SIZE column
                    blocks: 0,
                    data: Ok(f.data.clone()),
                    shown: None,
                    record_len: f.record_len,
                })
                .collect();
        }
        if let Some(i) = self.selected {
            if i >= self.nodes.len() {
                self.selected = None;
            }
        }
        // The list was rebuilt: everything worked out from the old one goes.
        self.forget_derived();
    }

    /// Forget what was worked out from the listing as it was: the preview
    /// pane's views, the disk map, the marks and any rename in progress
    /// (indices may have shifted, and the disk may have changed).
    fn forget_derived(&mut self) {
        self.list += 1;
        self.drop_previews();
        self.map_cache = None;
        self.renaming = None;
        self.marked.clear();
    }

    /// Drop the preview pane's views; they're made again for the file
    /// selected next.
    fn drop_previews(&mut self) {
        self.hex_cache = None;
        self.gfx_cache = None;
        self.pic_cache = None;
    }

    /// The editable content as it is now, if a disk or new archive is open.
    fn snapshot(&self) -> Option<Snapshot> {
        if let Some(ed) = &self.disk {
            Some(Snapshot::Disk(ed.disk.clone(), ed.dirty))
        } else {
            self.archive.as_ref().map(|a| Snapshot::Archive(a.clone()))
        }
    }

    /// Put `snapshot` back as the editable content.
    fn restore(&mut self, snapshot: Snapshot) {
        match snapshot {
            Snapshot::Disk(disk, dirty) => {
                if let Some(ed) = &mut self.disk {
                    ed.disk = disk;
                    ed.dirty = dirty;
                }
            }
            Snapshot::Archive(files) => self.archive = Some(files),
        }
        self.refresh();
    }

    /// Record a successful edit: `before` goes on the undo stack and the redo
    /// stack is dropped (a new edit starts a new branch of history).
    fn record(&mut self, before: Option<Snapshot>, label: &str) {
        let Some(snapshot) = before else { return };
        self.undo.push(UndoStep {
            snapshot,
            label: label.to_string(),
        });
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

/// Keeps animations (the spinner) from drawing as fast as the processor
/// allows, now that Linux draws without vsync (APP-44).
#[cfg(target_os = "linux")]
#[derive(Default)]
pub(crate) struct FramePacer {
    last: Option<std::time::Instant>,
}

#[cfg(target_os = "linux")]
impl FramePacer {
    /// The shortest time between two frames: 120 a second.
    const MIN_FRAME: std::time::Duration = std::time::Duration::from_micros(8_333);

    /// How long to wait before drawing a frame that's due `now`.
    fn wait(&self, now: std::time::Instant) -> std::time::Duration {
        self.last.map_or(std::time::Duration::ZERO, |last| {
            Self::MIN_FRAME.saturating_sub(now.saturating_duration_since(last))
        })
    }

    /// Wait until the next frame is due. Call it once, before drawing.
    fn pace(&mut self) {
        let wait = self.wait(std::time::Instant::now());
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
        self.last = Some(std::time::Instant::now());
    }
}

/// What the desktop, and the folder settings are kept in, know it by.
const APP_ID: &str = "sector64-gui";

impl eframe::App for App {
    /// Persist app state (window geometry is saved by eframe itself).
    fn auto_save_interval(&self) -> std::time::Duration {
        self.save_interval()
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.save_window_size(storage);
        eframe::set_value(storage, "out_dir", &self.out_dir);
        eframe::set_value(storage, "dual_pane", &self.dual);
        eframe::set_value(storage, one_copy::SETTING, &self.separate_windows);
        eframe::set_value(storage, "recent_files", &self.recent);
        eframe::set_value(storage, "vice_dir", &self.vice_dir);
        eframe::set_value(storage, "vice_each_new", &self.vice_each_new);
        eframe::set_value(storage, "drive_unit", &self.drive.unit);
        eframe::set_value(storage, "dat_path", &self.dat_path);
        eframe::set_value(storage, "export", &self.export.saved());
        eframe::set_value(storage, "ultimate", &self.ultimate.saved());
        eframe::set_value(storage, "drive_dir", &self.drive.dir);
        eframe::set_value(storage, "drive_keep_nib", &self.drive.keep_nib);
        eframe::set_value(storage, "drive_output", &self.drive.show_output);
        eframe::set_value(storage, "text_size", &self.text_size.size);
        eframe::set_value(storage, "preview_pane", &self.show_preview);
        eframe::set_value(storage, "hide_toolbar", &self.hide_toolbar);
        eframe::set_value(storage, "builtin_font", &self.builtin_font);
        eframe::set_value(storage, "regular_font", &self.regular_font);
        eframe::set_value(storage, "theme", &self.theme.name());
        let palette = self.palette.as_ref().map(|p| (&p.name, p.colors));
        eframe::set_value(storage, "palette", &palette);
        eframe::set_value(storage, "window_grown", &self.grown_to_keep());
        eframe::set_value(storage, "preview_mode", &self.preview_mode.name());
        self.save_updates(storage);
        let b = &self.basic;
        let dialect = saved_dialect(b.dialect);
        eframe::set_value(
            storage,
            "basic_editor",
            &(&b.text, &b.name, dialect, b.load, b.modified),
        );
        eframe::set_value(storage, "basic_tail", &saved_tail(&b.tail));
    }

    /// Remove the temporary folders of emulators that have already closed;
    /// a running VICE keeps its disk.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // First, as the rest can take a while: a file opened meanwhile gets
        // a window of its own, not this one that's going.
        self.one_copy.set(false);
        // Restart Now after an update: start the new copy as this one goes.
        if let Some(program) = self.updates.restart.take() {
            if let Err(e) = update::launch(&program) {
                eprintln!("couldn't start {}: {e}", program.display());
            }
        }
        // An update that's replacing this copy's files is left to finish.
        self.finish_update();
        // A drive job is stopped as Cancel stops it, so the bus is reset.
        if self.drive.busy() {
            self.drive.cancel();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while self.drive.busy() && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let _ = self.drive.poll();
            }
        }
        // An export stops after the file it's on, so no part of one stays.
        if self.export.busy() {
            self.export.stop();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while self.export.busy() && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(10));
                let _ = self.export.poll();
            }
        }
        for run in &mut self.vice_runs {
            if !run.alive() {
                run.remove_dirs();
            }
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        self.hold_input(input);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        self.debug_hooks(ctx);
        // Linux draws without vsync: see `FramePacer`.
        #[cfg(target_os = "linux")]
        self.pacer.pace();
        self.frame_ui(ctx);
    }
}

/// Whether files dropped on the window reach it: everywhere but a Wayland
/// session on Linux (winit 0.30 has no drag-and-drop there), unless
/// `SECTOR64_X11` put the window on X11.
pub(crate) fn drops_work() -> bool {
    #[cfg(test)]
    if let Some(works) = tests::DROPS.get() {
        return works;
    }
    #[cfg(target_os = "linux")]
    {
        force_x11(std::env::var_os("SECTOR64_X11").as_deref())
            || std::env::var_os("WAYLAND_DISPLAY").is_none()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

/// Whether `SECTOR64_X11` asks for the X11 back-end: set to anything except
/// empty or "0".
#[cfg(any(target_os = "linux", test))]
fn force_x11(v: Option<&std::ffi::OsStr>) -> bool {
    v.is_some_and(|v| !v.is_empty() && v != "0")
}

fn main() -> eframe::Result<()> {
    let mut initial: Vec<String> = std::env::args().skip(1).collect();
    let new_window = initial.iter().any(|a| a == one_copy::NEW_WINDOW);
    initial.retain(|a| a != one_copy::NEW_WINDOW);
    // A copy that's running takes the files, unless the setting says not to.
    let one_copy = match eframe::storage_dir(APP_ID) {
        None => one_copy::OneCopy::default(),
        Some(dir) if one_copy::separate_windows(&dir) => one_copy::OneCopy::off(dir),
        Some(dir) => {
            let files: Vec<PathBuf> = if new_window {
                Vec::new()
            } else {
                initial.iter().map(PathBuf::from).collect()
            };
            match one_copy::find(&dir, &files) {
                one_copy::Found::Handed => return Ok(()),
                one_copy::Found::Free(lock) => one_copy::OneCopy::start(dir, Some(lock)),
                one_copy::Found::Alone => one_copy::OneCopy::start(dir, None),
            }
        }
    };
    // On a Mac the Dock shows the app bundle's icon, which a window icon
    // would replace; an empty one leaves it alone.
    let icon = if cfg!(target_os = "macos") {
        egui::IconData::default()
    } else {
        make_icon()
    };
    // Finder starts apps in "/", which nobody can write to: files extracted
    // without choosing a folder go to the home folder instead.
    #[cfg(target_os = "macos")]
    mac::leave_root_dir();
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(APP_ID)
            .with_inner_size([960.0, 640.0])
            .with_icon(std::sync::Arc::new(icon)),
        persist_window: true,
        // With vsync, NVIDIA's Wayland driver blocks the UI thread in
        // swap_buffers while the window is hidden (on another workspace),
        // so the desktop says the program isn't responding (APP-44).
        // Wayland never tears, and `FramePacer` limits the frame rate.
        vsync: !cfg!(target_os = "linux"),
        // See gui/Cargo.toml: wgpu on Windows, OpenGL (glow) everywhere else.
        #[cfg(windows)]
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    // Linux: native Wayland by default. SECTOR64_X11=1 runs the window
    // through X11 (XWayland on a Wayland desktop) instead, because winit 0.30
    // only delivers drag-and-drop on X11.
    #[cfg(target_os = "linux")]
    if force_x11(std::env::var_os("SECTOR64_X11").as_deref()) {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11 as _;
            builder.with_x11();
        }));
    }
    eframe::run_native(
        "Sector64",
        options,
        Box::new(move |cc| {
            #[cfg(target_os = "macos")]
            mac::guard_quit(&cc.egui_ctx);
            let mut app = App::new(&initial, cc.storage);
            app.one_copy = one_copy;
            app.one_copy.wake(&cc.egui_ctx);
            if let Some(dir) = eframe::storage_dir(APP_ID) {
                app.collection.file = dir.join("collection.s64cat");
            }
            app.font_builtin = !load_font(&cc.egui_ctx, app.builtin_font, app.regular_font);
            app.font_loaded = Some((app.builtin_font, app.regular_font));
            apply_theme(&cc.egui_ctx, app.theme);
            Ok(Box::new(app))
        }),
    )
}
