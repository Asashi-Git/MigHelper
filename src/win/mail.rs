//! Messagerie : detection des clients lourds et des adresses de l'utilisateur.
//!
//! Deux niveaux de confiance :
//! - **comptes** : lus a l'endroit precis ou le compte est configure (compte Outlook, identite Office,
//!   session Windows, OneDrive, Thunderbird) ;
//! - **autres** : trouvees en parcourant des fichiers de configuration (nouveau Outlook,
//!   eM Client...), filtrees, a verifier par le technicien.
//! Chaque adresse garde la liste de ses sources.

use std::path::{Path, PathBuf};

use winreg::enums::{HKEY_CURRENT_USER, REG_BINARY, REG_EXPAND_SZ, REG_MULTI_SZ, REG_SZ};
use winreg::{RegKey, RegValue};

use super::sys::{self, env};
use super::{read_text, walk};
use mighelper_core::text::{domaine, emails_filtrees, thunderbird_emails, wildcard};

pub struct Adresse {
    pub adresse: String,
    pub sources: Vec<String>,
    /// Nombre d'occurrences (adresses "autres" : sert au tri).
    pub vues: usize,
}

pub struct Resultat {
    pub prog_id: String,
    pub clients: Vec<String>,
    /// Adresses des comptes configures (fiables).
    pub comptes: Vec<Adresse>,
    /// Autres adresses trouvees (a verifier), triees : meme domaine que les comptes, puis frequence.
    pub autres: Vec<Adresse>,
}

/// Nombre maximal d'adresses "a verifier" listees.
pub const MAX_AUTRES: usize = 40;

fn ajouter(liste: &mut Vec<Adresse>, adresse: &str, source: &str) {
    match liste.iter_mut().find(|a| a.adresse.eq_ignore_ascii_case(adresse)) {
        Some(a) => {
            a.vues += 1;
            if !a.sources.iter().any(|s| s == source) { a.sources.push(source.to_string()); }
        }
        None => liste.push(Adresse { adresse: adresse.to_string(), sources: vec![source.to_string()], vues: 1 }),
    }
}

fn utf16le(b: &[u8]) -> String {
    let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&u)
}

/// Texte d'une valeur de registre (chaine ou binaire UTF-16, comme dans les profils Outlook).
fn texte_valeur(v: &RegValue) -> String {
    match v.vtype {
        REG_SZ | REG_EXPAND_SZ | REG_MULTI_SZ | REG_BINARY => utf16le(&v.bytes),
        _ => String::new(),
    }
}

/// Valeurs d'un profil Outlook qui contiennent l'adresse d'un COMPTE configure :
/// "Account Name" / "Email" (sous-cles 9375CFF0...) et PR_PROFILE_USER_SMTP_EMAIL_ADDRESS (001f6641).
const VALEURS_COMPTE_OUTLOOK: [&str; 4] = ["account name", "email", "smtp email address", "001f6641"];

fn outlook_comptes(k: &RegKey, depth: usize, out: &mut Vec<String>) {
    for (name, v) in k.enum_values().flatten() {
        if VALEURS_COMPTE_OUTLOOK.contains(&name.to_lowercase().as_str()) { out.extend(emails_filtrees(&texte_valeur(&v))); }
    }
    if depth == 0 { return; }
    for sub in k.enum_keys().flatten() {
        if let Ok(sk) = k.open_subkey(&sub) { outlook_comptes(&sk, depth - 1, out); }
    }
}

/// Parcours complet du profil (secours si aucun compte n'a ete reconnu) : adresses "a verifier".
fn outlook_tout(k: &RegKey, depth: usize, out: &mut Vec<String>) {
    for (_, v) in k.enum_values().flatten() { out.extend(emails_filtrees(&texte_valeur(&v))); }
    if depth == 0 { return; }
    for sub in k.enum_keys().flatten() {
        if let Ok(sk) = k.open_subkey(&sub) { outlook_tout(&sk, depth - 1, out); }
    }
}

/// Fichiers de configuration (pas les caches / bases de messages), taille et profondeur limitees.
fn files_matching(dir: &Path, patterns: &[&str], profondeur: usize, max_ko: u64) -> Vec<PathBuf> {
    const CACHES: [&str; 8] = ["cache", "\\logs\\", "\\log\\", "temp", "\\offline", "\\store", "\\attachments", "\\crash"];
    let mut v = Vec::new();
    walk(dir, profondeur, &mut v, &|p: &Path| {
        let n = super::file_name(p);
        let chemin = p.to_string_lossy().to_lowercase();
        patterns.iter().any(|pat| wildcard(pat, &n))
            && !CACHES.iter().any(|c| chemin.contains(c))
            && std::fs::metadata(p).map(|m| m.len() <= max_ko * 1024).unwrap_or(false)
    });
    v
}

/// Adresses trouvees dans des fichiers (UTF-8 et UTF-16LE), filtrees.
fn emails_in_files(files: &[PathBuf]) -> Vec<String> {
    let mut out = Vec::new();
    for f in files {
        if let Ok(raw) = std::fs::read(f) {
            out.extend(emails_filtrees(&String::from_utf8_lossy(&raw)));
            out.extend(emails_filtrees(&utf16le(&raw)));
        }
    }
    out
}

