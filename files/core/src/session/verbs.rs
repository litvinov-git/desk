//! What the line asks for: its targets, and the verbs on them.

use super::*;

impl Session {
    /// The paths named by the labels on the line, in list order; `None` if there is no selection on it.
    pub(super) fn labelled(&self, parsed: &Line) -> Result<Option<Vec<PathBuf>>, String> {
        let Some(tokens) = &parsed.labels else { return Ok(None) };
        if tokens.is_empty() {
            return Err("no labels after `/`".into());
        }
        match self.named(parsed) {
            (_, Some(e)) => Err(e.to_string()),
            (named, None) => Ok(Some(named.iter().map(|&i| self.entries[i].path.clone()).collect())),
        }
    }

    /// What a verb that works on entries takes.
    pub(super) fn targets(&self, parsed: &Line) -> Result<Vec<PathBuf>, String> {
        let labelled = self.labelled(parsed)?;
        if labelled.is_none() && self.marks.is_empty() {
            return Ok(self.highlighted().map(|e| e.path.clone()).into_iter().collect());
        }
        let mut lit: BTreeSet<PathBuf> = self.marks.iter().cloned().collect();
        lit.extend(labelled.into_iter().flatten());
        // Those in the list in its order, then the others as marked.
        let mut targets: Vec<PathBuf> =
            self.entries.iter().filter(|e| lit.remove(&e.path)).map(|e| e.path.clone()).collect();
        targets.extend(self.marks.iter().filter(|m| lit.contains(*m)).cloned());
        Ok(targets)
    }

    /// What marking and going take: the labels, else the highlight; marks do not count.
    pub(super) fn pointed(&self, parsed: &Line) -> Result<Vec<PathBuf>, String> {
        Ok(match self.labelled(parsed)? {
            Some(paths) => paths,
            None => self.highlighted().map(|e| e.path.clone()).into_iter().collect(),
        })
    }

    /// Enter.
    pub fn submit(&mut self) -> Effect {
        let parsed = line::parse(&self.line);
        match &parsed.verb {
            Some(invocation) if !invocation.name.is_empty() => {
                let verb = match self.config.verbs.find(&invocation.name) {
                    Found::Verb(verb) => verb.clone(),
                    Found::Several(names) => {
                        let message = format!("which one: {}?", names.join(", "));
                        return self.error(message);
                    }
                    Found::None => {
                        let message = format!("no verb `{}`", invocation.name);
                        return self.error(message);
                    }
                };
                let args = invocation.args.clone().unwrap_or_default();
                self.invoke(&verb, &args, &parsed)
            }
            _ if parsed.labels.is_some() => match self.labelled(&parsed) {
                Ok(paths) => {
                    for path in paths.into_iter().flatten() {
                        self.mark(path);
                    }
                    self.done()
                }
                Err(e) => self.error(e),
            },
            Some(_) => Effect::None,
            None => self.activate(),
        }
    }

    /// A verb's key. One that needs typing, or waits for Enter, is written on the line instead.
    pub fn press(&mut self, verb: &Verb) -> Effect {
        let parsed = line::parse(&self.line);
        let needs = !verb.args().is_empty();
        if !needs && verb.auto_exec {
            return self.invoke(verb, "", &parsed);
        }
        let starts = line::starts(&self.line);
        let head = self.line[..starts.verb.unwrap_or(self.line.len())].trim_end().to_owned();
        let target = self.targets(&parsed).ok().filter(|t| t.len() == 1).and_then(|mut t| t.pop());
        let default = verb.default_flag().zip(target.as_deref()).and_then(|(flag, path)| {
            let values = Values { root: &self.dir, args: &[], shell: false };
            template::expand(&[format!("{{{flag}}}")], &[path], &values).ok()?.pop()?.into_string().ok()
        });
        let default = default.unwrap_or_default();
        let mut text = format!("{head}{}:{}", if head.is_empty() { "" } else { " " }, verb.name);
        if needs {
            text.push(' ');
        }
        let start = text.chars().count();
        text.push_str(&default);
        // In a name to be changed, the cursor goes before the extension.
        let stem = Path::new(&default).file_stem().and_then(|s| s.to_str()).unwrap_or(&default);
        let cursor = start + stem.chars().count();
        self.set_line(&text);
        Effect::Line { cursor }
    }

    pub(super) fn check_kind(verb: &Verb, targets: &[PathBuf]) -> Result<(), String> {
        let wrong = targets.iter().find(|t| match verb.apply_to {
            ApplyTo::Any => false,
            ApplyTo::File => t.is_dir(),
            ApplyTo::Directory => !t.is_dir(),
        });
        match wrong {
            Some(path) => Err(format!("{} is not for {}", verb.name, name_of(path))),
            None => Ok(()),
        }
    }

