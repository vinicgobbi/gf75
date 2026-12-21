// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::OnceCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::controls::Controls;
use crate::worker::{Status, Worker};

const PERMISSION_HELP: &str = "https://github.com/vinicgobbi/gf75#acesso-ao-teclado";
const USE_CABLE: &str = "A iluminação só pode ser controlada pelo cabo USB. \
    Conecte o cabo e coloque a chave lateral do teclado no modo com fio.";

thread_local! {
    /// Conteúdo da janela, acessado só pela thread da interface.
    static CONTENT: OnceCell<Rc<Content>> = const { OnceCell::new() };
}

struct Content {
    toasts: adw::ToastOverlay,
    controls: Rc<Controls>,
}

impl Content {
    fn show(&self, status: &Status) {
        match status {
            Status::Ready(lighting) => {
                self.controls.update(lighting);
                self.set_child(self.controls.page.upcast_ref());
                self.controls.apply.set_visible(true);
            }
            Status::ApplyFailed(error) => {
                let toast = adw::Toast::new(&format!("Não foi possível aplicar: {error}"));
                toast.set_use_markup(false);
                self.toasts.add_toast(toast);
            }
            other => {
                self.controls.reset();
                self.controls.apply.set_visible(false);
                self.set_child(message_page(other).upcast_ref());
            }
        }
    }

    fn view(&self) -> adw::ToolbarView {
        let header = adw::HeaderBar::new();
        header.pack_end(&self.controls.apply);
        let view = adw::ToolbarView::builder().content(&self.toasts).build();
        view.add_top_bar(&header);
        view
    }

    /// Mantém os controles no lugar, para não perder o foco a cada atualização.
    fn set_child(&self, child: &gtk::Widget) {
        if self.toasts.child().as_ref() != Some(child) {
            self.toasts.set_child(Some(child));
        }
    }
}

pub fn show(app: &adw::Application) {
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
    let content = Rc::new(Content {
        toasts: adw::ToastOverlay::new(),
        controls: Controls::new(move |change| changes.apply(change)),
    });
    content.show(&Status::Reading);

    let view = content.view();
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("gf75")
        .default_width(480)
        .default_height(560)
        .width_request(360)
        .height_request(360)
        .content(&view)
        .build();
    CONTENT.with(|slot| {
        let _ = slot.set(content);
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
        gio::ActionEntry::builder("permission-help")
            .activate(|window: &adw::ApplicationWindow, _, _| {
                gtk::UriLauncher::new(PERMISSION_HELP).launch(
                    Some(window),
                    gio::Cancellable::NONE,
                    |_| {},
                );
            })
            .build(),
    ]);
    window.present();
}

/// Telas sem controles, para quando o teclado não está pronto.
fn message_page(status: &Status) -> adw::StatusPage {
    match status {
        Status::Disconnected => message(
            "input-keyboard-symbolic",
            "Nenhum teclado encontrado",
            "Conecte o Aula F75 pelo cabo USB, com a chave lateral no modo com fio.",
        ),
        Status::Receiver => message(
            "network-wireless-symbolic",
            "Receptor 2.4 GHz conectado",
            USE_CABLE,
        ),
        Status::Bluetooth => message(
            "bluetooth-active-symbolic",
            "Conectado por Bluetooth",
            USE_CABLE,
        ),
        Status::Reading => {
            let page = message("", "Lendo o teclado…", "");
            page.set_paintable(Some(&adw::SpinnerPaintable::new(Some(&page))));
            page
        }
        Status::NoPermission => {
            let page = message(
                "dialog-password-symbolic",
                "Sem acesso ao teclado",
                "O teclado está conectado, mas falta a regra do sistema que libera o acesso. \
                 Depois de instalá-la, desconecte e reconecte o cabo.",
            );
            page.set_child(Some(&buttons(&[
                ("Ver Instruções", "win.permission-help", true),
                ("Tentar Novamente", "win.retry", false),
            ])));
            page
        }
        Status::Failed(error) => {
            let page = message(
                "dialog-warning-symbolic",
                "Não foi possível ler o teclado",
                &glib::markup_escape_text(error),
            );
            page.set_child(Some(&buttons(&[("Tentar Novamente", "win.retry", true)])));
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
    use std::time::{Duration, Instant};

    use gf75_core::{Lighting, Mode, Rgb};

    use super::*;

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

        let lighting = Lighting {
            mode: Mode::Fixed,
            color: Some(Rgb::new(0x35, 0x84, 0xe4)),
            brightness: 9,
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
                "predefinida",
                Status::Ready(Lighting {
                    color: Some(Rgb::new(0xff, 0xff, 0x00)),
                    ..lighting
                }),
            ),
            (
                "efeito",
                Status::Ready(Lighting {
                    mode: Mode::Other,
                    ..lighting
                }),
            ),
        ];
        let theme = gtk::IconTheme::for_display(&gtk::gdk::Display::default().unwrap());
        for (name, status) in screens {
            let content = Content {
                toasts: adw::ToastOverlay::new(),
                controls: Controls::new(|_| {}),
            };
            content.show(&status);
            if let Some(page) = content.toasts.child().and_downcast::<adw::StatusPage>()
                && let Some(icon) = page.icon_name().filter(|icon| !icon.is_empty())
            {
                assert!(theme.has_icon(&icon), "ícone ausente: {icon}");
            }
            let window = adw::Window::builder()
                .title("gf75")
                .default_width(480)
                .default_height(560)
                .content(&content.view())
                .build();
            window.present();

            let context = glib::MainContext::default();
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(400) {
                context.iteration(false);
                std::thread::sleep(Duration::from_millis(5));
            }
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
