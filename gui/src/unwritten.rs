//! Changes typed in the Sector Editor and the Hex Editor that haven't been
//! written to their disk (APP-63): quitting asks about them, and Save first
//! writes them before it saves.

use crate::actions::source_of;
use crate::tabs::Slot;
use crate::*;

impl App {
    /// The pane an editor was opened from, if it still shows the same disk
    /// and partition.
    fn slot_of(&self, source: &str) -> Option<Slot> {
        let right = self.focus_right;
        let is = |pane: &Pane, right| source_of(pane, right) == source;
        let tab = |tabs: &Tabs, right| tabs.others.iter().position(|p| is(p, right));
        if is(&self.pane, right) {
            return Some(Slot::Here);
        }
        if is(&self.back, !right) {
            return Some(Slot::Back);
        }
        tab(&self.tabs, right)
            .map(Slot::Tab)
            .or_else(|| tab(&self.back_tabs, !right).map(Slot::BackTab))
    }

    /// The pane whose disk the Sector Editor has unwritten changes for.
    /// Changes for a disk that's been closed have nowhere to go.
    fn sector_unwritten(&self) -> Option<Slot> {
        let source = &self.sector.source;
        self.sector.modified().then(|| self.slot_of(source))?
    }

    /// The same for the Hex Editor, whose file has to be there still.
    fn hex_unwritten(&self) -> Option<Slot> {
        let h = self.hex.as_ref().filter(|h| h.modified())?;
        let slot = self.slot_of(&h.source)?;
        let node = self.slot_ref(slot)?.nodes.get(h.index)?;
        (node.name == h.name).then_some(slot)
    }

    /// What quitting would lose from the two editors, a sentence each.
    pub(crate) fn unwritten(&self) -> Vec<String> {
        let mut v = Vec::new();
        if self.sector_unwritten().is_some() {
            let (t, s) = (self.sector.track, self.sector.sector);
            v.push(format!(
                "The Sector Editor's changes to track {t}, sector {s} haven't been written."
            ));
        }
        if let (Some(_), Some(h)) = (self.hex_unwritten(), &self.hex) {
            v.push(format!(
                "The Hex Editor's changes to \"{}\" haven't been written.",
                h.name
            ));
        }
        v
    }

    /// Write both editors' changes to their disks, as their Write buttons
    /// do. False if one couldn't be, and the status line says why.
    pub(crate) fn write_unwritten(&mut self) -> bool {
        if let Some(slot) = self.sector_unwritten() {
            self.with_slot(slot, App::sector_write);
            if self.sector.modified() {
                return false;
            }
        }
        if let Some(slot) = self.hex_unwritten() {
            // The Sector Editor may just have changed this very file.
            let (i, name) = self
                .hex
                .as_ref()
                .map(|h| (h.index, h.name.clone()))
                .unwrap_or_default();
            let now = self.slot_ref(slot).and_then(|p| p.nodes.get(i));
            let was = self.hex.as_ref().map(|h| &h.original);
            if now.and_then(|n| n.data.as_ref().ok()) != was {
                self.status = format!(
                    "\"{name}\" has changed since the Hex Editor opened it: \
                     write or revert its changes there first"
                );
                return false;
            }
            self.with_slot(slot, |app| {
                if let Some(h) = &mut app.hex {
                    h.lost = false;
                }
                app.hex_write();
            });
            if self.hex.as_ref().is_some_and(HexEditor::modified) {
                return false;
            }
        }
        true
    }

    /// Discard was chosen: forget both editors' changes.
    pub(crate) fn drop_unwritten(&mut self) {
        self.sector.revert();
        self.hex = None;
    }
}