    pub(super) fn invoke(&mut self, verb: &Verb, args: &str, parsed: &Line) -> Effect {
        match self.try_invoke(verb, args, parsed) {
            Ok(effect) => effect,
            Err(e) => self.error(e),
        }
    }

    pub(super) fn try_invoke(&mut self, verb: &Verb, args: &str, parsed: &Line) -> Result<Effect, String> {
        let values = verb.parse_args(args)?;
        let builtin = match &verb.action {
            Action::External(external) => return self.external(verb, external, &values, parsed),
            Action::Builtin(builtin) => *builtin,
        };
        let first = |values: &[(String, String)]| values.first().map(|v| v.1.clone()).unwrap_or_default();
        let none = |parsed: &Line| match parsed.labels {
            Some(_) => Err(format!("{} takes no selection", verb.name)),
            None => Ok(()),
        };
        let some = |targets: Vec<PathBuf>| {
            if targets.is_empty() { Err("nothing is selected".to_owned()) } else { Ok(targets) }
        };
        let one = |targets: Vec<PathBuf>| match targets.len() {
            1 => Ok(targets[0].clone()),
            0 => Err("nothing is selected".to_owned()),
            n => Err(format!("{} takes one entry, not {n}", verb.name)),
        };
        use Builtin::*;
        Ok(match builtin {
            Open => {
                let targets = some(self.targets(parsed)?)?;
                Self::check_kind(verb, &targets)?;
                let effect = self.open(targets);
                if matches!(effect, Effect::Open(_)) {
                    self.set_line("");
                }
                effect
            }
            Focus => {
                let typed = first(&values);
                let path = if typed.is_empty() {
                    one(self.pointed(parsed)?)?
                } else {
                    normalize(&template::typed_path(&typed, &self.dir))
                };
                let meta = fs::metadata(&path).map_err(|e| format!("{}: {e}", printable(path.as_os_str())))?;
                if meta.is_dir() {
                    self.go(path, None)
                } else {
                    let parent = path.parent().ok_or("no directory")?.to_path_buf();
                    self.go(parent, Some(&path))
                }
            }
            Cd => {
                let typed = first(&values);
                let path = if !typed.is_empty() {
                    normalize(&template::typed_path(&typed, &self.dir))
                } else if parsed.labels.is_some() {
                    one(self.pointed(parsed)?)?
                } else {
                    self.dir.clone()
                };
                let dir = if path.is_dir() { path } else { path.parent().ok_or("no directory")?.to_path_buf() };
                if !dir.is_dir() {
                    return Err(format!("{} is not a directory", printable(dir.as_os_str())));
                }
                self.cd(dir)
            }
            Parent => {
                none(parsed)?;
                self.set_line("");
                self.parent()
            }
            Back => {
                none(parsed)?;
                self.set_line("");
                if self.showing_marks {
                    self.close_marks();
                    Effect::Line { cursor: 0 }
                } else {
                    self.back()
                }
            }
            Quit => Effect::Quit(Exit::default()),
            Help => {
                self.set_line("");
                Effect::Help
            }
            Create | Touch | Mkdir => {
                none(parsed)?;
                let path = template::typed_path(&first(&values), &self.dir);
                if exists(&path) {
                    return Err(format!("{} exists already", printable(path.as_os_str())));
                }
                if builtin != Mkdir && first(&values).ends_with('/') {
                    return Err("a file's name does not end with `/` (`mkdir` makes directories)".into());
                }
                Effect::Work(match builtin {
                    Mkdir => Op::Mkdir(path),
                    _ => Op::Create { path, edit: builtin == Create },
                })
            }
            Rename => {
                let path = one(self.targets(parsed)?)?;
                Self::check_kind(verb, std::slice::from_ref(&path))?;
                Effect::Work(Op::Rename { path, name: first(&values) })
            }
            Move | Copy => {
                let mut targets = some(self.targets(parsed)?)?;
                Self::check_kind(verb, &targets)?;
                if builtin == Move {
                    targets = outermost(targets);
                }
                let (pairs, make) = destinations(targets, &first(&values), &self.dir)?;
                Effect::Work(if builtin == Move { Op::Move { pairs, make } } else { Op::Copy { pairs, make } })
            }
            Trash => {
                let targets = outermost(some(self.targets(parsed)?)?);
                Self::check_kind(verb, &targets)?;
                Effect::Work(Op::Trash(targets))
            }
            Remove => {
                let targets = outermost(some(self.targets(parsed)?)?);
                Self::check_kind(verb, &targets)?;
                Effect::Confirm(self.confirm_removal(targets))
            }
            Mark | Unmark => {
                let paths = some(self.pointed(parsed)?)?;
                for path in paths {
                    if builtin == Mark {
                        self.mark(path);
                    } else {
                        self.marks.retain(|m| *m != path);
                    }
                }
                if self.showing_marks {
                    self.set_line("");
                    self.refresh();
                }
                self.done()
            }
            ToggleMark => {
                let paths = some(self.pointed(parsed)?)?;
                self.toggle(&paths);
                if parsed.labels.is_some() {
                    self.done()
                } else {
                    self.move_by(1);
                    Effect::None
                }
            }
            MarkAll => {
                let shown: Vec<PathBuf> = self.shown().map(|(_, e)| e.path.clone()).collect();
                for path in shown {
                    self.mark(path);
                }
                self.done()
            }
            Clear => {
                self.marks.clear();
                if self.showing_marks {
                    self.close_marks();
                }
                self.done()
            }
            Marks => {
                none(parsed)?;
                if !self.showing_marks && self.marks.is_empty() {
                    return Err("nothing is marked".into());
                }
                self.showing_marks = !self.showing_marks;
                self.set_line("");
                self.refresh();
                Effect::Line { cursor: 0 }
            }
            SortName | SortDate | SortSize | SortType | Invert => {
                none(parsed)?;
                let key = match builtin {
                    SortName => SortKey::Name,
                    SortDate => SortKey::Date,
                    SortSize => SortKey::Size,
                    SortType => SortKey::Type,
                    _ => self.sort.key,
                };
                self.sort = Sort { key, inverted: builtin == Invert && !self.sort.inverted };
                let effect = self.done();
                self.refresh();
                effect
            }
            Refresh => {
                let effect = self.done();
                self.refresh();
                effect
            }
            PrintPath => {
                let mut print = Vec::new();
                for path in some(self.targets(parsed)?)? {
                    print.extend_from_slice(path.as_os_str().as_bytes());
                    print.push(b'\n');
                }
                Effect::Quit(Exit { print, ..Exit::default() })
            }
        })
    }

