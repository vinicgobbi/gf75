// SPDX-License-Identifier: GPL-3.0-or-later

//! Janela principal: avisos, menu, ações e a ligação das abas com o teclado.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use adw::subclass::prelude::*;
use gf75_core::{
    Accent, AccentWatcher, Activation, Change, ColorSource, DIRECT_RELEASE_TIME, Error, Features,
    Frame, Revision, States, UpdateError, Updates,
};
use gtk::{gio, glib};

use crate::about_dialog::about_dialog;
use crate::details_dialog::{DetailsDialog, REPORT};
use crate::feedback::{open_link, show_toast, show_urgent_toast};
use crate::i18n::{apply_failure, read_failure, tr, tr_with};
use crate::lighting_page::LightingPage;
use crate::news_dialog::NewsDialog;
use crate::preferences_dialog::PreferencesDialog;
use crate::reaction_page::ReactionPage;
use crate::settings::Preferences;
use crate::shortcuts_dialog::show_shortcuts;
use crate::update::{self, Updater};
use crate::worker::{Status, Worker};

const HELP: &str = "https://github.com/vinicgobbi/gf75";

/// Trocas seguidas da cor do sistema viram uma gravação só.
const SYNC_DELAY: Duration = Duration::from_millis(500);

/// Uma janela recém-aberta ainda não tem a acessibilidade pronta, e um anúncio
/// feito nessa hora se perde.
const ANNOUNCE_DELAY: Duration = Duration::from_millis(500);

/// Posição de "Verificar atualizações" no primeiro grupo do menu, depois dos
/// detalhes do teclado.
const UPDATE_ITEM: i32 = 1;

/// Leva os ajustes ao teclado.
type OnApply = Box<dyn Fn(Change)>;

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/br/dev/vinicgobbi/gf75/window.ui")]
    pub struct Window {
        #[template_child]
        pub toasts: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub stack: TemplateChild<adw::ViewStack>,
        #[template_child]
        pub lighting_page: TemplateChild<LightingPage>,
        #[template_child]
        pub reaction_page: TemplateChild<ReactionPage>,
        #[template_child]
        pub connection_banner: TemplateChild<adw::Banner>,
        #[template_child]
        pub offer_banner: TemplateChild<adw::Banner>,
        #[template_child]
        pub reacting_banner: TemplateChild<adw::Banner>,
        #[template_child]
        pub update_banner: TemplateChild<adw::Banner>,
        #[template_child]
        pub discard_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub apply_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub action_bar: TemplateChild<gtk::ActionBar>,
        #[template_child]
        pub switcher_bar: TemplateChild<adw::ViewSwitcherBar>,
        #[template_child]
        pub menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub app_items: TemplateChild<gio::Menu>,
        #[template_child]
        pub quit_item: TemplateChild<gio::Menu>,
        pub preferences: OnceCell<Preferences>,
        /// Ausente nos testes, que não acessam o teclado.
        pub worker: OnceCell<Worker>,
        pub accent_watcher: OnceCell<AccentWatcher>,
        pub on_apply: RefCell<Option<OnApply>>,
        /// A última escolha só é oferecida na primeira leitura após abrir o app.
        pub offered: Cell<bool>,
        pub updater: OnceCell<Rc<Updater>>,
        /// O usuário pediu a verificação e espera o resultado.
        pub asked: Cell<bool>,
        /// Mensagem de verificação em andamento.
        pub checking: RefCell<Option<adw::Toast>>,
        /// Última situação do teclado, para a janela de detalhes.
        pub status: RefCell<Option<Status>>,
        pub revision: RefCell<Option<Revision>>,
        pub states: Cell<States>,
        /// Última falha desta sessão, para o relato nos detalhes.
        pub failure: RefCell<Option<Error>>,
        /// Janela de detalhes, enquanto estiver aberta.
        pub details: RefCell<Option<DetailsDialog>>,
        /// A cor do sistema mudou ou o cabo foi reconectado, e falta acompanhar.
        pub sync_due: Cell<bool>,
        pub accent_known: Cell<bool>,
        /// Se a última situação tinha uma cor do sistema.
        pub accent_present: Cell<bool>,
        /// A cor do sistema sumiu, e o usuário ainda não foi avisado.
        pub loss_due: Cell<bool>,
        /// Faixas que apareceram ou mudaram, e falta anunciar.
        pub banners_due: RefCell<Vec<adw::Banner>>,
        /// Aviso da perda, enquanto estiver na tela.
        pub loss: RefCell<Option<adw::Toast>>,
        pub sync_timer: RefCell<Option<glib::SourceId>>,
        /// Quando o teclado terá voltado ao próprio efeito, depois da reação.
        pub released_at: Cell<Option<Instant>>,
        #[cfg(test)]
        pub announced: RefCell<Vec<String>>,
        /// No lugar do worker, que os testes não têm.
        #[cfg(test)]
        pub writing: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "Gf75Window";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            LightingPage::ensure_type();
            ReactionPage::ensure_type();
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for Window {}
    impl WidgetImpl for Window {}
    impl WindowImpl for Window {
        /// Com a opção ligada, fechar só esconde a janela, e a sincronização
        /// continua. Desligada, fechar encerra o app, o que pode ser impedido.
        fn close_request(&self) -> glib::Propagation {
            let window = self.obj();
            if window.preferences().background() {
                window.set_visible(false);
                return glib::Propagation::Stop;
            }
            let held = window.hold_quit(glib::clone!(
                #[weak]
                window,
                move || window.destroy()
            ));
            if held {
                glib::Propagation::Stop
            } else {
                self.parent_close_request()
            }
        }
    }
    impl ApplicationWindowImpl for Window {}
    impl AdwApplicationWindowImpl for Window {}

    #[gtk::template_callbacks]
    impl Window {
        #[template_callback]
        fn show_update(&self) {
            self.obj().show_update();
        }

        #[template_callback]
        fn warn_loss(&self) {
            self.obj().warn_loss();
        }

        /// Fica com o que está no teclado, no lugar da última escolha.
        #[template_callback]
        fn keep_current(&self) {
            let window = self.obj();
            window.preferences().forget_choice();
            self.lighting_page.keep_current();
            window.dismiss_offer();
        }
    }
}

