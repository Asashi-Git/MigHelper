//! Restauration des PST Outlook : copie de TOUS les PST de la session, sauvegardes par AutoBackup7Pro
//! dans `BACKUP\<date>\<poste>\<session>\archive\OutlookPST`, vers un dossier `PST` du nouveau poste.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

use super::sys::{self, env, wide};
use super::{file_name, read_text, walk, Ctx};
use mighelper_core::pst::{self as p, Action, Origine};

/// Sauvegarde AutoBackup de la session trouvee : dossier de session, date et poste.
struct Trouve { dossier: PathBuf, date: String, poste: String }

/// Origine de la sauvegarde MigHelper (origine.txt, sinon nom du dossier et date du rapport).
fn origine(root: &Path) -> Origine {
    let mut o = read_text(&root.join("_restauration").join("origine.txt")).map(|t| Origine::lire(&t)).unwrap_or_default();
    if o.session.is_empty() {
        let n = file_name(root);
        let pre = super::backup::PREFIXE_DOSSIER;
        if n.to_uppercase().starts_with(pre) { o.session = n[pre.len()..].to_string(); }
    }
    if o.date.is_empty() {
        let mut dates: Vec<String> = std::fs::read_dir(root).into_iter().flatten().flatten()
            .filter_map(|e| p::date_rapport(&e.file_name().to_string_lossy())).collect();
        dates.sort();
        if let Some(d) = dates.pop() { o.date = d; }
    }
    o
}

