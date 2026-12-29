//! Nouveautés : après une mise à jour, la fenêtre des réglages montre ce qui a changé depuis
//! la version d'avant, avec un bouton vers le bon réglage. Liste commune au Mac et à Windows :
//! l'appli écrit `news.txt` (déjà traduit), les deux fenêtres de réglages l'affichent.

use crate::config;

/// (version où c'est arrivé, titre, texte, page des réglages : "" = aucune).
const ITEMS: &[(u16, &str, &str, &str)] = &[
    (635, "Mac camera on the PC", "On the PC: icon menu › Other computers › Use its camera. Discord sees it as \"OBS Virtual Camera\".", "general#cam_share"),
    (628, "Live screen", "Icon menu › Other computers › View its screen: pick Live light, normal or high quality, then share the window in Discord.", ""),
    (622, "Phone app", "A page on the phone's home screen: send photos, files and text to this computer.", "general#phone_app"),
    (622, "Profiles", "Save your current settings under a name, then come back to them in one click.", "about#profiles"),
    (622, "Drop where I release", "A dragged file lands in the folder or on the desktop where you release it.", "general#drop_here"),
    (622, "Find a file on the other computer", "Icon menu › Other computers: search by name, then get it.", ""),
    (622, "Print on the other computer", "Icon menu › Other computers › Print a file here.", ""),
    (622, "Shelf", "Set files aside on the edge of the screen, send them whenever you like.", ""),
    (622, "Screen alignment", "Choose which part of the edge leads to each computer.", "passage#span"),
    (622, "Sound follows the headset", "Plug or unplug a headset: the other computers' sound and the mic follow.", "sound#sound_out"),
    (621, "The right characters, whatever the keyboard", "- _ @ # { } [ ] | and other symbols now type the right character between PC and Mac keyboards.", ""),
    (621, "More shortcuts translated", "Ctrl+Tab, Win+Tab, Win+L, Win+↓, Ctrl+Win+← →, F5, Ctrl+wheel… and their Mac equivalents.", "passage#shortcuts"),
    (621, "Trackpad gestures on the PC", "Pinch to zoom, swipe with several fingers to switch desktops or see all windows.", ""),
    (621, "QR code: live time left", "The phone window shows how long the address stays valid.", ""),
    (620, "Shortcut to switch computer", "A key combination of your choice: press once to go to the other computer, again to come back.", "passage#switch"),
    (620, "Pinned clipboard", "Icon menu › History › Pin latest copy: your favourite texts, on all your computers.", ""),
    (620, "Where's my mouse?", "Shake the mouse: a circle shows where it is.", "passage#locate_mouse"),
    (620, "Everything at a glance in the icon menu", "Batteries, sound, timer and transfers of all your computers, at a glance.", ""),
    (620, "Time spent on each computer", "Today and over 7 days, in About.", "about#usage"),
    (620, "Unlocking wakes the other screens", "With “lock together”, unlocking one computer wakes the others' screens.", "general#lock_sync"),
    (618, "What's new page", "After an update, here's what changed, with a shortcut to each setting.", ""),
    (618, "More complete first-time setup", "One quick last step: sound, microphone, your address for ;mail, the shared folder.", ""),
    (617, "More reliable browser windows", "Drag a browser window against the edge: its page opens on the other computer.", "passage"),
    (616, "Sound: only the computer you control", "The apps of the computer you're on go quiet while you control another one.", "sound"),
    (616, "Choose the sound output and microphone", "Choose where other computers' sound plays and which microphone is sent.", "sound#sound_out"),
    (616, "Live, adjustable Pomodoro", "Live time left, your own durations and end sound.", "general#pomo"),
    (615, "Text shortcuts", "Type ;mail then space: replaced by your text, in every app.", "snippets"),
    (615, "Send to phone", "Icon menu: files or the clipboard, with a QR code to scan.", ""),
    (615, "Shared folder", "\"Traverse Shared\" is the same on all your computers.", "general#shared_folder"),
    (615, "View another computer's screen", "Icon menu › Other computers: a small live window.", ""),
    (614, "Pomodoro, statistics, game mode", "A shared timer, your usage numbers, and game mode in fullscreen.", "general#game_mode"),
    (614, "Remote screenshot and apps", "Icon menu › Other computers: take a screenshot or open one of its apps.", ""),
    (613, "Battery and wake-up", "Every computer's battery, and a button to wake up one that's asleep.", "devices"),
    (613, "Synced theme", "Switch one computer to dark mode: the others follow.", "general"),
    (613, "Recent clipboard and shared note", "In the icon menu: your latest copies and a shared note.", ""),
    (613, "Export and import settings", "Keep a copy of your settings, or reuse another computer's.", "about"),
    (612, "Shared sound and microphone", "One computer's sound in the headset plugged into the other, and your microphone too.", "sound"),
    (611, "Windows from one screen to another", "Browser and document windows move to the other computer.", "passage"),
    (609, "Experimental versions", "Get new features before everyone else.", "update"),
];

fn file() -> std::path::PathBuf {
    config::dir().join("news.txt")
}

/// Mise à jour depuis la version `from` : écrit ce qui est nouveau. Renvoie vrai s'il y a
/// quelque chose à montrer.
pub fn write_since(from: u16) -> bool {
    let lines: Vec<String> = ITEMS
        .iter()
        .filter(|(v, ..)| *v > from && *v <= crate::proto::app_version_code())
        .map(|(_, t, x, page)| format!("{}\t{}\t{page}", crate::i18n::tr(t), crate::i18n::tr(x)))
        .collect();
    if lines.is_empty() {
        return false;
    }
    std::fs::write(file(), lines.join("\n") + "\n").is_ok()
}

/// (titre, texte, page) à afficher ; vide s'il n'y a rien de nouveau.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn read() -> Vec<(String, String, String)> {
    std::fs::read_to_string(file())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut it = l.splitn(3, '\t');
            Some((it.next()?.to_string(), it.next()?.to_string(), it.next().unwrap_or("").to_string()))
        })
        .collect()
}

/// « J'ai compris » : on ne les montre plus.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn dismiss() {
    let _ = std::fs::remove_file(file());
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_newer_items() {
        assert!(super::ITEMS.iter().all(|(v, ..)| *v <= crate::proto::app_version_code() + 1));
        let n = super::ITEMS.iter().filter(|(v, ..)| *v > 615).count();
        assert!(n >= 4);
    }
}
