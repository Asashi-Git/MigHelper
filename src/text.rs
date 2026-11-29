//! Utilitaires texte : decodage (BOM), adresses mail, CSV, jokers de noms de fichiers.

/// Decode un fichier texte : BOM UTF-16LE/BE, BOM UTF-8, sinon UTF-8 (ou UTF-16LE sans BOM
/// devine par la presence d'octets nuls), avec remplacement des octets invalides.
pub fn decode(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return utf16(&bytes[2..], false);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return utf16(&bytes[2..], true);
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.len() >= 4 && bytes[1] == 0 && bytes[3] == 0 && bytes[0] != 0 {
        return utf16(bytes, false);
    }
    String::from_utf8_lossy(bytes).into_owned()
}
fn utf16(b: &[u8], be: bool) -> String {
    let u: Vec<u16> = b.chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
    String::from_utf16_lossy(&u)
}

fn is_local(c: char) -> bool { c.is_ascii_alphanumeric() || "._%+-".contains(c) }
fn is_domain(c: char) -> bool { c.is_ascii_alphanumeric() || c == '.' || c == '-' }

/// Equivalent de la regex `[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}`.
pub fn extract_emails(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut min_start = 0;
    while i < chars.len() {
        if chars[i] != '@' { i += 1; continue; }
        let mut a = i;
        while a > min_start && is_local(chars[a - 1]) { a -= 1; }
        let mut b = i + 1;
        while b < chars.len() && is_domain(chars[b]) { b += 1; }
        // plus longue fin valide : ".<2+ lettres>"
        let dom = &chars[i + 1..b];
        let mut found = None;
        for end in (0..=dom.len()).rev() {
            let part = &dom[..end];
            if let Some(p) = part.iter().rposition(|&c| c == '.') {
                let tld = &part[p + 1..];
                if p > 0 && tld.len() >= 2 && tld.iter().all(|c| c.is_ascii_alphabetic()) { found = Some(end); break; }
            }
        }
        match (a < i, found) {
            (true, Some(end)) => {
                let e: String = chars[a..i + 1 + end].iter().collect();
                out.push(e);
                i = i + 1 + end;
                min_start = i;
            }
            _ => i += 1,
        }
    }
    out
}

/// Fins de "domaine" qui sont en realite des extensions de fichier (ex. logo@2x.png).
const EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "svg", "webp", "ico", "tif", "tiff", "js", "mjs", "css", "json", "xml",
    "html", "htm", "txt", "log", "dll", "exe", "msi", "zip", "dat", "db", "tmp", "bin", "mp3", "mp4", "pdf", "ttf", "woff",
];

/// Adresse techniquement plausible : ni nom de fichier, ni identifiant de message / piece jointe,
/// ni adresse de serveur interne Microsoft.
pub fn adresse_plausible(a: &str) -> bool {
    let a = a.to_ascii_lowercase();
    let Some((local, dom)) = a.rsplit_once('@') else { return false };
    if local.is_empty() || local.len() > 64 || dom.len() > 100 || local.starts_with('.') || local.ends_with('.') || local.contains("..") { return false; }
    let tld = dom.rsplit('.').next().unwrap_or("");
    if EXTENSIONS.contains(&tld) { return false; }
    if [".local", ".lan", ".internal", ".localdomain", ".corp"].iter().any(|s| dom.ends_with(s)) { return false; }
    if ["prod.outlook.com", "namprd", "eurprd", "outlook.office", "protection.outlook.com", "exchangelabs.com"].iter().any(|s| dom.contains(s)) { return false; }
    // identifiants de message / Content-ID : partie locale ou label de domaine en hexadecimal / chiffres
    let hexa = |s: &str| s.len() >= 8 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-' || c == '.') && s.chars().any(|c| c.is_ascii_digit());
    if (local.len() >= 12 && hexa(local)) || dom.split('.').any(hexa) { return false; }
    if local.len() >= 12 && local.chars().filter(|c| c.is_ascii_digit()).count() * 2 > local.len() { return false; }
    true
}

