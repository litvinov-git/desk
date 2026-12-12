//! What happens to the keys of a password being typed.

use xkeysym::Keysym;
use zeroize::{Zeroize, Zeroizing};

/// Room is set aside up front, so growing never leaves copies behind.
const MAX_PASSWORD: usize = 512;

/// The password being typed, and whether it is being checked.
pub struct Entry {
    password: Zeroizing<String>,
    checking: bool,
    /// Why the last attempt failed.
    message: Option<String>,
}

impl Default for Entry {
    fn default() -> Self {
        Self { password: Zeroizing::new(String::with_capacity(MAX_PASSWORD)), checking: false, message: None }
    }
}

impl Entry {
    /// Characters typed so far.
    pub fn typed(&self) -> usize {
        self.password.chars().count()
    }

    pub fn checking(&self) -> bool {
        self.checking
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Forgets what was typed and why the last attempt failed.
    pub fn clear(&mut self) {
        self.password.zeroize();
        self.message = None;
    }

    /// Takes a key press. `shortcut` is set while Alt or Super is held. A
    /// returned password is to be checked and the outcome given to `checked`;
    /// until then keys do nothing.
    pub fn key(&mut self, sym: Keysym, ctrl: bool, shortcut: bool) -> Option<Zeroizing<String>> {
        if self.checking {
            return None;
        }
        match sym {
            // An empty password is not worth counting against the account.
            Keysym::Return | Keysym::KP_Enter if !self.password.is_empty() => {
                let password = self.password.clone();
                self.clear();
                self.checking = true;
                return Some(password);
            }
            Keysym::Escape => self.clear(),
            Keysym::BackSpace | Keysym::u if ctrl => self.clear(),
            Keysym::BackSpace => {
                self.password.pop();
            }
            _ => {
                // Shortcuts are not part of a password.
                if let Some(c) = sym.key_char()
                    && !ctrl
                    && !shortcut
                    && !c.is_control()
                    && self.password.len() + c.len_utf8() <= MAX_PASSWORD
                {
                    self.password.push(c);
                    self.message = None;
                }
            }
        }
        None
    }

    /// The outcome of checking a password. True if it was the right one.
    pub fn checked(&mut self, result: Result<(), String>) -> bool {
        // Only an answer that was asked for counts.
        if !std::mem::take(&mut self.checking) {
            return false;
        }
        match result {
            Ok(()) => true,
            Err(message) => {
                self.message = Some(message);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Entry {
        let mut entry = Entry::default();
        for c in text.chars() {
            entry.key(Keysym::from_char(c), false, false);
        }
        entry
    }

    fn enter(entry: &mut Entry) -> Option<String> {
        let password = entry.key(Keysym::Return, false, false);
        password.map(|p| p.to_string())
    }

    #[test]
    fn enter_hands_over_the_password_once() {
        let mut entry = typed("secret");
        assert_eq!(enter(&mut entry).as_deref(), Some("secret"));
        assert!(entry.checking());
        assert_eq!(entry.typed(), 0);
        assert_eq!(enter(&mut entry), None);
    }

    #[test]
    fn an_empty_password_is_not_checked() {
        let mut entry = Entry::default();
        assert_eq!(enter(&mut entry), None);
        assert!(!entry.checking());
    }

    #[test]
    fn editing() {
        let mut entry = typed("abc");
        entry.key(Keysym::BackSpace, false, false);
        assert_eq!(entry.typed(), 2);
        entry.key(Keysym::u, true, false);
        assert_eq!(entry.typed(), 0);
    }

    #[test]
    fn shortcuts_and_special_keys_type_nothing() {
        let mut entry = Entry::default();
        entry.key(Keysym::s, false, true);
        entry.key(Keysym::c, true, false);
        entry.key(Keysym::Tab, false, false);
        entry.key(Keysym::Shift_L, false, false);
        assert_eq!(entry.typed(), 0);
    }

    #[test]
    fn length_is_limited() {
        let entry = typed(&"a".repeat(MAX_PASSWORD + 1));
        assert_eq!(entry.typed(), MAX_PASSWORD);
    }

    #[test]
    fn only_a_right_answer_that_was_asked_for_counts() {
        let mut entry = typed("wrong");
        assert!(!entry.checked(Ok(())));
        enter(&mut entry);
        assert!(!entry.checked(Err("wrong password".into())));
        assert_eq!(entry.message(), Some("wrong password"));
        entry.key(Keysym::a, false, false);
        assert_eq!(entry.message(), None);
        enter(&mut entry);
        assert!(entry.checked(Ok(())));
    }
}
