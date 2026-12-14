//! What keys and the pointer do: the line editor, the highlight, the help and the question before deleting.

use std::path::PathBuf;

use files_core::{
    key::{Code, Key},
    session::{Confirm, Effect, Session},
};
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use crate::editor;

/// What is over the list.
#[derive(Debug)]
pub enum Over {
    Nothing,
    /// Scrolled to this line.
    Help(usize),
    Confirm(Confirm),
}

pub struct App {
    pub session: Session,
    /// The cursor on the input line, in characters.
    pub cursor: usize,
    pub over: Over,
    /// The first row of the list on screen, and how many rows it has (set by drawing).
    pub offset: usize,
    pub rows: usize,
    /// The first screen row of the list.
    pub top: u16,
    /// The directory drawn last: a new one starts from its top.
    pub drawn: PathBuf,
}

fn key_of(event: KeyEvent) -> Option<Key> {
    let mut shift = event.modifiers.contains(KeyModifiers::SHIFT);
    let code = match event.code {
        KeyCode::Char(c) => {
            // The character says it already.
            shift = false;
            Code::Char(c.to_ascii_lowercase())
        }
        KeyCode::F(n) => Code::F(n),
        KeyCode::Enter => Code::Enter,
        KeyCode::Esc => Code::Esc,
        KeyCode::Tab => Code::Tab,
        KeyCode::BackTab => {
            shift = true;
            Code::Tab
        }
        KeyCode::Backspace => Code::Backspace,
        KeyCode::Delete => Code::Delete,
        KeyCode::Insert => Code::Insert,
        KeyCode::Home => Code::Home,
        KeyCode::End => Code::End,
        KeyCode::PageUp => Code::PageUp,
        KeyCode::PageDown => Code::PageDown,
        KeyCode::Up => Code::Up,
        KeyCode::Down => Code::Down,
        KeyCode::Left => Code::Left,
        KeyCode::Right => Code::Right,
        _ => return None,
    };
    Some(Key {
        ctrl: event.modifiers.contains(KeyModifiers::CONTROL),
        alt: event.modifiers.contains(KeyModifiers::ALT),
        shift,
        code,
    })
}

impl App {
    pub fn new(session: Session) -> Self {
        Self { session, cursor: 0, over: Over::Nothing, offset: 0, rows: 1, top: 1, drawn: PathBuf::new() }
    }

    fn len(&self) -> usize {
        self.session.line().chars().count()
    }

    /// Follow what the session did to the line.
    pub fn settle(&mut self, effect: &Effect) {
        match effect {
            Effect::Line { cursor } => self.cursor = *cursor,
            _ => self.cursor = self.cursor.min(self.len()),
        }
    }

    fn edit(&mut self, (text, cursor): (String, usize)) -> Effect {
        self.session.set_line(&text);
        self.cursor = cursor;
        Effect::None
    }

    fn enter_dir(&mut self) -> Effect {
        match self.session.highlighted() {
            Some(entry) if entry.is_dir() => self.session.activate(),
            _ => Effect::None,
        }
    }

    pub fn paste(&mut self, text: &str) {
        if matches!(self.over, Over::Nothing) {
            let edited = editor::insert(self.session.line(), self.cursor, &editor::pasted(text));
            self.edit(edited);
        }
    }

    pub fn on_key(&mut self, event: KeyEvent) -> Effect {
        if event.kind == KeyEventKind::Release {
            return Effect::None;
        }
        let Some(key) = key_of(event) else { return Effect::None };
        let plain = !key.ctrl && !key.alt;
        match &mut self.over {
            Over::Nothing => {}
            Over::Help(at) => {
                match key.code {
                    Code::Up => *at = at.saturating_sub(1),
                    Code::Down => *at += 1,
                    Code::PageUp => *at = at.saturating_sub(self.rows),
                    Code::PageDown => *at += self.rows,
                    Code::Esc | Code::Enter | Code::Char('?') | Code::Char('q') => self.over = Over::Nothing,
                    _ => {}
                }
                return Effect::None;
            }
            Over::Confirm(confirm) => {
                // Only `y` is yes; every other key is no.
                let yes = plain && event.code == KeyCode::Char('y') || plain && event.code == KeyCode::Char('Y');
                let op = confirm.op.clone();
                self.over = Over::Nothing;
                return if yes { Effect::Work(op) } else { Effect::None };
            }
        }
        let effect = self.command(event, key, plain);
        self.settle(&effect);
        match effect {
            Effect::Help => {
                self.over = Over::Help(0);
                Effect::None
            }
            Effect::Confirm(confirm) => {
                self.over = Over::Confirm(confirm.clone());
                Effect::Confirm(confirm)
            }
            other => other,
        }
    }

