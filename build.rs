// Icône de l'exe Windows (carré blanc arrondi + logo).
fn main() {
    println!("cargo:rerun-if-changed=assets/traverse.rc");
    println!("cargo:rerun-if-changed=assets/traverse.ico");
    // Mac : CoreAudio lié « faiblement », pour que Traverse démarre aussi sur les macOS qui
    // n'ont pas encore la capture du son (le partage du son y est simplement désactivé).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,CoreAudio");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let _ = embed_resource::compile("assets/traverse.rc", embed_resource::NONE);
    }
}