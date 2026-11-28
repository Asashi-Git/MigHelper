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
pub enum Kind { Info, Warn, Ask }

const CLASS: &str = "MigHelperDialog";
const COLS: i32 = 80;
const TEXT_W: usize = 74;
const MAX_LINES: usize = 40;
pub const WM_MOUSELEAVE: u32 = 0x02A3;

/// Fenetre principale (proprietaire des dialogues), 0 si aucune.
static OWNER: AtomicIsize = AtomicIsize::new(0);
pub fn set_owner(h: HWND) { OWNER.store(h as isize, Ordering::Relaxed); }
fn owner() -> HWND {
    let h = OWNER.load(Ordering::Relaxed) as HWND;
    if !h.is_null() && unsafe { IsWindow(h) } != 0 { h } else { null_mut() }
}

struct Dlg {
    title: String,
    lines: Vec<String>,
    kind: Kind,
    /// (libelle, valeur renvoyee, colonne, largeur)
    buttons: Vec<(&'static str, bool, i32, i32)>,
    btn_row: i32,
    rows: i32,
    focus: usize,
    hover: Option<usize>,
    tracking: bool,
    result: Option<bool>,
    owner: HWND,
    fonts: Fonts,
}

impl Dlg {
    fn cancel_value(&self) -> bool { self.kind != Kind::Ask }
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        let (c, r) = self.fonts.cell_at(x, y);
        if r != self.btn_row { return None; }
        self.buttons.iter().position(|b| c >= b.2 && c < b.2 + b.3)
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
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: name.as_ptr(),
            hIconSm: null_mut(),
        };
        RegisterClassExW(&wc);
    });
}

fn finish(hwnd: HWND, d: &mut Dlg, value: bool) {
    if d.result.is_some() { return; }
    d.result = Some(value);
    unsafe {
        if !d.owner.is_null() { EnableWindow(d.owner, 1); }
        DestroyWindow(hwnd);
    }
}

fn draw(d: &Dlg, c: &Canvas) {
    let (icon, col) = match d.kind {
        Kind::Info => ("[i]", theme::ACCENT),
        Kind::Warn => ("[!]", theme::AMBER),
        Kind::Ask => ("[?]", theme::ACCENT),
    };
    c.frame(0, 0, COLS, d.rows, theme::LINE);
    let titre = grid::truncate(&d.title, (COLS - 12) as usize);
    c.fill(2, 0, titre.chars().count() as i32 + 7, 1, theme::BG);
    c.bold(3, 0, icon, col);
    c.bold(7, 0, &titre, theme::BRIGHT);
    for (i, l) in d.lines.iter().enumerate() {
        c.text(3, 2 + i as i32, l, theme::FG);
    }
    for (i, b) in d.buttons.iter().enumerate() {
        let active = d.hover == Some(i) || (d.hover.is_none() && d.focus == i);
        if active { c.fill(b.2, d.btn_row, b.3, 1, theme::PANEL); }
        let label = format!("[ {} ]", b.0);
        if active { c.bold(b.2, d.btn_row, &label, theme::ACCENT); } else { c.text(b.2, d.btn_row, &label, theme::DIM); }
    }
    let hint = if d.kind == Kind::Ask { " entree = valider · o / n · echap = non " } else { " entree = ok " };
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
            if let Some(i) = d.hit(x, y) { let v = d.buttons[i].1; finish(hwnd, d, v); }
            0
        }
        WM_KEYDOWN => {
            let k = wp as u16;
            if k == VK_RETURN { let v = d.buttons[d.focus].1; finish(hwnd, d, v); }
            else if k == VK_ESCAPE { let v = d.cancel_value(); finish(hwnd, d, v); }
            else if k == VK_LEFT || k == VK_RIGHT || k == VK_TAB {
                d.focus = (d.focus + 1) % d.buttons.len();
                d.hover = None;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_CHAR => {
            if d.kind == Kind::Ask {
                match char::from_u32(wp as u32).map(|c| c.to_ascii_lowercase()) {
                    Some('o') | Some('y') => finish(hwnd, d, true),
                    Some('n') => finish(hwnd, d, false),
                    _ => {}
                }
            }
            0
        }
        WM_CLOSE => { let v = d.cancel_value(); finish(hwnd, d, v); 0 }
        WM_NCDESTROY => { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0); DefWindowProcW(hwnd, msg, wp, lp) }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Affiche un dialogue modal. Renvoie true pour "OK"/"Oui", false pour "Non".
pub fn show(title: &str, text: &str, kind: Kind) -> bool {
    register();
    let owner = owner();
    let fonts = if owner.is_null() { Fonts::new(unsafe { GetDpiForSystem() }) } else { Fonts::for_window(owner) };
    let mut lines = grid::wrap(text.trim_end(), TEXT_W);
    if lines.len() > MAX_LINES { lines.truncate(MAX_LINES - 1); lines.push("...".into()); }
    let n = lines.len() as i32;
    let rows = n + 6;
    let btn_row = n + 3;
    let labels: Vec<(&'static str, bool)> = if kind == Kind::Ask { vec![("  Oui  ", true), ("  Non  ", false)] } else { vec![("   OK   ", true)] };
    let total: i32 = labels.iter().map(|l| l.0.len() as i32 + 4).sum::<i32>() + 4 * (labels.len() as i32 - 1);
    let mut col = (COLS - total) / 2;
    let mut buttons = Vec::new();
    for (l, v) in labels {
        let w = l.len() as i32 + 4;
        buttons.push((l, v, col, w));
        col += w + 4;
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
        title: title.to_string(), lines, kind, buttons, btn_row, rows, focus: 0, hover: None, tracking: false, result: None, owner, fonts,
    }));
    unsafe {
        if !owner.is_null() { EnableWindow(owner, 0); }
        let ex = if owner.is_null() { WS_EX_TOPMOST } else { WS_EX_TOOLWINDOW };
        let class = wide(CLASS);
        let hwnd = CreateWindowExW(ex, class.as_ptr(), wide(title).as_ptr(), WS_POPUP, x, y, w, h, owner, null_mut(), hinstance(), st as *const _);
        if hwnd.is_null() {
            if !owner.is_null() { EnableWindow(owner, 1); }
            drop(Box::from_raw(st));
            return kind != Kind::Ask;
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
        if IsWindow(hwnd) != 0 { finish(hwnd, &mut *st, kind != Kind::Ask); }
        let b = Box::from_raw(st);
        b.result.unwrap_or(kind != Kind::Ask)
    }
}
