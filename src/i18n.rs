//! Traductions. Un fichier par langue dans `i18n/<code>.tsv` ; `i18n/langs.tsv` donne la liste
//! et l'ordre (`code<TAB>nom`). La clé est le texte anglais ; chaque fichier contient des lignes
//! `anglais<TAB>traduction` (`\n` pour les retours à la ligne). Les réglages SwiftUI du Mac
//! lisent les mêmes fichiers, copiés dans `Contents/Resources/i18n/`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/i18n_embedded.rs"));

/// Langues déclarées dans `i18n/langs.tsv` (`code<TAB>nom`).
pub fn langs() -> &'static [(&'static str, &'static str)] {
    static L: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    L.get_or_init(|| {
        LANGS_TSV
            .lines()
            .filter_map(|line| {
                let mut it = line.splitn(2, '\t');
                let code = it.next()?.trim();
                if code.is_empty() {
                    return None;
                }
                let name = it.next().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(code);
                Some((code, name))
            })
            .collect()
    })
}

/// Convertit un nom de locale BCP-47 ("zh-Hant-TW", "fr-FR", "zh_TW"…) en code de langue.
pub fn code_from_locale(locale: &str) -> String {
    let l = locale.trim().replace('_', "-").to_ascii_lowercase();
    if l == "zh" || l.starts_with("zh-") {
        if l.contains("hans") {
            return "zh-Hans".into();
        }
        if l.contains("hant") || l.contains("-tw") || l.contains("-hk") || l.contains("-mo") {
            return "zh-Hant".into();
        }
        return "zh-Hans".into();
    }
    let code: String = l.chars().take(2).collect();
    if code.len() == 2 && code.chars().all(|c| c.is_ascii_alphabetic()) {
        code
    } else {
        "en".into()
    }
}

/// Langue en cours (index dans `langs()`). `usize::MAX` = langue par défaut (anglais).
static LANG: AtomicUsize = AtomicUsize::new(usize::MAX);

fn default_lang_index() -> usize {
    langs().iter().position(|(c, _)| *c == "en").unwrap_or(0)
}

fn lang_index() -> usize {
    let i = LANG.load(Ordering::Relaxed);
    if i == usize::MAX { default_lang_index() } else { i }
}

/// "auto" = langue du système (anglais si elle n'est pas proposée).
pub fn set_lang(code: &str) {
    let code = if code == "auto" || code.is_empty() { crate::platform::system_language() } else { code.to_string() };
    let i = langs().iter().position(|(c, _)| *c == code).unwrap_or_else(default_lang_index);
    LANG.store(i, Ordering::Relaxed);
}

/// Code de la langue en cours ("fr", "en"…).
pub fn current_lang() -> &'static str {
    langs()[lang_index()].0
}

/// `code` est une langue déclarée (sans "auto").
pub fn is_supported(code: &str) -> bool {
    langs().iter().any(|(c, _)| *c == code)
}

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n")
}

fn file_table(text: &str) -> HashMap<&'static str, &'static str> {
    let mut map = HashMap::new();
    for line in text.lines().skip(1).filter(|l| !l.trim().is_empty()) {
        let mut it = line.splitn(2, '\t');
        let (Some(en), Some(tr)) = (it.next(), it.next()) else { continue };
        if tr.is_empty() {
            continue;
        }
        let en: &'static str = Box::leak(unescape(en).into_boxed_str());
        let tr: &'static str = Box::leak(unescape(tr).into_boxed_str());
        map.insert(en, tr);
    }
    map
}

fn empty_table() -> &'static HashMap<&'static str, &'static str> {
    static EMPTY: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    EMPTY.get_or_init(HashMap::new)
}

