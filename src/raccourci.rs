//! Raccourcis Windows (.lnk, format MS-SHLLINK) : lecture de la cible, pour retirer du Bureau les
//! raccourcis de programmes non installes (remis par AutoBackup7Pro avec le Bureau).
//!
//! Cible lue, par ordre de fiabilite : bloc "variables d'environnement" (ex. %windir%\system32\x.exe),
//! puis bloc LinkInfo (chemin local ou reseau). Le chemin relatif n'est PAS utilise (il depend de
//! l'endroit ou le raccourci a ete cree) : sans cible lisible, le raccourci est garde.

#[derive(Debug, Clone, PartialEq)]
pub struct Cible {
    /// Chemin de la cible (peut contenir des %VARIABLES% si `env`).
    pub chemin: String,
    /// Chemin issu du bloc "variables d'environnement" (a developper).
    pub env: bool,
    /// Type de lecteur de LinkInfo (2 amovible, 3 fixe, 4 reseau, 5 CD-ROM), si connu.
    pub lecteur: Option<u32>,
    /// Cible sur un partage reseau.
    pub reseau: bool,
    /// Raccourci "publie" par Windows Installer (Office...) : cible geree par Windows, ne pas toucher.
    pub darwin: bool,
}

const CLSID: [u8; 16] = [0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];
const HAS_ID_LIST: u32 = 0x1;
const HAS_LINK_INFO: u32 = 0x2;
const IS_UNICODE: u32 = 0x80;
const HAS_DARWIN_ID: u32 = 0x1000;
const SIG_ENV: u32 = 0xA000_0001;
const SIG_DARWIN: u32 = 0xA000_0006;

fn u16_at(b: &[u8], o: usize) -> Option<usize> { b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize) }
fn u32_at(b: &[u8], o: usize) -> Option<u32> { b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])) }

/// Chaine "ANSI" terminee par 0 (octets > 0x7F lus en Latin-1).
fn cstr(b: &[u8], o: usize) -> Option<String> {
    let s = b.get(o..)?;
    let n = s.iter().position(|&c| c == 0)?;
    Some(s[..n].iter().map(|&c| c as char).collect())
}

/// Chaine UTF-16LE terminee par 0.
fn wstr(b: &[u8], o: usize) -> Option<String> {
    let s = b.get(o..)?;
    let mut u = Vec::new();
    for c in s.chunks_exact(2) {
        let v = u16::from_le_bytes([c[0], c[1]]);
        if v == 0 { return Some(String::from_utf16_lossy(&u)); }
        u.push(v);
    }
    None
}

