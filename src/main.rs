//! Point d'entree de MigHelper (DOMIDEP).
//! L'interface graphique (eframe/egui) et le moteur Windows arriveront ici.
//! Pour l'instant : binaire minimal, surtout destine a valider la compilation
//! Windows via GitHub Actions. Le coeur metier est couvert par `cargo test`.

fn main() {
    println!("MigHelper (DOMIDEP) v{} - coeur metier pret.", env!("CARGO_PKG_VERSION"));
    println!("Interface graphique et moteur Windows a venir (voir README).");
}
