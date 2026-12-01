//! Traductions. Une seule table pour Windows et Mac : i18n/strings.tsv (une ligne par texte,
//! colonnes fr, en, es, de, pt, it ; le français sert de clé). Les réglages SwiftUI du Mac
//! lisent le même fichier, copié dans l'appli.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

pub const LANGS: [(&str, &str); 6] =
    [("fr", "Français"), ("en", "English"), ("es", "Español"), ("de", "Deutsch"), ("pt", "Português"), ("it", "Italiano")];

const TSV: &str = include_str!("../i18n/strings.tsv");

/// Langue en cours (index dans LANGS). Anglais par défaut.
static LANG: AtomicUsize = AtomicUsize::new(1);

fn table() -> &'static HashMap<&'static str, Vec<&'static str>> {
    static T: OnceLock<HashMap<&'static str, Vec<&'static str>>> = OnceLock::new();
    T.get_or_init(|| {
        TSV.lines()
            .skip(1)
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| {
                // "\n" dans le fichier = retour à la ligne.
                let cols: Vec<&'static str> =
                    l.split('\t').map(|c| if c.contains("\\n") { &*Box::leak(c.replace("\\n", "\n").into_boxed_str()) } else { c }).collect();
                Some((*cols.first()?, cols))
            })
            .collect()
    })
}

/// "auto" = langue du système (anglais si elle n'est pas proposée).
pub fn set_lang(code: &str) {
    let code = if code == "auto" || code.is_empty() { crate::platform::system_language() } else { code.to_string() };
    let i = LANGS.iter().position(|(c, _)| *c == code).unwrap_or(1);
    LANG.store(i, Ordering::Relaxed);
}

/// Code de la langue en cours ("fr", "en"…).
pub fn current_lang() -> &'static str {
    LANGS[LANG.load(Ordering::Relaxed)].0
}

/// Texte traduit (clé = texte français). Repli : anglais, puis français.
pub fn tr(fr: &'static str) -> &'static str {
    let i = LANG.load(Ordering::Relaxed);
    if i == 0 {
        return fr;
    }
    match table().get(fr) {
        Some(cols) => cols.get(i).filter(|s| !s.is_empty()).or_else(|| cols.get(1).filter(|s| !s.is_empty())).copied().unwrap_or(fr),
        None => fr,
    }
}

/// Texte traduit avec des trous `{}` remplis dans l'ordre.
pub fn trf(fr: &'static str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut parts = tr(fr).split("{}");
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for (i, p) in parts.enumerate() {
        out.push_str(args.get(i).copied().unwrap_or(""));
        out.push_str(p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_well_formed() {
        for (n, l) in TSV.lines().enumerate().skip(1).filter(|(_, l)| !l.trim().is_empty()) {
            let cols: Vec<&str> = l.split('\t').collect();
            assert_eq!(cols.len(), 6, "ligne {} : {} colonnes ({l})", n + 1, cols.len());
            let holes = cols[0].matches("{}").count();
            for c in &cols[1..] {
                assert_eq!(c.matches("{}").count(), holes, "ligne {} : trous {{}} différents ({c})", n + 1);
            }
        }
    }

    #[test]
    fn translates() {
        set_lang("en");
        assert_eq!(tr("Connecter"), "Connect");
        assert_eq!(trf("Tu pilotes {}", &["MacBook"]), "You're controlling MacBook");
        assert!(trf("« {} » veut se connecter à cet ordinateur avec Traverse.\n\nAccepter ?", &["PC"]).contains("\n\nAccept?"));
        set_lang("de");
        assert_eq!(tr("Gauche"), "Links");
        set_lang("fr");
        assert_eq!(tr("Gauche"), "Gauche");
        set_lang("xx");
        assert_eq!(tr("Gauche"), "Left", "langue inconnue → anglais");
        assert_eq!(tr("Texte sans traduction"), "Texte sans traduction");
    }
}
