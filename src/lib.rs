//! MigHelper - coeur metier (portable, sans dependance a Windows).
//! Ces modules reprennent la logique eprouvee du script PowerShell :
//! decompression mozLz4 (favoris Firefox), fichier Bookmarks Chromium + checksum,
//! HTML Netscape (favoris), parsing des fichiers .rdp, CSV, adresses mail.
pub mod model;
pub mod md5min;
pub mod mozlz4;
pub mod chromium;
pub mod netscape;
pub mod rdp;
pub mod firefox;
pub mod text;
pub mod version;
pub mod autobackup;
pub mod imprimantes;
pub mod pack;
pub mod reseau;
pub mod pst;
pub mod raccourci;
pub mod majwin;
pub mod reglages;
