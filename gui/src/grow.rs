//! The window widens when the preview or Dual Panes is turned on and it's
//! too narrow for both sides, and gives the width back when they're turned
//! off (APP-08, the user's choice). It never moves while browsing, and
//! never grows past the screen. A tiling desktop sets the size itself and
//! ignores the request.

use crate::*;

/// Sizes closer than this are the same: desktops round them to pixels.
const SAME: f32 = 2.0;
/// The longest name a disk can hold, so that picking another file or disk
/// later doesn't find the window too narrow.
const DISK_NAME: usize = 16;

/// What sits beside the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Beside {
    Nothing,
    Preview,
    Pane,
}

/// A widening that hasn't been given back.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Grown {
    /// The window's width before it, and the width asked for.
    from: f32,
    to: f32,
    /// How far left the window was moved to stay on the screen, and where
    /// its left edge went.
    moved: Option<(f32, f32)>,
}

#[derive(Debug, Default)]
pub(crate) struct Grow {
    /// What was beside the list last frame; None before the first one.
    last: Option<Beside>,
    grown: Option<Grown>,
}

impl App {
    fn beside(&self) -> Beside {
        if self.dual {
            Beside::Pane
        } else if self.show_preview {
            Beside::Preview
        } else {
            Beside::Nothing
        }
    }

    /// The width that shows the list and what's beside it whole.
    fn whole_width(&self, ctx: &egui::Context, beside: Beside) -> f32 {
        let list = |p: &Pane| {
            let mut cols = Cols::of(&p.nodes);
            cols.name_chars = cols.name_chars.max(DISK_NAME);
            list_width(ctx, cols)
        };
        match beside {
            Beside::Nothing => 0.0,
            Beside::Preview => list(&self.pane) + preview_whole(ctx, self.preview_mode),
            // Two equal columns; each pane has a frame (2) and margin (4)
            // on both sides, and there's a gap between them.
            Beside::Pane => 2.0 * (list(&self.pane).max(list(&self.back)) + 12.0) + 8.0,
        }
    }

    /// At the end of a frame: widen or narrow the window if the preview or
    /// the second pane has just been turned on or off.
    pub(crate) fn fit_window(&mut self, ctx: &egui::Context) {
        let now = self.beside();
        let Some(before) = self.grow.last.replace(now) else {
            return; // as it was left last time
        };
        if before == now {
            return;
        }
        let (width, height, info) = ctx.input(|i| {
            let r = i.screen_rect();
            (r.width(), r.height(), i.viewport().clone())
        });
        let fixed = |state: Option<bool>| state.unwrap_or(false);
        if self.full_screen.on || fixed(info.maximized) || fixed(info.fullscreen) {
            return;
        }
        let resize = |w: f32| {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, height)));
        };
        let place = |x: f32, y: f32| {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(x, y)));
        };
        // Resized by hand since, the window is the user's: nothing to undo.
        let grown = self
            .grow
            .grown
            .take()
            .filter(|g| (g.to - width).abs() <= SAME);

        if now == Beside::Nothing {
            if let Some(g) = grown {
                resize(g.from);
                if let (Some((by, left)), Some(outer)) = (g.moved, info.outer_rect) {
                    if (outer.min.x - left).abs() <= SAME {
                        place(left + by, outer.min.y);
                    }
                }
            }
            return;
        }

        let Some(screen) = info.monitor_size.map(|s| s.x).filter(|w| *w > 1.0) else {
            self.grow.grown = grown;
            return;
        };
        let edges = match (info.outer_rect, info.inner_rect) {
            (Some(o), Some(i)) => (o.width() - i.width()).max(0.0),
            _ => 0.0,
        };
        let to = self.whole_width(ctx, now).ceil().min(screen - edges);
        if to <= width + SAME {
            self.grow.grown = grown;
            return;
        }
        resize(to);
        let mut moved = grown.and_then(|g| g.moved);
        // Where the window is, on a desktop that says: moved left if it
        // would pass the right edge. egui doesn't say where a second screen
        // starts, so only on the first.
        if let Some(outer) = info.outer_rect {
            let right = outer.min.x + to + edges;
            if outer.min.x >= 0.0 && outer.max.x <= screen + SAME && right > screen {
                let left = (screen - to - edges).max(0.0);
                place(left, outer.min.y);
                let by = outer.min.x - left + moved.map_or(0.0, |m| m.0);
                moved = Some((by, left));
            }
        }
        self.grow.grown = Some(Grown {
            from: grown.map_or(width, |g| g.from),
            to,
            moved,
        });
    }

    /// What to keep for next time: the width before and after, so turning
    /// the preview off then still gives it back.
    pub(crate) fn grown_to_keep(&self) -> Option<(f32, f32)> {
        self.grow.grown.map(|g| (g.from, g.to))
    }

    pub(crate) fn restore_grown(&mut self, kept: Option<(f32, f32)>) {
        self.grow.grown = kept
            .filter(|(from, to)| *from >= 100.0 && from < to && to.is_finite())
            .map(|(from, to)| Grown {
                from,
                to,
                moved: None,
            });
    }
}
