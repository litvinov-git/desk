//! The operations on files, once asked for and confirmed.

use super::*;

impl Session {
    pub(super) fn confirm_removal(&self, targets: Vec<PathBuf>) -> Confirm {
        let line = |path: &PathBuf| {
            let meta = fs::symlink_metadata(path);
            let mut line = match path.strip_prefix(&self.dir) {
                Ok(inside) => printable(inside.as_os_str()),
                Err(_) => printable(path.as_os_str()),
            };
            if meta.as_ref().is_ok_and(|m| m.is_dir()) {
                line.push_str("/  and everything in it");
            } else if meta.is_ok_and(|m| m.is_symlink()) {
                line.push_str("  (the link, not what it leads to)");
            }
            if self.dir.starts_with(path) {
                line.push_str(" (you are inside it)");
            }
            line
        };
        Confirm {
            question: format!("Delete {} for good?", plural(targets.len(), "entry")),
            lines: targets.iter().map(line).collect(),
            op: Op::Remove(targets),
        }
    }

    // --- the operations

    /// Carry out an operation. What fails is told and left marked; the rest is done.
    pub fn perform(&mut self, op: Op, cancel: ops::Cancel) -> Effect {
        let mut done: Vec<PathBuf> = Vec::new();
        let mut made: Option<PathBuf> = None;
        let mut failed: Vec<String> = Vec::new();
        let mut then = Effect::Line { cursor: 0 };
        let mut record = |path: &Path, result: std::io::Result<()>| match result {
            Ok(()) => {
                done.push(path.to_path_buf());
                true
            }
            Err(e) => {
                failed.push(format!("{}: {e}", name_of(path)));
                false
            }
        };
        let (verb, gone) = match &op {
            Op::Copy { pairs, make } | Op::Move { pairs, make } => {
                let moving = matches!(op, Op::Move { .. });
                let ready = make.as_ref().map_or(Ok(()), |dir| ops::create_dir(dir));
                for (from, to) in pairs {
                    let result = match &ready {
                        Err(e) => Err(std::io::Error::new(e.kind(), e.to_string())),
                        Ok(()) if moving => ops::move_to(from, to, cancel),
                        Ok(()) => ops::copy(from, to, cancel),
                    };
                    if record(from, result) && made.is_none() {
                        made = Some(to.clone());
                    }
                }
                (if moving { "moved" } else { "copied" }, moving)
            }
            Op::Trash(paths) => {
                for path in paths {
                    record(path, ops::trash(path, self.home.as_deref()));
                }
                ("trashed", true)
            }
            Op::Remove(paths) => {
                for path in paths {
                    let result = if cancel() {
                        Err(std::io::Error::other("cancelled"))
                    } else {
                        ops::remove(path, self.home.as_deref())
                    };
                    record(path, result);
                }
                ("deleted", true)
            }
            Op::Rename { path, name } => {
                match ops::rename(path, name) {
                    Ok(to) => {
                        if let Some(mark) = self.marks.iter_mut().find(|m| *m == path) {
                            *mark = to.clone();
                        }
                        done.push(path.clone());
                        made = Some(to);
                    }
                    Err(e) => failed.push(format!("{}: {e}", name_of(path))),
                }
                ("renamed", false)
            }
            Op::Create { path, edit } => {
                if record(path, ops::create_file(path)) {
                    made = Some(path.clone());
                    let editor = match self.config.verbs.find("edit") {
                        Found::Verb(Verb { action: Action::External(external), .. }) if *edit => Some(external.clone()),
                        _ => None,
                    };
                    if let Some(editor) = editor
                        && let Ok(programs) = self.programs(&editor, &[], &[], std::slice::from_ref(path))
                    {
                        then = Effect::Run(programs);
                    }
                }
                ("made", false)
            }
            Op::Mkdir(path) => {
                if record(path, ops::create_dir(path)) {
                    made = Some(path.clone());
                }
                ("made", false)
            }
        };
        if !matches!(op, Op::Rename { .. } | Op::Create { .. } | Op::Mkdir(_)) {
            self.marks.retain(|m| !done.iter().any(|d| if gone { m.starts_with(d) } else { m == d }));
        }
        if done.is_empty() {
            // Nothing happened: the line stays, to be put right.
            then = Effect::None;
        } else {
            self.set_line("");
        }
        self.refresh();
        if let Some(path) = made {
            // What was made deeper down is shown by the directory that leads to it.
            let near = path.ancestors().find(|p| p.parent() == Some(self.dir.as_path()));
            self.highlight(near.unwrap_or(&path));
        }
        match failed.as_slice() {
            [] => self.info(match done.as_slice() {
                [one] => format!("{verb} {}", name_of(one)),
                many => format!("{verb} {}", plural(many.len(), "entry")),
            }),
            [only] if done.is_empty() => self.status = Status::Error(only.clone()),
            [first, ..] => {
                self.status = Status::Error(format!("{} {verb}, {} failed: {first}", done.len(), failed.len()));
            }
        }
        then
    }

    // --- the line under the list

    pub(super) fn names(paths: &[PathBuf]) -> String {
        let mut names: Vec<String> = paths.iter().take(8).map(|p| name_of(p)).collect();
        if paths.len() > names.len() {
            names.push("…".into());
        }
        names.join(", ")
    }
}
