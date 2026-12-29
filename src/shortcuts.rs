//! Raccourcis traduits entre Windows et Mac : le geste habituel d'un système fait la
//! même chose sur l'autre (Alt+Tab → Cmd+Tab, Win+Maj+S → capture Mac, etc.).
//!
//! Les modificateurs physiques sont en bits (1 Ctrl, 2 Alt/Option, 4 Maj, 8 Win/Cmd) au sens
//! du clavier qui tape ; la sortie est en touches HID au sens du système qui reçoit.

use crate::proto::Os;

pub const CTRL: u8 = 1;
pub const ALT: u8 = 2;
pub const SHIFT: u8 = 4;
pub const GUI: u8 = 8;

/// Touche spéciale : Win/Cmd appuyée puis relâchée seule.
pub const GUI_TAP: u16 = 0xFFFF;

/// Touche de sortie : position fixe, ou caractère dont la position dépend de la disposition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Hid(u16),
    Char(char),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chord {
    pub mods: u8,
    /// None : seulement les modificateurs (appuyés puis relâchés).
    pub key: Option<Key>,
    /// Garder les modificateurs enfoncés tant que ceux du clavier le sont (Alt+Tab répété).
    pub hold: bool,
}

const TAB: u16 = 0x2B;
const ESC: u16 = 0x29;
const SPACE: u16 = 0x2C;
const BACKSPACE: u16 = 0x2A;
const DELETE: u16 = 0x4C;
const LEFT: u16 = 0x50;
const RIGHT: u16 = 0x4F;
const UP: u16 = 0x52;
const DOWN: u16 = 0x51;
const HOME: u16 = 0x4A;
const END: u16 = 0x4D;
const F3: u16 = 0x3C;
const F4: u16 = 0x3D;
const F5: u16 = 0x3E;
const PRINT: u16 = 0x46;
const KEY_3: u16 = 0x20;
const KEY_4: u16 = 0x21;
const KEY_5: u16 = 0x22;
const S: u16 = 0x16;

fn c(mods: u8, key: Key) -> Option<Chord> {
    Some(Chord { mods, key: Some(key), hold: false })
}

