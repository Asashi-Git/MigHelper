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

pub fn nettoyer(ctx: &mut Ctx, root: &Path) {
    let Some(bureau) = sys::known_folder(&sys::FOLDERID_Desktop) else { ctx.log("INFO    : Bureau introuvable"); return; };
    let mut lnk: Vec<PathBuf> = std::fs::read_dir(&bureau).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().map(|e| e.eq_ignore_ascii_case("lnk")).unwrap_or(false)).collect();
    lnk.sort();
    let morts: Vec<(PathBuf, String)> = lnk.iter().filter_map(|l| programme_absent(l).map(|c| (l.clone(), c))).collect();
    ctx.log(&format!("Bureau  : {} raccourci(s), {} vers un programme non installe", lnk.len(), morts.len()));
    if morts.is_empty() { return; }

    let nom = |l: &Path| file_name(l).trim_end_matches(".lnk").trim_end_matches(".LNK").to_string();
    let liste = morts.iter().map(|(l, c)| format!("  » {}   ({})", nom(l), c)).collect::<Vec<_>>().join("\n");
    for (l, c) in &morts { ctx.log(&format!("  {} -> {c} (introuvable)", nom(l))); }
    if dialog::choose("Raccourcis du Bureau", &format!(
        "{} raccourci(s) du Bureau pointent vers un programme qui n'est pas installe sur ce poste\n(icones blanches) :\n{liste}\n\nIls seront DEPLACES (pas supprimes) dans :\n  {}",
        morts.len(), root.join(DOSSIER_RETIRES).display()), Kind::Ask, &["Retirer", "Garder"], 1) != 0
    {
        ctx.log("INFO    : raccourcis gardes (choix du technicien).");
        return;
    }
    let dest = root.join(DOSSIER_RETIRES);
    if let Err(e) = std::fs::create_dir_all(&dest) { ctx.err(&format!("Raccourcis : creation de {} impossible ({e})", dest.display())); return; }
    let (mut ok, mut ko) = (0, 0);
    for (l, _) in &morts {
        let mut cible = dest.join(file_name(l));
        let mut i = 2;
        while cible.exists() { cible = dest.join(format!("{} ({i}).lnk", nom(l))); i += 1; }
        let r = std::fs::rename(l, &cible).or_else(|_| std::fs::copy(l, &cible).and_then(|_| std::fs::remove_file(l)));
        match r {
            Ok(()) => { ok += 1; ctx.ok(&format!("raccourci retire : {}", nom(l))); }
            Err(e) => { ko += 1; ctx.err(&format!("raccourci {} : {e}", nom(l))); }
        }
    }
    ctx.log(&format!("Bureau  : {ok} raccourci(s) retire(s) -> {}{}", dest.display(), if ko > 0 { format!(", {ko} echec(s)") } else { String::new() }));
}
