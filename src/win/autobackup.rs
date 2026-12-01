//! Sauvegarde complete du poste avec Fab's AutoBackup 7 Pro, puis VERIFICATION de cette sauvegarde.
//!
//! AutoBackup7Pro.exe exige les droits administrateur (manifeste "requireAdministrator") :
//! - lancement normal : invite UAC (le technicien peut y saisir le compte dsi) ;
//! - repli "compte dsi" : runas /user:<poste>\dsi (mot de passe saisi par le technicien dans la
//!   console de Windows, jamais vu par l'application), puis confirmation UAC.
//!
//! La verification ne se fie PAS au verdict d'AutoBackup (son rapport dit "terminee" meme quand
//! il a saute le Bureau et les Documents d'un profil) : elle controle le rapport, l'archive
//! (nombre de fichiers et taille par rapport a l'inventaire), et compare un echantillon de
//! fichiers octet par octet avec le poste.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

use super::sys::{self, env, wide};
use super::{file_name, walk, write_txt, Ctx};
use crate::ui::dialog::{self, Kind};
use mighelper_core::autobackup::{self as ab, Inventaire, Rapport};

pub const DOSSIER: &str = "Fab's AutoBackup 7 Pro";
pub const EXE: &str = "AutoBackup7Pro.exe";
pub const PROCESSUS: &str = "autobackup7pro";
/// Compte administrateur local utilise quand l'utilisateur n'a pas les droits.
pub const COMPTE_ADMIN: &str = "dsi";

/// Applications qui gardent des fichiers ouverts (=> fichiers non copies par AutoBackup).
const APPLIS_OUVERTES: [(&str, &str); 14] = [
    ("chrome", "Google Chrome"), ("msedge", "Microsoft Edge"), ("firefox", "Firefox"), ("brave", "Brave"),
    ("opera", "Opera"), ("vivaldi", "Vivaldi"), ("outlook", "Outlook"), ("olk", "Nouveau Outlook"),
    ("thunderbird", "Thunderbird"), ("winword", "Word"), ("excel", "Excel"), ("powerpnt", "PowerPoint"),
    ("acrord32", "Adobe Reader"), ("acrobat", "Adobe Acrobat"),
];

fn exe_dir() -> Option<PathBuf> { std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) }

/// AutoBackup7Pro.exe, a cote de l'application (ou a la racine du disque).
pub fn trouver() -> Option<PathBuf> {
    let d = exe_dir()?;
    let mut c = vec![d.join(DOSSIER).join(EXE)];
    if let Some(root) = d.ancestors().last() { c.push(root.join(DOSSIER).join(EXE)); }
    c.into_iter().find(|p| p.is_file())
}

/// Dossiers BACKUP ou AutoBackup ecrit ses sauvegardes (".\BACKUP" et "<disque>:\BACKUP").
pub fn racines_backup() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    if let Some(d) = exe_dir() {
        v.push(d.join("BACKUP"));
        if let Some(root) = d.ancestors().last() { v.push(root.join("BACKUP")); }
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for p in v { if p.is_dir() && !out.iter().any(|o| super::same_path(o, &p)) { out.push(p); } }
    out
}

// ------------------------------- Lancement -------------------------------
pub enum Lancement {
    /// AutoBackup tourne et affiche sa fenetre.
    Lance,
    /// Invite Windows (UAC) refusee.
    Annule,
    Echec(String),
    /// AutoBackup tourne mais n'affiche aucune fenetre : le cas "rien ne se passe".
    SansFenetre,
}

/// Attend qu'un des processus AutoBackup (hors `avant`) affiche une fenetre.
/// Renvoie (fenetre vue, processus vu).
fn attendre_fenetre(avant: &[u32], secondes: u64) -> (bool, bool) {
    let mut vu = false;
    for _ in 0..secondes * 2 {
        let nouveaux: Vec<u32> = sys::pids(PROCESSUS).into_iter().filter(|p| !avant.contains(p)).collect();
        if !nouveaux.is_empty() { vu = true; }
        if nouveaux.iter().any(|p| sys::fenetre_visible(*p)) { return (true, true); }
        std::thread::sleep(Duration::from_millis(500));
    }
    (false, vu)
}

/// Lancement avec elevation (invite UAC). Detecte une fermeture immediate (droits, erreur)
/// et un AutoBackup qui tourne sans afficher de fenetre.
pub fn lancer(exe: &Path) -> Lancement {
    let dir = exe.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let (f, d, v) = (wide(&exe.to_string_lossy()), wide(&dir), wide("runas"));
    let avant = sys::pids(PROCESSUS);
    unsafe {
        let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOCLOSEPROCESS;
        // Fenetre de MigHelper (au premier plan) : l'invite Windows s'affiche devant au lieu de
        // clignoter discretement dans la barre des taches.
        sei.hwnd = dialog::owner();
        sei.lpVerb = v.as_ptr();
        sei.lpFile = f.as_ptr();
        sei.lpDirectory = d.as_ptr();
        sei.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut sei) == 0 {
            let e = GetLastError();
            if e == ERROR_CANCELLED { return Lancement::Annule; }
            return Lancement::Echec(format!("{} (code {e})", std::io::Error::from_raw_os_error(e as i32)));
        }
        if sei.hProcess.is_null() { return Lancement::Lance; }
        // Un AutoBackup qui se ferme dans les 8 secondes n'a pas pu demarrer correctement.
        let r = WaitForSingleObject(sei.hProcess, 8000);
        let res = if r == WAIT_OBJECT_0 {
            let mut code = 0u32;
            GetExitCodeProcess(sei.hProcess, &mut code);
            Lancement::Echec(format!("AutoBackup7Pro s'est ferme aussitot (code de sortie {code})"))
        } else if attendre_fenetre(&avant, 20).0 {
            Lancement::Lance
        } else {
            Lancement::SansFenetre
        };
        CloseHandle(sei.hProcess);
        res
    }
}

