//! MigHelper - application de migration de poste.
//! Interface "ASCII" sombre dessinee par l'application (GDI) : aucun GPU requis (VM, RDP).
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod win;

#[cfg(not(windows))]
fn main() {
    eprintln!("MigHelper est une application Windows. Le coeur metier se teste avec `cargo test`.");
}

#[cfg(windows)]
fn main() {
    use win::sys;

    // Aucune erreur silencieuse : toute panique est affichee (boite systeme, la plus robuste).
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("Erreur inattendue :\n\n{info}\n\nMerci de transmettre ce message au service informatique.");
        sys::fatal("MigHelper - erreur", &msg);
    }));

    // Mode ligne de commande : verifier une sauvegarde AutoBackup existante (lecture seule).
    //   MigHelper.exe --verifier-sauvegarde "F:\BACKUP\2026-11-26\POSTE" [--sortie resultat.txt]
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--verifier-sauvegarde") {
        verifier_en_ligne(&args, i);
        return;
    }

    // Mode administrateur (relance par la restauration, compte localadmin) : installation des imprimantes.
    //   MigHelper.exe --installer-imprimantes "<plan.csv>" --sortie "<journal.txt>"
    if let Some(i) = args.iter().position(|a| a == win::imprimantes::ARG_INSTALLER) {
        let sortie = args.iter().position(|a| a == "--sortie").and_then(|j| args.get(j + 1));
        if let (Some(plan), Some(sortie)) = (args.get(i + 1), sortie) {
            win::imprimantes::installer_eleve(std::path::Path::new(plan), std::path::Path::new(sortie));
        }
        return;
    }

    // Processus d'envoi des PST, lance par MigHelper avec l'identite RESEAU du compte dsi du NAS.
    //   MigHelper.exe --envoyer-pst-nas "<plan.txt>" --sortie "<journal.txt>"
    if let Some(i) = args.iter().position(|a| a == win::pst::ARG_ENVOI) {
        let sortie = args.iter().position(|a| a == "--sortie").and_then(|j| args.get(j + 1));
        if let (Some(plan), Some(sortie)) = (args.get(i + 1), sortie) {
            win::pst::executer_envoi(std::path::Path::new(plan), std::path::Path::new(sortie));
        }
        return;
    }

    // Test de l'envoi des PST sur le NAS (meme code que la restauration ; ce qui est envoye est supprime).
    //   MigHelper.exe --test-pst-nas "<dossier avec des .pst>" --session <nom> [--sortie journal.txt]
    if let Some(i) = args.iter().position(|a| a == "--test-pst-nas") {
        test_pst_nas(&args, i);
        return;
    }

    if sys::is_admin()
        && !sys::ask("Mode administrateur", "L'application est lancée en mode ÉLEVÉ (administrateur).\n\nElle doit tourner dans la session de l'utilisateur, SANS « Exécuter en tant qu'administrateur », sinon les favoris, lecteurs réseau et identifiants ne seront pas ceux de l'utilisateur.\n\nContinuer quand même ?")
    {
        return;
    }

    if let Err(e) = ui::app::run() {
        sys::fatal("MigHelper - erreur", &format!("Impossible de démarrer l'interface :\n{e}"));
    }
}

/// Verification d'une sauvegarde AutoBackup : resultat dans `--sortie` (fichier texte) ou dans un dialogue.
#[cfg(windows)]
fn verifier_en_ligne(args: &[String], i: usize) {
    use win::{autobackup, Ctx, Msg};
    let Some(pc) = args.get(i + 1).map(std::path::PathBuf::from) else {
        ui::dialog::show("MigHelper", "Usage : MigHelper.exe --verifier-sauvegarde \"<BACKUP\\date\\POSTE>\" [--sortie fichier.txt]", ui::dialog::Kind::Info);
        return;
    };
    let sortie = args.iter().position(|a| a == "--sortie").and_then(|j| args.get(j + 1)).map(std::path::PathBuf::from);
    let journal = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let j2 = journal.clone();
    let mut ctx = Ctx::new(Box::new(move |m| if let Msg::Log(s) = m { if let Ok(mut j) = j2.lock() { j.push(s); } }));
    let v = autobackup::verifier_chemin(&mut ctx, &pc);
    let niveau = match v.niveau { autobackup::Niveau::Ok => "OK", autobackup::Niveau::Attention => "A VERIFIER", autobackup::Niveau::Echec => "ECHEC" };
    let texte = format!("Verdict : {niveau}\n\n{}", v.lignes.join("\n"));
    match sortie {
        Some(f) => { let _ = std::fs::write(f, texte.as_bytes()); }
        None => {
            let kind = match v.niveau { autobackup::Niveau::Ok => ui::dialog::Kind::Success, autobackup::Niveau::Attention => ui::dialog::Kind::Warn, autobackup::Niveau::Echec => ui::dialog::Kind::Error };
            ui::dialog::show("Vérification de la sauvegarde", &texte, kind);
        }
    }
}

/// Test de l'envoi des PST sur le NAS : journal dans `--sortie` et dans un dialogue.
#[cfg(windows)]
fn test_pst_nas(args: &[String], i: usize) {
    use win::{Ctx, Msg};
    let arg = |nom: &str| args.iter().position(|a| a == nom).and_then(|j| args.get(j + 1)).cloned();
    let Some(dossier) = args.get(i + 1).map(std::path::PathBuf::from) else { return };
    let session = arg("--session").unwrap_or_else(|| "TEST-MIGHELPER".into());
    let journal = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let j2 = journal.clone();
    let mut ctx = Ctx::new(Box::new(move |m| if let Msg::Log(s) = m { if let Ok(mut j) = j2.lock() { j.push(s); } }));
    win::pst::tester_nas(&mut ctx, &dossier, &session, args.iter().any(|a| a == "--conserver"));
    let texte = journal.lock().map(|j| j.join("\n")).unwrap_or_default();
    if let Some(f) = arg("--sortie") { let _ = std::fs::write(f, texte.as_bytes()); }
    ui::dialog::show("Test envoi PST - NAS", &texte, ui::dialog::Kind::Info);
}
