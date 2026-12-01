//! PST Outlook : origine de la sauvegarde (poste / session / date) et plan de copie.
//!
//! La sauvegarde note dans `_restauration/origine.txt` le poste, la session, le dossier de profil
//! et la date. A la restauration, MigHelper va directement chercher les PST sauvegardes par
//! AutoBackup7Pro dans `BACKUP\<date>\<poste>\<session>\archive\OutlookPST` et les copie tous.

/// Poste, session et date de la sauvegarde (ancien poste).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Origine {
    pub poste: String,
    pub session: String,
    /// Nom du dossier de profil (C:\Users\<profil>) : c'est lui qu'AutoBackup utilise.
    pub profil: String,
    pub date: String,
}

impl Origine {
    pub fn ecrire(&self) -> String {
        format!("poste={}\nsession={}\nprofil={}\ndate={}\n", self.poste, self.session, self.profil, self.date)
    }
    pub fn lire(txt: &str) -> Origine {
        let mut o = Origine::default();
        for l in txt.lines() {
            let Some((k, v)) = l.trim().trim_start_matches('\u{feff}').split_once('=') else { continue };
            let v = v.trim().to_string();
            match k.trim().to_lowercase().as_str() {
                "poste" => o.poste = v,
                "session" => o.session = v,
                "profil" => o.profil = v,
                "date" => o.date = v,
                _ => {}
            }
        }
        o
    }
    /// Noms possibles du dossier de session chez AutoBackup (profil d'abord), sans doublon.
    pub fn sessions(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for s in [&self.profil, &self.session] {
            let s = s.trim();
            if !s.is_empty() && !v.iter().any(|x| x.eq_ignore_ascii_case(s)) { v.push(s.to_string()); }
        }
        v
    }
}

/// Date "AAAA-MM-JJ" d'un nom de rapport "_rapport_AAAA-MM-JJ.txt".
pub fn date_rapport(nom: &str) -> Option<String> {
    let n = nom.to_lowercase();
    let d = n.strip_prefix("_rapport_")?.strip_suffix(".txt")?;
    let b = d.as_bytes();
    (b.len() == 10 && b[4] == b'-' && b[7] == b'-' && d.chars().filter(|c| c.is_ascii_digit()).count() == 8).then(|| d.to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Copier le fichier `index` sous le nom `nom`.
    Copier { index: usize, nom: String },
    /// Meme nom et meme taille qu'un fichier deja retenu (AutoBackup le copie parfois deux fois).
    Doublon { index: usize },
    /// Fichier vide (0 octet).
    Vide { index: usize },
}

/// Plan de copie de PST (nom, taille) vers un seul dossier : doublons et vides ecartes,
/// noms identiques de tailles differentes renommes "nom (2).pst".
pub fn plan_copie(fichiers: &[(String, u64)]) -> Vec<Action> {
    let mut out = Vec::new();
    let mut retenus: Vec<(String, u64, String)> = Vec::new(); // (nom d'origine, taille, nom de destination)
    for (i, (nom, taille)) in fichiers.iter().enumerate() {
        if *taille == 0 { out.push(Action::Vide { index: i }); continue; }
        if retenus.iter().any(|(n, t, _)| n.eq_ignore_ascii_case(nom) && t == taille) { out.push(Action::Doublon { index: i }); continue; }
        let (base, ext) = match nom.rfind('.') { Some(p) => (&nom[..p], &nom[p..]), None => (nom.as_str(), "") };
        let mut dest = nom.clone();
        let mut k = 2;
        while retenus.iter().any(|(_, _, d)| d.eq_ignore_ascii_case(&dest)) { dest = format!("{base} ({k}){ext}"); k += 1; }
        retenus.push((nom.clone(), *taille, dest.clone()));
        out.push(Action::Copier { index: i, nom: dest });
    }
    out
}

/// Taille lisible ("1,5 Go", "320 Mo", "12 Ko").
pub fn taille(o: u64) -> String {
    const KO: f64 = 1024.0;
    let f = o as f64;
    if f >= KO * KO * KO { format!("{:.1} Go", f / (KO * KO * KO)).replace('.', ",") }
    else if f >= KO * KO { format!("{:.0} Mo", f / (KO * KO)) }
    else { format!("{:.0} Ko", (f / KO).ceil()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn origine() {
        let o = Origine { poste: "PC-IDEC".into(), session: "idec".into(), profil: "IDEC".into(), date: "2026-11-27".into() };
        assert_eq!(Origine::lire(&o.ecrire()), o);
        assert_eq!(o.sessions(), vec!["IDEC"]);
        let o2 = Origine::lire("\u{feff}poste=X\nprofil=jdupont.CABINET\nsession=jdupont\n");
        assert_eq!(o2.sessions(), vec!["jdupont.CABINET", "jdupont"]);
        assert_eq!(date_rapport("_rapport_2026-11-27.txt").as_deref(), Some("2026-11-27"));
        assert_eq!(date_rapport("_restauration_rapport_2026-11-27.txt"), None);
    }
    #[test]
    fn plan() {
        let f: Vec<(String, u64)> = vec![
            ("backup 09-07-2020.pst".into(), 100), ("Outlook.pst".into(), 50), ("archive1.pst".into(), 0),
            ("backup 09-07-2020.pst".into(), 100), ("Outlook.pst".into(), 70), ("Outlook (2).pst".into(), 5),
        ];
        assert_eq!(plan_copie(&f), vec![
            Action::Copier { index: 0, nom: "backup 09-07-2020.pst".into() },
            Action::Copier { index: 1, nom: "Outlook.pst".into() },
            Action::Vide { index: 2 },
            Action::Doublon { index: 3 },
            Action::Copier { index: 4, nom: "Outlook (2).pst".into() },
            Action::Copier { index: 5, nom: "Outlook (2) (2).pst".into() },
        ]);
        assert_eq!(taille(1610612736), "1,5 Go");
        assert_eq!(taille(5 * 1024 * 1024), "5 Mo");
    }
}