/// Lancement sous le compte dsi : runas (mot de passe saisi par le technicien dans la console
/// Windows) puis "start", qui declenche la confirmation UAC du compte dsi.
pub fn lancer_dsi(exe: &Path) -> Lancement {
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    let dir = exe.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let user = format!("{}\\{}", env("COMPUTERNAME"), COMPTE_ADMIN);
    let cmd = format!("cmd.exe /c start \"\" /d \"{}\" \"{}\"", dir, exe.display());
    let avant = sys::pids(PROCESSUS);
    match Command::new("runas.exe").arg(format!("/user:{user}")).arg(cmd).creation_flags(CREATE_NEW_CONSOLE).status() {
        // runas a demarre cmd ; reste la confirmation UAC du compte dsi (on laisse 90 s).
        Ok(s) if s.success() => match attendre_fenetre(&avant, 90) {
            (true, _) => Lancement::Lance,
            (false, true) => Lancement::SansFenetre,
            (false, false) => Lancement::Echec("AutoBackup7Pro n'a pas demarre (confirmation Windows refusee ou expiree ?)".into()),
        },
        Ok(s) => Lancement::Echec(format!("runas a echoue (code {}) : mot de passe du compte {user} incorrect ?", s.code().unwrap_or(-1))),
        Err(e) => Lancement::Echec(format!("runas introuvable : {e}")),
    }
}

// ------------------------------- Applications ouvertes -------------------------------
/// Demande de fermer les applications qui verrouillent des fichiers (navigateurs, Outlook, Office...).
fn fermer_applis(ctx: &mut Ctx) {
    loop {
        let procs: Vec<&str> = APPLIS_OUVERTES.iter().map(|(p, _)| *p).collect();
        let ouvertes = sys::running(&procs);
        if ouvertes.is_empty() { return; }
        let noms: Vec<&str> = APPLIS_OUVERTES.iter().filter(|(p, _)| ouvertes.iter().any(|o| o == p)).map(|(_, n)| *n).collect();
        let c = dialog::choose("Applications ouvertes", &format!(
            "Ces applications sont ouvertes : {}.\n\nUn fichier ouvert n'est PAS copie par AutoBackup7Pro (ex. une boite Outlook .pst, un document Word en cours). Enregistrez le travail en cours puis fermez-les avant la sauvegarde complete.",
            noms.join(", ")), Kind::Warn, &["C'est ferme, verifier", "Fermer de force", "Continuer quand meme"], 0);
        match c {
            0 => continue,
            1 => {
                if dialog::show("Fermer de force", "Les documents non enregistres dans ces applications seront PERDUS.\n\nFermer de force ?", Kind::Ask) {
                    sys::kill(&procs);
                    std::thread::sleep(Duration::from_secs(3));
                    ctx.log(&format!("Applications fermees de force : {}", noms.join(", ")));
                }
            }
            _ => { ctx.log(&format!("AVERTISSEMENT: applications laissees ouvertes : {}", noms.join(", "))); return; }
        }
    }
}

