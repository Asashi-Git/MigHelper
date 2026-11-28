//! MigHelper (DOMIDEP) - application de migration de poste.
//! Interface Win32 native (aucun GPU/OpenGL requis : fonctionne sur VM et en RDP).
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win;

#[cfg(not(windows))]
fn main() {
    eprintln!("MigHelper est une application Windows. Le coeur metier se teste avec `cargo test`.");
}

#[cfg(windows)]
fn main() {
    use win::sys;

    // Aucune erreur silencieuse : toute panique est affichee dans une boite de dialogue.
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("Erreur inattendue :\n\n{info}\n\nMerci de transmettre ce message au service informatique.");
        sys::warn("MigHelper - erreur", &msg);
    }));

    if sys::is_admin()
        && !sys::ask("MigHelper", "L'application est lancee en mode ELEVE (administrateur).\n\nElle doit tourner dans la session de l'utilisateur, SANS 'Executer en tant qu'administrateur', sinon les favoris, lecteurs reseau et identifiants ne seront pas ceux de l'utilisateur.\n\nContinuer quand meme ?")
    {
        return;
    }

    if let Err(e) = gui::run() {
        sys::warn("MigHelper - erreur", &format!("Impossible de demarrer l'interface :\n{e}"));
    }
}

#[cfg(windows)]
mod gui {
    use native_windows_gui as nwg;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};

    use crate::win::{backup, restore, sys, Ctx, Msg};

    #[derive(Default)]
    struct Ui {
        window: nwg::Window,
        titre: nwg::Label,
        sous_titre: nwg::Label,
        btn_save: nwg::Button,
        btn_restore: nwg::Button,
        etape: nwg::Label,
        journal: nwg::TextBox,
        btn_dossier: nwg::Button,
        btn_quitter: nwg::Button,
        notice: nwg::Notice,
        font_titre: nwg::Font,
        font_btn: nwg::Font,
        font_mono: nwg::Font,
    }

    struct Etat {
        en_cours: bool,
        dossier: Option<PathBuf>,
    }

    pub fn run() -> Result<(), nwg::NwgError> {
        nwg::init()?;
        let _ = nwg::Font::set_global_family("Segoe UI");
        let mut ui = Ui::default();

        nwg::Font::builder().family("Segoe UI").size(26).weight(700).build(&mut ui.font_titre)?;
        nwg::Font::builder().family("Segoe UI").size(18).weight(600).build(&mut ui.font_btn)?;
        nwg::Font::builder().family("Consolas").size(15).build(&mut ui.font_mono)?;

        nwg::Window::builder()
            .size((900, 640))
            .position((200, 120))
            .title(&format!("MigHelper - Migration de poste (DOMIDEP v{})", env!("CARGO_PKG_VERSION")))
            .flags(nwg::WindowFlags::WINDOW | nwg::WindowFlags::MINIMIZE_BOX | nwg::WindowFlags::VISIBLE)
            .build(&mut ui.window)?;

        nwg::Label::builder().parent(&ui.window).position((20, 12)).size((860, 34)).font(Some(&ui.font_titre))
            .text("MigHelper - Migration de poste").build(&mut ui.titre)?;
        nwg::Label::builder().parent(&ui.window).position((20, 48)).size((860, 22))
            .text(&format!("Session : {}   -   a lancer dans la session de l'utilisateur concerne, sans elevation.", sys::env("USERNAME")))
            .build(&mut ui.sous_titre)?;

        nwg::Button::builder().parent(&ui.window).position((20, 80)).size((425, 64)).font(Some(&ui.font_btn))
            .text("1.  SAUVEGARDER cette session  -  pre-migration").build(&mut ui.btn_save)?;
        nwg::Button::builder().parent(&ui.window).position((455, 80)).size((425, 64)).font(Some(&ui.font_btn))
            .text("2.  RESTAURER une sauvegarde  -  post-migration").build(&mut ui.btn_restore)?;

        nwg::Label::builder().parent(&ui.window).position((20, 154)).size((860, 22))
            .text("Choisissez une action. Les etapes manuelles s'afficheront dans des fenetres de dialogue.")
            .build(&mut ui.etape)?;

        nwg::TextBox::builder().parent(&ui.window).position((20, 180)).size((860, 390)).font(Some(&ui.font_mono))
            .readonly(true)
            .flags(nwg::TextBoxFlags::VISIBLE | nwg::TextBoxFlags::VSCROLL | nwg::TextBoxFlags::AUTOVSCROLL)
            .build(&mut ui.journal)?;

        nwg::Button::builder().parent(&ui.window).position((20, 582)).size((220, 36)).enabled(false)
            .text("Ouvrir le dossier").build(&mut ui.btn_dossier)?;
        nwg::Button::builder().parent(&ui.window).position((760, 582)).size((120, 36))
            .text("Quitter").build(&mut ui.btn_quitter)?;

        nwg::Notice::builder().parent(&ui.window).build(&mut ui.notice)?;

        // Les dialogues (MessageBox) des etapes manuelles sont rattaches a la fenetre principale.
        if let Some(h) = ui.window.handle.hwnd() { sys::set_owner(h as isize); }

        let ui = Rc::new(ui);
        let etat = Rc::new(RefCell::new(Etat { en_cours: false, dossier: None }));
        let file: Arc<Mutex<VecDeque<Msg>>> = Arc::new(Mutex::new(VecDeque::new()));

        let (ui2, etat2, file2) = (ui.clone(), etat.clone(), file.clone());
        let handler = nwg::full_bind_event_handler(&ui.window.handle, move |evt, data, handle| {
            let ui = &ui2;
            match evt {
                nwg::Event::OnButtonClick if handle == ui.btn_save.handle => {
                    demarrer(ui, &etat2, &file2, Mode::Sauvegarde);
                }
                nwg::Event::OnButtonClick if handle == ui.btn_restore.handle => {
                    if let Some(root) = choisir_sauvegarde(ui) { demarrer(ui, &etat2, &file2, Mode::Restauration(root)); }
                }
                nwg::Event::OnButtonClick if handle == ui.btn_dossier.handle => {
                    if let Some(d) = &etat2.borrow().dossier { sys::open_folder(d); }
                }
                nwg::Event::OnButtonClick if handle == ui.btn_quitter.handle => {
                    if quitter_ok(&etat2) { nwg::stop_thread_dispatch(); }
                }
                nwg::Event::OnNotice => {
                    let msgs: Vec<Msg> = file2.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
                    let mut buf = String::new();
                    for m in msgs {
                        match m {
                            Msg::Log(l) => { buf.push_str(&l); buf.push_str("\r\n"); }
                            Msg::Step(s) => ui.etape.set_text(&format!("Etape en cours : {s}")),
                            Msg::Done { dossier, erreurs } => {
                                let mut e = etat2.borrow_mut();
                                e.en_cours = false;
                                e.dossier = dossier;
                                ui.btn_save.set_enabled(true);
                                ui.btn_restore.set_enabled(true);
                                ui.btn_dossier.set_enabled(e.dossier.is_some());
                                ui.etape.set_text(&format!("Termine : {erreurs} erreur(s). Le rapport est enregistre dans le dossier de sauvegarde."));
                            }
                        }
                    }
                    if !buf.is_empty() { ui.journal.append(&buf); ui.journal.scroll_lastline(); }
                }
                nwg::Event::OnWindowClose => {
                    if let nwg::EventData::OnWindowClose(d) = data {
                        if quitter_ok(&etat2) { nwg::stop_thread_dispatch(); } else { d.close(false); }
                    }
                }
                _ => {}
            }
        });

        nwg::dispatch_thread_events();
        nwg::unbind_event_handler(&handler);
        Ok(())
    }

    enum Mode { Sauvegarde, Restauration(PathBuf) }

    fn quitter_ok(etat: &Rc<RefCell<Etat>>) -> bool {
        !etat.borrow().en_cours || sys::ask("MigHelper", "Une operation est en cours. Quitter quand meme ?")
    }

    fn choisir_sauvegarde(ui: &Ui) -> Option<PathBuf> {
        let c = restore::candidats();
        if c.len() == 1 && sys::ask("Restauration", &format!("Sauvegarde trouvee :\n\n    {}\n\nRestaurer cette sauvegarde ?", c[0].display())) {
            return Some(c[0].clone());
        }
        if c.len() > 1 {
            for p in &c {
                if sys::ask("Restauration", &format!("Plusieurs sauvegardes trouvees ({}).\n\nRestaurer celle-ci ?\n\n    {}", c.len(), p.display())) {
                    return Some(p.clone());
                }
            }
        }
        // Aucune (ou aucune retenue) : selection manuelle du dossier
        let mut dlg = nwg::FileDialog::default();
        nwg::FileDialog::builder().title("Choisissez le dossier de sauvegarde DOMIDEP-...").action(nwg::FileDialogAction::OpenDirectory)
            .build(&mut dlg).ok()?;
        if dlg.run(Some(&ui.window)) {
            dlg.get_selected_item().ok().map(PathBuf::from).filter(|p| p.is_dir())
        } else {
            None
        }
    }

    fn demarrer(ui: &Ui, etat: &Rc<RefCell<Etat>>, file: &Arc<Mutex<VecDeque<Msg>>>, mode: Mode) {
        {
            let mut e = etat.borrow_mut();
            if e.en_cours { return; }
            e.en_cours = true;
        }
        ui.btn_save.set_enabled(false);
        ui.btn_restore.set_enabled(false);
        ui.btn_dossier.set_enabled(false);
        ui.journal.clear();
        let sender = ui.notice.sender();
        let q = file.clone();
        let sink = Box::new(move |m: Msg| {
            if let Ok(mut f) = q.lock() { f.push_back(m); }
            sender.notice();
        });
        std::thread::spawn(move || {
            let mut ctx = Ctx::new(sink);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match mode {
                Mode::Sauvegarde => backup::run(&mut ctx),
                Mode::Restauration(root) => restore::run(&mut ctx, root),
            }));
            if r.is_err() {
                ctx.erreurs += 1;
                ctx.log("ERREUR  : arret inattendu de l'operation (voir le message d'erreur).");
                ctx.done(None);
            }
        });
    }
}
