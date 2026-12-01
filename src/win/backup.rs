//! MODE 1 : SAUVEGARDE (pre-migration).

use std::path::{Path, PathBuf};

use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

use super::browsers::{self, Nav};
use super::sys::{self, env};
use super::{file_name, files_with_ext, mail, read_text, walk, write_txt, Ctx};
use mighelper_core::{chromium, firefox, mozlz4, netscape, rdp, text};

/// Prefixe du dossier de sauvegarde (suivi du nom d'utilisateur).
pub const PREFIXE_DOSSIER: &str = "DOMIDEP-";

/// Dossier de sauvegarde : Bureau\<prefixe><utilisateur> (ou profil si le Bureau est dans OneDrive).
pub fn dossier_sauvegarde() -> (PathBuf, bool) {
    let desktop = sys::known_folder(&sys::FOLDERID_Desktop).unwrap_or_else(|| PathBuf::from(env("USERPROFILE")).join("Desktop"));
    let onedrive = desktop.to_string_lossy().to_lowercase().contains("onedrive");
    let parent = if onedrive { PathBuf::from(env("USERPROFILE")) } else { desktop };
    (parent.join(format!("{PREFIXE_DOSSIER}{}", env("USERNAME"))), onedrive)
}

fn safe(s: &str) -> String { s.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect() }

