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

/// Telas sem controles, para quando o teclado não está pronto.
#[cfg(test)]
mod tests {
    use std::time::Instant;

    use gf75_core::{Effect, Lighting, Mismatch, Mode, Rgb, Settings, Style};

    use super::*;

    fn check_last_choice() {
        let blue = Rgb::new(0x35, 0x84, 0xe4);
        let yellow = Rgb::new(0xff, 0xff, 0);
        let red = Rgb::new(0xff, 0, 0);
        let ready = |color| {
            Status::Ready(Lighting {
                mode: Mode::Fixed,
                color: Some(color),
                brightness: 9,
                custom_slot: red,
                effects: Default::default(),
            })
        };
        let choice = Change {
            style: Some(Style::Fixed),
            color: Some(blue),
            ..Change::default()
        };
        let open = || {
            let (preferences, _) = crate::settings::tests::in_memory();
            preferences.save_choice(&choice);
            let applied = Rc::new(Cell::new(None));
            let record = applied.clone();
            let content = Content::new(preferences, move |change| record.set(Some(change)));
            (content, applied)
        };

        // Teclado igual à última escolha: nada a oferecer, nem depois.
        let (content, _) = open();
        content.show(&ready(blue));
        assert!(!content.offer.is_revealed());
        content.show(&ready(yellow));
        assert!(!content.controls.has_edits());

        // Diferente: fica pronta, mas só é enviada pelo clique.
        let (content, applied) = open();
        content.show(&Status::Reading);
        content.show(&ready(yellow));
        assert!(content.offer.is_revealed());
        assert_eq!(applied.get(), None);

        // Encerrar com ela pendente pergunta antes; só "Descartar" encerra.
        let quit = Rc::new(Cell::new(0));
        for (response, expected) in [("cancel", 0), ("discard", 1)] {
            let count = quit.clone();
            let dialog = content.confirm_discard(move || count.set(count.get() + 1));
            dialog.emit_by_name::<()>("response", &[&response]);
            assert_eq!(quit.get(), expected, "{response}");
        }

        content.controls.apply_action.activate(None);
        assert_eq!(applied.get(), Some(choice));
        // Só o sucesso é anunciado, e uma vez.
        content.show(&Status::ApplyFailed(Error::Hid("falha".into())));
        content.show(&ready(yellow));
        assert!(content.announced.borrow().is_empty());
        content.controls.apply_action.activate(None);
        content.show(&ready(blue));
        content.show(&ready(blue));
        assert_eq!(content.announced.borrow().len(), 1);
        assert!(!content.offer.is_revealed());

        // "Manter atual" descarta e esquece.
        let (content, applied) = open();
        content.show(&ready(yellow));
        content.offer.emit_by_name::<()>("button-clicked", &[]);
        assert!(!content.controls.has_edits());
        assert!(!content.offer.is_revealed());
        assert_eq!(content.preferences.choice(), Change::default());
        assert_eq!(applied.get(), None);

        // "Descartar" também volta ao teclado e esquece a última escolha.
        let (content, applied) = open();
        content.show(&ready(yellow));
        content.controls.discard_action.activate(None);
        assert!(!content.controls.has_edits());
        assert!(!content.offer.is_revealed());
        assert_eq!(content.preferences.choice(), Change::default());
        assert_eq!(applied.get(), None);

        // Com a cor do sistema ligada, ela vale no lugar da última cor.
        let (preferences, _) = crate::settings::tests::in_memory();
        preferences.save_choice(&choice);
        preferences.set_sync(true);
        let content = Content::new(preferences, |_| {});
        content.show(&ready(yellow));
        assert!(content.offer.is_revealed());
        content.set_accent(Accent::Available(yellow));
        assert!(!content.controls.has_edits());
        assert!(!content.offer.is_revealed());
        assert!(content.preferences.sync());
    }

    fn check_offline() {
        let blue = Rgb::new(0x35, 0x84, 0xe4);
        let lighting = Lighting {
            mode: Mode::Fixed,
            color: Some(blue),
            brightness: 9,
            custom_slot: blue,
            effects: Default::default(),
        };
        let open = |preferences: crate::settings::Preferences| {
            let sent = Rc::new(Cell::new(0));
            let record = sent.clone();
            let content = Content::new(preferences, move |_| record.set(record.get() + 1));
            (content, sent)
        };

        // Sem o teclado, os controles e a prévia aparecem no lugar de uma página.
        let (preferences, _) = crate::settings::tests::in_memory();
        let (content, sent) = open(preferences.clone());
        let page = content.stack.clone().upcast::<gtk::Widget>();
        for status in [
            Status::Reading,
            Status::Disconnected,
            Status::Receiver,
            Status::Bluetooth,
            Status::NoPermission,
            Status::Unrecognized(Mismatch::Descriptor),
            Status::Failed(Error::Ambiguous(2)),
        ] {
            content.show(&status);
            assert_eq!(content.toasts.child(), Some(page.clone()), "{status:?}");
            // A leitura dura pouco e aparece só na linha do teclado.
            let reading = status == Status::Reading;
            assert_eq!(content.connection.is_revealed(), !reading, "{status:?}");
            assert_eq!(content.connection.title().is_empty(), reading);
            assert_eq!(content.controls.keyboard_subtitle().ends_with('…'), reading);
            assert!(content.controls.apply.is_visible());
            assert_eq!(
                content.controls.reset.is_visible(),
                matches!(status, Status::Failed(_)),
                "{status:?}"
            );
        }
        let action = |status| {
            content.show(&status);
            content
                .connection
                .action_name()
                .map(|name| name.to_string())
        };
        assert_eq!(
            action(Status::NoPermission).as_deref(),
            Some("win.permission-help")
        );
        assert_eq!(
            action(Status::Failed(Error::Ambiguous(2))).as_deref(),
            Some("win.retry")
        );
        assert_eq!(
            action(Status::Unrecognized(Mismatch::Descriptor)).as_deref(),
            Some("win.keyboard")
        );
        assert_eq!(action(Status::Bluetooth), None);

        // Ajustes feitos sem o teclado esperam o cabo para serem aplicados.
        content.show(&Status::Disconnected);
        content.controls.offer(Change {
            brightness: Some(3),
            ..Change::default()
        });
        assert!(content.controls.has_edits());
        assert!(!content.controls.apply_action.is_enabled());
        content.controls.apply_action.activate(None);
        assert_eq!(sent.get(), 0, "nada é enviado sem o cabo");
        content.show(&Status::Ready(lighting));
        assert!(!content.connection.is_revealed());
        assert!(!content.offer.is_revealed(), "não são da última escolha");
        assert!(content.controls.has_edits() && content.controls.apply_action.is_enabled());
        assert_eq!(content.preferences.last_lighting(), Some(lighting));

        // Abrir de novo mostra o último estado lido, sem o teclado.
        let (content, _) = open(preferences);
        content.show(&Status::Disconnected);
        assert!(!content.controls.has_edits());
        assert_eq!(content.controls.preview_lighting(), Some(lighting));
    }

