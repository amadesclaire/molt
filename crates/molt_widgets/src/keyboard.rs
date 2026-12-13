//! The key event model: [`KeyEvent`], [`LogicalKey`], [`PhysicalKey`],
//! [`Modifiers`] and the pressed-key state [`HardwareKeyboard`].
//!
//! A port of the parts of Flutter's `services/hardware_keyboard.dart` and
//! `keyboard_key.g.dart` that focus, shortcuts and actions need. Flutter has
//! one class per event type (`KeyDownEvent`, `KeyUpEvent`,
//! `KeyRepeatEvent`); molt has one struct with a [`KeyEventKind`] tag.

use std::fmt;
use std::ops::{BitOr, BitOrAssign};

/// Whether a key went down, came up or repeats while held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyEventKind {
    /// The key was pressed (`KeyDownEvent`).
    Down,
    /// The key was released (`KeyUpEvent`).
    Up,
    /// The key is held and the platform repeats it (`KeyRepeatEvent`).
    Repeat,
}

/// The modifier keys held during an event, as a bit set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(pub u8);

impl Modifiers {
    /// No modifier.
    pub const NONE: Self = Self(0);
    /// Either shift key.
    pub const SHIFT: Self = Self(0x01);
    /// Either control key.
    pub const CONTROL: Self = Self(0x02);
    /// Either alt (option) key.
    pub const ALT: Self = Self(0x04);
    /// Either meta (command, windows) key.
    pub const META: Self = Self(0x08);

    /// Whether every modifier in `other` is held in `self`.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether no modifier is held.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether shift is held.
    pub const fn shift(self) -> bool {
        self.contains(Self::SHIFT)
    }

    /// Whether control is held.
    pub const fn control(self) -> bool {
        self.contains(Self::CONTROL)
    }

    /// Whether alt is held.
    pub const fn alt(self) -> bool {
        self.contains(Self::ALT)
    }

    /// Whether meta is held.
    pub const fn meta(self) -> bool {
        self.contains(Self::META)
    }
}

impl BitOr for Modifiers {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for Modifiers {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// What a key means in the current keyboard layout. Flutter's
/// `LogicalKeyboardKey`, reduced to the keys the framework and common
/// shortcuts need, plus [`Character`](Self::Character) for everything that
/// types a character.
///
/// As in Flutter, a letter key's logical key does not depend on shift:
/// the shell reports the `a` key as `Character("a")` whether or not shift
/// is held. The typed text is in [`KeyEvent::text`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LogicalKey {
    /// Left arrow.
    ArrowLeft,
    /// Right arrow.
    ArrowRight,
    /// Up arrow.
    ArrowUp,
    /// Down arrow.
    ArrowDown,
    /// Enter (return).
    Enter,
    /// Enter on the numeric keypad.
    NumpadEnter,
    /// Tab.
    Tab,
    /// Escape.
    Escape,
    /// Backspace.
    Backspace,
    /// Forward delete.
    Delete,
    /// Insert.
    Insert,
    /// Home.
    Home,
    /// End.
    End,
    /// Page up.
    PageUp,
    /// Page down.
    PageDown,
    /// The space bar.
    Space,
    /// A function key, `F(1)` to `F(24)`.
    F(u8),
    /// Left shift.
    ShiftLeft,
    /// Right shift.
    ShiftRight,
    /// Left control.
    ControlLeft,
    /// Right control.
    ControlRight,
    /// Left alt (option).
    AltLeft,
    /// Right alt (option, alt gr).
    AltRight,
    /// Left meta (command, windows).
    MetaLeft,
    /// Right meta.
    MetaRight,
    /// Caps lock.
    CapsLock,
    /// A key that types a character, by its unshifted character in the
    /// current layout (`"a"`, `"1"`, `"/"`).
    Character(String),
    /// A key the platform could not identify.
    Unidentified,
}

impl LogicalKey {
    /// A character key. Letters are lowercased, matching Flutter's logical
    /// keys, which name the key and not the typed text.
    pub fn character(c: impl Into<String>) -> Self {
        let c: String = c.into();
        Self::Character(c.to_lowercase())
    }