glib::wrapper! {
    pub struct Window(ObjectSubclass<imp::Window>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl Window {
    /// A janela sem o teclado: quem a cria liga o worker, em [`build`].
    fn new(preferences: Preferences) -> Self {
        let window: Self = glib::Object::new();
        let imp = window.imp();
        let _ = imp.preferences.set(preferences.clone());
        window.watch_banners();
        imp.reaction_page.set_preferences(preferences.clone());
        let sync = preferences.clone();
        imp.lighting_page
            .connect_sync(preferences.sync(), move |on| sync.set_sync(on));
        imp.lighting_page.connect_apply(glib::clone!(
            #[weak]
            window,
            move |change| window.apply(change)
        ));
        imp.lighting_page.set_known(preferences.last_lighting());
        imp.lighting_page.connect_still(glib::clone!(
            #[weak(rename_to = reaction_page)]
            imp.reaction_page,
            move |lighting| reaction_page.set_still(lighting)
        ));
        // Descartar a última escolha oferecida é o mesmo que ficar com a atual.
        imp.lighting_page.connect_discard(glib::clone!(
            #[weak]
            window,
            move || {
                if window.imp().offer_banner.is_revealed() {
                    window.preferences().forget_choice();
                    window.dismiss_offer();
                }
            }
        ));
        preferences.connect_background(glib::clone!(
            #[weak]
            window,
            move || window.show_quit()
        ));
        window.add_actions();
        window.show_quit();
        window.show_update();
        window
    }

    fn preferences(&self) -> &Preferences {
        let preferences = self.imp().preferences.get();
        preferences.expect("definidas em Window::new")
    }

    /// `on_apply` leva os ajustes ao teclado.
    fn connect_apply(&self, on_apply: impl Fn(Change) + 'static) {
        self.imp().on_apply.replace(Some(Box::new(on_apply)));
    }

    fn apply(&self, change: Change) {
        self.preferences().save_choice(&change);
        if let Some(on_apply) = self.imp().on_apply.borrow().as_ref() {
            on_apply(change);
        }
    }

    fn add_actions(&self) {
        let imp = self.imp();
        self.add_action(imp.lighting_page.apply_action());
        self.add_action(imp.lighting_page.discard_action());
        let entry = |name: &str, run: fn(&Self)| {
            gio::ActionEntry::builder(name)
                .activate(move |window: &Self, _, _| run(window))
                .build()
        };
        self.add_action_entries([
            entry("retry", |window| {
                if let Some(worker) = window.imp().worker.get() {
                    worker.retry();
                }
            }),
            entry("refresh", |window| {
                if let Some(worker) = window.imp().worker.get() {
                    worker.refresh();
                }
            }),
            entry("preferences", |window| {
                PreferencesDialog::new(window.preferences()).present(Some(window));
            }),
            entry("keyboard", Self::open_details),
            entry("check-updates", |window| window.check_updates(true)),
            entry("news", |window| {
                window.open_news();
            }),
            entry("shortcuts", show_shortcuts),
            entry("about", |window| about_dialog().present(Some(window))),
            entry("report-revision", |window| {
                window.open_help(tr(REPORT));
            }),
            entry("permission-help", |window| {
                // TRANSLATORS: section of README.md in your language.
                window.open_help(tr("#keyboard-access"));
            }),
            entry("device-help", |window| {
                // TRANSLATORS: section of README.md in your language.
                window.open_help(tr("#access-on-flatpak"));
            }),
        ]);
    }

    /// Abre uma parte da página do projeto.
    fn open_help(&self, part: &str) {
        let imp = self.imp();
        let url = format!("{HELP}{part}");
        // Os detalhes cobrem os avisos da janela.
        match &*imp.details.borrow() {
            Some(details) => open_link(details.toasts(), &url),
            None => open_link(&imp.toasts, &url),
        }
    }

    /// Se há uma gravação pendente ou em andamento.
    fn is_writing(&self) -> bool {
        #[cfg(test)]
        if self.imp().writing.get() {
            return true;
        }
        self.imp().worker.get().is_some_and(Worker::is_writing)
    }

    /// Segura o encerramento: recusa durante uma gravação e, com ajustes não
    /// aplicados, pergunta antes. Devolve `true` se o app não deve encerrar agora;
    /// `quit` é chamada se o usuário confirmar o descarte.
    fn hold_quit(&self, quit: impl Fn() + 'static) -> bool {
        if self.is_writing() {
            self.warn_writing();
            return true;
        }
        let pending = self.imp().lighting_page.has_edits();
        if pending {
            self.confirm_discard(quit);
        }
        pending
    }

    /// Recebe uma situação do teclado.
    fn receive(&self, status: &Status) {
        let imp = self.imp();
        // A música começou bem na hora de gravar a cor do sistema. Ninguém pediu
        // essa gravação agora: ela só espera a próxima pausa.
        if *status == Status::ApplyFailed(Error::DirectModeActive)
            && !imp.lighting_page.is_writing()
        {
            imp.sync_due.set(true);
            return;
        }
        match status {
            Status::Disconnected | Status::Receiver | Status::Bluetooth => self.set_revision(None),
            Status::Revision(revision) => self.set_revision(revision.clone()),
            Status::States(states) => imp.states.set(*states),
            Status::Failed(error) | Status::ApplyFailed(error) => {
                glib::g_warning!("gf75", "Falha no teclado: {error}");
                imp.failure.replace(Some(error.clone()));
            }
            Status::Unrecognized(mismatch) => {
                glib::g_warning!("gf75", "Teclado não reconhecido: {mismatch}");
            }
            _ => {}
        }
        if !matches!(
            status,
            Status::ApplyFailed(_) | Status::Revision(_) | Status::States(_)
        ) {
            imp.status.replace(Some(status.clone()));
            imp.lighting_page
                .show_reset(matches!(status, Status::Failed(_)));
        }
        self.show_status(status);
        if let Some(details) = imp.details.borrow().as_ref() {
            self.fill(details);
        }
    }

    /// Sem um teclado reconhecido no cabo, tudo pode ser visto na prévia.
    fn set_revision(&self, revision: Option<Revision>) {
        let imp = self.imp();
        let features = revision.as_ref().map_or(
            Features {
                effects: true,
                direct: true,
            },
            |revision| revision.features,
        );
        imp.revision.replace(revision);
        imp.lighting_page.set_effects_allowed(features.effects);
        imp.reaction_page.set_supported(features.direct);
    }

    fn fill(&self, details: &DetailsDialog) {
        let imp = self.imp();
        details.update(
            imp.status.borrow().as_ref().unwrap_or(&Status::Reading),
            imp.revision.borrow().as_ref(),
            imp.states.get(),
            imp.failure.borrow().as_ref(),
        );
    }

    fn open_details(&self) {
        let imp = self.imp();
        let details = DetailsDialog::default();
        self.fill(&details);
        details.set_reacting(imp.reacting_banner.is_revealed());
        details.connect_closed(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_| {
                window.imp().details.take();
            }
        ));
        details.present(Some(self));
        imp.details.replace(Some(details));
    }

    fn show_status(&self, status: &Status) {
        let imp = self.imp();
        if !matches!(
            status,
            Status::ApplyFailed(_) | Status::Revision(_) | Status::States(_)
        ) {
            imp.lighting_page.set_reading(*status == Status::Reading);
        }
        match status {
            Status::Ready(lighting) => {
                let wrote = imp.lighting_page.is_writing();
                imp.lighting_page.update(lighting);
                // Na tela, os botões mudam. Se falhou, os ajustes continuam pendentes,
                // e o aviso da falha já foi anunciado.
                if wrote && !imp.lighting_page.has_edits() {
                    self.announce(tr("Changes applied to the keyboard"));
                }
                self.show_connection(status);
                self.preferences()
                    .remember_original_slot(lighting.custom_slot);
                self.preferences().save_lighting(lighting);
                if !imp.offered.replace(true) {
                    self.offer_last_choice();
                }
                if !imp.lighting_page.has_edits() {
                    self.dismiss_offer();
                }
                if imp.sync_timer.borrow().is_none() {
                    self.sync_if_due();
                }
            }
            Status::Revision(_) | Status::States(_) => {}
            Status::ApplyFailed(error) => {
                // Aparece mesmo com o aviso da última escolha ainda aberto.
                show_urgent_toast(&*imp.toasts, apply_failure(error));
            }
            other => {
                if matches!(
                    other,
                    Status::Disconnected | Status::Receiver | Status::Bluetooth
                ) {
                    imp.sync_due.set(true);
                }
                imp.lighting_page.disconnect();
                self.dismiss_offer();
                self.show_connection(other);
            }
        }
    }

    /// Quadro da reação ao áudio no teclado agora, ou `None` quando ela parou.
    fn show_live(&self, frame: Option<Frame>) {
        let imp = self.imp();
        let live = frame.is_some();
        if imp.reacting_banner.is_revealed() != live {
            imp.reacting_banner.set_revealed(live);
            if let Some(details) = imp.details.borrow().as_ref() {
                details.set_reacting(live);
            }
        }
        let stopped = imp.lighting_page.is_reacting() && !live;
        imp.lighting_page.show_live(frame.clone());
        imp.reaction_page.show_live(frame);
        if stopped {
            imp.released_at
                .set(Some(Instant::now() + DIRECT_RELEASE_TIME));
            self.sync_if_due();
        }
    }

    /// A primeira cor, lida ao abrir o app, só é oferecida. As trocas seguintes
    /// vão sozinhas para o teclado.
    fn set_accent(&self, accent: Accent) {
        let imp = self.imp();
        glib::g_info!("gf75", "Cor do sistema: {accent:?}");
        let first = !imp.accent_known.replace(true);
        imp.lighting_page.set_accent(accent);
        imp.reaction_page.set_accent(accent);
        let present = accent.color().is_some();
        if imp.accent_present.replace(present) != present {
            imp.loss_due.set(!present);
            // Se a cor voltou, o aviso que ainda estiver na tela já não vale.
            if let Some(toast) = imp.loss.take() {
                toast.dismiss();
            }
            self.warn_loss();
        }
        if !imp.lighting_page.has_edits() {
            self.dismiss_offer();
        }
        if first {
            self.sync_if_due();
            return;
        }
        imp.sync_due.set(true);
        self.sync_after(SYNC_DELAY);
    }

    /// Tenta sincronizar depois de `delay`, no lugar de uma espera anterior.
    fn sync_after(&self, delay: Duration) {
        let timer = glib::timeout_add_local_once(
            delay,
            glib::clone!(
                #[weak(rename_to = window)]
                self,
                move || {
                    window.imp().sync_timer.take();
                    window.sync_if_due();
                }
            ),
        );
        if let Some(previous) = self.imp().sync_timer.replace(Some(timer)) {
            previous.remove();
        }
    }

    /// Avisa uma vez que a cor do sistema sumiu, se ela estava em uso. Com a janela
    /// fechada, o aviso espera a próxima abertura.
    fn warn_loss(&self) {
        let imp = self.imp();
        if !imp.toasts.is_mapped() || !imp.loss_due.replace(false) || !self.follows_system() {
            return;
        }
        let toast = show_toast(
            &*imp.toasts,
            tr("System color unavailable. The last color was kept."),
        );
        toast.connect_dismissed(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_| {
                window.imp().loss.take();
            }
        ));
        imp.loss.replace(Some(toast));
    }

    /// Se a iluminação ou a reação ao áudio em uso segue a cor do sistema.
    fn follows_system(&self) -> bool {
        let reaction = self.preferences().reaction();
        self.preferences().sync()
            || (reaction.activation.is_enabled()
                && reaction.source == ColorSource::System
                && self.imp().reaction_page.is_supported())
    }

    /// Leva a cor do sistema ao teclado sem esperar o clique em "Aplicar".
    ///
    /// Enquanto a reação ao áudio está com os LEDs, nada é gravado. A sincronização
    /// fica pendente até ela parar, como em uma pausa da música, e o teclado voltar
    /// ao próprio efeito. No modo "Sempre", até ela ser desligada.
    ///
    /// A pendência não é guardada nem gravada ao encerrar: a sessão pode terminar o
    /// app a qualquer momento. No próximo início, a cor é comparada de novo.
    fn sync_if_due(&self) {
        let imp = self.imp();
        if !imp.sync_due.get() || imp.lighting_page.is_reacting() {
            return;
        }
        if self.preferences().reaction().activation == Activation::Always
            && imp.reaction_page.is_supported()
        {
            return;
        }
        // Se a música voltar durante a espera, a gravação não chega a ser pedida.
        if let Some(at) = imp.released_at.get() {
            let left = at.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                self.sync_after(left);
                return;
            }
            imp.released_at.set(None);
        }
        if imp.lighting_page.is_ready()
            && imp.sync_due.replace(false)
            && let Some(change) = imp.lighting_page.sync_change()
        {
            self.apply(change);
        }
    }

    /// Se o teclado mudou desde a última escolha, deixa-a pronta para aplicar.
    fn offer_last_choice(&self) {
        let imp = self.imp();
        // Ajustes feitos antes da leitura, sem o teclado, valem sobre a última escolha.
        let edits = imp.lighting_page.edits();
        imp.lighting_page
            .offer(self.preferences().choice().then(edits));
        // O aviso fala da última escolha, não dos ajustes que o usuário já fez.
        if !imp.lighting_page.has_edits() || !edits.is_empty() {
            return;
        }
        imp.offer_banner.set_revealed(true);
    }

    /// Pergunta antes de encerrar com ajustes que ainda não foram aplicados.
    fn confirm_discard(&self, discard: impl Fn() + 'static) -> adw::AlertDialog {
        let dialog = adw::AlertDialog::builder()
            .heading(tr("Discard Changes?"))
            .body(tr("The changes have not been applied to the keyboard"))
            .default_response("cancel")
            .close_response("cancel")
            .build();
        dialog.add_responses(&[("cancel", tr("_Cancel")), ("discard", tr("_Discard"))]);
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.connect_response(None, move |_, response| {
            if response == "discard" {
                discard();
            }
        });
        // Pode estar escondida em segundo plano, e a pergunta não apareceria.
        self.present();
        dialog.present(Some(self));
        dialog
    }

    fn warn_writing(&self) {
        self.present();
        show_urgent_toast(
            &*self.imp().toasts,
            tr("Writing to the keyboard. Wait for it to finish before quitting."),
        );
    }

    fn dismiss_offer(&self) {
        self.imp().offer_banner.set_revealed(false);
    }

    /// A HIG pede para não oferecer "Encerrar" no menu. Em segundo plano, ele é
    /// necessário: fechar a janela não encerra o app.
    fn show_quit(&self) {
        let imp = self.imp();
        imp.quit_item.remove_all();
        if self.preferences().background() {
            imp.quit_item.append(Some(tr("_Quit")), Some("app.quit"));
        }
    }

    /// As faixas aparecem sem receber o foco, e o leitor de tela não as anuncia.
    fn watch_banners(&self) {
        let imp = self.imp();
        for banner in [
            &imp.connection_banner,
            &imp.offer_banner,
            &imp.reacting_banner,
            &imp.update_banner,
        ] {
            let changed = glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |banner: &adw::Banner| {
                    if !banner.is_revealed() {
                        return;
                    }
                    let mut due = window.imp().banners_due.borrow_mut();
                    if !due.contains(banner) {
                        due.push(banner.clone());
                    }
                    drop(due);
                    if window.is_active() {
                        window.announce_banners();
                    }
                }
            );
            banner.connect_revealed_notify(changed.clone());
            banner.connect_title_notify(changed);
        }
        // O leitor de tela ignora os anúncios de uma janela sem o foco.
        self.connect_is_active_notify(|window| {
            if !window.is_active() {
                return;
            }
            let window = window.downgrade();
            glib::timeout_add_local_once(ANNOUNCE_DELAY, move || {
                if let Some(window) = window.upgrade().filter(|window| window.is_active()) {
                    window.announce_banners();
                }
            });
        });
    }

    /// Anuncia as faixas que mudaram e continuam na tela.
    fn announce_banners(&self) {
        for banner in self.imp().banners_due.take() {
            if banner.is_revealed() {
                self.announce(&banner.title());
            }
        }
    }

    /// Diz algo só ao leitor de tela.
    fn announce(&self, message: &str) {
        // Não pela janela: a acessibilidade do GtkWindow não tem anúncios, e o GTK
        // falha ao chamá-la.
        self.imp()
            .toasts
            .upcast_ref::<gtk::Widget>()
            .announce(message, gtk::AccessibleAnnouncementPriority::Medium);
        #[cfg(test)]
        self.imp().announced.borrow_mut().push(message.to_owned());
    }

    fn set_updater(&self, updater: Rc<Updater>) {
        self.preferences().connect_updates(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move || window.show_update()
        ));
        let _ = self.imp().updater.set(updater);
        self.show_update();
    }

    /// Avisa da versão nova, se houver uma. Com outro aviso na janela, fica só a
    /// marca no menu.
    fn show_update(&self) {
        let imp = self.imp();
        let updates = imp.updater.get().map(|updater| updater.updates());
        let version = updates
            .as_ref()
            .filter(|updates| updates.notify)
            .and_then(Updates::latest);
        let busy = [
            &imp.connection_banner,
            &imp.offer_banner,
            &imp.reacting_banner,
        ]
        .iter()
        .any(|banner| banner.is_revealed());
        let version = version.map(ToString::to_string);
        let version = version.as_deref().map(|version| [("version", version)]);
        if let Some(version) = &version {
            imp.update_banner
                .set_title(&tr_with("GF75 {version} is available", version));
            imp.menu_button.add_css_class("accent");
        } else {
            imp.menu_button.remove_css_class("accent");
        }
        // Depois do título, que é anunciado quando a faixa aparece.
        imp.update_banner.set_revealed(version.is_some() && !busy);
        imp.menu_button.set_tooltip_text(Some(&match &version {
            Some(version) => tr_with("Main Menu · GF75 {version} is available", version),
            None => tr("Main Menu").to_owned(),
        }));
        if imp.updater.get().is_none() || imp.app_items.n_items() < UPDATE_ITEM {
            return;
        }
        // Um item ou o outro, no fim do grupo.
        if imp.app_items.n_items() > UPDATE_ITEM {
            imp.app_items.remove(UPDATE_ITEM);
        }
        match &version {
            Some(version) => imp.app_items.append(
                Some(&tr_with("GF75 {version} Is Ava_ilable", version)),
                Some("win.news"),
            ),
            None => imp
                .app_items
                .append(Some(tr("Check for _Updates")), Some("win.check-updates")),
        }
    }

    /// Procura versões novas. Sem o usuário pedir (`asked`), no máximo uma vez por
    /// dia, e as falhas ficam só no log.
    fn check_updates(&self, asked: bool) {
        let imp = self.imp();
        let Some(updater) = imp.updater.get().cloned() else {
            return;
        };
        if asked {
            // Repetir o pedido não repete a mensagem.
            if !imp.asked.replace(true) {
                let toast = self.toast(tr("Checking for updates…"));
                imp.checking.replace(Some(toast));
            }
        } else if !updater.is_due() {
            return;
        }
        // Se já houver uma em andamento, é ela que responde ao usuário.
        if updater.is_checking() {
            return;
        }
        let window = self.downgrade();
        glib::spawn_future_local(async move {
            let result = updater.check().await;
            if let Some(window) = window.upgrade() {
                window.show_update();
                window.finish_check(result);
            }
        });
    }

    fn finish_check(&self, result: Result<(), UpdateError>) {
        let imp = self.imp();
        if let Err(error) = result {
            glib::g_info!("gf75", "Verificação de atualizações: {error}");
        }
        if !imp.asked.take() {
            return;
        }
        if let Some(toast) = imp.checking.take() {
            toast.dismiss();
        }
        if let Err(error) = result {
            self.toast(&update::describe(error));
        } else if !self.open_news() {
            self.toast(&tr_with(
                "You have the latest version ({version})",
                &[("version", &update::installed().to_string())],
            ));
        }
    }

    fn toast(&self, title: &str) -> adw::Toast {
        show_toast(&*self.imp().toasts, title)
    }

    /// Abre a janela de novidades. Devolve `false` se não há versão nova.
    fn open_news(&self) -> bool {
        let Some(updater) = self.imp().updater.get() else {
            return false;
        };
        let updates = updater.updates();
        if updates.releases.is_empty() {
            return false;
        }
        let ignoring = updater.clone();
        NewsDialog::new(
            &updates,
            &updater.installed,
            update::channel(),
            move |version| ignoring.ignore(version),
        )
        .present(Some(self));
        true
    }

    /// Explica por que os ajustes não podem ser aplicados agora, ou por que só
    /// alguns podem.
    fn show_connection(&self, status: &Status) {
        let imp = self.imp();
        let (title, button) = match status {
            Status::Disconnected => (
                tr("Connect the keyboard by USB cable, in wired mode, to apply"),
                None,
            ),
            Status::Receiver => (
                tr("Connected by the 2.4 GHz receiver. Use the USB cable to apply."),
                None,
            ),
            Status::Bluetooth => (
                tr("Connected by Bluetooth. Use the USB cable to apply."),
                None,
            ),
            Status::NoPermission => (
                tr("No access to the keyboard. A system file is missing."),
                Some((tr("See I_nstructions"), "win.permission-help")),
            ),
            Status::NoDeviceAccess => (
                tr("No access to the keyboard. The app needs a permission."),
                Some((tr("See I_nstructions"), "win.device-help")),
            ),
            Status::Failed(error) => (read_failure(error), Some((tr("Tr_y Again"), "win.retry"))),
            Status::Unrecognized(_) => (
                tr("This keyboard is not a supported F75. Nothing was changed on it."),
                Some((tr("Deta_ils"), "win.keyboard")),
            ),
            Status::Ready(_)
                if imp
                    .revision
                    .borrow()
                    .as_ref()
                    .is_some_and(|revision| !revision.known) =>
            {
                (
                    tr("Revision not tested: limited effects"),
                    Some((tr("Deta_ils"), "win.keyboard")),
                )
            }
            // Dura pouco: aparece só na linha do teclado.
            Status::Reading
            | Status::Ready(_)
            | Status::ApplyFailed(_)
            | Status::Revision(_)
            | Status::States(_) => {
                imp.connection_banner.set_revealed(false);
                return;
            }
        };
        imp.connection_banner.set_title(title);
        imp.connection_banner
            .set_button_label(button.map(|(label, _)| label));
        imp.connection_banner
            .set_action_name(button.map(|(_, action)| action));
        imp.connection_banner.set_revealed(true);
    }
}