pub fn run(ctx: &mut Ctx) {
    let date = sys::today();
    let (root, onedrive) = dossier_sauvegarde();
    if let Err(e) = std::fs::create_dir_all(&root) {
        ctx.err(&format!("creation du dossier {} -> {e}", root.display()));
        ctx.done(None);
        return;
    }
    ctx.log_file = Some(root.join(format!("_rapport_{date}.txt")));
    ctx.log(&format!("=== MIGHELPER SAUVEGARDE - session '{}' - {} ===", env("USERNAME"), sys::now()));
    ctx.log(&format!("Dossier : {}", root.display()));
    if onedrive { ctx.log("Bureau OneDrive detecte : sauvegarde placee dans le profil, hors OneDrive."); }
    // Poste / session / profil / date : a la restauration, retrouve la sauvegarde AutoBackup (PST).
    let origine = mighelper_core::pst::Origine {
        poste: env("COMPUTERNAME"),
        session: env("USERNAME"),
        profil: PathBuf::from(env("USERPROFILE")).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        date: date.clone(),
    };
    let _ = std::fs::create_dir_all(root.join("_restauration"));
    let _ = write_txt(&root.join("_restauration").join("origine.txt"), &origine.ecrire());
    ctx.log(&format!("Poste   : {} (profil {})", origine.poste, origine.profil));

    let fav_dir = root.join("Favoris");
    let pwd_dir = root.join("MotsDePasse");
    let _ = std::fs::create_dir_all(&fav_dir);
    let _ = std::fs::create_dir_all(&pwd_dir);
    let installes = browsers::installed();
    ctx.log(&format!("Navigateurs detectes : {}", if installes.is_empty() { "aucun".into() } else { installes.iter().map(|n| n.nom).collect::<Vec<_>>().join(", ") }));

    // 1. Mots de passe (export assiste)
    ctx.step("1/9 Export des mots de passe (CSV)");
    if installes.is_empty() {
        ctx.log("INFO    : aucun navigateur detecte");
    } else {
        ctx.log(&format!("Enregistrez chaque export .csv dans : {}", pwd_dir.display()));
        sys::open_folder(&pwd_dir);
        for n in &installes {
            if n.exe.is_none() { ctx.log(&format!("INFO    : {} installe mais executable introuvable.", n.nom)); continue; }
            ctx.log(&format!(">> {} : ouverture de la page des mots de passe", n.nom));
            browsers::open_passwords(n);
            let geste = if n.chromium { "Parametres / '...' de la page > Exporter les mots de passe" } else { "Menu '...' > Exporter les identifiants" };
            sys::info(&format!("Mots de passe - {}", n.nom), &format!(
                "{} vient de s'ouvrir.\n\nPage des mots de passe (a coller dans la barre d'adresse si besoin) :\n    {}\n\n-> {}\n-> Enregistrez le fichier .csv dans :\n    {}\n\nCliquez OK quand c'est fait (ou s'il n'y a rien a exporter).",
                n.nom, n.url, geste, pwd_dir.display()));
        }
        let csv = files_with_ext(&pwd_dir, "csv");
        if csv.is_empty() { ctx.log("INFO    : aucun CSV de mots de passe"); }
        else { ctx.ok(&format!("{} CSV de mots de passe : {}", csv.len(), csv.iter().map(|p| file_name(p)).collect::<Vec<_>>().join(", "))); }
    }

    // 2. Fermeture des navigateurs + 3. Favoris
    ctx.step("2/9 Favoris des navigateurs");
    browsers::close_all(ctx, "pour recuperer les favoris");
    exporter_favoris(ctx, &fav_dir, &date);

    // 4. Identifiants Windows
    ctx.step("3/9 Gestionnaire d'identification");
    let cred_dir = root.join("Identifiants");
    let _ = std::fs::create_dir_all(&cred_dir);
    let (_, liste) = sys::run("cmdkey.exe", &["/list"]);
    let _ = write_txt(&cred_dir.join(format!("cmdkey_liste_{date}.txt")), &liste);
    ctx.log(&format!("Inventaire identifiants : Identifiants\\cmdkey_liste_{date}.txt"));
    ctx.log(&format!("Enregistrez le .crd dans : {}", cred_dir.display()));
    sys::spawn(Path::new("control.exe"), &["/name", "Microsoft.CredentialManager"]);
    sys::info("Identifiants Windows", &format!(
        "Le Gestionnaire d'identification vient de s'ouvrir.\n\n-> 'Informations d'identification Windows' > 'Sauvegarder les informations d'identification'\n-> Enregistrez le fichier .crd dans :\n    {}\n   (mot de passe : celui fourni par le service informatique)\n\nCliquez OK quand c'est fait (ou s'il n'y en a pas).",
        cred_dir.display()));
    let crds = files_with_ext(&cred_dir, "crd");
    if crds.is_empty() { ctx.log("INFO    : aucun fichier .crd"); } else { ctx.ok(&format!("{} sauvegarde(s) .crd", crds.len())); }

    // 5. Lecteurs reseau
    ctx.step("4/9 Lecteurs reseau");
    lecteurs(ctx, &root, &date);

    // 6. Imprimantes
    ctx.step("5/9 Imprimantes");
    imprimantes(ctx, &root, &date);

    // 7. Messagerie
    ctx.step("6/9 Messagerie");
    let m = mail::detecter();
    let mut ml = vec![
        "=== Messagerie - tous les clients lourds du poste ===".to_string(),
        format!("Client mail par defaut (info) : {}", if m.prog_id.is_empty() { "non defini" } else { &m.prog_id }),
        String::new(),
        format!("Clients detectes : {}", if m.clients.is_empty() { "aucun".into() } else { m.clients.join(", ") }),
        String::new(),
        "ADRESSES DES COMPTES (fiables : lues dans la configuration des comptes) :".into(),
    ];
    if m.comptes.is_empty() { ml.push("  (aucune)".into()); }
    for a in &m.comptes { ml.push(format!("  - {:<40} [{}]", a.adresse, a.sources.join(", "))); }
    ml.push(String::new());
    ml.push("AUTRES ADRESSES TROUVEES (a verifier : fichiers de configuration, peuvent etre des correspondants) :".into());
    if m.autres.is_empty() { ml.push("  (aucune)".into()); }
    for a in m.autres.iter().take(mail::MAX_AUTRES) {
        let dom = if mail::meme_domaine(&m, a) { "  * meme domaine qu'un compte" } else { "" };
        ml.push(format!("  - {:<40} [{} ; vue {} fois]{dom}", a.adresse, a.sources.join(", "), a.vues));
    }
    if m.autres.len() > mail::MAX_AUTRES { ml.push(format!("  ... et {} autre(s), moins probables, non listees.", m.autres.len() - mail::MAX_AUTRES)); }
    ml.extend(["".into(), "Note : sont ecartes les noms de fichiers (logo@2x.png), identifiants techniques de messages,".into(),
               "adresses de serveurs Microsoft et adresses de service (no-reply, notifications...).".into(),
               "Les webmails SaaS (Gmail, Outlook.com...) via navigateur ne sont pas listes.".into()]);
    let _ = write_txt(&root.join(format!("Messagerie_{date}.txt")), &ml.join("\n"));
    for a in &m.comptes { ctx.ok(&format!("Messagerie : {} ({})", a.adresse, a.sources.join(", "))); }
    ctx.log(&format!("Messagerie : {} client(s), {} adresse(s) de compte, {} autre(s) a verifier -> Messagerie_{date}.txt",
        m.clients.len(), m.comptes.len(), m.autres.len().min(mail::MAX_AUTRES)));

    // 8. RDP
    ctx.step("7/9 Fichiers RDP");
    fichiers_rdp(ctx, &root, &date);

    // La sauvegarde MigHelper est complete AVANT AutoBackup (qui copie le Bureau, donc ce dossier).
    ctx.log("");
    ctx.log(&format!("=== Sauvegarde MigHelper terminee : {} erreur(s) ===", ctx.erreurs));
    ctx.log("ATTENTION : ce dossier contient des donnees sensibles. A supprimer une fois la migration validee.");

    // 9. Sauvegarde complete du poste (AutoBackup7Pro) + verification
    ctx.step("8/9 Sauvegarde complete (AutoBackup7Pro)");
    super::autobackup::etape(ctx, &root, &date);

    ctx.step("9/9 Fin");
    ctx.log(&format!("=== Termine : {} erreur(s) ===", ctx.erreurs));
    sys::open_folder(&root);
    ctx.done(Some(root));
}