    fn untested() -> Status {
        Status::Revision(Some(Revision {
            usb: Some("1200".into()),
            ..Revision::default()
        }))
    }

    fn check_untested() {
        let blue = Rgb::new(0x35, 0x84, 0xe4);
        let red = Rgb::new(0xff, 0, 0);
        let lighting = |mode| Lighting {
            mode,
            color: Some(red),
            brightness: 9,
            custom_slot: red,
            effects: Default::default(),
        };
        // A última escolha com um efeito não é oferecida, e a reação ligada não
        // segura a cor do sistema.
        let (preferences, _) = crate::settings::tests::in_memory();
        preferences.save_choice(&Change {
            power: Some(true),
            style: Effect::new(6).map(Style::Effect),
            ..Change::default()
        });
        preferences.set_activation(gf75_core::Activation::Always);
        preferences.set_sync(true);
        let sent = Rc::new(RefCell::new(Vec::new()));
        let record = sent.clone();
        let content = Content::new(preferences, move |change: Change| {
            record.borrow_mut().push(change);
        });
        content.show(&untested());
        content.show(&Status::Reading);
        content.show(&Status::Ready(lighting(Mode::Fixed)));
        assert!(!content.controls.has_edits() && !content.offer.is_revealed());
        assert!(!content.reaction.is_supported());
        assert!(content.connection.is_revealed());
        assert_eq!(
            content.connection.action_name().as_deref(),
            Some("win.keyboard")
        );
        assert!(content.controls.preview_lighting().is_some());
        content.set_accent(Accent::Available(red));
        content.set_accent(Accent::Available(blue));
        wait(SYNC_DELAY * 2);
        assert_eq!(
            sent.take(),
            [Change {
                style: Some(Style::Fixed),
                color: Some(blue),
                ..Change::default()
            }]
        );

        // Sem o cabo, a prévia volta a mostrar tudo.
        content.show(&Status::Disconnected);
        assert!(content.reaction.is_supported());
        assert!(content.revision.borrow().is_none());

        // Na revisão testada, não há aviso.
        content.show(&Status::Revision(Some(Revision {
            known: true,
            features: Features {
                effects: true,
                direct: true,
            },
            ..Revision::default()
        })));
        content.show(&Status::Ready(lighting(Mode::Fixed)));
        assert!(!content.connection.is_revealed());
    }

    fn check_details() {
        let (preferences, _) = crate::settings::tests::in_memory();
        let content = Content::new(preferences, |_| {});
        let window = adw::Window::builder().content(&content.view()).build();
        let refreshed = Rc::new(Cell::new(0));
        let count = refreshed.clone();
        let action = gio::SimpleAction::new("refresh", None);
        action.connect_activate(move |_, _| count.set(count.get() + 1));
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&action);
        window.insert_action_group("win", Some(&actions));
        window.present();
        let states = |system| {
            Status::States(States {
                system: Some(system),
                ..States::default()
            })
        };
        let live = Frame::off(&gf75_core::Layout::f75(), gf75_core::Accuracy::Exact);
        content.show(&states(gf75_core::System::Mac));
        content.show(&Status::Ready(Lighting::fallback()));

        // Aberta com a reação nos LEDs, não oferece atualizar.
        content.show_live(Some(live));
        content.open_details(&window);
        wait(Duration::from_millis(300));
        let check =
            |check: &dyn Fn(&DetailsDialog)| check(content.details.borrow().as_ref().unwrap());
        check(&|details| {
            assert!(!details.refresh.is_sensitive());
            assert_eq!(details.system.subtitle().as_deref(), Some("Mac"));
        });
        content.show_live(None);
        check(&|details| {
            assert!(details.refresh.is_sensitive());
            details.refresh.emit_clicked();
        });
        assert_eq!(refreshed.get(), 1);

        // Acompanha uma troca, e some sem o cabo.
        content.show(&states(gf75_core::System::Android));
        content.show(&Status::Ready(Lighting::fallback()));
        check(&|details| assert_eq!(details.system.subtitle().as_deref(), Some("Android")));
        content.show(&Status::Disconnected);
        check(&|details| assert!(!details.system.is_visible()));

