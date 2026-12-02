//! Imprimantes : adresse des ports (sauvegarde) et reinstallation automatique (post-migration).
//!
//! Les drivers sont integres a l'exe (dossier drivers/imprimantes du depot, voir build.rs) avec le
//! catalogue "modele -> driver". A la restauration :
//! - imprimantes partagees par un serveur (\\serveur\imprimante) : reconnectees dans la session ;
//! - imprimantes IP dont le modele est au catalogue : installees par MigHelper relance avec les
//!   droits administrateur (compte .\localadmin, saisi par le technicien dans l'invite Windows) ;
//! - le reste est liste "a installer a la main".
//! L'imprimante par defaut est remise ensuite dans la session de l'utilisateur.

use std::path::{Path, PathBuf};
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, WAIT_OBJECT_0};
use windows_sys::Win32::Graphics::Printing::{AddPrinterConnectionW, SetDefaultPrinterW};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE};
use winreg::RegKey;

use super::sys::{self, env, wide};
use super::{read_text, Ctx};
use crate::ui::dialog::{self, Kind};
use mighelper_core::imprimantes::{self as imp, ps};
use mighelper_core::{pack, text};

/// Drivers integres a la compilation (drivers/imprimantes -> paquet compresse).
static PACK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/drivers.pack"));
/// Catalogue "motif ; driver ; .inf".
const CATALOGUE: &str = include_str!("../../drivers/imprimantes/catalogue.txt");
/// Compte administrateur des postes apres migration.
pub const COMPTE_ADMIN: &str = "localadmin";
/// Argument de l'exe relance en administrateur.
pub const ARG_INSTALLER: &str = "--installer-imprimantes";

const ENTETE_PLAN: [&str; 7] = ["Nom", "Driver", "Inf", "Adresse", "PortTCP", "Protocole", "File"];

// ------------------------------- Sauvegarde : adresse des ports -------------------------------

pub struct Port { pub adresse: String, pub numero: u32, pub protocole: &'static str, pub file: String }

/// Adresse reseau d'une imprimante : port TCP/IP standard, peripherique WSD, ou IP dans le nom du port.
pub fn adresse(nom: &str, port: &str) -> Option<Port> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let tcp = format!("SYSTEM\\CurrentControlSet\\Control\\Print\\Monitors\\Standard TCP/IP Port\\Ports\\{port}");
    if let Ok(k) = hklm.open_subkey(&tcp) {
        let s = |n: &str| k.get_value::<String, _>(n).unwrap_or_default().trim().to_string();
        let adr = if !s("HostName").is_empty() { s("HostName") } else { s("IPAddress") };
        if !adr.is_empty() {
            let lpr = k.get_value::<u32, _>("Protocol").unwrap_or(1) == 2;
            return Some(Port {
                adresse: adr,
                numero: k.get_value::<u32, _>("PortNumber").unwrap_or(if lpr { 515 } else { 9100 }),
                protocole: if lpr { "LPR" } else { "RAW" },
                file: s("Queue"),
            });
        }
    }
    if port.to_uppercase().starts_with("WSD") {
        // Peripheriques WSD : l'adresse est dans LocationInformation (http://IP:port/...).
        if let Ok(k) = hklm.open_subkey("SYSTEM\\CurrentControlSet\\Enum\\SWD\\DAFWSDProvider") {
            let mut candidats = Vec::new();
            for sub in k.enum_keys().flatten() {
                let Ok(d) = k.open_subkey(&sub) else { continue };
                let fname: String = d.get_value("FriendlyName").unwrap_or_default();
                let loc: String = d.get_value("LocationInformation").unwrap_or_default();
                if let Some(h) = imp::hote_url(&loc) { candidats.push((fname, h)); }
            }
            let n = nom.to_lowercase();
            let choix = candidats.iter().find(|(f, _)| !f.is_empty() && (n.contains(&f.to_lowercase()) || f.to_lowercase().contains(&n)))
                .or(if candidats.len() == 1 { candidats.first() } else { None });
            if let Some((_, h)) = choix { return Some(Port { adresse: h.clone(), numero: 9100, protocole: "RAW", file: String::new() }); }
        }
    }
    imp::ip_du_port(port).map(|a| Port { adresse: a, numero: 9100, protocole: "RAW", file: String::new() })
}

// ------------------------------- Restauration (session utilisateur) -------------------------------

fn dossier_travail() -> PathBuf {
    let pd = env("ProgramData");
    PathBuf::from(if pd.is_empty() { "C:\\ProgramData".to_string() } else { pd }).join("MigHelper").join("imprimantes")
}