// ------------------------------- Controles avant lancement -------------------------------
/// Autres sessions ouvertes (ex. "Changer d'utilisateur") : leurs fichiers sont verrouilles,
/// leur profil est charge, et une instance d'AutoBackup peut y tourner.
fn controler_sessions(ctx: &mut Ctx) {
    let moi = env("USERNAME");
    loop {
        let autres: Vec<(String, bool)> = sys::sessions_ouvertes().into_iter().filter(|(n, _)| !n.eq_ignore_ascii_case(&moi)).collect();
        if autres.is_empty() { return; }
        let liste: Vec<String> = autres.iter().map(|(n, a)| format!("    {n}{}", if *a { "" } else { " (session laissée ouverte)" })).collect();
        let c = dialog::choose("Autres sessions ouvertes", &format!(
            "D'autres sessions sont ouvertes sur ce poste :\n{}\n\nLeurs fichiers ouverts ne seront pas copiés et AutoBackup7Pro peut s'y bloquer (cause probable du « rien ne se passe »).\n\nFermez-les : Gestionnaire des tâches (Ctrl+Maj+Échap) > onglet Utilisateurs > clic droit > Se déconnecter.",
            liste.join("\n")), Kind::Warn, &["C'est fait, vérifier", "Continuer quand même"], 1);
        if c == 1 {
            ctx.log(&format!("AVERTISSEMENT: autres sessions laissees ouvertes : {}", autres.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ")));
            return;
        }
    }
}

/// Instance d'AutoBackup7Pro deja en cours (eventuellement dans une autre session).
fn controler_instance(ctx: &mut Ctx) {
    loop {
        if sys::pids(PROCESSUS).is_empty() { return; }
        let c = dialog::choose("AutoBackup7Pro déjà ouvert", "AutoBackup7Pro est déjà en cours d'exécution sur ce poste (peut-être dans une autre session, invisible ici).\n\nUne seconde instance risque de ne pas s'ouvrir. Fermez la première (Gestionnaire des tâches > Détails > AutoBackup7Pro.exe > Fin de tâche, ou en vous déconnectant de l'autre session).",
            Kind::Warn, &["C'est fait, vérifier", "Continuer quand même"], 1);
        if c == 1 { ctx.log("AVERTISSEMENT: une instance d'AutoBackup7Pro etait deja en cours."); return; }
    }
}

/// Bureau / Documents de la session courante rediriges sur le reseau : AutoBackup, lance en
/// administrateur, n'a pas les droits de l'utilisateur sur le partage et saute le dossier.
fn controler_reseau(ctx: &mut Ctx) {
    let mut lignes = Vec::new();
    for (id, nom) in [(&sys::FOLDERID_Desktop, "Bureau"), (&sys::FOLDERID_Documents, "Documents")] {
        if let Some(p) = sys::known_folder(id) {
            if sys::est_reseau(&p) { lignes.push(format!("    {nom} : {}", p.display())); }
        }
    }
    if lignes.is_empty() { return; }
    ctx.log(&format!("AVERTISSEMENT: dossiers rediriges sur le reseau :\n{}", lignes.join("\n")));
    dialog::show("Dossiers sur le réseau", &format!(
        "Pour la session {} :\n{}\n\nCes dossiers ne sont pas sur le poste mais sur un serveur. AutoBackup7Pro, lancé avec un compte administrateur, n'a pas les droits de l'utilisateur sur ce partage : il les saute SANS le signaler (constaté sur PC-ACCUEIL et PSYCHOLOGUE).\n\nVérifiez avec le client si ces données doivent être copiées, ou copiez-les à part.",
        env("USERNAME"), lignes.join("\n")), Kind::Warn);
}

// ------------------------------- Etape complete -------------------------------
/// Fin de sauvegarde d'une session : lancer AutoBackup7Pro, ou sauvegarder d'abord une autre session.
pub fn etape(ctx: &mut Ctx, root: &Path, date: &str) {
    let c = dialog::choose("Session sauvegardée", &format!(
        "La sauvegarde MigHelper de la session « {} » est terminée.\n\nQue faire maintenant ?\n\n» Lancer AutoBackup7Pro : sauvegarde complète du poste (toutes les sessions), puis vérification.\n» Sauvegarder une autre session : un autre utilisateur de ce poste doit d'abord passer par MigHelper.",
        env("USERNAME")), Kind::Ask, &["Lancer AutoBackup7Pro", "Sauvegarder une autre session"], 1);
    if c == 1 {
        ctx.log("INFO    : une autre session doit etre sauvegardee avant AutoBackup7Pro.");
        dialog::show("Sauvegarder une autre session", "Pour sauvegarder la session suivante :\n\n 1) Fermez MigHelper.\n 2) Déconnectez-vous : Démarrer > icône de l'utilisateur > « Se déconnecter ».\n    N'utilisez PAS « Changer d'utilisateur » : la session resterait ouverte (fichiers verrouillés, profil chargé) et perturberait AutoBackup7Pro.\n 3) Ouvrez la session suivante, relancez MigHelper depuis le disque de migration et choisissez « 1. SAUVEGARDER ».\n 4) Sur la DERNIÈRE session, choisissez « Lancer AutoBackup7Pro ».", Kind::Info);
        return;
    }
    sauvegarde_complete(ctx, Some(root), date);
}

/// Sauvegarde complete avec AutoBackup7Pro puis verification. Renvoie le dossier de sauvegarde verifie.
/// Utilisable seule (bouton "a" de l'interface), par exemple depuis la session dsi.
pub fn sauvegarde_complete(ctx: &mut Ctx, root: Option<&Path>, date: &str) -> Option<PathBuf> {
    let Some(exe) = trouver() else {
        ctx.err(&format!("{DOSSIER}\\{EXE} introuvable a cote de l'application"));
        dialog::show("AutoBackup7Pro introuvable", &format!("AutoBackup7Pro n'a pas été trouvé à côté de MigHelper :\n\n    {}\n\nMigHelper doit être lancé depuis le disque de migration.",
            exe_dir().map(|d| d.join(DOSSIER).join(EXE).display().to_string()).unwrap_or_default()), Kind::Error);
        return None;
    };
    controler_instance(ctx);
    controler_sessions(ctx);
    controler_reseau(ctx);
    fermer_applis(ctx);

    let depuis = SystemTime::now() - Duration::from_secs(120);
    let mut dsi = false;
    let mut lancer_maintenant = true;
    let mut dossier: Option<PathBuf> = None;
    loop {
        if lancer_maintenant {
            let suffixe = if dsi { format!(" (compte {COMPTE_ADMIN})") } else { String::new() };
            ctx.log(&format!(">> Lancement d'AutoBackup7Pro{suffixe}..."));
            if dsi {
                dialog::show("Compte dsi", &format!(
                    "Une fenêtre noire va s'ouvrir et demander le mot de passe du compte {COMPTE_ADMIN}.\n\nTapez-le (les caractères ne s'affichent pas) puis Entrée.\nWindows demandera ensuite de confirmer l'ouverture d'AutoBackup7Pro."), Kind::Info);
            }
            match if dsi { lancer_dsi(&exe) } else { lancer(&exe) } {
                Lancement::Lance => ctx.ok("AutoBackup7Pro lance"),
                Lancement::Annule => ctx.log("AVERTISSEMENT: lancement d'AutoBackup7Pro annule (invite Windows refusee)."),
                Lancement::SansFenetre => {
                    ctx.log("A VERIFIER: AutoBackup7Pro tourne mais n'affiche aucune fenetre (le cas \"rien ne se passe\").");
                    let c = dialog::choose("AutoBackup7Pro ne s'affiche pas", &format!(
                        "AutoBackup7Pro est démarré mais n'affiche aucune fenêtre.\n\n» Regardez la barre des tâches : une invite Windows ou AutoBackup peut y clignoter.\n» Sinon, il est bloqué. Solution éprouvée : fermez MigHelper, DÉCONNECTEZ toutes les sessions, ouvrez la session « {COMPTE_ADMIN} », lancez MigHelper depuis le disque et utilisez « [ a ] Lancer AutoBackup7Pro ».\n\nAttendre encore : MigHelper surveille l'apparition de la fenêtre pendant 60 s."),
                        Kind::Warn, &["Attendre encore", "Compte dsi", "Continuer"], 2);
                    match c {
                        0 => {
                            if attendre_fenetre(&[], 60).0 { ctx.ok("fenetre d'AutoBackup7Pro apparue"); }
                            else { ctx.log("A VERIFIER: toujours aucune fenetre d'AutoBackup7Pro."); }
                        }
                        1 => { dsi = true; continue; }
                        _ => {}
                    }
                }
                Lancement::Echec(e) => {
                    ctx.log(&format!("A VERIFIER: AutoBackup7Pro ne s'est pas lance : {e}"));
                    if !dsi && dialog::show("AutoBackup7Pro ne s'est pas lancé", &format!(
                        "{e}\n\nRelancer AutoBackup7Pro avec le compte administrateur « {COMPTE_ADMIN} » ?"), Kind::Ask) {
                        dsi = true;
                        continue;
                    }
                }
            }
        }
        lancer_maintenant = false;

        let c = dialog::choose("Sauvegarde complète en cours", &format!(
            "» Effectuez la sauvegarde complète avec AutoBackup7Pro.\n» Attendez son message « La sauvegarde est terminée ».\n» Cliquez ensuite sur « Poursuivre » : MigHelper vérifiera la sauvegarde.\n\nRelancer   : rouvre AutoBackup7Pro.\nCompte dsi : rouvre AutoBackup7Pro avec le compte « {COMPTE_ADMIN} » (si droits insuffisants).\nPasser     : continuer SANS vérifier (déconseillé)."),
            Kind::Info, &["Poursuivre", "Relancer", "Compte dsi", "Passer"], 0);
        match c {
            1 => { lancer_maintenant = true; continue; }
            2 => { dsi = true; lancer_maintenant = true; continue; }
            3 => {
                if dialog::show("Passer la vérification", "La sauvegarde complète ne sera PAS vérifiée.\n\nNe migrez pas ce poste sans avoir contrôlé vous-même la sauvegarde AutoBackup7Pro.\n\nPasser quand même ?", Kind::Ask) {
                    ctx.log("AVERTISSEMENT: verification de la sauvegarde complete PASSEE par le technicien.");
                    return dossier;
                }
                continue;
            }
            _ => {}
        }
        if !sys::running(&[PROCESSUS]).is_empty()
            && !dialog::show("AutoBackup7Pro encore ouvert", "AutoBackup7Pro est toujours ouvert.\n\nLa sauvegarde est-elle vraiment terminée ?", Kind::Ask) {
            continue;
        }

        ctx.log("Verification de la sauvegarde complete...");
        let v = verifier(ctx, depuis);
        for l in &v.lignes { ctx.log(&format!("  {l}")); }
        // Rapport de verification : a cote de la sauvegarde AutoBackup (il la suit sur le disque)
        // et dans le dossier MigHelper de la session.
        let mut txt = vec![format!("=== Verification de la sauvegarde AutoBackup7Pro - {} ===", sys::now()), format!("Verdict : {}", v.niveau.libelle()), String::new()];
        txt.extend(v.lignes.iter().cloned());
        let nom = format!("_verification_mighelper_{date}.txt");
        let mut ecrits: Vec<PathBuf> = Vec::new();
        for d in [v.dossier.clone(), root.map(Path::to_path_buf)].into_iter().flatten() {
            let f = d.join(&nom);
            if write_txt(&f, &txt.join("\n")).is_ok() { ecrits.push(f); }
        }
        let fichier = ecrits.first().cloned().unwrap_or_else(|| PathBuf::from(&nom));
        if v.dossier.is_some() { dossier = v.dossier.clone(); }

        match v.niveau {
            Niveau::Ok => {
                ctx.ok("SAUVEGARDE COMPLETE VERIFIEE");
                dialog::show("Sauvegarde complète vérifiée", &format!("La sauvegarde AutoBackup7Pro est complète et lisible.\n\n{}", v.resume(&["[ok]"], &fichier)), Kind::Success);
                return dossier;
            }
            Niveau::Attention => {
                ctx.log("AVERTISSEMENT: sauvegarde complete a verifier (voir ci-dessus).");
                let c = dialog::choose("Sauvegarde complète : à vérifier", &format!("La sauvegarde est exploitable mais présente des points d'attention :\n\n{}", v.resume(&["[!]"], &fichier)),
                    Kind::Warn, &["Continuer", "Relancer AutoBackup7Pro"], 0);
                if c == 1 { lancer_maintenant = true; continue; }
                return dossier;
            }
            Niveau::Echec => {
                ctx.err("SAUVEGARDE COMPLETE INCOMPLETE OU CORROMPUE - NE PAS MIGRER CE POSTE");
                let c = dialog::choose("NE PAS MIGRER CE POSTE", &format!("La sauvegarde AutoBackup7Pro est INCOMPLÈTE ou CORROMPUE.\nMigrer ce poste maintenant ferait PERDRE des données.\n\n{}", v.resume(&["[x]", "[!]"], &fichier)),
                    Kind::Error, &["Relancer", "Relancer (compte dsi)", "Ignorer (déconseillé)"], 0);
                match c {
                    0 => { lancer_maintenant = true; continue; }
                    1 => { dsi = true; lancer_maintenant = true; continue; }
                    _ => {
                        if dialog::show("Ignorer l'échec", "Vous confirmez avoir contrôlé vous-même la sauvegarde et accepter le risque de perte de données ?", Kind::Ask) {
                            ctx.log("AVERTISSEMENT: echec de verification IGNORE par le technicien.");
                            return dossier;
                        }
                        continue;
                    }
                }
            }
        }
    }
}

// ------------------------------- Verification -------------------------------
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum Niveau { Ok, Attention, Echec }
impl Niveau {
    fn libelle(self) -> &'static str {
        match self { Niveau::Ok => "OK", Niveau::Attention => "A VERIFIER", Niveau::Echec => "ECHEC - NE PAS MIGRER" }
    }
}

pub struct Verdict {
    pub niveau: Niveau,
    pub lignes: Vec<String>,
    /// Dossier de sauvegarde verifie (BACKUP\<date>\<POSTE>).
    pub dossier: Option<PathBuf>,
}

impl Verdict {
    /// Resume pour un dialogue : emplacement de la sauvegarde, lignes portant l'un des marqueurs,
    /// puis renvoi vers le fichier de detail.
    pub fn resume(&self, marqueurs: &[&str], detail: &Path) -> String {
        let mut out: Vec<String> = Vec::new();
        if let Some(s) = self.lignes.iter().find(|l| l.trim_start().starts_with("Sauvegarde :")) { out.push(format!("» {}", s.trim())); out.push(String::new()); }
        out.extend(self.lignes.iter().filter(|l| marqueurs.iter().any(|m| l.starts_with(m))).cloned());
        out.push(String::new());
        out.push(format!("Détail complet : {}", detail.display()));
        out.join("\n")
    }
}

struct V { niveau: Niveau, lignes: Vec<String> }
impl V {
    fn ok(&mut self, s: String) { self.lignes.push(format!("[ok] {s}")); }
    fn attention(&mut self, s: String) { self.lignes.push(format!("[!] {s}")); if self.niveau < Niveau::Attention { self.niveau = Niveau::Attention; } }
    fn echec(&mut self, s: String) { self.lignes.push(format!("[x] {s}")); self.niveau = Niveau::Echec; }
    fn info(&mut self, s: String) { self.lignes.push(format!("    {s}")); }
}

fn modif(p: &Path) -> Option<SystemTime> { std::fs::metadata(p).and_then(|m| m.modified()).ok() }

/// Dossier de sauvegarde de CE poste le plus recent, dont le rapport date d'apres `depuis`.
fn trouver_sauvegarde(depuis: SystemTime) -> (Option<(PathBuf, PathBuf)>, Option<PathBuf>) {
    let poste = env("COMPUTERNAME");
    let mut best: Option<(SystemTime, PathBuf, PathBuf)> = None;
    let mut ancienne: Option<(SystemTime, PathBuf)> = None;
    for root in racines_backup() {
        for jour in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let pc = jour.path().join(&poste);
            if !pc.is_dir() { continue; }
            for f in std::fs::read_dir(&pc).into_iter().flatten().flatten() {
                let n = f.file_name().to_string_lossy().to_lowercase();
                if !(n.starts_with("rapport") && (n.ends_with(".htm") || n.ends_with(".html"))) { continue; }
                let Some(t) = modif(&f.path()) else { continue };
                if t >= depuis {
                    if best.as_ref().map(|b| t > b.0).unwrap_or(true) { best = Some((t, pc.clone(), f.path())); }
                } else if ancienne.as_ref().map(|a| t > a.0).unwrap_or(true) {
                    ancienne = Some((t, pc.clone()));
                }
            }
        }
    }
    (best.map(|(_, pc, r)| (pc, r)), ancienne.map(|(_, p)| p))
}

