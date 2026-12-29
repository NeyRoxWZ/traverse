//! Correspondance des touches physiques : code HID (réseau) ↔ scancode Windows ↔ keycode Mac.
//! On transporte la position physique de la touche : la disposition (AZERTY…) de la machine
//! qui reçoit s'applique.

#![allow(dead_code)]

const NONE: u16 = 0xFFFF;

/// (HID, scancode Windows (0xE0xx = étendu), keycode Mac)
const TABLE: &[(u16, u16, u16)] = &[
    (0x04, 0x1E, 0x00), // A
    (0x05, 0x30, 0x0B), // B
    (0x06, 0x2E, 0x08), // C
    (0x07, 0x20, 0x02), // D
    (0x08, 0x12, 0x0E), // E
    (0x09, 0x21, 0x03), // F
    (0x0A, 0x22, 0x05), // G
    (0x0B, 0x23, 0x04), // H
    (0x0C, 0x17, 0x22), // I
    (0x0D, 0x24, 0x26), // J
    (0x0E, 0x25, 0x28), // K
    (0x0F, 0x26, 0x25), // L
    (0x10, 0x32, 0x2E), // M
    (0x11, 0x31, 0x2D), // N
    (0x12, 0x18, 0x1F), // O
    (0x13, 0x19, 0x23), // P
    (0x14, 0x10, 0x0C), // Q
    (0x15, 0x13, 0x0F), // R
    (0x16, 0x1F, 0x01), // S
    (0x17, 0x14, 0x11), // T
    (0x18, 0x16, 0x20), // U
    (0x19, 0x2F, 0x09), // V
    (0x1A, 0x11, 0x0D), // W
    (0x1B, 0x2D, 0x07), // X
    (0x1C, 0x15, 0x10), // Y
    (0x1D, 0x2C, 0x06), // Z
    (0x1E, 0x02, 0x12), // 1
    (0x1F, 0x03, 0x13), // 2
    (0x20, 0x04, 0x14), // 3
    (0x21, 0x05, 0x15), // 4
    (0x22, 0x06, 0x17), // 5
    (0x23, 0x07, 0x16), // 6
    (0x24, 0x08, 0x1A), // 7
    (0x25, 0x09, 0x1C), // 8
    (0x26, 0x0A, 0x19), // 9
    (0x27, 0x0B, 0x1D), // 0
    (0x28, 0x1C, 0x24), // Entrée
    (0x29, 0x01, 0x35), // Échap
    (0x2A, 0x0E, 0x33), // Retour arrière
    (0x2B, 0x0F, 0x30), // Tab
    (0x2C, 0x39, 0x31), // Espace
    (0x2D, 0x0C, 0x1B), // - )
    (0x2E, 0x0D, 0x18), // = +
    (0x2F, 0x1A, 0x21), // [ ^
    (0x30, 0x1B, 0x1E), // ] $
    (0x31, 0x2B, 0x2A), // \ (ANSI)
    (0x32, 0x2B, 0x2A), // # * (ISO, même position physique)
    (0x33, 0x27, 0x29), // ; M
    (0x34, 0x28, 0x27), // ' ù
    // Clavier Mac ISO (français) : la touche à gauche du 1 et celle à droite de Maj gauche
    // sont inversées par rapport au PC.
    (0x35, 0x29, 0x0A), // ² (gauche du 1)
    (0x36, 0x33, 0x2B), // , ;
    (0x37, 0x34, 0x2F), // . :
    (0x38, 0x35, 0x2C), // / !
    (0x39, 0x3A, 0x39), // Verr. Maj
    (0x3A, 0x3B, 0x7A), // F1
    (0x3B, 0x3C, 0x78), // F2
    (0x3C, 0x3D, 0x63), // F3
    (0x3D, 0x3E, 0x76), // F4
    (0x3E, 0x3F, 0x60), // F5
    (0x3F, 0x40, 0x61), // F6
    (0x40, 0x41, 0x62), // F7
    (0x41, 0x42, 0x64), // F8
    (0x42, 0x43, 0x65), // F9
    (0x43, 0x44, 0x6D), // F10
    (0x44, 0x57, 0x67), // F11
    (0x45, 0x58, 0x6F), // F12
    (0x46, 0xE037, 0x69), // Impr. écran → F13
    (0x47, 0x46, 0x6B), // Arrêt défil → F14
    (0x48, 0x45, 0x71), // Pause → F15 (approximatif)
    (0x49, 0xE052, 0x72), // Inser → Help
    (0x4A, 0xE047, 0x73), // Début
    (0x4B, 0xE049, 0x74), // Page haut
    (0x4C, 0xE053, 0x75), // Suppr
    (0x4D, 0xE04F, 0x77), // Fin
    (0x4E, 0xE051, 0x79), // Page bas
    (0x4F, 0xE04D, 0x7C), // →
    (0x50, 0xE04B, 0x7B), // ←
    (0x51, 0xE050, 0x7D), // ↓
    (0x52, 0xE048, 0x7E), // ↑
    (0x53, 0xE045, 0x47), // Verr. Num → Clear
    (0x54, 0xE035, 0x4B), // Pavé /
    (0x55, 0x37, 0x43),   // Pavé *
    (0x56, 0x4A, 0x4E),   // Pavé -
    (0x57, 0x4E, 0x45),   // Pavé +
    (0x58, 0xE01C, 0x4C), // Pavé Entrée
    (0x59, 0x4F, 0x53),   // Pavé 1
    (0x5A, 0x50, 0x54),   // Pavé 2
    (0x5B, 0x51, 0x55),   // Pavé 3
    (0x5C, 0x4B, 0x56),   // Pavé 4
    (0x5D, 0x4C, 0x57),   // Pavé 5
    (0x5E, 0x4D, 0x58),   // Pavé 6
    (0x5F, 0x47, 0x59),   // Pavé 7
    (0x60, 0x48, 0x5B),   // Pavé 8
    (0x61, 0x49, 0x5C),   // Pavé 9
    (0x62, 0x52, 0x52),   // Pavé 0
    (0x63, 0x53, 0x41),   // Pavé .
    (0x64, 0x56, 0x32),   // < > (à droite de Maj gauche)
    (0x65, 0xE05D, NONE), // Menu
    (0x67, NONE, 0x51),   // Pavé = (Mac)
    (0x68, 0x64, 0x69),   // F13
    (0x69, 0x65, 0x6B),   // F14
    (0x6A, 0x66, 0x71),   // F15
    (0x6B, 0x67, 0x6A),   // F16
    (0x6C, 0x68, 0x40),   // F17
    (0x6D, 0x69, 0x4F),   // F18
    (0x6E, 0x6A, 0x50),   // F19
    (0x6F, 0x6B, 0x5A),   // F20
    (0xE0, 0x1D, 0x3B),   // Ctrl gauche
    (0xE1, 0x2A, 0x38),   // Maj gauche
    (0xE2, 0x38, 0x3A),   // Alt / Option gauche
    (0xE3, 0xE05B, 0x37), // Windows / Cmd gauche
    (0xE4, 0xE01D, 0x3E), // Ctrl droit
    (0xE5, 0x36, 0x3C),   // Maj droit
    (0xE6, 0xE038, 0x3D), // Alt Gr / Option droit
    (0xE7, 0xE05C, 0x36), // Windows / Cmd droit
];

