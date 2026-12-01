//! Restauration des PST Outlook : copie de TOUS les PST de la session, sauvegardes par AutoBackup7Pro
//! dans `BACKUP\<date>\<poste>\<session>\archive\OutlookPST`, vers un dossier `PST` du nouveau poste.

use std::path::{Path, PathBuf};

use windows_sys::Win32::NetworkManagement::WNet::{WNetAddConnection2W, WNetCancelConnection2W, NETRESOURCEW, RESOURCETYPE_DISK};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

use super::sys::{self, env, wide};
use super::{file_name, read_text, walk, Ctx};
use crate::ui::dialog::{self, Kind};
use mighelper_core::pst::{self as p, Action, Origine};

/// NAS de l'EHPAD (toujours la meme adresse) et partage des PST.
pub const NAS: &str = "192.168.1.15";
const PARTAGE: &str = "PST";
/// Compte administrateur du NAS utilise pour l'envoi (connexion temporaire, sans lecteur reseau).
const COMPTE_NAS: &str = "dsi";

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

// ------------------------------- Envoi sur le NAS -------------------------------

/// Connexion SMB au partage avec le compte du NAS : sans lettre de lecteur, temporaire (non restauree
/// a l'ouverture de session), identifiants jamais memorises, coupee a la fin de l'envoi. Renvoie le code Windows.
fn connecter(partage: &str, compte: &str, mdp: &str) -> u32 {
    let mut distant = wide(partage);
    let (u, m) = (wide(compte), wide(mdp));
    unsafe {
        let mut r: NETRESOURCEW = std::mem::zeroed();
        r.dwType = RESOURCETYPE_DISK;
        r.lpRemoteName = distant.as_mut_ptr();
        const CONNECT_TEMPORARY: u32 = 4;
        WNetAddConnection2W(&r, m.as_ptr(), u.as_ptr(), CONNECT_TEMPORARY)
    }
}

fn deconnecter(partage: &str) {
    unsafe { WNetCancelConnection2W(wide(partage).as_ptr(), 0, 1); }
}

