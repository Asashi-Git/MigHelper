//! MODE 2 : RESTAURATION (post-migration).

use std::path::{Path, PathBuf};

use super::browsers;
use super::sys::{self, env};
use super::{file_name, files_with_ext, read_text, Ctx};
use mighelper_core::{model::Node, netscape, rdp, text};

/// Portail d'entreprise ouvert quand des .rdp existent (app Intune par defaut).
const PORTAIL: &str = "companyportal:";
/// Seul navigateur installe apres migration : cible des mots de passe et des favoris.
const NAVIGATEUR_CIBLE: &str = "Edge";

/// Dossiers de sauvegarde candidats (Bureau, profil, Telechargements, dossier de l'exe).
pub fn candidats() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(d) = sys::known_folder(&sys::FOLDERID_Desktop) { dirs.push(d); }
    dirs.push(PathBuf::from(env("USERPROFILE")));
    dirs.push(sys::known_folder(&sys::FOLDERID_Downloads).unwrap_or_else(|| PathBuf::from(env("USERPROFILE")).join("Downloads")));
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) { dirs.push(exe_dir); }
    let mut out: Vec<PathBuf> = Vec::new();
    for d in dirs {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && e.file_name().to_string_lossy().to_uppercase().starts_with(super::backup::PREFIXE_DOSSIER) && !out.iter().any(|o| super::same_path(o, &p)) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

pub fn run(ctx: &mut Ctx, root: PathBuf) {
    let date = sys::today();
    ctx.log_file = Some(root.join(format!("_restauration_rapport_{date}.txt")));
    let fav_dir = root.join("Favoris");
    let pwd_dir = root.join("MotsDePasse");
    let cred_dir = root.join("Identifiants");
    // Apres migration, seul Edge est installe : mots de passe et favoris ne sont restaures que dans Edge
    // (les favoris de TOUS les anciens navigateurs y sont fusionnes).
    let installes: Vec<browsers::Nav> = browsers::installed().into_iter().filter(|n| n.nom == NAVIGATEUR_CIBLE).collect();
    ctx.log(&format!("=== MIGHELPER RESTAURATION - session '{}' - {} ===", env("USERNAME"), sys::now()));
    ctx.log(&format!("Source  : {}", root.display()));
    if installes.is_empty() {
        ctx.log(&format!("ATTENTION: {NAVIGATEUR_CIBLE} introuvable : mots de passe et favoris a importer a la main (fichiers de la sauvegarde)."));
    } else {
        ctx.log(&format!("Cible   : {NAVIGATEUR_CIBLE} (seul navigateur restaure)"));
    }

    // R0. Apparence : theme Glow + ecran de verrouillage sombre
    ctx.step("1/7 Theme Glow et ecran de verrouillage");
    super::apparence::appliquer(ctx);

    // R1. Mots de passe
    ctx.step("2/7 Import des mots de passe");
    let csv = files_with_ext(&pwd_dir, "csv");
    if csv.is_empty() {
        ctx.log("INFO    : aucun CSV de mots de passe a importer");
    } else {
        let liste = csv.iter().map(|p| format!("    {}", p.display())).collect::<Vec<_>>().join("\n");
        ctx.log(&format!("Fichiers CSV a importer dans {NAVIGATEUR_CIBLE} : {}", csv.iter().map(|p| file_name(p)).collect::<Vec<_>>().join(", ")));
        for n in installes.iter().filter(|n| n.exe.is_some()) {
            ctx.log(&format!(">> {} : ouverture de la page des mots de passe", n.nom));
            browsers::open_passwords(n);
            let geste = if n.chromium { "Parametres / '...' > Importer" } else { "Menu '...' > Importer depuis un fichier" };
            sys::info(&format!("Mots de passe - {}", n.nom), &format!(
                "{} vient de s'ouvrir.\n\nPage des mots de passe (a coller si besoin) :\n    {}\n\n-> {}, et importez CHACUN de ces fichiers :\n{}\n\nCliquez OK quand tous les CSV sont importes (ou pour ignorer).",
                n.nom, n.url, geste, liste));
        }
    }

    // R2. Identifiants
    ctx.step("3/7 Identifiants Windows");
    let crd = files_with_ext(&cred_dir, "crd");
    if let Some(f) = crd.first() {
        ctx.log(&format!("Fichier a restaurer : {}", f.display()));
        sys::spawn(Path::new("control.exe"), &["/name", "Microsoft.CredentialManager"]);
        sys::info("Identifiants Windows", &format!(
            "Le Gestionnaire d'identification vient de s'ouvrir.\n\n-> 'Informations d'identification Windows' > 'Restaurer les informations d'identification'\n-> Fichier a choisir :\n    {}\n   (mot de passe : celui du service informatique)\n\nCliquez OK quand c'est fait (ou pour ignorer).",
            f.display()));
    } else {
        ctx.log("INFO    : aucun fichier .crd a restaurer");
    }

    // R3. Lecteurs reseau (apres les identifiants)
    ctx.step("4/7 Lecteurs reseau");
    let net_csv = std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path())
        .find(|p| { let n = file_name(p).to_lowercase(); n.starts_with("lecteursreseau_") && n.ends_with(".csv") });
    match net_csv.and_then(|p| read_text(&p)) {
        Some(s) => {
            let (mut ok, mut ko) = (0, 0);
            for r in text::csv_records(&s) {
                let l = r.get("LocalPath").cloned().unwrap_or_default();
                let rp = r.get("RemotePath").cloned().unwrap_or_default();
                if l.is_empty() || rp.is_empty() { continue; }
                let (code, out) = sys::run("net.exe", &["use", &l, &rp, "/persistent:yes"]);
                if code == 0 { ok += 1; ctx.ok(&format!("lecteur {l} -> {rp}")); }
                else {
                    ko += 1;
                    ctx.log(&format!("A VERIFIER: lecteur {l} -> {rp} non monte (IP du NAS changee ? identifiants ?)"));
                    let detail = out.lines().map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
                    if !detail.is_empty() { ctx.log(&format!("            {detail}")); }
                }
            }
            ctx.log(&format!("Lecteurs reseau : {ok} monte(s), {ko} a verifier manuellement."));
        }
        None => ctx.log("INFO    : pas de lecteurs reseau a restaurer"),
    }

    // R4. Imprimantes (liste seulement)
    ctx.step("5/7 Imprimantes a reinstaller");
    match read_text(&root.join("_restauration").join("imprimantes.csv")) {
        Some(s) => {
            let imps = text::csv_records(&s);
            if imps.is_empty() { ctx.log("INFO    : aucune imprimante a signaler"); }
            for ip in &imps {
                let g = |k: &str| ip.get(k).cloned().unwrap_or_default();
                let modele = if g("DriverName").is_empty() { "(modele inconnu)".into() } else { g("DriverName") };
                let port = if g("PortName").is_empty() { String::new() } else { format!("  [port: {}]", g("PortName")) };
                let def = if g("ParDefaut").eq_ignore_ascii_case("true") { "  (par defaut)" } else { "" };
                ctx.log(&format!("  - {}  ->  {modele}{port}{def}", g("Name")));
            }
            if !imps.is_empty() { ctx.log(&format!("Total : {} imprimante(s) a reinstaller manuellement.", imps.len())); }
        }
        None => ctx.log("INFO    : pas de donnees imprimantes dans la sauvegarde"),
    }

    // R5. RDP / poste de direction -> Sophos Connect SSO (portail d'entreprise)
    ctx.step("6/7 Connexions RDP et Sophos Connect SSO");
    sophos(ctx, &root);

    // R6. Favoris : fusion de TOUS les navigateurs -> dans CHAQUE navigateur (derniere etape a dessein)
    ctx.step("7/7 Favoris");
    favoris(ctx, &fav_dir, &root, &date, &installes);

    ctx.log("");
    ctx.log(&format!("=== Termine : {} erreur(s) ===", ctx.erreurs));
    ctx.log("RAPPELS :");
    ctx.log("  - Messagerie : NON restauree (a faire via Purview).");
    ctx.log("  - Imprimantes : a reinstaller manuellement via les drivers (liste ci-dessus).");
    ctx.log("  - Verifiez favoris et mots de passe dans chaque navigateur apres un redemarrage.");
    sys::open_folder(&root);
    ctx.done(Some(root));
}

