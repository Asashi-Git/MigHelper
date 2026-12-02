//! Rendu "terminal" : une grille de caracteres monospace dessinee en GDI, en double tampon.
//! Chaque caractere est force sur sa cellule (ExtTextOutW + avances fixes), donc les cadres
//! en caracteres de dessin restent alignes quelle que soit la police de repli.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{COLORREF, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;

use super::theme;
use crate::win::sys::wide;

/// Polices (normale + grasse) et taille d'une cellule, pour un DPI donne.
pub struct Fonts {
    pub normal: HFONT,
    pub bold: HFONT,
    pub symbole: HFONT,
    pub cw: i32,
    pub ch: i32,
    pub dpi: u32,
}

impl Fonts {
    pub fn new(dpi: u32) -> Fonts {
        let dpi = if dpi == 0 { 96 } else { dpi };
        let h = -((11 * dpi as i32 + 36) / 72); // 11 pt
        let mk = |weight: u32| unsafe {
            CreateFontW(h, 0, 0, 0, weight as i32, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32, ANTIALIASED_QUALITY as u32, (FIXED_PITCH | FF_MODERN) as u32, wide("Consolas").as_ptr())
        };
        let normal = mk(FW_NORMAL);
        let bold = mk(FW_BOLD);
        // pictogrammes absents de Consolas (ex. ⚙)
        let symbole = unsafe {
            CreateFontW(h, 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32, ANTIALIASED_QUALITY as u32, (VARIABLE_PITCH | FF_DONTCARE) as u32, wide("Segoe UI Symbol").as_ptr())
        };
        let (mut cw, mut ch) = (8, 16);
        unsafe {
            let dc = GetDC(null_mut());
            let old = SelectObject(dc, normal);
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            if GetTextMetricsW(dc, &mut tm) != 0 {
                cw = tm.tmAveCharWidth.max(1);
                ch = (tm.tmHeight + tm.tmExternalLeading).max(1);
            }
            SelectObject(dc, old);
            ReleaseDC(null_mut(), dc);
        }
        Fonts { normal, bold, symbole, cw, ch, dpi }
    }
    pub fn for_window(hwnd: HWND) -> Fonts { Fonts::new(unsafe { GetDpiForWindow(hwnd) }) }
    /// Marge interieure (en pixels) autour de la grille.
    pub fn pad(&self) -> i32 { self.cw }
    /// Taille client (px) necessaire pour une grille cols x rows.
    pub fn client_size(&self, cols: i32, rows: i32) -> (i32, i32) {
        (cols * self.cw + 2 * self.pad(), rows * self.ch + 2 * self.pad())
    }
    /// Pixel -> cellule.
    pub fn cell_at(&self, x: i32, y: i32) -> (i32, i32) {
        let (x, y) = (x - self.pad(), y - self.pad());
        (if x < 0 { -1 } else { x / self.cw }, if y < 0 { -1 } else { y / self.ch })
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.normal);
            DeleteObject(self.bold);
            DeleteObject(self.symbole);
        }
    }
}

/// Surface de dessin (en cellules).
pub struct Canvas<'a> {
    dc: HDC,
    f: &'a Fonts,
}

impl<'a> Canvas<'a> {
    fn px(&self, col: i32, row: i32) -> (i32, i32) { (self.f.pad() + col * self.f.cw, self.f.pad() + row * self.f.ch) }

    fn run(&self, col: i32, row: i32, s: &str, color: COLORREF, bold: bool) {
        let w: Vec<u16> = s.encode_utf16().collect();
        if w.is_empty() { return; }
        // une avance fixe par unite UTF-16 (les caracteres hors BMP sont rares ici)
        let dx = vec![self.f.cw; w.len()];
        let (x, y) = self.px(col, row);
        unsafe {
            SelectObject(self.dc, if bold { self.f.bold } else { self.f.normal });
            SetTextColor(self.dc, color);
            ExtTextOutW(self.dc, x, y, 0, null(), w.as_ptr(), w.len() as u32, dx.as_ptr());
        }
    }
    pub fn text(&self, col: i32, row: i32, s: &str, color: COLORREF) { self.run(col, row, s, color, false) }

