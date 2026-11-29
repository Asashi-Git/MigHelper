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
        ("full address", "Computer (ordinateur)"),
        ("alternate full address", "Adresse (alternative)"),
        ("username", "User name (utilisateur)"),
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

/// "Computer" affiche par la Connexion Bureau a distance (cle `full address`).
pub fn ordinateur(content: &str) -> Option<String> {
    parse(content).get("full address").map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// "User name" ecrit dans le fichier (cle `username`).
pub fn utilisateur(content: &str) -> Option<String> {
    parse(content).get("username").map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Nom d'hote sans le port ("srv:3390" -> "srv" ; IPv6 entre crochets conservee).
pub fn hote(adresse: &str) -> &str {
    let a = adresse.trim();
    if a.starts_with('[') {
        return match a.find(']') { Some(i) => &a[..=i], None => a };
    }
    match a.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => h,
        _ => a,
    }
}

/// Session d'un poste de direction (portable) : direction@..., directrice@..., directeur@...
/// Accepte aussi "DOMAINE\direction" et le nom seul.
pub fn session_direction(nom: &str) -> bool {
    let n = nom.trim().to_lowercase();
    let n = n.rsplit('\\').next().unwrap_or("");
    let n = n.split('@').next().unwrap_or("");
    matches!(n, "direction" | "directrice" | "directeur")
}

/// Sophos Connect SSO a installer : toujours sur un poste de direction (portable),
/// sinon seulement si l'utilisateur avait des .rdp et que le serveur interne ne repond pas.
pub fn sophos_requis(avait_rdp: bool, serveur_joignable: bool, direction: bool) -> bool {
    direction || (avait_rdp && !serveur_joignable)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hotes() {
        assert_eq!(hote("srv-ts:3390"), "srv-ts");
        assert_eq!(hote("10.10.10.26"), "10.10.10.26");
        assert_eq!(hote("[fe80::1]:3389"), "[fe80::1]");
    }
    #[test]
    fn direction() {
        assert!(session_direction("direction@domidep.fr"));
        assert!(session_direction("Directrice@x.fr"));
        assert!(session_direction(r"AzureAD\directeur"));
        assert!(session_direction("directeur"));
        assert!(!session_direction("directionadj@x.fr"));
        assert!(!session_direction("compta@x.fr"));
    }
    #[test]
    fn sophos() {
        assert!(sophos_requis(false, true, true));
        assert!(sophos_requis(true, false, false));
        assert!(!sophos_requis(true, true, false));
        assert!(!sophos_requis(false, false, false));
    }
    #[test]
    fn champs_mstsc() {
        let c = "full address:s:srv:3390\r\nusername:s:domidep\\OBouconne.Cpta1\r\n";
        assert_eq!(ordinateur(c).as_deref(), Some("srv:3390"));
        assert_eq!(utilisateur(c).as_deref(), Some(r"domidep\OBouconne.Cpta1"));
        assert_eq!(ordinateur("username:s:x\r\nfull address:s:\r\n"), None);
    }
    #[test]
    fn extrait_champs() {
        let c = "full address:s:192.168.1.10:3390\r\nusername:s:CONTOSO\\jdupont\r\ndomain:s:CONTOSO\r\ngatewayhostname:s:gw.contoso.com\r\nserver port:i:3389\r\nscreen mode id:i:2\r\n";
        let r = resume(c);
        assert_eq!(r[0], ("Computer (ordinateur)", "192.168.1.10:3390".to_string()));
        assert_eq!(r[1], ("User name (utilisateur)", "CONTOSO\\jdupont".to_string()));
        assert!(r.iter().any(|(k, v)| *k == "Passerelle RDGW" && v == "gw.contoso.com"));
    }
}
