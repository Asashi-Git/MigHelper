//! PST Outlook : TOUS les PST de la session, sauvegardes par AutoBackup7Pro dans
//! `BACKUP\<date>\<poste>\<session>\archive\OutlookPST` sur le disque de migration, sont envoyes
//! DIRECTEMENT du disque vers le NAS de l'EHPAD (`\\<NAS>\PST\<session>`, adresse du NAS reglable) : aucune copie
//! sur le poste.

use std::path::{Path, PathBuf};

use super::sys::{env, wide};
use super::{file_name, read_text, walk, Ctx};
use crate::ui::dialog::{self, Kind};
use mighelper_core::pst::{self as p, Action, Origine};

/// Partage des PST sur le NAS de l EHPAD (adresse du NAS : reglage, voir `reglages`).
const PARTAGE: &str = "PST";
/// Compte administrateur du NAS utilise pour l'envoi (identite reseau seulement, sans lecteur reseau).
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

/// Sous-dossier du NAS (dans le dossier de session) ou est copie tout le dossier Thunderbird.
const DOSSIER_THUNDERBIRD: &str = "Thunderbird";

/// Fichiers a envoyer : (fichier sur le disque, chemin sur le NAS relatif au dossier de session, taille).
/// - PST de `archive\OutlookPST` (doublons et vides ecartes), a la racine du dossier de session ;
/// - TOUT le dossier `archive\Thunderbird` (structure conservee) dans `Thunderbird\`.
/// Renvoie aussi le dossier `archive` source. None si rien a envoyer (raison dans le journal).
fn pst_de_la_session(ctx: &mut Ctx, o: &Origine) -> Option<(Vec<(PathBuf, String, u64)>, PathBuf)> {
    let t = match trouver(o) {
        Ok(t) => t,
        Err(e) => { ctx.log(&format!("INFO    : PST / Thunderbird non envoyes : {e}.")); return None; }
    };
    ctx.log(&format!("PST     : sauvegarde AutoBackup {} / {} / {}", t.date, t.poste, file_name(&t.dossier)));
    let archive = t.dossier.join("archive");
    let mut liste = Vec::new();

    let mut fichiers: Vec<PathBuf> = Vec::new();
    walk(&archive.join("OutlookPST"), 12, &mut fichiers, &|f: &Path| f.extension().map(|e| e.eq_ignore_ascii_case("pst")).unwrap_or(false));
    fichiers.sort();
    if fichiers.is_empty() { ctx.log("INFO    : aucun PST dans la sauvegarde de cette session."); }
    let infos: Vec<(String, u64)> = fichiers.iter().map(|f| (file_name(f), std::fs::metadata(f).map(|m| m.len()).unwrap_or(0))).collect();
    for a in p::plan_copie(&infos) {
        match a {
            Action::Copier { index, nom } => liste.push((fichiers[index].clone(), nom, infos[index].1)),
            Action::Doublon { index } => ctx.log(&format!("PST     : {} ignore (doublon dans la sauvegarde)", infos[index].0)),
            Action::Vide { index } => ctx.log(&format!("PST     : {} ignore (fichier vide)", infos[index].0)),
        }
    }

    // Thunderbird : tout le dossier, fichiers vides compris (index, reglages...).
    let tb = archive.join("Thunderbird");
    if tb.is_dir() {
        let mut f: Vec<PathBuf> = Vec::new();
        walk(&tb, 40, &mut f, &|_: &Path| true);
        f.sort();
        let mut total = 0u64;
        for x in &f {
            let Ok(rel) = x.strip_prefix(&tb) else { continue };
            let taille = std::fs::metadata(x).map(|m| m.len()).unwrap_or(0);
            total += taille;
            liste.push((x.clone(), format!("{DOSSIER_THUNDERBIRD}\\{}", rel.display()), taille));
        }
        ctx.log(&format!("THUNDERB: {} fichier(s), {} dans la sauvegarde", f.len(), p::taille(total)));
    }
    if liste.is_empty() { ctx.log("INFO    : ni PST ni Thunderbird a envoyer."); return None; }
    Some((liste, archive))
}

/// Fichier du dossier Thunderbird (chemin avec sous-dossiers) plutot qu'un PST.
fn est_thunderbird(nom: &str) -> bool { nom.starts_with(&format!("{DOSSIER_THUNDERBIRD}\\")) }