    /// The modifier this key is, if it is a modifier key.
    pub fn modifier(&self) -> Option<Modifiers> {
        match self {
            Self::ShiftLeft | Self::ShiftRight => Some(Modifiers::SHIFT),
            Self::ControlLeft | Self::ControlRight => Some(Modifiers::CONTROL),
            Self::AltLeft | Self::AltRight => Some(Modifiers::ALT),
            Self::MetaLeft | Self::MetaRight => Some(Modifiers::META),
            _ => None,
        }
    }

    /// Whether this is a modifier key.
    pub fn is_modifier(&self) -> bool {
        self.modifier().is_some()
    }
}

/// Where a key is on the keyboard, whatever the layout. Flutter's
/// `PhysicalKeyboardKey`: a USB HID usage code (page `0x07` in the high
/// half). Constants cover the keys the shell maps; other keys are
/// [`UNIDENTIFIED`](Self::UNIDENTIFIED).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PhysicalKey(pub u32);

macro_rules! physical_keys {
    ($($name:ident = $code:expr, $doc:literal;)*) => {
        impl PhysicalKey {
            $(
                #[doc = $doc]
                pub const $name: Self = Self(0x0007_0000 | $code);
            )*
        }
    };
}

impl PhysicalKey {
    /// A key the platform could not identify.
    pub const UNIDENTIFIED: Self = Self(0);

    /// The letter key `index` places after `A` (0 is `A`, 25 is `Z`).
    pub const fn letter(index: u8) -> Self {
        Self(0x0007_0004 + index as u32)
    }

    /// The digit key for `digit` (0 to 9) in the top row.
    pub const fn digit(digit: u8) -> Self {
        // HID puts 1..9 at 0x1e.., then 0 at 0x27.
        if digit == 0 {
            Self(0x0007_0027)
        } else {
            Self(0x0007_001d + digit as u32)
        }
    }

