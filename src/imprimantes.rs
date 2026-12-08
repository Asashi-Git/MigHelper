//! Imprimantes : catalogue "modele -> driver" et regles de reinstallation.
//!
//! Catalogue (drivers/imprimantes/catalogue.txt, integre a l'exe), une ligne par modele :
//!     motif ; driver ; fichier (relatif a drivers/imprimantes)
//! - motif (jokers `*`, sans casse) : compare au nom du DRIVER de l'ancienne imprimante, puis a
//!   son NOM. La premiere ligne qui correspond gagne. Lignes vides et `#` ignorees.
//! - fichier `.inf` : driver ajoute directement ; `driver` = nom exact ecrit dans le .inf.
//! - fichier `.exe` : installeur du fabricant, lance (avec les droits administrateur) ; `driver` =
//!   motif(s) du nom de driver qu'il installe, separes par `|`, par ordre de preference
//!   (ex. `*MX-3051*PCL6*|*MX-3051*`).

use crate::text::wildcard;

#[derive(Debug, Clone, PartialEq)]
pub struct Entree {
    pub motif: String,
    pub driver: String,
    pub inf: String,
}

impl Entree {
    /// Installeur du fabricant (.exe) plutot qu'un driver .inf.
    pub fn est_installeur(&self) -> bool { self.inf.to_lowercase().ends_with(".exe") }
}

/// Nom de driver installe correspondant a `motifs` ("a|b", par ordre de preference).
pub fn choisir_driver<'a>(motifs: &str, installes: &'a [String]) -> Option<&'a String> {
    motifs.split('|').map(str::trim).filter(|m| !m.is_empty())
        .find_map(|m| installes.iter().find(|d| wildcard(m, d.trim())))
}

pub fn lire_catalogue(txt: &str) -> Vec<Entree> {
    let mut out = Vec::new();
    for l in txt.lines() {
        let l = l.trim().trim_start_matches('\u{feff}');
        if l.is_empty() || l.starts_with('#') { continue; }
        let c: Vec<&str> = l.splitn(3, ';').map(str::trim).collect();
        if c.len() == 3 && !c[0].is_empty() && !c[1].is_empty() && !c[2].is_empty() {
            out.push(Entree { motif: c[0].into(), driver: c[1].into(), inf: c[2].replace('\\', "/") });
        }
    }
    out
}

/// Entree du catalogue pour une imprimante (driver d'abord, puis nom).
pub fn trouver<'a>(cat: &'a [Entree], driver: &str, nom: &str) -> Option<&'a Entree> {
    cat.iter().find(|e| wildcard(&e.motif, driver.trim())).or_else(|| cat.iter().find(|e| wildcard(&e.motif, nom.trim())))
}

/// Imprimante virtuelle ou logicielle (PDF, XPS, OneNote, Fax...) : jamais reinstallee.
pub fn virtuelle(nom: &str, driver: &str, port: &str) -> bool {
    let (n, d, p) = (nom.to_lowercase(), driver.to_lowercase(), port.to_lowercase());
    ["microsoft print to pdf", "microsoft xps", "onenote", "send to", "fax", "pdf", "snagit", "adobe pdf", "pdfcreator", "cutepdf"]
        .iter().any(|v| n.contains(v) || d.contains(v))
        || ["portprompt:", "nul:", "file:", "shrfax:", "xps"].iter().any(|v| p.starts_with(v))
}

/// Adresse IPv4 contenue dans un nom de port ("IP_192.168.1.50", "192.168.1.50_1"...).
pub fn ip_du_port(port: &str) -> Option<String> {
    let b = port.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !b[i - 1].is_ascii_digit() && b[i - 1] != b'.') {
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') { j += 1; }
            let cand = port[i..j].trim_end_matches('.');
            let parts: Vec<&str> = cand.split('.').collect();
            if parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u16>().map(|v| v <= 255).unwrap_or(false)) {
                return Some(cand.to_string());
            }
            i = j;
        } else {
            i += 1;
        }
    }
    None
}

/// Adresse (IP ou nom) d'une URL WSD "http://192.168.1.50:80/..." ou d'une valeur brute.
pub fn hote_url(url: &str) -> Option<String> {
    let s = url.trim();
    let s = s.split("://").nth(1).unwrap_or(s);
    let h = s.split(['/', '?']).next().unwrap_or("");
    let h = if h.starts_with('[') { h } else { h.split(':').next().unwrap_or("") };
    if h.is_empty() || h.contains(' ') { None } else { Some(h.to_string()) }
}

/// Chaine PowerShell entre apostrophes.
pub fn ps(s: &str) -> String { format!("'{}'", s.replace('\'', "''")) }