fn taille_txt(o: u64) -> String {
    let f = o as f64;
    if f >= 1073741824.0 { format!("{:.2} Go", f / 1073741824.0) }
    else if f >= 1048576.0 { format!("{:.1} Mo", f / 1048576.0) }
    else if f >= 1024.0 { format!("{:.0} Ko", f / 1024.0) }
    else { format!("{o} octets") }
}

/// Fichiers d'un dossier : liste + taille totale. None si illisible.
/// `utiles` : ignore desktop.ini / thumbs.db (pour juger si un dossier source est "vide").
fn lister(dir: &Path, utiles: bool) -> Option<(Vec<PathBuf>, u64)> {
    std::fs::read_dir(dir).ok()?;
    let mut v = Vec::new();
    walk(dir, 64, &mut v, &|p: &Path| {
        if !utiles { return true; }
        let n = file_name(p).to_lowercase();
        n != "desktop.ini" && n != "thumbs.db"
    });
    let total = v.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
    Some((v, total))
}

/// Fichiers verrouilles sans importance (fichiers temporaires d'Office, verrous).
fn negligeable(chemin: &str) -> bool {
    let n = chemin.rsplit('\\').next().unwrap_or("").to_lowercase();
    n.starts_with("~$") || n.ends_with(".tmp") || n.ends_with(".lock") || n.ends_with(".lck")
}

