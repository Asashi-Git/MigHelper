//! Mise a jour : comparaison de versions et lecture de la release GitHub.

/// "v2.10.3" / "2.10" -> [2, 10, 3] (parties manquantes = 0, suffixe "-beta" ignore).
pub fn parse(v: &str) -> Option<[u64; 3]> {
    let v = v.trim().trim_start_matches(|c: char| c == 'v' || c == 'V');
    let v = v.split(|c: char| c == '-' || c == '+').next()?;
    let mut out = [0u64; 3];
    let mut n = 0;
    for (i, p) in v.split('.').enumerate() {
        if i >= 3 { break; }
        out[i] = p.parse().ok()?;
        n += 1;
    }
    if n == 0 { None } else { Some(out) }
}

/// true si `distante` est strictement plus recente que `locale`.
pub fn plus_recente(distante: &str, locale: &str) -> bool {
    match (parse(distante), parse(locale)) {
        (Some(d), Some(l)) => d > l,
        _ => false,
    }
}

/// Release disponible : version, URL de telechargement de l'exe, taille attendue.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub taille: u64,
}

/// Lit la reponse de l'API GitHub `releases/latest` et cherche l'asset `nom_exe`.
pub fn lire_release(json: &str, nom_exe: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("reponse GitHub illisible : {e}"))?;
    let tag = v.get("tag_name").and_then(|t| t.as_str()).ok_or("aucune version publiee")?;
    let asset = v.get("assets").and_then(|a| a.as_array()).into_iter().flatten()
        .find(|a| a.get("name").and_then(|n| n.as_str()).map(|n| n.eq_ignore_ascii_case(nom_exe)).unwrap_or(false))
        .ok_or_else(|| format!("la version {tag} ne contient pas {nom_exe}"))?;
    Ok(Release {
        version: tag.trim_start_matches(|c: char| c == 'v' || c == 'V').to_string(),
        url: asset.get("browser_download_url").and_then(|u| u.as_str()).ok_or("URL de telechargement absente")?.to_string(),
        taille: asset.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comparaison() {
        assert!(plus_recente("v2.2.0", "2.1.0"));
        assert!(plus_recente("2.10.0", "2.9.9"));
        assert!(!plus_recente("v2.1.0", "2.1.0"));
        assert!(!plus_recente("v2.0.9", "2.1.0"));
        assert!(!plus_recente("n'importe quoi", "2.1.0"));
        assert_eq!(parse("v3-beta"), Some([3, 0, 0]));
    }
    #[test]
    fn release_github() {
        let j = r#"{"tag_name":"v2.3.1","assets":[{"name":"autre.zip","browser_download_url":"https://x/autre.zip","size":1},
                    {"name":"mighelper.exe","browser_download_url":"https://github.com/o/r/releases/download/v2.3.1/mighelper.exe","size":1900000}]}"#;
        let r = lire_release(j, "mighelper.exe").unwrap();
        assert_eq!(r, Release { version: "2.3.1".into(), url: "https://github.com/o/r/releases/download/v2.3.1/mighelper.exe".into(), taille: 1900000 });
        assert!(lire_release(r#"{"message":"Not Found"}"#, "mighelper.exe").is_err());
    }
}