/// Adresse de service (pas celle d'une personne) : no-reply, notifications, Microsoft...
pub fn adresse_service(a: &str) -> bool {
    let a = a.to_ascii_lowercase();
    let Some((local, dom)) = a.rsplit_once('@') else { return true };
    const LOCAUX: &[&str] = &["noreply", "no-reply", "no_reply", "donotreply", "do-not-reply", "do_not_reply", "postmaster",
        "mailer-daemon", "notification", "notifications", "bounce", "bounces", "unsubscribe", "newsletter", "support", "nepasrepondre", "ne-pas-repondre"];
    const DOMAINES: &[&str] = &["microsoft.com", "microsoftonline.com", "office.com", "office365.com", "sharepointonline.com",
        "windows.com", "live.net", "example.com", "example.org", "exemple.fr", "contoso.com", "fabrikam.com", "sentry.io", "w3.org"];
    LOCAUX.iter().any(|l| local == *l || local.starts_with(&format!("{l}.")) || local.starts_with(&format!("{l}-")) || local.starts_with(&format!("{l}+")))
        || DOMAINES.iter().any(|d| dom == *d || dom.ends_with(&format!(".{d}")))
}

/// Adresses d'un texte, sans faux positifs evidents (fichiers, identifiants, services).
pub fn emails_filtrees(s: &str) -> Vec<String> {
    extract_emails(s).into_iter().filter(|a| adresse_plausible(a) && !adresse_service(a)).collect()
}

/// Domaine d'une adresse, en minuscules.
pub fn domaine(a: &str) -> String { a.rsplit_once('@').map(|(_, d)| d.to_ascii_lowercase()).unwrap_or_default() }

/// Adresses de prefs.js (Thunderbird/Betterbird) : user_pref("mail.identity.idN.useremail", "x@y");
pub fn thunderbird_emails(prefs: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in prefs.lines() {
        let l = line.trim();
        if !l.contains("\"mail.identity.") || !l.contains(".useremail\"") { continue; }
        if let Some(p) = l.find(".useremail\"") {
            let rest = &l[p + ".useremail\"".len()..];
            if let Some(q1) = rest.find('"') {
                let v = &rest[q1 + 1..];
                if let Some(q2) = v.find('"') {
                    if !v[..q2].is_empty() { out.push(v[..q2].to_string()); }
                }
            }
        }
    }
    out
}

/// Lit un CSV (separateur ',', guillemets doubles, BOM ignore). Renvoie l'en-tete et les lignes.
pub fn csv_parse(s: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let s = s.trim_start_matches('\u{feff}');
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut it = s.chars().peekable();
    let mut any = false;
    while let Some(c) = it.next() {
        any = true;
        if quoted {
            if c == '"' {
                if it.peek() == Some(&'"') { field.push('"'); it.next(); } else { quoted = false; }
            } else { field.push(c); }
        } else {
            match c {
                '"' => quoted = true,
                ',' => row.push(std::mem::take(&mut field)),
                '\r' => {}
                '\n' => { row.push(std::mem::take(&mut field)); rows.push(std::mem::take(&mut row)); any = false; }
                _ => field.push(c),
            }
        }
    }
    if any { row.push(field); rows.push(row); }
    rows.retain(|r| !(r.len() == 1 && r[0].is_empty()));
    if rows.is_empty() { return (Vec::new(), Vec::new()); }
    let head = rows.remove(0);
    (head, rows)
}

/// Lignes CSV en dictionnaires (cle = nom de colonne).
pub fn csv_records(s: &str) -> Vec<std::collections::HashMap<String, String>> {
    let (head, rows) = csv_parse(s);
    rows.into_iter().map(|r| head.iter().cloned().zip(r.into_iter().chain(std::iter::repeat(String::new()))).collect()).collect()
}

