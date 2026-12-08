//! Fenetre principale : banniere ASCII, cartes d'action, progression, journal, barre du bas.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows_sys::Win32::UI::Shell::{SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::dialog::{self, Kind, WM_MOUSELEAVE};
use super::grid::{self, Canvas, Fonts};
use super::{dark_frame, hinstance, mouse_xy, theme, BANNER};
use crate::win::{autobackup, backup, imprimantes, pst, reglages, restore, sys, update, Ctx, Msg};
use mighelper_core::version::Release;

const CLASS: &str = "MigHelperMain";
const COLS: i32 = 100;
const ROWS: i32 = 36;
const WM_ENGINE: u32 = WM_APP + 1;
const TIMER_SPIN: usize = 1;
const VERSION: &str = env!("CARGO_PKG_VERSION");

// Mise en page (en cellules)
const CARD_ROW: i32 = 9;
const CARD_H: i32 = 6;
const CARD_W: i32 = 47;
const CARD1_COL: i32 = 2;
const CARD2_COL: i32 = 51;
const STATUS_ROW: i32 = 16;
const LOG_ROW: i32 = 18;
const LOG_H: i32 = 15;
const LOG_COL: i32 = 2;
const LOG_W: i32 = 96;
const BAR_ROW: i32 = 34;
const BTN_FOLDER: &str = "[ o ] dossier";
const BTN_QUIT: &str = "[ q ] quitter";
const BTN_FULL: &str = "[ a ] AutoBackup7Pro";
const FULL_COL: i32 = 16;
const BTN_PST: &str = "[ p ] PST → NAS";
const PST_COL: i32 = 37;
const BTN_IMPR: &str = "[ i ] Imprimantes";
const IMPR_COL: i32 = 53;
const UPDATE_COL: i32 = 71;
// Ecrou des reglages (en haut a droite)
const GEAR_COL: i32 = 95;
const GEAR_ROW: i32 = 1;
const GEAR_W: i32 = 3;

type File = Arc<Mutex<VecDeque<Msg>>>;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act { Save, Restore, Full, Pst, Impr, Folder, Update, Reglages, Quit }

#[derive(PartialEq)]
enum MajEtat { Verif, AJour, Dispo, HorsLigne, EnCours }

struct App {
    fonts: Fonts,
    log: Vec<String>,
    scroll: usize,
    etape: String,
    progress: Option<(u32, u32)>,
    en_cours: bool,
    fini: Option<usize>,
    dossier: Option<PathBuf>,
    maj_txt: String,
    maj_etat: MajEtat,
    /// Ping du serveur interne : None = en cours, Some(true) = repond.
    ping: Option<bool>,
    /// Ping du NAS de l EHPAD (adresse reglable) : None = en cours, Some(true) = repond.
    ping_nas: Option<bool>,
    /// Mise a jour Windows 11 du disque : texte court et niveau (0 info, 1 ok, 2 en cours, 3 erreur).
    win: Option<(String, u8)>,
    release: Option<Release>,
    hover: Option<Act>,
    tracking: bool,
    spin: usize,
    file: File,
}

thread_local! { static APP: RefCell<Option<App>> = RefCell::new(None); }

/// Acces a l'etat (None si deja emprunte : appel reentrant pendant un dialogue).
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| match a.try_borrow_mut() { Ok(mut g) => g.as_mut().map(f), Err(_) => None })
}

fn invalidate(hwnd: HWND) { unsafe { InvalidateRect(hwnd, null(), 0); } }

// ------------------------------- Zones cliquables -------------------------------
struct Hit { act: Act, col: i32, row: i32, w: i32, h: i32, enabled: bool }

fn occupe(a: &App) -> bool { a.en_cours || a.maj_etat == MajEtat::EnCours }

fn hits(a: &App) -> Vec<Hit> {
    let libre = !occupe(a);
    let mut v = vec![
        Hit { act: Act::Save, col: CARD1_COL, row: CARD_ROW, w: CARD_W, h: CARD_H, enabled: libre },
        Hit { act: Act::Restore, col: CARD2_COL, row: CARD_ROW, w: CARD_W, h: CARD_H, enabled: libre },
        Hit { act: Act::Folder, col: 2, row: BAR_ROW, w: BTN_FOLDER.len() as i32, h: 1, enabled: a.dossier.is_some() && !a.en_cours },
        Hit { act: Act::Full, col: FULL_COL, row: BAR_ROW, w: BTN_FULL.chars().count() as i32, h: 1, enabled: libre },
        Hit { act: Act::Pst, col: PST_COL, row: BAR_ROW, w: BTN_PST.chars().count() as i32, h: 1, enabled: libre },
        Hit { act: Act::Impr, col: IMPR_COL, row: BAR_ROW, w: BTN_IMPR.chars().count() as i32, h: 1, enabled: libre },
        Hit { act: Act::Quit, col: COLS - 2 - BTN_QUIT.len() as i32, row: BAR_ROW, w: BTN_QUIT.len() as i32, h: 1, enabled: true },
        Hit { act: Act::Reglages, col: GEAR_COL, row: GEAR_ROW, w: GEAR_W, h: 1, enabled: libre },
    ];
    if let Some(r) = &a.release {
        v.push(Hit { act: Act::Update, col: UPDATE_COL, row: BAR_ROW, w: btn_update(r).chars().count() as i32, h: 1, enabled: libre });
    }
    v
}
fn btn_update(r: &Release) -> String { format!("[ u ] v{}", r.version) }

