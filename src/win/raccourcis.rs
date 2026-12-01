//! Raccourcis inutilisables du Bureau : AutoBackup7Pro remet tout le Bureau, y compris les
//! raccourcis de programmes qui ne sont pas installes sur le nouveau poste (icones blanches).
//! Ils sont DEPLACES (jamais supprimes) dans le dossier de sauvegarde, apres confirmation.
//!
//! Retire seulement : raccourci vers un PROGRAMME (.exe, .msc...) sur un disque LOCAL fixe, dont le
//! fichier n'existe pas. Toujours garde : cible illisible, reseau / lecteur reseau, cle USB / CD,
//! documents et dossiers, raccourcis Windows Installer, applications du Store, liens .url.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

use super::sys::{self, wide};
use super::{file_name, Ctx};
use crate::ui::dialog::{self, Kind};
use mighelper_core::raccourci;

/// Sous-dossier du dossier de sauvegarde ou sont ranges les raccourcis retires.
const DOSSIER_RETIRES: &str = "Raccourcis_retires";
const DRIVE_FIXED: u32 = 3;

/// Disque local fixe (C:, D: interne) ? Faux pour reseau, amovible, CD, chemin UNC ou relatif.
fn disque_fixe(chemin: &str) -> bool {
    let b = chemin.as_bytes();
    if b.len() < 3 || b[1] != b':' || !b[0].is_ascii_alphabetic() { return false; }
    let racine = wide(&format!("{}:\\", &chemin[..1]));
    unsafe { GetDriveTypeW(racine.as_ptr()) == DRIVE_FIXED }
}

/// Programme introuvable vise par le raccourci, ou None s'il faut le garder.
fn programme_absent(lnk: &Path) -> Option<String> {
    let c = raccourci::lire(&std::fs::read(lnk).ok()?)?;
    if c.darwin || c.reseau || matches!(c.lecteur, Some(l) if l != DRIVE_FIXED) { return None; }
    let chemin = if c.env { raccourci::developper(&c.chemin, |n| std::env::var(n).ok()) } else { c.chemin.clone() };
    if chemin.contains('%') || !raccourci::est_programme(&chemin) || !disque_fixe(&chemin) || sys::est_reseau(Path::new(&chemin)) { return None; }
    if Path::new(&chemin).exists() { return None; }
    Some(chemin)
}

/// Elements laisses sur le Bureau par la restauration AutoBackup7Pro (noms de son fichier de langue
/// francais) : dossiers "Liste des logiciels installes" / "Liste des imprimantes" et rapport HTML.
fn element_autobackup(p: &Path) -> bool {
    let n = file_name(p).to_lowercase();
    if p.is_dir() {
        n == "liste des imprimantes" || n.starts_with("liste des logiciels install")
    } else {
        n.starts_with("rapport_de_restauration") && (n.ends_with(".html") || n.ends_with(".htm"))
    }
}

/// Deplace `src` dans `dest` (nom libre : "nom (2)..." si deja pris). Fichiers et dossiers.
fn deplacer(src: &Path, dest: &Path) -> std::io::Result<()> {
    let nom = file_name(src);
    let (base, ext) = match (src.is_file(), nom.rfind('.')) { (true, Some(i)) if i > 0 => (nom[..i].to_string(), nom[i..].to_string()), _ => (nom.clone(), String::new()) };
    let mut cible = dest.join(&nom);
    let mut i = 2;
    while cible.exists() { cible = dest.join(format!("{base} ({i}){ext}")); i += 1; }
    std::fs::rename(src, &cible).or_else(|e| if src.is_file() { std::fs::copy(src, &cible).and_then(|_| std::fs::remove_file(src)) } else { Err(e) })
}

pub fn nettoyer(ctx: &mut Ctx, root: &Path) {
    let Some(bureau) = sys::known_folder(&sys::FOLDERID_Desktop) else { ctx.log("INFO    : Bureau introuvable"); return; };
    let mut tout: Vec<PathBuf> = std::fs::read_dir(&bureau).into_iter().flatten().flatten().map(|e| e.path()).collect();
    tout.sort();
    let lnk: Vec<&PathBuf> = tout.iter().filter(|p| p.is_file() && p.extension().map(|e| e.eq_ignore_ascii_case("lnk")).unwrap_or(false)).collect();
    let morts: Vec<(PathBuf, String)> = lnk.iter().filter_map(|l| programme_absent(l).map(|c| ((*l).clone(), c))).collect();
    let ab: Vec<PathBuf> = tout.iter().filter(|p| element_autobackup(p)).cloned().collect();
    ctx.log(&format!("Bureau  : {} raccourci(s), {} vers un programme non installe ; {} element(s) laisse(s) par AutoBackup", lnk.len(), morts.len(), ab.len()));
    if morts.is_empty() && ab.is_empty() { return; }

    let nom = |l: &Path| file_name(l).trim_end_matches(".lnk").trim_end_matches(".LNK").to_string();
    let mut texte = String::new();
    if !morts.is_empty() {
        texte.push_str(&format!("{} raccourci(s) vers un programme qui n'est pas installe sur ce poste (icones blanches) :\n", morts.len()));
        for (l, c) in &morts { texte.push_str(&format!("  » {}   ({})\n", nom(l), c)); ctx.log(&format!("  {} -> {c} (introuvable)", nom(l))); }
        texte.push('\n');
    }
    if !ab.is_empty() {
        texte.push_str("Elements laisses par la restauration AutoBackup7Pro :\n");
        for p in &ab { texte.push_str(&format!("  » {}{}\n", file_name(p), if p.is_dir() { "\\" } else { "" })); }
        texte.push('\n');
    }
    texte.push_str(&format!("Ils seront DEPLACES (pas supprimes) dans :\n  {}", root.join(DOSSIER_RETIRES).display()));
    if dialog::choose("Nettoyage du Bureau", &texte, Kind::Ask, &["Ranger", "Garder"], 1) != 0 {
        ctx.log("INFO    : Bureau laisse tel quel (choix du technicien).");
        return;
    }
    let dest = root.join(DOSSIER_RETIRES);
    if let Err(e) = std::fs::create_dir_all(&dest) { ctx.err(&format!("Bureau : creation de {} impossible ({e})", dest.display())); return; }
    let (mut ok, mut ko) = (0, 0);
    for p in morts.iter().map(|(l, _)| l).chain(ab.iter()) {
        match deplacer(p, &dest) {
            Ok(()) => { ok += 1; ctx.ok(&format!("Bureau : {} range", file_name(p))); }
            Err(e) => { ko += 1; ctx.err(&format!("Bureau : {} -> {e}", file_name(p))); }
        }
    }
    ctx.log(&format!("Bureau  : {ok} element(s) range(s) -> {}{}", dest.display(), if ko > 0 { format!(", {ko} echec(s)") } else { String::new() }));
}
