// Icône de l'exe Windows (carré blanc arrondi + logo).
fn main() {
    println!("cargo:rerun-if-changed=assets/traverse.rc");
    println!("cargo:rerun-if-changed=assets/traverse.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let _ = embed_resource::compile("assets/traverse.rc", embed_resource::NONE);
    }
}