fn identiques(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (mut fa, mut fb) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut ba, mut bb) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        let na = fa.read(&mut ba)?;
        let mut nb = 0;
        while nb < na { let k = fb.read(&mut bb[nb..na])?; if k == 0 { break; } nb += k; }
        if na != nb || ba[..na] != bb[..nb] { return Ok(false); }
        if na == 0 { return Ok(fb.read(&mut bb[..1])? == 0); }
    }
}

/// Echantillon : relit des fichiers de l'archive (lisibilite) et les compare au poste quand
/// le fichier source n'a pas change depuis la sauvegarde (meme taille, meme date).
fn echantillon(v: &mut V, qui: &str, archive: &[PathBuf], arch_dir: &Path, source: Option<&Path>) {
    const MAX: usize = 16;
    const MAX_OCTETS: u64 = 64 << 20;
    if archive.is_empty() { return; }
    let pas = (archive.len() / MAX).max(1);
    let (mut compares, mut relus, mut differents, mut illisibles) = (0, 0, Vec::new(), Vec::new());
    for f in archive.iter().step_by(pas).take(MAX) {
        let Ok(ma) = std::fs::metadata(f) else { illisibles.push(file_name(f)); continue };
        if ma.len() > MAX_OCTETS { continue; }
        // 1) lisibilite de la copie
        match std::fs::File::open(f).and_then(|mut h| std::io::copy(&mut h, &mut std::io::sink())) {
            Ok(n) if n == ma.len() => relus += 1,
            _ => { illisibles.push(file_name(f)); continue; }
        }
        // 2) comparaison avec l'original si inchange
        let Some(src_dir) = source else { continue };
        let Ok(rel) = f.strip_prefix(arch_dir) else { continue };
        let src = src_dir.join(rel);
        let Ok(ms) = std::fs::metadata(&src) else { continue };
        let meme_date = match (ms.modified(), ma.modified()) {
            (Ok(a), Ok(b)) => a.duration_since(b).unwrap_or_else(|e| e.duration()) <= Duration::from_secs(2),
            _ => false,
        };
        if !meme_date { continue; }
        match identiques(&src, f) {
            Ok(true) => compares += 1,
            Ok(false) => differents.push(file_name(f)),
            Err(_) => {}
        }
    }
    if !illisibles.is_empty() { v.echec(format!("{qui} : {} fichier(s) ILLISIBLE(S) dans la sauvegarde : {}", illisibles.len(), illisibles.iter().take(5).cloned().collect::<Vec<_>>().join(", "))); }
    if !differents.is_empty() { v.echec(format!("{qui} : {} fichier(s) CORROMPU(S) (contenu different de l'original) : {}", differents.len(), differents.iter().take(5).cloned().collect::<Vec<_>>().join(", "))); }
    if illisibles.is_empty() && differents.is_empty() && relus > 0 {
        if compares > 0 { v.ok(format!("{qui} : {relus} fichier(s) relus, {compares} compare(s) octet par octet avec le poste : identiques")); }
        else { v.info(format!("{qui} : {relus} fichier(s) de l'archive relus sans erreur")); }
    }
}