/// Ecrit un CSV a la maniere d'Export-Csv (tous les champs entre guillemets).
pub fn csv_write(head: &[&str], rows: &[Vec<String>]) -> String {
    let q = |v: &str| format!("\"{}\"", v.replace('"', "\"\""));
    let mut out = head.iter().map(|h| q(h)).collect::<Vec<_>>().join(",");
    out.push_str("\r\n");
    for r in rows {
        out.push_str(&r.iter().map(|v| q(v)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    out
}

/// Correspondance de nom de fichier avec jokers `*` et `?` (insensible a la casse).
pub fn wildcard(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut pi, mut ni, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) { pi += 1; ni += 1; }
        else if pi < p.len() && p[pi] == '*' { star = Some(pi); pi += 1; mark = ni; }
        else if let Some(s) = star { pi = s + 1; mark += 1; ni = mark; }
        else { return false; }
    }
    while pi < p.len() && p[pi] == '*' { pi += 1; }
    pi == p.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn emails() {
        assert_eq!(extract_emails("x jean.dupont@logiqe.fr; <a@b.co>"), vec!["jean.dupont@logiqe.fr", "a@b.co"]);
        assert_eq!(extract_emails("user@host.fr.123 rien@local"), vec!["user@host.fr"]);
        assert!(extract_emails("@@ pas d'adresse").is_empty());
    }
    #[test]
    fn faux_positifs() {
        for faux in ["logo@2x.png", "icon@3x.jpg", "image001.png@01DA2B3C.4D5E6F70", "ABC123DEF456@EX01.domaine.local",
                     "a1b2c3d4e5f6a7b8@mail.fr", "20231105123456.abcdef@mx.fr", "user@namprd05.prod.outlook.com", "4815162342aa17@pages.fr"] {
            assert!(!adresse_plausible(faux), "{faux} devrait etre rejetee");
        }
        for vrai in ["jean.dupont@logiqe.fr", "compta2@cabinet-x.fr", "direction@ehpad.fr", "j.martin+tag@gmail.com", "x@tenant.onmicrosoft.com", "0612345678@free.fr", "cafe2024@resto.fr"] {
            assert!(adresse_plausible(vrai), "{vrai} devrait etre acceptee");
        }
        assert!(adresse_service("no-reply@sharepointonline.com"));
        assert!(adresse_service("noreply@site.fr"));
        assert!(adresse_service("a@email.microsoft.com"));
        assert!(!adresse_service("jean.dupont@logiqe.fr"));
        assert_eq!(emails_filtrees("logo@2x.png de: jean@logiqe.fr <noreply@x.fr>"), vec!["jean@logiqe.fr"]);
        assert_eq!(domaine("A@Logiqe.FR"), "logiqe.fr");
    }
    #[test]
    fn thunderbird() {
        let p = "user_pref(\"mail.identity.id1.useremail\", \"a@b.fr\");\nuser_pref(\"mail.identity.id1.fullName\", \"A\");";
        assert_eq!(thunderbird_emails(p), vec!["a@b.fr"]);
    }
    #[test]
    fn csv_aller_retour() {
        let s = csv_write(&["LocalPath", "RemotePath"], &[vec!["Z:".into(), "\\\\nas\\partage \"x\"".into()]]);
        let recs = csv_records(&format!("\u{feff}{s}"));
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0]["RemotePath"], "\\\\nas\\partage \"x\"");
    }
    #[test]
    fn decodage() {
        assert_eq!(decode(&[0xFF, 0xFE, b'a', 0, b':', 0]), "a:");
        assert_eq!(decode(&[0xEF, 0xBB, 0xBF, b'o', b'k']), "ok");
    }
    #[test]
    fn jokers() {
        assert!(wildcard("*.json", "Config.JSON"));
        assert!(wildcard("account.cfg", "account.cfg"));
        assert!(!wildcard("*.xml", "a.xmlx"));
    }
}