/// Exporte les favoris de tous les navigateurs installes en HTML dans `fav_dir`.
pub fn exporter_favoris(ctx: &mut Ctx, fav_dir: &Path, date: &str) {
    let installes = browsers::installed();
    for n in installes.iter().filter(|n| n.chromium) { favoris_chromium(ctx, n, fav_dir, date); }
    for n in installes.iter().filter(|n| !n.chromium) { favoris_firefox(ctx, n, fav_dir, date); }
}

fn favoris_chromium(ctx: &mut Ctx, n: &Nav, fav_dir: &Path, date: &str) {
    let mut sources: Vec<(PathBuf, String)> = Vec::new();
    for e in std::fs::read_dir(&n.user_data).into_iter().flatten().flatten() {
        let bm = e.path().join("Bookmarks");
        if bm.is_file() { sources.push((bm, e.file_name().to_string_lossy().to_string())); }
    }
    if n.profile_sub.is_empty() {
        let bm = n.user_data.join("Bookmarks");
        if bm.is_file() { sources.push((bm, "root".into())); }
    }
    for (bm, prof) in sources {
        let lib = format!("Favoris {}/{} (HTML)", n.nom, prof);
        let out = fav_dir.join(format!("{}_{}_favoris_{date}.html", n.nom, safe(&prof)));
        match read_text(&bm).ok_or_else(|| "lecture impossible".to_string()).and_then(|s| chromium::parse_bookmarks(&s)) {
            Ok(tree) => match std::fs::write(&out, netscape::to_html(&tree)) {
                Ok(_) => ctx.ok(&format!("{lib} - {} favori(s)", firefox::count_urls(&tree))),
                Err(e) => ctx.err(&format!("{lib} -> {e}")),
            },
            Err(e) => ctx.err(&format!("{lib} -> {e}")),
        }
    }
}

