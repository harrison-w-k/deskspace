//! Undo and redo for where the widgets are, how big, how aligned and which are on. Kept while this window is open.
use crate::Settings;
use deskspace_core::config::Layout;
use eframe::egui::{self, Key, Modifiers};

/// How many changes Undo goes back.
const STEPS: usize = 50;

impl Settings {
    /// Remembers the layout from before each change. Only once the pointer is let go, so a drag is one step.
    pub fn track_layout(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let now = self.config.layout();
        let before = std::mem::replace(&mut self.settled, now.clone());
        if before != now {
            self.undo.push(before);
            if self.undo.len() > STEPS {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    /// Goes back one change. The caller saves it, if it did anything.
    pub fn undo_step(&mut self) -> bool {
        let Some(before) = self.undo.pop() else { return false };
        self.redo.push(self.config.layout());
        self.apply_layout(before);
        true
    }

    pub fn redo_step(&mut self) -> bool {
        let Some(after) = self.redo.pop() else { return false };
        self.undo.push(self.config.layout());
        self.apply_layout(after);
        true
    }

    fn apply_layout(&mut self, layout: Layout) {
        self.config.set_layout(&layout);
        self.settled = self.config.layout();
    }

    /// Ctrl+Z and Ctrl+Y (or Ctrl+Shift+Z), unless a text box has the keyboard: it keeps its own undo.
    pub fn undo_keys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let (redo, undo) = ctx.input_mut(|i| {
            let redo = i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Z) || i.consume_key(Modifiers::CTRL, Key::Y);
            (redo, i.consume_key(Modifiers::CTRL, Key::Z))
        });
        if (redo && self.redo_step()) || (!redo && undo && self.undo_step()) {
            self.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskspace_core::{Config, WidgetKind};

    #[test]
    fn a_change_can_be_undone_and_redone() {
        let mut s = Settings::new(&egui::Context::default(), Config::default(), [86, 204, 164]);
        let first = s.config.widgets.len();
        s.config.widgets.remove(&WidgetKind::Clock);
        s.track_layout(&egui::Context::default());
        assert_eq!(s.undo.len(), 1);
        assert!(s.undo_step());
        assert_eq!(s.config.widgets.len(), first);
        assert!(s.config.widgets.contains_key(&WidgetKind::Clock) && s.redo.len() == 1);
        assert!(s.redo_step());
        assert!(!s.config.widgets.contains_key(&WidgetKind::Clock) && s.undo.len() == 1);
        // A new change after an undo ends the redo steps.
        assert!(s.undo_step());
        s.config.sizes.insert(WidgetKind::Note, 1.5);
        s.track_layout(&egui::Context::default());
        assert!(s.redo.is_empty());
    }
}