/// Derniere etape de la restauration : envoie les PST du dossier PST local dans
/// \\192.168.1.15\PST\<session> (compte dsi, mot de passe demande une fois si necessaire).
pub fn envoyer_nas(ctx: &mut Ctx, root: &Path) {
    let local = destination();
    let mut pst: Vec<PathBuf> = std::fs::read_dir(&local).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|f| f.is_file() && f.extension().map(|e| e.eq_ignore_ascii_case("pst")).unwrap_or(false)).collect();
    pst.sort();
    if pst.is_empty() { ctx.log("INFO    : aucun PST a envoyer sur le NAS."); return; }
    let o = origine(root);
    let session = if o.session.trim().is_empty() { env("USERNAME") } else { o.session.trim().to_string() };
    let session: String = session.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let partage = format!(r"\\{NAS}\{PARTAGE}");
    let cible = PathBuf::from(format!(r"{partage}\{session}"));
    let total: u64 = pst.iter().map(|f| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0)).sum();
    ctx.log(&format!("NAS     : {} PST ({}) -> {}", pst.len(), p::taille(total), cible.display()));

    // Acces deja possible (identifiants Windows deja enregistres) : pas de mot de passe.
    let mut connecte = false;
    if std::fs::create_dir_all(&cible).is_err() {
        let a_la_main = |ctx: &mut Ctx, raison: &str| {
            ctx.log(&format!("A VERIFIER: PST non envoyes sur le NAS ({raison})"));
            ctx.log(&format!("            a copier a la main de {} vers {}", local.display(), cible.display()));
        };
        let demande = format!("Envoi des PST de la session sur le NAS :\n  {}\n\n» Mot de passe du compte « {COMPTE_NAS} » du NAS ({NAS}) :", cible.display());
        let mut msg = demande.clone();
        // Mot de passe garde en memoire le temps de l'etape (reessais sans le redemander), jamais ecrit.
        let mut mdp: Option<String> = None;
        loop {
            if mdp.is_none() {
                match dialog::saisir_mdp(&format!("NAS - compte {COMPTE_NAS}"), &msg) {
                    Some(m) => mdp = Some(m),
                    None => { a_la_main(ctx, "annule"); return; }
                }
            }
            let code = connecter(&partage, COMPTE_NAS, mdp.as_deref().unwrap_or(""));
            // Le partage PST absent, ou dsi sans droits : le technicien corrige sur le NAS puis reessaie.
            let corriger = |titre: &str, texte: String| dialog::choose(titre, &texte, Kind::Warn, &["Reessayer", "Passer"], 1) == 0;
            match code {
                0 => {
                    connecte = true;
                    match std::fs::create_dir_all(&cible) {
                        Ok(()) => break,
                        Err(e) => {
                            deconnecter(&partage);
                            connecte = false;
                            if corriger("NAS - droits du compte dsi", format!(
                                "Le compte « {COMPTE_NAS} » ne peut pas ecrire dans \\\\{NAS}\\{PARTAGE} :\n  {e}\n\n» Sur le NAS, donnez a « {COMPTE_NAS} » les droits LECTURE et ECRITURE\n  sur le dossier partage « {PARTAGE} ».\n» Puis cliquez « Reessayer »."))
                            { continue; }
                            a_la_main(ctx, &format!("droits du compte {COMPTE_NAS} sur {PARTAGE}"));
                            return;
                        }
                    }
                }
                86 | 1326 => { mdp = None; msg = format!("[x] Mot de passe refuse par le NAS.\n\n{demande}"); }
                5 => {
                    if corriger("NAS - droits du compte dsi", format!(
                        "Acces refuse au dossier partage \\\\{NAS}\\{PARTAGE} pour le compte « {COMPTE_NAS} ».\n\n» Sur le NAS, donnez a « {COMPTE_NAS} » les droits LECTURE et ECRITURE\n  sur le dossier partage « {PARTAGE} ».\n» Puis cliquez « Reessayer »."))
                    { continue; }
                    a_la_main(ctx, &format!("acces refuse a {PARTAGE} pour {COMPTE_NAS}"));
                    return;
                }
                67 => {
                    // Un dossier PARTAGE du NAS ne se cree pas depuis Windows (meme en admin) : interface du NAS.
                    if corriger("NAS - dossier PST absent", format!(
                        "Le dossier partage « {PARTAGE} » n'existe pas sur le NAS ({NAS}).\n\n» Creez-le depuis l'interface d'administration du NAS (dossier partage « {PARTAGE} »).\n» Donnez au compte « {COMPTE_NAS} » les droits LECTURE et ECRITURE dessus.\n» Puis cliquez « Reessayer »."))
                    { continue; }
                    a_la_main(ctx, &format!("dossier partage {PARTAGE} absent du NAS"));
                    return;
                }
                1219 => {
                    // Une connexion existe deja vers ce NAS avec d'autres identifiants (ex. lecteurs reseau).
                    a_la_main(ctx, &format!("poste deja connecte au NAS {NAS} avec un autre compte, lecteurs reseau ?"));
                    return;
                }
                53 | 1231 | 1203 => { a_la_main(ctx, &format!("NAS {NAS} injoignable, code {code}")); return; }
                c => {
                    ctx.err(&format!("NAS : connexion impossible ({}, code {c})", std::io::Error::from_raw_os_error(c as i32)));
                    a_la_main(ctx, "connexion impossible");
                    return;
                }
            }
        }
    }

    let n = pst.len();
    let (mut ok, mut ko) = (0, 0);
    for (k, f) in pst.iter().enumerate() {
        let nom = file_name(f);
        let taille = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
        let dest = cible.join(&nom);
        if std::fs::metadata(&dest).map(|m| m.len() == taille).unwrap_or(false) { ok += 1; ctx.ok(&format!("NAS {}/{n} : {nom} deja present", k + 1)); continue; }
        ctx.log(&format!("NAS {}/{n} : envoi de {nom} ({})...", k + 1, p::taille(taille)));
        match std::fs::copy(f, &dest) {
            Ok(c) if c == taille => { ok += 1; ctx.ok(&format!("NAS {}/{n} : {nom}", k + 1)); }
            Ok(c) => { ko += 1; let _ = std::fs::remove_file(&dest); ctx.err(&format!("NAS {nom} : envoi incomplet ({c} octets sur {taille})")); }
            Err(e) => { ko += 1; let _ = std::fs::remove_file(&dest); ctx.err(&format!("NAS {nom} : {e}")); }
        }
    }
    if connecte { deconnecter(&partage); }
    ctx.log(&format!("NAS     : {ok} PST envoye(s) dans {}{}", cible.display(), if ko > 0 { format!(", {ko} echec(s)") } else { String::new() }));
}
