// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gf75_core::{
    Accent, AccentWatcher, Change, ColorSource, Error, Features, Frame, Revision, States,
    UpdateError, Updates,
};
use gtk::{gio, glib};

use crate::about_dialog::about_dialog;
use crate::details_dialog::{DetailsDialog, REPORT};
use crate::i18n::{apply_failure, is_portuguese, read_failure, tr};
use crate::lighting_page::LightingPage;
use crate::news_dialog::news_dialog;
use crate::preferences_dialog::preferences_dialog;
use crate::reaction_page::ReactionPage;
use crate::settings::Preferences;
use crate::update::{self, Updater};
use crate::worker::{Status, Worker};

const HELP: &str = "https://github.com/vinicgobbi/gf75";

/// Menor tamanho da janela, o que a HIG pede para telas de celular.
const MIN_SIZE: (i32, i32) = (360, 294);
/// Abaixo desta largura, Descartar e Aplicar não cabem na barra de título. Com
/// 360 px, isso só acontece com o texto ampliado.
const ACTIONS_BELOW: &str = "max-width: 359sp";
/// Abaixo desta largura, a barra de título não comporta o título com os botões.
const NARROW: &str = "max-width: 420sp";
/// Abaixo desta largura, os nomes das abas não cabem na barra de título.
const TABS_BELOW: &str = "max-width: 560sp";

/// Trocas seguidas da cor do sistema viram uma gravação só.
const SYNC_DELAY: Duration = Duration::from_millis(500);

/// Posição de "Verificar atualizações" no primeiro grupo do menu, depois dos
/// detalhes do teclado.
const UPDATE_ITEM: i32 = 1;

thread_local! {
    /// Conteúdo da janela, acessado só pela thread da interface.
    static CONTENT: OnceCell<Rc<Content>> = const { OnceCell::new() };
    static WORKER: OnceCell<Worker> = const { OnceCell::new() };
    static ACCENT: OnceCell<AccentWatcher> = const { OnceCell::new() };
}

struct Content {
    toasts: adw::ToastOverlay,
    controls: Rc<LightingPage>,
    reaction: Rc<ReactionPage>,
    /// Abas da iluminação, que espera o "Aplicar", e da reação ao áudio.
    stack: adw::ViewStack,
    lighting: adw::ViewStackPage,
    switcher: adw::ViewSwitcher,
    switcher_bar: adw::ViewSwitcherBar,
    /// No lugar das abas, quando elas descem para a barra de baixo.
    title: adw::WindowTitle,
    /// Descartar e Aplicar na barra de título, cada um de um lado.
    top_actions: [gtk::Box; 2],
    /// Os mesmos botões embaixo, só quando não cabem em cima.
    bottom_actions: gtk::Box,
    /// Aparece enquanto a reação ao áudio está com os LEDs.
    reacting: adw::Banner,
    preferences: Preferences,
    /// A última escolha só é oferecida na primeira leitura após abrir o app.
    offered: Cell<bool>,
    /// Aparece enquanto a última escolha está pronta para aplicar.
    offer: adw::Banner,
    /// Explica por que não dá para aplicar, enquanto o teclado não está no cabo.
    connection: adw::Banner,
    /// Versão nova do app. Dá lugar aos outros avisos, que são sobre o teclado.
    update: adw::Banner,
    updater: OnceCell<Rc<Updater>>,
    /// O usuário pediu a verificação e espera o resultado.
    asked: Cell<bool>,
    /// Mensagem de verificação em andamento.
    checking: RefCell<Option<adw::Toast>>,
    /// Primeiro grupo do menu, com os itens próprios do app.
    app_items: gio::Menu,
    /// Último grupo, com "Encerrar" ou vazio.
    quit_item: gio::Menu,
    menu_button: gtk::MenuButton,
    /// Última situação do teclado, para a janela de detalhes.
    status: RefCell<Status>,
    revision: RefCell<Option<Revision>>,
    states: Cell<States>,
    /// Última falha desta sessão, para o relato nos detalhes.
    failure: RefCell<Option<Error>>,
    /// Janela de detalhes, enquanto estiver aberta.
    details: RefCell<Option<DetailsDialog>>,
    /// A cor do sistema mudou ou o cabo foi reconectado, e falta acompanhar.
    sync_due: Cell<bool>,
    accent_known: Cell<bool>,
    /// Se a última situação tinha uma cor do sistema.
    accent_present: Cell<bool>,
    /// A cor do sistema sumiu, e o usuário ainda não foi avisado.
    loss_due: Cell<bool>,
    /// Aviso da perda, enquanto estiver na tela.
    loss: RefCell<Option<adw::Toast>>,
    sync_timer: RefCell<Option<glib::SourceId>>,
    apply: Rc<dyn Fn(Change)>,
    #[cfg(test)]
    announced: RefCell<Vec<String>>,
}

