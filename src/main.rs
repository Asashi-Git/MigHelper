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

    if sys::is_admin()
        && !sys::ask("Mode administrateur", "L'application est lancée en mode ÉLEVÉ (administrateur).\n\nElle doit tourner dans la session de l'utilisateur, SANS « Exécuter en tant qu'administrateur », sinon les favoris, lecteurs réseau et identifiants ne seront pas ceux de l'utilisateur.\n\nContinuer quand même ?")
    {
        return;
    }

    if let Err(e) = ui::app::run() {
        sys::fatal("MigHelper - erreur", &format!("Impossible de démarrer l'interface :\n{e}"));
    }
}
