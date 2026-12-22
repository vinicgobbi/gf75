// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gf75_core::{Change, Lighting};
use gtk::{gio, glib};

use crate::accent::Accent;
use crate::controls::Controls;
use crate::dialog::{about_dialog, preferences_dialog};
use crate::i18n::{is_portuguese, tr};
use crate::preferences::Preferences;
use crate::worker::{Status, Worker};

const HELP: &str = "https://github.com/vinicgobbi/gf75";

/// Abaixo desta largura, a barra de título não comporta o título com os botões.
const NARROW: &str = "max-width: 420sp";

/// Trocas seguidas da cor do sistema viram uma gravação só.
const SYNC_DELAY: Duration = Duration::from_millis(500);

thread_local! {
    /// Conteúdo da janela, acessado só pela thread da interface.
    static CONTENT: OnceCell<Rc<Content>> = const { OnceCell::new() };
    static WORKER: OnceCell<Worker> = const { OnceCell::new() };
}

struct Content {
    toasts: adw::ToastOverlay,
    controls: Rc<Controls>,
    preferences: Preferences,
    /// A última escolha só é oferecida na primeira leitura após abrir o app.
    offered: Cell<bool>,
    /// Aparece enquanto a última escolha está pronta para aplicar.
    offer: adw::Banner,
    /// A cor do sistema mudou ou o cabo foi reconectado, e falta acompanhar.
    sync_due: Cell<bool>,
    accent_known: Cell<bool>,
    sync_timer: RefCell<Option<glib::SourceId>>,
    apply: Rc<dyn Fn(Change)>,
}