// ------------------------------- Envoi sur le NAS -------------------------------
//
// Windows n'accepte qu'UN compte par serveur dans une session : si le poste est deja connecte au
// NAS avec le compte de l'utilisateur (lecteurs reseau), une connexion "dsi" serait refusee
// (erreur 1219). L'envoi est donc fait par une copie de MigHelper lancee avec l'identite RESEAU de
// dsi (CreateProcessWithLogonW + LOGON_NETCREDENTIALS_ONLY, equivalent de "runas /netonly") : sa
// connexion au NAS est separee de celle de la session, rien n'est monte ni memorise, et les
// lecteurs de l'utilisateur ne sont pas touches. Le processus enfant ecrit un journal que
// MigHelper affiche au fil de l'eau.

/// Argument du processus d'envoi (identite reseau dsi).
pub const ARG_ENVOI: &str = "--envoyer-pst-nas";

/// Etat renvoye par le processus d'envoi (premiere ligne "ETAT|...").
fn etat_erreur(code: Option<i32>) -> &'static str {
    match code {
        Some(1326) | Some(86) | Some(1327) | Some(1330) | Some(1331) | Some(1909) => "MDP",
        Some(67) => "PARTAGE",
        Some(5) => "DROITS",
        Some(53) | Some(51) | Some(64) | Some(1231) | Some(1203) | Some(121) => "INJOIGNABLE",
        _ => "AUTRE",
    }
}

/// Lance MigHelper avec l'identite reseau de dsi. Renvoie le handle du processus.
fn lancer_netonly(nas: &str, args: &str, mdp: &str) -> Result<windows_sys::Win32::Foundation::HANDLE, String> {
    use windows_sys::Win32::System::Threading::{CreateProcessWithLogonW, CREATE_NO_WINDOW, LOGON_NETCREDENTIALS_ONLY, PROCESS_INFORMATION, STARTUPINFOW};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = wide(&format!("\"{}\" {args}", exe.display()));
    let (u, d, m, app) = (wide(COMPTE_NAS), wide(nas), wide(mdp), wide(&exe.to_string_lossy()));
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let ok = CreateProcessWithLogonW(u.as_ptr(), d.as_ptr(), m.as_ptr(), LOGON_NETCREDENTIALS_ONLY, app.as_ptr(),
            cmd.as_mut_ptr(), CREATE_NO_WINDOW, std::ptr::null(), std::ptr::null(), &si, &mut pi);
        if ok == 0 { return Err(std::io::Error::last_os_error().to_string()); }
        windows_sys::Win32::Foundation::CloseHandle(pi.hThread);
        Ok(pi.hProcess)
    }
}

/// Derniere etape de la restauration : envoie tous les PST de la session, DIRECTEMENT depuis le
/// disque de migration, dans \\<NAS>\PST\<session> (compte dsi, mot de passe demande une fois).
pub fn envoyer_nas(ctx: &mut Ctx, root: &Path) {
    let o = origine(root);
    let Some((pst, local)) = pst_de_la_session(ctx, &o) else { return };
    let session = if o.session.trim().is_empty() { env("USERNAME") } else { o.session.trim().to_string() };
    envoyer(ctx, &pst, &local, &session, false);
}

/// Mode test (`MigHelper.exe --test-pst-nas <dossier> --session <nom> [--conserver]`) : envoie les .pst
/// d'un dossier avec exactement le meme code, puis SUPPRIME du NAS ce qui a ete envoye (sauf `--conserver`).
pub fn tester_nas(ctx: &mut Ctx, dossier: &Path, session: &str, conserver: bool) {
    let mut fichiers: Vec<PathBuf> = Vec::new();
    walk(dossier, 4, &mut fichiers, &|f: &Path| f.extension().map(|e| e.eq_ignore_ascii_case("pst")).unwrap_or(false));
    fichiers.sort();
    let infos: Vec<(String, u64)> = fichiers.iter().map(|f| (file_name(f), std::fs::metadata(f).map(|m| m.len()).unwrap_or(0))).collect();
    let pst: Vec<(PathBuf, String, u64)> = p::plan_copie(&infos).into_iter()
        .filter_map(|a| match a { Action::Copier { index, nom } => Some((fichiers[index].clone(), nom, infos[index].1)), _ => None }).collect();
    if pst.is_empty() { ctx.log(&format!("TEST    : aucun .pst dans {}", dossier.display())); return; }
    envoyer(ctx, &pst, dossier, session, !conserver);
    if conserver { ctx.log("TEST    : fichiers conserves sur le NAS (--conserver)"); }
}