/// Le geste (`mods` + `key`, au sens du clavier de `from`) a-t-il un équivalent sur `to` ?
/// `key_char` : le caractère que tape `key` sur la disposition locale (lettres seulement).
pub fn translate(from: Os, to: Os, mods: u8, key: u16, key_char: Option<char>) -> Option<Chord> {
    use Key::{Char, Hid};
    let nav = |m: u8| [LEFT, RIGHT, BACKSPACE, DELETE].contains(&key) && mods & !SHIFT == m;
    match (from, to) {
        (Os::Windows, Os::Mac) => match (mods, key) {
            // Onglet suivant : Ctrl+Tab reste Ctrl+Tab (sinon il deviendrait Cmd+Tab).
            (m, TAB) if m & !SHIFT == CTRL => c(m, Hid(TAB)),
            (GUI, TAB) => c(CTRL, Hid(UP)),
            (m, LEFT) | (m, RIGHT) if m == CTRL | GUI => c(CTRL, Hid(key)),
            (GUI, DOWN) => c(GUI, Char('m')),
            (GUI, PRINT) => c(GUI | SHIFT, Hid(KEY_3)),
            (0, F5) => c(GUI, Char('r')),
            (CTRL, F5) => c(GUI | SHIFT, Char('r')),
            (GUI, _) if key_char == Some('l') => c(CTRL | GUI, Char('q')),
            (GUI, _) if key_char == Some('r') => c(GUI, Hid(SPACE)),
            (ALT, TAB) | (_, TAB) if mods == ALT || mods == ALT | SHIFT => {
                Some(Chord { mods: GUI | (mods & SHIFT), key: Some(Hid(TAB)), hold: true })
            }
            (ALT, F4) => c(GUI, Char('q')),
            (m, k) if m == GUI | SHIFT && k == S => c(GUI | SHIFT, Hid(KEY_4)),
            (0, PRINT) => c(GUI | SHIFT, Hid(KEY_3)),
            (m, ESC) if m == CTRL | SHIFT => c(GUI | ALT, Hid(ESC)),
            (GUI, GUI_TAP) | (0, GUI_TAP) => c(GUI, Hid(SPACE)),
            (GUI, _) if key_char == Some('e') => c(GUI | ALT, Hid(SPACE)),
            (GUI, _) if key_char == Some('d') => c(GUI, Hid(F3)),
            (CTRL, _) if key_char == Some('y') => c(GUI | SHIFT, Char('z')),
            // Mot par mot : Ctrl sous Windows = Option sur Mac.
            _ if nav(CTRL) => c(ALT | (mods & SHIFT), Hid(key)),
            (m, HOME) if m & !SHIFT == 0 => c(GUI | m, Hid(LEFT)),
            (m, END) if m & !SHIFT == 0 => c(GUI | m, Hid(RIGHT)),
            (m, HOME) if m & !SHIFT == CTRL => c(GUI | (m & SHIFT), Hid(UP)),
            (m, END) if m & !SHIFT == CTRL => c(GUI | (m & SHIFT), Hid(DOWN)),
            _ => None,
        },
        (Os::Mac, Os::Windows) => match (mods, key) {
            (m, TAB) if m & !SHIFT == CTRL => c(m, Hid(TAB)),
            (CTRL, UP) | (CTRL, DOWN) => c(GUI, Hid(TAB)),
            (CTRL, LEFT) | (CTRL, RIGHT) => c(CTRL | GUI, Hid(key)),
            (m, _) if m == CTRL | GUI && key_char == Some('q') => c(GUI, Char('l')),
            (GUI, _) if key_char == Some('m') => c(GUI, Hid(DOWN)),
            (m, _) if m == GUI | SHIFT && key_char == Some('z') => c(CTRL, Char('y')),
            (_, TAB) if mods == GUI || mods == GUI | SHIFT => {
                Some(Chord { mods: ALT | (mods & SHIFT), key: Some(Hid(TAB)), hold: true })
            }
            (GUI, _) if key_char == Some('q') => c(ALT, Hid(F4)),
            (m, KEY_4) | (m, KEY_5) if m == GUI | SHIFT => c(GUI | SHIFT, Hid(S)),
            (m, KEY_3) if m == GUI | SHIFT => c(0, Hid(PRINT)),
            (GUI, SPACE) => Some(Chord { mods: GUI, key: None, hold: false }),
            (m, ESC) if m == GUI | ALT => c(CTRL | SHIFT, Hid(ESC)),
            // Mot par mot : Option sur Mac = Ctrl sous Windows.
            _ if nav(ALT) => c(CTRL | (mods & SHIFT), Hid(key)),
            (m, LEFT) if m & !SHIFT == GUI => c(m & SHIFT, Hid(HOME)),
            (m, RIGHT) if m & !SHIFT == GUI => c(m & SHIFT, Hid(END)),
            (m, UP) if m & !SHIFT == GUI => c(CTRL | (m & SHIFT), Hid(HOME)),
            (m, DOWN) if m & !SHIFT == GUI => c(CTRL | (m & SHIFT), Hid(END)),
            _ => None,
        },
        _ => None,
    }
}

/// Touches HID gauches des modificateurs d'un accord.
pub fn mod_keys(mods: u8) -> Vec<u16> {
    let mut v = Vec::new();
    for (bit, hid) in [(CTRL, 0xE0), (SHIFT, 0xE1), (ALT, 0xE2), (GUI, 0xE3)] {
        if mods & bit != 0 {
            v.push(hid);
        }
    }
    v
}

