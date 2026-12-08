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

/// Session WinHTTP : proxy automatique (Windows 8.1+), sinon proxy par defaut (Windows 7) ;
/// TLS 1.2 force (desactive par defaut sous Windows 7, exige par GitHub et Microsoft).
unsafe fn session(agent: &str) -> H {
    let mut s = WinHttpOpen(wide(agent).as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0);
    if s.is_null() { s = WinHttpOpen(wide(agent).as_ptr(), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, null(), null(), 0); }
    if !s.is_null() {
        let p: u32 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_1;
        WinHttpSetOption(s, WINHTTP_OPTION_SECURE_PROTOCOLS, &p as *const u32 as *const _, 4);
    }
    H(s)
}

/// GET HTTPS (redirections suivies automatiquement par WinHTTP). Renvoie le corps.
pub fn get(url: &str, accept: &str) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("URL non HTTPS")?;
    let (host, path) = match rest.find('/') { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "/") };
    let agent = format!("MigHelper/{}", env!("CARGO_PKG_VERSION"));
    unsafe {
        let s = session(&agent);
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

/// Requete HTTPS ouverte (poignees gardees ensemble) et son code de statut.
struct Req { r: H, _c: H, _s: H, status: u32 }

/// Envoie une requete HTTPS (`entetes` : lignes "Nom: valeur\r\n") et attend la reponse.
fn envoyer(methode: &str, url: &str, entetes: &str, corps: &[u8]) -> Result<Req, String> {
    let rest = url.strip_prefix("https://").ok_or("URL non HTTPS")?;
    let (host, path) = match rest.find('/') { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "/") };
    let agent = format!("MigHelper/{}", env!("CARGO_PKG_VERSION"));
    unsafe {
        let s = session(&agent);
        if s.0.is_null() { return Err(last_err("initialisation reseau impossible")); }
        // resolution, connexion, envoi : 60 s ; attente des donnees : 2 min
        WinHttpSetTimeouts(s.0, 60_000, 60_000, 60_000, 120_000);
        let c = H(WinHttpConnect(s.0, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if c.0.is_null() { return Err(last_err("connexion impossible")); }
        let r = H(WinHttpOpenRequest(c.0, wide(methode).as_ptr(), wide(path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE));
        if r.0.is_null() { return Err(last_err("requete impossible")); }
        if !entetes.is_empty() {
            let h = wide(entetes);
            WinHttpAddRequestHeaders(r.0, h.as_ptr(), u32::MAX, WINHTTP_ADDREQ_FLAG_ADD);
        }
        let (p, n) = if corps.is_empty() { (null(), 0) } else { (corps.as_ptr() as *const core::ffi::c_void, corps.len() as u32) };
        if WinHttpSendRequest(r.0, null(), 0, p, n, n, 0) == 0 { return Err(last_err("serveur injoignable (hors ligne ou proxy ?)")); }
        if WinHttpReceiveResponse(r.0, null_mut()) == 0 { return Err(last_err("pas de reponse du serveur")); }
        let mut status: u32 = 0;
        let mut len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut status as *mut u32 as *mut _, &mut len, null_mut());
        Ok(Req { r, _c: c, _s: s, status })
    }
}

/// Valeur texte d'un en-tete de reponse (ex. WINHTTP_QUERY_CONTENT_LENGTH).
fn entete(r: &Req, quoi: u32) -> Option<String> {
    let mut buf = vec![0u16; 256];
    let mut len = (buf.len() * 2) as u32;
    let ok = unsafe { WinHttpQueryHeaders(r.r.0, quoi, null(), buf.as_mut_ptr() as *mut _, &mut len, null_mut()) };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).min(buf.len())]))
}

/// Lit tout le corps de la reponse.
fn lire_corps(r: &Req) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let mut n = 0u32;
        if unsafe { WinHttpReadData(r.r.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut n) } == 0 { return Err(last_err("lecture interrompue")); }
        if n == 0 { break; }
        body.extend_from_slice(&buf[..n as usize]);
    }
    Ok(body)
}