impl Content {
    fn new(preferences: Preferences, on_apply: impl Fn(Change) + 'static) -> Rc<Self> {
        let (choices, sync) = (preferences.clone(), preferences.clone());
        let apply: Rc<dyn Fn(Change)> = Rc::new(move |change| {
            choices.save_choice(&change);
            on_apply(change);
        });
        let on_click = apply.clone();
        let controls = LightingPage::new(
            preferences.sync(),
            move |on| sync.set_sync(on),
            move |change| on_click(change),
        );
        let reaction = ReactionPage::new(preferences.clone());
        let stack = adw::ViewStack::new();
        let lighting = stack.add_titled_with_icon(
            &controls.page,
            Some("lighting"),
            tr("Lighting", "Iluminação"),
            "keyboard-brightness-symbolic",
        );
        stack.add_titled_with_icon(
            &reaction.page,
            Some("reaction"),
            tr("Audio Reaction", "Reação ao áudio"),
            "audio-speakers-symbolic",
        );
        let switcher = adw::ViewSwitcher::builder()
            .stack(&stack)
            .policy(adw::ViewSwitcherPolicy::Wide)
            .build();
        let switcher_bar = adw::ViewSwitcherBar::builder().stack(&stack).build();
        let content = Rc::new(Self {
            toasts: adw::ToastOverlay::new(),
            controls,
            reaction,
            stack,
            lighting,
            switcher,
            switcher_bar,
            title: adw::WindowTitle::builder()
                .title("GF75")
                .visible(false)
                .build(),
            top_actions: [gtk::Box::default(), gtk::Box::default()],
            bottom_actions: gtk::Box::builder().visible(false).build(),
            reacting: adw::Banner::new(tr(
                "The audio reaction is controlling the LEDs",
                "A reação ao áudio está controlando os LEDs",
            )),
            preferences,
            offered: Cell::default(),
            offer: adw::Banner::builder()
                .title(tr(
                    "Your last choice is ready to apply",
                    "Última escolha pronta para aplicar",
                ))
                .button_label(tr("Keep Current", "Manter atual"))
                .build(),
            connection: adw::Banner::builder().use_markup(false).build(),
            update: adw::Banner::builder()
                .button_label(tr("See What’s New", "Ver novidades"))
                .action_name("win.news")
                .build(),
            updater: OnceCell::new(),
            asked: Cell::default(),
            checking: RefCell::default(),
            app_items: gio::Menu::new(),
            quit_item: gio::Menu::new(),
            menu_button: gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .primary(true)
                .build(),
            status: RefCell::new(Status::Reading),
            revision: RefCell::default(),
            states: Cell::default(),
            failure: RefCell::default(),
            details: RefCell::default(),
            sync_due: Cell::default(),
            accent_known: Cell::default(),
            accent_present: Cell::default(),
            loss_due: Cell::default(),
            loss: RefCell::default(),
            sync_timer: RefCell::default(),
            apply,
            #[cfg(test)]
            announced: RefCell::default(),
        });
        content
            .controls
            .set_known(content.preferences.last_lighting());
        content.set_child(content.stack.upcast_ref());
        let page = content.lighting.clone();
        content
            .controls
            .connect_dirty(move |dirty| page.set_needs_attention(dirty));
        let reaction = Rc::downgrade(&content.reaction);
        content.controls.connect_still(move |lighting| {
            if let Some(reaction) = reaction.upgrade() {
                reaction.set_still(lighting);
            }
        });
        let weak = Rc::downgrade(&content);
        content.toasts.connect_map(move |_| {
            if let Some(content) = weak.upgrade() {
                content.warn_loss();
            }
        });
        let weak = Rc::downgrade(&content);
        content.preferences.connect_background(move || {
            if let Some(content) = weak.upgrade() {
                content.show_quit();
            }
        });
        for banner in [&content.connection, &content.offer, &content.reacting] {
            let weak = Rc::downgrade(&content);
            banner.connect_revealed_notify(move |_| {
                if let Some(content) = weak.upgrade() {
                    content.show_update();
                }
            });
        }
        // Descartar a última escolha oferecida é o mesmo que ficar com a atual.
        let weak = Rc::downgrade(&content);
        content.controls.connect_discard(move || {
            if let Some(content) = weak.upgrade()
                && content.offer.is_revealed()
            {
                content.preferences.forget_choice();
                content.dismiss_offer();
            }
        });
        content
    }