/// Noms de la session : nom court, UPN (whoami /upn) et nom de la session sauvegardee.
fn noms_session(root: &Path) -> Vec<String> {
    let mut v = vec![env("USERNAME")];
    let (code, upn) = sys::run("whoami.exe", &["/upn"]);
    if code == 0 && upn.contains('@') { v.push(upn.trim().to_string()); }
    let dossier = file_name(root);
    let pre = super::backup::PREFIXE_DOSSIER;
    if dossier.to_uppercase().starts_with(pre) { if let Some(n) = dossier.get(pre.len()..) { v.push(n.to_string()); } }
    v.retain(|n| !n.trim().is_empty());
    v
}

/// Sophos Connect SSO : toujours sur un poste de direction (portable) ; sinon seulement
/// si l'utilisateur avait des .rdp et que le serveur interne ne repond pas au ping.
fn sophos(ctx: &mut Ctx, root: &Path) {
    let rdp = files_with_ext(&root.join("RDP"), "rdp");
    let ip = sys::ip_txt(sys::SERVEUR_INTERNE);
    let direction = noms_session(root).into_iter().find(|n| rdp::session_direction(n));
    if rdp.is_empty() { ctx.log("INFO    : aucun fichier RDP dans la sauvegarde"); }
    else {
        ctx.log(&format!("RDP     : {} fichier(s) (Computer / User name dans RDP\\_rdp_resume_*.txt)", rdp.len()));
        for f in &rdp {
            if let Some(c) = read_text(f) {
                ctx.log(&format!("  - {}  ->  {}  ({})", file_name(f),
                    rdp::ordinateur(&c).unwrap_or_else(|| "?".into()), rdp::utilisateur(&c).unwrap_or_else(|| "utilisateur non renseigne".into())));
            }
        }
    }
    let joignable = if rdp.is_empty() && direction.is_none() { None } else { Some(sys::ping(sys::SERVEUR_INTERNE, 4, 1000)) };
    match joignable {
        Some(true) => ctx.ok(&format!("{ip} repond au ping (reseau interne)")),
        Some(false) => ctx.log(&format!("ATTENTION: {ip} ne repond pas au ping (hors reseau interne)")),
        None => {}
    }
    if !rdp::sophos_requis(!rdp.is_empty(), joignable.unwrap_or(true), direction.is_some()) {
        if !rdp.is_empty() { ctx.log(&format!("INFO    : {ip} joignable : Sophos Connect SSO inutile.")); }
        return;
    }
    let raison = match &direction {
        Some(n) => format!("Session de direction ({n}) : poste portable,\nSophos Connect SSO est TOUJOURS necessaire."),
        None => format!("Ce poste avait des connexions RDP et le serveur {ip}\nne repond pas : Sophos Connect SSO est necessaire."),
    };
    ctx.log(&format!("A FAIRE : installer 'Sophos Connect SSO' depuis le portail d'entreprise ({}).", raison.replace('\n', " ")));
    if !sys::shell_open(PORTAIL, None) { ctx.log(&format!("INFO    : portail non ouvert automatiquement ({PORTAIL}), a ouvrir manuellement.")); }
    sys::warn("Sophos Connect SSO", &format!(
        "{raison}\n\n» Telechargez et installez 'Sophos Connect SSO' depuis le portail d'entreprise\n  (qui vient de s'ouvrir). L'application n'installe rien elle-meme.\n\nCliquez OK une fois Sophos Connect SSO installe (ou pour ignorer)."));
}