/// Liste lisible (pour les réglages Windows ; même liste dans Settings.swift) : (Windows, Mac).
#[cfg_attr(not(windows), allow(dead_code))]
pub const LIST: &[(&str, &str)] = &[
    ("Alt + Tab", "Cmd + Tab"),
    ("Alt + F4", "Cmd + Q"),
    ("Win + Shift + S", "Cmd + Shift + 4"),
    ("Print Screen", "Cmd + Shift + 3"),
    ("Ctrl + Shift + Esc", "Cmd + Option + Esc"),
    ("Win", "Cmd + Space"),
    ("Win + E", "Cmd + Option + Space"),
    ("Win + D", "Cmd + F3"),
    ("Ctrl + Y", "Cmd + Shift + Z"),
    ("Ctrl + ← →", "Option + ← →"),
    ("Home / End", "Cmd + ← →"),
    ("Ctrl + Tab", "Ctrl + Tab"),
    ("Win + Tab", "Ctrl + ↑"),
    ("Ctrl + Win + ← →", "Ctrl + ← →"),
    ("Win + L", "Ctrl + Cmd + Q"),
    ("Win + ↓", "Cmd + M"),
    ("Win + R", "Cmd + Space"),
    ("F5", "Cmd + R"),
    ("Ctrl + wheel", "Cmd + = / -"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_keyboard_on_mac() {
        let t = |m, k, ch| translate(Os::Windows, Os::Mac, m, k, ch);
        assert_eq!(t(ALT, TAB, None), Some(Chord { mods: GUI, key: Some(Key::Hid(TAB)), hold: true }));
        assert_eq!(t(ALT | SHIFT, TAB, None).unwrap().mods, GUI | SHIFT);
        assert_eq!(t(ALT, F4, None), c(GUI, Key::Char('q')));
        assert_eq!(t(GUI | SHIFT, S, Some('s')), c(GUI | SHIFT, Key::Hid(KEY_4)));
        assert_eq!(t(CTRL, LEFT, None), c(ALT, Key::Hid(LEFT)));
        assert_eq!(t(CTRL | SHIFT, RIGHT, None), c(ALT | SHIFT, Key::Hid(RIGHT)));
        assert_eq!(t(SHIFT, HOME, None), c(GUI | SHIFT, Key::Hid(LEFT)));
        assert_eq!(t(0, GUI_TAP, None), c(GUI, Key::Hid(SPACE)));
        // Ctrl+C reste Ctrl+C (→ Cmd+C par l'échange habituel) : pas de règle.
        assert_eq!(t(CTRL, 0x06, Some('c')), None);
        assert_eq!(t(0, 0x04, Some('a')), None);
        assert_eq!(t(CTRL | SHIFT, TAB, None), c(CTRL | SHIFT, Key::Hid(TAB)), "onglet précédent");
        assert_eq!(t(GUI, TAB, None), c(CTRL, Key::Hid(UP)));
        assert_eq!(t(CTRL | GUI, RIGHT, None), c(CTRL, Key::Hid(RIGHT)));
        assert_eq!(t(GUI, 0x0F, Some('l')), c(CTRL | GUI, Key::Char('q')));
        assert_eq!(t(0, F5, None), c(GUI, Key::Char('r')));
        // Ctrl+← seul reste « mot par mot ».
        assert_eq!(t(CTRL, LEFT, None), c(ALT, Key::Hid(LEFT)));
    }

    #[test]
    fn mac_keyboard_on_windows() {
        let t = |m, k, ch| translate(Os::Mac, Os::Windows, m, k, ch);
        assert_eq!(t(GUI, TAB, None).unwrap().mods, ALT);
        assert_eq!(t(GUI, 0x14, Some('q')), c(ALT, Key::Hid(F4)));
        assert_eq!(t(GUI | SHIFT, KEY_4, None), c(GUI | SHIFT, Key::Hid(S)));
        assert_eq!(t(GUI, SPACE, None), Some(Chord { mods: GUI, key: None, hold: false }));
        assert_eq!(t(ALT, BACKSPACE, None), c(CTRL, Key::Hid(BACKSPACE)));
        assert_eq!(t(GUI, LEFT, None), c(0, Key::Hid(HOME)));
        assert_eq!(t(GUI, 0x06, Some('c')), None);
        assert_eq!(t(CTRL, TAB, None), c(CTRL, Key::Hid(TAB)), "Ctrl+Tab reste Ctrl+Tab");
        assert_eq!(t(CTRL, UP, None), c(GUI, Key::Hid(TAB)));
        assert_eq!(t(CTRL, LEFT, None), c(CTRL | GUI, Key::Hid(LEFT)));
        assert_eq!(t(CTRL | GUI, 0x14, Some('q')), c(GUI, Key::Char('l')));
        assert_eq!(t(GUI | SHIFT, 0x1D, Some('z')), c(CTRL, Key::Char('y')));
    }
}