    fn show(self: &Rc<Self>, status: &Status) {
        match status {
            Status::Disconnected | Status::Receiver | Status::Bluetooth => self.set_revision(None),
            Status::Revision(revision) => self.set_revision(revision.clone()),
            Status::States(states) => self.states.set(*states),
            Status::Failed(error) | Status::ApplyFailed(error) => {
                glib::g_warning!("gf75", "Falha no teclado: {error}");
                self.failure.replace(Some(error.clone()));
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
            self.status.replace(status.clone());
            self.controls
                .reset
                .set_visible(matches!(status, Status::Failed(_)));
        }
        self.show_status(status);
        if let Some(details) = self.details.borrow().as_ref() {
            self.fill(details);
        }
    }

    /// Sem um teclado reconhecido no cabo, tudo pode ser visto na prévia.
    fn set_revision(&self, revision: Option<Revision>) {
        let features = revision.as_ref().map_or(
            Features {
                effects: true,
                direct: true,
            },
            |revision| revision.features,
        );
        self.revision.replace(revision);
        self.controls.set_effects_allowed(features.effects);
        self.reaction.set_supported(features.direct);
    }

    fn fill(&self, details: &DetailsDialog) {
        details.show(
            &self.status.borrow(),
            self.revision.borrow().as_ref(),
            self.states.get(),
            self.failure.borrow().as_ref(),
        );
    }

    fn open_details(self: &Rc<Self>, parent: &impl IsA<gtk::Widget>) {
        let details = DetailsDialog::new();
        self.fill(&details);
        details.set_reacting(self.reacting.is_revealed());
        let weak = Rc::downgrade(self);
        details.dialog.connect_closed(move |_| {
            if let Some(content) = weak.upgrade() {
                content.details.take();
            }
        });
        details.dialog.present(Some(parent));
        self.details.replace(Some(details));
    }

    fn show_status(self: &Rc<Self>, status: &Status) {
        if !matches!(
            status,
            Status::ApplyFailed(_) | Status::Revision(_) | Status::States(_)
        ) {
            self.controls.set_reading(*status == Status::Reading);
        }
        match status {
            Status::Ready(lighting) => {
                let wrote = self.controls.is_writing();
                self.controls.update(lighting);
                // Na tela, os botões mudam. Se falhou, os ajustes continuam pendentes,
                // e o aviso da falha já foi anunciado.
                if wrote && !self.controls.has_edits() {
                    self.announce(tr(
                        "Changes applied to the keyboard",
                        "Ajustes aplicados ao teclado",
                    ));
                }
                self.show_connection(status);
                self.preferences
                    .remember_original_slot(lighting.custom_slot);
                self.preferences.save_lighting(lighting);
                if !self.offered.replace(true) {
                    self.offer_last_choice();
                }
                if !self.controls.has_edits() {
                    self.dismiss_offer();
                }
                if self.sync_timer.borrow().is_none() {
                    self.sync_if_due();
                }
            }
            Status::Revision(_) | Status::States(_) => {}
            Status::ApplyFailed(error) => {
                let toast = adw::Toast::new(apply_failure(error));
                // Aparece mesmo com o aviso da última escolha ainda aberto.
                toast.set_priority(adw::ToastPriority::High);
                self.toasts.add_toast(toast);
            }
            other => {
                if matches!(
                    other,
                    Status::Disconnected | Status::Receiver | Status::Bluetooth
                ) {
                    self.sync_due.set(true);
                }
                self.controls.disconnect();
                self.dismiss_offer();
                self.show_connection(other);
            }
        }
    }

    /// Quadro da reação ao áudio no teclado agora, ou `None` quando ela parou.
    fn show_live(&self, frame: Option<Frame>) {
        let live = frame.is_some();
        if self.reacting.is_revealed() != live {
            self.reacting.set_revealed(live);
            if let Some(details) = self.details.borrow().as_ref() {
                details.set_reacting(live);
            }
        }
        self.controls.show_live(frame.clone());
        self.reaction.show_live(frame);
    }

    /// A primeira cor, lida ao abrir o app, só é oferecida. As trocas seguintes
    /// vão sozinhas para o teclado.
    fn set_accent(self: &Rc<Self>, accent: Accent) {
        glib::g_info!("gf75", "Cor do sistema: {accent:?}");
        let first = !self.accent_known.replace(true);
        self.controls.set_accent(accent);
        self.reaction.set_accent(accent);
        let present = accent.color().is_some();
        if self.accent_present.replace(present) != present {
            self.loss_due.set(!present);
            // Se a cor voltou, o aviso que ainda estiver na tela já não vale.
            if let Some(toast) = self.loss.take() {
                toast.dismiss();
            }
            self.warn_loss();
        }
        if !self.controls.has_edits() {
            self.dismiss_offer();
        }
        if first {
            self.sync_if_due();
            return;
        }
        self.sync_due.set(true);
        let weak = Rc::downgrade(self);
        let timer = glib::timeout_add_local_once(SYNC_DELAY, move || {
            if let Some(content) = weak.upgrade() {
                content.sync_timer.take();
                content.sync_if_due();
            }
        });
        if let Some(previous) = self.sync_timer.replace(Some(timer)) {
            previous.remove();
        }
    }

    /// Avisa uma vez que a cor do sistema sumiu, se ela estava em uso. Com a janela
    /// fechada, o aviso espera a próxima abertura.
    fn warn_loss(self: &Rc<Self>) {
        if !self.toasts.is_mapped() || !self.loss_due.replace(false) || !self.follows_system() {
            return;
        }
        let toast = adw::Toast::new(tr(
            "System color unavailable. The last color was kept.",
            "Cor do sistema indisponível. A última cor foi mantida.",
        ));
        let weak = Rc::downgrade(self);
        toast.connect_dismissed(move |_| {
            if let Some(content) = weak.upgrade() {
                content.loss.take();
            }
        });
        self.loss.replace(Some(toast.clone()));
        self.toasts.add_toast(toast);
    }

    /// Se a iluminação ou a reação ao áudio em uso segue a cor do sistema.
    fn follows_system(&self) -> bool {
        let reaction = self.preferences.reaction();
        self.preferences.sync()
            || (reaction.activation.is_enabled()
                && reaction.source == ColorSource::System
                && self.reaction.is_supported())
    }

    /// Leva a cor do sistema ao teclado sem esperar o clique em "Aplicar".
    ///
    /// Com a reação ao áudio ligada, a cor do sistema é só uma fonte de cor dela
    /// e nada é gravado. A sincronização fica pendente para quando a reação for
    /// desligada. Onde a reação não é suportada, ela não segura a sincronização.
    fn sync_if_due(&self) {
        if self.preferences.reaction().activation.is_enabled() && self.reaction.is_supported() {
            return;
        }
        if self.controls.is_ready()
            && self.sync_due.replace(false)
            && let Some(change) = self.controls.sync_change()
        {
            (self.apply)(change);
        }
    }

    /// Se o teclado mudou desde a última escolha, deixa-a pronta para aplicar.
    fn offer_last_choice(self: &Rc<Self>) {
        // Ajustes feitos antes da leitura, sem o teclado, valem sobre a última escolha.
        let edits = self.controls.edits();
        self.controls.offer(self.preferences.choice().then(edits));
        // O aviso fala da última escolha, não dos ajustes que o usuário já fez.
        if !self.controls.has_edits() || !edits.is_empty() {
            return;
        }
        let weak = Rc::downgrade(self);
        self.offer.connect_button_clicked(move |_| {
            if let Some(content) = weak.upgrade() {
                content.preferences.forget_choice();
                content.controls.keep_current();
                content.dismiss_offer();
            }
        });
        self.offer.set_revealed(true);
    }

    /// Pergunta antes de encerrar com ajustes que ainda não foram aplicados.
    fn confirm_discard(&self, discard: impl Fn() + 'static) -> adw::AlertDialog {
        let dialog = adw::AlertDialog::builder()
            .heading(tr("Discard Changes?", "Descartar ajustes?"))
            .body(tr(
                "The changes have not been applied to the keyboard.",
                "Os ajustes ainda não foram aplicados ao teclado.",
            ))
            .default_response("cancel")
            .close_response("cancel")
            .build();
        dialog.add_responses(&[
            ("cancel", tr("Cancel", "Cancelar")),
            ("discard", tr("Discard", "Descartar")),
        ]);
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.connect_response(None, move |_, response| {
            if response == "discard" {
                discard();
            }
        });
        self.show_window();
        dialog.present(Some(&self.toasts));
        dialog
    }

    fn warn_writing(&self) {
        let toast = adw::Toast::new(tr(
            "Writing to the keyboard. Wait for it to finish before quitting.",
            "Gravando no teclado. Aguarde terminar para encerrar.",
        ));
        toast.set_priority(adw::ToastPriority::High);
        self.show_window();
        self.toasts.add_toast(toast);
    }

    fn dismiss_offer(&self) {
        self.offer.set_revealed(false);
    }

    fn view(&self) -> adw::ToolbarView {
        let header = adw::HeaderBar::new();
        self.app_items.append(
            Some(tr("Keyboard Details", "Detalhes do teclado")),
            Some("win.keyboard"),
        );
        let standard = gio::Menu::new();
        standard.append(
            Some(tr("Preferences", "Preferências")),
            Some("win.preferences"),
        );
        standard.append(
            Some(tr("Keyboard Shortcuts", "Atalhos de teclado")),
            Some("win.shortcuts"),
        );
        standard.append(Some(tr("About GF75", "Sobre o GF75")), Some("win.about"));
        let menu = gio::Menu::new();
        for section in [&self.app_items, &standard, &self.quit_item] {
            menu.append_section(None, section);
        }
        header.pack_end(&self.menu_button);
        self.menu_button.set_menu_model(Some(&menu));
        self.show_quit();
        self.show_update();
        let title = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        title.append(&self.switcher);
        title.append(&self.title);
        header.set_title_widget(Some(&title));
        let [start, end] = &self.top_actions;
        start.append(&self.controls.discard);
        end.append(&self.controls.apply);
        header.pack_start(start);
        header.pack_end(end);
        self.bottom_actions.append(&self.controls.bottom_bar());
        let view = adw::ToolbarView::builder().content(&self.toasts).build();
        view.add_top_bar(&header);
        view.add_top_bar(&self.connection);
        view.add_top_bar(&self.offer);
        view.add_top_bar(&self.reacting);
        view.add_top_bar(&self.update);
        view.add_bottom_bar(&self.bottom_actions);
        view.add_bottom_bar(&self.switcher_bar);
        view
    }

    /// A HIG pede para não oferecer "Encerrar" no menu. Em segundo plano, ele é
    /// necessário: fechar a janela não encerra o app.
    fn show_quit(&self) {
        self.quit_item.remove_all();
        if self.preferences.background() {
            self.quit_item
                .append(Some(tr("Quit", "Encerrar")), Some("app.quit"));
        }
    }

    /// Diz algo só ao leitor de tela.
    fn announce(&self, message: &str) {
        self.toasts
            .upcast_ref::<gtk::Widget>()
            .announce(message, gtk::AccessibleAnnouncementPriority::Medium);
        #[cfg(test)]
        self.announced.borrow_mut().push(message.to_owned());
    }

    /// Mostra a janela, que pode estar escondida em segundo plano, para uma
    /// pergunta ou um aviso não aparecer onde ninguém vê.
    fn show_window(&self) {
        if let Some(window) = self.toasts.root().and_downcast::<gtk::Window>() {
            window.present();
        }
    }

    fn set_updater(self: &Rc<Self>, updater: Rc<Updater>) {
        let weak = Rc::downgrade(self);
        self.preferences.connect_updates(move || {
            if let Some(content) = weak.upgrade() {
                content.show_update();
            }
        });
        let _ = self.updater.set(updater);
    }

    /// Avisa da versão nova, se houver uma. Com outro aviso na janela, fica só a
    /// marca no menu.
    fn show_update(&self) {
        let updates = self.updater.get().map(|updater| updater.updates());
        let version = updates
            .as_ref()
            .filter(|updates| updates.notify)
            .and_then(Updates::latest);
        let busy = [&self.connection, &self.offer, &self.reacting]
            .iter()
            .any(|banner| banner.is_revealed());
        self.update.set_revealed(version.is_some() && !busy);

        let label = version
            .map(|version| format!("GF75 {version} {}", tr("is available", "está disponível")));
        if let Some(label) = &label {
            self.update.set_title(label);
            self.menu_button.add_css_class("accent");
        } else {
            self.menu_button.remove_css_class("accent");
        }
        self.menu_button.set_tooltip_text(Some(&match &label {
            Some(label) => format!("{} · {label}", tr("Main Menu", "Menu principal")),
            None => tr("Main Menu", "Menu principal").to_owned(),
        }));
        if self.updater.get().is_none() || self.app_items.n_items() < UPDATE_ITEM {
            return;
        }
        // Um item ou o outro, no fim do grupo.
        if self.app_items.n_items() > UPDATE_ITEM {
            self.app_items.remove(UPDATE_ITEM);
        }
        match &label {
            Some(label) => self.app_items.append(Some(label), Some("win.news")),
            None => self.app_items.append(
                Some(tr("Check for Updates", "Verificar atualizações")),
                Some("win.check-updates"),
            ),
        }
    }

    /// Procura versões novas. Sem o usuário pedir (`asked`), no máximo uma vez por
    /// dia, e as falhas ficam só no log.
    fn check_updates(self: &Rc<Self>, asked: bool) {
        let Some(updater) = self.updater.get().cloned() else {
            return;
        };
        if asked {
            // Repetir o pedido não repete a mensagem.
            if !self.asked.replace(true) {
                let toast = self.toast(tr("Checking for updates…", "Verificando atualizações…"));
                self.checking.replace(Some(toast));
            }
        } else if !updater.is_due() {
            return;
        }
        // Se já houver uma em andamento, é ela que responde ao usuário.
        if updater.is_checking() {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = updater.check().await;
            if let Some(content) = weak.upgrade() {
                content.show_update();
                content.finish_check(result);
            }
        });
    }

