//! Lecture des fichiers .rdp (format "cle:type:valeur", type = s | i | b).

use std::collections::BTreeMap;

/// Renvoie toutes les cles d'un fichier .rdp.
pub fn parse(content: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for line in content.lines() {
        if let Some((key, rest)) = line.split_once(':') {
            if let Some((ty, val)) = rest.split_once(':') {
                if matches!(ty, "s" | "i" | "b") {
                    m.insert(key.trim().to_string(), val.to_string());
                }
            }
        }
    }
    m
}

/// Champs cles (nom lisible, valeur) pour le resume, dans l'ordre.
pub fn resume(content: &str) -> Vec<(&'static str, String)> {
    let m = parse(content);
    let champs = [
        ("full address", "Adresse serveur"),
        ("alternate full address", "Adresse (alternative)"),
        ("username", "Utilisateur"),
        ("domain", "Domaine"),
        ("gatewayhostname", "Passerelle RDGW"),
        ("server port", "Port"),
    ];
    let mut out = Vec::new();
    for (cle, libelle) in champs {
        if let Some(v) = m.get(cle) {
            if !v.is_empty() { out.push((libelle, v.clone())); }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::resume;
    #[test]
    fn extrait_champs() {
        let c = "full address:s:192.168.1.10:3390\r\nusername:s:CONTOSO\\jdupont\r\ndomain:s:CONTOSO\r\ngatewayhostname:s:gw.contoso.com\r\nserver port:i:3389\r\nscreen mode id:i:2\r\n";
        let r = resume(c);
        assert_eq!(r[0], ("Adresse serveur", "192.168.1.10:3390".to_string()));
        assert_eq!(r[1], ("Utilisateur", "CONTOSO\\jdupont".to_string()));
        assert!(r.iter().any(|(k, v)| *k == "Passerelle RDGW" && v == "gw.contoso.com"));
    }
}
