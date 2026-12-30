//! Unit tests and headless whole-UI tests for the GUI.

use super::*;
use sector64::FileType;

mod asking;
mod basic_editor;
mod editing;
mod filling_the_screen;
mod layout;
mod opening;
mod preferences;
mod previews;
mod real_drive;
mod sending;
mod several_tabs;
mod tool_windows;
mod updating;

thread_local! {
    /// What `drops_work` answers in this test's thread, instead of asking
    /// the session: CI has no Wayland, so it draws the hint about dropping
    /// files that a Wayland desktop doesn't.
    pub(crate) static DROPS: std::cell::Cell<Option<bool>> =
        const { std::cell::Cell::new(None) };
}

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

/// A fresh, empty scratch folder for one test, inside this run's root.
pub(crate) fn scratch(tag: &str) -> PathBuf {
    crate::test_temp::dir(tag)
}

fn sample_d64() -> Vec<u8> {
    let mut disk = Disk::format("ZIP TEST", "ZT");
    let data: Vec<u8> = (0..5000u32).map(|i| (i * 7 % 251) as u8).collect();
    disk.write_file("HELLO", FileType::Prg, &data).unwrap();
    disk.as_bytes().to_vec()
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

/// Run frames, clicking the text `label` where it's drawn.
fn click_text(ctx: &egui::Context, app: &mut App, label: &str) {
    click_found(ctx, app, |out, _| {
        drawn_texts(out)
            .into_iter()
            .find(|(t, _)| t == label)
            .map(|(_, at)| at)
            .unwrap_or_else(|| panic!("no \"{label}\" on screen"))
    });
}

/// Where each image is drawn, by texture.
fn drawn_images(out: &egui::FullOutput) -> Vec<(egui::TextureId, egui::Rect)> {
    fn walk(shape: &egui::Shape, acc: &mut Vec<(egui::TextureId, egui::Rect)>) {
        match shape {
            // egui draws most images as a textured rectangle.
            egui::Shape::Rect(r) if r.fill_texture_id != egui::TextureId::default() => {
                acc.push((r.fill_texture_id, r.rect));
            }
            egui::Shape::Mesh(m) if !m.vertices.is_empty() => {
                acc.push((m.texture_id, m.calc_bounds()));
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

/// Click the topmost icon drawn with the texture `pick` chooses.
fn click_icon(ctx: &egui::Context, app: &mut App, pick: impl Fn(&Icons) -> egui::TextureId) {
    click_found(ctx, app, |out, app| {
        let id = pick(app.icons.as_ref().expect("icons load on the first frame"));
        drawn_images(out)
            .into_iter()
            .filter(|(t, _)| *t == id)
            .map(|(_, r)| r)
            .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
            .expect("that icon isn't on screen")
    });
}

/// Draw two frames, find a spot in the second, and click there.
fn click_found(
    ctx: &egui::Context,
    app: &mut App,
    find: impl FnOnce(&egui::FullOutput, &App) -> egui::Rect,
) {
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
    let pos = find(&out, app).center();
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(app, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(app, vec![button(false)]);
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
