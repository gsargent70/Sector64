//! Edit > Settings… (APP-33): the look, the folders and the update
//! schedule in one window. Each setting also stays where it was (the Output
//! row, Real Drive, Help > Check for Updates, the View menu); this is the
//! one place to find them all. Reset Appearance puts back only the look.

use crate::*;

/// The text sizes offered, as zoom factors. Ctrl+Plus and Ctrl+Minus step
/// through egui's own zoom too; a size set that way shows as a percentage.
pub(crate) const TEXT_SIZES: [(&str, f32); 6] = [
    ("Small", 0.85),
    ("Normal", 1.0),
    ("Large", 1.15),
    ("Larger", 1.3),
    ("Largest", 1.5),
    ("Huge", 2.0),
];

/// The text size, and the zoom last given to egui: when egui's differs,
/// the keyboard changed it, and the setting follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TextSize {
    pub(crate) size: f32,
    applied: f32,
}

impl Default for TextSize {
    fn default() -> Self {
        TextSize {
            size: 1.0,
            applied: 1.0,
        }
    }
}

impl TextSize {
    /// A saved size, kept to the range the menu offers. It's given to egui
    /// on the first frame, over the zoom egui keeps in its own memory (the
    /// two only differ if the file was changed by hand). Without a saved
    /// size, egui's zoom is taken, as a size set before Settings existed.
    pub(crate) fn from_saved(size: f32) -> TextSize {
        let size = if size.is_finite() {
            size.clamp(0.5, 3.0)
        } else {
            1.0
        };
        TextSize { size, applied: 0.0 }
    }

    /// The size's name, or its percentage when the keyboard set another.
    pub(crate) fn label(self) -> String {
        TEXT_SIZES
            .iter()
            .find(|(_, z)| (z - self.size).abs() < 0.01)
            .map_or_else(
                || format!("{:.0}%", self.size * 100.0),
                |(name, z)| format!("{name} ({:.0}%)", z * 100.0),
            )
    }

    /// Give egui a size chosen here, or take one the keyboard set.
    pub(crate) fn sync(&mut self, ctx: &egui::Context) {
        if (self.size - self.applied).abs() > 0.001 {
            ctx.set_zoom_factor(self.size);
            self.applied = self.size;
        } else {
            let z = ctx.zoom_factor();
            if (z - self.applied).abs() > 0.001 {
                self.size = z;
                self.applied = z;
            }
        }
    }
}

impl PreviewMode {
    pub(crate) const ALL: [PreviewMode; 8] = [
        PreviewMode::Hex,
        PreviewMode::Text,
        PreviewMode::Basic,
        PreviewMode::Gfx,
        PreviewMode::Dis,
        PreviewMode::Pic,
        PreviewMode::Sid,
        PreviewMode::Crt,
    ];

    /// The name the preview pane's toggle shows, and the settings keep.
    pub(crate) fn name(self) -> &'static str {
        match self {
            PreviewMode::Hex => "HEX",
            PreviewMode::Text => "TEXT",
            PreviewMode::Basic => "BASIC",
            PreviewMode::Gfx => "GFX",
            PreviewMode::Dis => "DIS",
            PreviewMode::Pic => "PIC",
            PreviewMode::Sid => "SID",
            PreviewMode::Crt => "CRT",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<PreviewMode> {
        PreviewMode::ALL.into_iter().find(|m| m.name() == name)
    }
}

impl App {
    /// Put the look back as a new install has it: normal text, the
    /// toolbar, one pane, no preview (HEX when it's turned on). Folders, the update schedule,
    /// recent files and the BASIC editor's program stay as they are.
    pub(crate) fn reset_appearance(&mut self) {
        self.text_size.size = 1.0;
        self.show_preview = false;
        self.preview_mode = PreviewMode::Hex;
        self.dual = false;
        self.hide_toolbar = false;
        self.builtin_font = false;
        self.regular_font = false;
        self.theme = Theme::C64;
        self.palette = None;
        self.status = "Appearance reset: C64 blue, normal text, the C64 font, the toolbar, one \
                       pane, no preview"
            .into();
    }

