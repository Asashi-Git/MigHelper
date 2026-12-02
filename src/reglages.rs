//! Reglages de MigHelper (fichier `MigHelper.ini` a cote de l'exe) : lecture / ecriture du texte.
//!
//! Format : une ligne `cle=valeur` par reglage (lignes vides et commentaires `;` / `#` ignores).
//! Reglage actuel : `nas` = adresse IP du NAS de l'EHPAD apres migration.

/// Adresse du NAS par defaut (la plus courante).
pub const NAS_DEFAUT: [u8; 4] = [192, 168, 1, 15];
pub const CLE_NAS: &str = "nas";

/// Adresse IPv4 saisie ("192.168.1.20", espaces toleres autour). None si invalide.
pub fn ip(s: &str) -> Option<[u8; 4]> {
    let parts: Vec<&str> = s.trim().split('.').collect();
    if parts.len() != 4 { return None; }
    let mut r = [0u8; 4];
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit()) { return None; }
        r[i] = p.parse().ok()?;
    }
    // ni 0.x.x.x, ni multicast / reserve, ni broadcast
    if r[0] == 0 || r[0] >= 224 { return None; }
    Some(r)
}

pub fn ip_txt(ip: [u8; 4]) -> String { format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]) }

/// Valeur d'une cle (insensible a la casse).
pub fn valeur(texte: &str, cle: &str) -> Option<String> {
    texte.lines().map(str::trim).filter(|l| !l.starts_with(';') && !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(cle))
        .map(|(_, v)| v.trim().to_string())
}

/// Texte avec la cle remplacee (ou ajoutee) ; les autres lignes sont gardees telles quelles.
pub fn avec_valeur(texte: &str, cle: &str, v: &str) -> String {
    let mut fait = false;
    let mut lignes: Vec<String> = texte.lines().map(|l| {
        let t = l.trim();
        let c = !t.starts_with(';') && !t.starts_with('#') && t.split_once('=').map(|(k, _)| k.trim().eq_ignore_ascii_case(cle)).unwrap_or(false);
        if c && !fait { fait = true; format!("{cle}={v}") } else { l.to_string() }
    }).collect();
    if !fait {
        if lignes.is_empty() { lignes.push("; Reglages de MigHelper".into()); }
        lignes.push(format!("{cle}={v}"));
    }
    let mut s = lignes.join("\r\n");
    s.push_str("\r\n");
    s
}

/// Adresse du NAS lue dans le texte du fichier (defaut si absente ou invalide).
pub fn nas(texte: &str) -> [u8; 4] {
    valeur(texte, CLE_NAS).and_then(|v| ip(&v)).unwrap_or(NAS_DEFAUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresses() {
        assert_eq!(ip("192.168.1.20"), Some([192, 168, 1, 20]));
        assert_eq!(ip("  10.0.0.5 "), Some([10, 0, 0, 5]));
        for x in ["", "192.168.1", "192.168.1.256", "192.168.1.1.1", "a.b.c.d", "192.168..1", "0.1.2.3", "255.255.255.255", "192.168.1.-1", "1234.1.1.1"] {
            assert_eq!(ip(x), None, "{x}");
        }
        assert_eq!(ip_txt([192, 168, 1, 15]), "192.168.1.15");
    }

    #[test]
    fn fichier() {
        assert_eq!(nas(""), NAS_DEFAUT);
        assert_eq!(nas("; commentaire\r\nNAS = 192.168.10.3\r\n"), [192, 168, 10, 3]);
        assert_eq!(nas("nas=pas une ip"), NAS_DEFAUT);
        assert_eq!(nas("# nas=10.0.0.1"), NAS_DEFAUT);
        let t = avec_valeur("", CLE_NAS, "192.168.1.20");
        assert_eq!(nas(&t), [192, 168, 1, 20]);
        let t2 = avec_valeur(&format!("{t}autre=1\r\n"), CLE_NAS, "10.1.1.1");
        assert_eq!(nas(&t2), [10, 1, 1, 1]);
        assert_eq!(valeur(&t2, "autre").as_deref(), Some("1"));
        assert_eq!(t2.matches("nas=").count(), 1);
    }
}