/// Lit un fichier .lnk. None si ce n'est pas un raccourci valide ou si aucune cible n'est lisible.
pub fn lire(b: &[u8]) -> Option<Cible> {
    if u32_at(b, 0)? != 0x4C || b.get(4..20)? != &CLSID[..] { return None; }
    let flags = u32_at(b, 0x14)?;
    let mut p = 0x4C;
    if flags & HAS_ID_LIST != 0 { p += 2 + u16_at(b, p)?; }

    let (mut li, mut lecteur, mut reseau) = (None, None, false);
    if flags & HAS_LINK_INFO != 0 {
        let s = p;
        let taille = u32_at(b, s)? as usize;
        let entete = u32_at(b, s + 4)?;
        let lf = u32_at(b, s + 8)?;
        let (vo, lo, co, so) = (u32_at(b, s + 12)? as usize, u32_at(b, s + 16)? as usize, u32_at(b, s + 20)? as usize, u32_at(b, s + 24)? as usize);
        let (lu, su) = if entete >= 0x24 { (u32_at(b, s + 28)? as usize, u32_at(b, s + 32)? as usize) } else { (0, 0) };
        let suffixe = if su > 0 { wstr(b, s + su) } else { cstr(b, s + so) }.unwrap_or_default();
        if lf & 1 != 0 {
            lecteur = u32_at(b, s + vo + 4);
            let base = if lu > 0 { wstr(b, s + lu) } else { cstr(b, s + lo) };
            li = base.map(|x| x + &suffixe);
        } else if lf & 2 != 0 {
            reseau = true;
            let nom = u32_at(b, s + co + 8)? as usize;
            li = cstr(b, s + co + nom).map(|n| if suffixe.is_empty() { n } else { format!("{n}\\{suffixe}") });
        }
        p = s + taille;
    }

    // StringData : NAME, RELATIVE_PATH, WORKING_DIR, ARGUMENTS, ICON_LOCATION (ignorees ici).
    let unicode = flags & IS_UNICODE != 0;
    for bit in [0x4u32, 0x8, 0x10, 0x20, 0x40] {
        if flags & bit != 0 {
            let n = u16_at(b, p)?;
            p += 2 + if unicode { n * 2 } else { n };
        }
    }

    // ExtraData : blocs [taille u32][signature u32]..., termine par une taille < 4.
    let (mut env, mut darwin) = (None, flags & HAS_DARWIN_ID != 0);
    while let (Some(taille), Some(sig)) = (u32_at(b, p), u32_at(b, p + 4)) {
        let taille = taille as usize;
        if taille < 8 { break; }
        match sig {
            // TargetAnsi (260 octets) puis TargetUnicode (520 octets)
            SIG_ENV => { env = wstr(b, p + 268).filter(|x| !x.is_empty()).or_else(|| cstr(b, p + 8).filter(|x| !x.is_empty())); }
            SIG_DARWIN => darwin = true,
            _ => {}
        }
        p += taille;
    }

    match (env, li) {
        (Some(e), _) => Some(Cible { chemin: e, env: true, lecteur, reseau, darwin }),
        (None, Some(l)) if !l.is_empty() => Some(Cible { chemin: l, env: false, lecteur, reseau, darwin }),
        _ if darwin => Some(Cible { chemin: String::new(), env: false, lecteur, reseau, darwin }),
        _ => None,
    }
}

/// Developpe les %VARIABLES% (`valeur` renvoie la valeur d'une variable, None si inconnue : laissee telle quelle).
pub fn developper(chemin: &str, valeur: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut reste = chemin;
    while let Some(i) = reste.find('%') {
        out.push_str(&reste[..i]);
        let apres = &reste[i + 1..];
        match apres.find('%') {
            Some(j) if j > 0 => match valeur(&apres[..j]) {
                Some(v) => { out.push_str(&v); reste = &apres[j + 1..]; }
                None => { out.push('%'); out.push_str(&apres[..j]); out.push('%'); reste = &apres[j + 1..]; }
            },
            _ => { out.push('%'); reste = apres; }
        }
    }
    out.push_str(reste);
    out
}