fn envoyer(ctx: &mut Ctx, pst: &[(PathBuf, String, u64)], local: &Path, session: &str, nettoyer: bool) {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    let nas = super::reglages::nas_txt();
    let session: String = session.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let cible = PathBuf::from(format!(r"\\{nas}\{PARTAGE}\{session}"));
    let total: u64 = pst.iter().map(|(_, _, t)| *t).sum();
    let n_tb = pst.iter().filter(|(_, n, _)| est_thunderbird(n)).count();
    let quoi = if n_tb == 0 { format!("{} PST", pst.len()) }
        else if n_tb == pst.len() { format!("dossier Thunderbird ({n_tb} fichiers)") }
        else { format!("{} PST + dossier Thunderbird ({n_tb} fichiers)", pst.len() - n_tb) };
    ctx.log(&format!("NAS     : {quoi}, {} du disque -> {}", p::taille(total), cible.display()));

    // Plan (sans mot de passe) et journal du processus d'envoi.
    let dir = std::env::temp_dir().join("MigHelper");
    let _ = std::fs::create_dir_all(&dir);
    let (fplan, fjournal) = (dir.join("pst_plan.txt"), dir.join("pst_journal.txt"));
    let mut plan = format!("cible={}\nnettoyer={}\n", cible.display(), if nettoyer { 1 } else { 0 });
    for (src, nom, taille) in pst { plan.push_str(&format!("{taille}\t{nom}\t{}\n", src.display())); }
    if let Err(e) = std::fs::write(&fplan, plan) { ctx.err(&format!("NAS : ecriture du plan impossible ({e})")); return; }
    let args = format!("{ARG_ENVOI} \"{}\" --sortie \"{}\"", fplan.display(), fjournal.display());

    let a_la_main = |ctx: &mut Ctx, raison: &str| {
        ctx.log(&format!("A VERIFIER: PST non envoyes sur le NAS ({raison})"));
        ctx.log(&format!("            a copier a la main de {} vers {}", local.display(), cible.display()));
    };
    let corriger = |titre: &str, texte: String| dialog::choose(titre, &texte, Kind::Warn, &["Reessayer", "Passer"], 1) == 0;
    let demande = format!("Envoi des PST de la session sur le NAS :\n  {}\n\n» Mot de passe du compte « {COMPTE_NAS} » du NAS ({nas}) :", cible.display());
    let mut msg = demande.clone();
    // Mot de passe garde en memoire le temps de l'etape (reessais sans le redemander), jamais ecrit.
    let mut mdp: Option<String> = None;
    loop {
        if mdp.is_none() {
            match dialog::saisir_mdp(&format!("NAS - compte {COMPTE_NAS}"), &msg) {
                Some(m) => mdp = Some(m),
                None => { a_la_main(ctx, "annule"); break; }
            }
        }
        let _ = std::fs::remove_file(&fjournal);
        let h = match lancer_netonly(&nas, &args, mdp.as_deref().unwrap_or("")) {
            Ok(h) => h,
            Err(e) => { ctx.err(&format!("NAS : lancement de l'envoi avec le compte {COMPTE_NAS} impossible ({e})")); a_la_main(ctx, "lancement impossible"); break; }
        };
        // Journal du processus d'envoi, affiche au fil de l'eau.
        let mut lu = 0usize;
        let mut etat = String::new();
        let mut lire = |ctx: &mut Ctx, etat: &mut String| {
            let Ok(t) = std::fs::read_to_string(&fjournal) else { return };
            let Some(fin) = t.rfind('\n') else { return };
            if fin + 1 <= lu { return; }
            for l in t[lu..fin].lines() {
                let mut c = l.splitn(2, '|');
                let (k, v) = (c.next().unwrap_or(""), c.next().unwrap_or(""));
                match k {
                    "ETAT" => *etat = v.to_string(),
                    "OK" => ctx.ok(v),
                    "ERREUR" => ctx.err(v),
                    "LOG" => ctx.log(v),
                    _ => {}
                }
            }
            lu = fin + 1;
        };
        loop {
            let fini = unsafe { WaitForSingleObject(h, 500) } == WAIT_OBJECT_0;
            lire(ctx, &mut etat);
            if fini { break; }
        }
        unsafe { CloseHandle(h); }
        let (code, detail) = match etat.split_once('|') { Some((a, b)) => (a.to_string(), b.to_string()), None => (etat.clone(), String::new()) };
        match code.as_str() {
            "OK" => break,
            "MDP" => { mdp = None; msg = format!("[x] Mot de passe refuse par le NAS.\n\n{demande}"); }
            "PARTAGE" => {
                // Un dossier PARTAGE du NAS ne se cree pas depuis Windows (meme en admin) : interface du NAS.
                if corriger("NAS - dossier PST absent", format!(
                    "Le dossier partage « {PARTAGE} » n'existe pas sur le NAS ({nas}).\n\n» Creez-le depuis l'interface d'administration du NAS (dossier partage « {PARTAGE} »).\n» Donnez au compte « {COMPTE_NAS} » les droits LECTURE et ECRITURE dessus.\n» Puis cliquez « Reessayer »."))
                { continue; }
                a_la_main(ctx, &format!("dossier partage {PARTAGE} absent du NAS"));
                break;
            }
            "DROITS" => {
                if corriger("NAS - droits du compte dsi", format!(
                    "Le compte « {COMPTE_NAS} » ne peut pas ecrire dans \\\\{nas}\\{PARTAGE}.\n\n» Sur le NAS, donnez a « {COMPTE_NAS} » les droits LECTURE et ECRITURE\n  sur le dossier partage « {PARTAGE} ».\n» Puis cliquez « Reessayer »."))
                { continue; }
                a_la_main(ctx, &format!("droits du compte {COMPTE_NAS} sur {PARTAGE}"));
                break;
            }
            "INJOIGNABLE" => { a_la_main(ctx, &format!("NAS {nas} injoignable : {detail}")); break; }
            "" => { ctx.err("NAS : l'envoi s'est arrete sans resultat"); a_la_main(ctx, "envoi interrompu"); break; }
            _ => { ctx.err(&format!("NAS : {detail}")); a_la_main(ctx, "erreur d'acces au NAS"); break; }
        }
    }
    drop(mdp);
    let _ = std::fs::remove_file(&fplan);
    let _ = std::fs::remove_file(&fjournal);
}

