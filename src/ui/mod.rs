//! Interface "ASCII" en mode sombre, dessinee entierement par l'application (GDI) :
//! aucun controle Windows standard, aucun GPU requis (VM, RDP).

pub mod app;
pub mod dialog;
pub mod grid;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

/// Couleurs (COLORREF = 0x00BBGGRR).
pub mod theme {
    use windows_sys::Win32::Foundation::COLORREF;
    const fn rgb(r: u8, g: u8, b: u8) -> COLORREF { (r as u32) | ((g as u32) << 8) | ((b as u32) << 16) }
    pub const BG: COLORREF = rgb(0x0C, 0x0C, 0x0E);
    pub const PANEL: COLORREF = rgb(0x17, 0x17, 0x1C);
    pub const LINE: COLORREF = rgb(0x3A, 0x3A, 0x44);
    pub const FG: COLORREF = rgb(0xD4, 0xD4, 0xD8);
    pub const BRIGHT: COLORREF = rgb(0xF4, 0xF4, 0xF5);
    pub const DIM: COLORREF = rgb(0x71, 0x71, 0x7A);
    pub const FAINT: COLORREF = rgb(0x3F, 0x3F, 0x46);
    pub const ACCENT: COLORREF = rgb(0x7A, 0xA2, 0xF7);
    pub const GREEN: COLORREF = rgb(0x9E, 0xCE, 0x6A);
    pub const RED: COLORREF = rgb(0xF7, 0x76, 0x8E);
    pub const AMBER: COLORREF = rgb(0xE0, 0xAF, 0x68);
}

/// "MigHelper" en police FIGlet "Fender".
pub const BANNER: [&str; 7] = [
    r"'||\   /||`             '||  ||`        '||`",
    r" ||\\.//||   ''          ||  ||          ||",
    r" ||     ||   ||  .|''|,  ||''||  .|''|,  ||  '||''|, .|''|, '||''|",
    r" ||     ||   ||  ||  ||  ||  ||  ||..||  ||   ||  || ||..||  ||",
    r".||     ||. .||. `|..|| .||  ||. `|...  .||.  ||..|' `|...  .||.",
    r"                     ||                       ||",
    r"                  `..|'                      .||",
];

pub fn hinstance() -> HINSTANCE { unsafe { GetModuleHandleW(std::ptr::null()) } }

/// Icone de l'application (ressource 1, voir mighelper.rc), a la taille demandee
/// (`petite` = barre de titre, sinon barre des taches / Alt+Tab). Repli : icone Windows par defaut.
pub fn icone(petite: bool) -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let (cx, cy) = if petite { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) }
                       else { (GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON)) };
        let h = LoadImageW(hinstance(), 1usize as windows_sys::core::PCWSTR, IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR);
        if h.is_null() { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) } else { h as HICON }
    }
}

/// Barre de titre sombre (Windows 10 2004+ / 11) et coins arrondis (Windows 11).
pub fn dark_frame(hwnd: HWND, round: bool) {
    unsafe {
        let on: i32 = 1;
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &on as *const i32 as *const _, 4);
        if round {
            let pref: i32 = DWMWCP_ROUND;
            DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &pref as *const i32 as *const _, 4);
        }
    }
}

/// Couleur de la barre de titre (Windows 11 ; ignore ailleurs).
pub fn caption_color(hwnd: HWND, color: windows_sys::Win32::Foundation::COLORREF) {
    unsafe {
        DwmSetWindowAttribute(hwnd, windows_sys::Win32::Graphics::Dwm::DWMWA_CAPTION_COLOR as u32, &color as *const u32 as *const _, 4);
    }
}

/// Coordonnees souris d'un LPARAM.
pub fn mouse_xy(lparam: isize) -> (i32, i32) {
    ((lparam & 0xFFFF) as u16 as i16 as i32, ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32)
}