fn hit_at(a: &App, x: i32, y: i32) -> Option<Act> {
    let (c, r) = a.fonts.cell_at(x, y);
    hits(a).into_iter().find(|h| h.enabled && c >= h.col && c < h.col + h.w && r >= h.row && r < h.row + h.h).map(|h| h.act)
}
fn enabled(a: &App, act: Act) -> bool { hits(a).iter().any(|h| h.act == act && h.enabled) }

// ------------------------------- Dessin -------------------------------
fn log_color(l: &str) -> COLORREF {
    let t = l.trim_start();
    if t.starts_with("OK") { theme::GREEN }
    else if t.starts_with("ERREUR") { theme::RED }
    else if t.starts_with("AVERTISSEMENT") || t.starts_with("A VERIFIER") || t.starts_with("ATTENTION") { theme::AMBER }
    else if t.starts_with("---") { theme::ACCENT }
    else if t.starts_with("===") { theme::BRIGHT }
    else if t.starts_with("INFO") { theme::DIM }
    else { theme::FG }
}

fn log_lines(a: &App) -> Vec<(String, COLORREF)> {
    let width = (LOG_W - 4) as usize;
    let mut out = Vec::new();
    for l in &a.log {
        let col = log_color(l);
        for w in grid::wrap(l, width) { out.push((w, col)); }
    }
    out
}

fn draw_card(c: &Canvas, a: &App, act: Act, col: i32, key: &str, title: &str, sub: &str, lines: [&str; 3]) {
    let en = enabled(a, act);
    let hov = en && a.hover == Some(act);
    if hov { c.fill(col, CARD_ROW, CARD_W, CARD_H, theme::PANEL); }
    c.frame(col, CARD_ROW, CARD_W, CARD_H, if hov { theme::ACCENT } else if en { theme::LINE } else { theme::FAINT });
    let bg = if hov { theme::PANEL } else { theme::BG };
    c.fill(col + 2, CARD_ROW, title.chars().count() as i32 + 7, 1, bg);
    c.bold(col + 3, CARD_ROW, &format!("[{key}]"), if en { theme::ACCENT } else { theme::FAINT });
    c.bold(col + 7, CARD_ROW, title, if en { theme::BRIGHT } else { theme::DIM });
    c.text(col + 3, CARD_ROW + 1, sub, if en { theme::ACCENT } else { theme::FAINT });
    for (i, l) in lines.iter().enumerate() {
        c.text(col + 3, CARD_ROW + 2 + i as i32, l, if en { theme::FG } else { theme::FAINT });
    }
    if hov { c.text(col + CARD_W - 4, CARD_ROW + CARD_H - 2, "→", theme::ACCENT); }
}

fn draw_button(c: &Canvas, a: &App, act: Act, col: i32, label: &str, normal: COLORREF) {
    let en = enabled(a, act);
    if en && a.hover == Some(act) {
        c.fill(col, BAR_ROW, label.chars().count() as i32, 1, theme::PANEL);
        c.bold(col, BAR_ROW, label, theme::ACCENT);
    } else {
        c.text(col, BAR_ROW, label, if en { normal } else { theme::FAINT });
    }
}

