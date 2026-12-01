//! Boites de dialogue modales au style de l'application (sombre, ASCII).
//! Utilisables depuis n'importe quel thread (le moteur les appelle depuis son thread de travail) :
//! chaque appel cree sa fenetre et sa propre boucle de messages, et desactive la fenetre principale.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Once;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;

use super::grid::{self, Canvas, Fonts};
use super::{dark_frame, hinstance, mouse_xy, theme};
use crate::win::sys::wide;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Info, Warn, Ask, Error, Success }

const CLASS: &str = "MigHelperDialog";
const COLS: i32 = 84;
const TEXT_W: usize = 78;
const MAX_LINES: usize = 30;
pub const WM_MOUSELEAVE: u32 = 0x02A3;

/// Fenetre principale (proprietaire des dialogues), 0 si aucune.
static OWNER: AtomicIsize = AtomicIsize::new(0);
pub fn set_owner(h: HWND) { OWNER.store(h as isize, Ordering::Relaxed); }
pub fn owner() -> HWND {
    let h = OWNER.load(Ordering::Relaxed) as HWND;
    if !h.is_null() && unsafe { IsWindow(h) } != 0 { h } else { null_mut() }
}

struct Dlg {
    title: String,
    /// Lignes affichees (apres retour a la ligne) et leur couleur (celle de la ligne d'origine).
    lines: Vec<(String, windows_sys::Win32::Foundation::COLORREF)>,
    kind: Kind,
    /// (libelle, colonne, largeur) ; la valeur renvoyee est l'indice du bouton.
    buttons: Vec<(String, i32, i32)>,
    /// Bouton renvoye par Echap / fermeture.
    cancel: usize,
    /// Raccourcis o / n (dialogue Oui / Non).
    yes_no: bool,
    btn_row: i32,
    rows: i32,
    focus: usize,
    hover: Option<usize>,
    tracking: bool,
    result: Option<usize>,
    owner: HWND,
    fonts: Fonts,
    /// Champ de saisie (dialogue `saisir`) : texte en cours et ligne d'affichage.
    input: Option<String>,
    input_row: i32,
    /// Saisie masquee (mot de passe) : points a l'affichage.
    masque: bool,
}

/// Longueur maximale du champ de saisie.
const INPUT_MAX: usize = 70;

impl Dlg {
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        let (c, r) = self.fonts.cell_at(x, y);
        if r != self.btn_row { return None; }
        self.buttons.iter().position(|b| c >= b.1 && c < b.1 + b.2)
    }
}

fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let name = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance(),
            hIcon: super::icone(false),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: name.as_ptr(),
            hIconSm: super::icone(true),
        };
        RegisterClassExW(&wc);
    });
}

fn finish(hwnd: HWND, d: &mut Dlg, value: usize) {
    if d.result.is_some() { return; }
    d.result = Some(value);
    unsafe {
        if !d.owner.is_null() { EnableWindow(d.owner, 1); }
        DestroyWindow(hwnd);
    }
}

/// Couleur d'une ligne de texte selon son marqueur : "[x]" rouge, "[!]" orange, "[ok]" vert.
fn line_color(l: &str) -> windows_sys::Win32::Foundation::COLORREF {
    let t = l.trim_start();
    if t.starts_with("[x]") { theme::RED }
    else if t.starts_with("[!]") { theme::AMBER }
    else if t.starts_with("[ok]") { theme::GREEN }
    else if t.starts_with("»") { theme::ACCENT }
    else { theme::FG }
}

