//! Nouveautés : après une mise à jour, la fenêtre des réglages montre ce qui a changé depuis
//! la version d'avant, avec un bouton vers le bon réglage. Liste commune au Mac et à Windows :
//! l'appli écrit `news.txt` (déjà traduit), les deux fenêtres de réglages l'affichent.

use crate::config;

/// (version où c'est arrivé, titre, texte, page des réglages : "" = aucune).
const ITEMS: &[(u16, &str, &str, &str)] = &[
    (635, "Caméra du Mac sur le PC", "Sur le PC : menu de l'icône › Autres ordinateurs › Utiliser sa caméra. Discord la voit sous le nom « OBS Virtual Camera ».", "general#cam_share"),
    (628, "Écran en direct", "Menu de l'icône › Autres ordinateurs › Voir son écran : choisis Direct léger, normal ou haute qualité, puis partage la fenêtre dans Discord.", ""),
    (622, "Appli du téléphone", "Une page sur l'écran d'accueil du téléphone : envoie photos, fichiers et texte à cet ordinateur.", "general#phone_app"),
    (622, "Profils", "Enregistre tes réglages actuels sous un nom, puis reviens-y d'un clic.", "about#profiles"),
    (622, "Déposer là où je lâche", "Un fichier glissé arrive dans le dossier ou sur le bureau où tu le lâches.", "general#drop_here"),
    (622, "Chercher un fichier sur l'autre ordinateur", "Menu de l'icône › Autres ordinateurs : cherche par nom, puis récupère.", ""),
    (622, "Imprimer sur l'autre ordinateur", "Menu de l'icône › Autres ordinateurs › Imprimer un fichier ici.", ""),
    (622, "Étagère", "Pose des fichiers sur le côté de l'écran, envoie-les quand tu veux.", ""),
    (622, "Alignement des écrans", "Choisis quelle partie du bord mène à chaque ordinateur.", "passage#span"),
    (622, "Le son suit le casque", "Branche ou débranche un casque : le son des autres ordinateurs et le micro suivent.", "sound#sound_out"),
    (621, "Les bons caractères, quel que soit le clavier", "- _ @ # { } [ ] | et les autres signes tapent enfin le bon caractère entre clavier PC et clavier Mac.", ""),
    (621, "Plus de raccourcis traduits", "Ctrl+Tab, Win+Tab, Win+L, Win+↓, Ctrl+Win+← →, F5, Ctrl+molette… et leurs équivalents Mac.", "passage#shortcuts"),
    (621, "Gestes du trackpad sur le PC", "Pincer pour zoomer, glisser à plusieurs doigts pour changer de bureau ou voir les fenêtres.", ""),
    (621, "QR code : temps restant en direct", "La fenêtre du téléphone montre combien de temps l'adresse reste valable.", ""),
    (620, "Raccourci pour changer d'ordinateur", "Une combinaison de touches au choix : une fois tu passes sur l'autre ordinateur, encore une fois tu reviens.", "passage#switch"),
    (620, "Presse-papier épinglé", "Menu de l'icône › Historique › Épingler la dernière copie : tes textes favoris, sur tous tes ordinateurs.", ""),
    (620, "Où est ma souris ?", "Secoue la souris : un cercle montre où elle est.", "passage#locate_mouse"),
    (620, "Tout l'état dans le menu de l'icône", "Batteries, son, minuteur et transferts de tous tes ordinateurs, d'un coup d'œil.", ""),
    (620, "Temps passé sur chaque ordinateur", "Aujourd'hui et sur 7 jours, dans À propos.", "about#usage"),
    (620, "Déverrouiller rallume les autres écrans", "Avec « verrouiller ensemble », déverrouiller un ordinateur rallume l'écran des autres.", "general#lock_sync"),
    (618, "Page Nouveautés", "Après une mise à jour, voici ce qui a changé, avec un raccourci vers chaque réglage.", ""),
    (618, "Première configuration plus complète", "Une dernière étape rapide : le son, le micro, ton adresse pour ;mail, le dossier partagé.", ""),
    (617, "Fenêtres de navigateur plus fiables", "Tire une fenêtre de navigateur contre le bord : sa page s'ouvre sur l'autre ordinateur.", "passage"),
    (616, "Son : seulement l'ordinateur piloté", "Les applis de l'ordinateur où tu es se taisent pendant que tu en pilotes un autre.", "sound"),
    (616, "Choix de la sortie son et du micro", "Choisis où arrive le son des autres et quel micro est envoyé.", "sound#sound_out"),
    (616, "Pomodoro en direct et réglable", "Temps restant visible en direct, durées et son de fin au choix.", "general#pomo"),
    (615, "Raccourcis texte", "Tape ;mail puis espace : remplacé par ton texte, dans toutes les applis.", "snippets"),
    (615, "Envoyer au téléphone", "Menu de l'icône : des fichiers ou le presse-papier, avec un QR code à scanner.", ""),
    (615, "Dossier partagé", "« Traverse partagé » est identique sur tous tes ordinateurs.", "general#shared_folder"),
    (615, "Voir l'écran d'un autre ordinateur", "Menu de l'icône › Autres ordinateurs : une petite fenêtre en direct.", ""),
    (614, "Pomodoro, statistiques, mode jeu", "Un minuteur commun, tes chiffres d'utilisation, et le mode jeu en plein écran.", "general#game_mode"),
    (614, "Capture et applis à distance", "Menu de l'icône › Autres ordinateurs : capture d'écran ou ouvrir une de ses applis.", ""),
    (613, "Batterie et réveil", "La batterie de chaque ordinateur, et un bouton pour réveiller celui qui dort.", "devices"),
    (613, "Thème synchronisé", "Passe un ordinateur en sombre : les autres suivent.", "general"),
    (613, "Presse-papier récent et note partagée", "Dans le menu de l'icône : tes dernières copies et une note commune.", ""),
    (613, "Exporter et importer les réglages", "Garde une copie de tes réglages, ou reprends ceux d'un autre ordinateur.", "about"),
    (612, "Son partagé et micro", "Le son d'un ordinateur dans le casque branché sur l'autre, et ton micro avec.", "sound"),
    (611, "Fenêtres d'un écran à l'autre", "Fenêtres de navigateur et documents passent sur l'autre ordinateur.", "passage"),
    (609, "Versions expérimentales", "Reçois les nouveautés avant tout le monde.", "update"),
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