    /// Pictogramme (police symboles), centre sur `cells` cellules.
    pub fn symbole(&self, col: i32, row: i32, cells: i32, s: &str, color: COLORREF) {
        let w: Vec<u16> = s.encode_utf16().collect();
        if w.is_empty() { return; }
        let (x, y) = self.px(col, row);
        unsafe {
            SelectObject(self.dc, self.f.symbole);
            SetTextColor(self.dc, color);
            let mut sz: windows_sys::Win32::Foundation::SIZE = std::mem::zeroed();
            GetTextExtentPoint32W(self.dc, w.as_ptr(), w.len() as i32, &mut sz);
            let dx = ((cells * self.f.cw - sz.cx) / 2).max(0);
            let dy = ((self.f.ch - sz.cy) / 2).max(0);
            ExtTextOutW(self.dc, x + dx, y + dy, 0, null(), w.as_ptr(), w.len() as u32, null());
        }
    }
    pub fn bold(&self, col: i32, row: i32, s: &str, color: COLORREF) { self.run(col, row, s, color, true) }

    /// Texte tronque a `max` caracteres (avec "...").
    pub fn text_max(&self, col: i32, row: i32, s: &str, max: usize, color: COLORREF) {
        self.text(col, row, &truncate(s, max), color)
    }

    pub fn fill(&self, col: i32, row: i32, w: i32, h: i32, color: COLORREF) {
        let (x, y) = self.px(col, row);
        let r = RECT { left: x, top: y, right: x + w * self.f.cw, bottom: y + h * self.f.ch };
        unsafe {
            let b = CreateSolidBrush(color);
            FillRect(self.dc, &r, b);
            DeleteObject(b);
        }
    }

    /// Cadre en caracteres de dessin (w x h cellules, bordures comprises).
    pub fn frame(&self, col: i32, row: i32, w: i32, h: i32, color: COLORREF) {
        if w < 2 || h < 2 { return; }
        let mid = "─".repeat((w - 2) as usize);
        self.text(col, row, &format!("┌{mid}┐"), color);
        for r in 1..h - 1 {
            self.text(col, row + r, "│", color);
            self.text(col + w - 1, row + r, "│", color);
        }
        self.text(col, row + h - 1, &format!("└{mid}┘"), color);
    }

    /// Texte pose sur un cadre : efface la bordure sous le texte (fond `bg`), avec une marge d'une cellule.
    pub fn label(&self, col: i32, row: i32, s: &str, color: COLORREF, bg: COLORREF, bold: bool) {
        let n = s.chars().count() as i32;
        self.fill(col - 1, row, n + 2, 1, bg);
        self.run(col, row, s, color, bold);
    }
}

pub fn truncate(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max { return s.to_string(); }
    if max <= 3 { return s.chars().take(max).collect(); }
    let mut o: String = s.chars().take(max - 3).collect();
    o.push_str("...");
    o
}

/// Decoupe un texte en lignes de `width` caracteres max (coupe aux espaces si possible).
pub fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for para in s.split('\n') {
        let para = para.trim_end_matches('\r');
        if para.is_empty() { out.push(String::new()); continue; }
        let chars: Vec<char> = para.chars().collect();
        let indent: usize = chars.iter().take_while(|c| **c == ' ').count().min(width / 2);
        let mut start = 0;
        let mut first = true;
        while start < chars.len() {
            let avail = if first { width } else { width - indent };
            let mut end = (start + avail).min(chars.len());
            if end < chars.len() && chars[end] != ' ' {
                if let Some(sp) = chars[start..end].iter().rposition(|c| *c == ' ') {
                    if sp > avail / 3 { end = start + sp + 1; }
                }
            }
            let piece: String = chars[start..end].iter().collect();
            let line = if first { piece } else { format!("{}{}", " ".repeat(indent), piece.trim_start()) };
            out.push(line.trim_end().to_string());
            start = end;
            first = false;
        }
    }
    out
}

/// WM_PAINT complet en double tampon : fond, puis `draw`.
pub fn paint(hwnd: HWND, f: &Fonts, draw: impl FnOnce(&Canvas)) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut rc: RECT = std::mem::zeroed();
        windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w.max(1), h.max(1));
        let old_bmp = SelectObject(mem, bmp);
        let bg = CreateSolidBrush(theme::BG);
        FillRect(mem, &rc, bg);
        DeleteObject(bg);
        SetBkMode(mem, TRANSPARENT as i32);
        let old_font = SelectObject(mem, f.normal);
        draw(&Canvas { dc: mem, f });
        BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old_font);
        SelectObject(mem, old_bmp);
        DeleteObject(bmp);
        DeleteDC(mem);
        EndPaint(hwnd, &ps);
    }
}

#[cfg(test)]
mod tests {
    use super::{truncate, wrap};
    #[test]
    fn decoupe() {
        assert_eq!(wrap("abc def ghi", 7), vec!["abc def", "ghi"]);
        assert_eq!(wrap("a\n\nb", 10), vec!["a", "", "b"]);
        assert_eq!(wrap("    C:\\un\\chemin\\tres\\long", 12).len(), 3);
        assert_eq!(truncate("abcdefgh", 6), "abc...");
    }
}