pub const HID_ESCAPE: u16 = 0x29;
pub const HID_LCTRL: u16 = 0xE0;
pub const HID_LALT: u16 = 0xE2;
pub const HID_LGUI: u16 = 0xE3;
pub const HID_RCTRL: u16 = 0xE4;
pub const HID_RALT: u16 = 0xE6;
pub const HID_RGUI: u16 = 0xE7;

pub fn hid_from_win(scan: u16) -> Option<u16> {
    // Windows WH_KEYBOARD_LL met le drapeau LLKHF_EXTENDED sur Maj droit (0xE036 au lieu de 0x36).
    if scan == 0xE036 {
        return Some(HID_RSHIFT);
    }
    // Les deux lignes 0x31/0x32 ont le même scancode : on garde la première.
    TABLE.iter().find(|e| e.1 == scan).map(|e| e.0)
}

pub fn win_from_hid(hid: u16) -> Option<u16> {
    TABLE.iter().find(|e| e.0 == hid && e.1 != NONE).map(|e| e.1)
}

pub fn hid_from_mac(vk: u16) -> Option<u16> {
    TABLE.iter().find(|e| e.2 == vk).map(|e| e.0)
}

pub fn mac_from_hid(hid: u16) -> Option<u16> {
    TABLE.iter().find(|e| e.0 == hid && e.2 != NONE).map(|e| e.2)
}

pub const HID_LSHIFT: u16 = 0xE1;
pub const HID_RSHIFT: u16 = 0xE5;