    /// The Settings window, while it's open.
    pub(crate) fn settings_window(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if !self.windows.is_open(Win::Settings) {
            return;
        }
        let mut open = true;
        let screen = ctx.screen_rect();
        let mut pick: Option<&'static str> = None;
        egui::Window::new(egui::RichText::new("SETTINGS").color(c64::accent()).strong())
            .collapsible(false)
            .resizable(false)
            .max_height(screen.height() - 60.0)
            .max_width(screen.width() - 16.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                let width = 560.0f32.min(screen.width() - 90.0);
                ui.set_min_width(width);
                ui.set_max_width(width);
                // Tall enough for everything when the screen is; it
                // scrolls on a short one, with Close always in view (and
                // sideways in a window too narrow for the folder rows).
                egui::ScrollArea::both()
                    .min_scrolled_height(screen.height() - 180.0)
                    .max_height(screen.height() - 180.0)
                    .show(ui, |ui| {
                        self.settings_ui(ui, &mut pick, acts);
                    });
                ui.add_space(4.0);
                ui.separator();
                // Both always in view, however far the settings scroll.
                ui.horizontal(|ui| {
                    if ui.button("Close").clicked() {
                        open = false;
                    }
                    if ui
                        .button("Reset Appearance")
                        .on_hover_text(
                            "C64 blue, normal text, the C64 font, the toolbar, one pane, no preview; folders and \
                             the update schedule stay as they are",
                        )
                        .clicked()
                    {
                        self.reset_appearance();
                    }
                });
            });
        // Folder dialogs after the window, so it isn't borrowed meanwhile.
        match pick {
            Some("output") => acts.push(Act::PickOutDir),
            Some("vice") => {
                let dlg =
                    rfd::FileDialog::new().set_title("Choose the folder that holds VICE (x64sc)");
                self.ask(Pick::Folder, dlg, |app, d| {
                    app.vice_dir = d.display().to_string();
                });
            }
            Some("palette") => {
                let mut dlg = open_dialog("VICE palettes", &["vpl"])
                    .set_title("Choose a VICE palette file (.vpl)");
                if let Some(dir) = palette::vice_folder(&self.vice_dir) {
                    dlg = dlg.set_directory(dir);
                }
                self.ask(Pick::File, dlg, |app, path| {
                    app.status = match palette::Palette::load(&path) {
                        Ok(p) => {
                            let s = format!("Pictures are drawn in the colours of {}", p.name);
                            app.palette = Some(p);
                            s
                        }
                        Err(e) => format!("Can't use {}: {e}", path.display()),
                    };
                });
            }
            Some("opencbm") => self.ask_opencbm_dir(),
            _ => {}
        }
        if !open {
            self.windows.set(Win::Settings, false);
        }
    }

