//! Messagerie : detection des clients lourds et extraction des adresses (best effort).

use std::path::{Path, PathBuf};

use winreg::enums::{HKEY_CURRENT_USER, REG_BINARY, REG_EXPAND_SZ, REG_MULTI_SZ, REG_SZ};
use winreg::RegKey;

use super::sys::env;
use super::{read_text, walk};
use mighelper_core::text::{extract_emails, thunderbird_emails, wildcard};

pub struct Resultat {
    pub prog_id: String,
    pub clients: Vec<String>,
    pub adresses: Vec<String>,
}

fn utf16le(b: &[u8]) -> String {
    let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&u)
}

fn scan_key(k: &RegKey, depth: usize, out: &mut Vec<String>) {
    for (name, v) in k.enum_values().flatten() {
        let b: &[u8] = &v.bytes;
        match v.vtype {
            REG_SZ | REG_EXPAND_SZ | REG_MULTI_SZ => out.extend(extract_emails(&utf16le(b))),
            REG_BINARY => {
                out.extend(extract_emails(&utf16le(b)));
                if name.to_lowercase().contains("mail") || name.to_lowercase().contains("smtp") || name.to_lowercase().contains("account") {
                    out.extend(extract_emails(&String::from_utf8_lossy(b)));
                }
            }
            _ => {}
        }
    }
    if depth == 0 { return; }
    for sub in k.enum_keys().flatten() {
        if let Ok(sk) = k.open_subkey(&sub) { scan_key(&sk, depth - 1, out); }
    }
}

fn files_matching(dir: &Path, patterns: &[&str], max_ko: u64) -> Vec<PathBuf> {
    let mut v = Vec::new();
    walk(dir, 8, &mut v, &|p: &Path| {
        let n = super::file_name(p);
        patterns.iter().any(|pat| wildcard(pat, &n)) && std::fs::metadata(p).map(|m| m.len() <= max_ko * 1024).unwrap_or(false)
    });
    v
}

/// Adresses trouvees dans des fichiers (UTF-8 et UTF-16LE).
fn emails_in_files(files: &[PathBuf]) -> Vec<String> {
    let mut out = Vec::new();
    for f in files {
        if let Ok(raw) = std::fs::read(f) {
            out.extend(extract_emails(&String::from_utf8_lossy(&raw)));
            out.extend(extract_emails(&utf16le(&raw)));
        }
    }
    out
}

pub fn detecter() -> Resultat {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut adresses: Vec<String> = Vec::new();
    let mut clients: Vec<String> = Vec::new();

    let prog_id: String = hkcu
        .open_subkey("Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\mailto\\UserChoice")
        .and_then(|k| k.get_value("ProgId"))
        .unwrap_or_default();

    // Outlook classique : profils + identites Office
    let mut ol = Vec::new();
    for ver in ["16.0", "15.0", "14.0"] {
        if let Ok(k) = hkcu.open_subkey(format!("Software\\Microsoft\\Office\\{ver}\\Outlook\\Profiles")) { scan_key(&k, 6, &mut ol); }
    }
    for ver in ["16.0", "15.0"] {
        if let Ok(k) = hkcu.open_subkey(format!("Software\\Microsoft\\Office\\{ver}\\Common\\Identity\\Identities")) {
            for sub in k.enum_keys().flatten() {
                if let Ok(e) = k.open_subkey(&sub).and_then(|s| s.get_value::<String, _>("EmailAddress")) { ol.extend(extract_emails(&e)); }
            }
        }
    }
    if !ol.is_empty() { clients.push("Outlook (Office classique)".into()); adresses.extend(ol); }

    // Nouveau Outlook
    let olk = PathBuf::from(format!("{}\\Microsoft\\Olk", env("LOCALAPPDATA")));
    if olk.is_dir() {
        let a = emails_in_files(&files_matching(&olk, &["*.json", "*.xml", "*.config", "*.db"], 4096));
        clients.push(if a.is_empty() { "Nouveau Outlook (presence ; adresses a verifier)".into() } else { "Nouveau Outlook".into() });
        adresses.extend(a);
    }

    // Thunderbird / Betterbird
    for (nom, dir) in [("Thunderbird", "Thunderbird\\Profiles"), ("Betterbird", "Betterbird\\Profiles")] {
        let p = PathBuf::from(format!("{}\\{dir}", env("APPDATA")));
        if !p.is_dir() { continue; }
        let mut trouve = false;
        for e in std::fs::read_dir(&p).into_iter().flatten().flatten() {
            if let Some(t) = read_text(&e.path().join("prefs.js")) {
                let a = thunderbird_emails(&t);
                if !a.is_empty() { trouve = true; adresses.extend(a); }
            }
        }
        if trouve { clients.push(nom.into()); }
    }

    // Autres clients (best effort)
    let (ad, la) = (env("APPDATA"), env("LOCALAPPDATA"));
    let autres: [(&str, String, &[&str]); 5] = [
        ("eM Client", format!("{ad}\\eM Client"), &["*.dat", "*.xml"]),
        ("Mailbird", format!("{la}\\Mailbird"), &["*.xml", "*.config", "*.json"]),
        ("The Bat!", format!("{ad}\\The Bat!"), &["account.cfg", "*.cfg"]),
        ("Mailspring", format!("{ad}\\Mailspring"), &["config.json", "*.json"]),
        ("Postbox", format!("{ad}\\Postbox\\Profiles"), &["prefs.js"]),
    ];
    for (nom, dir, inc) in autres {
        let d = PathBuf::from(dir);
        if !d.is_dir() { continue; }
        let a = emails_in_files(&files_matching(&d, inc, 4096));
        clients.push(if a.is_empty() { format!("{nom} (presence ; adresses a verifier)") } else { nom.to_string() });
        adresses.extend(a);
    }
    if PathBuf::from(format!("{la}\\Comms\\UnistoreDB")).is_dir() {
        clients.push("Courrier Windows (presence ; extraction non supportee)".into());
    }

    let mut uniq: Vec<String> = Vec::new();
    for a in adresses {
        if !uniq.iter().any(|u| u.eq_ignore_ascii_case(&a)) { uniq.push(a); }
    }
    uniq.sort_by_key(|a| a.to_lowercase());
    Resultat { prog_id, clients, adresses: uniq }
}