fn draw(a: &App, c: &Canvas) {
    // Banniere + bloc d'informations
    for (i, l) in BANNER.iter().enumerate() { c.text(3, 1 + i as i32, l, theme::BRIGHT); }
    let ic = 74;
    c.bold(ic, 2, "MIGRATION DE POSTE", theme::FG);
    c.text(ic, 3, &format!("v{VERSION}"), theme::ACCENT);
    c.text_max(ic, 4, &format!("session · {}", sys::env("USERNAME")), 24, theme::DIM);
    let (puce, txt, col) = match a.maj_etat {
        MajEtat::Verif => ("•", "vérification...".to_string(), theme::DIM),
        MajEtat::AJour => ("•", "à jour".to_string(), theme::GREEN),
        MajEtat::Dispo => ("•", format!("v{} disponible", a.release.as_ref().map(|r| r.version.as_str()).unwrap_or("?")), theme::AMBER),
        MajEtat::HorsLigne => ("•", "mise à jour non vérifiée".to_string(), theme::DIM),
        MajEtat::EnCours => ("•", "mise à jour en cours".to_string(), theme::AMBER),
    };
    c.text(ic, 6, puce, col);
    c.text_max(ic + 2, 6, &txt, 22, col);
    // Serveur interne : vert = repond au ping, rouge = ne repond pas, gris = test en cours
    let pcol = match a.ping { Some(true) => theme::GREEN, Some(false) => theme::RED, None => theme::DIM };
    c.text(ic, 7, "•", pcol);
    c.text_max(ic + 2, 7, &sys::ip_txt(sys::SERVEUR_INTERNE), 22, pcol);
    // NAS de l EHPAD (adresse reglable) : vert = repond deja sur cette adresse, rouge = IP du NAS pas encore changee / injoignable
    let ncol = match a.ping_nas { Some(true) => theme::GREEN, Some(false) => theme::RED, None => theme::DIM };
    c.text(ic, 8, "•", ncol);
    c.text_max(ic + 2, 8, &format!("NAS {}", reglages::nas_txt()), 22, ncol);
    // Ecrou des reglages
    let gen = enabled(a, Act::Reglages);
    let ghov = gen && a.hover == Some(Act::Reglages);
    if ghov { c.fill(GEAR_COL, GEAR_ROW, GEAR_W, 1, theme::PANEL); }
    c.symbole(GEAR_COL, GEAR_ROW, GEAR_W, "⚙", if ghov { theme::ACCENT } else if gen { theme::DIM } else { theme::FAINT });
    // Mise a jour Windows 11 du disque de migration (dossier Windows 11\Updates)
    let (wtxt, wn) = a.win.clone().unwrap_or_else(|| ("Win11 : vérification".into(), 0));
    let wcol = match wn { 1 => theme::GREEN, 2 => theme::AMBER, 3 => theme::RED, _ => theme::DIM };
    c.text(ic, 5, "•", wcol);
    c.text_max(ic + 2, 5, &wtxt, 22, wcol);

    // Cartes
    draw_card(c, a, Act::Save, CARD1_COL, "1", "SAUVEGARDER", "pré-migration",
        ["ce poste  →  dossier de sauvegarde", "favoris · mots de passe · identifiants", "lecteurs · imprimantes · messagerie · rdp"]);
    draw_card(c, a, Act::Restore, CARD2_COL, "2", "RESTAURER", "post-migration",
        ["dossier de sauvegarde  →  ce poste", "identifiants · lecteurs · thème · Sophos", "mots de passe · favoris fusionnés → Edge"]);

    // Ligne d'etat + progression
    let spin = ["|", "/", "-", "\\"][a.spin % 4];
    if a.en_cours {
        c.text(2, STATUS_ROW, spin, theme::ACCENT);
        let txt = if a.etape.is_empty() { "démarrage...".to_string() } else { format!("étape {}", a.etape) };
        c.text_max(4, STATUS_ROW, &txt, 60, theme::BRIGHT);
        if let Some((n, m)) = a.progress {
            let bw = 20usize;
            let full = if m == 0 { 0 } else { (n as usize * bw / m as usize).min(bw) };
            let col = COLS - 2 - (bw as i32 + 2) - 6;
            c.text(col, STATUS_ROW, "[", theme::LINE);
            c.text(col + 1, STATUS_ROW, &"█".repeat(full), theme::ACCENT);
            c.text(col + 1 + full as i32, STATUS_ROW, &"·".repeat(bw - full), theme::FAINT);
            c.text(col + 1 + bw as i32, STATUS_ROW, "]", theme::LINE);
            c.text(col + bw as i32 + 3, STATUS_ROW, &format!("{n}/{m}"), theme::DIM);
        }
    } else if a.maj_etat == MajEtat::EnCours {
        c.text(2, STATUS_ROW, spin, theme::AMBER);
        c.text_max(4, STATUS_ROW, &a.maj_txt, 90, theme::BRIGHT);
    } else if let Some(e) = a.fini {
        if e == 0 { c.text(2, STATUS_ROW, "» terminé sans erreur — le rapport est dans le dossier de sauvegarde", theme::GREEN); }
        else { c.text(2, STATUS_ROW, &format!("» terminé : {e} erreur(s) — voir le journal ci-dessous"), theme::AMBER); }
    } else {
        c.text(2, STATUS_ROW, "»", theme::ACCENT);
        c.text(4, STATUS_ROW, "1 = sauvegarder cette session · 2 = restaurer · a = lancer AutoBackup7Pro", theme::DIM);
    }

    // Journal
    c.frame(LOG_COL, LOG_ROW, LOG_W, LOG_H, theme::LINE);
    c.label(LOG_COL + 3, LOG_ROW, "journal", theme::DIM, theme::BG, false);
    let lines = log_lines(a);
    let vis = (LOG_H - 2) as usize;
    if lines.is_empty() {
        let hint = "le journal de l'opération s'affichera ici";
        c.text(LOG_COL + (LOG_W - hint.chars().count() as i32) / 2, LOG_ROW + LOG_H / 2, hint, theme::FAINT);
    } else {
        let total = lines.len();
        let max_scroll = total.saturating_sub(vis);
        let scroll = a.scroll.min(max_scroll);
        let start = total.saturating_sub(vis + scroll);
        for (i, (t, col)) in lines[start..(start + vis).min(total)].iter().enumerate() {
            c.text(LOG_COL + 2, LOG_ROW + 1 + i as i32, t, *col);
        }
        if total > vis {
            let thumb = (vis * vis / total).max(1);
            let pos = if max_scroll == 0 { 0 } else { (max_scroll - scroll) * (vis - thumb) / max_scroll };
            for r in 0..thumb {
                c.text(LOG_COL + LOG_W - 1, LOG_ROW + 1 + (pos + r) as i32, "┃", theme::DIM);
            }
            let hint = if scroll > 0 { format!(" ↓ {scroll} ligne(s) plus bas · molette ") } else { " molette pour défiler ".to_string() };
            let hint = hint.trim();
            c.label(LOG_COL + LOG_W - 3 - hint.chars().count() as i32, LOG_ROW + LOG_H - 1, hint, theme::DIM, theme::BG, false);
        }
    }

    // Barre du bas
    draw_button(c, a, Act::Folder, 2, BTN_FOLDER, theme::FG);
    match &a.release {
        Some(r) => draw_button(c, a, Act::Update, UPDATE_COL, &btn_update(r), theme::AMBER),
        // pas de nouvelle version : l'etat de la mise a jour est affiche en haut a droite
        None => {}
    }
    draw_button(c, a, Act::Impr, IMPR_COL, BTN_IMPR, theme::FG);
    draw_button(c, a, Act::Full, FULL_COL, BTN_FULL, theme::FG);
    draw_button(c, a, Act::Pst, PST_COL, BTN_PST, theme::FG);
    draw_button(c, a, Act::Quit, COLS - 2 - BTN_QUIT.len() as i32, BTN_QUIT, theme::FG);
}