    fn finish_check(self: &Rc<Self>, result: Result<(), UpdateError>) {
        if let Err(error) = result {
            glib::g_info!("gf75", "Verificação de atualizações: {error}");
        }
        if !self.asked.take() {
            return;
        }
        if let Some(toast) = self.checking.take() {
            toast.dismiss();
        }
        if let Err(error) = result {
            self.toast(&update::describe(error));
        } else if !self.open_news() {
            self.toast(&format!(
                "{} ({})",
                tr(
                    "You have the latest version",
                    "Você já tem a versão mais recente"
                ),
                update::installed()
            ));
        }
    }

    fn toast(&self, title: &str) -> adw::Toast {
        let toast = adw::Toast::new(title);
        toast.set_use_markup(false);
        self.toasts.add_toast(toast.clone());
        toast
    }

    /// Abre a janela de novidades. Devolve `false` se não há versão nova.
    fn open_news(self: &Rc<Self>) -> bool {
        let Some(updater) = self.updater.get() else {
            return false;
        };
        let updates = updater.updates();
        if updates.releases.is_empty() {
            return false;
        }
        let ignoring = updater.clone();
        news_dialog(
            &updates,
            &updater.installed,
            update::channel(),
            move |version| ignoring.ignore(version),
        )
        .present(Some(&self.toasts));
        true
    }