    fn settings_ui(
        &mut self,
        ui: &mut egui::Ui,
        pick: &mut Option<&'static str>,
        acts: &mut Vec<Act>,
    ) {
        let heading = |ui: &mut egui::Ui, text: &str| {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(text).color(c64::accent()).strong());
            ui.separator();
        };
        let hint = |ui: &mut egui::Ui, text: &str| {
            ui.add(egui::Label::new(egui::RichText::new(text).color(c64::text_dim())).wrap());
        };
        // A folder row's field takes what its buttons leave, so the row
        // fits at any text size (a fixed width pushed the window past the
        // screen at 150% in a small window).
        let field_w = |ui: &egui::Ui, buttons: &[&str]| {
            let pad = ui.spacing().button_padding.x * 2.0 + ui.spacing().item_spacing.x;
            let used: f32 = buttons
                .iter()
                .map(|b| {
                    egui::WidgetText::from(*b)
                        .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button)
                        .size()
                        .x
                        + pad
                })
                .sum();
            // The field's own margins (4 each side) come on top of its width.
            (ui.available_width() - used - 12.0).max(40.0)
        };

        heading(ui, "APPEARANCE");
        // Rows that wrap rather than a grid: at a large text size in a
        // small window, a control moves to the next line instead of
        // pushing the window off the screen.
        ui.horizontal_wrapped(|ui| {
            ui.label("Text size");
            egui::ComboBox::from_id_salt("settings_text_size")
                .selected_text(self.text_size.label())
                .show_ui(ui, |ui| {
                    for (name, z) in TEXT_SIZES {
                        let label = format!("{name} ({:.0}%)", z * 100.0);
                        let on = (self.text_size.size - z).abs() < 0.01;
                        if ui.selectable_label(on, label).clicked() {
                            self.text_size.size = z;
                        }
                    }
                });
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Colours");
            egui::ComboBox::from_id_salt("settings_theme")
                .selected_text(self.theme.name())
                .show_ui(ui, |ui| {
                    for t in Theme::ALL {
                        ui.selectable_value(&mut self.theme, t, t.name())
                            .on_hover_text(t.about());
                    }
                });
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Pictures");
            let name = self
                .palette
                .as_ref()
                .map_or("Built-in colours", |p| &p.name);
            ui.add(egui::Label::new(egui::RichText::new(name).color(c64::bright())).wrap());
            if ui
                .button("VICE Palette…")
                .on_hover_text(
                    "draw pictures and C64 screens in the colours of one of VICE's \
                     palette files (.vpl)",
                )
                .clicked()
            {
                *pick = Some("palette");
            }
            if self.palette.is_some()
                && ui
                    .button("Built-in")
                    .on_hover_text("go back to the built-in colours")
                    .clicked()
            {
                self.palette = None;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Interface font");
            for (regular, name, tip) in [
                (false, "C64", "everything in the C64 font"),
                (
                    true,
                    "Regular",
                    "menus, buttons, windows and messages in an ordinary font",
                ),
            ] {
                ui.selectable_value(&mut self.regular_font, regular, name)
                    .on_hover_text(tip);
            }
        });
        if self.regular_font {
            hint(
                ui,
                "The directory, the previews and the editors stay in the C64 font.",
            );
        }
        ui.horizontal_wrapped(|ui| {
            // The preview and Dual Panes take turns, as in View.
            let mut on = self.show_preview;
            if ui.checkbox(&mut on, "Show the preview pane").changed() {
                self.toggle_preview();
            }
            egui::ComboBox::from_id_salt("settings_preview_mode")
                .selected_text(self.preview_mode.name())
                .show_ui(ui, |ui| {
                    for m in PreviewMode::ALL {
                        ui.selectable_value(&mut self.preview_mode, m, m.name());
                    }
                });
        });
        let mut on = self.dual;
        if ui.checkbox(&mut on, "Two disks side by side").changed() {
            self.toggle_dual();
        }
        let mut shown = !self.hide_toolbar;
        if ui.checkbox(&mut shown, "Show the toolbar").changed() {
            self.hide_toolbar = !shown;
        }
        ui.checkbox(&mut self.builtin_font, "Use the built-in C64 font")
            .on_hover_text(
                "Sector64's own font, from Viznut's public-domain Unscii; \
                 without this, C64 Pro Mono is used when it's installed",
            );
        hint(
            ui,
            if self.font_builtin {
                "The C64 font: the built-in one."
            } else {
                "The C64 font: C64 Pro Mono, which is installed."
            },
        );
        hint(
            ui,
            &format!(
                "{} and {} change the text size too. All of these are kept \
                 for next time.",
                key_name("Ctrl++"),
                key_name("Ctrl+-")
            ),
        );

        heading(ui, "WINDOWS");
        let mut one = !self.separate_windows;
        if ui
            .checkbox(&mut one, "Open files in the Sector64 that's running")
            .on_hover_text(
                "a disk image you double-click in your file manager opens as a \
                 tab here; off, it gets a Sector64 window of its own",
            )
            .changed()
        {
            self.separate_windows = !one;
            self.one_copy.set(one);
        }

        heading(ui, "FOLDERS");
        egui::Grid::new("settings_folders")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label("Output");
                ui.horizontal(|ui| {
                    let w = field_w(ui, &["Choose…", "Open"]);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.out_dir)
                            .hint_text("folder to extract into")
                            .desired_width(w),
                    );
                    if ui.button("Choose…").clicked() {
                        *pick = Some("output");
                    }
                    let exists = Path::new(&self.out_dir).is_dir();
                    if ui
                        .add_enabled(exists, egui::Button::new("Open"))
                        .on_hover_text("show the folder in your file manager")
                        .on_disabled_hover_text("choose a folder that exists first")
                        .clicked()
                    {
                        update::open_url(&self.out_dir);
                    }
                });
                ui.end_row();
                ui.label("VICE");
                ui.horizontal(|ui| {
                    let w = field_w(ui, &["Choose…", "Clear"]);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.vice_dir)
                            .hint_text("found on the PATH")
                            .desired_width(w),
                    );
                    if ui.button("Choose…").clicked() {
                        *pick = Some("vice");
                    }
                    if ui
                        .add_enabled(!self.vice_dir.is_empty(), egui::Button::new("Clear"))
                        .on_hover_text("look for VICE on the PATH again")
                        .clicked()
                    {
                        self.vice_dir.clear();
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut self.vice_each_new, "A new VICE for each run")
                    .on_hover_text("off, a program runs in the VICE that's already open");
                ui.end_row();
                ui.label("OpenCBM");
                ui.horizontal(|ui| {
                    let w = field_w(ui, &["Choose…", "Clear"]);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.drive.dir)
                            .hint_text("found on the PATH")
                            .desired_width(w),
                    );
                    if ui.button("Choose…").clicked() {
                        *pick = Some("opencbm");
                    }
                    if ui
                        .add_enabled(!self.drive.dir.is_empty(), egui::Button::new("Clear"))
                        .on_hover_text("look for OpenCBM on the PATH again")
                        .clicked()
                    {
                        self.drive.dir.clear();
                    }
                });
                ui.end_row();
            });
        hint(
            ui,
            "Extracted files go to Output. VICE is for Tools > Run in VICE, \
             OpenCBM for Tools > Real Drive: leave them empty to use the PATH.",
        );

        heading(ui, "UPDATES");
        ui.horizontal_wrapped(|ui| {
            ui.label("Check by itself:");
            let u = &mut self.updates;
            egui::ComboBox::from_id_salt("settings_update_cadence")
                .selected_text(u.cadence.label())
                .show_ui(ui, |ui| {
                    for c in update::Cadence::ALL {
                        if ui.selectable_value(&mut u.cadence, c, c.label()).changed() {
                            u.asked = true;
                        }
                    }
                });
            if ui.button("Check Now").clicked() {
                acts.push(Act::CheckForUpdates);
            }
        });
        hint(
            ui,
            "It asks GitHub (or itch.io, if the itch app installed Sector64) \
             for the newest version number; nothing about you or your files \
             is sent.",
        );
    }
}
