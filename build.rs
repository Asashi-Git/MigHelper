// Integre dans l'exe : le manifeste Windows (controles modernes, DPI, execution "asInvoker")
// et l'icone de l'application (mighelper.rc -> assets/mighelper.ico).
fn main() {
    println!("cargo:rerun-if-changed=mighelper.manifest");
    println!("cargo:rerun-if-changed=mighelper.rc");
    println!("cargo:rerun-if-changed=assets/mighelper.ico");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("mighelper.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    }
    if target_os == "windows" {
        embed_resource::compile_for("mighelper.rc", ["MigHelper"], embed_resource::NONE).manifest_optional().unwrap();
    }
}