fn sous_dossiers(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

/// Cherche BACKUP\<date>\<poste>\<session>. Sans certitude (poste inconnu et pas de dossier
/// MigHelper de la session dans l'archive AutoBackup), ne choisit rien.
fn trouver(o: &Origine) -> Result<Trouve, String> {
    let sessions = o.sessions();
    if sessions.is_empty() { return Err("nom de session inconnu".into()); }
    let racines = super::autobackup::racines_backup();
    if racines.is_empty() { return Err("aucun dossier BACKUP (lancer MigHelper depuis le disque de migration)".into()); }
    // (poste identique, dossier MigHelper present, date identique, date, chemin, poste)
    let mut c: Vec<(bool, bool, bool, String, PathBuf, String)> = Vec::new();
    for r in &racines {
        for d in sous_dossiers(r) {
            let date = file_name(&d);
            for pc in sous_dossiers(&d) {
                let poste = file_name(&pc);
                for s in &sessions {
                    let dossier = pc.join(s);
                    if !dossier.join("archive").is_dir() { continue; }
                    let marque = sessions.iter().any(|x| dossier.join("archive").join("Desktop").join(format!("{}{x}", super::backup::PREFIXE_DOSSIER)).is_dir());
                    let meme_poste = !o.poste.is_empty() && poste.eq_ignore_ascii_case(&o.poste);
                    c.push((meme_poste, marque, date == o.date, date.clone(), dossier, poste.clone()));
                }
            }
        }
    }
    let total = c.len();
    c.retain(|x| x.0 || x.1);
    c.sort_by(|a, b| (b.0, b.1, b.2, &b.3).cmp(&(a.0, a.1, a.2, &a.3)));
    match c.into_iter().next() {
        Some((_, _, _, date, dossier, poste)) => Ok(Trouve { dossier, date, poste }),
        None if total > 0 => Err(format!("{total} sauvegarde(s) de session « {} » sur le disque, mais aucune ne correspond avec certitude a ce poste", sessions.join(" / "))),
        None => Err(format!("aucune sauvegarde AutoBackup de la session « {} » sur le disque", sessions.join(" / "))),
    }
}

/// Espace libre (octets) du volume de `d`.
fn espace_libre(d: &Path) -> Option<u64> {
    let mut libre = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(wide(&d.to_string_lossy()).as_ptr(), &mut libre, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(libre)
}

/// Dossier de destination : Documents\PST (profil\PST si Documents est dans OneDrive : pas de synchro de Go de PST).
fn destination() -> PathBuf {
    let docs = sys::known_folder(&sys::FOLDERID_Documents).unwrap_or_else(|| PathBuf::from(env("USERPROFILE")).join("Documents"));
    if docs.to_string_lossy().to_lowercase().contains("onedrive") { PathBuf::from(env("USERPROFILE")).join("PST") } else { docs.join("PST") }
}

pub fn restaurer(ctx: &mut Ctx, root: &Path) {
    let o = origine(root);
    let t = match trouver(&o) {
        Ok(t) => t,
        Err(e) => { ctx.log(&format!("INFO    : PST non recuperes : {e}.")); return; }
    };
    ctx.log(&format!("PST     : sauvegarde AutoBackup {} / {} / {}", t.date, t.poste, file_name(&t.dossier)));
    let src = t.dossier.join("archive").join("OutlookPST");
    let mut fichiers: Vec<PathBuf> = Vec::new();
    walk(&src, 12, &mut fichiers, &|f: &Path| f.extension().map(|e| e.eq_ignore_ascii_case("pst")).unwrap_or(false));
    fichiers.sort();
    if fichiers.is_empty() { ctx.log("INFO    : aucun PST dans la sauvegarde de cette session."); return; }

    let infos: Vec<(String, u64)> = fichiers.iter().map(|f| (file_name(f), std::fs::metadata(f).map(|m| m.len()).unwrap_or(0))).collect();
    let plan = p::plan_copie(&infos);
    let dest = destination();
    if let Err(e) = std::fs::create_dir_all(&dest) { ctx.err(&format!("PST : creation de {} impossible ({e})", dest.display())); return; }

    let a_copier: Vec<(usize, String)> = plan.iter().filter_map(|a| match a { Action::Copier { index, nom } => Some((*index, nom.clone())), _ => None }).collect();
    let deja = |i: usize, nom: &str| std::fs::metadata(dest.join(nom)).map(|m| m.len() == infos[i].1).unwrap_or(false);
    let besoin: u64 = a_copier.iter().filter(|(i, n)| !deja(*i, n)).map(|(i, _)| infos[*i].1).sum();
    for a in &plan {
        match a {
            Action::Doublon { index } => ctx.log(&format!("PST     : {} ignore (doublon de la sauvegarde)", infos[*index].0)),
            Action::Vide { index } => ctx.log(&format!("PST     : {} ignore (fichier vide)", infos[*index].0)),
            _ => {}
        }
    }
    ctx.log(&format!("PST     : {} fichier(s), {} a copier -> {}", a_copier.len(), p::taille(besoin), dest.display()));
    if let Some(libre) = espace_libre(&dest) {
        // marge de 2 Go pour le systeme
        if besoin + 2 * 1024 * 1024 * 1024 > libre {
            ctx.err(&format!("PST : espace insuffisant ({} necessaires, {} libres) : copie annulee, PST a recuperer a la main dans {}", p::taille(besoin), p::taille(libre), src.display()));
            return;
        }
    }
    let n = a_copier.len();
    let (mut ok, mut ko) = (0, 0);
    for (k, (i, nom)) in a_copier.iter().enumerate() {
        let (orig, taille) = (&fichiers[*i], infos[*i].1);
        if deja(*i, nom) { ok += 1; ctx.ok(&format!("PST {}/{n} : {nom} deja present", k + 1)); continue; }
        ctx.log(&format!("PST {}/{n} : copie de {nom} ({})...", k + 1, p::taille(taille)));
        let cible = dest.join(nom);
        match std::fs::copy(orig, &cible) {
            Ok(c) if c == taille => { ok += 1; ctx.ok(&format!("PST {}/{n} : {nom}", k + 1)); }
            Ok(c) => { ko += 1; let _ = std::fs::remove_file(&cible); ctx.err(&format!("PST {nom} : copie incomplete ({c} octets sur {taille})")); }
            Err(e) => { ko += 1; let _ = std::fs::remove_file(&cible); ctx.err(&format!("PST {nom} : {e}")); }
        }
    }
    ctx.log(&format!("PST     : {ok} copie(s) dans {}{}", dest.display(), if ko > 0 { format!(", {ko} echec(s)") } else { String::new() }));
}
