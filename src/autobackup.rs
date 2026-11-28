//! Lecture du rapport HTML de Fab's AutoBackup 7 Pro ("Rapport_de_sauvegarde_-_*.htm").
//!
//! Le rapport liste, par utilisateur, un inventaire ("X : Bureau ("C:\...") : N Fichiers (*.*) - 1,2 GB"
//! ou "Pas de fichier a copier"), puis la copie, puis "La sauvegarde est terminee!".
//! Constat terrain : quand la sauvegarde rate un profil, les lignes "Bureau" / "Mes documents"
//! de cet utilisateur sont tout simplement ABSENTES, et le rapport se termine quand meme
//! par "La sauvegarde est terminee!". On ne peut donc pas se fier a son verdict.

/// Inventaire d'un dossier dans le rapport.
#[derive(Debug, Clone, PartialEq)]
pub enum Inventaire {
    /// "N Fichiers (*.*) - taille" (taille en octets, approximative car arrondie dans le rapport).
    Fichiers { n: u64, octets: u64 },
    /// "Pas de fichier a copier".
    Vide,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Utilisateur {
    pub nom: String,
    pub bureau: Option<Inventaire>,
    pub bureau_source: Option<String>,
    pub documents: Option<Inventaire>,
    pub documents_source: Option<String>,
}

/// Une ligne [ERREUR] du rapport.
#[derive(Debug, Clone, PartialEq)]
pub struct Erreur {
    pub utilisateur: Option<String>,
    /// Fichier source concerne, si la ligne en cite un.
    pub chemin: Option<String>,
    pub octets: u64,
    pub texte: String,
}

#[derive(Debug, Clone, Default)]
pub struct Rapport {
    pub termine: bool,
    pub annule: bool,
    pub utilisateurs: Vec<Utilisateur>,
    pub erreurs: Vec<Erreur>,
    /// Horodatage de la premiere ligne ("jj/mm/aaaa hh:mm:ss").
    pub debut: Option<String>,
}

impl Rapport {
    pub fn utilisateur(&self, nom: &str) -> Option<&Utilisateur> {
        self.utilisateurs.iter().find(|u| u.nom.eq_ignore_ascii_case(nom))
    }
    /// Erreurs de copie d'un utilisateur dont le fichier est sous `racine`.
    pub fn echecs_sous(&self, user: &str, racine: &str) -> Vec<&Erreur> {
        let r = racine.trim_end_matches('\\').to_lowercase();
        self.erreurs.iter().filter(|e| {
            e.utilisateur.as_deref().map(|u| u.eq_ignore_ascii_case(user)).unwrap_or(false)
                && e.chemin.as_deref().map(|c| c.to_lowercase().starts_with(&format!("{r}\\"))).unwrap_or(false)
        }).collect()
    }
}

/// "1,11 KB" / "521.05 MB" / "559 bytes" -> octets (unites binaires, comme AutoBackup).
pub fn taille(s: &str) -> Option<u64> {
    let s = s.trim();
    let (num, unit) = s.rsplit_once(' ')?;
    let v: f64 = num.replace(' ', "").replace(',', ".").parse().ok()?;
    let m: f64 = match unit.to_ascii_lowercase().as_str() {
        "bytes" | "byte" | "octets" | "octet" | "b" => 1.0,
        "kb" | "ko" => 1024.0,
        "mb" | "mo" => 1024.0 * 1024.0,
        "gb" | "go" => 1024.0 * 1024.0 * 1024.0,
        "tb" | "to" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((v * m).round() as u64)
}

/// "N Fichiers (*.*) - 1,2 GB" | "Pas de fichier a copier"
fn inventaire(s: &str) -> Option<Inventaire> {
    let s = s.trim();
    if s.to_lowercase().starts_with("pas de fichier") { return Some(Inventaire::Vide); }
    let (n, reste) = s.split_once(' ')?;
    let n: u64 = n.parse().ok()?;
    let octets = reste.rsplit_once(" - ").and_then(|(_, t)| taille(t)).unwrap_or(0);
    Some(Inventaire::Fichiers { n, octets })
}

/// Retire les balises HTML et decode les quelques entites utilisees.
fn texte(ligne: &str) -> String {
    let mut out = String::with_capacity(ligne.len());
    let mut dans_balise = false;
    for c in ligne.chars() {
        match c {
            '<' => dans_balise = true,
            '>' => dans_balise = false,
            c if !dans_balise => out.push(c),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ").replace("&quot;", "\"").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").trim().to_string()
}

/// "26/11/2026 13:39:40 : reste" -> (horodatage, reste)
fn horodatage(t: &str) -> Option<(&str, &str)> {
    let b = t.as_bytes();
    if t.len() < 22 || !b[..19].is_ascii() || b[2] != b'/' || b[5] != b'/' || b[13] != b':' { return None; }
    let (h, reste) = t.split_at(19);
    Some((h, reste.strip_prefix(" : ")?))
}

/// Texte entre les premiers guillemets.
fn entre_guillemets(s: &str) -> Option<String> {
    let a = s.find('"')?;
    let b = s[a + 1..].find('"')? + a + 1;
    Some(s[a + 1..b].to_string())
}

pub fn analyser(html: &str) -> Rapport {
    let mut r = Rapport::default();
    for ligne in html.lines() {
        let t = texte(ligne);
        if t.is_empty() { continue; }
        let (est_erreur, t) = match t.strip_prefix("[ERREUR]") { Some(x) => (true, x.trim()), None => (false, t.as_str()) };
        let Some((h, reste)) = horodatage(t) else { continue };
        if r.debut.is_none() { r.debut = Some(h.to_string()); }

        if est_erreur {
            if reste.to_lowercase().contains("annul") { r.annule = true; }
            if reste.starts_with("Il y a des erreurs") { continue; } // simple recapitulatif
            // "user : "chemin" (123 bytes) : motif"  |  "user : Le fichier source est introuvable "chemin""  |  "Acces refuse : ..."
            let (user, corps) = match reste.split_once(" : ") {
                Some((u, c)) if !u.contains('"') && r.utilisateurs.iter().any(|x| x.nom.eq_ignore_ascii_case(u)) => (Some(u.to_string()), c),
                _ => (None, reste),
            };
            let chemin = entre_guillemets(corps);
            let octets = corps.find(" bytes)").and_then(|i| corps[..i].rsplit('(').next()).and_then(|n| n.trim().parse().ok()).unwrap_or(0);
            // "La copie a echoue, passage au fichier suivant" double la ligne precedente : on l'ignore.
            if corps.to_lowercase().starts_with("la copie a ") { continue; }
            r.erreurs.push(Erreur { utilisateur: user, chemin, octets, texte: corps.to_string() });
            continue;
        }
        if reste.starts_with("La sauvegarde est termin") { r.termine = true; continue; }
        if let Some(nom) = reste.strip_prefix("Traitement de : ") {
            // debut d'un utilisateur : "Traitement de : Direction (Compte Microsoft associe : ...)"
            let nom = match nom.find(" (Compte") { Some(i) => &nom[..i], None => nom }.trim();
            if !nom.is_empty() && !nom.contains('"') && r.utilisateur(nom).is_none() {
                r.utilisateurs.push(Utilisateur { nom: nom.to_string(), ..Default::default() });
            }
            continue;
        }
        // lignes "user : ..."
        let Some((user, corps)) = reste.split_once(" : ") else { continue };
        let Some(u) = r.utilisateurs.iter_mut().find(|x| x.nom.eq_ignore_ascii_case(user)) else { continue };
        // (libelles francais ; variantes anglaises si l'interface d'AutoBackup est en anglais)
        if let Some(x) = corps.strip_prefix("Bureau (\"").or_else(|| corps.strip_prefix("Desktop (\"")) {
            if let Some((chemin, inv)) = x.split_once("\") : ") {
                u.bureau_source = Some(chemin.to_string());
                u.bureau = inventaire(inv);
            }
        } else if let Some(inv) = corps.strip_prefix("Mes documents : ").or_else(|| corps.strip_prefix("My Documents : ")) {
            u.documents = inventaire(inv);
        } else if let Some(x) = corps.strip_prefix("Traitement de : Mes documents (\"") {
            u.documents_source = x.split_once('"').map(|(c, _)| c.to_string());
        } else if let Some(x) = corps.strip_prefix("Traitement de : Bureau (\"") {
            if u.bureau_source.is_none() { u.bureau_source = x.split_once('"').map(|(c, _)| c.to_string()); }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ligne(t: &str) -> String { format!("  <tr>\n    <td bgcolor=\"#FFFFFF\">{t}</td>\n  </tr>") }

    fn rapport_type() -> String {
        [
            "26/11/2026 13:39:31 : Création d'un cliché VSS (C:\\)",
            "26/11/2026 13:39:40 : Traitement de : alice (Compte Microsoft associé : )",
            "26/11/2026 13:39:40 : alice : Bureau (\"C:\\Users\\alice\\Desktop\") : 12 Fichiers (*.*) - 1,5 MB",
            "26/11/2026 13:39:40 : alice : Mes documents : Pas de fichier à copier",
            "26/11/2026 13:39:45 : Traitement de : bob",
            "26/11/2026 13:39:45 : bob : Papier peint du bureau (\"c:\\users\\bob\\themes\") : 1 Fichiers (logo.jpg) - 18,24 KB",
            "26/11/2026 13:40:00 : Traitement de : Public",
            "26/11/2026 13:44:49 : alice : Traitement de : Bureau (\"C:\\Users\\alice\\Desktop\")",
            "26/11/2026 13:44:50 : alice : Traitement de : Mes documents (\"C:\\Users\\alice\\Documents\")",
            "[ERREUR] 26/11/2026 13:45:00 : alice : \"C:\\Users\\alice\\Desktop\\boite.pst\" (4026680320 bytes) : fichier en cours d'utilisation",
            "[ERREUR] 26/11/2026 13:45:00 : alice : La copie a échoué, passage au fichier suivant",
            "26/11/2026 14:08:42 : La sauvegarde est terminée!",
        ].iter().map(|l| ligne(l)).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn tailles() {
        assert_eq!(taille("559 bytes"), Some(559));
        assert_eq!(taille("1,5 KB"), Some(1536));
        assert_eq!(taille("521.05 MB"), Some((521.05f64 * 1048576.0).round() as u64));
        assert_eq!(taille("2 GB"), Some(2 * 1024 * 1024 * 1024));
        assert_eq!(taille("n'importe quoi"), None);
    }

    #[test]
    fn lecture_rapport() {
        let r = analyser(&rapport_type());
        assert!(r.termine && !r.annule);
        assert_eq!(r.debut.as_deref(), Some("26/11/2026 13:39:31"));
        assert_eq!(r.utilisateurs.iter().map(|u| u.nom.as_str()).collect::<Vec<_>>(), vec!["alice", "bob", "Public"]);
        let a = r.utilisateur("ALICE").unwrap();
        assert_eq!(a.bureau, Some(Inventaire::Fichiers { n: 12, octets: 1572864 }));
        assert_eq!(a.bureau_source.as_deref(), Some("C:\\Users\\alice\\Desktop"));
        assert_eq!(a.documents, Some(Inventaire::Vide));
        assert_eq!(a.documents_source.as_deref(), Some("C:\\Users\\alice\\Documents"));
        // bob : profil saute par AutoBackup (aucune ligne Bureau / Mes documents)
        let b = r.utilisateur("bob").unwrap();
        assert!(b.bureau.is_none() && b.documents.is_none());
        // une seule erreur (la ligne "La copie a echoue" est ignoree)
        assert_eq!(r.erreurs.len(), 1);
        assert_eq!(r.erreurs[0].octets, 4026680320);
        assert_eq!(r.echecs_sous("alice", "C:\\Users\\alice\\Desktop").len(), 1);
        assert!(r.echecs_sous("alice", "C:\\Users\\alice\\Documents").is_empty());
    }

    #[test]
    fn sauvegarde_annulee() {
        let h = [
            "20/10/2026 11:00:00 : Traitement de : c",
            "[ERREUR] 20/10/2026 11:21:38 : Opération annulée par l'utilisateur",
        ].iter().map(|l| ligne(l)).collect::<Vec<_>>().join("\n");
        let r = analyser(&h);
        assert!(r.annule && !r.termine);
    }
}
