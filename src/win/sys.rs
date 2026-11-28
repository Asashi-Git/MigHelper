//! Appels systeme Windows (Win32) : dossiers connus, processus, imprimantes, lecteurs reseau,
//! boites de dialogue, lancement de programmes.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE, SYSTEMTIME};
use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP};
use windows_sys::Win32::Graphics::Printing::{
    EnumPrintersW, GetDefaultPrinterW, PRINTER_ATTRIBUTE_SHARED, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_INFO_2W,
};
use windows_sys::Win32::NetworkManagement::WNet::WNetGetConnectionW;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, SHGetKnownFolderPath, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, SW_SHOWNORMAL,
};

pub use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_PublicDesktop, FOLDERID_PublicDocuments};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}
unsafe fn from_wide_ptr(p: *const u16) -> String {
    if p.is_null() { return String::new(); }
    let mut n = 0;
    while *p.add(n) != 0 { n += 1; }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

pub fn env(name: &str) -> String { std::env::var(name).unwrap_or_default() }

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let mut p = null_mut();
        let hr = SHGetKnownFolderPath(id, 0, null_mut(), &mut p);
        let r = if hr >= 0 { Some(PathBuf::from(from_wide_ptr(p))) } else { None };
        if !p.is_null() { CoTaskMemFree(p as *const _); }
        r.filter(|s| !s.as_os_str().is_empty())
    }
}

pub fn is_admin() -> bool { unsafe { IsUserAnAdmin() != 0 } }

pub fn today() -> String {
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}
pub fn now() -> String {
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("{:02}/{:02}/{:04} {:02}:{:02}:{:02}", t.wDay, t.wMonth, t.wYear, t.wHour, t.wMinute, t.wSecond)
}

// ------------------------------- Dialogues -------------------------------
/// Fenetre proprietaire des boites de dialogue (HWND de la fenetre principale).
static OWNER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
pub fn set_owner(hwnd: isize) { OWNER.store(hwnd, std::sync::atomic::Ordering::Relaxed); }

fn msgbox(text: &str, title: &str, style: u32) -> i32 {
    let owner = OWNER.load(std::sync::atomic::Ordering::Relaxed) as *mut core::ffi::c_void;
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide(title).as_ptr(), style | MB_TOPMOST | MB_SETFOREGROUND) }
}
pub fn info(title: &str, text: &str) { msgbox(text, title, MB_OK | MB_ICONINFORMATION); }
pub fn warn(title: &str, text: &str) { msgbox(text, title, MB_OK | MB_ICONWARNING); }
pub fn ask(title: &str, text: &str) -> bool { msgbox(text, title, MB_YESNO | MB_ICONQUESTION) == IDYES }

// ------------------------------- Lancement -------------------------------
/// ShellExecute "open" (URL, protocole, dossier, programme). Renvoie true si lance.
pub fn shell_open(target: &str, args: Option<&str>) -> bool {
    let a = args.map(wide);
    let r = unsafe {
        ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(target).as_ptr(), a.as_ref().map_or(null(), |v| v.as_ptr()), null(), SW_SHOWNORMAL)
    };
    (r as isize) > 32
}
pub fn open_folder(p: &Path) { let _ = Command::new("explorer.exe").arg(p).spawn(); }
pub fn spawn(exe: &Path, args: &[&str]) -> bool { Command::new(exe).args(args).spawn().is_ok() }

fn oem_to_string(b: &[u8]) -> String {
    if b.is_empty() { return String::new(); }
    unsafe {
        let n = MultiByteToWideChar(CP_OEMCP, 0, b.as_ptr(), b.len() as i32, null_mut(), 0);
        if n <= 0 { return String::from_utf8_lossy(b).into_owned(); }
        let mut w = vec![0u16; n as usize];
        MultiByteToWideChar(CP_OEMCP, 0, b.as_ptr(), b.len() as i32, w.as_mut_ptr(), n);
        String::from_utf16_lossy(&w)
    }
}
/// Execute une commande console sans fenetre ; renvoie (code retour, sortie stdout+stderr).
pub fn run(exe: &str, args: &[&str]) -> (i32, String) {
    match Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW).output() {
        Ok(o) => {
            let mut s = oem_to_string(&o.stdout);
            s.push_str(&oem_to_string(&o.stderr));
            (o.status.code().unwrap_or(-1), s)
        }
        Err(e) => (-1, e.to_string()),
    }
}

// ------------------------------- Processus -------------------------------
/// Liste (pid, nom sans .exe en minuscules) des processus.
pub fn processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() { return out; }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase();
            out.push((e.th32ProcessID, name.trim_end_matches(".exe").to_string()));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}
pub fn running(names: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = processes().into_iter().map(|(_, n)| n).filter(|n| names.contains(&n.as_str())).collect();
    v.sort();
    v.dedup();
    v
}
pub fn kill(names: &[&str]) {
    for (pid, n) in processes() {
        if names.contains(&n.as_str()) {
            unsafe {
                let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
                if !h.is_null() { TerminateProcess(h, 1); CloseHandle(h); }
            }
        }
    }
}
/// Ferme un navigateur a fond (multi-processus) ; true si plus aucune instance.
pub fn kill_hard(name: &str) -> bool {
    for _ in 0..6 {
        if running(&[name]).is_empty() { return true; }
        kill(&[name]);
        std::thread::sleep(std::time::Duration::from_millis(700));
    }
    running(&[name]).is_empty()
}

// ------------------------------- Imprimantes -------------------------------
pub struct Printer { pub name: String, pub driver: String, pub port: String, pub shared: bool, pub connection: bool }

pub fn printers() -> Vec<Printer> {
    let mut out = Vec::new();
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    unsafe {
        let (mut need, mut count) = (0u32, 0u32);
        EnumPrintersW(flags, null(), 2, null_mut(), 0, &mut need, &mut count);
        if need == 0 { return out; }
        let mut buf = vec![0u64; (need as usize + 7) / 8];
        if EnumPrintersW(flags, null(), 2, buf.as_mut_ptr() as *mut u8, need, &mut need, &mut count) == 0 { return out; }
        let arr = std::slice::from_raw_parts(buf.as_ptr() as *const PRINTER_INFO_2W, count as usize);
        for p in arr {
            let name = from_wide_ptr(p.pPrinterName);
            out.push(Printer {
                connection: name.starts_with("\\\\"),
                name,
                driver: from_wide_ptr(p.pDriverName),
                port: from_wide_ptr(p.pPortName),
                shared: p.Attributes & PRINTER_ATTRIBUTE_SHARED != 0,
            });
        }
    }
    out
}
pub fn default_printer() -> String {
    unsafe {
        let mut n = 0u32;
        GetDefaultPrinterW(null_mut(), &mut n);
        if n == 0 { return String::new(); }
        let mut b = vec![0u16; n as usize];
        if GetDefaultPrinterW(b.as_mut_ptr(), &mut n) == 0 { return String::new(); }
        from_wide_ptr(b.as_ptr())
    }
}

// ------------------------------- Lecteurs reseau -------------------------------
/// Lecteurs actuellement connectes (lettre "X:", chemin distant).
pub fn mapped_drives() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for l in b'A'..=b'Z' {
        let local = format!("{}:", l as char);
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let r = unsafe { WNetGetConnectionW(wide(&local).as_ptr(), buf.as_mut_ptr(), &mut len) };
        if r == 0 {
            let remote = unsafe { from_wide_ptr(buf.as_ptr()) };
            if !remote.is_empty() { out.push((local, remote)); }
        }
    }
    out
}