// ------------------------------- Actions -------------------------------
fn sender(hwnd: HWND, file: File) -> Box<dyn Fn(Msg) + Send> {
    let h = hwnd as isize;
    Box::new(move |m: Msg| {
        if let Ok(mut q) = file.lock() { q.push_back(m); }
        unsafe { PostMessageW(h as HWND, WM_ENGINE, 0, 0); }
    })
}

enum Mode { Sauvegarde, Restauration(PathBuf), Complete, Pst(PathBuf), Drivers(Option<PathBuf>) }

fn start(hwnd: HWND, mode: Mode) {
    let file = with(|a| {
        if occupe(a) { return None; }
        a.en_cours = true;
        a.fini = None;
        a.log.clear();
        a.scroll = 0;
        a.etape.clear();
        a.progress = None;
        a.hover = None;
        Some(a.file.clone())
    }).flatten();
    let Some(file) = file else { return };
    unsafe { SetTimer(hwnd, TIMER_SPIN, 120, None); }
    invalidate(hwnd);
    let sink = sender(hwnd, file);
    std::thread::spawn(move || {
        let mut ctx = Ctx::new(sink);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match mode {
            Mode::Sauvegarde => backup::run(&mut ctx),
            Mode::Restauration(root) => restore::run(&mut ctx, root),
            Mode::Complete => {
                ctx.log(&format!("=== SAUVEGARDE COMPLETE AUTOBACKUP7PRO - poste {} - session '{}' - {} ===", sys::env("COMPUTERNAME"), sys::env("USERNAME"), sys::now()));
                ctx.step("1/1 Sauvegarde complete (AutoBackup7Pro)");
                let d = autobackup::sauvegarde_complete(&mut ctx, None, &sys::today());
                ctx.log(&format!("=== Termine : {} erreur(s) ===", ctx.erreurs));
                ctx.done(d);
            }
            Mode::Pst(root) => {
                // PST de la session (sauvegarde AutoBackup du disque) -> NAS, sans restauration complete.
                ctx.log_file = Some(root.join(format!("_envoi_pst_{}.txt", sys::today())));
                ctx.log(&format!("=== ENVOI DES PST SUR LE NAS - sauvegarde {} - {} ===", root.display(), sys::now()));
                ctx.step("1/1 PST et Thunderbird vers le NAS");
                pst::envoyer_nas(&mut ctx, &root);
                ctx.log(&format!("=== Termine : {} erreur(s) ===", ctx.erreurs));
                ctx.done(Some(root));
            }
            Mode::Drivers(root) => {
                // Imprimantes de l'ancien poste (liste du dossier de sauvegarde) reinstallees comme a la
                // restauration ; sans sauvegarde (ou sans liste) : choix manuel parmi les drivers integres.
                let liste = root.as_ref().map(|r| r.join("_restauration").join("imprimantes.csv")).filter(|f| f.is_file());
                if let (Some(r), Some(_)) = (&root, &liste) { ctx.log_file = Some(r.join(format!("_imprimantes_{}.txt", sys::today()))); }
                ctx.log(&format!("=== IMPRIMANTES - poste {} - {} ===", sys::env("COMPUTERNAME"), sys::now()));
                ctx.step("1/1 Imprimantes");
                match (&root, &liste) {
                    (Some(r), Some(_)) => {
                        ctx.log(&format!("Imprimantes de l'ancien poste : {}", r.display()));
                        imprimantes::restaurer(&mut ctx, r);
                    }
                    _ => {
                        if let Some(r) = &root { ctx.log(&format!("INFO    : pas de liste d'imprimantes dans {} : choix manuel des drivers", r.display())); }
                        imprimantes::lancer_drivers(&mut ctx);
                    }
                }
                ctx.log(&format!("=== Termine : {} erreur(s) ===", ctx.erreurs));
                ctx.done(if liste.is_some() { root } else { None });
            }
        }));
        if r.is_err() {
            ctx.erreurs += 1;
            ctx.log("ERREUR  : arret inattendu de l'operation (voir le message d'erreur).");
            ctx.done(None);
        }
    });
}

