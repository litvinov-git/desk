//! The marked entries.

use super::*;

impl Session {
    pub(super) fn mark(&mut self, path: PathBuf) {
        if !self.marks.contains(&path) {
            self.marks.push(path);
        }
    }

    pub(super) fn toggle(&mut self, paths: &[PathBuf]) {
        let all = paths.iter().all(|p| self.marks.contains(p));
        for path in paths {
            if all {
                self.marks.retain(|m| m != path);
            } else {
                self.mark(path.clone());
            }
        }
    }

    /// Mark or unmark the highlighted entry and go to the next (`down`) or stay.
    pub fn toggle_highlighted(&mut self, down: bool) {
        if let Some(path) = self.highlighted().map(|e| e.path.clone()) {
            self.toggle(&[path]);
            if down {
                self.move_by(1);
            }
        }
    }

    pub(super) fn close_marks(&mut self) {
        self.showing_marks = false;
        self.line.clear();
        self.refresh();
    }
}
