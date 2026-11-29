//! Mise a jour automatique depuis les Releases GitHub.
//! HTTP via WinHTTP (TLS et proxy systeme de Windows, aucune dependance externe).

use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Networking::WinHttp::*;

use super::sys::wide;
use mighelper_core::version::{self, Release};

pub const DEPOT: &str = "Asashi-Git/MigHelper";
pub const NOM_EXE: &str = "MigHelper.exe";

struct H(*mut core::ffi::c_void);
impl Drop for H {
    fn drop(&mut self) { if !self.0.is_null() { unsafe { WinHttpCloseHandle(self.0); } } }
}

fn last_err(what: &str) -> String {
    format!("{what} (code {})", std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
}

/// GET HTTPS (redirections suivies automatiquement par WinHTTP). Renvoie le corps.
pub fn get(url: &str, accept: &str) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("URL non HTTPS")?;
    let (host, path) = match rest.find('/') { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "/") };
    let agent = format!("MigHelper/{}", env!("CARGO_PKG_VERSION"));
    unsafe {
        let s = H(WinHttpOpen(wide(&agent).as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        if s.0.is_null() { return Err(last_err("initialisation reseau impossible")); }
        let c = H(WinHttpConnect(s.0, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if c.0.is_null() { return Err(last_err("connexion impossible")); }
        let r = H(WinHttpOpenRequest(c.0, wide("GET").as_ptr(), wide(path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE));
        if r.0.is_null() { return Err(last_err("requete impossible")); }
        let hdr = wide(&format!("Accept: {accept}\r\n"));
        WinHttpAddRequestHeaders(r.0, hdr.as_ptr(), u32::MAX, WINHTTP_ADDREQ_FLAG_ADD);
        if WinHttpSendRequest(r.0, null(), 0, null(), 0, 0, 0) == 0 { return Err(last_err("serveur injoignable (hors ligne ou proxy ?)")); }
        if WinHttpReceiveResponse(r.0, null_mut()) == 0 { return Err(last_err("pas de reponse du serveur")); }
        let mut status: u32 = 0;
        let mut len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut status as *mut u32 as *mut _, &mut len, null_mut());
        let mut body = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut n = 0u32;
            if WinHttpReadData(r.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut n) == 0 { return Err(last_err("telechargement interrompu")); }
            if n == 0 { break; }
            body.extend_from_slice(&buf[..n as usize]);
        }
        match status {
            200 => Ok(body),
            404 => Err("aucune version publiee sur GitHub".into()),
            403 | 429 => Err("GitHub limite les requetes, reessayez plus tard".into()),
            s => Err(format!("reponse HTTP {s}")),
        }
    }
}

/// Interroge GitHub : Some(release) si une version plus recente existe.
pub fn verifier() -> Result<Option<Release>, String> {
    let body = get(&format!("https://api.github.com/repos/{DEPOT}/releases/latest"), "application/vnd.github+json")?;
    let r = version::lire_release(&String::from_utf8_lossy(&body), NOM_EXE)?;
    Ok(if version::plus_recente(&r.version, env!("CARGO_PKG_VERSION")) { Some(r) } else { None })
}

fn exe() -> Result<PathBuf, String> { std::env::current_exe().map_err(|e| e.to_string()) }
fn avec_suffixe(p: &PathBuf, s: &str) -> PathBuf {
    let mut o = p.as_os_str().to_owned();
    o.push(s);
    PathBuf::from(o)
}

/// Telecharge la release et remplace l'exe en cours (Windows autorise le renommage d'un exe lance).
/// Renvoie le chemin de l'exe a relancer.
pub fn installer(r: &Release) -> Result<PathBuf, String> {
    let data = get(&r.url, "application/octet-stream")?;
    if data.len() < 1024 || &data[..2] != b"MZ" { return Err("le fichier telecharge n'est pas un executable valide".into()); }
    if r.taille > 0 && data.len() as u64 != r.taille {
        return Err(format!("taille inattendue ({} octets au lieu de {})", data.len(), r.taille));
    }
    let cur = exe()?;
    let new = avec_suffixe(&cur, ".new");
    let old = avec_suffixe(&cur, ".old");
    std::fs::write(&new, &data).map_err(|e| format!("ecriture impossible dans le dossier de l'application ({e})"))?;
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(&cur, &old) {
        let _ = std::fs::remove_file(&new);
        return Err(format!("remplacement impossible ({e})"));
    }
    // L'ancien nom "mighelper.exe" devient "MigHelper.exe" (nom libre : l'ancien vient d'etre renomme en .old).
    let cible = if nom_sur_disque(&cur).as_deref() == Some(ANCIEN_NOM) { cur.with_file_name(NOM_EXE) } else { cur.clone() };
    if let Err(e) = std::fs::rename(&new, &cible) {
        let _ = std::fs::rename(&old, &cur);
        return Err(format!("remplacement impossible ({e})"));
    }
    Ok(cible)
}

/// Nom de l'exe avant la v2.7.0.
const ANCIEN_NOM: &str = "mighelper.exe";

/// Nom reel du fichier sur le disque (avec sa casse ; le chemin de lancement peut differer).
fn nom_sur_disque(p: &std::path::Path) -> Option<String> {
    let nom = p.file_name()?.to_string_lossy().to_string();
    std::fs::read_dir(p.parent()?).ok()?.flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .find(|n| n.eq_ignore_ascii_case(&nom))
}

/// Exe encore nomme "mighelper.exe" (installe ou mis a jour par une ancienne version) :
/// renomme en "MigHelper.exe" (Windows autorise le renommage d'un exe en cours d'execution).
fn renommer_ancien(cur: &std::path::Path) {
    if nom_sur_disque(cur).as_deref() == Some(ANCIEN_NOM) {
        let _ = std::fs::rename(cur, cur.with_file_name(NOM_EXE));
    }
}

/// Au demarrage : supprime l'ancien exe laisse par une mise a jour (il peut encore etre en cours de fermeture).
pub fn nettoyer() {
    if let Ok(cur) = exe() {
        renommer_ancien(&cur);
        let old = avec_suffixe(&cur, ".old");
        if !old.exists() { return; }
        std::thread::spawn(move || {
            for _ in 0..20 {
                if std::fs::remove_file(&old).is_ok() || !old.exists() { return; }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
    }
}