unsafe fn browse(hwnd: HWND) -> Option<PathBuf> {
    let title = sys::wide("Choisissez le dossier de sauvegarde");
    let mut name = [0u16; 1024];
    let bi = BROWSEINFOW {
        hwndOwner: hwnd,
        pidlRoot: null_mut(),
        pszDisplayName: name.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        lpfn: None,
        lParam: 0,
        iImage: 0,
    };
    let pidl = SHBrowseForFolderW(&bi);
    if pidl.is_null() { return None; }
    let mut buf = [0u16; 1024];
    let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) != 0;
    sys::liberer_com(pidl as *const _);
    if !ok { return None; }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..n]))).filter(|p| p.is_dir())
}

/// Dossier de sauvegarde MigHelper de la session : propose ceux trouves, sinon selection manuelle.
/// `question` : ex. "Restaurer cette sauvegarde".
fn choisir_sauvegarde(hwnd: HWND, titre: &str, question: &str) -> Option<PathBuf> {
    let c = restore::candidats();
    if c.len() == 1 && dialog::show(titre, &format!("Sauvegarde trouvée :\n\n    {}\n\n{question} ?", c[0].display()), Kind::Ask) {
        return Some(c[0].clone());
    }
    if c.len() > 1 {
        for p in &c {
            if dialog::show(titre, &format!("Plusieurs sauvegardes trouvées ({}).\n\n{question} ?\n\n    {}", c.len(), p.display()), Kind::Ask) {
                return Some(p.clone());
            }
        }
    }
    unsafe { browse(hwnd) }
}

