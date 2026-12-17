//! winit's key events as libghostty's, which encodes them.

use term_core::key::{Action, Event, Key, Mods};
use winit::{
    event::{ElementState, KeyEvent},
    keyboard::{Key as Logical, KeyCode, ModifiersState, NamedKey, PhysicalKey},
    platform::modifier_supplement::KeyEventExtModifierSupplement,
};

/// The physical key, by the names both libraries take from the W3C.
fn physical(code: PhysicalKey) -> Key {
    macro_rules! map {
        ($($from:ident => $to:ident),* $(,)?) => {
            match code {
                $(PhysicalKey::Code(KeyCode::$from) => Key::$to,)*
                _ => Key::Unidentified,
            }
        };
    }
    map!(
        KeyA => A, KeyB => B, KeyC => C, KeyD => D, KeyE => E, KeyF => F, KeyG => G, KeyH => H, KeyI => I,
        KeyJ => J, KeyK => K, KeyL => L, KeyM => M, KeyN => N, KeyO => O, KeyP => P, KeyQ => Q, KeyR => R,
        KeyS => S, KeyT => T, KeyU => U, KeyV => V, KeyW => W, KeyX => X, KeyY => Y, KeyZ => Z,
        Digit0 => Digit0, Digit1 => Digit1, Digit2 => Digit2, Digit3 => Digit3, Digit4 => Digit4,
        Digit5 => Digit5, Digit6 => Digit6, Digit7 => Digit7, Digit8 => Digit8, Digit9 => Digit9,
        Backquote => Backquote, Backslash => Backslash, BracketLeft => BracketLeft,
        BracketRight => BracketRight, Comma => Comma, Equal => Equal, IntlBackslash => IntlBackslash,
        Minus => Minus, Period => Period, Quote => Quote, Semicolon => Semicolon, Slash => Slash,
        Space => Space, Enter => Enter, Tab => Tab, Backspace => Backspace, Escape => Escape,
        Insert => Insert, Delete => Delete, Home => Home, End => End, PageUp => PageUp,
        PageDown => PageDown, ArrowUp => ArrowUp, ArrowDown => ArrowDown, ArrowLeft => ArrowLeft,
        ArrowRight => ArrowRight, ContextMenu => ContextMenu,
        ShiftLeft => ShiftLeft, ShiftRight => ShiftRight, ControlLeft => ControlLeft,
        ControlRight => ControlRight, AltLeft => AltLeft, AltRight => AltRight, SuperLeft => MetaLeft,
        SuperRight => MetaRight, CapsLock => CapsLock, NumLock => NumLock,
        Numpad0 => Numpad0, Numpad1 => Numpad1, Numpad2 => Numpad2, Numpad3 => Numpad3,
        Numpad4 => Numpad4, Numpad5 => Numpad5, Numpad6 => Numpad6, Numpad7 => Numpad7,
        Numpad8 => Numpad8, Numpad9 => Numpad9, NumpadAdd => NumpadAdd, NumpadSubtract => NumpadSubtract,
        NumpadMultiply => NumpadMultiply, NumpadDivide => NumpadDivide, NumpadDecimal => NumpadDecimal,
        NumpadEnter => NumpadEnter, NumpadEqual => NumpadEqual,
        F1 => F1, F2 => F2, F3 => F3, F4 => F4, F5 => F5, F6 => F6, F7 => F7, F8 => F8, F9 => F9,
        F10 => F10, F11 => F11, F12 => F12,
    )
}

pub fn mods(state: ModifiersState) -> Mods {
    let mut mods = Mods::empty();
    mods.set(Mods::SHIFT, state.shift_key());
    mods.set(Mods::CTRL, state.control_key());
    mods.set(Mods::ALT, state.alt_key());
    mods.set(Mods::SUPER, state.super_key());
    mods
}