    /// Explica por que os ajustes não podem ser aplicados agora, ou por que só
    /// alguns podem.
    fn show_connection(&self, status: &Status) {
        let use_cable = tr("Use the USB cable to apply", "Use o cabo USB para aplicar");
        let (title, button) = match status {
            Status::Disconnected => (
                tr(
                    "Connect the keyboard by USB cable, in wired mode, to apply",
                    "Conecte o teclado pelo cabo USB, no modo com fio, para aplicar",
                )
                .to_owned(),
                None,
            ),
            Status::Receiver => (
                format!(
                    "{}. {use_cable}",
                    tr(
                        "Connected by the 2.4 GHz receiver",
                        "Conectado pelo receptor 2.4 GHz"
                    )
                ),
                None,
            ),
            Status::Bluetooth => (
                format!(
                    "{}. {use_cable}",
                    tr("Connected by Bluetooth", "Conectado por Bluetooth")
                ),
                None,
            ),
            Status::NoPermission => (
                tr(
                    "No access to the keyboard. A system file is missing.",
                    "Sem acesso ao teclado. Falta um arquivo do sistema.",
                )
                .to_owned(),
                Some((
                    tr("See Instructions", "Ver instruções"),
                    "win.permission-help",
                )),
            ),
            Status::Failed(error) => (
                read_failure(error).to_owned(),
                Some((tr("Try Again", "Tentar novamente"), "win.retry")),
            ),
            Status::Unrecognized(_) => (
                tr(
                    "This keyboard is not a supported F75. Nothing was changed on it",
                    "Este teclado não é um F75 compatível. Nada foi alterado nele",
                )
                .to_owned(),
                Some((tr("Details", "Detalhes"), "win.keyboard")),
            ),
            Status::Ready(_)
                if self
                    .revision
                    .borrow()
                    .as_ref()
                    .is_some_and(|revision| !revision.known) =>
            {
                (
                    tr(
                        "Revision not tested: limited effects",
                        "Revisão não testada: efeitos limitados",
                    )
                    .to_owned(),
                    Some((tr("Details", "Detalhes"), "win.keyboard")),
                )
            }
            // Dura pouco: aparece só na linha do teclado.
            Status::Reading
            | Status::Ready(_)
            | Status::ApplyFailed(_)
            | Status::Revision(_)
            | Status::States(_) => {
                self.connection.set_revealed(false);
                return;
            }
        };
        self.connection.set_title(&title);
        self.connection
            .set_button_label(button.map(|(label, _)| label));
        self.connection
            .set_action_name(button.map(|(_, action)| action));
        self.connection.set_revealed(true);
    }