/// Controle d'un dossier (Bureau ou Documents) d'un utilisateur.
fn controler(v: &mut V, r: &Rapport, user: &str, libelle: &str, inv: Option<&Inventaire>, source: Option<PathBuf>, arch_dir: PathBuf, comparer: bool) {
    let qui = format!("{user} / {libelle}");
    let src_liste = if comparer { source.as_ref().and_then(|s| lister(s, true)) } else { None };
    match inv {
        None => {
            // Cas terrain : AutoBackup a saute ce dossier sans le signaler. Cause constatee :
            // dossier redirige sur un partage reseau, inaccessible au compte administrateur.
            if let Some(s) = source.as_deref().filter(|s| comparer && sys::est_reseau(s)) {
                v.echec(format!("{qui} : NON SAUVEGARDE - dossier sur le reseau ({}) : AutoBackup, lance en administrateur, n'y a pas acces", s.display()));
                return;
            }
            match &src_liste {
                Some((l, _)) if l.is_empty() => v.attention(format!("{qui} : absent du rapport d'AutoBackup (dossier vide sur le poste)")),
                Some((l, o)) => v.echec(format!("{qui} : NON SAUVEGARDE par AutoBackup alors que le poste contient {} fichier(s) ({})", l.len(), taille_txt(*o))),
                None => v.echec(format!("{qui} : NON SAUVEGARDE (absent du rapport d'AutoBackup)")),
            }
        }
        Some(Inventaire::Vide) => match &src_liste {
            Some((l, o)) if !l.is_empty() => v.echec(format!("{qui} : AutoBackup n'a rien copie alors que le poste contient {} fichier(s) ({})", l.len(), taille_txt(*o))),
            _ => v.ok(format!("{qui} : vide")),
        },
        Some(Inventaire::Fichiers { n, octets }) => {
            let racine = source.as_ref().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let echecs = if racine.is_empty() { Vec::new() } else { r.echecs_sous(user, &racine) };
            let (graves, minimes): (Vec<&ab::Erreur>, Vec<&ab::Erreur>) =
                echecs.iter().copied().partition(|e: &&ab::Erreur| !negligeable(e.chemin.as_deref().unwrap_or("")));
            let echec_octets: u64 = echecs.iter().map(|e| e.octets).sum();
            let Some((liste, total)) = lister(&arch_dir, false) else {
                v.echec(format!("{qui} : dossier ABSENT de la sauvegarde ({n} fichier(s) attendus)"));
                return;
            };
            // Constat terrain : une archive complete contient exactement le nombre annonce.
            let copie = liste.len() as u64;
            if copie + (echecs.len() as u64) < *n {
                v.echec(format!("{qui} : INCOMPLET - {copie} fichier(s) sur {n} ({} sur {})", taille_txt(total), taille_txt(*octets)));
            } else if (total + echec_octets) as f64 + 1048576.0 < *octets as f64 * 0.985 {
                v.echec(format!("{qui} : taille INCOMPLETE - {} sur {} attendus", taille_txt(total), taille_txt(*octets)));
            } else {
                v.ok(format!("{qui} : {copie} fichier(s), {}", taille_txt(total)));
            }
            if !graves.is_empty() {
                let noms: Vec<String> = graves.iter().take(5).map(|e| e.chemin.as_deref().unwrap_or("?").rsplit('\\').next().unwrap_or("?").to_string()).collect();
                v.echec(format!("{qui} : {} fichier(s) NON COPIE(S) (ouverts pendant la sauvegarde ?) : {}", graves.len(), noms.join(", ")));
            }
            if !minimes.is_empty() { v.info(format!("{qui} : {} fichier(s) temporaire(s) non copie(s) (sans importance)", minimes.len())); }
            echantillon(v, &qui, &liste, &arch_dir, if comparer { source.as_deref() } else { None });
        }
    }
}