impl Content {
    fn new(preferences: Preferences, on_apply: impl Fn(Change) + 'static) -> Rc<Self> {
        let (choices, sync) = (preferences.clone(), preferences.clone());
        let apply: Rc<dyn Fn(Change)> = Rc::new(move |change| {
            choices.save_choice(&change);
            on_apply(change);
        });
        let on_click = apply.clone();
        let content = Rc::new(Self {
            toasts: adw::ToastOverlay::new(),
            controls: Controls::new(
                preferences.sync(),
                move |on| sync.set_sync(on),
                move |change| on_click(change),
            ),
            preferences,
            offered: Cell::default(),
            offer: adw::Banner::builder()
                .title(tr(
                    "Your last choice is ready to apply",
                    "Última escolha pronta para aplicar",
                ))
                .button_label(tr("Keep Current", "Manter atual"))
                .build(),
            sync_due: Cell::default(),
            accent_known: Cell::default(),
            sync_timer: RefCell::default(),
            apply,
        });
        content.controls.set_known(
            content
                .preferences
                .last_lighting()
                .unwrap_or_else(Lighting::fallback),
        );
        // Descartar a última escolha oferecida é o mesmo que ficar com a atual.
        let weak = Rc::downgrade(&content);
        content.controls.discard.connect_clicked(move |_| {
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
            Status::Ready(lighting) => {
                self.controls.update(lighting);
                self.set_child(self.controls.page.upcast_ref());
                self.controls.apply.set_visible(true);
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
            Status::ApplyFailed(error) => {
                let toast = adw::Toast::new(&format!(
                    "{}: {error}",
                    tr("Could not apply", "Não foi possível aplicar")
                ));
                toast.set_use_markup(false);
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
                self.controls.reset();
                self.dismiss_offer();
                self.controls.apply.set_visible(false);
                self.set_child(message_page(other).upcast_ref());
            }
        }
    }

    /// A primeira cor, lida ao abrir o app, só é oferecida. As trocas seguintes
    /// vão sozinhas para o teclado.
    fn set_accent(self: &Rc<Self>, accent: Accent) {
        let first = !self.accent_known.replace(true);
        self.controls.set_accent(accent);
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

    /// Leva a cor do sistema ao teclado sem esperar o clique em "Aplicar".
    fn sync_if_due(&self) {
        if self.controls.is_ready()
            && self.sync_due.replace(false)
            && let Some(change) = self.controls.sync_change()
        {
            (self.apply)(change);
        }
    }

    /// Se o teclado mudou desde a última escolha, deixa-a pronta para aplicar.
    fn offer_last_choice(self: &Rc<Self>) {
        self.controls.offer(self.preferences.choice());
        if !self.controls.has_edits() {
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
        dialog.present(Some(&self.toasts));
        dialog
    }

    fn warn_writing(&self) {
        let toast = adw::Toast::new(tr(
            "Writing to the keyboard. Wait for it to finish before quitting.",
            "Gravando no teclado. Aguarde terminar para encerrar.",
        ));
        toast.set_priority(adw::ToastPriority::High);
        self.toasts.add_toast(toast);
    }

    fn dismiss_offer(&self) {
        self.offer.set_revealed(false);
    }

    fn view(&self) -> adw::ToolbarView {
        let header = adw::HeaderBar::new();
        let menu = gio::Menu::new();
        menu.append(
            Some(tr("Preferences", "Preferências")),
            Some("win.preferences"),
        );
        menu.append(
            Some(tr("Keyboard Shortcuts", "Atalhos de teclado")),
            Some("win.shortcuts"),
        );
        menu.append(Some(tr("About GF75", "Sobre o GF75")), Some("win.about"));
        menu.append(Some(tr("Quit", "Encerrar")), Some("app.quit"));
        header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .tooltip_text(tr("Main Menu", "Menu principal"))
                .menu_model(&menu)
                .primary(true)
                .build(),
        );
        header.set_title_widget(Some(&self.controls.title));
        header.pack_start(&self.controls.discard);
        header.pack_end(&self.controls.apply);
        let view = adw::ToolbarView::builder().content(&self.toasts).build();
        view.add_top_bar(&header);
        view.add_top_bar(&self.offer);
        view
    }

    /// Em janelas estreitas, o título sai da barra para caberem Descartar e
    /// Aplicar. Os ajustes pendentes continuam visíveis pelos dois botões.
    fn narrow(&self) -> adw::Breakpoint {
        let condition = adw::BreakpointCondition::parse(NARROW).expect("condição válida");
        let breakpoint = adw::Breakpoint::new(condition);
        breakpoint.add_setter(&self.controls.title, "visible", Some(&false.to_value()));
        breakpoint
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
    let worker = Worker::start(|status| {
        glib::idle_add_once(move || {
            CONTENT.with(|content| {
                if let Some(content) = content.get() {
                    content.show(&status);
                }
            });
        });
    });

    let changes = worker.clone();
    let preferences = Preferences::load();
    let content = Content::new(preferences.clone(), move |change| changes.apply(change));
    content.sync_due.set(hidden);
    content.show(&Status::Reading);

    let accent = Rc::downgrade(&content);
    glib::spawn_future_local(async move {
        Accent::watch(|color| {
            if let Some(content) = accent.upgrade() {
                content.set_accent(color);
            }
        })
        .await;
    });

    let view = content.view();
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("GF75")
        .default_width(480)
        .default_height(700)
        .width_request(360)
        .height_request(360)
        .content(&view)
        .build();
    window.add_breakpoint(content.narrow());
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
    window.connect_is_active_notify(move |window| {
        if window.is_active() {
            refresh.refresh();
        }
    });
    window.add_action_entries([
        gio::ActionEntry::builder("retry")
            .activate(move |_, _, _| worker.retry())
            .build(),
        gio::ActionEntry::builder("preferences")
            .activate(move |window: &adw::ApplicationWindow, _, _| {
                preferences_dialog(&preferences).present(Some(window));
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
fn shortcuts_window(parent: &impl IsA<gtk::Window>) -> gtk::ShortcutsWindow {
    let shortcuts = [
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
fn message_page(status: &Status) -> adw::StatusPage {
    let use_cable = tr(
        "Lighting can only be controlled over the USB cable. \
         Connect the cable and set the switch on the side of the keyboard to wired mode.",
        "A iluminação só pode ser controlada pelo cabo USB. \
         Conecte o cabo e coloque a chave lateral do teclado no modo com fio.",
    );
    match status {
        Status::Disconnected => message(
            "input-keyboard-symbolic",
            tr("No Keyboard Found", "Nenhum teclado encontrado"),
            tr(
                "Connect the Aula F75 with the USB cable and set the switch on its side to wired mode.",
                "Conecte o Aula F75 pelo cabo USB, com a chave lateral no modo com fio.",
            ),
        ),
        Status::Receiver => message(
            "network-wireless-symbolic",
            tr("2.4 GHz Receiver Connected", "Receptor 2.4 GHz conectado"),
            use_cable,
        ),
        Status::Bluetooth => message(
            "bluetooth-active-symbolic",
            tr("Connected by Bluetooth", "Conectado por Bluetooth"),
            use_cable,
        ),
        Status::Reading => {
            let page = message("", tr("Reading the Keyboard…", "Lendo o teclado…"), "");
            let spinner = gtk::Spinner::builder()
                .spinning(true)
                .width_request(32)
                .height_request(32)
                .halign(gtk::Align::Center)
                .build();
            page.set_child(Some(&spinner));
            page
        }
        Status::NoPermission => {
            let page = message(
                "dialog-password-symbolic",
                tr("No Access to the Keyboard", "Sem acesso ao teclado"),
                if ashpd::is_sandboxed() {
                    tr(
                        "The keyboard is connected, but the system rule that grants access is missing. \
                         Flatpak cannot install it: follow the instructions, then reconnect the cable.",
                        "O teclado está conectado, mas falta a regra do sistema que libera o acesso. \
                         O Flatpak não pode instalá-la: siga as instruções e depois reconecte o cabo.",
                    )
                } else {
                    tr(
                        "The keyboard is connected, but the system rule that grants access is missing. \
                         After installing it, disconnect and reconnect the cable.",
                        "O teclado está conectado, mas falta a regra do sistema que libera o acesso. \
                         Depois de instalá-la, desconecte e reconecte o cabo.",
                    )
                },
            );
            page.set_child(Some(&buttons(&[
                (
                    tr("See Instructions", "Ver instruções"),
                    "win.permission-help",
                    true,
                ),
                (tr("Try Again", "Tentar novamente"), "win.retry", false),
            ])));
            page
        }
        Status::Failed(error) => {
            let page = message(
                "dialog-warning-symbolic",
                tr(
                    "Could Not Read the Keyboard",
                    "Não foi possível ler o teclado",
                ),
                &glib::markup_escape_text(error),
            );
            page.set_child(Some(&buttons(&[(
                tr("Try Again", "Tentar novamente"),
                "win.retry",
                true,
            )])));
            page
        }
        Status::Ready(_) | Status::ApplyFailed(_) => unreachable!("mostrados com os controles"),
    }
}

fn message(icon: &str, title: &str, description: &str) -> adw::StatusPage {
    adw::StatusPage::builder()
        .icon_name(icon)
        .title(title)
        .description(description)
        .build()
}

fn buttons(items: &[(&str, &str, bool)]) -> gtk::Box {
    let container = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .halign(gtk::Align::Center)
        .build();
    for &(label, action, suggested) in items {
        let button = gtk::Button::builder()
            .label(label)
            .action_name(action)
            .css_classes(["pill"])
            .build();
        if suggested {
            button.add_css_class("suggested-action");
        }
        container.append(&button);
    }
    container
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use gf75_core::{Effect, Lighting, Mode, Rgb, Settings, Style};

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
            let (preferences, _) = crate::preferences::tests::in_memory();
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

        content.controls.apply.emit_clicked();
        assert_eq!(applied.get(), Some(choice));
        content.show(&ready(blue));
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
        content.controls.discard.emit_clicked();
        assert!(!content.controls.has_edits());
        assert!(!content.offer.is_revealed());
        assert_eq!(content.preferences.choice(), Change::default());
        assert_eq!(applied.get(), None);

        // Com a cor do sistema ligada, ela vale no lugar da última cor.
        let (preferences, _) = crate::preferences::tests::in_memory();
        preferences.save_choice(&choice);
        preferences.set_sync(true);
        let content = Content::new(preferences, |_| {});
        content.show(&ready(yellow));
        assert!(content.offer.is_revealed());
        content.set_accent(Accent::Color(yellow));
        assert!(!content.controls.has_edits());
        assert!(!content.offer.is_revealed());
        assert!(content.preferences.sync());
    }

    /// O portal desta sessão precisa responder pelo laço principal do GTK.
    fn check_portal() {
        let accent = Rc::new(Cell::new(Accent::Loading));
        let record = accent.clone();
        let task = glib::spawn_future_local(Accent::watch(move |color| record.set(color)));
        wait(Duration::from_secs(1));
        eprintln!("cor de destaque: {:?}", accent.get());
        assert_ne!(accent.get(), Accent::Loading);
        task.abort();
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
            let (preferences, _) = crate::preferences::tests::in_memory();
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
        content.set_accent(Accent::Color(orange));
        wait(SYNC_DELAY * 2);
        assert_eq!(applied.take(), []);
        assert!(content.controls.has_edits());
        for color in [blue, orange, green] {
            content.set_accent(Accent::Color(color));
            // Uma releitura no meio não antecipa o envio.
            content.show(&ready(blue));
        }
        assert_eq!(applied.take(), []);
        wait(SYNC_DELAY * 2);
        assert_eq!(applied.take(), [green]);

        // Se falhar, não insiste sozinho.
        content.show(&Status::ApplyFailed("falha".into()));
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
        content.set_accent(Accent::Color(orange));
        wait(SYNC_DELAY * 2);
        assert_eq!(applied.take(), []);
        content.show(&ready(green));
        assert_eq!(applied.take(), [orange]);

        // Conectar antes de o portal responder também funciona.
        let (content, applied) = open(true);
        content.show(&Status::Disconnected);
        content.show(&ready(blue));
        assert_eq!(applied.take(), []);
        content.set_accent(Accent::Color(green));
        assert_eq!(applied.take(), [green]);

        // Iniciado sem janela, aplica já na primeira leitura.
        let (content, applied) = open(true);
        content.sync_due.set(true);
        content.show(&Status::Reading);
        content.set_accent(Accent::Color(green));
        content.show(&ready(blue));
        assert_eq!(applied.take(), [green]);

        // Com a opção desligada, nada é enviado.
        let (content, applied) = open(false);
        content.sync_due.set(true);
        content.show(&ready(blue));
        for color in [green, orange] {
            content.set_accent(Accent::Color(color));
        }
        wait(SYNC_DELAY * 2);
        content.show(&Status::Disconnected);
        content.show(&ready(blue));
        assert_eq!(applied.take(), []);
        assert!(!content.controls.has_edits());

        // A cor do sistema vai sozinha, sem levar os ajustes pendentes.
        let (preferences, _) = crate::preferences::tests::in_memory();
        preferences.set_sync(true);
        let sent = Rc::new(RefCell::new(Vec::new()));
        let record = sent.clone();
        let content = Content::new(preferences, move |change: Change| {
            record.borrow_mut().push(change);
        });
        content.show(&ready(blue));
        content.set_accent(Accent::Color(blue));
        content.controls.offer(Change {
            brightness: Some(2),
            ..Change::default()
        });
        content.set_accent(Accent::Color(green));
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

    fn check_background() {
        let (preferences, _) = crate::preferences::tests::in_memory();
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

    fn wait(time: Duration) {
        let context = glib::MainContext::default();
        let start = Instant::now();
        while start.elapsed() < time {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Gera uma imagem de cada estado, para conferência visual:
    ///
    /// `GF75_CAPTURAS=/tmp/telas cargo test -p gf75-gtk -- --ignored`
    #[test]
    #[ignore = "precisa de uma sessão gráfica"]
    fn captura_as_telas() {
        let dir = std::env::var("GF75_CAPTURAS").expect("defina GF75_CAPTURAS");
        let dir = std::path::Path::new(&dir);
        adw::init().unwrap();
        // O GTK só aceita uma thread, então as duas conferências ficam no mesmo teste.
        crate::controls::tests::check_controls();
        crate::preview::tests::check_preview();
        check_last_choice();
        check_portal();
        check_sync();
        check_background();
        crate::dialog::tests::check_dialog(|| wait(Duration::from_millis(100)));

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
                Status::Failed("resposta <inválida> & curta".into()),
            ),
            ("cabo", Status::Ready(lighting)),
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
            ("tema-claro", Status::Ready(lighting)),
            ("tema-claro-arco-iris", effect(15)),
        ];
        let theme = gtk::IconTheme::for_display(&gtk::gdk::Display::default().unwrap());
        for (name, status) in screens {
            let (preferences, _) = crate::preferences::tests::in_memory();
            if ["ultima-escolha", "estreita-pendente"].contains(&name) {
                preferences.save_choice(&Change {
                    color: Some(Rgb::new(0, 0, 0xff)),
                    brightness: Some(5),
                    ..Change::default()
                });
            }
            adw::StyleManager::default().set_color_scheme(if name.starts_with("tema-claro") {
                adw::ColorScheme::ForceLight
            } else {
                adw::ColorScheme::Default
            });
            let content = Content::new(preferences, |_| {});
            content.set_accent(match name {
                "modo-desconhecido" => Accent::Unavailable,
                _ => Accent::Color(Rgb::new(0x35, 0x84, 0xe4)),
            });
            content.show(&status);
            if let Some(page) = content.toasts.child().and_downcast::<adw::StatusPage>()
                && let Some(icon) = page.icon_name().filter(|icon| !icon.is_empty())
            {
                assert!(theme.has_icon(&icon), "ícone ausente: {icon}");
            }
            let window = adw::Window::builder()
                .title("GF75")
                .default_width(if name.starts_with("estreita") {
                    360
                } else {
                    480
                })
                .default_height(if name.starts_with("estreita") {
                    360
                } else {
                    700
                })
                .content(&content.view())
                .build();
            window.add_breakpoint(content.narrow());
            window.present();
            if name == "preferencias" {
                let (preferences, _) = crate::preferences::tests::in_memory();
                preferences_dialog(&preferences).present(Some(&window));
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