/// GET simple (texte), sans message propre a GitHub.
pub fn get_texte(url: &str) -> Result<String, String> {
    let r = envoyer("GET", url, "", &[])?;
    let b = lire_corps(&r)?;
    if r.status != 200 { return Err(format!("reponse HTTP {}", r.status)); }
    Ok(String::from_utf8_lossy(&b).into_owned())
}

/// POST d'un formulaire ("application/x-www-form-urlencoded"), reponse en texte.
pub fn post_formulaire(url: &str, corps: &str) -> Result<String, String> {
    let r = envoyer("POST", url, "Content-Type: application/x-www-form-urlencoded\r\n", corps.as_bytes())?;
    let b = lire_corps(&r)?;
    if r.status != 200 { return Err(format!("reponse HTTP {}", r.status)); }
    Ok(String::from_utf8_lossy(&b).into_owned())
}

/// Telecharge `url` dans `dest`, en REPRENANT un fichier partiel existant (en-tete Range).
/// `progres(octets recus, total)` est appele regulierement. Renvoie la taille finale.
pub fn telecharger(url: &str, dest: &std::path::Path, mut progres: impl FnMut(u64, u64)) -> Result<u64, String> {
    use std::io::Write;
    let deja = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    let entetes = if deja > 0 { format!("Range: bytes={deja}-\r\n") } else { String::new() };
    let r = envoyer("GET", url, &entetes, &[])?;
    let longueur: u64 = entete(&r, WINHTTP_QUERY_CONTENT_LENGTH).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    let (mut recu, reprise) = match r.status {
        206 => (deja, true),
        200 => (0, false),
        416 if deja > 0 => return Ok(deja), // deja complet
        s => return Err(format!("reponse HTTP {s}")),
    };
    let total = recu + longueur;
    let mut f = std::fs::OpenOptions::new().create(true).write(true).append(reprise).truncate(!reprise).open(dest)
        .map_err(|e| format!("ecriture de {} impossible ({e})", dest.display()))?;
    let mut buf = vec![0u8; 1024 * 1024];
    let mut dernier = 0u64;
    progres(recu, total);
    loop {
        let mut n = 0u32;
        if unsafe { WinHttpReadData(r.r.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut n) } == 0 { return Err(last_err("telechargement interrompu")); }
        if n == 0 { break; }
        f.write_all(&buf[..n as usize]).map_err(|e| format!("ecriture impossible ({e})"))?;
        recu += n as u64;
        if recu - dernier >= 16 * 1024 * 1024 { dernier = recu; progres(recu, total); }
    }
    f.flush().map_err(|e| e.to_string())?;
    progres(recu, total);
    if total > 0 && recu != total { return Err(format!("telechargement incomplet ({recu} octets sur {total})")); }
    Ok(recu)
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
/// Telechargement directement sur le disque (`.new`, repris s'il a ete interrompu), avec avancement :
/// l'exe embarque les drivers d'imprimantes (plusieurs centaines de Mo).
pub fn installer(r: &Release, progres: impl Fn(u64, u64)) -> Result<PathBuf, String> {
    let cur = exe()?;
    let new = avec_suffixe(&cur, ".new");
    let old = avec_suffixe(&cur, ".old");
    // .new d'une autre version ou deja trop gros : on repart de zero
    if std::fs::metadata(&new).map(|m| r.taille == 0 || m.len() >= r.taille).unwrap_or(false) { let _ = std::fs::remove_file(&new); }
    let recu = telecharger(&r.url, &new, |a, b| progres(a, b))
        .map_err(|e| format!("{e} (reprise au prochain essai)"))?;
    let invalide = |m: String| { let _ = std::fs::remove_file(&new); Err(m) };
    if r.taille > 0 && recu != r.taille { return invalide(format!("taille inattendue ({recu} octets au lieu de {})", r.taille)); }
    let mut entete = [0u8; 2];
    let lu = std::fs::File::open(&new).and_then(|mut f| { use std::io::Read; f.read_exact(&mut entete) });
    if recu < 1024 || lu.is_err() || &entete != b"MZ" { return invalide("le fichier telecharge n'est pas un executable valide".into()); }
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