fn places_rows(db: &Path) -> Result<Vec<firefox::Row>, String> {
    // Copie temporaire (la base peut etre verrouillee), avec son journal WAL eventuel.
    let tmp = std::env::temp_dir().join(format!("mighelper_places_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let copy = tmp.join("places.sqlite");
    std::fs::copy(db, &copy).map_err(|e| e.to_string())?;
    let wal = db.with_file_name("places.sqlite-wal");
    if wal.is_file() { let _ = std::fs::copy(&wal, tmp.join("places.sqlite-wal")); }
    let res = (|| {
        let c = rusqlite::Connection::open(&copy).map_err(|e| e.to_string())?;
        let mut st = c.prepare("SELECT b.id,b.parent,b.type,IFNULL(b.title,''),IFNULL(p.url,''),IFNULL(b.guid,'') FROM moz_bookmarks b LEFT JOIN moz_places p ON b.fk=p.id ORDER BY b.parent,b.position")
            .map_err(|e| e.to_string())?;
        let rows = st.query_map([], |r| Ok(firefox::Row { id: r.get(0)?, parent: r.get(1)?, kind: r.get(2)?, title: r.get(3)?, url: r.get(4)?, guid: r.get(5)? }))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string());
        rows
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    res
}

fn favoris_firefox(ctx: &mut Ctx, n: &Nav, fav_dir: &Path, date: &str) {
    for e in std::fs::read_dir(&n.user_data).into_iter().flatten().flatten() {
        let p = e.path();
        if !p.is_dir() { continue; }
        let name = e.file_name().to_string_lossy().to_string();
        let html = fav_dir.join(format!("Firefox_{}_favoris_{date}.html", safe(&name)));
        let lib = format!("Favoris Firefox/{name} (HTML)");
        let pl = p.join("places.sqlite");
        let mut fait = false;
        if pl.is_file() {
            match places_rows(&pl) {
                Ok(rows) => {
                    let tree = firefox::from_rows(&rows);
                    match std::fs::write(&html, netscape::to_html(&tree)) {
                        Ok(_) => { ctx.ok(&format!("{lib} - {} favoris (places.sqlite)", firefox::count_urls(&tree))); fait = true; }
                        Err(e) => ctx.err(&format!("{lib} -> {e}")),
                    }
                }
                Err(e) => ctx.log(&format!("INFO    : places.sqlite illisible ({e}), tentative sauvegarde...")),
            }
        }
        if !fait {
            let mut bk: Vec<PathBuf> = files_with_ext(&p.join("bookmarkbackups"), "jsonlz4");
            bk.sort_by_key(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok());
            if let Some(last) = bk.last() {
                let r = std::fs::read(last).map_err(|e| e.to_string())
                    .and_then(|b| mozlz4::decompress(&b))
                    .and_then(|j| firefox::from_backup_json(&String::from_utf8_lossy(&j)))
                    .and_then(|t| std::fs::write(&html, netscape::to_html(&t)).map_err(|e| e.to_string()));
                match r {
                    Ok(_) => { ctx.ok(&format!("{lib} (sauvegarde jsonlz4)")); fait = true; }
                    Err(e) => ctx.err(&format!("{lib} -> {e}")),
                }
            }
        }
        if !fait && pl.is_file() {
            let dst = fav_dir.join(format!("Firefox_{}_favoris_secours_{date}.sqlite", safe(&name)));
            match std::fs::copy(&pl, &dst) {
                Ok(_) => ctx.ok(&format!("Secours Firefox/{name} (HTML impossible)")),
                Err(e) => ctx.err(&format!("Secours Firefox/{name} -> {e}")),
            }
        }
    }
}

fn lecteurs(ctx: &mut Ctx, root: &Path, date: &str) {
    let mut rows: Vec<(String, String, String)> = sys::mapped_drives().into_iter().map(|(l, r)| (l, r, "Connecte".into())).collect();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut persist = Vec::new();
    if let Ok(net) = hkcu.open_subkey("Network") {
        for l in net.enum_keys().flatten() {
            let rp: String = net.open_subkey(&l).and_then(|k| k.get_value("RemotePath")).unwrap_or_default();
            persist.push((format!("{}:", l.to_uppercase()), rp));
        }
    }
    for (l, r) in &persist {
        if !rows.iter().any(|x| x.0.eq_ignore_ascii_case(l)) { rows.push((l.clone(), r.clone(), "Persistant".into())); }
    }
    rows.sort();
    let (_, netuse) = sys::run("net.exe", &["use"]);
    let mut txt = String::from("=== Lecteurs reseau ===\n");
    for (l, r, s) in &rows { txt.push_str(&format!("{l:<4} {r:<60} {s}\n")); }
    if rows.is_empty() { txt.push_str("AUCUN lecteur reseau mappe.\n"); }
    txt.push_str("\n=== net use ===\n");
    txt.push_str(&netuse);
    let _ = write_txt(&root.join(format!("LecteursReseau_{date}.txt")), &txt);
    if rows.is_empty() {
        ctx.log("Lecteurs reseau : AUCUN sur ce poste.");
    } else {
        let csv = text::csv_write(&["LocalPath", "RemotePath", "Status"], &rows.iter().map(|(l, r, s)| vec![l.clone(), r.clone(), s.clone()]).collect::<Vec<_>>());
        let _ = write_txt(&root.join(format!("LecteursReseau_{date}.csv")), &csv);
        for (l, r, _) in &rows { ctx.log(&format!("  {l} -> {r}")); }
        ctx.log(&format!("Lecteurs reseau : {} mappe(s) -> LecteursReseau_{date}.txt / .csv", rows.len()));
    }
}

fn imprimantes(ctx: &mut Ctx, root: &Path, date: &str) {
    let virt = |n: &str| {
        let l = n.to_lowercase();
        l.contains("microsoft print to pdf") || l.contains("microsoft xps") || l.contains("onenote") || l == "fax"
    };
    let defaut = sys::default_printer();
    let imp: Vec<_> = sys::printers().into_iter().filter(|p| !virt(&p.name)).collect();
    let mut txt = format!("=== Imprimantes (par defaut : {defaut}) ===\n");
    if imp.is_empty() { txt.push_str("Aucune imprimante installee (hors imprimantes virtuelles).\n"); }
    // Adresse reseau de chaque imprimante (indispensable pour la recreer apres migration).
    let ports: Vec<Option<super::imprimantes::Port>> = imp.iter()
        .map(|p| if p.connection { None } else { super::imprimantes::adresse(&p.name, &p.port) }).collect();
    for (p, a) in imp.iter().zip(&ports) {
        let adr = a.as_ref().map(|a| format!("{} ({} {})", a.adresse, a.protocole, a.numero)).unwrap_or_else(|| "-".into());
        txt.push_str(&format!("{:<40} | {:<40} | port: {:<25} | adresse: {:<28} | partagee: {} | {}\n", p.name, p.driver, p.port, adr,
            if p.shared { "oui" } else { "non" }, if p.name == defaut { "PAR DEFAUT" } else { "" }));
    }
    let _ = write_txt(&root.join(format!("Imprimantes_{date}.txt")), &txt);
    let rest = root.join("_restauration");
    let _ = std::fs::create_dir_all(&rest);
    let rows: Vec<Vec<String>> = imp.iter().zip(&ports).map(|(p, a)| vec![
        p.name.clone(), if p.connection { "Connection".into() } else { "Local".into() }, p.port.clone(), p.driver.clone(),
        if p.shared { "True".into() } else { "False".into() }, if p.name == defaut { "True".into() } else { "False".into() },
        a.as_ref().map(|a| a.adresse.clone()).unwrap_or_default(), a.as_ref().map(|a| a.numero.to_string()).unwrap_or_default(),
        a.as_ref().map(|a| a.protocole.to_string()).unwrap_or_default(), a.as_ref().map(|a| a.file.clone()).unwrap_or_default(),
    ]).collect();
    let _ = write_txt(&rest.join("imprimantes.csv"), &text::csv_write(
        &["Name", "Type", "PortName", "DriverName", "Shared", "ParDefaut", "Adresse", "PortTCP", "Protocole", "File"], &rows));
    for (p, a) in imp.iter().zip(&ports) {
        ctx.log(&format!("  {} -> {}{}", p.name, p.driver, a.as_ref().map(|a| format!("  [{}]", a.adresse)).unwrap_or_default()));
    }
    ctx.log(&format!("Imprimantes : {} (par defaut : {defaut}) -> Imprimantes_{date}.txt", imp.len()));
}

fn fichiers_rdp(ctx: &mut Ctx, root: &Path, date: &str) {
    let mut lieux: Vec<PathBuf> = [&sys::FOLDERID_Desktop, &sys::FOLDERID_PublicDesktop, &sys::FOLDERID_Documents, &sys::FOLDERID_PublicDocuments]
        .iter().filter_map(|id| sys::known_folder(id)).collect();
    let up = PathBuf::from(env("USERPROFILE"));
    lieux.push(up.join("Desktop"));
    lieux.push(up.join("Documents"));
    for od in ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"] {
        let v = env(od);
        if !v.is_empty() { for s in ["Desktop", "Bureau", "Documents"] { lieux.push(PathBuf::from(&v).join(s)); } }
    }
    if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders") {
        if let Ok(d) = k.get_value::<String, _>("Desktop") { lieux.push(PathBuf::from(d)); }
    }
    let mut uniq: Vec<PathBuf> = Vec::new();
    for l in lieux { if !uniq.iter().any(|u| super::same_path(u, &l)) { uniq.push(l); } }

    let mut src: Vec<PathBuf> = Vec::new();
    for d in &uniq {
        if d.is_dir() {
            let mut t = Vec::new();
            walk(d, 6, &mut t, &|p: &Path| p.extension().map(|e| e.eq_ignore_ascii_case("rdp")).unwrap_or(false));
            ctx.log(&format!("RDP : {:<3} dans {}", t.len(), d.display()));
            src.extend(t);
        }
    }
    let root_s = root.to_string_lossy().to_lowercase();
    src.retain(|p| !p.to_string_lossy().to_lowercase().starts_with(&root_s));
    src.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    src.dedup_by_key(|p| p.to_string_lossy().to_lowercase());
    // Default.rdp (fichier cache de la Connexion Bureau a distance) : pas une connexion de
    // l'utilisateur, mais il contient le "Computer" / "User name" affiches par mstsc.
    let (defauts, src): (Vec<PathBuf>, Vec<PathBuf>) = src.into_iter().partition(|p| file_name(p).eq_ignore_ascii_case("default.rdp"));
    let mstsc = resume_mstsc(&defauts);
    if src.is_empty() && mstsc.is_empty() { ctx.log("RDP : aucun fichier .rdp trouve (Bureau / Documents)."); return; }

    let rdp_dir = root.join("RDP");
    let _ = std::fs::create_dir_all(&rdp_dir);
    let mut res = vec![format!("=== Fichiers RDP sauvegardes - {} ===", sys::now()), String::new()];
    if src.is_empty() { res.push("(aucun fichier .rdp)".into()); res.push(String::new()); }
    for f in &src {
        let nom = file_name(f);
        let mut dst = rdp_dir.join(&nom);
        let mut i = 2;
        while dst.exists() {
            let stem = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            dst = rdp_dir.join(format!("{stem} ({i}).rdp"));
            i += 1;
        }
        match std::fs::copy(f, &dst) {
            Ok(_) => ctx.ok(&format!("RDP : {nom}")),
            Err(e) => ctx.err(&format!("RDP : {nom} -> {e}")),
        }
        res.push(format!("--- {nom}   ({}) ---", f.display()));
        if let Some(c) = read_text(f) {
            for (k, v) in rdp::resume(&c) { res.push(format!("  {k:<24}: {v}")); }
            // Sans "username" dans le fichier, mstsc affiche l'utilisateur memorise pour ce serveur.
            if rdp::utilisateur(&c).is_none() {
                match rdp::ordinateur(&c).and_then(|o| indice_utilisateur(&o)) {
                    Some(u) => res.push(format!("  {:<24}: {u}   (memorise par Windows)", "User name (utilisateur)")),
                    None => res.push(format!("  {:<24}: (non renseigne)", "User name (utilisateur)")),
                }
            }
            if rdp::ordinateur(&c).is_none() { res.push(format!("  {:<24}: (non renseigne)", "Computer (ordinateur)")); }
        }
        res.push(String::new());
    }
    if !mstsc.is_empty() {
        res.push("=== Connexion Bureau a distance (mstsc) : valeurs memorisees ===".into());
        res.push(String::new());
        res.extend(mstsc.iter().cloned());
    }
    let _ = write_txt(&rdp_dir.join(format!("_rdp_resume_{date}.txt")), &res.join("\n"));
    for l in &mstsc { ctx.log(&format!("RDP (mstsc) {}", l.trim())); }
    ctx.log(&format!("RDP : {} fichier(s) -> dossier RDP (originaux copies + _rdp_resume_{date}.txt)", src.len()));
}

const CLE_MSTSC: &str = "Software\\Microsoft\\Terminal Server Client";

/// Utilisateur memorise par mstsc pour un serveur (HKCU\...\Terminal Server Client\Servers\<serveur>\UsernameHint).
fn indice_utilisateur(ordinateur: &str) -> Option<String> {
    let servers = RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!("{CLE_MSTSC}\\Servers")).ok()?;
    for nom in [ordinateur.trim(), rdp::hote(ordinateur)] {
        if let Ok(k) = servers.open_subkey(nom) {
            if let Ok(u) = k.get_value::<String, _>("UsernameHint") { if !u.trim().is_empty() { return Some(u.trim().to_string()); } }
        }
    }
    None
}