/// La cible est-elle un programme (et pas un document ou un dossier) ?
pub fn est_programme(chemin: &str) -> bool {
    let c = chemin.trim().to_lowercase();
    [".exe", ".bat", ".cmd", ".com", ".msc", ".cpl"].iter().any(|e| c.ends_with(e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u8> { s.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect() }
    fn a(s: &str) -> Vec<u8> { s.bytes().chain([0]).collect() }
    fn entete(flags: u32) -> Vec<u8> {
        let mut b = vec![0u8; 0x4C];
        b[0] = 0x4C;
        b[4..20].copy_from_slice(&CLSID);
        b[0x14..0x18].copy_from_slice(&flags.to_le_bytes());
        b
    }
    fn chaine(s: &str) -> Vec<u8> {
        let u: Vec<u16> = s.encode_utf16().collect();
        let mut b = (u.len() as u16).to_le_bytes().to_vec();
        for c in u { b.extend(c.to_le_bytes()); }
        b
    }
    /// LinkInfo "local" (VolumeID de type `lecteur` + chemin ANSI), en-tete 0x1C.
    fn linkinfo_local(chemin: &str, lecteur: u32) -> Vec<u8> {
        let mut volume = vec![0u8; 0x10];
        volume[0..4].copy_from_slice(&0x11u32.to_le_bytes());
        volume[4..8].copy_from_slice(&lecteur.to_le_bytes());
        volume[12..16].copy_from_slice(&0x10u32.to_le_bytes());
        volume.push(0);
        let base = a(chemin);
        let vo = 0x1C;
        let lo = vo + volume.len();
        let so = lo + base.len();
        let taille = so + 1;
        let mut b = Vec::new();
        for v in [taille as u32, 0x1C, 1, vo as u32, lo as u32, 0, so as u32] { b.extend(v.to_le_bytes()); }
        b.extend(volume);
        b.extend(base);
        b.push(0);
        b
    }
    fn bloc_env(cible: &str) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(0x314u32.to_le_bytes());
        b.extend(SIG_ENV.to_le_bytes());
        let mut ansi = a(cible); ansi.resize(260, 0);
        let mut uni = w(cible); uni.resize(520, 0);
        b.extend(ansi);
        b.extend(uni);
        b
    }

    #[test]
    fn linkinfo_programme() {
        // ID list (vide) + LinkInfo + NAME + WORKING_DIR, unicode
        let mut b = entete(HAS_ID_LIST | HAS_LINK_INFO | 0x4 | 0x10 | IS_UNICODE);
        b.extend(2u16.to_le_bytes()); b.extend([0, 0]);
        b.extend(linkinfo_local("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", 3));
        b.extend(chaine("Google Chrome"));
        b.extend(chaine("C:\\Program Files\\Google\\Chrome\\Application"));
        b.extend(0u32.to_le_bytes());
        let c = lire(&b).unwrap();
        assert_eq!(c.chemin, "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe");
        assert_eq!(c.lecteur, Some(3));
        assert!(!c.env && !c.reseau && !c.darwin);
        assert!(est_programme(&c.chemin));
    }

    #[test]
    fn bloc_variables() {
        // NAME + ICON + unicode + bloc env (comme les raccourcis des outils Windows)
        let mut b = entete(0x4 | 0x40 | IS_UNICODE | 0x200);
        b.extend(chaine("Bloc-notes"));
        b.extend(chaine("%windir%\\system32\\notepad.exe"));
        b.extend(bloc_env("%windir%\\system32\\notepad.exe"));
        b.extend(0u32.to_le_bytes());
        let c = lire(&b).unwrap();
        assert!(c.env);
        assert_eq!(c.chemin, "%windir%\\system32\\notepad.exe");
        let v = |n: &str| if n.eq_ignore_ascii_case("windir") { Some("C:\\Windows".to_string()) } else { None };
        assert_eq!(developper(&c.chemin, v), "C:\\Windows\\system32\\notepad.exe");
    }

    #[test]
    fn sans_cible_ou_invalide() {
        // ID list seule (ex. application du Store) : pas de cible lisible -> garde
        let mut b = entete(HAS_ID_LIST | IS_UNICODE);
        b.extend(2u16.to_le_bytes()); b.extend([0, 0]);
        b.extend(0u32.to_le_bytes());
        assert_eq!(lire(&b), None);
        assert_eq!(lire(b"pas un raccourci"), None);
        assert_eq!(lire(&entete(HAS_LINK_INFO)), None); // tronque
        // Windows Installer (Darwin)
        let mut d = entete(IS_UNICODE | HAS_DARWIN_ID);
        d.extend(0u32.to_le_bytes());
        assert!(lire(&d).unwrap().darwin);
    }

    #[test]
    fn regles() {
        assert!(est_programme("C:\\x\\Setup.EXE"));
        assert!(est_programme("C:\\Windows\\system32\\services.msc"));
        assert!(!est_programme("C:\\Users\\a\\Documents\\facture.pdf"));
        assert!(!est_programme("D:\\Photos"));
        assert_eq!(developper("%A%\\%INCONNU%\\x%", |n| (n == "A").then(|| "C:".to_string())), "C:\\%INCONNU%\\x%");
        assert_eq!(developper("50% de remise", |_| None), "50% de remise");
    }
}
