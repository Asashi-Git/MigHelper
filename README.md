# MigHelper (DOMIDEP v2 - Rust)

Outil de migration de poste : sauvegarde (pre-migration) et restauration (post-migration)
des favoris, mots de passe (export/import assiste), identifiants Windows, lecteurs reseau,
imprimantes (liste), messagerie (adresses), fichiers RDP. Portage complet du script
PowerShell `DOMIDEP-Sauvegarde-Session` (v8) en application Windows native.

## Utilisation
Lancer `mighelper.exe` **dans la session de l'utilisateur, sans elevation** (double-clic).
- **1. SAUVEGARDER** : cree `Bureau\DOMIDEP-<utilisateur>` (ou `%USERPROFILE%` si le Bureau est
  dans OneDrive) avec favoris (HTML), CSV des mots de passe, .crd des identifiants, lecteurs
  reseau, imprimantes, adresses mail, fichiers .rdp, et un rapport `_rapport_<date>.txt`.
- **2. RESTAURER** : retrouve le dossier `DOMIDEP-*` (Bureau, profil, Telechargements ou dossier
  de l'exe, sinon selection manuelle), puis mots de passe / identifiants (assistes), lecteurs
  reseau (`net use`), liste des imprimantes, portail d'entreprise si RDP, et en dernier les
  favoris fusionnes ecrits dans chaque profil Chromium (+ import assiste Firefox).

Les etapes manuelles (exports/imports dans les navigateurs, Gestionnaire d'identification)
s'affichent dans des boites de dialogue ; le journal defile dans la fenetre principale.

## Architecture
- `src/lib.rs` (crate `domidep_core`) : coeur metier portable, teste partout.
  `md5min`, `mozlz4`, `chromium` (Bookmarks + checksum, lecture), `netscape` (HTML),
  `rdp`, `firefox` (places.sqlite / jsonlz4 -> arbre), `text` (BOM, mails, CSV, jokers).
- `src/win/` : couche Windows. `sys` (Win32 : dossiers connus, processus, imprimantes,
  lecteurs, dialogues), `browsers`, `mail`, `backup`, `restore`.
- `src/main.rs` : interface **Win32 native** (native-windows-gui). Aucun GPU/OpenGL requis :
  fonctionne sur VM (Hyper-V/VMware sans acceleration) et en RDP.
- `mighelper.manifest` (integre par `build.rs`) : controles modernes, DPI, `asInvoker`.

Toute erreur inattendue est affichee dans une boite de dialogue (plus de fermeture silencieuse).

## Build (Windows, toolchain MSVC)
```
cargo build --release
# binaire : target/release/mighelper.exe
```
La CI (`.github/workflows/build.yml`) compile avec `+crt-static` : l'exe ne depend pas du
runtime Visual C++ (aucune DLL a installer sur le poste cible).

## Tests
```
cargo test   # coeur metier + tests de fumee Windows en lecture seule
```

## A venir
- Verification de version sur GitHub + bouton "Mettre a jour".
- Lancement de FabsAutoBackup en fin de parcours.
