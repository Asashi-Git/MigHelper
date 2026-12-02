//! Reglages persistants : fichier `MigHelper.ini` a cote de l'exe (il suit donc le disque de
//! migration d'un poste a l'autre). Absent = valeurs par defaut ; rien n'est cree tant qu'aucun
//! reglage n'est change.

use std::path::PathBuf;
use std::sync::Mutex;

use mighelper_core::reglages as r;

static NAS: Mutex<Option<[u8; 4]>> = Mutex::new(None);

fn fichier() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|d| d.join("MigHelper.ini"))
}

fn texte() -> String {
    fichier().and_then(|f| super::read_text(&f)).unwrap_or_default()
}

/// Adresse IP du NAS de l'EHPAD (reglage, 192.168.1.15 par defaut).
pub fn nas() -> [u8; 4] {
    let mut g = NAS.lock().unwrap_or_else(|e| e.into_inner());
    *g.get_or_insert_with(|| r::nas(&texte()))
}
pub fn nas_txt() -> String { r::ip_txt(nas()) }

/// Change l'adresse du NAS : appliquee tout de suite, puis enregistree dans `MigHelper.ini`.
/// Err = adresse appliquee pour cette fois seulement (fichier non enregistrable).
pub fn changer_nas(ip: [u8; 4]) -> Result<(), String> {
    *NAS.lock().unwrap_or_else(|e| e.into_inner()) = Some(ip);
    let f = fichier().ok_or("dossier de MigHelper introuvable")?;
    let t = r::avec_valeur(&texte(), r::CLE_NAS, &r::ip_txt(ip));
    std::fs::write(&f, t).map_err(|e| format!("{} : {e}", f.display()))
}
