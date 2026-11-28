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
