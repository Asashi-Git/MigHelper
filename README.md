# MigHelper

Outil de migration de poste : sauvegarde (pre-migration) et restauration (post-migration)
des favoris, mots de passe (export/import assiste), identifiants Windows, lecteurs reseau,
imprimantes (liste), messagerie (adresses), fichiers RDP. Application Windows native.

## Utilisation
Lancer `mighelper.exe` **dans la session de l'utilisateur, sans elevation** (double-clic).
- **1. SAUVEGARDER** : cree sur le Bureau un dossier de sauvegarde au nom de l'utilisateur
  (ou dans `%USERPROFILE%` si le Bureau est dans OneDrive) avec favoris (HTML), CSV des mots de passe, .crd des identifiants, lecteurs
  reseau, imprimantes, adresses mail, fichiers .rdp, et un rapport `_rapport_<date>.txt`.
- **2. RESTAURER** : retrouve le dossier de sauvegarde (Bureau, profil, Telechargements ou dossier
  de l'exe, sinon selection manuelle), puis mots de passe / identifiants (assistes), lecteurs
  reseau (`net use`), liste des imprimantes, portail d'entreprise si RDP, et en dernier les
  favoris fusionnes ecrits dans chaque profil Chromium (+ import assiste Firefox).

Interface "ASCII" en mode sombre (banniere FIGlet, cartes, journal colore). Les etapes
manuelles (exports/imports dans les navigateurs, Gestionnaire d'identification) s'affichent
dans des dialogues au meme style. Raccourcis : `1` sauvegarder, `2` restaurer,
`o` ouvrir le dossier, `u` mettre a jour, `q` / `Echap` quitter, molette pour le journal.

## Architecture
- `src/lib.rs` (crate `mighelper_core`) : coeur metier portable, teste partout.
  `md5min`, `mozlz4`, `chromium` (Bookmarks + checksum, lecture), `netscape` (HTML),
  `rdp`, `firefox` (places.sqlite / jsonlz4 -> arbre), `text` (BOM, mails, CSV, jokers).
- `src/win/` : couche Windows. `sys` (Win32 : dossiers connus, processus, imprimantes,
  lecteurs, dialogues), `browsers`, `mail`, `backup`, `restore`.
- `src/ui/` : interface dessinee par l'application en GDI sur une grille de caracteres
  (`grid`), fenetre principale (`app`), dialogues modaux (`dialog`). Aucun controle standard,
  aucun GPU/OpenGL requis : fonctionne sur VM (Hyper-V/VMware sans acceleration) et en RDP.
- `src/main.rs` : point d'entree (controle d'elevation, gestion des erreurs fatales).
- `mighelper.manifest` (integre par `build.rs`) : controles modernes, DPI, `asInvoker`.

Toute erreur inattendue est affichee dans une boite de dialogue (plus de fermeture silencieuse).

## Build et publication : uniquement par GitHub Actions
Pas de build local. Chaque push sur `main` lance `.github/workflows/build.yml` :
tests, build release (`+crt-static` : aucune DLL Visual C++ requise), artefact, puis
**publication automatique d'une Release `vX.Y.Z`** si la version de `Cargo.toml` n'en a pas encore.

**Publier une mise a jour** : augmenter `version` dans `Cargo.toml` (et `Cargo.lock`), pousser sur `main`.
Un push sans changement de version met a jour la prerelease `preview` (build de test, jamais
proposee par la mise a jour automatique).

## Mise a jour automatique
Au lancement, l'app interroge `api.github.com/repos/Asashi-Git/MigHelper/releases/latest`
(WinHTTP : TLS et proxy systeme). Si la release est plus recente, un bouton **Mettre a jour**
apparait : telechargement de `mighelper.exe`, controle (en-tete MZ + taille), remplacement de
l'exe en place (l'ancien est renomme `.old` puis supprime au demarrage suivant), redemarrage.
Hors ligne, l'app fonctionne normalement ("Mise a jour non verifiee").
Le dossier de l'exe doit etre accessible en ecriture (sinon message d'erreur, app inchangee).

## A venir
- Lancement de FabsAutoBackup en fin de parcours.