fn draw(d: &Dlg, c: &Canvas) {
    let (icon, col) = match d.kind {
        Kind::Info => ("[i]", theme::ACCENT),
        Kind::Warn => ("[!]", theme::AMBER),
        Kind::Ask => ("[?]", theme::ACCENT),
        Kind::Error => ("[x]", theme::RED),
        Kind::Success => ("[+]", theme::GREEN),
    };
    c.frame(0, 0, COLS, d.rows, match d.kind { Kind::Error => theme::RED, Kind::Success => theme::GREEN, _ => theme::LINE });
    let titre = grid::truncate(&d.title, (COLS - 12) as usize);
    c.fill(2, 0, titre.chars().count() as i32 + 7, 1, theme::BG);
    c.bold(3, 0, icon, col);
    c.bold(7, 0, &titre, theme::BRIGHT);
    for (i, (l, col)) in d.lines.iter().enumerate() {
        c.text(3, 2 + i as i32, l, *col);
    }
    if let Some(t) = &d.input {
        // champ : fond PANEL, texte (fin visible si trop long) et curseur
        c.fill(3, d.input_row, TEXT_W as i32, 1, theme::PANEL);
        c.text(3, d.input_row, "›", theme::ACCENT);
        let visible = TEXT_W - 4;
        let affiche: String = if d.masque { "•".repeat(t.chars().count()) } else { t.clone() };
        let n = affiche.chars().count();
        let vu: String = if n > visible { affiche.chars().skip(n - visible).collect() } else { affiche.clone() };
        c.bold(5, d.input_row, &vu, theme::BRIGHT);
        c.text(5 + vu.chars().count() as i32, d.input_row, "█", theme::ACCENT);
    }
    for (i, b) in d.buttons.iter().enumerate() {
        let active = d.hover == Some(i) || (d.hover.is_none() && d.focus == i);
        if active { c.fill(b.1, d.btn_row, b.2, 1, theme::PANEL); }
        let label = format!("[ {} ]", b.0);
        if active { c.bold(b.1, d.btn_row, &label, theme::ACCENT); } else { c.text(b.1, d.btn_row, &label, theme::DIM); }
    }
    let hint = if d.input.is_some() { " entree = valider · echap = annuler " }
        else if d.yes_no { " entree = valider · o / n · echap = non " }
        else if d.buttons.len() > 1 { " fleches = choisir · entree = valider " }
        else { " entree = ok " };
    let hint = hint.trim();
    c.label(COLS - 3 - hint.chars().count() as i32, d.rows - 1, hint, theme::DIM, theme::BG, false);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = lp as *const CREATESTRUCTW;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dlg;
    if p.is_null() { return DefWindowProcW(hwnd, msg, wp, lp); }
    let d = &mut *p;
    match msg {
        WM_PAINT => { let dd: &Dlg = &*d; grid::paint(hwnd, &dd.fonts, |c| draw(dd, c)); 0 }
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => {
            let r = DefWindowProcW(hwnd, msg, wp, lp);
            if r == HTCLIENT as LRESULT {
                // la ligne de titre sert de poignee pour deplacer la fenetre
                let mut wr: RECT = std::mem::zeroed();
                GetWindowRect(hwnd, &mut wr);
                let (_, y) = mouse_xy(lp);
                if y - wr.top < d.fonts.pad() + d.fonts.ch { return HTCAPTION as LRESULT; }
            }
            r
        }
        WM_MOUSEMOVE => {
            if !d.tracking {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut t);
                d.tracking = true;
            }
            let (x, y) = mouse_xy(lp);
            let h = d.hit(x, y);
            if h != d.hover { d.hover = h; InvalidateRect(hwnd, std::ptr::null(), 0); }
            0
        }
        WM_MOUSELEAVE => { d.tracking = false; if d.hover.take().is_some() { InvalidateRect(hwnd, std::ptr::null(), 0); } 0 }
        WM_SETCURSOR => {
            if (lp & 0xFFFF) as u32 == HTCLIENT && d.hover.is_some() { SetCursor(LoadCursorW(null_mut(), IDC_HAND)); return 1; }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse_xy(lp);
            if let Some(i) = d.hit(x, y) { finish(hwnd, d, i); }
            0
        }
        WM_KEYDOWN => {
            let k = wp as u16;
            let n = d.buttons.len();
            if k == VK_RETURN { let v = d.focus; finish(hwnd, d, v); }
            else if k == VK_ESCAPE { let v = d.cancel; finish(hwnd, d, v); }
            else if k == VK_RIGHT || k == VK_TAB { d.focus = (d.focus + 1) % n; d.hover = None; InvalidateRect(hwnd, std::ptr::null(), 0); }
            else if k == VK_LEFT { d.focus = (d.focus + n - 1) % n; d.hover = None; InvalidateRect(hwnd, std::ptr::null(), 0); }
            0
        }
        WM_CHAR => {
            if let Some(t) = d.input.as_mut() {
                match char::from_u32(wp as u32) {
                    Some('\u{8}') => { t.pop(); }
                    Some(ch) if !ch.is_control() && t.chars().count() < INPUT_MAX => t.push(ch),
                    _ => {}
                }
                InvalidateRect(hwnd, std::ptr::null(), 0);
            } else if d.yes_no {
                match char::from_u32(wp as u32).map(|c| c.to_ascii_lowercase()) {
                    Some('o') | Some('y') => finish(hwnd, d, 0),
                    Some('n') => finish(hwnd, d, 1),
                    _ => {}
                }
            }
            0
        }
        WM_CLOSE => { let v = d.cancel; finish(hwnd, d, v); 0 }
        WM_NCDESTROY => { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0); DefWindowProcW(hwnd, msg, wp, lp) }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Affiche un dialogue modal. Renvoie true pour "OK"/"Oui", false pour "Non".