fn lancer_maj(hwnd: HWND) {
    let Some((busy, rel, file)) = with(|a| (a.en_cours, a.release.clone(), a.file.clone())) else { return };
    let Some(r) = rel else { return };
    if busy {
        dialog::show("Mise à jour", "Une sauvegarde ou une restauration est en cours.\nMettez à jour une fois qu'elle est terminée.", Kind::Info);
        return;
    }
    if !dialog::show("Mise à jour", &format!("Installer la version {} (actuelle : {VERSION}) ?\n\nL'application va télécharger la nouvelle version depuis GitHub, se remplacer puis redémarrer.", r.version), Kind::Ask) {
        return;
    }
    with(|a| {
        a.maj_etat = MajEtat::EnCours;
        a.maj_txt = format!("téléchargement de la version {}...", r.version);
        a.hover = None;
    });
    unsafe { SetTimer(hwnd, TIMER_SPIN, 120, None); }
    invalidate(hwnd);
    let tx = sender(hwnd, file);
    std::thread::spawn(move || {
        let v = r.version.clone();
        let res = update::installer(&r, |recu, total| {
            let mo = |o: u64| o / (1024 * 1024);
            let t = if total > 0 { format!("téléchargement de la version {v} : {} % ({} / {} Mo)", recu * 100 / total, mo(recu), mo(total)) }
                else { format!("téléchargement de la version {v} : {} Mo", mo(recu)) };
            tx(Msg::MajProgres(t));
        });
        match res {
            Ok(exe) => tx(Msg::MajPrete(exe)),
            Err(e) => tx(Msg::MajErreur(e)),
        }
    });
}

/// Reglages (ecrou) : adresse IP du NAS de l'EHPAD (envoi des PST, pastille NAS).
fn reglages_dialogue(hwnd: HWND) {
    loop {
        let actuel = reglages::nas_txt();
        let c = dialog::choose("Réglages", &format!(
            "IP du NAS : {actuel}\n\nUtilisée pour l'envoi des PST / Thunderbird (\\\\{actuel}\\PST\\<session>)\net pour la pastille « NAS » en haut à droite."),
            Kind::Info, &[" IP du NAS ", " Fermer "], 1);
        if c != 0 { return; }
        let mut initial = actuel.clone();
        let mut msg = "» Saisissez l'adresse IP du NAS de l'EHPAD (ex. 192.168.1.20).\n  Par défaut : 192.168.1.15.".to_string();
        let ip = loop {
            let Some(s) = dialog::saisir("IP du NAS", &msg, &initial) else { break None };
            match mighelper_core::reglages::ip(&s) {
                Some(ip) => break Some(ip),
                None => { msg = format!("[x] « {} » n'est pas une adresse IP valide.\n\n» Saisissez l'adresse IP du NAS de l'EHPAD (ex. 192.168.1.20).", s.trim()); initial = s; }
            }
        };
        let Some(ip) = ip else { continue };
        let r = reglages::changer_nas(ip);
        with(|a| {
            a.ping_nas = None;
            a.log.push(format!("INFO    : IP du NAS reglee sur {}", mighelper_core::reglages::ip_txt(ip)));
        });
        invalidate(hwnd);
        if let Err(e) = r {
            dialog::show("Réglages", &format!("L'adresse est utilisée jusqu'à la fermeture de MigHelper,\nmais n'a pas pu être enregistrée :\n\n{e}"), Kind::Warn);
        }
    }
}

fn perform(hwnd: HWND, act: Act) {
    if !with(|a| enabled(a, act)).unwrap_or(false) { return; }
    match act {
        Act::Save => start(hwnd, Mode::Sauvegarde),
        Act::Restore => { if let Some(root) = choisir_sauvegarde(hwnd, "Restauration", "Restaurer cette sauvegarde") { start(hwnd, Mode::Restauration(root)); } }
        Act::Folder => { if let Some(Some(d)) = with(|a| a.dossier.clone()) { sys::open_folder(&d); } }
        Act::Update => lancer_maj(hwnd),
        Act::Full => start(hwnd, Mode::Complete),
        Act::Pst => { if let Some(root) = choisir_sauvegarde(hwnd, "Envoi des PST sur le NAS", "Utiliser cette sauvegarde") { start(hwnd, Mode::Pst(root)); } }
        Act::Reglages => reglages_dialogue(hwnd),
        // sauvegarde de la session (liste des imprimantes) ; aucune : choix manuel des drivers
        Act::Impr => { let root = choisir_sauvegarde(hwnd, "Imprimantes", "Reinstaller les imprimantes de cette sauvegarde"); start(hwnd, Mode::Drivers(root)); }
        Act::Quit => {
            let busy = with(|a| occupe(a)).unwrap_or(false);
            if !busy || dialog::show("MigHelper", "Une opération est en cours. Quitter quand même ?", Kind::Ask) {
                unsafe { DestroyWindow(hwnd); }
            }
        }
    }
}

