//! Apparence post-migration : theme Windows 11 "Glow" et ecran de verrouillage sombre.
//! Tout se fait dans la session de l'utilisateur (HKCU), sans droits administrateur.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

use super::sys::{self, env};
use super::Ctx;

/// Theme "Glow" de Windows 11 (nom affiche "Glow", fond ThemeA, mode sombre).
const THEME_GLOW: &str = "Resources\\Themes\\themeA.theme";
/// Images sombres pour l'ecran de verrouillage, par ordre de preference.
const IMAGES_SOMBRES: [&str; 2] = ["Web\\Wallpaper\\Windows\\img19.jpg", "Web\\Wallpaper\\ThemeA\\img20.jpg"];

fn windir() -> PathBuf {
    let w = env("SystemRoot");
    PathBuf::from(if w.is_empty() { "C:\\Windows".to_string() } else { w })
}

fn theme_courant() -> String {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Software\\Microsoft\\Windows\\CurrentVersion\\Themes", KEY_READ)
        .and_then(|k| k.get_value::<String, _>("CurrentTheme"))
        .unwrap_or_default()
}

fn est_glow(courant: &str) -> bool { courant.to_lowercase().ends_with("\\themea.theme") }

pub fn appliquer(ctx: &mut Ctx) {
    theme_glow(ctx);
    ecran_verrouillage(ctx);
}

/// Ouvre le fichier .theme (Windows l'applique via Parametres), attend l'application, ferme Parametres.
fn theme_glow(ctx: &mut Ctx) {
    let theme = windir().join(THEME_GLOW);
    if est_glow(&theme_courant()) { ctx.ok("Theme : 'Glow' deja applique"); return; }
    if !theme.is_file() {
        ctx.log(&format!("A VERIFIER: theme 'Glow' introuvable ({}) : Parametres > Personnalisation > Themes.", theme.display()));
        return;
    }
    let deja_ouvert = !sys::running(&["systemsettings"]).is_empty();
    if !sys::shell_open(&theme.to_string_lossy(), None) {
        ctx.log("A VERIFIER: theme 'Glow' non applique : Parametres > Personnalisation > Themes > Glow.");
        return;
    }
    let debut = Instant::now();
    while !est_glow(&theme_courant()) && debut.elapsed() < Duration::from_secs(20) { std::thread::sleep(Duration::from_millis(500)); }
    // laisser Windows finir (fond d'ecran, couleurs), puis refermer la fenetre Parametres ouverte pour l'occasion
    std::thread::sleep(Duration::from_secs(2));
    if !deja_ouvert { sys::kill(&["systemsettings"]); }
    if est_glow(&theme_courant()) { ctx.ok("Theme : 'Glow' applique (mode sombre)"); }
    else { ctx.log("A VERIFIER: theme 'Glow' pas confirme : Parametres > Personnalisation > Themes > Glow."); }
}

/// Script PowerShell (Windows PowerShell 5.1, API WinRT LockScreen) ; sans guillemets doubles.
const SCRIPT_VERROUILLAGE: &str = r#"$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$m=[System.WindowsRuntimeSystemExtensions].GetMethods()
$op=($m | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
$ac=($m | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' })[0]
[Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime] | Out-Null
[Windows.System.UserProfile.LockScreen,Windows.System.UserProfile,ContentType=WindowsRuntime] | Out-Null
$t=$op.MakeGenericMethod([Windows.Storage.StorageFile]).Invoke($null,@([Windows.Storage.StorageFile]::GetFileFromPathAsync('__IMAGE__')))
$t.Wait(-1) | Out-Null
$a=$ac.Invoke($null,@([Windows.System.UserProfile.LockScreen]::SetImageFileAsync($t.Result)))
$a.Wait(-1) | Out-Null
'MIGHELPER-OK'"#;

/// Ecran de verrouillage : image fixe sombre (au lieu de "Windows a la une" / image claire).
fn ecran_verrouillage(ctx: &mut Ctx) {
    let Some(image) = IMAGES_SOMBRES.iter().map(|i| windir().join(i)).find(|p| p.is_file()) else {
        ctx.log("A VERIFIER: aucune image sombre trouvee pour l'ecran de verrouillage.");
        return;
    };
    // "Windows a la une" (Spotlight) remplacerait l'image : on le desactive pour cette session.
    if let Ok((k, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_flags("Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager", KEY_SET_VALUE) {
        let _ = k.set_value("RotatingLockScreenEnabled", &0u32);
        let _ = k.set_value("RotatingLockScreenOverlayEnabled", &0u32);
    }
    let script = SCRIPT_VERROUILLAGE.replace("__IMAGE__", &image.to_string_lossy().replace('\'', "''")).replace('\n', "; ");
    let ps = windir().join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let ps = if ps.is_file() { ps.to_string_lossy().to_string() } else { "powershell.exe".to_string() };
    let (code, out) = sys::run(&ps, &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script]);
    if code == 0 && out.contains("MIGHELPER-OK") {
        ctx.ok(&format!("Ecran de verrouillage : image sombre ({})", image.display()));
    } else {
        let detail = out.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string();
        ctx.log("A VERIFIER: ecran de verrouillage non modifie : Parametres > Personnalisation > Ecran de verrouillage > Image.");
        if !detail.is_empty() { ctx.log(&format!("            {detail}")); }
    }
}