    fn command(&mut self, event: KeyEvent, key: Key, plain: bool) -> Effect {
        // The config's and the built-in verbs' keys first: a config may take an editing key.
        if let Some(verb) = self.session.config().verbs.by_key(key).cloned() {
            return self.session.press(&verb);
        }
        let empty = self.session.line().is_empty();
        let len = self.len();
        let line = self.session.line().to_owned();
        let at = self.cursor;
        let page = self.rows.max(1) as isize;
        match (key.code, key.ctrl, key.alt) {
            (Code::Enter, _, true) => return self.session.leave_at_highlight(),
            (Code::Enter, ..) => return self.session.submit(),
            (Code::Esc, ..) => return self.session.escape(),
            (Code::Tab, ..) => {
                if key.shift {
                    self.session.move_by(-1);
                    self.session.toggle_highlighted(false);
                } else if self.session.complete() {
                    self.cursor = self.len();
                } else {
                    self.session.toggle_highlighted(true);
                }
            }
            (Code::Up, false, false) | (Code::Char('i'), false, true) => self.session.move_by(-1),
            (Code::Down, false, false) | (Code::Char('k'), false, true) => self.session.move_by(1),
            (Code::PageUp, false, false) => self.session.move_by(-page),
            (Code::PageDown, false, false) => self.session.move_by(page),
            (Code::Home, true, _) => self.session.move_by(isize::MIN),
            (Code::End, true, _) => self.session.move_by(isize::MAX),
            (Code::Char('j'), false, true) => return self.session.parent(),
            (Code::Char('l'), false, true) => return self.enter_dir(),
            // On an empty line the arrows go through directories; else they are the line's.
            (Code::Left, false, false) if empty => return self.session.parent(),
            (Code::Right, false, false) if empty => return self.enter_dir(),
            (Code::Left, false, false) => self.cursor = at.saturating_sub(1),
            (Code::Right, false, false) => self.cursor = (at + 1).min(len),
            (Code::Left, ..) => self.cursor = editor::word_left(&line, at),
            (Code::Right, ..) => self.cursor = editor::word_right(&line, at),
            (Code::Home, ..) => self.cursor = 0,
            (Code::End, ..) => self.cursor = len,
            // Without the keyboard protocol ctrl-backspace arrives as ctrl-h.
            (Code::Backspace, true, _) | (Code::Backspace, _, true) | (Code::Char('w' | 'h'), true, false) => {
                return self.edit(editor::remove(&line, editor::word_left(&line, at), at));
            }
            (Code::Backspace, ..) if at > 0 => return self.edit(editor::remove(&line, at - 1, at)),
            (Code::Delete, true, _) => return self.edit(editor::remove(&line, at, editor::word_right(&line, at))),
            (Code::Delete, ..) if at < len => return self.edit(editor::remove(&line, at, at + 1)),
            (Code::Char('u'), true, false) => return self.edit(editor::remove(&line, 0, at)),
            (Code::Char('k'), true, false) => return self.edit(editor::remove(&line, at, len)),
            (Code::Char('?'), false, false) if empty => return Effect::Help,
            (Code::Char(_), ..) if plain => {
                if let KeyCode::Char(c) = event.code {
                    return self.edit(editor::insert(&line, at, c.encode_utf8(&mut [0; 4])));
                }
            }
            _ => {}
        }
        Effect::None
    }