/// "Computer" / "User name" affiches a l'ouverture de la Connexion Bureau a distance
/// (Default.rdp) et historique des serveurs (MRU + utilisateur memorise).
fn resume_mstsc(defauts: &[PathBuf]) -> Vec<String> {
    let mut out = Vec::new();
    let mut fichiers: Vec<PathBuf> = defauts.to_vec();
    if let Some(d) = sys::known_folder(&sys::FOLDERID_Documents) { fichiers.push(d.join("Default.rdp")); }
    fichiers.push(PathBuf::from(env("USERPROFILE")).join("Documents").join("Default.rdp"));
    let mut vus: Vec<PathBuf> = Vec::new();
    for f in fichiers {
        if vus.iter().any(|v| super::same_path(v, &f)) { continue; }
        vus.push(f.clone());
        let Some(c) = read_text(&f) else { continue };
        let ordi = rdp::ordinateur(&c);
        let user = rdp::utilisateur(&c).or_else(|| ordi.as_deref().and_then(indice_utilisateur));
        if ordi.is_none() && user.is_none() { continue; }
        out.push(format!("--- Fenetre 'Connexion Bureau a distance'   ({}) ---", f.display()));
        out.push(format!("  {:<24}: {}", "Computer (ordinateur)", ordi.as_deref().unwrap_or("(vide)")));
        out.push(format!("  {:<24}: {}", "User name (utilisateur)", user.as_deref().unwrap_or("(vide)")));
        out.push(String::new());
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut historique: Vec<String> = Vec::new();
    if let Ok(k) = hkcu.open_subkey(format!("{CLE_MSTSC}\\Default")) {
        for i in 0..10 {
            if let Ok(s) = k.get_value::<String, _>(format!("MRU{i}")) {
                if !s.trim().is_empty() && !historique.iter().any(|h| h.eq_ignore_ascii_case(s.trim())) { historique.push(s.trim().to_string()); }
            }
        }
    }
    if let Ok(k) = hkcu.open_subkey(format!("{CLE_MSTSC}\\Servers")) {
        for s in k.enum_keys().flatten() {
            if !historique.iter().any(|h| h.eq_ignore_ascii_case(&s)) { historique.push(s); }
        }
    }
    if !historique.is_empty() {
        out.push("--- Historique des ordinateurs (liste deroulante 'Computer') ---".into());
        for h in &historique {
            match indice_utilisateur(h) {
                Some(u) => out.push(format!("  {h:<32} User name : {u}")),
                None => out.push(format!("  {h}")),
            }
        }
        out.push(String::new());
    }
    out
}
