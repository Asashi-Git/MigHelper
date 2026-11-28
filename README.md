# DOMIDEP (v2 - Rust)

Outil de migration de poste : sauvegarde (pre-migration) et restauration (post-migration)
des favoris, mots de passe (export/import assiste), identifiants Windows, lecteurs reseau,
imprimantes (liste), messagerie (adresses), fichiers RDP. Application GUI native (Windows),
mise a jour via GitHub, lancement de FabsAutoBackup en fin de parcours.

## Etat d'avancement

### Coeur metier portable - FAIT et TESTE (`cargo test`, 7/7)
Aucune dependance externe. Teste dans l'environnement de dev (Linux) :
- `src/md5min.rs`   : MD5 (fait main) - vecteurs connus OK.
- `src/mozlz4.rs`   : decompression mozLz4 (favoris Firefox *.jsonlz4) - fixture reelle OK.
- `src/chromium.rs` : fichier Bookmarks Chromium + checksum accepte par Chrome - valeur de reference OK.
- `src/netscape.rs` : favoris HTML Netscape (generation + lecture) - aller-retour OK.
- `src/rdp.rs`      : lecture des .rdp - extraction des champs OK.

### A ecrire - couche Windows + GUI (compilation/tests cote Windows)
- `src/win/` : registre (messagerie, lecteurs reseau), winsqlite3 (places.sqlite Firefox),
  imprimantes, gestionnaire d'identification, fermeture robuste des navigateurs,
  emplacements (profils, bureaux perso/public, OneDrive), lancement navigateurs/Fabs.
- `src/update.rs` : verification de version sur GitHub public + bouton "Mettre a jour".
- `src/app.rs` + `src/main.rs` : interface eframe/egui (flux complet pre/post).

## Build (sur Windows)
```
cargo build --release            # cible x86_64-pc-windows-msvc par defaut sur Windows
# binaire : target/release/domidep.exe
```
L'exe natif ne depend pas de l'ExecutionPolicy PowerShell (plus besoin de Set-ExecutionPolicy
ni d'Unblock-File). PowerShell n'est plus requis : toute la logique est en Rust.

## Tests
```
cargo test            # coeur metier portable (tourne partout)
```