fn all_tables() -> &'static Vec<(&'static str, HashMap<&'static str, &'static str>)> {
    static T: OnceLock<Vec<(&'static str, HashMap<&'static str, &'static str>)>> = OnceLock::new();
    T.get_or_init(|| EMBEDDED.iter().filter(|(c, _)| *c != "en").map(|(c, text)| (*c, file_table(text))).collect())
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    let Some(&(code, _)) = langs().get(lang_index()) else { return empty_table() };
    all_tables().iter().find(|(c, _)| *c == code).map_or_else(empty_table, |(_, m)| m)
}

/// Toutes les traductions connues d'une clé (anglais inclus, dédoublonnées).
pub fn all_translations(key: &'static str) -> Vec<&'static str> {
    let mut out = vec![key];
    for (code, _) in langs() {
        if *code == "en" {
            continue;
        }
        if let Some(val) = all_tables().iter().find(|(c, _)| c == code).and_then(|(_, m)| m.get(key)).copied() {
            if !val.is_empty() && !out.contains(&val) {
                out.push(val);
            }
        }
    }
    out
}

/// Texte traduit (clé = texte anglais). Repli : la clé elle-même.
pub fn tr(key: &'static str) -> &'static str {
    if langs().get(lang_index()).is_some_and(|(c, _)| *c == "en") {
        return key;
    }
    table().get(key).copied().filter(|s| !s.is_empty()).unwrap_or(key)
}

/// Texte traduit avec des trous `{}` remplis dans l'ordre.
pub fn trf(key: &'static str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut parts = tr(key).split("{}");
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
    fn files_match_languages() {
        assert!(is_supported("en"));
        assert_eq!(EMBEDDED.len(), langs().len());
        let mut files: Vec<&str> = EMBEDDED.iter().map(|(c, _)| *c).collect();
        let mut declared: Vec<&str> = langs().iter().map(|(c, _)| *c).collect();
        files.sort_unstable();
        declared.sort_unstable();
        assert_eq!(files, declared, "un fichier i18n/<code>.tsv par langue déclarée");
        for (_, text) in EMBEDDED {
            assert!(text.lines().next().unwrap().starts_with("en\t"), "en-tête en<TAB>nom");
        }
    }

    #[test]
    fn keys_are_unique_and_holes_match() {
        let mut ref_keys: Option<Vec<&str>> = None;
        for (code, text) in EMBEDDED {
            let mut seen = HashMap::new();
            let mut keys = Vec::new();
            for (n, l) in text.lines().enumerate().skip(1).filter(|(_, l)| !l.trim().is_empty()) {
                let cols: Vec<&str> = l.split('\t').collect();
                assert_eq!(cols.len(), 2, "{code} ligne {} : exactement 2 colonnes", n + 1);
                assert!(seen.insert(cols[0], ()).is_none(), "{code} : clé en double : {}", cols[0]);
                keys.push(cols[0]);
                if *code != "en" {
                    assert_eq!(cols[1].matches("{}").count(), cols[0].matches("{}").count(), "{code} ligne {} : trous {{}} différents ({})", n + 1, cols[1]);
                    assert!(!cols[1].is_empty(), "{code} ligne {} : traduction vide ({})", n + 1, cols[0]);
                }
            }
            keys.sort_unstable();
            if let Some(ref expected) = ref_keys {
                assert_eq!(&keys, expected, "{code} : ensemble de clés différent");
            } else {
                ref_keys = Some(keys);
            }
        }
    }

    #[test]
    fn locale_to_language() {
        assert_eq!(code_from_locale("fr-FR"), "fr");
        assert_eq!(code_from_locale("fr_FR"), "fr");
        assert_eq!(code_from_locale("zh"), "zh-Hans");
        assert_eq!(code_from_locale("zh-CN"), "zh-Hans");
        assert_eq!(code_from_locale("zh_CN"), "zh-Hans");
        assert_eq!(code_from_locale("zh-Hans-TW"), "zh-Hans");
        assert_eq!(code_from_locale("zh-Hant-TW"), "zh-Hant");
        assert_eq!(code_from_locale("zh-TW"), "zh-Hant");
        assert_eq!(code_from_locale("zh_TW"), "zh-Hant");
        assert_eq!(code_from_locale("zh_HK"), "zh-Hant");
        assert_eq!(code_from_locale("zh_MO"), "zh-Hant");
        assert_eq!(code_from_locale(""), "en");
    }

    #[test]
    fn all_translations_includes_every_language() {
        let names = all_translations("Traverse Shared");
        assert!(names.contains(&"Traverse Shared"));
        assert!(names.contains(&"Traverse partagé"));
        assert!(names.contains(&"Traverse 共享"));
        let unique: std::collections::HashSet<&str> = names.iter().copied().collect();
        assert_eq!(names.len(), unique.len());
    }

    #[test]
    fn empty_translation_falls_back_to_english_key() {
        let m = file_table("en\tFrançais\nHello\t\nLeft\tGauche\nLine1\\nLine2\tLigne1\\nLigne2\n");
        assert!(!m.contains_key("Hello"));
        assert_eq!(m.get("Left").copied(), Some("Gauche"));
        assert_eq!(m.get("Line1\nLine2").copied(), Some("Ligne1\nLigne2"));
    }

    #[test]
    fn translates_from_english_keys() {
        set_lang("en");
        assert_eq!(tr("Connect"), "Connect");
        assert_eq!(trf("You're controlling {}", &["MacBook"]), "You're controlling MacBook");
        assert_eq!(tr("Untranslated text"), "Untranslated text");

        set_lang("fr");
        assert_eq!(tr("Left"), "Gauche");
        assert_eq!(tr("Connect"), "Connecter");
        assert_eq!(tr("Untranslated text"), "Untranslated text");

        set_lang("zh-Hans");
        assert_eq!(tr("Language"), "语言");
        assert_eq!(tr("Delete"), "删除");
        set_lang("zh-Hant");
        assert_eq!(tr("Delete"), "刪除");
        // Clé de constante / tableau (résolue à la volée, pas au démarrage)
        let key = if true { "Connect" } else { "Left" };
        set_lang("de");
        assert_eq!(tr(key), "Verbinden");

        set_lang("xx");
        assert_eq!(current_lang(), "en");
        assert_eq!(tr("Left"), "Left");
    }
}