/// Bit de modificateur (1 Ctrl, 2 Alt/Option, 4 Maj, 8 Win/Cmd) d'une touche, 0 sinon.
pub fn modifier_bit(hid: u16) -> u8 {
    match hid {
        HID_LCTRL | HID_RCTRL => 1,
        HID_LALT | HID_RALT => 2,
        HID_LSHIFT | HID_RSHIFT => 4,
        HID_LGUI | HID_RGUI => 8,
        _ => 0,
    }
}

/// Lettre/chiffre d'une touche sur un clavier américain (repli quand la disposition est inconnue).
pub fn us_char(hid: u16) -> Option<char> {
    match hid {
        0x04..=0x1D => Some((b'a' + (hid - 0x04) as u8) as char),
        0x1E..=0x26 => Some((b'1' + (hid - 0x1E) as u8) as char),
        0x27 => Some('0'),
        _ => None,
    }
}

/// Touche qui tape ce caractère sur un clavier américain.
pub fn us_hid(c: char) -> Option<u16> {
    let c = c.to_ascii_lowercase();
    (0x04..=0x27).find(|h| us_char(*h) == Some(c))
}

/// Nom lisible d'une touche (position QWERTY/AZERTY neutre : on affiche la lettre US).
pub fn hid_name(hid: u16) -> String {
    match hid {
        0x04..=0x1D => ((b'A' + (hid - 0x04) as u8) as char).to_string(),
        0x1E..=0x26 => ((b'1' + (hid - 0x1E) as u8) as char).to_string(),
        0x27 => "0".into(),
        0x28 => crate::i18n::tr("Return").into(),
        0x29 => crate::i18n::tr("Esc").into(),
        0x2A => crate::i18n::tr("Backspace").into(),
        0x2B => "Tab".into(),
        0x2C => crate::i18n::tr("Space").into(),
        0x3A..=0x45 => format!("F{}", hid - 0x3A + 1),
        0x49 => crate::i18n::tr("Insert").into(),
        0x4A => crate::i18n::tr("Home").into(),
        0x4B => crate::i18n::tr("Page Up").into(),
        0x4C => crate::i18n::tr("Del").into(),
        0x4D => crate::i18n::tr("End").into(),
        0x4E => crate::i18n::tr("Page Down").into(),
        0x4F => "→".into(),
        0x50 => "←".into(),
        0x51 => "↓".into(),
        0x52 => "↑".into(),
        0x68..=0x6F => format!("F{}", hid - 0x68 + 13),
        _ => format!("{} {hid:#04x}", crate::i18n::tr("Key")),
    }
}

/// "Ctrl + Alt + Échap" (Option/Cmd sur Mac).
pub fn shortcut_name(mods: u8, hid: u16) -> String {
    let mac = cfg!(target_os = "macos");
    let mut parts: Vec<String> = Vec::new();
    if mods & 1 != 0 {
        parts.push("Ctrl".into());
    }
    if mods & 2 != 0 {
        parts.push(if mac { "Option" } else { "Alt" }.into());
    }
    if mods & 4 != 0 {
        parts.push(crate::i18n::tr("Shift").into());
    }
    if mods & 8 != 0 {
        parts.push(if mac { "Cmd" } else { "Win" }.into());
    }
    parts.push(hid_name(hid));
    parts.join(" + ")
}

/// Ctrl ↔ Cmd quand on pilote un Mac depuis un PC (et inversement).
pub fn swap_ctrl_cmd(hid: u16) -> u16 {
    match hid {
        HID_LCTRL => HID_LGUI,
        HID_LGUI => HID_LCTRL,
        HID_RCTRL => HID_RGUI,
        HID_RGUI => HID_RCTRL,
        h => h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_roundtrip() {
        for hid in 0x04..=0x1D {
            let w = win_from_hid(hid).unwrap();
            assert_eq!(hid_from_win(w), Some(hid));
            let m = mac_from_hid(hid).unwrap();
            assert_eq!(hid_from_mac(m), Some(hid));
        }
        assert_eq!(swap_ctrl_cmd(HID_LCTRL), HID_LGUI);
    }

    #[test]
    fn right_shift_maps_standard_and_extended_win_scancode() {
        assert_eq!(hid_from_win(0x36), Some(HID_RSHIFT));
        assert_eq!(hid_from_win(0xE036), Some(HID_RSHIFT));
        assert_eq!(win_from_hid(HID_RSHIFT), Some(0x36));
        assert_eq!(mac_from_hid(HID_RSHIFT), Some(0x3C));
        assert_eq!(hid_from_mac(0x3C), Some(HID_RSHIFT));
    }
}