/// Profils reels du poste (comptes locaux ou de domaine) : noms des dossiers de profil.
fn profils_du_poste() -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\ProfileList") {
        for sid in k.enum_keys().flatten() {
            if !sid.starts_with("S-1-5-21-") { continue; }
            if let Ok(p) = k.open_subkey(&sid).and_then(|s| s.get_value::<String, _>("ProfileImagePath")) {
                let p = PathBuf::from(p);
                if p.is_dir() { v.push(file_name(&p)); }
            }
        }
    }
    v.sort_by_key(|s| s.to_lowercase());
    v
}

pub fn verifier(ctx: &mut Ctx, depuis: SystemTime) -> Verdict {
    let mut v = V { niveau: Niveau::Ok, lignes: Vec::new() };
    let racines = racines_backup();
    let (trouve, ancienne) = trouver_sauvegarde(depuis);
    let Some((pc, rapport_html)) = trouve else {
        v.echec(format!("Aucune sauvegarde AutoBackup de ce poste ({}) depuis le lancement.", env("COMPUTERNAME")));
        if racines.is_empty() { v.info("Dossier BACKUP introuvable a cote de l'application.".into()); }
        for r in &racines { v.info(format!("Cherche dans : {}", r.display())); }
        if let Some(a) = ancienne { v.info(format!("Derniere sauvegarde trouvee (plus ancienne) : {}", a.display())); }
        return Verdict { niveau: v.niveau, lignes: v.lignes, dossier: None };
    };
    verifier_dossier(ctx, &pc, &rapport_html, v)
}

/// Rapport AutoBackup le plus recent d'un dossier de poste (BACKUP\<date>\<POSTE>).
pub fn rapport_dans(pc: &Path) -> Option<PathBuf> {
    std::fs::read_dir(pc).ok()?.flatten().map(|e| e.path())
        .filter(|p| { let n = file_name(p).to_lowercase(); n.starts_with("rapport") && (n.ends_with(".htm") || n.ends_with(".html")) })
        .max_by_key(|p| modif(p))
}

/// Verification d'un dossier de sauvegarde donne (utilisable hors du flux : ligne de commande).
pub fn verifier_chemin(ctx: &mut Ctx, pc: &Path) -> Verdict {
    let mut v = V { niveau: Niveau::Ok, lignes: Vec::new() };
    match rapport_dans(pc) {
        Some(r) => verifier_dossier(ctx, pc, &r, v),
        None => { v.echec(format!("Aucun rapport AutoBackup (Rapport_*.htm) dans {}", pc.display())); Verdict { niveau: v.niveau, lignes: v.lignes, dossier: None } }
    }
}