fn favoris(ctx: &mut Ctx, fav_dir: &Path, root: &Path, date: &str, installes: &[browsers::Nav]) {
    if !fav_dir.is_dir() { ctx.log("INFO    : pas de dossier Favoris dans la sauvegarde"); return; }
    let htmls: Vec<PathBuf> = files_with_ext(fav_dir, "html").into_iter()
        .filter(|p| { let n = file_name(p).to_lowercase(); n.contains("favoris") && !n.contains("fusionnes") }).collect();
    if htmls.is_empty() { ctx.log("INFO    : aucun favori a restaurer"); return; }

    // Regroupement par navigateur d'origine (prefixe avant le premier '_')
    let mut groupes: Vec<(String, Vec<Node>)> = Vec::new();
    for h in &htmls {
        let nom = file_name(h);
        let g = nom.split('_').next().unwrap_or("").to_string();
        let nodes = match read_text(h) { Some(s) => netscape::parse_html(&s), None => { ctx.err(&format!("lecture {nom}")); continue; } };
        match groupes.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&g)) {
            Some((_, v)) => v.extend(nodes),
            None => groupes.push((g, nodes)),
        }
    }
    let merged: Vec<Node> = groupes.into_iter().filter(|(_, v)| !v.is_empty())
        .map(|(g, v)| Node::Folder { name: format!("Favoris {g}"), children: v }).collect();
    if merged.is_empty() { ctx.log("INFO    : favoris vides"); return; }

    let rest = root.join("_restauration");
    let _ = std::fs::create_dir_all(&rest);
    let merged_html = rest.join(format!("favoris_fusionnes_{date}.html"));
    if let Err(e) = std::fs::write(&merged_html, netscape::to_html(&merged)) { ctx.err(&format!("ecriture {} -> {e}", merged_html.display())); }

    if installes.is_empty() {
        ctx.log(&format!("A VERIFIER: {NAVIGATEUR_CIBLE} introuvable : importez a la main le fichier {}", merged_html.display()));
        return;
    }
    browsers::close_all(ctx, "pour ecrire les favoris (derniere etape)");
    ctx.log(&format!("Favoris fusionnes ({} source(s)) -> ecriture dans {NAVIGATEUR_CIBLE}", merged.len()));
    for n in installes.iter().filter(|n| n.chromium) { browsers::write_chromium_bookmarks(ctx, n, &merged); }
    ctx.log(&format!("ATTENTION: l'application ne rouvre PAS {NAVIGATEUR_CIBLE} apres cette ecriture ;"));
    ctx.log("           au prochain lancement par l'utilisateur, les favoris seront charges proprement.");
    ctx.log(&format!("ATTENTION: si {NAVIGATEUR_CIBLE} est connecte a un compte avec SYNCHRO, la synchro peut"));
    ctx.log("           ecraser les favoris locaux -> import manuel du fichier fusionne.");
    ctx.log(&format!("INFO    : secours - fichier a importer a la main si besoin : {}", merged_html.display()));
}