    /// Em janelas médias, as abas descem para a barra de baixo, e o título fica
    /// no lugar delas. Nas estreitas, o título também sai, para caberem Descartar
    /// e Aplicar. Se ainda assim não couberem, eles descem para uma barra que só
    /// aparece com ajustes pendentes.
    fn breakpoints(&self) -> [adw::Breakpoint; 3] {
        let breakpoint = |condition: &str, title: bool| {
            let breakpoint = adw::Breakpoint::new(
                adw::BreakpointCondition::parse(condition).expect("condição válida"),
            );
            breakpoint.add_setter(&self.switcher, "visible", Some(&false.to_value()));
            breakpoint.add_setter(&self.title, "visible", Some(&title.to_value()));
            breakpoint.add_setter(&self.switcher_bar, "reveal", Some(&true.to_value()));
            breakpoint
        };
        let medium = breakpoint(TABS_BELOW, true);
        let narrow = breakpoint(NARROW, false);
        // Sem os botões em cima, o título volta a caber.
        let tiny = breakpoint(ACTIONS_BELOW, true);
        for actions in &self.top_actions {
            tiny.add_setter(actions, "visible", Some(&false.to_value()));
        }
        tiny.add_setter(&self.bottom_actions, "visible", Some(&true.to_value()));
        [medium, narrow, tiny]
    }

    /// Mantém os controles no lugar, para não perder o foco a cada atualização.
    fn set_child(&self, child: &gtk::Widget) {
        if self.toasts.child().as_ref() != Some(child) {
            self.toasts.set_child(Some(child));
        }
    }
}