/// The key the keymap made of a physical one, for the keys that its options move about
/// (`caps:swapescape`, `ctrl:nocaps`, `altwin:swap_alt_win`): the program must see what xkb says, not the
/// scancode. Keys that type something stay with their physical place, which is the same in every layout.
fn remapped(logical: &Logical, code: PhysicalKey) -> Option<Key> {
    let Logical::Named(named) = logical else { return None };
    let right = matches!(
        code,
        PhysicalKey::Code(KeyCode::ShiftRight | KeyCode::ControlRight | KeyCode::AltRight | KeyCode::SuperRight)
    );
    Some(match named {
        NamedKey::Escape => Key::Escape,
        NamedKey::CapsLock => Key::CapsLock,
        NamedKey::Backspace => Key::Backspace,
        NamedKey::Tab => Key::Tab,
        NamedKey::Enter => Key::Enter,
        NamedKey::Delete => Key::Delete,
        NamedKey::Shift if right => Key::ShiftRight,
        NamedKey::Shift => Key::ShiftLeft,
        NamedKey::Control if right => Key::ControlRight,
        NamedKey::Control => Key::ControlLeft,
        NamedKey::Alt if right => Key::AltRight,
        NamedKey::Alt => Key::AltLeft,
        NamedKey::Super if right => Key::MetaRight,
        NamedKey::Super => Key::MetaLeft,
        _ => return None,
    })
}

fn char_of(key: &Logical) -> Option<&str> {
    match key {
        Logical::Character(text) => Some(text),
        Logical::Named(NamedKey::Space) => Some(" "),
        _ => None,
    }
}

/// What a key means to the window itself rather than to the program.
#[derive(Clone, Copy)]
pub enum Command {
    Copy,
    Paste,
    PastePrimary,
    /// A screenful up or down the history.
    PageUp,
    PageDown,
    /// The font larger, smaller, or (0) as it started.
    Zoom(i32),
}

/// By the physical key, so that they are where they are in every layout.
pub fn command(key: &KeyEvent, state: ModifiersState) -> Option<Command> {
    let PhysicalKey::Code(code) = key.physical_key else { return None };
    if state.alt_key() || state.super_key() {
        return None;
    }
    match (code, state.control_key(), state.shift_key()) {
        (KeyCode::KeyC, true, true) => Some(Command::Copy),
        (KeyCode::KeyV, true, true) => Some(Command::Paste),
        (KeyCode::Insert, false, true) => Some(Command::PastePrimary),
        (KeyCode::PageUp, false, true) => Some(Command::PageUp),
        (KeyCode::PageDown, false, true) => Some(Command::PageDown),
        (KeyCode::Equal | KeyCode::NumpadAdd, true, _) => Some(Command::Zoom(1)),
        // With Shift it is the program's: Ctrl+_ undoes.
        (KeyCode::Minus | KeyCode::NumpadSubtract, true, false) => Some(Command::Zoom(-1)),
        (KeyCode::Digit0 | KeyCode::Numpad0, true, false) => Some(Command::Zoom(0)),
        _ => None,
    }
}

pub fn event(key: &KeyEvent, state: ModifiersState) -> Option<Event> {
    let mut event = Event::new().ok()?;
    let action = match (key.state, key.repeat) {
        (ElementState::Released, _) => Action::Release,
        (ElementState::Pressed, true) => Action::Repeat,
        (ElementState::Pressed, false) => Action::Press,
    };
    let unshifted = key.key_without_modifiers();
    let unshifted = char_of(&unshifted).and_then(|t| t.chars().next());
    // The typed text, which has what dead keys composed; with Ctrl it is a control character, which
    // is for the encoder to make, so the key's own character then.
    let printable = |t: &&str| !t.chars().any(char::is_control);
    let text = (action != Action::Release)
        .then(|| key.text.as_deref().filter(printable).or_else(|| char_of(&key.logical_key)))
        .flatten();
    let mods = mods(state);
    let consumed = match (text, unshifted) {
        (Some(text), Some(plain)) if !text.chars().eq([plain]) => mods & Mods::SHIFT,
        _ => Mods::empty(),
    };
    event
        .set_action(action)
        .set_key(remapped(&key.logical_key, key.physical_key).unwrap_or_else(|| physical(key.physical_key)))
        .set_mods(mods)
        .set_consumed_mods(consumed)
        .set_utf8(text);
    if let Some(c) = unshifted {
        event.set_unshifted_codepoint(c);
    }
    Some(event)
}
