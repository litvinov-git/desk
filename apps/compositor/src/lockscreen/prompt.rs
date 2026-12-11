//! What happens to the keys typed on the lock screen. It knows nothing of the
//! compositor, so a separate lock program could use it as it is.

use xkeysym::Keysym;
use zeroize::{Zeroize, Zeroizing};

/// Room is set aside up front, so growing never leaves copies behind.
const MAX_PASSWORD: usize = 512;

pub struct Prompt {
    password: Zeroizing<String>,
    checking: bool,
    /// Why the last attempt failed.
    message: Option<String>,
}

impl Default for Prompt {
    fn default() -> Self {
        Self {
            password: Zeroizing::new(String::with_capacity(MAX_PASSWORD)),
            checking: false,
            message: None,
        }
    }
}

impl Prompt {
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

    /// The outcome of checking a password. True if it unlocks.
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

    fn typed(text: &str) -> Prompt {
        let mut prompt = Prompt::default();
        for c in text.chars() {
            prompt.key(Keysym::from_char(c), false, false);
        }
        prompt
    }

    fn enter(prompt: &mut Prompt) -> Option<String> {
        let password = prompt.key(Keysym::Return, false, false);
        password.map(|p| p.to_string())
    }

    #[test]
    fn enter_hands_over_the_password_once() {
        let mut prompt = typed("secret");
        assert_eq!(enter(&mut prompt).as_deref(), Some("secret"));
        assert!(prompt.checking());
        assert_eq!(prompt.typed(), 0);
        assert_eq!(enter(&mut prompt), None);
    }

    #[test]
    fn an_empty_password_is_not_checked() {
        let mut prompt = Prompt::default();
        assert_eq!(enter(&mut prompt), None);
        assert!(!prompt.checking());
    }

    #[test]
    fn editing() {
        let mut prompt = typed("abc");
        prompt.key(Keysym::BackSpace, false, false);
        assert_eq!(prompt.typed(), 2);
        prompt.key(Keysym::u, true, false);
        assert_eq!(prompt.typed(), 0);
    }

    #[test]
    fn shortcuts_and_special_keys_type_nothing() {
        let mut prompt = Prompt::default();
        prompt.key(Keysym::s, false, true);
        prompt.key(Keysym::c, true, false);
        prompt.key(Keysym::Tab, false, false);
        prompt.key(Keysym::Shift_L, false, false);
        assert_eq!(prompt.typed(), 0);
    }

    #[test]
    fn length_is_limited() {
        let prompt = typed(&"a".repeat(MAX_PASSWORD + 1));
        assert_eq!(prompt.typed(), MAX_PASSWORD);
    }

    #[test]
    fn only_a_right_answer_that_was_asked_for_unlocks() {
        let mut prompt = typed("wrong");
        assert!(!prompt.checked(Ok(())));
        enter(&mut prompt);
        assert!(!prompt.checked(Err("wrong password".into())));
        assert_eq!(prompt.message(), Some("wrong password"));
        prompt.key(Keysym::a, false, false);
        assert_eq!(prompt.message(), None);
        enter(&mut prompt);
        assert!(prompt.checked(Ok(())));
    }
}
