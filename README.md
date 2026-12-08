# MigHelper

Outil de migration de poste : sauvegarde (pre-migration) et restauration (post-migration)
des favoris, mots de passe (export/import assiste), identifiants Windows, lecteurs reseau,
imprimantes (liste), messagerie (adresses), fichiers RDP. Application Windows native.

## Utilisation
Lancer `MigHelper.exe` **dans la session de l'utilisateur, sans elevation** (double-clic).
Fonctionne de **Windows 7** a Windows 11 (64 bits) : la sauvegarde peut se faire sur un ancien poste Windows 7.
- **1. SAUVEGARDER** : cree sur le Bureau un dossier de sauvegarde au nom de l'utilisateur
  (ou dans `%USERPROFILE%` si le Bureau est dans OneDrive) avec favoris (HTML), CSV des mots de passe, .crd des identifiants, lecteurs
  reseau, imprimantes, adresses mail, fichiers .rdp, et un rapport `_rapport_<date>.txt`.
  Puis choix : **Lancer AutoBackup7Pro** (sauvegarde complete + verification, voir ci-dessous)
  ou **Sauvegarder une autre session** (se DECONNECTER, ouvrir la session suivante, relancer
  MigHelper ; sur la derniere session, lancer AutoBackup7Pro).
- **[ a ] AutoBackup7Pro** (barre du bas) : AutoBackup7Pro + verification seuls, sans
  sauvegarde de session (ex. depuis la session `dsi` quand AutoBackup ne se lance pas ailleurs).
- **⚙ Reglages** (ecrou en haut a droite, touche `r`) : **IP du NAS** de l'EHPAD (192.168.1.15 par defaut),
  utilisee pour l'envoi des PST / Thunderbird et la pastille NAS. Enregistree dans `MigHelper.ini` a cote
  de l'exe (elle suit donc le disque) ; le fichier n'est cree qu'au premier changement.
- **[ i ] Imprimantes** (barre du bas) : reinstalle seulement les imprimantes, sans restauration complete. Meme
  choix du dossier de sauvegarde que la restauration ; MigHelper lit la liste des imprimantes de l'ancien poste
  (`_restauration\imprimantes.csv`) et fait exactement l'etape Imprimantes de la restauration : drivers du
  catalogue lances avec `.\localadmin` (une seule invite Windows), imprimantes de serveur reconnectees,
  imprimante par defaut remise, le reste liste "A FAIRE" (journal `_imprimantes_<date>.txt` dans le dossier).
  Sans sauvegarde (selection annulee) ou sans liste : choix manuel parmi les drivers integres (un modele ou tous).
- **[ p ] PST → NAS** (barre du bas) : envoie seulement les PST (et le dossier Thunderbird) de la session sur le NAS
  (`\\<IP du NAS>\PST\<session>`, compte `dsi`), sans restauration complete : utile quand la
  sauvegarde AutoBackup est deja faite. Meme choix du dossier de sauvegarde que la restauration.
