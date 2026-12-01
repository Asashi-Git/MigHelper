//! Mise a jour cumulative Windows 11 du disque de migration, verifiee au lancement de MigHelper.
//!
//! Dossier `<disque>\<dossier>\Windows 11\Updates` (le script de deploiement y injecte tous les .msu,
//! sans les sous-dossiers) :
//! - dernier cumulatif Windows 11 25H2 x64 lu dans le Microsoft Update Catalog (build le plus eleve,
//!   hors preview) ; si celui du disque est plus ancien, telechargement (avec reprise) sous un nom
//!   provisoire, verification SHA-1 (empreinte contenue dans le nom Microsoft), puis mise en place ;
//! - l'ancien cumulatif part dans `Updates\old`, qui n'en garde qu'UN (le precedent est supprime).
//!   Le dossier Updates n'est jamais laisse sans mise a jour.

use std::path::{Path, PathBuf};

use super::update;
use mighelper_core::majwin::{self as mw, MajCatalogue, Sha1};
use mighelper_core::pst::taille;


/// Etat affiche dans l'interface.
pub enum Niveau { Info, Ok, EnCours, Erreur }

const SUFFIXE_PARTIEL: &str = ".partiel";

/// Dossier `Windows 11\Updates` du disque de migration : cherche a la racine des disques (et dans
/// leurs dossiers de premier niveau), en commencant par le disque de MigHelper.
pub fn dossier_updates() -> Option<PathBuf> {
    let mut disques: Vec<PathBuf> = Vec::new();
    if let Some(r) = std::env::current_exe().ok().and_then(|e| e.ancestors().last().map(Path::to_path_buf)) { disques.push(r); }
    for l in b'C'..=b'Z' { disques.push(PathBuf::from(format!("{}:\\", l as char))); }
    for d in disques {
        // pas les lecteurs reseau (lents, et ce n'est jamais le disque de migration)
        if super::sys::est_reseau(&d) { continue; }
        let direct = d.join("Windows 11").join("Updates");
        if direct.is_dir() { return Some(direct); }
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path().join("Windows 11").join("Updates");
            if p.is_dir() { return Some(p); }
        }
    }
    None
}

/// Mises a jour presentes (fichiers .msu du dossier, sans les sous-dossiers) : (chemin, KB).
fn presentes(dossier: &Path) -> Vec<(PathBuf, String)> {
    let mut v: Vec<(PathBuf, String)> = std::fs::read_dir(dossier).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().map(|e| e.eq_ignore_ascii_case("msu")).unwrap_or(false))
        .filter_map(|p| { let kb = mw::kb_du_fichier(&p.file_name()?.to_string_lossy())?; Some((p, kb)) }).collect();
    v.sort();
    v
}

/// SHA-1 d'un fichier (lecture par blocs de 4 Mo).
fn sha1_fichier(f: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut r = std::fs::File::open(f).map_err(|e| e.to_string())?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    loop {
        let n = r.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        h.ajouter(&buf[..n]);
    }
    Ok(h.finir())
}

/// Range le(s) ancien(s) cumulatif(s) dans `old` (qui n'en garde qu'un : son contenu precedent est supprime).
fn archiver(dossier: &Path, anciens: &[PathBuf]) -> Result<(), String> {
    if anciens.is_empty() { return Ok(()); }
    let old = dossier.join("old");
    std::fs::create_dir_all(&old).map_err(|e| format!("creation de {} impossible ({e})", old.display()))?;
    for e in std::fs::read_dir(&old).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_file() { std::fs::remove_file(&p).map_err(|e| format!("suppression de {} impossible ({e})", p.display()))?; }
    }
    for a in anciens {
        let n = a.file_name().map(|x| x.to_os_string()).unwrap_or_default();
        std::fs::rename(a, old.join(n)).map_err(|e| format!("deplacement de {} impossible ({e})", a.display()))?;
    }
    Ok(())
}