    pub fn on_mouse(&mut self, mouse: MouseEvent) -> Effect {
        let effect = match (&mut self.over, mouse.kind) {
            (Over::Help(at), MouseEventKind::ScrollDown) => {
                *at += 3;
                Effect::None
            }
            (Over::Help(at), MouseEventKind::ScrollUp) => {
                *at = at.saturating_sub(3);
                Effect::None
            }
            (Over::Nothing, MouseEventKind::ScrollDown) => {
                self.session.move_by(3);
                Effect::None
            }
            (Over::Nothing, MouseEventKind::ScrollUp) => {
                self.session.move_by(-3);
                Effect::None
            }
            (Over::Nothing, MouseEventKind::Down(MouseButton::Left)) => {
                let row = mouse.row.checked_sub(self.top).map(usize::from).filter(|&r| r < self.rows);
                let row = row.map(|r| r + self.offset).filter(|&r| r < self.session.shown().len());
                match row {
                    // The mark and label columns toggle the mark; the rest points, then acts.
                    Some(row) if mouse.column < 4 => {
                        self.session.set_cursor(row);
                        self.session.toggle_highlighted(false);
                        Effect::None
                    }
                    Some(row) if row == self.session.cursor() => self.session.activate(),
                    Some(row) => {
                        self.session.set_cursor(row);
                        Effect::None
                    }
                    None => Effect::None,
                }
            }
            _ => Effect::None,
        };
        self.settle(&effect);
        effect
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_core::config::Config;

    fn app() -> (tempfile::TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("d")).unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(dir.path().join(name), name).unwrap();
        }
        let session = Session::new(dir.path(), Config::default(), true).unwrap();
        (dir, App::new(session))
    }

    fn press(app: &mut App, code: KeyCode, modifiers: KeyModifiers) -> Effect {
        app.on_key(KeyEvent::new(code, modifiers))
    }

    fn typed(app: &mut App, text: &str) {
        for c in text.chars() {
            press(app, KeyCode::Char(c), KeyModifiers::NONE);
        }
    }

    #[test]
    fn the_arrows_edit_a_line_and_walk_an_empty_one() {
        let (dir, mut app) = app();
        typed(&mut app, "ab");
        press(&mut app, KeyCode::Left, KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('x'), KeyModifiers::NONE);
        assert_eq!((app.session.line(), app.cursor), ("axb", 2));
        press(&mut app, KeyCode::Char('u'), KeyModifiers::CONTROL);
        assert_eq!((app.session.line(), app.cursor), ("b", 0));
        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
        press(&mut app, KeyCode::End, KeyModifiers::CONTROL);
        press(&mut app, KeyCode::Right, KeyModifiers::NONE);
        assert_eq!(app.session.dir(), dir.path().join("d"));
        press(&mut app, KeyCode::Left, KeyModifiers::NONE);
        assert_eq!(app.session.dir(), dir.path());
    }

    #[test]
    fn only_y_deletes() {
        let (dir, mut app) = app();
        for answer in [KeyCode::Enter, KeyCode::Char('n'), KeyCode::Esc] {
            typed(&mut app, "/a:rm");
            assert!(matches!(press(&mut app, KeyCode::Enter, KeyModifiers::NONE), Effect::Confirm(_)));
            assert_eq!(press(&mut app, answer, KeyModifiers::NONE), Effect::None);
            assert!(matches!(app.over, Over::Nothing));
            press(&mut app, KeyCode::Char('u'), KeyModifiers::CONTROL);
        }
        typed(&mut app, "/a:rm");
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        let Effect::Work(op) = press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE) else { panic!() };
        app.session.perform(op, &mut || false);
        assert!(!dir.path().join("a").exists() && dir.path().join("b").exists());
    }

    #[test]
    fn keys_of_verbs_and_the_help() {
        let (_dir, mut app) = app();
        press(&mut app, KeyCode::End, KeyModifiers::CONTROL);
        press(&mut app, KeyCode::F(2), KeyModifiers::NONE);
        assert_eq!(app.session.line(), ":rename d");
        press(&mut app, KeyCode::Char('h'), KeyModifiers::CONTROL);
        assert_eq!(app.session.line(), ":rename ");
        app.session.set_line("");
        app.cursor = 0;
        press(&mut app, KeyCode::Char('?'), KeyModifiers::SHIFT);
        assert!(matches!(app.over, Over::Help(0)));
        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
        assert!(matches!(app.over, Over::Nothing));
        press(&mut app, KeyCode::Home, KeyModifiers::CONTROL);
        press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
        assert_eq!(app.session.marks().len(), 2);
        assert!(matches!(press(&mut app, KeyCode::Char('q'), KeyModifiers::CONTROL), Effect::Quit(_)));
    }
}