/// Messages du moteur / de la mise a jour.
fn engine(hwnd: HWND) {
    enum Apres { Erreur(String), Relancer(PathBuf) }
    let mut apres = Vec::new();
    with(|a| {
        let msgs: Vec<Msg> = a.file.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
        for m in msgs {
            match m {
                Msg::Log(l) => {
                    if a.scroll > 0 { a.scroll += grid::wrap(&l, (LOG_W - 4) as usize).len(); }
                    a.log.push(l);
                }
                Msg::Step(s) => {
                    a.progress = s.split_whitespace().next().and_then(|t| t.split_once('/'))
                        .and_then(|(n, m)| Some((n.parse().ok()?, m.parse().ok()?)));
                    a.etape = s;
                }
                Msg::Done { dossier, erreurs } => {
                    a.en_cours = false;
                    a.fini = Some(erreurs);
                    a.dossier = dossier;
                }
                Msg::MajInfo(t) => {
                    a.maj_etat = if t.starts_with("Version") { MajEtat::AJour } else { MajEtat::HorsLigne };
                    a.maj_txt = t;
                }
                Msg::MajDispo(r) => {
                    a.maj_etat = MajEtat::Dispo;
                    a.maj_txt = format!("nouvelle version {} disponible", r.version);
                    a.release = Some(r);
                }
                Msg::MajErreur(e) => {
                    a.maj_etat = MajEtat::Dispo;
                    a.maj_txt = "échec de la mise à jour".into();
                    apres.push(Apres::Erreur(e));
                }
                Msg::MajPrete(exe) => apres.push(Apres::Relancer(exe)),
                Msg::MajProgres(t) => a.maj_txt = t,
                Msg::Ping(ok) => a.ping = Some(ok),
                Msg::PingNas(ok) => a.ping_nas = Some(ok),
                Msg::WinMaj(t, n) => a.win = Some((t, n)),
            }
        }
        if !occupe(a) { unsafe { KillTimer(hwnd, TIMER_SPIN); } }
    });
    invalidate(hwnd);
    for x in apres {
        match x {
            Apres::Erreur(e) => { dialog::show("Mise à jour", &format!("La mise à jour a échoué :\n\n{e}\n\nL'application actuelle reste utilisable."), Kind::Warn); }
            Apres::Relancer(exe) => {
                if !sys::spawn(&exe, &[]) { dialog::show("Mise à jour", "La mise à jour est installée. Relancez l'application.", Kind::Info); }
                unsafe { DestroyWindow(hwnd); }
                return;
            }
        }
    }
}