/// Processus d'envoi (identite reseau dsi) : `--envoyer-pst-nas <plan> --sortie <journal>`.
/// Ecrit "ETAT|..." (acces au NAS) puis le resultat de chaque fichier ("OK|", "ERREUR|", "LOG|").
pub fn executer_envoi(plan: &Path, sortie: &Path) {
    use std::io::Write;
    let Ok(mut j) = std::fs::OpenOptions::new().create(true).append(true).open(sortie) else { return };
    let mut w = |l: String| { let _ = writeln!(j, "{}", l.replace(['\r', '\n'], " ")); let _ = j.flush(); };
    let texte = read_text(plan).unwrap_or_default();
    let mut cible = PathBuf::new();
    let mut nettoyer = false;
    let mut pst: Vec<(PathBuf, String, u64)> = Vec::new();
    for l in texte.lines() {
        if let Some(c) = l.strip_prefix("cible=") { cible = PathBuf::from(c.trim()); continue; }
        if let Some(n) = l.strip_prefix("nettoyer=") { nettoyer = n.trim() == "1"; continue; }
        let c: Vec<&str> = l.splitn(3, '\t').collect();
        if c.len() == 3 { pst.push((PathBuf::from(c[2]), c[1].to_string(), c[0].parse().unwrap_or(0))); }
    }
    if cible.as_os_str().is_empty() || pst.is_empty() { w("ETAT|AUTRE|plan d'envoi vide".into()); return; }

    // Acces au NAS (identifiants dsi) : creation du dossier de la session.
    if let Err(e) = std::fs::create_dir_all(&cible) {
        w(format!("ETAT|{}|{e}", etat_erreur(e.raw_os_error())));
        return;
    }
    w("ETAT|OK".into());

    // PST : un message par fichier (gros fichiers). Thunderbird : beaucoup de petits fichiers,
    // seulement les erreurs et un point d'avancement regulier.
    let (psts, tbs): (Vec<_>, Vec<_>) = pst.iter().partition(|(_, nom, _)| !est_thunderbird(nom));
    let n = psts.len();
    let (mut ok, mut ko) = (0, 0);
    for (k, (f, nom, taille)) in psts.iter().enumerate() {
        let dest = cible.join(nom);
        if std::fs::metadata(&dest).map(|m| m.len() == *taille).unwrap_or(false) { ok += 1; w(format!("OK|NAS {}/{n} : {nom} deja present", k + 1)); continue; }
        w(format!("LOG|NAS {}/{n} : envoi de {nom} ({})...", k + 1, p::taille(*taille)));
        match std::fs::copy(f, &dest) {
            Ok(c) if c == *taille => { ok += 1; w(format!("OK|NAS {}/{n} : {nom}", k + 1)); }
            Ok(c) => { ko += 1; let _ = std::fs::remove_file(&dest); w(format!("ERREUR|NAS {nom} : envoi incomplet ({c} octets sur {taille})")); }
            Err(e) => { ko += 1; let _ = std::fs::remove_file(&dest); w(format!("ERREUR|NAS {nom} : {e}")); }
        }
    }
    if n > 0 { w(format!("LOG|NAS     : {ok} PST envoye(s) dans {}{}", cible.display(), if ko > 0 { format!(", {ko} echec(s)") } else { String::new() })); }

    if !tbs.is_empty() {
        let nt = tbs.len();
        let total: u64 = tbs.iter().map(|(_, _, t)| *t).sum();
        w(format!("LOG|NAS     : envoi du dossier Thunderbird ({nt} fichiers, {}) -> {}", p::taille(total), cible.join(DOSSIER_THUNDERBIRD).display()));
        let (mut tok, mut tko, mut deja) = (0, 0, 0);
        for (k, (f, nom, taille)) in tbs.iter().enumerate() {
            let dest = cible.join(nom);
            if let Some(d) = dest.parent() {
                if let Err(e) = std::fs::create_dir_all(d) { tko += 1; w(format!("ERREUR|Thunderbird {nom} : dossier {e}")); continue; }
            }
            if std::fs::metadata(&dest).map(|m| m.len() == *taille).unwrap_or(false) { tok += 1; deja += 1; }
            else {
                match std::fs::copy(f, &dest) {
                    Ok(c) if c == *taille => tok += 1,
                    Ok(c) => { tko += 1; let _ = std::fs::remove_file(&dest); w(format!("ERREUR|Thunderbird {nom} : envoi incomplet ({c} octets sur {taille})")); }
                    Err(e) => { tko += 1; let _ = std::fs::remove_file(&dest); w(format!("ERREUR|Thunderbird {nom} : {e}")); }
                }
            }
            if (k + 1) % 50 == 0 && k + 1 < nt { w(format!("LOG|Thunderbird : {}/{nt} fichiers...", k + 1)); }
        }
        let d = if deja > 0 { format!(" (dont {deja} deja presents)") } else { String::new() };
        if tko == 0 { w(format!("OK|Thunderbird : {tok}/{nt} fichiers envoyes{d}")); }
        else { w(format!("ERREUR|Thunderbird : {tok}/{nt} fichiers envoyes{d}, {tko} echec(s)")); }
    }
    if nettoyer {
        // Test : relecture de la taille sur le NAS puis suppression de ce qui a ete envoye.
        for (_, nom, taille) in &pst {
            let dest = cible.join(nom);
            match std::fs::metadata(&dest) {
                Ok(m) => w(format!("LOG|TEST    : {nom} present sur le NAS ({} octets, attendu {taille})", m.len())),
                Err(e) => w(format!("LOG|TEST    : {nom} absent du NAS ({e})")),
            }
            match std::fs::remove_file(&dest) {
                Ok(()) => w(format!("LOG|TEST    : {nom} supprime du NAS")),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => w(format!("LOG|TEST    : suppression de {nom} impossible ({e})")),
            }
        }
        // seulement s'il est vide (jamais de suppression recursive sur le NAS)
        match std::fs::remove_dir(&cible) {
            Ok(()) => w(format!("LOG|TEST    : dossier {} supprime", cible.display())),
            Err(e) => w(format!("LOG|TEST    : dossier {} conserve ({e})", cible.display())),
        }
    }
    w("LOG|NAS     : envoi termine (connexion dsi propre a l'envoi, rien de monte sur le poste)".into());
}