pub fn detecter() -> Resultat {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut comptes: Vec<Adresse> = Vec::new();
    let mut autres: Vec<Adresse> = Vec::new();
    let mut clients: Vec<String> = Vec::new();

    let prog_id: String = hkcu
        .open_subkey("Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\mailto\\UserChoice")
        .and_then(|k| k.get_value("ProgId"))
        .unwrap_or_default();

    // --- Comptes de la session (Microsoft 365 / Windows) ---
    let (code, upn) = sys::run("whoami.exe", &["/upn"]);
    if code == 0 { for a in emails_filtrees(&upn) { ajouter(&mut comptes, &a, "session Windows (UPN)"); } }
    for ver in ["16.0", "15.0"] {
        if let Ok(k) = hkcu.open_subkey(format!("Software\\Microsoft\\Office\\{ver}\\Common\\Identity\\Identities")) {
            for sub in k.enum_keys().flatten() {
                if let Ok(e) = k.open_subkey(&sub).and_then(|s| s.get_value::<String, _>("EmailAddress")) {
                    for a in emails_filtrees(&e) { ajouter(&mut comptes, &a, "compte Office"); }
                }
            }
        }
    }
    if let Ok(k) = hkcu.open_subkey("Software\\Microsoft\\OneDrive\\Accounts") {
        for sub in k.enum_keys().flatten().filter(|s| s.to_lowercase().starts_with("business")) {
            if let Ok(e) = k.open_subkey(&sub).and_then(|s| s.get_value::<String, _>("UserEmail")) {
                for a in emails_filtrees(&e) { ajouter(&mut comptes, &a, "compte OneDrive"); }
            }
        }
    }

    // --- Outlook classique : comptes des profils ---
    let profils: Vec<RegKey> = ["16.0", "15.0", "14.0"].iter()
        .filter_map(|ver| hkcu.open_subkey(format!("Software\\Microsoft\\Office\\{ver}\\Outlook\\Profiles")).ok()).collect();
    let mut ol = Vec::new();
    for k in &profils { outlook_comptes(k, 6, &mut ol); }
    for a in &ol { ajouter(&mut comptes, a, "compte Outlook classique"); }
    if !profils.is_empty() {
        clients.push("Outlook (Office classique)".into());
        if ol.is_empty() {
            // format de profil non reconnu : parcours complet, classe "a verifier"
            let mut tout = Vec::new();
            for k in &profils { outlook_tout(k, 6, &mut tout); }
            for a in &tout { ajouter(&mut autres, a, "profil Outlook (parcours complet)"); }
        }
    }

    // --- Thunderbird / Betterbird / Postbox : adresses des identites (fiables) ---
    for (nom, dir) in [("Thunderbird", "Thunderbird\\Profiles"), ("Betterbird", "Betterbird\\Profiles"), ("Postbox", "Postbox\\Profiles")] {
        let p = PathBuf::from(format!("{}\\{dir}", env("APPDATA")));
        if !p.is_dir() { continue; }
        let mut trouve = false;
        for e in std::fs::read_dir(&p).into_iter().flatten().flatten() {
            if let Some(t) = read_text(&e.path().join("prefs.js")) {
                for a in thunderbird_emails(&t) { trouve = true; ajouter(&mut comptes, &a, &format!("compte {nom}")); }
            }
        }
        clients.push(if trouve { nom.to_string() } else { format!("{nom} (presence ; aucun compte lu)") });
    }

    // --- Nouveau Outlook et autres clients : fichiers de configuration (a verifier) ---
    let (ad, la) = (env("APPDATA"), env("LOCALAPPDATA"));
    let scans: [(&str, String, &[&str]); 5] = [
        ("Nouveau Outlook", format!("{la}\\Microsoft\\Olk"), &["*.json", "*.xml", "*.config"]),
        ("eM Client", format!("{ad}\\eM Client"), &["*.xml", "*.config", "*.json"]),
        ("Mailbird", format!("{la}\\Mailbird"), &["*.xml", "*.config", "*.json"]),
        ("The Bat!", format!("{ad}\\The Bat!"), &["account.cfg"]),
        ("Mailspring", format!("{ad}\\Mailspring"), &["config.json"]),
    ];
    for (nom, dir, inc) in scans {
        let d = PathBuf::from(dir);
        if !d.is_dir() { continue; }
        let v = emails_in_files(&files_matching(&d, inc, 4, 1024));
        for a in &v { ajouter(&mut autres, a, &format!("fichiers {nom}")); }
        clients.push(if v.is_empty() { format!("{nom} (presence ; adresses a verifier)") } else { nom.to_string() });
    }
    if PathBuf::from(format!("{la}\\Comms\\UnistoreDB")).is_dir() {
        clients.push("Courrier Windows (presence ; extraction non supportee)".into());
    }

    // Une adresse de compte n'est pas repetee dans "a verifier".
    autres.retain(|a| !comptes.iter().any(|c| c.adresse.eq_ignore_ascii_case(&a.adresse)));
    let domaines: Vec<String> = comptes.iter().map(|c| domaine(&c.adresse)).collect();
    let meme = |a: &Adresse| domaines.contains(&domaine(&a.adresse));
    autres.sort_by(|x, y| meme(y).cmp(&meme(x)).then(y.vues.cmp(&x.vues)).then(x.adresse.to_lowercase().cmp(&y.adresse.to_lowercase())));
    comptes.sort_by_key(|a| a.adresse.to_lowercase());
    Resultat { prog_id, clients, comptes, autres }
}

/// Le domaine de l'adresse est-il celui d'un compte ?
pub fn meme_domaine(r: &Resultat, a: &Adresse) -> bool {
    let d = domaine(&a.adresse);
    r.comptes.iter().any(|c| domaine(&c.adresse) == d)
}
