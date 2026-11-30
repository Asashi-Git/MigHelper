// Integre dans l'exe : le manifeste Windows (controles modernes, DPI, execution "asInvoker"),
// l'icone de l'application (mighelper.rc -> assets/mighelper.ico) et les drivers d'imprimantes
// (drivers/imprimantes -> paquet compresse, lu par src/win/imprimantes.rs).
#[path = "src/pack.rs"]
#[allow(dead_code)]
mod pack;

use std::path::{Path, PathBuf};

fn fichiers(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    v.sort();
    for p in v {
        if p.is_dir() { fichiers(&p, out); } else { out.push(p); }
    }
}

fn paquet_drivers(racine: &Path, sortie: &Path) {
    let mut liste = Vec::new();
    fichiers(&racine.join("drivers").join("imprimantes"), &mut liste);
    let base = racine.join("drivers").join("imprimantes");
    let mut entrees = Vec::new();
    for f in liste {
        let rel = f.strip_prefix(&base).unwrap().to_string_lossy().replace('\\', "/");
        // le catalogue est integre a part (include_str!)
        if !rel.contains('/') && (rel.eq_ignore_ascii_case("catalogue.txt") || rel.to_lowercase().starts_with("lisezmoi")) { continue; }
        let data = std::fs::read(&f).unwrap_or_else(|e| panic!("lecture {} : {e}", f.display()));
        let z = miniz_oxide::deflate::compress_to_vec(&data, 8);
        entrees.push((rel, data.len() as u64, z));
    }
    let p = pack::ecrire(&entrees);
    if !entrees.is_empty() {
        println!("cargo:warning=drivers d'imprimantes integres : {} fichier(s), {} Ko", entrees.len(), p.len() / 1024);
    }
    std::fs::write(sortie, p).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=mighelper.manifest");
    println!("cargo:rerun-if-changed=mighelper.rc");
    println!("cargo:rerun-if-changed=assets/mighelper.ico");
    println!("cargo:rerun-if-changed=drivers/imprimantes");
    println!("cargo:rerun-if-changed=src/pack.rs");
    let racine = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    paquet_drivers(&racine, &out.join("drivers.pack"));

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        let manifest = racine.join("mighelper.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    }
    if target_os == "windows" {
        embed_resource::compile_for("mighelper.rc", ["MigHelper"], embed_resource::NONE).manifest_optional().unwrap();
    }
}
