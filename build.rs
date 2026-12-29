// Icône de l'exe Windows (carré blanc arrondi + logo) + liste des fichiers de traduction.
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=assets/traverse.rc");
    println!("cargo:rerun-if-changed=assets/traverse.ico");
    println!("cargo:rerun-if-changed=i18n");
    println!("cargo:rerun-if-changed=i18n/langs.tsv");
    let mut files = Vec::new();
    for entry in std::fs::read_dir("i18n").expect("dossier i18n introuvable") {
        let path = entry.expect("entrée i18n").path();
        if path.extension().is_some_and(|e| e == "tsv") && path.file_name().is_some_and(|n| n != "langs.tsv") {
            let code = path.file_stem().unwrap().to_str().unwrap().to_string();
            println!("cargo:rerun-if-changed={}", path.display());
            files.push(code);
        }
    }
    files.sort();
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap().replace('\\', "/");
    let mut src = format!("static LANGS_TSV: &str = include_str!(\"{manifest}/i18n/langs.tsv\");\nstatic EMBEDDED: &[(&str, &str)] = &[\n");
    for code in &files {
        src.push_str(&format!("    ({code:?}, include_str!(\"{manifest}/i18n/{code}.tsv\")),\n"));
    }
    src.push_str("];\n");
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("i18n_embedded.rs");
    std::fs::write(out, src).unwrap();
    // Mac : CoreAudio lié « faiblement », pour que Traverse démarre aussi sur les macOS qui
    // n'ont pas encore la capture du son (le partage du son y est simplement désactivé).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,CoreAudio");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let _ = embed_resource::compile("assets/traverse.rc", embed_resource::NONE);
    }
}
