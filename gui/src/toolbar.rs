//! The icon row under the menus (APP-34): the six things done most, as
//! C64-style icons with their names and shortcuts on hover. View > Toolbar
//! hides it; each button does just what its menu item does.

use crate::*;

/// Which buttons can do something now (the others are greyed, and say why
/// on hover, as their menu items do).
pub(crate) struct Enabled {
    pub(crate) save: bool,
    pub(crate) extract: bool,
}

impl App {
    pub(crate) fn toolbar_ui(
        &mut self,
        ui: &mut egui::Ui,
        ic: &Icons,
        on: Enabled,
        acts: &mut Vec<Act>,
    ) {
        let button = |tex: &egui::TextureHandle| {
            egui::Button::image(egui::Image::new(egui::load::SizedTexture::new(
                tex.id(),
                egui::vec2(16.0, 16.0),
            )))
            .min_size(egui::vec2(28.0, 24.0))
        };
        let hint = |what: &str, keys: &str| {
            if keys.is_empty() {
                what.to_string()
            } else {
                format!("{what} ({})", key_name(keys))
            }
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui
                .add(button(&ic.folder))
                .on_hover_text(hint("Open a disk image or archive", "Ctrl+O"))
                .clicked()
            {
                acts.push(Act::OpenDialog);
            }
            if ui
                .add_enabled(on.save, button(&ic.floppy))
                .on_hover_text(hint("Save the disk", "Ctrl+S"))
                .on_disabled_hover_text("Save: open a disk image to save it")
                .clicked()
            {
                acts.push(Act::Save);
            }
            if ui
                .add(button(&ic.plus))
                .on_hover_text(hint("New disk image", "Ctrl+N"))
                .clicked()
            {
                acts.push(Act::NewDiskDialog);
            }
            ui.separator();
            if ui
                .add_enabled(on.extract, button(&ic.down))
                .on_hover_text(hint(
                    "Extract the selected file(s) into the Output folder",
                    "Enter",
                ))
                .on_disabled_hover_text("Extract: select a file to extract it")
                .clicked()
            {
                acts.push(Act::ExtractSelected);
            }
            ui.separator();
            if ui
                .add(button(&ic.eye).selected(self.show_preview))
                .on_hover_text(hint("Show or hide the preview pane", "Ctrl+P"))
                .clicked()
            {
                self.toggle_preview();
            }
            if ui
                .add(button(&ic.panes).selected(self.dual))
                .on_hover_text(hint("Two disks side by side", "Ctrl+K"))
                .clicked()
            {
                self.toggle_dual();
            }
        });
        ui.add_space(2.0);
    }
}