// ------------------------------- Fenetre -------------------------------
fn window_size(f: &Fonts) -> (i32, i32) {
    let (cw, ch) = f.client_size(COLS, ROWS);
    let mut r = RECT { left: 0, top: 0, right: cw, bottom: ch };
    unsafe { AdjustWindowRectEx(&mut r, style(), 0, 0); }
    (r.right - r.left, r.bottom - r.top)
}
fn style() -> WINDOW_STYLE { WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX }

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let done = with(|a| { let a: &App = a; grid::paint(hwnd, &a.fonts, |c| draw(a, c)); });
            if done.is_none() { return DefWindowProcW(hwnd, msg, wp, lp); }
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            let (x, y) = mouse_xy(lp);
            with(|a| {
                if !a.tracking {
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    TrackMouseEvent(&mut t);
                    a.tracking = true;
                }
                let h = hit_at(a, x, y);
                if h != a.hover { a.hover = h; invalidate(hwnd); }
            });
            0
        }
        WM_MOUSELEAVE => {
            with(|a| { a.tracking = false; if a.hover.take().is_some() { invalidate(hwnd); } });
            0
        }
        WM_SETCURSOR => {
            if (lp & 0xFFFF) as u32 == HTCLIENT && with(|a| a.hover.is_some()).unwrap_or(false) {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse_xy(lp);
            if let Some(Some(act)) = with(|a| hit_at(a, x, y)) { perform(hwnd, act); }
            0
        }
        WM_CHAR => {
            let act = match char::from_u32(wp as u32).map(|c| c.to_ascii_lowercase()) {
                Some('1') => Some(Act::Save),
                Some('2') => Some(Act::Restore),
                Some('o') => Some(Act::Folder),
                Some('u') => Some(Act::Update),
                Some('a') => Some(Act::Full),
                Some('p') => Some(Act::Pst),
                Some('i') => Some(Act::Impr),
                Some('r') => Some(Act::Reglages),
                Some('q') => Some(Act::Quit),
                _ => None,
            };
            if let Some(act) = act { perform(hwnd, act); }
            0
        }
        WM_KEYDOWN => {
            if wp as u16 == VK_ESCAPE { perform(hwnd, Act::Quit); }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) & 0xFFFF) as u16 as i16;
            with(|a| {
                let total = log_lines(a).len();
                let max = total.saturating_sub((LOG_H - 2) as usize);
                a.scroll = if delta > 0 { (a.scroll + 3).min(max) } else { a.scroll.saturating_sub(3) };
            });
            invalidate(hwnd);
            0
        }
        WM_TIMER => {
            with(|a| a.spin = a.spin.wrapping_add(1));
            invalidate(hwnd);
            0
        }
        WM_ENGINE => { engine(hwnd); 0 }
        WM_DPICHANGED => {
            let dpi = (wp & 0xFFFF) as u32;
            let r = *(lp as *const RECT);
            if let Some((w, h)) = with(|a| { a.fonts = Fonts::new(dpi); window_size(&a.fonts) }) {
                SetWindowPos(hwnd, null_mut(), r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            invalidate(hwnd);
            0
        }
        WM_CLOSE => { perform(hwnd, Act::Quit); 0 }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub fn run() -> Result<(), String> {
    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let name = sys::wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance(),
            hIcon: super::icone(false),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: name.as_ptr(),
            hIconSm: super::icone(true),
        };
        if RegisterClassExW(&wc) == 0 { return Err("enregistrement de la classe de fenetre impossible".into()); }

        let fonts = Fonts::new(sys::dpi_systeme());
        let (w, h) = window_size(&fonts);
        let x = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2).max(0);
        let y = ((GetSystemMetrics(SM_CYSCREEN) - h) / 2).max(0);
        let file: File = Arc::new(Mutex::new(VecDeque::new()));
        APP.with(|a| *a.borrow_mut() = Some(App {
            fonts, log: Vec::new(), scroll: 0, etape: String::new(), progress: None, en_cours: false, fini: None,
            dossier: None, maj_txt: "recherche de mise à jour...".into(), maj_etat: MajEtat::Verif, ping: None, ping_nas: None, win: None, release: None,
            hover: None, tracking: false, spin: 0, file: file.clone(),
        }));

        let hwnd = CreateWindowExW(0, name.as_ptr(), sys::wide("MigHelper").as_ptr(), style(), x, y, w, h, null_mut(), null_mut(), hinstance(), null());
        if hwnd.is_null() { return Err("creation de la fenetre impossible".into()); }
        dark_frame(hwnd, false);
        super::caption_color(hwnd, theme::BG);
        dialog::set_owner(hwnd);

        // Le moniteur de la fenetre peut avoir un autre DPI que le systeme.
        let dpi = sys::dpi_fenetre(hwnd);
        if let Some(Some((w2, h2))) = with(|a| if a.fonts.dpi != dpi { a.fonts = Fonts::new(dpi); Some(window_size(&a.fonts)) } else { None }) {
            SetWindowPos(hwnd, null_mut(), 0, 0, w2, h2, SWP_NOZORDER | SWP_NOMOVE | SWP_NOACTIVATE);
        }
        ShowWindow(hwnd, SW_SHOW);

        // Verification de version en arriere-plan (l'interface reste utilisable hors ligne).
        update::nettoyer();
        // Ping du serveur interne en continu (toutes les 15 s), affiche sous l etat de mise a jour.
        let tx_ping = sender(hwnd, file.clone());
        std::thread::spawn(move || loop {
            tx_ping(Msg::Ping(sys::ping(sys::SERVEUR_INTERNE, 4, 1000)));
            std::thread::sleep(std::time::Duration::from_secs(15));
        });
        let tx_nas = sender(hwnd, file.clone());
        std::thread::spawn(move || loop {
            // adresse reglable : si elle change pendant l'attente, nouveau test aussitot
            let ip = reglages::nas();
            let ok = sys::ping(ip, 4, 1000);
            if reglages::nas() == ip { tx_nas(Msg::PingNas(ok)); }
            for _ in 0..15 {
                std::thread::sleep(std::time::Duration::from_secs(1));
                if reglages::nas() != ip { break; }
            }
        });
        // Mise a jour Windows 11 du disque de migration : verification (et telechargement) en arriere-plan.
        let tx_win = sender(hwnd, file.clone());
        std::thread::spawn(move || {
            crate::win::majwin::verifier(&|t, n| tx_win(Msg::WinMaj(t, match n {
                crate::win::majwin::Niveau::Info => 0, crate::win::majwin::Niveau::Ok => 1,
                crate::win::majwin::Niveau::EnCours => 2, crate::win::majwin::Niveau::Erreur => 3 })), &|l| tx_win(Msg::Log(l)));
        });
        let tx = sender(hwnd, file);
        std::thread::spawn(move || match update::verifier() {
            Ok(Some(r)) => tx(Msg::MajDispo(r)),
            Ok(None) => tx(Msg::MajInfo(format!("Version {VERSION} à jour."))),
            Err(e) => tx(Msg::MajInfo(format!("Mise à jour non vérifiée : {e}"))),
        });

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
