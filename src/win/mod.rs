//! Couche Windows : moteur de sauvegarde / restauration (equivalent du script PowerShell v8).

pub mod apparence;
pub mod autobackup;
pub mod backup;
pub mod browsers;
pub mod imprimantes;
pub mod mail;
pub mod majwin;
pub mod pst;
pub mod raccourcis;
pub mod reglages;
pub mod restore;
pub mod sys;
pub mod update;

use std::io::Write;
use std::path::{Path, PathBuf};

/// Messages du moteur vers l'interface.
pub enum Msg {
    Log(String),
    Step(String),
    Done { dossier: Option<PathBuf>, erreurs: usize },
    /// Etat de la verification de mise a jour (texte affiche en bas de la fenetre).
    MajInfo(String),
    /// Une version plus recente est disponible sur GitHub.
    MajDispo(mighelper_core::version::Release),
    /// Mise a jour installee : relancer cet exe.
    MajPrete(PathBuf),
    /// Avancement du telechargement de la mise a jour (texte de la ligne d etat).
    MajProgres(String),
    MajErreur(String),
    /// Resultat du ping du serveur interne (pastille sous l etat de mise a jour).
    Ping(bool),
    /// Resultat du ping du NAS de l EHPAD (adresse reglable).
    PingNas(bool),
    /// Etat de la mise a jour Windows 11 du disque (texte court, niveau 0 info / 1 ok / 2 en cours / 3 erreur).
    WinMaj(String, u8),
}

/// Contexte d'execution : journal (interface + fichier) et compteur d'erreurs.
pub struct Ctx {
    sink: Box<dyn Fn(Msg) + Send>,
    pub log_file: Option<PathBuf>,
    pub erreurs: usize,
}

impl Ctx {
    pub fn new(sink: Box<dyn Fn(Msg) + Send>) -> Self { Ctx { sink, log_file: None, erreurs: 0 } }
    pub fn log(&mut self, m: &str) {
        (self.sink)(Msg::Log(m.to_string()));
        if let Some(f) = &self.log_file {
            let new = !f.exists();
            if let Ok(mut h) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
                if new { let _ = h.write_all(b"\xEF\xBB\xBF"); }
                let _ = h.write_all(format!("{m}\r\n").as_bytes());
            }
        }
    }
    pub fn ok(&mut self, m: &str) { self.log(&format!("OK      : {m}")); }
    pub fn err(&mut self, m: &str) { self.erreurs += 1; self.log(&format!("ERREUR  : {m}")); }
    pub fn step(&mut self, m: &str) {
        (self.sink)(Msg::Step(m.to_string()));
        self.log("");
        self.log(&format!("--- {} ---", m.to_uppercase()));
    }
    pub fn done(&self, dossier: Option<PathBuf>) { (self.sink)(Msg::Done { dossier, erreurs: self.erreurs }); }
}

/// Ecrit un fichier texte UTF-8 avec BOM (lisible par le Bloc-notes, comme Out-File -Encoding UTF8).
pub fn write_txt(p: &Path, s: &str) -> std::io::Result<()> {
    let mut b = Vec::with_capacity(s.len() + 3);
    b.extend_from_slice(b"\xEF\xBB\xBF");
    b.extend_from_slice(s.replace("\r\n", "\n").replace('\n', "\r\n").as_bytes());
    std::fs::write(p, b)
}

pub fn read_text(p: &Path) -> Option<String> { std::fs::read(p).ok().map(|b| mighelper_core::text::decode(&b)) }

/// Parcours recursif (sans suivre les liens/jonctions), profondeur limitee.
pub fn walk(dir: &Path, max_depth: usize, out: &mut Vec<PathBuf>, keep: &dyn Fn(&Path) -> bool) {
    use std::os::windows::fs::MetadataExt;
    const REPARSE: u32 = 0x400;
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(md) = std::fs::symlink_metadata(e.path()) else { continue };
        if md.file_attributes() & REPARSE != 0 { continue; }
        if md.is_dir() {
            if max_depth > 0 { walk(&e.path(), max_depth - 1, out, keep); }
        } else if keep(&e.path()) {
            out.push(e.path());
        }
    }
}

pub fn file_name(p: &Path) -> String { p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() }

pub fn files_with_ext(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().map(|x| x.to_string_lossy().eq_ignore_ascii_case(ext)).unwrap_or(false))
        .collect();
    v.sort();
    v
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches('\\'))
}

#[cfg(test)]
mod tests {
    //! Tests de fumee en LECTURE SEULE sur le poste courant (aucune modification).
    use super::*;
    #[test]
    fn lecture_systeme_sans_panique() {
        assert!(sys::known_folder(&sys::FOLDERID_Desktop).is_some());
        assert_eq!(sys::today().len(), 10);
        let _ = sys::printers();
        let _ = sys::default_printer();
        let _ = sys::mapped_drives();
        assert!(!sys::processes().is_empty());
        let m = mail::detecter();
        let _ = (m.clients, m.comptes, m.autres);
        let _ = browsers::installed();
        let _ = restore::candidats();
        let (code, _) = sys::run("cmdkey.exe", &["/list"]);
        assert_eq!(code, 0);
    }

    #[test]
    fn export_favoris_vers_dossier_temporaire() {
        let logs = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l2 = logs.clone();
        let mut ctx = Ctx::new(Box::new(move |m| if let Msg::Log(s) = m { l2.lock().unwrap().push(s) }));
        let dir = std::env::temp_dir().join(format!("mighelper_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        backup::exporter_favoris(&mut ctx, &dir, "2000-01-01");
        let logs = logs.lock().unwrap().clone();
        for l in &logs { println!("{l}"); }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(ctx.erreurs, 0, "{logs:?}");
    }
}
