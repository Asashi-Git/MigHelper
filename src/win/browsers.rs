//! Detection des navigateurs (memes chemins que le script PowerShell) et ecriture des favoris Chromium.

use std::path::{Path, PathBuf};

use super::sys::{self, env};
use super::Ctx;
use mighelper_core::{chromium, model::Node};

pub struct Nav {
    pub nom: &'static str,
    pub chromium: bool,
    pub proc_name: &'static str,
    /// Sous-dossier du profil par defaut ("Default") ; vide pour Opera/Firefox (profil = racine).
    pub profile_sub: &'static str,
    pub user_data: PathBuf,
    pub exe: Option<PathBuf>,
    pub url: &'static str,
}

/// Noms de processus des navigateurs geres.
pub const PROCS: [&str; 6] = ["chrome", "msedge", "brave", "vivaldi", "opera", "firefox"];

fn first_existing(c: &[String]) -> Option<PathBuf> {
    c.iter().map(PathBuf::from).find(|p| !p.as_os_str().is_empty() && p.is_file())
}

pub fn all() -> Vec<Nav> {
    let la = env("LOCALAPPDATA");
    let ad = env("APPDATA");
    let pf = env("ProgramFiles");
    let pf86 = env("ProgramFiles(x86)");
    let p = |s: String| s;
    vec![
        Nav { nom: "Chrome", chromium: true, proc_name: "chrome", profile_sub: "Default", user_data: format!("{la}\\Google\\Chrome\\User Data").into(),
              exe: first_existing(&[p(format!("{pf}\\Google\\Chrome\\Application\\chrome.exe")), format!("{pf86}\\Google\\Chrome\\Application\\chrome.exe"), format!("{la}\\Google\\Chrome\\Application\\chrome.exe")]),
              url: "chrome://password-manager/passwords" },
        Nav { nom: "Edge", chromium: true, proc_name: "msedge", profile_sub: "Default", user_data: format!("{la}\\Microsoft\\Edge\\User Data").into(),
              exe: first_existing(&[format!("{pf86}\\Microsoft\\Edge\\Application\\msedge.exe"), format!("{pf}\\Microsoft\\Edge\\Application\\msedge.exe")]),
              url: "edge://settings/passwords" },
        Nav { nom: "Brave", chromium: true, proc_name: "brave", profile_sub: "Default", user_data: format!("{la}\\BraveSoftware\\Brave-Browser\\User Data").into(),
              exe: first_existing(&[format!("{pf}\\BraveSoftware\\Brave-Browser\\Application\\brave.exe"), format!("{pf86}\\BraveSoftware\\Brave-Browser\\Application\\brave.exe"), format!("{la}\\BraveSoftware\\Brave-Browser\\Application\\brave.exe")]),
              url: "brave://password-manager/passwords" },
        Nav { nom: "Chromium", chromium: true, proc_name: "chrome", profile_sub: "Default", user_data: format!("{la}\\Chromium\\User Data").into(),
              exe: first_existing(&[format!("{la}\\Chromium\\Application\\chrome.exe"), format!("{pf}\\Chromium\\Application\\chrome.exe"), format!("{pf86}\\Chromium\\Application\\chrome.exe")]),
              url: "chrome://password-manager/passwords" },
        Nav { nom: "Vivaldi", chromium: true, proc_name: "vivaldi", profile_sub: "Default", user_data: format!("{la}\\Vivaldi\\User Data").into(),
              exe: first_existing(&[format!("{la}\\Vivaldi\\Application\\vivaldi.exe"), format!("{pf}\\Vivaldi\\Application\\vivaldi.exe")]),
              url: "chrome://settings/passwords" },
        Nav { nom: "Opera", chromium: true, proc_name: "opera", profile_sub: "", user_data: format!("{ad}\\Opera Software\\Opera Stable").into(),
              exe: first_existing(&[format!("{la}\\Programs\\Opera\\opera.exe"), format!("{pf}\\Opera\\opera.exe"), format!("{pf86}\\Opera\\opera.exe")]),
              url: "opera://settings/passwords" },
        Nav { nom: "Opera GX", chromium: true, proc_name: "opera", profile_sub: "", user_data: format!("{ad}\\Opera Software\\Opera GX Stable").into(),
              exe: first_existing(&[format!("{la}\\Programs\\Opera GX\\opera.exe"), format!("{pf}\\Opera GX\\opera.exe")]),
              url: "opera://settings/passwords" },
        Nav { nom: "Firefox", chromium: false, proc_name: "firefox", profile_sub: "", user_data: format!("{ad}\\Mozilla\\Firefox\\Profiles").into(),
              exe: first_existing(&[format!("{pf}\\Mozilla Firefox\\firefox.exe"), format!("{pf86}\\Mozilla Firefox\\firefox.exe")]),
              url: "about:logins" },
    ]
}