/// Verification (et telechargement si besoin) ; `etat` recoit le texte court affiche dans l'interface,
/// `journal` les lignes ajoutees au journal de l'application.
pub fn verifier(etat: &dyn Fn(String, Niveau), journal: &dyn Fn(String)) {
    const P: &str = "WINDOWS : ";
    let Some(dossier) = dossier_updates() else { etat("Win11 : disque absent".into(), Niveau::Info); return; };
    let ici = presentes(&dossier);

    let liste: Vec<MajCatalogue> = match update::get_texte(mw::URL_RECHERCHE) {
        Ok(h) => mw::lire_recherche(&h),
        Err(e) => { etat("Win11 non verifie".into(), Niveau::Info); journal(format!("{P}mise a jour du disque non verifiee ({e})")); return; }
    };
    let Some(dernier) = mw::plus_recent(&liste).cloned() else {
        etat("Win11 non verifie".into(), Niveau::Info);
        journal(format!("{P}mise a jour du disque non verifiee (catalogue Microsoft illisible)"));
        return;
    };

    // Build du cumulatif present (d'apres le catalogue ; inconnu = trop ancien pour y figurer).
    let build_de = |kb: &str| liste.iter().find(|m| m.kb == kb).map(|m| m.build).unwrap_or((0, 0));
    let meilleur_ici = ici.iter().map(|(_, kb)| build_de(kb)).max().unwrap_or((0, 0));
    let kb_ici = ici.iter().max_by_key(|(_, kb)| build_de(kb)).map(|(_, kb)| kb.clone()).unwrap_or_default();
    if ici.iter().any(|(_, kb)| *kb == dernier.kb) || meilleur_ici >= dernier.build {
        etat(format!("Win11 KB{kb_ici} à jour"), Niveau::Ok);
        journal(format!("{P}disque a jour (KB{kb_ici}, dernier cumulatif Windows 11 25H2)"));
        return;
    }
    let avant = if kb_ici.is_empty() { "aucune".to_string() } else { format!("KB{kb_ici}") };
    journal(format!("{P}MISE A JOUR DU DISQUE EN COURS : {avant} -> KB{} ({})", dernier.kb, dernier.titre));
    journal(format!("{P}dossier : {}", dossier.display()));

    // Lien de telechargement du cumulatif (le catalogue liste aussi son prerequis "checkpoint",
    // deja dans l'image : seul le fichier du cumulatif est pris).
    let fichiers = match update::post_formulaire(mw::URL_DIALOGUE, &mw::corps_dialogue(&dernier.id)) {
        Ok(h) => mw::lire_dialogue(&h),
        Err(e) => { etat("Win11 non verifie".into(), Niveau::Info); journal(format!("{P}lien de telechargement introuvable ({e})")); return; }
    };
    // KB des fichiers lies a ce cumulatif (lui + son prerequis) : jamais ranges dans old.
    let lies: Vec<String> = fichiers.iter().filter_map(|(_, n)| mw::kb_du_fichier(n)).collect();
    let Some((url, nom)) = fichiers.into_iter().find(|(_, n)| mw::kb_du_fichier(n).as_deref() == Some(dernier.kb.as_str())) else {
        etat("Win11 non verifie".into(), Niveau::Info); journal(format!("{P}fichier du cumulatif introuvable dans le catalogue")); return;
    };
    let Some(empreinte) = mw::sha1_du_nom(&nom) else { etat("Win11 non verifie".into(), Niveau::Info); journal(format!("{P}nom de fichier inattendu : {nom}")); return; };

    let final_ = dossier.join(&nom);
    let partiel = dossier.join(format!("{nom}{SUFFIXE_PARTIEL}"));
    if !final_.is_file() {
        let deja = std::fs::metadata(&partiel).map(|m| m.len()).unwrap_or(0);
        if deja > 0 { journal(format!("{P}reprise du telechargement ({} deja recus)", taille(deja))); }
        journal(format!("{P}telechargement de {nom}..."));
        let kb = dernier.kb.clone();
        let (mut dernier_pct, mut dernier_journal) = (u64::MAX, u64::MAX);
        let r = update::telecharger(&url, &partiel, |recu, total| {
            if total == 0 { return; }
            let pct = recu * 100 / total;
            if pct != dernier_pct { dernier_pct = pct; etat(format!("Win11 KB{kb} {pct} %"), Niveau::EnCours); }
            // journal : tous les 10 %
            if pct / 10 != dernier_journal && pct < 100 { dernier_journal = pct / 10; journal(format!("{P}telechargement {pct} % ({} / {})", taille(recu), taille(total))); }
        });
        if let Err(e) = r {
            etat("Win11 : DL interrompu".into(), Niveau::Erreur);
            journal(format!("{P}telechargement interrompu ({e}) : reprise au prochain lancement de MigHelper"));
            return;
        }
        etat("Win11 : vérif. SHA-1".into(), Niveau::EnCours);
        journal(format!("{P}telechargement termine, verification de l'empreinte SHA-1..."));
        match sha1_fichier(&partiel) {
            Ok(h) if h == empreinte => journal(format!("{P}empreinte SHA-1 correcte")),
            _ => {
                let _ = std::fs::remove_file(&partiel);
                etat("Win11 : DL corrompu".into(), Niveau::Erreur);
                journal(format!("{P}fichier corrompu (SHA-1 different) : supprime, ancien cumulatif garde ; nouvel essai au prochain lancement"));
                return;
            }
        }
        if let Err(e) = std::fs::rename(&partiel, &final_) {
            etat("Win11 : erreur disque".into(), Niveau::Erreur);
            journal(format!("{P}mise en place impossible ({e})"));
            return;
        }
    }
    // Nouveau cumulatif en place AVANT de ranger l'ancien : le dossier n'est jamais vide.
    let anciens: Vec<PathBuf> = ici.into_iter().filter(|(p, kb)| !lies.contains(kb) && p != &final_).map(|(p, _)| p).collect();
    match archiver(&dossier, &anciens) {
        Ok(()) => {
            etat(format!("Win11 KB{} à jour", dernier.kb), Niveau::Ok);
            for a in &anciens { journal(format!("{P}ancien cumulatif range dans old : {}", a.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())); }
            journal(format!("{P}DISQUE A JOUR : KB{} en place", dernier.kb));
        }
        Err(e) => {
            etat("Win11 : old impossible".into(), Niveau::Erreur);
            journal(format!("{P}KB{} en place, mais l'ancien n'a pas pu etre range dans old ({e})", dernier.kb));
        }
    }
}