- **2. RESTAURER** : retrouve le dossier de sauvegarde (Bureau, profil, Telechargements ou dossier
  de l'exe, sinon selection manuelle), applique le theme Windows 11 **Glow** et une image sombre
  sur l'ecran de verrouillage, puis mots de passe / identifiants (assistes), lecteurs
  reseau (optionnel, avec la nouvelle adresse du NAS), imprimantes, **Sophos Connect SSO** si necessaire, et en dernier les
  favoris de tous les anciens navigateurs fusionnes et ecrits dans **Edge** (seul navigateur
  installe apres migration : mots de passe et favoris ne sont restaures que dans Edge).
  Sophos Connect SSO est demande (portail d'entreprise ouvert) : toujours pour les sessions
  `direction@`, `directrice@`, `directeur@` (portables) ; sinon seulement si l'utilisateur avait
  des `.rdp` **et** que `10.10.10.26` ne repond pas au ping.
- **Lecteurs reseau** (restauration, optionnel) : MigHelper demande s'il faut les remonter, puis la
  **nouvelle adresse du NAS** (pre-remplie avec l'ancienne, un champ par serveur), affiche le recapitulatif
  `Z: \\ancienne\Partage -> \\nouvelle\Partage`, monte les lecteurs (`net use /persistent:yes`). En cas
  d'echec : reessayer, ou "Ouvrir le NAS" pour saisir ses identifiants dans Windows.
- **PST Outlook** (restauration, derniere etape) : MigHelper retrouve la sauvegarde AutoBackup7Pro de la
  session sur le disque (`BACKUP\<date>\<poste>\<session>\archive\OutlookPST`, poste / session / date notes
  par la sauvegarde dans `_restauration\origine.txt`) et envoie **tous** les `.pst` **directement du disque**
  vers le NAS de l'EHPAD, `\\<IP du NAS>\PST\<session>` (IP reglable, voir Reglages), ainsi que **tout le dossier Thunderbird** de la
  sauvegarde (`archive\Thunderbird`, structure conservee) dans `\\<IP du NAS>\PST\<session>\Thunderbird` :
  aucune copie sur le poste. Doublons et fichiers
  vides ecartes, taille de chaque envoi controlee, fichiers deja presents de meme taille non renvoyes.
  Sans certitude sur la sauvegarde (poste inconnu et pas de dossier MigHelper dans l'archive), rien
  n'est envoye et le journal le signale.
  Compte `dsi` du NAS : mot de passe demande une seule fois, masque, jamais enregistre. L'envoi est fait
  par une copie de MigHelper lancee avec l'**identite reseau** de `dsi` (comme `runas /netonly`) : ca
  marche meme si le poste est deja connecte au NAS avec un autre compte (lecteurs reseau de
  l'utilisateur non touches), **aucun lecteur reseau n'est cree** et rien n'est memorise. Le dossier de la
  session est cree s'il manque ; le dossier partage `PST` doit exister (un partage ne se cree pas depuis
  Windows) : s'il manque, ou si `dsi` n'a pas les droits lecture / ecriture, MigHelper demande au
  technicien de corriger sur le NAS puis reessaie (mot de passe non redemande). En cas d'echec, le
  journal indique les dossiers source et cible pour une copie a la main.
- **Imprimantes** : la sauvegarde note le modele, le driver et l'**adresse IP** de chaque imprimante. A la
  restauration : imprimantes de serveur (`\\serveur\imprimante`) reconnectees ; imprimantes IP dont le
  modele est au **catalogue** installees automatiquement (driver integre a l'exe, MigHelper relance en
  administrateur : le technicien saisit `.\localadmin` dans l'invite Windows) ; imprimante par defaut
  remise ; le reste est liste "A FAIRE" dans le journal.
  **Ajouter un modele** : deposer dans `drivers/imprimantes/` soit le dossier du driver (avec son
  `.inf`), soit l'**installeur du fabricant** (`.exe`), ajouter une ligne `motif ; driver ; fichier`
  dans `drivers/imprimantes/catalogue.txt` (format detaille en tete du fichier), augmenter la version et
  pousser : tout est integre (compresse) dans `MigHelper.exe`. Un installeur `.exe` est seulement **lance**
  avec les droits `localadmin` (MigHelper passe a la suite sans l'attendre) : l'installeur fait le reste,
  plusieurs installeurs s'ouvrent tous en meme temps, avec un seul mot de passe `localadmin` ;
  le technicien y saisit l'adresse IP (l'ancienne est affichee comme repere). Un driver `.inf` est
  installe par MigHelper, qui cree aussi l'imprimante (nom et IP de l'ancien poste).
  Modeles actuels : SHARP MX-3051 (installeur Sharp D20 PCL6/PS 64 bits), SHARP BP-50C31 (installeur Sharp D33
  PCL6/PS 64 bits) et toute imprimante HP au driver **HP Universal Printing PCL 6** (pack HP Easy Start LaserJet
  4101-4104, 231 Mo).
  **Fichier de plus de 100 Mo** (limite de GitHub) : il passe par **Git LFS**. Avant de l'ajouter :
  `git lfs track "drivers/imprimantes/<nom>*.exe"` (regle ecrite dans `.gitattributes`). Le build GitHub
  recupere les fichiers LFS (gardes en cache entre les builds) ; `MigHelper.exe` grossit d'autant.
- **Messagerie** : `Messagerie_<date>.txt` separe les **adresses des comptes** (fiables : session
  Windows, comptes Office / OneDrive, comptes des profils Outlook, identites Thunderbird) des **autres
  adresses trouvees** (a verifier : fichiers de configuration du nouveau Outlook, eM Client...), avec la
  source de chaque adresse. Les faux positifs evidents sont ecartes (noms de fichiers, identifiants de
  messages, serveurs Microsoft, no-reply).
- **Nettoyage du Bureau** (restauration, etape 7/9) : AutoBackup7Pro remet tout le Bureau, y compris les
  raccourcis de programmes non installes (icones blanches). MigHelper lit la cible de chaque `.lnk` du
  Bureau et propose de retirer ceux qui visent un **programme** (`.exe`, `.msc`...) **introuvable** sur un
  disque local. Toujours gardes : cible illisible, reseau / lecteur reseau, cle USB, documents et dossiers,
  Windows Installer, applications du Store, liens `.url`. Meme rangement pour ce que la restauration
  AutoBackup laisse sur le Bureau : dossiers `Liste des logiciels installés`, `Liste des imprimantes` et
  `Rapport_de_restauration.html`. Tout est **deplace** (pas supprime), apres confirmation, dans le
  sous-dossier `Raccourcis_retires` du dossier de sauvegarde de la session.
- **Fichiers RDP** : le recapitulatif `RDP\_rdp_resume_<date>.txt` donne pour chaque fichier le
  **Computer** et le **User name** affiches par la Connexion Bureau a distance (utilisateur memorise
  par Windows si le fichier n'en contient pas), plus les valeurs de la fenetre mstsc (`Default.rdp`)
  et l'historique des ordinateurs.
- **Mise a jour Windows 11 du disque de migration** (au lancement, en arriere-plan) : MigHelper trouve le
  dossier `Windows 11\Updates` du disque (dont le script de deploiement injecte les `.msu`), lit dans le
  Microsoft Update Catalog le dernier cumulatif Windows 11 25H2 x64 (build le plus eleve, hors preview)
  et, s'il est plus recent que celui du disque, le telecharge (reprise si interrompu), verifie son SHA-1
  (empreinte du nom Microsoft), le met en place puis range l'ancien dans `Updates\old`, qui n'en garde
  qu'un. Le dossier n'est jamais laisse sans mise a jour ; le prerequis "checkpoint" eventuel est garde.
  Etat affiche en haut a droite (`Win11 KB... à jour`, pourcentage, ou `non verifie` hors ligne) et suivi
  dans le journal (lignes `WINDOWS :` : mise a jour en cours, avancement tous les 10 %, verification, fin).
- Sous l'etat de mise a jour, une pastille indique si `10.10.10.26` repond au ping
  (vert = oui, rouge = aucune reponse a 4 pings ; test toutes les 15 s). Juste dessous, meme principe
  pour le **NAS** (adresse des Reglages, 192.168.1.15 par defaut) : vert = le NAS de l'EHPAD repond deja sur cette adresse, rouge = son
  IP n'a pas encore ete changee (ou NAS injoignable).

### Sauvegarde complete AutoBackup7Pro et verification
Disque de migration attendu : `MigHelper.exe`, `Fab's AutoBackup 7 Pro\AutoBackup7Pro.exe`
et `BACKUP\` (sauvegardes d'AutoBackup : `BACKUP\<date>\<POSTE>\<utilisateur>\archive\...`).
1. Controles : instance d'AutoBackup deja en cours, **autres sessions ouvertes** (a deconnecter),
   Bureau / Documents **rediriges sur le reseau** (AutoBackup en administrateur n'y a pas acces
   et les saute sans le dire), applications qui verrouillent des fichiers (navigateurs, Outlook, Office...).
2. Lancement d'AutoBackup7Pro (exige les droits admin : invite UAC, rattachee a la fenetre de
   MigHelper pour s'afficher au premier plan). Si droits insuffisants : bouton **Compte dsi**
   (`runas /user:<POSTE>\dsi`, mot de passe saisi par le technicien dans la console Windows,
   jamais vu par l'application), puis confirmation UAC. Si AutoBackup tourne **sans afficher de
   fenetre** ("rien ne se passe"), MigHelper le detecte et indique la marche a suivre.
3. Le technicien fait la sauvegarde puis clique **Poursuivre**.
4. Verification, **independante du verdict d'AutoBackup** (son rapport indique "terminee" meme
   quand il a saute le Bureau / les Documents d'un profil) :
   - rapport termine et non annule ;
   - lignes Bureau et Mes documents presentes pour chaque profil (leur absence = dossier saute) ;
   - nombre de fichiers et taille de `archive\Desktop` / `archive\Documents` conformes a l'inventaire ;
   - fichiers de Bureau / Documents non copies (ouverts pendant la sauvegarde, ex. `.pst`) ;
   - profils du poste absents de la sauvegarde ;
   - relecture d'un echantillon de l'archive et comparaison octet par octet avec le poste.
   Verdict **OK / A VERIFIER / ECHEC (ne pas migrer)**, avec relance possible, ecrit dans
   `_verification_mighelper_<date>.txt` a cote de la sauvegarde AutoBackup (et dans le dossier
   MigHelper de la session).

Verifier une sauvegarde existante (lecture seule) :
```
MigHelper.exe --verifier-sauvegarde "F:\BACKUP\2026-11-26\POSTE" [--sortie resultat.txt]
```

Tester l'envoi des PST sur le NAS (meme code que la restauration ; ce qui est envoye est supprime ensuite, sauf `--conserver`) :
```
MigHelper.exe --test-pst-nas "C:\dossier\avec\des\pst" --session TEST-MIGHELPER [--conserver] [--sortie journal.txt]
```

Interface "ASCII" en mode sombre (banniere FIGlet, cartes, journal colore). Les etapes
manuelles (exports/imports dans les navigateurs, Gestionnaire d'identification) s'affichent
dans des dialogues au meme style. Raccourcis : `1` sauvegarder, `2` restaurer,
`o` ouvrir le dossier, `r` reglages, `u` mettre a jour, `q` / `Echap` quitter, molette pour le journal.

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
- `mighelper.rc` + `assets/mighelper.ico` (integres par `build.rs` via `embed-resource`) : icone
  "MH" en ASCII (police Fender) sur fond noir ; "MH" gras pour les petites tailles (<= 64 px).
  Regenerer l'icone : `pwsh tools/icone.ps1 -Sortie <dossier>` puis copier `mighelper.ico` dans `assets/`.

Toute erreur inattendue est affichee dans une boite de dialogue (plus de fermeture silencieuse).

## Build et publication : uniquement par GitHub Actions
Pas de build local. Chaque push sur `main` lance `.github/workflows/build.yml` :
tests, build release (`+crt-static` : aucune DLL Visual C++ requise ; cible `x86_64-win7-windows-msvc`
en nightly figee pour rester compatible Windows 7, controle par `tools/imports-win7.ps1`), artefact, puis
**publication automatique d'une Release `vX.Y.Z`** si la version de `Cargo.toml` n'en a pas encore.

**Publier une mise a jour** : augmenter `version` dans `Cargo.toml` (et `Cargo.lock`), pousser sur `main`.
Un push sans changement de version met a jour la prerelease `preview` (build de test, jamais
proposee par la mise a jour automatique).

## Mise a jour automatique
Au lancement, l'app interroge `api.github.com/repos/Asashi-Git/MigHelper/releases/latest`
(WinHTTP : TLS et proxy systeme). Si la release est plus recente, un bouton **Mettre a jour**
apparait : telechargement de `MigHelper.exe`, controle (en-tete MZ + taille), remplacement de
l'exe en place (l'ancien est renomme `.old` puis supprime au demarrage suivant), redemarrage.
Hors ligne, l'app fonctionne normalement ("Mise a jour non verifiee").
`o` ouvrir le dossier, `a` AutoBackup7Pro, `p` PST vers le NAS, `i` drivers d'imprimantes, `r` reglages, `u` mettre a jour, `q` / `Echap` quitter, molette pour le journal.