    /// The function key `F(n)`, for `n` from 1 to 12.
    pub const fn function(n: u8) -> Self {
        Self(0x0007_0039 + n as u32)
    }
}

physical_keys! {
    ENTER = 0x28, "Enter.";
    ESCAPE = 0x29, "Escape.";
    BACKSPACE = 0x2a, "Backspace.";
    TAB = 0x2b, "Tab.";
    SPACE = 0x2c, "Space.";
    MINUS = 0x2d, "Minus.";
    EQUAL = 0x2e, "Equal.";
    BRACKET_LEFT = 0x2f, "Left bracket.";
    BRACKET_RIGHT = 0x30, "Right bracket.";
    BACKSLASH = 0x31, "Backslash.";
    SEMICOLON = 0x33, "Semicolon.";
    QUOTE = 0x34, "Quote.";
    BACKQUOTE = 0x35, "Backquote.";
    COMMA = 0x36, "Comma.";
    PERIOD = 0x37, "Period.";
    SLASH = 0x38, "Slash.";
    CAPS_LOCK = 0x39, "Caps lock.";
    INSERT = 0x49, "Insert.";
    HOME = 0x4a, "Home.";
    PAGE_UP = 0x4b, "Page up.";
    DELETE = 0x4c, "Forward delete.";
    END = 0x4d, "End.";
    PAGE_DOWN = 0x4e, "Page down.";
    ARROW_RIGHT = 0x4f, "Right arrow.";
    ARROW_LEFT = 0x50, "Left arrow.";
    ARROW_DOWN = 0x51, "Down arrow.";
    ARROW_UP = 0x52, "Up arrow.";
    NUMPAD_ENTER = 0x58, "Enter on the numeric keypad.";
    CONTROL_LEFT = 0xe0, "Left control.";
    SHIFT_LEFT = 0xe1, "Left shift.";
    ALT_LEFT = 0xe2, "Left alt.";
    META_LEFT = 0xe3, "Left meta.";
    CONTROL_RIGHT = 0xe4, "Right control.";
    SHIFT_RIGHT = 0xe5, "Right shift.";
    ALT_RIGHT = 0xe6, "Right alt.";
    META_RIGHT = 0xe7, "Right meta.";
}

impl PhysicalKey {
    /// The usual physical key of `logical` on a US layout, for tests and
    /// for platforms that report no physical key.
    pub fn from_logical(logical: &LogicalKey) -> Self {
        match logical {
            LogicalKey::ArrowLeft => Self::ARROW_LEFT,
            LogicalKey::ArrowRight => Self::ARROW_RIGHT,
            LogicalKey::ArrowUp => Self::ARROW_UP,
            LogicalKey::ArrowDown => Self::ARROW_DOWN,
            LogicalKey::Enter => Self::ENTER,
            LogicalKey::NumpadEnter => Self::NUMPAD_ENTER,
            LogicalKey::Tab => Self::TAB,
            LogicalKey::Escape => Self::ESCAPE,
            LogicalKey::Backspace => Self::BACKSPACE,
            LogicalKey::Delete => Self::DELETE,
            LogicalKey::Insert => Self::INSERT,
            LogicalKey::Home => Self::HOME,
            LogicalKey::End => Self::END,
            LogicalKey::PageUp => Self::PAGE_UP,
            LogicalKey::PageDown => Self::PAGE_DOWN,
            LogicalKey::Space => Self::SPACE,
            LogicalKey::F(n) if (1..=12).contains(n) => Self::function(*n),
            LogicalKey::ShiftLeft => Self::SHIFT_LEFT,
            LogicalKey::ShiftRight => Self::SHIFT_RIGHT,
            LogicalKey::ControlLeft => Self::CONTROL_LEFT,
            LogicalKey::ControlRight => Self::CONTROL_RIGHT,
            LogicalKey::AltLeft => Self::ALT_LEFT,
            LogicalKey::AltRight => Self::ALT_RIGHT,
            LogicalKey::MetaLeft => Self::META_LEFT,
            LogicalKey::MetaRight => Self::META_RIGHT,
            LogicalKey::CapsLock => Self::CAPS_LOCK,
            LogicalKey::Character(c) => {
                let mut chars = c.chars();
                match (chars.next(), chars.next()) {
                    (Some(ch @ 'a'..='z'), None) => Self::letter(ch as u8 - b'a'),
                    (Some(ch @ '0'..='9'), None) => Self::digit(ch as u8 - b'0'),
                    _ => Self::UNIDENTIFIED,
                }
            }
            LogicalKey::F(_) | LogicalKey::Unidentified => Self::UNIDENTIFIED,
        }
    }
}

/// One key event. Flutter's `KeyEvent` family.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    /// Down, up or repeat.
    pub kind: KeyEventKind,
    /// What the key means in the current layout.
    pub logical: LogicalKey,
    /// Where the key is.
    pub physical: PhysicalKey,
    /// The text the key types, if any (Flutter's `character`). Only set on
    /// down and repeat events.
    pub text: Option<String>,
    /// The modifiers the platform reported as held. The framework also
    /// counts modifier keys it saw go down (see [`HardwareKeyboard`]).
    pub modifiers: Modifiers,
}

impl KeyEvent {
    /// An event of `kind` for `logical`, with its usual physical key, no
    /// text and no modifiers.
    pub fn new(kind: KeyEventKind, logical: LogicalKey) -> Self {
        let physical = PhysicalKey::from_logical(&logical);
        Self {
            kind,
            logical,
            physical,
            text: None,
            modifiers: Modifiers::NONE,
        }
    }

    /// A key down event. A character key gets its character as text.
    pub fn down(logical: LogicalKey) -> Self {
        let text = match &logical {
            LogicalKey::Character(c) => Some(c.clone()),
            LogicalKey::Space => Some(" ".to_owned()),
            _ => None,
        };
        Self {
            text,
            ..Self::new(KeyEventKind::Down, logical)
        }
    }

    /// A key up event.
    pub fn up(logical: LogicalKey) -> Self {
        Self::new(KeyEventKind::Up, logical)
    }

    /// A key repeat event, with text like [`down`](Self::down).
    pub fn repeat(logical: LogicalKey) -> Self {
        Self {
            kind: KeyEventKind::Repeat,
            ..Self::down(logical)
        }
    }

    /// The same event with other modifiers.
    pub fn with_modifiers(mut self, modifiers: Modifiers) -> Self {
        self.modifiers = modifiers;
        self
    }

    /// The same event with other text.
    pub fn with_text(mut self, text: Option<String>) -> Self {
        self.text = text;
        self
    }

    /// The same event with another physical key.
    pub fn with_physical(mut self, physical: PhysicalKey) -> Self {
        self.physical = physical;
        self
    }
}