fn noms_installes() -> Vec<String> { sys::printers().into_iter().map(|p| p.name).collect() }

/// Reinstalle les imprimantes de l'ancien poste (etape R4 de la restauration).
pub fn restaurer(ctx: &mut Ctx, root: &Path) {
    let Some(s) = read_text(&root.join("_restauration").join("imprimantes.csv")) else {
        ctx.log("INFO    : pas de donnees imprimantes dans la sauvegarde");
        return;
    };
    let recs = text::csv_records(&s);
    let cat = imp::lire_catalogue(CATALOGUE);
    let paquet = pack::lire(PACK).unwrap_or_default();
    let a_paquet = |inf: &str| paquet.iter().any(|e| e.chemin.eq_ignore_ascii_case(inf));
    let installees = noms_installes();
    let deja = |n: &str| installees.iter().any(|i| i.eq_ignore_ascii_case(n));
    let mut defaut = String::new();
    let mut plan: Vec<Vec<String>> = Vec::new();
    let mut manuel: Vec<String> = Vec::new();

    for r in &recs {
        let g = |k: &str| r.get(k).cloned().unwrap_or_default();
        let (nom, driver, port) = (g("Name"), g("DriverName"), g("PortName"));
        if nom.is_empty() || imp::virtuelle(&nom, &driver, &port) { continue; }
        if g("ParDefaut").eq_ignore_ascii_case("true") { defaut = nom.clone(); }
        if deja(&nom) { ctx.ok(&format!("imprimante deja presente : {nom}")); continue; }
        if nom.starts_with("\\\\") || g("Type").eq_ignore_ascii_case("connection") {
            let ok = unsafe { AddPrinterConnectionW(wide(&nom).as_ptr()) } != 0;
            if ok { ctx.ok(&format!("imprimante reconnectee : {nom}")); }
            else { manuel.push(format!("{nom}  ->  reconnexion au serveur impossible ({})", std::io::Error::last_os_error())); }
            continue;
        }
        let Some(e) = imp::trouver(&cat, &driver, &nom) else {
            manuel.push(format!("{nom}  ->  modele non reconnu (driver : {})", if driver.is_empty() { "?" } else { &driver }));
            continue;
        };
        if !a_paquet(&e.inf) { manuel.push(format!("{nom}  ->  driver '{}' absent de l'application ({})", e.driver, e.inf)); continue; }
        let adr = if !g("Adresse").is_empty() { Some(g("Adresse")) } else { imp::ip_du_port(&port) };
        let Some(adr) = adr else { manuel.push(format!("{nom}  ->  adresse IP inconnue (port {port})")); continue; };
        let num = g("PortTCP");
        plan.push(vec![nom, e.driver.clone(), e.inf.clone(), adr, if num.is_empty() { "9100".into() } else { num },
            if g("Protocole").is_empty() { "RAW".into() } else { g("Protocole") }, g("File")]);
    }

    if !plan.is_empty() { installer(ctx, &plan, &mut manuel); }

    // Imprimante par defaut : propre a la session, donc remise ici (pas sous localadmin).
    if !defaut.is_empty() {
        if noms_installes().iter().any(|i| i.eq_ignore_ascii_case(&defaut)) {
            // sinon Windows choisit lui-meme l'imprimante par defaut (la derniere utilisee)
            if let Ok((k, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_flags("Software\\Microsoft\\Windows NT\\CurrentVersion\\Windows", KEY_SET_VALUE) {
                let _ = k.set_value("LegacyDefaultPrinterMode", &1u32);
            }
            if unsafe { SetDefaultPrinterW(wide(&defaut).as_ptr()) } != 0 { ctx.ok(&format!("imprimante par defaut : {defaut}")); }
            else { manuel.push(format!("{defaut}  ->  a definir comme imprimante par defaut")); }
        } else {
            ctx.log(&format!("INFO    : imprimante par defaut de l'ancien poste : {defaut} (pas encore installee : a definir par defaut apres l'installeur si besoin)"));
        }
    }
    for m in &manuel { ctx.log(&format!("A FAIRE : {m}")); }
    let n = recs.iter().filter(|r| !imp::virtuelle(r.get("Name").map(String::as_str).unwrap_or(""), r.get("DriverName").map(String::as_str).unwrap_or(""), r.get("PortName").map(String::as_str).unwrap_or(""))).count();
    if n == 0 { ctx.log("INFO    : aucune imprimante a reinstaller"); }
    else { ctx.log(&format!("Imprimantes : {n} sur l'ancien poste, {} a installer a la main.", manuel.len())); }
}

/// Relance MigHelper en administrateur (localadmin) pour installer les imprimantes du plan.
fn installer(ctx: &mut Ctx, plan: &[Vec<String>], manuel: &mut Vec<String>) {
    let liste = plan.iter().map(|p| if p[2].to_lowercase().ends_with(".exe") { format!("  » {}  (ancienne IP : {}) : installeur du fabricant", p[0], p[3]) } else { format!("  » {}  ({}, {})", p[0], p[1], p[3]) }).collect::<Vec<_>>().join("\n");
    let choix = dialog::choose("Imprimantes", &format!(
        "{} imprimante(s) a installer automatiquement :\n{liste}\n\nL'installation des drivers demande les droits administrateur.\nUne invite Windows va s'ouvrir : saisissez le compte .\\{COMPTE_ADMIN} et son mot de passe.{}",
        plan.len(),
        if plan.iter().any(|p| p[2].to_lowercase().ends_with(".exe")) {
            "\n\nUn seul mot de passe pour toutes les imprimantes. Les installeurs du fabricant\ns'ouvrent ensuite tous en meme temps : deroulez-les (adresse IP a saisir).\nMigHelper continue la restauration pendant ce temps."
        } else { "" }), Kind::Ask, &["Installer", "Passer"], 1);
    if choix != 0 { for p in plan { manuel.push(format!("{}  ->  installation automatique passee", p[0])); } return; }
    executer_plan(ctx, plan, manuel);
}

/// Bouton « Imprimantes » de la fenetre principale : lance les drivers du catalogue integre,
/// au choix (un modele ou tous), avec les droits localadmin, sans sauvegarde ni imprimante a recreer.
pub fn lancer_drivers(ctx: &mut Ctx) {
    let cat = imp::lire_catalogue(CATALOGUE);
    let paquet = pack::lire(PACK).unwrap_or_default();
    // un modele par fichier (un installeur commun a plusieurs motifs n'est propose qu'une fois)
    let mut modeles: Vec<&imp::Entree> = Vec::new();
    for e in &cat {
        if !paquet.iter().any(|p| p.chemin.eq_ignore_ascii_case(&e.inf)) { ctx.log(&format!("ATTENTION: {} : {} absent de l'application", e.driver, e.inf)); continue; }
        if !modeles.iter().any(|m| m.inf.eq_ignore_ascii_case(&e.inf)) { modeles.push(e); }
    }
    if modeles.is_empty() { ctx.log("INFO    : aucun driver d'imprimante integre a l'application"); return; }
    let liste = modeles.iter().map(|m| format!("  » {}  ({})", m.driver, m.inf.rsplit('/').next().unwrap_or(&m.inf))).collect::<Vec<_>>().join("\n");
    let mut boutons: Vec<String> = Vec::new();
    if modeles.len() > 1 { boutons.push("Tous".into()); }
    let affiches = modeles.len().min(4);
    for m in &modeles[..affiches] { boutons.push(m.driver.clone()); }
    boutons.push("Annuler".into());
    let labels: Vec<&str> = boutons.iter().map(String::as_str).collect();
    let choix = dialog::choose("Drivers d'imprimantes", &format!(
        "Drivers integres a MigHelper :\n{liste}\n\nLequel lancer ? Les droits administrateur sont demandes :\nsaisissez le compte .\\{COMPTE_ADMIN} et son mot de passe dans l'invite Windows.\nL'installeur du fabricant s'ouvre ensuite : deroulez-le (adresse IP de l'imprimante a saisir).{}",
        if modeles.len() > affiches { "\n(« Tous » pour les modeles sans bouton)" } else { "" }),
        Kind::Ask, &labels, labels.len() - 1);
    let tous = modeles.len() > 1 && choix == 0;
    let index = if modeles.len() > 1 { choix.wrapping_sub(1) } else { choix };
    let choisis: Vec<&imp::Entree> = if tous { modeles.clone() } else if index < affiches { vec![modeles[index]] } else { ctx.log("INFO    : lancement des drivers annule"); return; };
    let plan: Vec<Vec<String>> = choisis.iter().map(|m| vec![m.driver.clone(), m.driver.clone(), m.inf.clone(), String::new(), String::new(), String::new(), String::new()]).collect();
    let mut manuel = Vec::new();
    executer_plan(ctx, &plan, &mut manuel);
    for m in &manuel { ctx.log(&format!("A FAIRE : {m}")); }
}

/// Ecrit le plan, relance MigHelper en administrateur (localadmin) et reporte son journal.
fn executer_plan(ctx: &mut Ctx, plan: &[Vec<String>], manuel: &mut Vec<String>) {
    let a_la_main = |manuel: &mut Vec<String>, raison: &str| for p in plan { manuel.push(format!("{}  ->  {raison}", p[0])); };
    let dir = dossier_travail();
    let _ = std::fs::create_dir_all(&dir);
    let (fplan, fjournal) = (dir.join("plan.csv"), dir.join("journal.txt"));
    let _ = std::fs::remove_file(&fjournal);
    if let Err(e) = std::fs::write(&fplan, text::csv_write(&ENTETE_PLAN, plan)) {
        ctx.err(&format!("imprimantes : ecriture du plan impossible ({e})"));
        a_la_main(manuel, "installation automatique impossible");
        return;
    }
    ctx.log(&format!("Imprimantes : installation de {} imprimante(s) avec le compte {COMPTE_ADMIN}...", plan.len()));
    let exe = std::env::current_exe().unwrap_or_default();
    let params = format!("{ARG_INSTALLER} \"{}\" --sortie \"{}\"", fplan.display(), fjournal.display());
    match lancer_eleve(&exe, &params, &fjournal) {
        Ok(()) => {}
        Err(e) => {
            ctx.log(&format!("ATTENTION: installation des imprimantes non lancee : {e}"));
            a_la_main(manuel, "installation automatique non lancee");
            let _ = std::fs::remove_file(&fplan);
            return;
        }
    }
    let _ = std::fs::remove_file(&fplan);
    let journal = read_text(&fjournal).unwrap_or_default();
    let _ = std::fs::remove_file(&fjournal);
    let mut faites: Vec<String> = Vec::new();
    for l in journal.lines() {
        let mut c = l.splitn(3, '|');
        let (niveau, nom, msg) = (c.next().unwrap_or(""), c.next().unwrap_or(""), c.next().unwrap_or(""));
        match niveau {
            "OK" => { ctx.ok(&format!("imprimante {nom} : {msg}")); faites.push(nom.to_string()); }
            "ERREUR" => { ctx.err(&format!("imprimante {nom} : {msg}")); manuel.push(format!("{nom}  ->  echec : {msg}")); faites.push(nom.to_string()); }
            _ if !l.trim().is_empty() => ctx.log(&format!("  {}", l.replace('|', " "))),
            _ => {}
        }
    }
    for p in plan {
        if !faites.iter().any(|f| f.eq_ignore_ascii_case(&p[0])) { manuel.push(format!("{}  ->  pas de resultat de l'installation", p[0])); }
    }
}

/// ShellExecute "runas" (invite UAC : identifiants localadmin, saisis UNE fois pour toutes les
/// imprimantes) puis attente du journal (ou de la fin du processus, 15 min max). Le processus
/// administrateur ecrit le journal avant de derouler les installeurs du fabricant : la
/// restauration continue pendant que le technicien les deroule.
fn lancer_eleve(exe: &Path, params: &str, journal: &Path) -> Result<(), String> {
    let (f, p, v) = (wide(&exe.to_string_lossy()), wide(params), wide("runas"));
    unsafe {
        let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOCLOSEPROCESS;
        sei.hwnd = dialog::owner();
        sei.lpVerb = v.as_ptr();
        sei.lpFile = f.as_ptr();
        sei.lpParameters = p.as_ptr();
        sei.nShow = SW_HIDE;
        if ShellExecuteExW(&mut sei) == 0 {
            let e = GetLastError();
            if e == ERROR_CANCELLED { return Err("invite administrateur annulee".into()); }
            return Err(format!("{} (code {e})", std::io::Error::from_raw_os_error(e as i32)));
        }
        if sei.hProcess.is_null() { return Err("processus administrateur introuvable".into()); }
        let debut = std::time::Instant::now();
        let mut fini = false;
        while debut.elapsed() < Duration::from_secs(15 * 60) {
            if WaitForSingleObject(sei.hProcess, 500) == WAIT_OBJECT_0 { fini = true; break; }
            if journal.is_file() { fini = true; break; }
        }
        let mut code = 0u32;
        GetExitCodeProcess(sei.hProcess, &mut code);
        CloseHandle(sei.hProcess);
        if !fini { return Err("installation trop longue (plus de 15 minutes)".into()); }
        Ok(())
    }
}

// ------------------------------- Installation (processus administrateur) -------------------------------

/// Extrait du paquet un installeur .exe (seul) ou tout le dossier d'un .inf. Renvoie le chemin du fichier.
fn extraire(paquet: &[pack::Entree], fichier: &str, dest: &Path) -> Result<PathBuf, String> {
    let exe = fichier.to_lowercase().ends_with(".exe");
    let prefixe = match fichier.rfind('/') { Some(i) => fichier[..=i].to_lowercase(), None => String::new() };
    let garder = |c: &str| if exe { c.eq_ignore_ascii_case(fichier) } else { c.to_lowercase().starts_with(&prefixe) };
    let mut chemin = None;
    for e in paquet.iter().filter(|e| garder(&e.chemin)) {
        let data = miniz_oxide::inflate::decompress_to_vec(e.donnees).map_err(|_| format!("{} : donnees corrompues", e.chemin))?;
        if data.len() as u64 != e.taille { return Err(format!("{} : taille inattendue", e.chemin)); }
        let f = dest.join(e.chemin.replace('/', "\\"));
        if let Some(d) = f.parent() { std::fs::create_dir_all(d).map_err(|x| x.to_string())?; }
        std::fs::write(&f, &data).map_err(|x| format!("{} : {x}", f.display()))?;
        if e.chemin.eq_ignore_ascii_case(fichier) { chemin = Some(f); }
    }
    chemin.ok_or_else(|| format!("{fichier} absent de l'application"))
}

/// Ajoute un driver .inf au magasin de drivers (pnputil).
fn ajouter_inf(f: &Path) -> Result<(), String> {
    let pnputil = PathBuf::from(env("SystemRoot")).join("System32").join("pnputil.exe");
    let (code, out) = sys::run(&pnputil.to_string_lossy(), &["/add-driver", &f.to_string_lossy()]);
    // 259 : deja present ; 3010 : redemarrage conseille
    if code == 0 || code == 259 || code == 3010 { Ok(()) }
    else { Err(format!("pnputil code {code} : {}", out.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or(""))) }
}

/// Lance l'installeur du fabricant (avec les droits de ce processus : localadmin) sans l'attendre.
/// Le technicien le deroule (IP comprise).
fn lancer_installeur(exe: &Path) -> Result<(), String> {
    let nom = exe.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut cmd = std::process::Command::new(exe);
    if let Some(d) = exe.parent() { cmd.current_dir(d); }
    cmd.spawn().map(|_| ()).map_err(|e| format!("lancement de {nom} impossible ({e})"))
}

fn script_imprimante(nom: &str, driver: &str, adr: &str, num: u32, protocole: &str, file: &str) -> String {
    let (port, ajout_port) = if protocole.eq_ignore_ascii_case("LPR") {
        let q = if file.is_empty() { "lp" } else { file };
        let p = format!("LPR_{adr}_{q}");
        (p.clone(), format!("Add-PrinterPort -Name {} -LprHostAddress {} -LprQueueName {}", ps(&p), ps(adr), ps(q)))
    } else {
        let p = if num == 9100 { format!("IP_{adr}") } else { format!("IP_{adr}_{num}") };
        (p.clone(), format!("Add-PrinterPort -Name {} -PrinterHostAddress {} -PortNumber {num}", ps(&p), ps(adr)))
    };
    let (n, d, p) = (ps(nom), ps(driver), ps(&port));
    [
        "$ErrorActionPreference='Stop'".to_string(),
        "try { ".to_string()
            + &format!("if (-not (Get-PrinterDriver -Name {d} -ErrorAction SilentlyContinue)) {{ Add-PrinterDriver -Name {d} }}; ")
            + &format!("if (Get-Printer -Name {n} -ErrorAction SilentlyContinue) {{ 'MIGHELPER-EXISTE' }} else {{ ")
            // deja creee (par l'installeur du fabricant ou avant) sous un autre nom, meme adresse : pas de doublon
            + &format!("$ip = Get-Printer | Where-Object {{ $pp = Get-PrinterPort -Name $_.PortName -ErrorAction SilentlyContinue; $pp -and $pp.PrinterHostAddress -eq {a} }} | Select-Object -First 1; ", a = ps(adr))
            + "if ($ip) { 'MIGHELPER-IP ' + $ip.Name } else { "
            + &format!("if (-not (Get-PrinterPort -Name {p} -ErrorAction SilentlyContinue)) {{ {ajout_port} }}; ")
            + &format!("Add-Printer -Name {n} -DriverName {d} -PortName {p}; 'MIGHELPER-OK' }} }} ")
            + "} catch { 'MIGHELPER-ERREUR ' + $_.Exception.Message }",
    ].join("; ")
}

/// Point d'entree du processus administrateur : `--installer-imprimantes <plan.csv> --sortie <journal.txt>`.
pub fn installer_eleve(plan: &Path, sortie: &Path) {
    let mut journal: Vec<String> = Vec::new();
    let recs = read_text(plan).map(|s| text::csv_records(&s)).unwrap_or_default();
    let paquet = match pack::lire(PACK) { Ok(p) => p, Err(e) => { journal.push(format!("ERREUR|drivers|{e}")); Vec::new() } };
    let dest = dossier_travail().join("drivers");
    let ps_exe = PathBuf::from(env("SystemRoot")).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let g = |r: &std::collections::HashMap<String, String>, k: &str| r.get(k).cloned().unwrap_or_default();

    // 1. Chaque driver une seule fois : .inf ajoute au magasin ; installeurs du fabricant tous
    //    lances en meme temps (un seul mot de passe localadmin pour tous).
    let mut fichiers: Vec<(String, Result<(), String>)> = Vec::new();
    let mut installeur_lance = false;
    for r in &recs {
        let f = g(r, "Inf");
        if fichiers.iter().any(|(x, _)| x.eq_ignore_ascii_case(&f)) { continue; }
        let exe = f.to_lowercase().ends_with(".exe");
        let res = extraire(&paquet, &f, &dest).and_then(|p| if exe { lancer_installeur(&p) } else { ajouter_inf(&p) });
        if exe && res.is_ok() { installeur_lance = true; }
        fichiers.push((f, res));
    }

    // 2. Chaque imprimante : installeur (il fait le reste), ou driver .inf + port IP + imprimante.
    for r in &recs {
        let (nom, f) = (g(r, "Nom"), g(r, "Inf"));
        if let Some((_, Err(e))) = fichiers.iter().find(|(x, _)| x.eq_ignore_ascii_case(&f)) {
            journal.push(format!("ERREUR|{nom}|driver : {e}"));
            continue;
        }
        if f.to_lowercase().ends_with(".exe") {
            let ip = g(r, "Adresse");
            journal.push(format!("OK|{nom}|installeur lance ({f}){}", if ip.is_empty() { String::new() } else { format!(" ; IP de l'ancien poste : {ip}") }));
            continue;
        }
        let driver = g(r, "Driver");
        // lancement manuel (bouton Imprimantes) : driver seulement, pas d'imprimante a creer
        if g(r, "Adresse").is_empty() { journal.push(format!("OK|{nom}|driver ajoute ({driver})")); continue; }
        let script = script_imprimante(&nom, &driver, &g(r, "Adresse"), g(r, "PortTCP").parse().unwrap_or(9100), &g(r, "Protocole"), &g(r, "File"));
        let (_, out) = sys::run(&ps_exe.to_string_lossy(), &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script]);
        let sortie_ps = out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        if out.contains("MIGHELPER-OK") { journal.push(format!("OK|{nom}|installee ({driver}, {})", g(r, "Adresse"))); }
        else if out.contains("MIGHELPER-EXISTE") { journal.push(format!("OK|{nom}|deja presente")); }
        else if let Some(i) = sortie_ps.find("MIGHELPER-IP ") { journal.push(format!("OK|{nom}|deja installee sous le nom « {} » (meme adresse IP)", sortie_ps[i + 13..].trim())); }
        else if let Some(i) = sortie_ps.find("MIGHELPER-ERREUR") { journal.push(format!("ERREUR|{nom}|{}", sortie_ps[i + 16..].trim())); }
        else { journal.push(format!("ERREUR|{nom}|{}", if sortie_ps.is_empty() { "aucune reponse de PowerShell".to_string() } else { sortie_ps })); }
    }
    // Les installeurs lances tournent depuis ce dossier : on le laisse dans ce cas.
    if !installeur_lance { let _ = std::fs::remove_dir_all(&dest); }
    // Journal ecrit d'un coup (fichier temporaire puis renommage) : la restauration reprend.
    let tmp = sortie.with_extension("tmp");
    if std::fs::write(&tmp, journal.join("\n")).is_ok() { let _ = std::fs::rename(&tmp, sortie); }
    std::thread::sleep(Duration::from_millis(100));
}

/// Nombre de drivers integres (affiche dans le journal).
pub fn nb_modeles() -> usize { imp::lire_catalogue(CATALOGUE).len() }