        // Uma falha ao aplicar continua disponível para copiar depois da releitura.
        content.show(&Status::ApplyFailed(Error::Hid("sem resposta".into())));
        content.show(&Status::Ready(Lighting::fallback()));
        check(&|details| assert!(details.copied().contains("sem resposta")));
        window.close();
    }

    /// Tudo o que é interativo é alcançado com Tab; a prévia, que só mostra, não.
    fn check_focus() {
        let (preferences, _) = crate::settings::tests::in_memory();
        let content = Content::new(preferences, |_| {});
        content.set_accent(Accent::Available(Rgb::new(0x35, 0x84, 0xe4)));
        content.show(&Status::NoPermission);
        content.controls.offer(Change {
            brightness: Some(3),
            ..Change::default()
        });
        let window = adw::Window::builder()
            .default_width(480)
            .default_height(700)
            .width_request(MIN_SIZE.0)
            .height_request(MIN_SIZE.1)
            .content(&content.view())
            .build();
        // A janela real tem a ação; sem ela, o botão do aviso fica desativado.
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&gio::SimpleAction::new("permission-help", None));
        actions.add_action(&content.controls.apply_action);
        actions.add_action(&content.controls.discard_action);
        window.insert_action_group("win", Some(&actions));
        // Os mesmos da janela real, que dependem do tamanho mínimo dela.
        for breakpoint in content.breakpoints() {
            window.add_breakpoint(breakpoint);
        }
        window.present();
        // Ao aplicar um breakpoint, a libadwaita oculta o conteúdo até o quadro
        // seguinte, e o foco se perde.
        wait_until("a janela se adaptar à largura", || {
            content.switcher_bar.reveals() && content.controls.page.is_mapped()
        });
        // Em uma janela inativa, as listas não passam o foco adiante.
        wait_until("a janela ficar ativa", || window.is_active());

        let mut reached: Vec<gtk::Widget> = Vec::new();
        for _ in 0..200 {
            window.child_focus(gtk::DirectionType::TabForward);
            // Como entre duas teclas: sem isso, o foco não avança.
            wait(Duration::from_millis(20));
            let Some(focus) = gtk::prelude::GtkWindowExt::focus(&window) else {
                continue;
            };
            if reached.len() > 1 && reached.first() == Some(&focus) {
                break;
            }
            if !reached.contains(&focus) {
                reached.push(focus);
            }
        }
        let inside = |widget: &gtk::Widget| {
            reached
                .iter()
                .any(|focus| focus == widget || focus.is_ancestor(widget))
        };
        let controls = &content.controls;
        assert!(inside(controls.discard.upcast_ref()), "Descartar");
        assert!(
            !inside(controls.apply.upcast_ref()),
            "Aplicar desativado fica fora"
        );
        assert!(inside(content.connection.upcast_ref()), "botão do aviso");
        // Liga/desliga, efeito, cor do sistema, 10 cores, outra cor e brilho.
        let in_page = reached
            .iter()
            .filter(|focus| focus.is_ancestor(&controls.page))
            .count();
        assert!(in_page >= 15, "só {in_page} controles alcançados");
        // Uma parada por controle: a linha que o contém não recebe foco.
        for focus in &reached {
            assert!(
                !reached.iter().any(|other| other.is_ancestor(focus)),
                "{focus:?} fica dentro de outra parada"
            );
        }
        assert!(
            reached
                .iter()
                .all(|focus| focus.type_()
                    != crate::keyboard_preview::KeyboardPreview::static_type()),
            "a prévia não recebe foco"
        );
        window.close();
    }

    /// Aplicar e descartar devolvem o foco ao controle de antes, mesmo que tenham
    /// sido acionados pelos botões, que somem ou ficam desativados.
    fn check_focus_return() {
        let blue = Rgb::new(0x35, 0x84, 0xe4);
        let ready = |brightness| {
            Status::Ready(Lighting {
                mode: Mode::Fixed,
                color: Some(blue),
                brightness,
                custom_slot: blue,
                effects: Default::default(),
            })
        };
        let (preferences, _) = crate::settings::tests::in_memory();
        let content = Content::new(preferences, |_| {});
        let controls = &content.controls;
        let window = adw::Window::builder()
            .default_width(700)
            .default_height(700)
            .content(&content.view())
            .build();
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&controls.apply_action);
        actions.add_action(&controls.discard_action);
        window.insert_action_group("win", Some(&actions));
        content.show(&ready(9));
        window.present();
        wait_until("a página aparecer", || controls.page.is_mapped());
        wait(Duration::from_millis(200));

        let focus = || gtk::prelude::GtkWindowExt::focus(&window);
        let edit = || {
            controls.offer(Change {
                brightness: Some(3),
                ..Change::default()
            });
            wait(Duration::from_millis(100));
            assert!(controls.apply.is_sensitive() && controls.discard.is_sensitive());
        };
        assert!(controls.page.child_focus(gtk::DirectionType::TabForward));
        controls.page.child_focus(gtk::DirectionType::TabForward);
        let before = focus().expect("um controle em foco");
        assert!(before.is_ancestor(&controls.page));

        // Pelo atalho, com o foco no controle, e pelo botão. A gravação pode dar
        // certo, falhar ou ser interrompida pela desconexão.
        for by_button in [false, true] {
            for end in [ready(3), ready(9), Status::Disconnected] {
                let case = format!("{end:?}, botão: {by_button}");
                content.show(&ready(9));
                edit();
                if by_button {
                    assert!(controls.apply.grab_focus());
                    controls.apply.emit_clicked();
                } else {
                    controls.apply_action.activate(None);
                }
                wait(Duration::from_millis(100));
                assert!(!controls.apply.is_sensitive() && !controls.discard.is_sensitive());
                content.show(&end);
                wait(Duration::from_millis(200));
                assert_eq!(focus().as_ref(), Some(&before), "aplicar: {case}");
            }
            content.show(&ready(9));
            edit();
            if by_button {
                assert!(controls.discard.grab_focus());
                controls.discard.emit_clicked();
            } else {
                controls.discard_action.activate(None);
            }
            wait(Duration::from_millis(200));
            assert!(!controls.has_edits());
            assert_eq!(focus().as_ref(), Some(&before), "descartar: {by_button}");
        }

        // Quem foi para outro lugar durante a gravação continua lá.
        edit();
        controls.apply_action.activate(None);
        assert!(content.menu_button.grab_focus());
        let moved = focus();
        content.show(&ready(3));
        wait(Duration::from_millis(200));
        assert_eq!(focus(), moved);
        assert_ne!(moved.as_ref(), Some(&before));
        window.close();
    }

    /// No menor tamanho, com texto normal e a 150%, nada passa da janela, e
    /// Descartar e Aplicar aparecem em um lugar só.
    fn check_sizes() {
        let settings = gtk::Settings::default().unwrap();
        let normal = settings.gtk_xft_dpi();
        for (scale, below) in [(100, false), (150, true)] {
            settings.set_gtk_xft_dpi(normal * scale / 100);
            for page in ["lighting", "reaction"] {
                let case = format!("{page} a {scale}%");
                let (preferences, _) = crate::settings::tests::in_memory();
                preferences.set_activation(gf75_core::Activation::Media);
                preferences.set_source_kind(crate::settings::SourceKind::Gradient);
                let content = Content::new(preferences, |_| {});
                content.show(&Status::NoPermission);
                content.stack.set_visible_child_name(page);
                let view = content.view();
                let window = adw::Window::builder()
                    .default_width(MIN_SIZE.0)
                    .default_height(MIN_SIZE.1)
                    .width_request(MIN_SIZE.0)
                    .height_request(MIN_SIZE.1)
                    .content(&view)
                    .build();
                for breakpoint in content.breakpoints() {
                    window.add_breakpoint(breakpoint);
                }
                window.present();
                wait_until("a janela se adaptar à largura", || {
                    content.switcher_bar.reveals() && content.stack.is_mapped()
                });
                assert_eq!((window.width(), window.height()), MIN_SIZE, "{case}");

                // Sem ajustes, a barra de baixo não ocupa espaço.
                let bar = content.bottom_actions.first_child().unwrap();
                let bar = bar.downcast::<gtk::ActionBar>().unwrap();
                assert!(!bar.is_revealed(), "{case}");
                content.controls.offer(Change {
                    style: Effect::new(6).map(Style::Effect),
                    brightness: Some(3),
                    ..Change::default()
                });
                wait(Duration::from_millis(400));
                assert_eq!(bar.is_mapped() && bar.is_revealed(), below, "{case}");
                assert_eq!(content.controls.apply.is_mapped(), !below, "{case}");
                assert_eq!(content.controls.discard.is_mapped(), !below, "{case}");

                let (width, ..) = view.measure(gtk::Orientation::Horizontal, -1);
                let (height, ..) = view.measure(gtk::Orientation::Vertical, MIN_SIZE.0);
                assert!(width <= MIN_SIZE.0, "{case}: {width} px de largura");
                assert!(height <= MIN_SIZE.1, "{case}: {height} px de altura");
                window.close();
            }
        }
        settings.set_gtk_xft_dpi(normal);
    }

    /// Qualquer que seja o ambiente desta sessão, a situação dele chega logo.
    fn check_portal() {
        let (sender, accents) = std::sync::mpsc::channel();
        let _watcher = AccentWatcher::start(move |accent| {
            let _ = sender.send(accent);
        });
        let accent = accents.recv_timeout(Duration::from_secs(5)).unwrap();
        eprintln!("cor de destaque: {accent:?}");
        assert_ne!(accent, Accent::Checking);
    }

    fn check_sync() {
        let blue = Rgb::new(0x35, 0x84, 0xe4);
        let orange = Rgb::new(0xed, 0x5b, 0x00);
        let green = Rgb::new(0x3a, 0x94, 0x4a);
        let ready = |color| {
            Status::Ready(Lighting {
                mode: Mode::Fixed,
                color: Some(color),
                brightness: 9,
                custom_slot: color,
                effects: Default::default(),
            })
        };
        let open = |synced| {
            let (preferences, _) = crate::settings::tests::in_memory();
            preferences.set_sync(synced);
            let applied = Rc::new(RefCell::new(Vec::new()));
            let record = applied.clone();
            let content = Content::new(preferences, move |change: Change| {
                record.borrow_mut().push(change.color.unwrap());
            });
            (content, applied)
        };

        // Ao abrir, a cor só é oferecida. Trocas seguidas geram um só envio.
        let (content, applied) = open(true);
        content.show(&ready(blue));
        content.set_accent(Accent::Available(orange));
        wait(SYNC_DELAY * 2);
        assert_eq!(applied.take(), []);
        assert!(content.controls.has_edits());
        for color in [blue, orange, green] {
            content.set_accent(Accent::Available(color));
            // Uma releitura no meio não antecipa o envio.
            content.show(&ready(blue));
        }
        assert_eq!(applied.take(), []);
        wait(SYNC_DELAY * 2);
        assert_eq!(applied.take(), [green]);

        // Se falhar, não insiste sozinho.
        content.show(&Status::ApplyFailed(Error::Hid("falha".into())));
        content.show(&ready(blue));
        content.show(&ready(blue));
        assert_eq!(applied.take(), []);

        // Reconectar aplica uma vez, e só se a cor for outra.
        content.show(&Status::Disconnected);
        content.show(&Status::Reading);
        content.show(&ready(blue));
        content.show(&ready(blue));
        assert_eq!(applied.take(), [green]);
        content.show(&Status::Bluetooth);
        content.show(&ready(green));
        assert_eq!(applied.take(), []);

        // Uma troca com o teclado desconectado vale ao reconectar.
        content.show(&Status::Disconnected);
        content.set_accent(Accent::Available(orange));
        wait(SYNC_DELAY * 2);
        assert_eq!(applied.take(), []);
        content.show(&ready(green));
        assert_eq!(applied.take(), [orange]);

        // Conectar antes de o portal responder também funciona.
        let (content, applied) = open(true);
        content.show(&Status::Disconnected);
        content.show(&ready(blue));
        assert_eq!(applied.take(), []);
        content.set_accent(Accent::Available(green));
        assert_eq!(applied.take(), [green]);

        // Iniciado sem janela, aplica já na primeira leitura.
        let (content, applied) = open(true);
        content.sync_due.set(true);
        content.show(&Status::Reading);
        content.set_accent(Accent::Available(green));
        content.show(&ready(blue));
        assert_eq!(applied.take(), [green]);

        // Com a opção desligada, nada é enviado.
        let (content, applied) = open(false);
        content.sync_due.set(true);
        content.show(&ready(blue));
        for color in [green, orange] {
            content.set_accent(Accent::Available(color));
        }
        wait(SYNC_DELAY * 2);
        content.show(&Status::Disconnected);
        content.show(&ready(blue));
        assert_eq!(applied.take(), []);
        assert!(!content.controls.has_edits());

        // A cor do sistema vai sozinha, sem levar os ajustes pendentes.
        let (preferences, _) = crate::settings::tests::in_memory();
        preferences.set_sync(true);
        let sent = Rc::new(RefCell::new(Vec::new()));
        let record = sent.clone();
        let content = Content::new(preferences, move |change: Change| {
            record.borrow_mut().push(change);
        });
        content.show(&ready(blue));
        content.set_accent(Accent::Available(blue));
        content.controls.offer(Change {
            brightness: Some(2),
            ..Change::default()
        });
        content.set_accent(Accent::Available(green));
        wait(SYNC_DELAY * 2);
        assert_eq!(
            sent.take(),
            [Change {
                style: Some(Style::Fixed),
                color: Some(green),
                ..Change::default()
            }]
        );
        content.show(&ready(green));
        assert!(content.controls.has_edits(), "o ajuste continua pendente");
    }

    fn check_loss() {
        let blue = Rgb::new(0x35, 0x84, 0xe4);
        let green = Rgb::new(0x3a, 0x94, 0x4a);
        let ready = |color| {
            Status::Ready(Lighting {
                mode: Mode::Fixed,
                color: Some(color),
                brightness: 9,
                custom_slot: color,
                effects: Default::default(),
            })
        };
        let open = |synced| {
            let (preferences, _) = crate::settings::tests::in_memory();
            preferences.set_sync(synced);
            let applied = Rc::new(RefCell::new(Vec::new()));
            let record = applied.clone();
            let content = Content::new(preferences, move |change: Change| {
                record.borrow_mut().push(change.color);
            });
            let window = adw::Window::builder().content(&content.view()).build();
            content.show(&ready(blue));
            (content, applied, window)
        };
        let warned = |content: &Content| content.loss.borrow().is_some();

        // Nada é gravado quando a cor some, e o aviso aparece uma vez.
        let (content, applied, window) = open(true);
        window.present();
        wait(Duration::from_millis(200));
        content.set_accent(Accent::Unsupported);
        assert!(!warned(&content), "sem cor desde o início não é perda");
        content.set_accent(Accent::Available(blue));
        content.set_accent(Accent::Unset);
        assert!(warned(&content));
        content.loss.take().unwrap().dismiss();
        content.set_accent(Accent::NoPortal);
        assert!(!warned(&content), "a mesma perda só é avisada uma vez");
        wait(SYNC_DELAY * 2);
        assert_eq!(applied.take(), []);
        assert!(content.preferences.sync() && !content.controls.has_edits());

        // De volta, a sincronização continua, e o aviso que restar sai da tela.
        content.set_accent(Accent::Available(green));
        wait(SYNC_DELAY * 2);
        assert_eq!(applied.take(), [Some(green)]);
        content.show(&ready(green));
        content.set_accent(Accent::Unset);
        assert!(warned(&content));
        content.set_accent(Accent::Available(green));
        assert!(!warned(&content));
        wait(SYNC_DELAY * 2);
        assert_eq!(applied.take(), [], "a mesma cor não é gravada de novo");

        // Uma troca que some antes do envio não é gravada.
        content.set_accent(Accent::Available(blue));
        content.set_accent(Accent::Unset);
        wait(SYNC_DELAY * 2);
        assert_eq!(applied.take(), []);
        window.close();

        // Com a janela fechada, o aviso espera a próxima abertura.
        let (content, _, window) = open(true);
        content.set_accent(Accent::Available(blue));
        content.set_accent(Accent::Unset);
        assert!(!warned(&content));
        window.present();
        wait(Duration::from_millis(200));
        assert!(warned(&content));
        window.close();

        // Se a cor voltar antes disso, não há o que avisar.
        let (content, _, window) = open(true);
        content.set_accent(Accent::Available(blue));
        content.set_accent(Accent::Unset);
        content.set_accent(Accent::Available(blue));
        window.present();
        wait(Duration::from_millis(200));
        assert!(!warned(&content));
        window.close();

        // Sem seguir o sistema, não avisa. A reação que o segue avisa também.
        let (content, applied, window) = open(false);
        window.present();
        wait(Duration::from_millis(200));
        content.set_accent(Accent::Available(green));
        content.set_accent(Accent::Unset);
        assert!(!warned(&content));
        content
            .preferences
            .set_activation(gf75_core::Activation::Always);
        content.set_accent(Accent::Available(green));
        content.set_accent(Accent::Unset);
        assert!(warned(&content));

        // Com a reação ligada, a retomada espera ela ser desligada.
        let (content, applied_on, other) = open(true);
        content
            .preferences
            .set_activation(gf75_core::Activation::Always);
        content.set_accent(Accent::Available(blue));
        content.set_accent(Accent::Unset);
        content.set_accent(Accent::Available(green));
        wait(SYNC_DELAY * 2);
        assert_eq!(applied_on.take(), []);
        content
            .preferences
            .set_activation(gf75_core::Activation::Off);
        content.sync_if_due();
        assert_eq!(applied_on.take(), [Some(green)]);
        assert_eq!(applied.take(), []);
        window.close();
        other.close();
    }

    /// Versão nova: aviso, marca no menu, novidades e "Ignorar esta versão".
    fn check_updates() {
        use crate::update::tests::{RESPONSE, offline};
        let action = |content: &Content| {
            content
                .app_items
                .item_attribute_value(UPDATE_ITEM, gio::MENU_ATTRIBUTE_ACTION, None)
                .and_then(|action| action.get::<String>())
        };
        let open = |body: &str| {
            let (preferences, _) = crate::settings::tests::in_memory();
            let content = Content::new(preferences.clone(), |_| {});
            content.set_updater(Rc::new(offline(preferences, body)));
            let window = adw::Window::builder().content(&content.view()).build();
            window.present();
            (content, window)
        };

        // Nada novo: só a opção no menu.
        let (content, window) = open("[]");
        assert!(!content.update.is_revealed());
        assert_eq!(action(&content).as_deref(), Some("win.check-updates"));
        assert!(!content.open_news());
        // Uma falha só aparece para quem pediu a verificação.
        content.check_updates(false);
        content.check_updates(true);
        content.check_updates(true);
        assert!(content.asked.get());
        wait(Duration::from_millis(500));
        assert!(!content.asked.get());
        assert!(content.checking.borrow().is_none());
        assert!(!content.updater.get().unwrap().is_checking());
        window.close();

        // Versão nova: o aviso dá lugar aos do teclado, mas o menu fica marcado.
        let (content, window) = open(RESPONSE);
        let items = content.app_items.n_items();
        content.show(&Status::Disconnected);
        assert!(!content.update.is_revealed());
        assert!(content.menu_button.has_css_class("accent"));
        assert_eq!(action(&content).as_deref(), Some("win.news"));
        content.connection.set_revealed(false);
        assert!(content.update.is_revealed());
        assert!(content.update.title().contains("1.3.0"));
        assert!(content.open_news());

        // Ignorada: tudo volta ao normal, mas a lista ainda pode ser aberta.
        content
            .updater
            .get()
            .unwrap()
            .ignore(&gf75_core::Version::new(1, 3, 0));
        assert!(!content.update.is_revealed());
        assert!(!content.menu_button.has_css_class("accent"));
        assert_eq!(action(&content).as_deref(), Some("win.check-updates"));
        assert_eq!(content.app_items.n_items(), items);
        assert!(content.open_news());
        window.close();
    }

    fn check_background() {
        let (preferences, _) = crate::settings::tests::in_memory();
        let app = adw::Application::builder()
            .application_id(crate::APP_ID)
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let window = adw::ApplicationWindow::builder().application(&app).build();
        let writing = Rc::new(Cell::new(false));
        let busy = writing.clone();
        keep_in_background(&window, preferences.clone(), move |_| busy.get());
        window.present();
        wait(Duration::from_millis(200));

        // Ligada: fechar esconde, e o app reencontra a mesma janela.
        preferences.set_background(true);
        window.close();
        wait(Duration::from_millis(200));
        assert!(!window.is_visible());
        assert_eq!(app.active_window().as_ref(), Some(window.upcast_ref()));
        window.present();
        assert!(window.is_visible());

        // Desligada, mas gravando: a janela continua aberta.
        preferences.set_background(false);
        writing.set(true);
        window.close();
        wait(Duration::from_millis(200));
        assert!(window.is_visible());
        writing.set(false);

        // Desligada: fechar remove a única janela, o que encerra o app.
        window.close();
        wait(Duration::from_millis(200));
        assert!(app.windows().is_empty());
    }

    /// "Encerrar" acompanha a opção de segundo plano, no fim do menu.
    fn check_menu() {
        let (preferences, _) = crate::settings::tests::in_memory();
        let content = Content::new(preferences.clone(), |_| {});
        let window = adw::Window::builder().content(&content.view()).build();
        let actions = || {
            let menu = content.menu_button.menu_model().unwrap();
            let groups = (0..menu.n_items()).map(|group| {
                let items = menu
                    .item_link(group, gio::MENU_LINK_SECTION)
                    .expect("todo item fica em um grupo");
                (0..items.n_items())
                    .map(|item| {
                        items
                            .item_attribute_value(item, gio::MENU_ATTRIBUTE_ACTION, None)
                            .and_then(|action| action.get::<String>())
                            .unwrap()
                    })
                    .collect::<Vec<_>>()
            });
            groups.collect::<Vec<_>>()
        };
        let standard = ["win.preferences", "win.shortcuts", "win.about"];
        preferences.set_background(false);
        let shown = actions();
        assert_eq!(shown[0], ["win.keyboard"]);
        assert_eq!(shown[1], standard);
        assert!(shown[2].is_empty());
        preferences.set_background(true);
        assert_eq!(actions()[1], standard);
        assert_eq!(actions()[2], ["app.quit"]);
        preferences.set_background(false);
        assert!(actions()[2].is_empty());
        window.close();
    }

    /// O sistema encerra um app em segundo plano pela ação `quit`, com a janela
    /// escondida. A pergunta e o aviso precisam aparecer.
    fn check_quit() {
        let (preferences, _) = crate::settings::tests::in_memory();
        let app = adw::Application::builder()
            // Diferente do de `check_background`, no mesmo processo.
            .application_id("br.dev.vinicgobbi.gf75.teste")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        add_quit(&app);
        let content = Content::new(preferences, |_| {});
        content.show(&Status::Ready(Lighting::fallback()));
        let window = adw::ApplicationWindow::builder()
            .application(&app)
            .content(&content.view())
            .build();
        CONTENT.with(|slot| assert!(slot.set(content.clone()).is_ok()));

        // Gravando: o aviso mostra a janela, que nunca tinha aparecido.
        assert!(!window.is_visible());
        content.warn_writing();
        assert!(window.is_visible());

        content.controls.offer(Change {
            brightness: Some(3),
            ..Change::default()
        });
        assert!(content.controls.has_edits());
        // `run` só termina quando o app encerra.
        let finished = Rc::new(Cell::new(false));
        let (record, target, hidden) = (finished.clone(), app.clone(), window.clone());
        glib::spawn_future_local(async move {
            for response in ["cancel", "discard"] {
                hidden.set_visible(false);
                target.activate_action("quit", None);
                assert!(hidden.is_visible(), "a janela aparece antes da pergunta");
                glib::timeout_future(Duration::from_millis(300)).await;
                let dialog = hidden
                    .visible_dialog()
                    .and_downcast::<adw::AlertDialog>()
                    .expect("a pergunta");
                record.set(response == "discard");
                dialog.emit_by_name::<()>("response", &[&response]);
                dialog.force_close();
                glib::timeout_future(Duration::from_millis(300)).await;
            }
        });
        let _hold = app.hold();
        app.connect_activate(|_| {});
        app.run_with_args::<&str>(&[]);
        assert!(finished.get(), "só encerra depois de confirmar o descarte");
        window.destroy();
    }

    fn wait(time: Duration) {
        let context = glib::MainContext::default();
        let start = Instant::now();
        while start.elapsed() < time {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Espera uma situação que depende de quadros desenhados, sem contar com um
    /// tempo fixo, que varia com o ambiente.
    fn wait_until(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "tempo esgotado: {what}"
            );
            wait(Duration::from_millis(20));
        }
    }

    /// Confere os widgets de todas as telas. Roda na CI, em um servidor gráfico
    /// próprio, com `make check-ui`.
    ///
    /// O GTK só aceita uma thread, então tudo fica no mesmo teste.
    #[test]
    #[ignore = "precisa de um servidor gráfico: make check-ui"]
    fn verifica_a_interface() {
        adw::init().unwrap();
        // O Broadway do GTK 4.14 não informa o DPI do texto, e os breakpoints em
        // `sp` nunca se aplicam. Fixo, o resultado é igual em qualquer ambiente.
        gtk::Settings::default()
            .expect("servidor gráfico")
            .set_gtk_xft_dpi(96 * 1024);
        // Primeiro, porque precisa da janela ativa, que o ambiente pode negar às
        // que o mesmo processo abre depois.
        check_focus();
        check_focus_return();
        check_sizes();
        crate::lighting_page::tests::check_controls();
        crate::keyboard_preview::tests::check_preview();
        crate::reaction_page::tests::check_reaction();
        check_last_choice();
        check_offline();
        check_untested();
        check_details();
        check_portal();
        check_sync();
        check_loss();
        check_background();
        check_updates();
        check_menu();
        check_quit();
        crate::preferences_dialog::tests::check_dialog(|| wait(Duration::from_millis(100)));
    }

    /// Gera uma imagem de cada estado, para conferência visual:
    ///
    /// `GF75_CAPTURAS=/tmp/telas cargo test -p gf75-gtk captura_as_telas -- --ignored`
    #[test]
    #[ignore = "precisa de uma sessão gráfica"]
    fn captura_as_telas() {
        let dir = std::env::var("GF75_CAPTURAS").expect("defina GF75_CAPTURAS");
        let dir = std::path::Path::new(&dir);
        adw::init().unwrap();

        let lighting = Lighting {
            mode: Mode::Fixed,
            color: Some(Rgb::new(0x35, 0x84, 0xe4)),
            brightness: 9,
            custom_slot: Rgb::new(0xff, 0, 0),
            effects: [Settings {
                color: None,
                brightness: 9,
                speed: 3,
            }; 17],
        };
        let effect = |number| {
            Status::Ready(Lighting {
                mode: Mode::Effect(Effect::new(number).unwrap()),
                ..lighting
            })
        };
        let screens = [
            ("sem-teclado", Status::Disconnected),
            ("receptor", Status::Receiver),
            ("bluetooth", Status::Bluetooth),
            ("lendo", Status::Reading),
            ("sem-permissao", Status::NoPermission),
            (
                "falha",
                Status::Failed(Error::Hid("resposta <inválida> & curta".into())),
            ),
            (
                "falha-ao-aplicar",
                Status::ApplyFailed(Error::Hid("resposta <inválida> & curta".into())),
            ),
            (
                "estreita-falha-ao-aplicar",
                Status::ApplyFailed(Error::Hid("resposta <inválida> & curta".into())),
            ),
            (
                "detalhes-falha",
                Status::Failed(Error::Hid("resposta <inválida> & curta".into())),
            ),
            (
                "nao-reconhecido",
                Status::Unrecognized(Mismatch::Descriptor),
            ),
            ("nao-testada", Status::Ready(lighting)),
            ("nao-testada-reacao", Status::Ready(lighting)),
            ("detalhes", Status::Ready(lighting)),
            ("detalhes-nao-testada", Status::Ready(lighting)),
            (
                "detalhes-nao-reconhecido",
                Status::Unrecognized(Mismatch::Product(Some("Outro <teclado>".into()))),
            ),
            ("cabo", Status::Ready(lighting)),
            ("cor-do-sistema-perdida", Status::Ready(lighting)),
            ("sem-cor-do-sistema", Status::Ready(lighting)),
            ("reacao-sem-cor-do-sistema", Status::Ready(lighting)),
            (
                "principal",
                Status::Ready(Lighting {
                    mode: Mode::Effect(Effect::new(6).unwrap()),
                    effects: [Settings {
                        color: Some(Rgb::new(0, 0xff, 0xff)),
                        brightness: 9,
                        speed: 2,
                    }; 17],
                    ..lighting
                }),
            ),
            ("ultima-escolha", Status::Ready(lighting)),
            ("preferencias", Status::Ready(lighting)),
            ("sobre", Status::Ready(lighting)),
            ("atualizacao", Status::Ready(lighting)),
            ("novidades", Status::Ready(lighting)),
            ("atalhos", Status::Ready(lighting)),
            ("estreita", Status::Ready(lighting)),
            (
                "predefinida",
                Status::Ready(Lighting {
                    color: Some(Rgb::new(0xff, 0xff, 0x00)),
                    ..lighting
                }),
            ),
            (
                "modo-desconhecido",
                Status::Ready(Lighting {
                    mode: Mode::Other,
                    ..lighting
                }),
            ),
            ("efeito", effect(6)),
            ("efeito-reativo", effect(4)),
            ("efeito-cores-proprias", effect(15)),
            ("estreita-pendente", Status::Ready(lighting)),
            ("pendente", Status::Ready(lighting)),
            ("estreita-alta", effect(6)),
            ("estreita-ampliada", Status::NoPermission),
            ("estreita-ampliada-detalhes", Status::Ready(lighting)),
            ("larga", effect(6)),
            (
                "claro",
                Status::Ready(Lighting {
                    mode: Mode::Effect(Effect::new(6).unwrap()),
                    effects: [Settings {
                        color: Some(Rgb::new(0, 0xff, 0xff)),
                        brightness: 9,
                        speed: 2,
                    }; 17],
                    ..lighting
                }),
            ),
            ("reacao", Status::Ready(lighting)),
            ("reacao-ativa", Status::Ready(lighting)),
            ("reacao-cores", Status::Ready(lighting)),
            ("tema-claro", Status::Ready(lighting)),
            ("tema-claro-arco-iris", effect(15)),
        ];
        for (name, status) in screens {
            let (preferences, _) = crate::settings::tests::in_memory();
            if ["ultima-escolha", "estreita-pendente"].contains(&name) {
                preferences.save_choice(&Change {
                    color: Some(Rgb::new(0, 0, 0xff)),
                    brightness: Some(5),
                    ..Change::default()
                });
            }
            if ["sem-cor-do-sistema", "cor-do-sistema-perdida"].contains(&name) {
                preferences.set_sync(true);
            }
            if name.starts_with("reacao") {
                preferences.set_activation(if name == "reacao" {
                    gf75_core::Activation::Media
                } else {
                    gf75_core::Activation::Always
                });
                preferences.set_source_kind(crate::settings::SourceKind::Gradient);
                preferences.set_reaction_colors(&[
                    Rgb::new(0xff, 0x00, 0x00),
                    Rgb::new(0x80, 0x00, 0xff),
                    Rgb::new(0x00, 0x00, 0xff),
                ]);
                if name == "reacao-ativa" {
                    preferences.set_reaction_effect(gf75_core::ReactionEffect::Spectrum);
                }
                if name == "reacao-sem-cor-do-sistema" {
                    preferences.set_source_kind(crate::settings::SourceKind::System);
                }
                if name == "reacao-cores" {
                    preferences.set_source_kind(crate::settings::SourceKind::Multicolor);
                }
            }
            adw::StyleManager::default().set_color_scheme(
                if name.starts_with("tema-claro") || name == "claro" {
                    adw::ColorScheme::ForceLight
                } else {
                    adw::ColorScheme::Default
                },
            );
            // Texto a 150% só nestas telas.
            let settings = gtk::Settings::default().unwrap();
            settings.reset_property("gtk-xft-dpi");
            if name.contains("ampliada") {
                settings.set_gtk_xft_dpi(settings.gtk_xft_dpi() * 3 / 2);
            }
            let content = Content::new(preferences, |_| {});
            content.set_accent(match name {
                "modo-desconhecido" => Accent::NoPortal,
                "sem-cor-do-sistema" | "reacao-sem-cor-do-sistema" => Accent::Unsupported,
                _ => Accent::Available(Rgb::new(0x35, 0x84, 0xe4)),
            });
            if name.contains("nao-testada") {
                content.show(&untested());
            } else if name == "detalhes" {
                content.show(&Status::Revision(Some(Revision {
                    usb: Some("1100".into()),
                    known: true,
                    features: Features {
                        effects: true,
                        direct: true,
                    },
                })));
            }
            if name == "detalhes" {
                content.show(&Status::States(States {
                    system: Some(gf75_core::System::Windows),
                    win_locked: Some(false),
                    knob: Some(gf75_core::KnobMode::Office),
                }));
            }
            content.show(&status);
            if name.starts_with("reacao") || name == "nao-testada-reacao" {
                content.stack.set_visible_child_name("reaction");
            }
            if name == "reacao-ativa" {
                let settings = content.preferences.reaction();
                let mut reaction = gf75_core::Reaction::new(
                    &gf75_core::Layout::f75(),
                    settings.source,
                    Rgb::new(0x35, 0x84, 0xe4),
                );
                reaction.set_effect(settings.effect);
                // Graves fortes, caindo para os agudos, com um pico nos médios.
                let spectrum = std::array::from_fn(|band| {
                    let band = band as f32;
                    0.95 - 0.05 * band + 0.3 * (-(band - 7.0).powi(2) / 4.0).exp()
                });
                let levels = gf75_core::Levels {
                    intensity: 0.7,
                    pulse: 0.7,
                    spectrum,
                    ..gf75_core::Levels::default()
                };
                let frame = reaction.frame(&levels, std::time::Duration::ZERO);
                content.show_live(Some(frame.preview()));
            }
            if ["pendente", "estreita-ampliada"].contains(&name) {
                content.controls.offer(Change {
                    color: Some(Rgb::new(0xff, 0x40, 0x80)),
                    brightness: Some(6),
                    ..Change::default()
                });
            }
            if ["atualizacao", "novidades"].contains(&name) {
                let updater = crate::update::tests::offline(
                    content.preferences.clone(),
                    crate::update::tests::RESPONSE,
                );
                content.set_updater(Rc::new(updater));
            }
            let window = adw::Window::builder()
                .title("GF75")
                .default_width(match name {
                    "larga" => 1200,
                    _ if name.starts_with("estreita") => 360,
                    _ => 480,
                })
                .default_height(match name {
                    "larga" => 800,
                    "estreita-alta" => 900,
                    "reacao-cores" | "reacao-sem-cor-do-sistema" => 1300,
                    _ if name.starts_with("estreita-ampliada") => 640,
                    _ if name.starts_with("estreita") => MIN_SIZE.1,
                    _ => 700,
                })
                .content(&content.view())
                .build();
            for breakpoint in content.breakpoints() {
                window.add_breakpoint(breakpoint);
            }
            window.present();
            if name == "cor-do-sistema-perdida" {
                content.set_accent(Accent::Unset);
            }
            if name == "preferencias" {
                let (preferences, _) = crate::settings::tests::in_memory();
                preferences_dialog(&preferences).present(Some(&window));
            }
            if name.starts_with("detalhes") || name.ends_with("detalhes") {
                content.open_details(&window);
            }
            if name == "novidades" {
                content.open_news();
            }
            if name == "sobre" {
                about_dialog().present(Some(&window));
            }
            let shortcuts = (name == "atalhos").then(|| shortcuts_window(&window));
            if let Some(shortcuts) = &shortcuts {
                shortcuts.present();
            }
            let window: gtk::Window = shortcuts.map_or_else(|| window.upcast(), |s| s.upcast());

            // Tempo para as animações de abertura terminarem.
            wait(Duration::from_millis(1000));
            let (width, height) = (window.width(), window.height());
            let snapshot = gtk::Snapshot::new();
            gtk::WidgetPaintable::new(Some(&window)).snapshot(
                &snapshot,
                f64::from(width),
                f64::from(height),
            );
            let node = snapshot.to_node().expect("janela vazia");
            window
                .native()
                .and_then(|native| native.renderer())
                .expect("sem renderizador")
                .render_texture(node, None)
                .save_to_png(dir.join(format!("{name}.png")))
                .unwrap();
            window.close();
        }
    }
}