pub fn installed() -> Vec<Nav> { all().into_iter().filter(|n| n.user_data.is_dir()).collect() }

/// Ouvre la page des mots de passe du navigateur (nouvelle fenetre pour les Chromium).
pub fn open_passwords(n: &Nav) {
    if let Some(exe) = &n.exe {
        let ok = if n.chromium { sys::spawn(exe, &["--new-window", n.url]) } else { sys::spawn(exe, &[n.url]) };
        if !ok { sys::spawn(exe, &[]); }
    }
}

/// Profils reels d'un navigateur Chromium (Default, Profile 1, ...), reperes par leur fichier Preferences.
pub fn chromium_profiles(n: &Nav) -> Vec<PathBuf> {
    if n.profile_sub.is_empty() {
        return if n.user_data.join("Preferences").is_file() { vec![n.user_data.clone()] } else { vec![] };
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(&n.user_data).into_iter().flatten().flatten()
        .filter(|e| e.path().is_dir())
        .filter(|e| { let s = e.file_name().to_string_lossy().to_string(); s != "System Profile" && s != "Guest Profile" })
        .map(|e| e.path())
        .filter(|p| p.join("Preferences").is_file())
        .collect();
    v.sort();
    v
}

/// Date Chromium : microsecondes depuis le 01/01/1601.
pub fn chromium_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    ((secs + 11_644_473_600) * 1_000_000).to_string()
}

fn leaf(p: &Path) -> String { p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() }

/// Post-migration : ecrase les favoris de CHAQUE profil par l'arbre fusionne.
pub fn write_chromium_bookmarks(ctx: &mut Ctx, n: &Nav, tree: &[Node]) {
    let mut profs = chromium_profiles(n);
    if profs.is_empty() {
        // Profil jamais cree : on cree le dossier ; le navigateur chargera le fichier a son 1er lancement.
        let def = if n.profile_sub.is_empty() { n.user_data.clone() } else { n.user_data.join(n.profile_sub) };
        let _ = std::fs::create_dir_all(&def);
        profs.push(def);
    }
    if !sys::kill_hard(n.proc_name) {
        ctx.log(&format!("AVERTISSEMENT: {} encore actif, l'ecriture des favoris risque d'etre ecrasee.", n.nom));
    }
    let json = chromium::build_bookmarks(tree, &chromium_now());
    for pd in profs {
        let bm = pd.join("Bookmarks");
        if bm.is_file() { let _ = std::fs::copy(&bm, pd.join("Bookmarks.mighelper.bak")); }
        let _ = std::fs::remove_file(pd.join("Bookmarks.bak"));
        match std::fs::write(&bm, json.as_bytes()) {
            Ok(_) => {
                let ok = std::fs::read_to_string(&bm).map(|s| chromium::count_bar_children(&s) > 0).unwrap_or(false);
                if ok { ctx.log(&format!("OK      : favoris ecrits dans {} [{}]", n.nom, leaf(&pd))); }
                else { ctx.err(&format!("ecriture favoris {} [{}] non confirmee", n.nom, leaf(&pd))); }
            }
            Err(e) => ctx.err(&format!("favoris {}/{} -> {e}", n.nom, leaf(&pd))),
        }
    }
}

/// Demande la fermeture des navigateurs ouverts (O/N), comme Fermer-Navigateurs.
pub fn close_all(ctx: &mut Ctx, motif: &str) {
    let open = sys::running(&PROCS);
    if open.is_empty() { return; }
    let noms = open.join(", ");
    if sys::ask("Navigateurs ouverts", &format!("Navigateurs ouverts : {noms}\n\nLes fermer {motif} ?\nLes onglets non enregistres seront perdus.")) {
        sys::kill(&PROCS);
        std::thread::sleep(std::time::Duration::from_secs(3));
        ctx.log(&format!("Navigateurs fermes : {noms}"));
    } else {
        ctx.log("AVERTISSEMENT : navigateurs laisses ouverts, l'operation peut echouer.");
    }
}