/// Cria a janela sem mostrá-la. Com `hidden`, a cor do sistema é aplicada na
/// primeira leitura, porque não há ninguém para clicar em "Aplicar".
pub fn build(app: &adw::Application, hidden: bool) -> adw::ApplicationWindow {
    let preferences = Preferences::load();
    let worker = Worker::start(
        preferences.reaction(),
        |status| {
            glib::idle_add_once(move || {
                CONTENT.with(|content| {
                    if let Some(content) = content.get() {
                        content.show(&status);
                    }
                });
            });
        },
        |frame| {
            glib::idle_add_once(move || {
                CONTENT.with(|content| {
                    if let Some(content) = content.get() {
                        content.show_live(frame);
                    }
                });
            });
        },
    );

    let changes = worker.clone();
    let content = Content::new(preferences.clone(), move |change| changes.apply(change));
    content.sync_due.set(hidden);
    content.show(&Status::Reading);

    let reaction_accent = worker.clone();
    let accent = AccentWatcher::start(move |accent| {
        if let Some(color) = accent.color() {
            reaction_accent.set_accent(color);
        }
        glib::idle_add_once(move || {
            CONTENT.with(|content| {
                if let Some(content) = content.get() {
                    content.set_accent(accent);
                }
            });
        });
    });
    ACCENT.with(|slot| {
        let _ = slot.set(accent);
    });

    // Escolhas da reação mudadas pela interface ou por fora, como pelo `gsettings`.
    let reaction = worker.clone();
    let reacting = Rc::downgrade(&content);
    preferences.connect_reaction(move |settings| {
        let enabled = settings.activation.is_enabled();
        reaction.configure(settings);
        if let Some(content) = reacting.upgrade() {
            content.reaction.refresh();
            // Desligada a reação, a cor do sistema volta a ser gravada no teclado.
            if !enabled {
                content.sync_if_due();
            }
        }
    });

    if let Some(updater) = Updater::new(preferences.clone()) {
        content.set_updater(updater);
    }
    let view = content.view();
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("GF75")
        .default_width(480)
        .default_height(700)
        .width_request(MIN_SIZE.0)
        .height_request(MIN_SIZE.1)
        .content(&view)
        .build();
    for breakpoint in content.breakpoints() {
        window.add_breakpoint(breakpoint);
    }
    // Ao iniciar, mesmo sem mostrar a janela, e sempre que ela reaparecer.
    content.check_updates(false);
    let weak = Rc::downgrade(&content);
    window.connect_map(move |_| {
        if let Some(content) = weak.upgrade() {
            content.check_updates(false);
        }
    });
    let apply = content.controls.apply_action.clone();
    let discard = content.controls.discard_action.clone();
    CONTENT.with(|slot| {
        let _ = slot.set(content);
    });
    WORKER.with(|slot| {
        let _ = slot.set(worker.clone());
    });

    keep_in_background(&window, preferences.clone(), |window| {
        let window = window.downgrade();
        hold_quit(move || {
            if let Some(window) = window.upgrade() {
                window.destroy();
            }
        })
    });

    let refresh = worker.clone();
    let reread = worker.clone();
    window.connect_is_active_notify(move |window| {
        if window.is_active() {
            refresh.refresh();
        }
    });
    window.add_action(&apply);
    window.add_action(&discard);
    window.add_action_entries([
        gio::ActionEntry::builder("retry")
            .activate(move |_, _, _| worker.retry())
            .build(),
        gio::ActionEntry::builder("preferences")
            .activate(move |window: &adw::ApplicationWindow, _, _| {
                preferences_dialog(&preferences).present(Some(window));
            })
            .build(),
        gio::ActionEntry::builder("refresh")
            .activate(move |_, _, _| reread.refresh())
            .build(),
        gio::ActionEntry::builder("keyboard")
            .activate(|window: &adw::ApplicationWindow, _, _| {
                CONTENT.with(|content| {
                    if let Some(content) = content.get() {
                        content.open_details(window);
                    }
                });
            })
            .build(),
        gio::ActionEntry::builder("check-updates")
            .activate(|_, _, _| {
                CONTENT.with(|content| {
                    if let Some(content) = content.get() {
                        content.check_updates(true);
                    }
                });
            })
            .build(),
        gio::ActionEntry::builder("news")
            .activate(|_, _, _| {
                CONTENT.with(|content| {
                    if let Some(content) = content.get() {
                        content.open_news();
                    }
                });
            })
            .build(),
        gio::ActionEntry::builder("report-revision")
            .activate(|window: &adw::ApplicationWindow, _, _| {
                gtk::UriLauncher::new(&format!("{HELP}{}", tr(REPORT.0, REPORT.1))).launch(
                    Some(window),
                    gio::Cancellable::NONE,
                    |_| {},
                );
            })
            .build(),
        gio::ActionEntry::builder("shortcuts")
            .activate(|window: &adw::ApplicationWindow, _, _| {
                shortcuts_window(window).present();
            })
            .build(),
        gio::ActionEntry::builder("about")
            .activate(|window: &adw::ApplicationWindow, _, _| {
                about_dialog().present(Some(window));
            })
            .build(),
        gio::ActionEntry::builder("permission-help")
            .activate(|window: &adw::ApplicationWindow, _, _| {
                gtk::UriLauncher::new(&format!(
                    "{HELP}{}",
                    if is_portuguese() {
                        "#acesso-ao-teclado"
                    } else {
                        "#keyboard-access"
                    }
                ))
                .launch(Some(window), gio::Cancellable::NONE, |_| {});
            })
            .build(),
    ]);
    window
}