#[cfg(test)]
mod tests {
    use super::*;
    const CAT: &str = "# commentaire\n\n*MX-3051*; SHARP MX-3051 PCL6 ; Sharp\\su0emfra.inf\nHP*;HP Universal Printing PCL 6;HP/hpcu270u.inf\nincomplet;x\n";
    #[test]
    fn catalogue() {
        let c = lire_catalogue(CAT);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0], Entree { motif: "*MX-3051*".into(), driver: "SHARP MX-3051 PCL6".into(), inf: "Sharp/su0emfra.inf".into() });
        assert_eq!(trouver(&c, "SHARP MX-3051 PCL6", "Copieur").map(|e| e.inf.as_str()), Some("Sharp/su0emfra.inf"));
        assert_eq!(trouver(&c, "sharp mx-3051 ps", "x").map(|e| e.motif.as_str()), Some("*MX-3051*"));
        assert_eq!(trouver(&c, "Pilote inconnu", "HP LaserJet Accueil").map(|e| e.motif.as_str()), Some("HP*"));
        assert!(trouver(&c, "Canon iR", "Canon").is_none());
    }
    #[test]
    fn catalogue_reel() {
        let c = lire_catalogue(include_str!("../drivers/imprimantes/catalogue.txt"));
        let sharp = "SH_D20_PCL6_PS_2203a_EnglishUS_64bit.exe";
        let sharp_d33 = "SH_D33_PCL6_PS_2609a_English_64bit.exe";
        assert_eq!(trouver(&c, "SHARP MX-3051 PCL6", "Copieur").map(|e| e.inf.as_str()), Some(sharp));
        assert_eq!(trouver(&c, "SHARP BP-50C31 PCL6", "Copieur").map(|e| e.inf.as_str()), Some(sharp_d33));
        assert_eq!(trouver(&c, "Pilote inconnu", "SHARP BP-50C31 PCL6").map(|e| e.inf.as_str()), Some(sharp_d33));
        let hp = "HPEasyStart-16.2.1-LJ4101-4104_UW_4_1_54_4_5330_Webpack.exe";
        assert_eq!(trouver(&c, "HP Universal Printing PCL 6", "Accueil").map(|e| e.inf.as_str()), Some(hp));
        assert_eq!(trouver(&c, "hp universal printing pcl 6 (v7.3.0)", "Accueil").map(|e| e.inf.as_str()), Some(hp));
        assert!(trouver(&c, "HP Universal Printing PS", "Accueil").is_none());
    }
    #[test]
    fn installeurs() {
        let c = lire_catalogue("*MX-3051* ; *MX-3051*PCL6*|*MX-3051* ; SH_D20.exe\n");
        assert!(c[0].est_installeur());
        let installes: Vec<String> = vec!["Microsoft Print To PDF".into(), "SHARP MX-3051 PS".into(), "SHARP MX-3051 PCL6".into()];
        assert_eq!(choisir_driver(&c[0].driver, &installes).map(String::as_str), Some("SHARP MX-3051 PCL6"));
        assert_eq!(choisir_driver("*MX-3051*PCL6*|*MX-3051*", &installes[..2]).map(String::as_str), Some("SHARP MX-3051 PS"));
        assert_eq!(choisir_driver("SHARP MX-3051 PCL6", &installes).map(String::as_str), Some("SHARP MX-3051 PCL6"));
        assert!(choisir_driver("*MX-4071*", &installes).is_none());
    }
    #[test]
    fn virtuelles() {
        assert!(virtuelle("Microsoft Print to PDF", "Microsoft Print To PDF", "PORTPROMPT:"));
        assert!(virtuelle("OneNote (Desktop)", "Send to Microsoft OneNote 16 Driver", "nul:"));
        assert!(virtuelle("Fax", "Microsoft Shared Fax Driver", "SHRFAX:"));
        assert!(!virtuelle("Sharp Accueil", "SHARP MX-3051 PCL6", "IP_192.168.1.50"));
    }
    #[test]
    fn adresses() {
        assert_eq!(ip_du_port("IP_192.168.1.50").as_deref(), Some("192.168.1.50"));
        assert_eq!(ip_du_port("10.0.0.7_1").as_deref(), Some("10.0.0.7"));
        assert_eq!(ip_du_port("WSD-1234-5678"), None);
        assert_eq!(ip_du_port("USB001"), None);
        assert_eq!(ip_du_port("1.2.3.999"), None);
        assert_eq!(hote_url("http://192.168.1.50:80/wsd").as_deref(), Some("192.168.1.50"));
        assert_eq!(hote_url("192.168.1.9").as_deref(), Some("192.168.1.9"));
        assert_eq!(ps("Copieur d'accueil"), "'Copieur d''accueil'");
    }
}