    /// The programs of an external verb for these entries.
    pub(super) fn programs(
        &self,
        external: &External,
        args: &[String],
        values: &[(String, String)],
        targets: &[PathBuf],
    ) -> Result<Vec<Program>, String> {
        let each = targets.len() > 1 && template::per_entry(&external.command, args);
        let runs: Vec<Vec<&Path>> = if each {
            targets.iter().map(|t| vec![t.as_path()]).collect()
        } else {
            vec![targets.iter().map(PathBuf::as_path).collect()]
        };
        let filling = Values { root: &self.dir, args: values, shell: external.parent_shell };
        runs.iter()
            .map(|entries| {
                let argv = template::expand(&external.command, entries, &filling)?;
                let argv = if external.parent_shell {
                    argv
                } else {
                    template::resolve_variables(argv, |name| std::env::var(name).ok())
                };
                let dir = match &external.working_dir {
                    Some(pattern) => {
                        let plain = Values { shell: false, ..filling };
                        let filled = template::expand(std::slice::from_ref(pattern), entries, &plain)?;
                        template::typed_path("", &self.dir).join(filled.first().ok_or("no working directory")?)
                    }
                    None => self.dir.clone(),
                };
                Ok(Program { argv, dir })
            })
            .collect()
    }

    pub(super) fn external(
        &mut self,
        verb: &Verb,
        external: &External,
        values: &[(String, String)],
        parsed: &Line,
    ) -> Result<Effect, String> {
        let targets = self.targets(parsed)?;
        Self::check_kind(verb, &targets)?;
        if external.parent_shell && !self.outcmd {
            return Err(format!("{} needs the `fm` shell function", verb.name));
        }
        let mut programs = self.programs(external, &verb.args(), values, &targets)?;
        if external.parent_shell {
            let mut shell = Vec::new();
            for program in &programs {
                shell.extend_from_slice(program.argv.first().map(|a| a.as_bytes()).unwrap_or_default());
                shell.push(b'\n');
            }
            return Ok(Effect::Quit(Exit { shell, ..Exit::default() }));
        }
        programs.retain(|p| !p.argv.is_empty());
        self.set_line("");
        Ok(if external.leave { Effect::Quit(Exit { run: programs, ..Exit::default() }) } else { Effect::Run(programs) })
    }
}