pub fn show(title: &str, text: &str, kind: Kind) -> bool {
    if kind == Kind::Ask { choose_ex(title, text, kind, &["  Oui  ", "  Non  "], 1, true, None, false).0 == 0 }
    else { choose_ex(title, text, kind, &["   OK   "], 0, false, None, false); true }
}

/// Dialogue modal a boutons libres. Renvoie l'indice du bouton choisi
/// (`cancel` pour Echap / fermeture). Le premier bouton a le focus.
pub fn choose(title: &str, text: &str, kind: Kind, labels: &[&str], cancel: usize) -> usize {
    choose_ex(title, text, kind, labels, cancel, false, None, false).0
}

/// Dialogue de saisie d'une ligne de texte (pre-remplie avec `initial`).
/// Renvoie Some(texte) sur "Valider" / Entree, None sur "Annuler" / Echap.
pub fn saisir(title: &str, text: &str, initial: &str) -> Option<String> {
    choose_ex(title, text, Kind::Ask, &[" Valider ", " Annuler "], 1, false, Some(initial), false).1
}

/// Saisie d'un mot de passe (caracteres masques). None sur "Annuler" / Echap.
pub fn saisir_mdp(title: &str, text: &str) -> Option<String> {
    choose_ex(title, text, Kind::Ask, &[" Valider ", " Annuler "], 1, false, Some(""), true).1
}

fn choose_ex(title: &str, text: &str, kind: Kind, labels: &[&str], cancel: usize, yes_no: bool, input: Option<&str>, masque: bool) -> (usize, Option<String>) {
    register();
    let labels: Vec<&str> = if labels.is_empty() { vec!["   OK   "] } else { labels.to_vec() };
    let cancel = cancel.min(labels.len() - 1);
    let owner = owner();
    let fonts = if owner.is_null() { Fonts::new(unsafe { GetDpiForSystem() }) } else { Fonts::for_window(owner) };
    let mut lines: Vec<(String, windows_sys::Win32::Foundation::COLORREF)> = Vec::new();
    for logique in text.trim_end().split('\n') {
        let col = line_color(logique);
        for l in grid::wrap(logique, TEXT_W) { lines.push((l, col)); }
    }
    if lines.len() > MAX_LINES { lines.truncate(MAX_LINES - 1); lines.push(("... (suite dans le journal)".into(), theme::DIM)); }
    let n = lines.len() as i32;
    let extra = if input.is_some() { 2 } else { 0 };
    let rows = n + 6 + extra;
    let input_row = n + 3;
    let btn_row = n + 3 + extra;
    let gap = 3;
    let total: i32 = labels.iter().map(|l| l.chars().count() as i32 + 4).sum::<i32>() + gap * (labels.len() as i32 - 1);
    let mut col = ((COLS - total) / 2).max(2);
    let mut buttons = Vec::new();
    for l in &labels {
        let w = l.chars().count() as i32 + 4;
        buttons.push((l.to_string(), col, w));
        col += w + gap;
    }

    let (w, h) = fonts.client_size(COLS, rows);
    let (x, y) = unsafe {
        if owner.is_null() {
            ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) / 2)
        } else {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(owner, &mut r);
            (r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top - h) / 2)
        }
    };

    let st = Box::into_raw(Box::new(Dlg {
        title: title.to_string(), lines, kind, buttons, cancel, yes_no, btn_row, rows, focus: 0, hover: None, tracking: false, result: None, owner, fonts,
        input: input.map(str::to_string), input_row, masque,
    }));
    unsafe {
        if !owner.is_null() { EnableWindow(owner, 0); }
        let ex = if owner.is_null() { WS_EX_TOPMOST } else { WS_EX_TOOLWINDOW };
        let class = wide(CLASS);
        let hwnd = CreateWindowExW(ex, class.as_ptr(), wide(title).as_ptr(), WS_POPUP, x, y, w, h, owner, null_mut(), hinstance(), st as *const _);
        if hwnd.is_null() {
            if !owner.is_null() { EnableWindow(owner, 1); }
            drop(Box::from_raw(st));
            return (cancel, None);
        }
        dark_frame(hwnd, true);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        while (*st).result.is_none() {
            let r = GetMessageW(&mut msg, null_mut(), 0, 0);
            if r == 0 { PostQuitMessage(msg.wParam as i32); break; }
            if r == -1 { break; }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if IsWindow(hwnd) != 0 { finish(hwnd, &mut *st, cancel); }
        let b = Box::from_raw(st);
        let r = b.result.unwrap_or(cancel);
        (r, if r == 0 { b.input.clone() } else { None })
    }
}