fn verifier_dossier(ctx: &mut Ctx, pc: &Path, rapport_html: &Path, mut v: V) -> Verdict {
    v.info(format!("Sauvegarde : {}", pc.display()));
    ctx.log(&format!("  sauvegarde : {}", pc.display()));

    let html = match std::fs::read(rapport_html) { Ok(b) => String::from_utf8_lossy(&b).into_owned(), Err(e) => {
        v.echec(format!("Rapport d'AutoBackup illisible : {e}"));
        return Verdict { niveau: v.niveau, lignes: v.lignes, dossier: None };
    } };
    let r = ab::analyser(&html);
    if r.annule { v.echec("Sauvegarde ANNULEE dans AutoBackup7Pro".into()); }
    else if !r.termine { v.echec("AutoBackup7Pro n'a pas termine la sauvegarde (interrompue ?)".into()); }
    else { v.ok(format!("AutoBackup7Pro a termine ({} - rapport {})", r.debut.as_deref().unwrap_or("?"), file_name(&rapport_html))); }

    let users: Vec<&ab::Utilisateur> = r.utilisateurs.iter().filter(|u| !u.nom.eq_ignore_ascii_case("Public")).collect();
    if users.is_empty() { v.echec("Aucun profil utilisateur dans la sauvegarde".into()); }
    // Comparaison avec le poste seulement si la sauvegarde est celle de CE poste.
    let meme_poste = file_name(pc).eq_ignore_ascii_case(&env("COMPUTERNAME"));
    if !meme_poste { v.info("Sauvegarde d'un autre poste : pas de comparaison avec les fichiers de ce poste".into()); }
    let profils = if meme_poste { profils_du_poste() } else { Vec::new() };
    let base = PathBuf::from(env("SystemDrive") + "\\Users");
    for u in &users {
        ctx.log(&format!("  controle du profil {}...", u.nom));
        let arch = pc.join(&u.nom).join("archive");
        // Chemins source : ceux du rapport, sinon les dossiers reels (eventuellement rediriges)
        // pour l'utilisateur courant, sinon l'emplacement standard du profil.
        let courant = u.nom.eq_ignore_ascii_case(&env("USERNAME"));
        let defaut = |id: &windows_sys::core::GUID, sub: &str| {
            let reel = if courant { sys::known_folder(id) } else { None };
            reel.unwrap_or_else(|| base.join(&u.nom).join(sub))
        };
        let bureau_src = Some(u.bureau_source.clone().map(PathBuf::from).unwrap_or_else(|| defaut(&sys::FOLDERID_Desktop, "Desktop")));
        let docs_src = Some(u.documents_source.clone().map(PathBuf::from).unwrap_or_else(|| defaut(&sys::FOLDERID_Documents, "Documents")));
        controler(&mut v, &r, &u.nom, "Bureau", u.bureau.as_ref(), bureau_src, arch.join("Desktop"), meme_poste);
        controler(&mut v, &r, &u.nom, "Documents", u.documents.as_ref(), docs_src, arch.join("Documents"), meme_poste);
    }
    // Profils du poste absents de la sauvegarde
    for p in &profils {
        if users.iter().any(|u| u.nom.eq_ignore_ascii_case(p)) { continue; }
        if p.eq_ignore_ascii_case(COMPTE_ADMIN) { v.info(format!("Profil {p} (compte d'administration) non sauvegarde")); }
        else { v.attention(format!("Profil {p} present sur le poste mais ABSENT de la sauvegarde")); }
    }
    // Autres erreurs de copie (hors Bureau / Documents : profils de navigateurs, AppData, reseau...)
    let autres = r.erreurs.iter().filter(|e| !e.texte.to_lowercase().contains("annul")).count();
    if autres > 0 {
        let reseau = r.erreurs.iter().filter(|e| e.texte.to_lowercase().contains("acc\u{e8}s refus") || e.texte.to_lowercase().contains("acces refus")).count();
        v.info(format!("{autres} erreur(s) de copie au total dans le rapport{}", if reseau > 0 { format!(" dont {reseau} acces refuse(s) (partages reseau)") } else { String::new() }));
    }
    Verdict { niveau: v.niveau, lignes: v.lignes, dossier: Some(pc.to_path_buf()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ecrire(p: &Path, contenu: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, contenu).unwrap();
    }

    #[test]
    fn verification_sauvegarde_synthetique() {
        let base = std::env::temp_dir().join(format!("mighelper_ab_test_{}", std::process::id()));
        let pc = base.join("BACKUP").join("2026-01-01").join("AUTRE-POSTE");
        // alice : complete (2 fichiers annonces, 2 copies)
        ecrire(&pc.join("alice/archive/Desktop/a.txt"), "hello");
        ecrire(&pc.join("alice/archive/Desktop/sous/b.txt"), "world");
        // carol : incomplete (5 annonces, 1 copie)
        ecrire(&pc.join("carol/archive/Desktop/c.txt"), "x");
        let lignes = [
            r#"01/01/2026 10:00:00 : Création d'un cliché VSS (C:\)"#,
            "01/01/2026 10:00:01 : Traitement de : alice",
            r#"01/01/2026 10:00:01 : alice : Bureau ("C:\Users\alice\Desktop") : 2 Fichiers (*.*) - 10 bytes"#,
            "01/01/2026 10:00:01 : alice : Mes documents : Pas de fichier à copier",
            "01/01/2026 10:00:02 : Traitement de : bob (Compte Microsoft associé : )",
            "01/01/2026 10:00:03 : Traitement de : carol",
            r#"01/01/2026 10:00:03 : carol : Bureau ("C:\Users\carol\Desktop") : 5 Fichiers (*.*) - 1 KB"#,
            "01/01/2026 10:00:03 : carol : Mes documents : Pas de fichier à copier",
            "01/01/2026 10:00:04 : Traitement de : Public",
            "01/01/2026 10:05:00 : La sauvegarde est terminée!",
        ];
        let html: String = lignes.iter().map(|l| format!("<tr>\n<td bgcolor=\"#FFFFFF\">{l}</td>\n</tr>\n")).collect();
        ecrire(&pc.join("Rapport_de_sauvegarde_-_01.01.2026_-_10.05.00.htm"), &html);

        let mut ctx = Ctx::new(Box::new(|_| {}));
        let v = verifier_chemin(&mut ctx, &pc);
        let _ = std::fs::remove_dir_all(&base);
        let tout = v.lignes.join("\n");
        println!("{tout}");
        assert!(v.niveau == Niveau::Echec);
        assert!(tout.contains("[ok] alice / Bureau : 2 fichier(s)"), "{tout}");
        assert!(tout.contains("[ok] alice / Documents : vide"), "{tout}");
        assert!(tout.contains("[x] bob / Bureau : NON SAUVEGARDE"), "{tout}");
        assert!(tout.contains("[x] bob / Documents : NON SAUVEGARDE"), "{tout}");
        assert!(tout.contains("[x] carol / Bureau : INCOMPLET - 1 fichier(s) sur 5"), "{tout}");
        assert!(!tout.contains("Public"), "{tout}");
    }
}