/// What a key event handler did with an event. Flutter's
/// `KeyEventResult`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyEventResult {
    /// The event was handled: stop propagating it.
    Handled,
    /// Not handled: offer it to the next handler up the focus tree.
    Ignored,
    /// Not handled, but stop propagating it anyway, so the platform may
    /// handle it.
    SkipRemainingHandlers,
}

/// The keys currently held, Flutter's `HardwareKeyboard`. Kept by the
/// [`BuildOwner`](crate::BuildOwner) and updated before each key event is
/// dispatched.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HardwareKeyboard {
    pressed: Vec<(PhysicalKey, LogicalKey)>,
}

impl HardwareKeyboard {
    /// Records `event`. A down adds the key, an up removes it. A repeat or
    /// up for a key not known to be down, or a second down, is tolerated.
    pub fn handle(&mut self, event: &KeyEvent) {
        let same = |entry: &(PhysicalKey, LogicalKey)| {
            if event.physical == PhysicalKey::UNIDENTIFIED {
                entry.1 == event.logical
            } else {
                entry.0 == event.physical
            }
        };
        match event.kind {
            KeyEventKind::Down | KeyEventKind::Repeat => {
                if !self.pressed.iter().any(same) {
                    self.pressed.push((event.physical, event.logical.clone()));
                }
            }
            KeyEventKind::Up => self.pressed.retain(|entry| !same(entry)),
        }
    }

    /// Whether the logical key is held.
    pub fn is_logical_pressed(&self, key: &LogicalKey) -> bool {
        self.pressed.iter().any(|(_, l)| l == key)
    }

    /// Whether the physical key is held.
    pub fn is_physical_pressed(&self, key: PhysicalKey) -> bool {
        self.pressed.iter().any(|(p, _)| *p == key)
    }

    /// The held logical keys, in the order they went down.
    pub fn logical_keys_pressed(&self) -> impl Iterator<Item = &LogicalKey> {
        self.pressed.iter().map(|(_, l)| l)
    }

    /// The modifiers among the held keys.
    pub fn modifiers(&self) -> Modifiers {
        self.pressed
            .iter()
            .filter_map(|(_, l)| l.modifier())
            .fold(Modifiers::NONE, |a, b| a | b)
    }

    /// Forgets every held key, for example when the window loses focus.
    pub fn clear(&mut self) {
        self.pressed.clear();
    }
}

impl fmt::Display for LogicalKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Character(c) => write!(f, "{c}"),
            Self::F(n) => write!(f, "F{n}"),
            other => write!(f, "{other:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_keyboard_tracks_held_keys_and_modifiers() {
        let mut k = HardwareKeyboard::default();
        k.handle(&KeyEvent::down(LogicalKey::ShiftLeft));
        k.handle(&KeyEvent::down(LogicalKey::character("A")));
        assert!(k.is_logical_pressed(&LogicalKey::character("a")));
        assert!(k.is_physical_pressed(PhysicalKey::letter(0)));
        assert_eq!(k.modifiers(), Modifiers::SHIFT);
        k.handle(&KeyEvent::repeat(LogicalKey::character("a")));
        assert_eq!(k.logical_keys_pressed().count(), 2);
        k.handle(&KeyEvent::up(LogicalKey::ShiftLeft));
        assert_eq!(k.modifiers(), Modifiers::NONE);
        k.clear();
        assert_eq!(k.logical_keys_pressed().count(), 0);
    }

    #[test]
    fn physical_codes_follow_hid() {
        assert_eq!(PhysicalKey::letter(0), PhysicalKey(0x0007_0004));
        assert_eq!(PhysicalKey::digit(1), PhysicalKey(0x0007_001e));
        assert_eq!(PhysicalKey::digit(0), PhysicalKey(0x0007_0027));
        assert_eq!(PhysicalKey::function(1), PhysicalKey(0x0007_003a));
        assert_eq!(PhysicalKey::from_logical(&LogicalKey::Tab), PhysicalKey::TAB);
        assert_eq!(KeyEvent::down(LogicalKey::Space).text.as_deref(), Some(" "));
        assert!(LogicalKey::MetaRight.is_modifier());
        assert_eq!((Modifiers::SHIFT | Modifiers::ALT).alt(), true);
    }
}