/// Cria a janela sem mostrá-la e liga o teclado a ela. Com `hidden`, a cor do
/// sistema é aplicada na primeira leitura, porque não há ninguém para clicar em
/// "Aplicar".
pub fn build(app: &adw::Application, hidden: bool) -> Window {
    let preferences = Preferences::load();
    let window = Window::new(preferences.clone());
    window.set_application(Some(app));
    let imp = window.imp();

    // As outras threads só repassam a referência; quem a usa é a da interface. O
    // `Arc` evita cloná-la lá: isso seguraria a janela por um instante.
    let target = Arc::new(glib::SendWeakRef::from(window.downgrade()));
    let live = target.clone();
    let accented = target.clone();
    let worker = Worker::start(
        preferences.reaction(),
        move |status| {
            let target = target.clone();
            glib::idle_add_once(move || {
                if let Some(window) = target.upgrade() {
                    window.receive(&status);
                }
            });
        },
        move |frame| {
            let target = live.clone();
            glib::idle_add_once(move || {
                if let Some(window) = target.upgrade() {
                    window.show_live(frame);
                }
            });
        },
    );
    let _ = imp.worker.set(worker.clone());
    let changes = worker.clone();
    window.connect_apply(move |change| changes.apply(change));
    imp.sync_due.set(hidden);
    window.receive(&Status::Reading);

    let reaction_accent = worker.clone();
    let _ = imp.accent_watcher.set(AccentWatcher::start(move |accent| {
        if let Some(color) = accent.color() {
            reaction_accent.set_accent(color);
        }
        let target = accented.clone();
        glib::idle_add_once(move || {
            if let Some(window) = target.upgrade() {
                window.set_accent(accent);
            }
        });
    }));

    // Escolhas da reação mudadas pela interface ou por fora, como pelo `gsettings`.
    let reaction = worker.clone();
    let target = window.downgrade();
    preferences.connect_reaction(move |settings| {
        reaction.configure(settings);
        if let Some(window) = target.upgrade() {
            window.imp().reaction_page.refresh();
            // A reação pode ter deixado de segurar a cor do sistema.
            window.sync_if_due();
        }
    });

    // Ao iniciar, mesmo sem mostrar a janela, e sempre que ela reaparecer.
    let target = window.downgrade();
    glib::spawn_future_local(async move {
        let updater = Updater::new(preferences).await;
        if let (Some(updater), Some(window)) = (updater, target.upgrade()) {
            window.set_updater(updater);
            window.check_updates(false);
        }
    });
    window.connect_map(|window| window.check_updates(false));
    let refresh = worker.clone();
    window.connect_is_active_notify(move |window| {
        if window.is_active() {
            refresh.refresh();
        }
    });
    // Se o sistema encerrar o app mesmo assim, espera a gravação por alguns
    // segundos. A janela já pode não existir.
    app.connect_shutdown(move |_| worker.finish());
    window
}

/// Ação que encerra o app: pelo menu, por Ctrl+Q ou pela lista de apps em segundo
/// plano do sistema.
pub fn add_quit(app: &adw::Application) {
    app.add_action_entries([gio::ActionEntry::builder("quit")
        .activate(|app: &adw::Application, _, _| {
            let window = app
                .windows()
                .into_iter()
                .find_map(|window| window.downcast::<Window>().ok());
            let confirmed = app.clone();
            if !window.is_some_and(|window| window.hold_quit(move || confirmed.quit())) {
                app.quit();
            }
        })
        .build()]);
}

#[cfg(test)]
pub mod tests;
