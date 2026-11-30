//! Lecteurs reseau : chemins UNC et changement d'adresse du NAS.

/// Serveur d'un chemin UNC : "\\192.168.1.10\Compta\2024" -> "192.168.1.10".
pub fn hote(unc: &str) -> Option<String> {
    let s = unc.trim().strip_prefix("\\\\")?;
    let h = s.split('\\').next()?.trim();
    if h.is_empty() { None } else { Some(h.to_string()) }
}

/// Remplace le serveur d'un chemin UNC si c'est `ancien` (sans tenir compte de la casse).
pub fn changer_hote(unc: &str, ancien: &str, nouveau: &str) -> String {
    match hote(unc) {
        Some(h) if h.eq_ignore_ascii_case(ancien) => {
            let reste = &unc.trim()[2 + h.len()..];
            format!("\\\\{nouveau}{reste}")
        }
        _ => unc.to_string(),
    }
}

/// Adresse saisie par le technicien : "192.168.1.20", "\\192.168.1.20\", "nas01"...
/// Renvoie le nom / l'IP nettoye, ou une erreur lisible.
pub fn adresse_saisie(s: &str) -> Result<String, String> {
    let a = s.trim().trim_start_matches(['\\', '/']).trim_end_matches(['\\', '/']).trim();
    if a.is_empty() { return Err("adresse vide".into()); }
    if a.contains(['\\', '/', ' ']) { return Err(format!("« {a} » : une adresse seule est attendue (ex. 192.168.1.20), sans partage ni espace")); }
    if a.chars().all(|c| c.is_ascii_digit() || c == '.') {
        let p: Vec<&str> = a.split('.').collect();
        if p.len() != 4 || !p.iter().all(|x| x.parse::<u16>().map(|v| v <= 255).unwrap_or(false) && !x.is_empty()) {
            return Err(format!("« {a} » n'est pas une adresse IP valide"));
        }
    }
    Ok(a.to_string())
}

/// Serveurs distincts des chemins (ordre d'apparition).
pub fn hotes(chemins: &[String]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for c in chemins {
        if let Some(h) = hote(c) { if !v.iter().any(|x| x.eq_ignore_ascii_case(&h)) { v.push(h); } }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unc() {
        assert_eq!(hote(r"\\192.168.1.10\Compta\2024").as_deref(), Some("192.168.1.10"));
        assert_eq!(hote(r"\\NAS"), Some("NAS".into()));
        assert_eq!(hote(r"C:\x"), None);
        assert_eq!(changer_hote(r"\\192.168.1.10\Compta", "192.168.1.10", "10.0.0.5"), r"\\10.0.0.5\Compta");
        assert_eq!(changer_hote(r"\\nas\Public\a b", "NAS", "10.0.0.5"), r"\\10.0.0.5\Public\a b");
        assert_eq!(changer_hote(r"\\autre\x", "nas", "10.0.0.5"), r"\\autre\x");
        assert_eq!(hotes(&[r"\\a\x".into(), r"\\A\y".into(), r"\\b\z".into()]), vec!["a", "b"]);
    }
    #[test]
    fn saisie() {
        assert_eq!(adresse_saisie(" 192.168.1.20 ").unwrap(), "192.168.1.20");
        assert_eq!(adresse_saisie(r"\\192.168.1.20\").unwrap(), "192.168.1.20");
        assert_eq!(adresse_saisie("nas01").unwrap(), "nas01");
        assert!(adresse_saisie("").is_err());
        assert!(adresse_saisie("192.168.1").is_err());
        assert!(adresse_saisie("192.168.1.300").is_err());
        assert!(adresse_saisie(r"\\192.168.1.20\Compta").is_err());
    }
}