/// Ação que encerra o app: pelo menu, por Ctrl+Q ou pela lista de apps em segundo
/// plano do sistema.
pub fn add_quit(app: &adw::Application) {
    app.add_action_entries([gio::ActionEntry::builder("quit")
        .activate(|app: &adw::Application, _, _| {
            let confirmed = app.clone();
            if !hold_quit(move || confirmed.quit()) {
                app.quit();
            }
        })
        .build()]);
}

/// Segura o encerramento: recusa durante uma gravação e, com ajustes não
/// aplicados, pergunta antes. Devolve `true` se o app não deve encerrar agora;
/// `quit` é chamada se o usuário confirmar o descarte.
pub fn hold_quit(quit: impl Fn() + 'static) -> bool {
    if refuse_while_writing() {
        return true;
    }
    CONTENT.with(|content| {
        content
            .get()
            .filter(|content| content.controls.has_edits())
            .map(|content| content.confirm_discard(quit))
            .is_some()
    })
}

/// Com uma gravação pendente ou em andamento, avisa na janela e devolve `true`:
/// o app não deve encerrar no meio dela.
fn refuse_while_writing() -> bool {
    let writing = WORKER.with(|worker| worker.get().is_some_and(Worker::is_writing));
    if writing {
        CONTENT.with(|content| {
            if let Some(content) = content.get() {
                content.warn_writing();
            }
        });
    }
    writing
}

/// Se o sistema encerrar o app mesmo assim, espera a gravação por alguns segundos.
pub fn finish() {
    WORKER.with(|worker| {
        if let Some(worker) = worker.get() {
            worker.finish();
        }
    });
}

/// Com a opção ligada, fechar só esconde a janela, e a sincronização continua.
/// Desligada, fechar encerra o app, o que `hold` pode impedir.
fn keep_in_background(
    window: &adw::ApplicationWindow,
    preferences: Preferences,
    hold: impl Fn(&adw::ApplicationWindow) -> bool + 'static,
) {
    window.connect_close_request(move |window| {
        if preferences.background() {
            window.set_visible(false);
            glib::Propagation::Stop
        } else if hold(window) {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
}

/// Atalhos do app, na janela padrão do GTK.
///
/// Ela está descontinuada desde o GTK 4.18, mas a substituta exige a libadwaita
/// 1.8, mais nova que a mínima. A troca está na issue #83.
#[allow(deprecated)]
fn shortcuts_window(parent: &impl IsA<gtk::Window>) -> gtk::ShortcutsWindow {
    let shortcuts = [
        ("<Control>s", tr("Apply Changes", "Aplicar ajustes")),
        ("F10", tr("Main Menu", "Menu principal")),
        ("<Control>comma", tr("Preferences", "Preferências")),
        (
            "<Control>question",
            tr("Keyboard Shortcuts", "Atalhos de teclado"),
        ),
        ("<Control>w", tr("Close Window", "Fechar janela")),
        ("<Control>q", tr("Quit", "Encerrar")),
    ];
    let items: String = shortcuts
        .iter()
        .map(|(accelerator, title)| {
            format!(
                r#"<child><object class="GtkShortcutsShortcut">
                     <property name="accelerator">{}</property>
                     <property name="title">{}</property>
                   </object></child>"#,
                glib::markup_escape_text(accelerator),
                glib::markup_escape_text(title),
            )
        })
        .collect();
    let ui = format!(
        r#"<interface>
             <object class="GtkShortcutsWindow" id="window">
               <property name="modal">true</property>
               <child><object class="GtkShortcutsSection">
                 <child><object class="GtkShortcutsGroup">
                   <property name="title">{}</property>
                   {items}
                 </object></child>
               </object></child>
             </object>
           </interface>"#,
        glib::markup_escape_text(tr("General", "Geral")),
    );
    let window: gtk::ShortcutsWindow = gtk::Builder::from_string(&ui)
        .object("window")
        .expect("janela de atalhos");
    window.set_transient_for(Some(parent));
    window
}

#[cfg(test)]
mod tests;
