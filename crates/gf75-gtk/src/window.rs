// SPDX-License-Identifier: GPL-3.0-or-later

use std::f64::consts::TAU;

use adw::prelude::*;
use gf75_core::{Lighting, Mode, Rgb};
use gtk::{gio, glib};

use crate::worker::{Status, Worker};

const PERMISSION_HELP: &str = "https://github.com/vinicgobbi/gf75#acesso-ao-teclado";
const USE_CABLE: &str = "A iluminação só pode ser controlada pelo cabo USB. \
    Conecte o cabo e coloque a chave lateral do teclado no modo com fio.";

pub fn show(app: &adw::Application) {
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&page(&Status::Reading)));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("gf75")
        .default_width(480)
        .default_height(560)
        .width_request(360)
        .height_request(360)
        .content(&view)
        .build();

    let target = glib::SendWeakRef::from(view.downgrade());
    let worker = Worker::start(move |status| {
        let target = target.clone();
        glib::idle_add_once(move || {
            if let Some(view) = target.upgrade() {
                view.set_content(Some(&page(&status)));
            }
        });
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

fn page(status: &Status) -> gtk::Widget {
    match status {
        Status::Disconnected => message(
            "input-keyboard-symbolic",
            "Nenhum teclado encontrado",
            "Conecte o Aula F75 pelo cabo USB, com a chave lateral no modo com fio.",
        )
        .upcast(),
        Status::Receiver => message(
            "network-wireless-symbolic",
            "Receptor 2.4 GHz conectado",
            USE_CABLE,
        )
        .upcast(),
        Status::Bluetooth => message(
            "bluetooth-active-symbolic",
            "Conectado por Bluetooth",
            USE_CABLE,
        )
        .upcast(),
        Status::Reading => {
            let page = message("", "Lendo o teclado…", "");
            page.set_paintable(Some(&adw::SpinnerPaintable::new(Some(&page))));
            page.upcast()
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
            page.upcast()
        }
        Status::Failed(error) => {
            let page = message(
                "dialog-warning-symbolic",
                "Não foi possível ler o teclado",
                &glib::markup_escape_text(error),
            );
            page.set_child(Some(&buttons(&[("Tentar Novamente", "win.retry", true)])));
            page.upcast()
        }
        Status::Ready(lighting) => ready(lighting).upcast(),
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

fn ready(lighting: &Lighting) -> adw::PreferencesPage {
    let keyboard = adw::PreferencesGroup::builder().title("Teclado").build();
    keyboard.add(&property("Modelo", "Aula F75"));
    keyboard.add(&property("Conexão", "Cabo USB"));

    let lights = adw::PreferencesGroup::builder().title("Iluminação").build();
    lights.add(&property(
        "Estado",
        match lighting.mode {
            Mode::Off => "Desligada",
            Mode::Fixed => "Cor fixa",
            Mode::Other => "Efeito do teclado",
        },
    ));
    // Nos outros modos, a cor fixa guardada não é a que os LEDs mostram.
    if lighting.mode == Mode::Fixed {
        let color = match lighting.color {
            Some(color) => {
                let row = property("Cor", &color.to_string());
                row.add_suffix(&swatch(color));
                row
            }
            None => property("Cor", "Multicolorida"),
        };
        lights.add(&color);
        lights.add(&property(
            "Brilho",
            &format!("{} de 9", lighting.brightness),
        ));
    }

    let page = adw::PreferencesPage::new();
    page.add(&keyboard);
    page.add(&lights);
    page
}

fn property(title: &str, value: &str) -> adw::ActionRow {
    adw::ActionRow::builder()
        .title(title)
        .subtitle(value)
        .css_classes(["property"])
        .build()
}

/// Amostra decorativa; o valor já está no texto da linha.
fn swatch(color: Rgb) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(32)
        .content_height(32)
        .valign(gtk::Align::Center)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    area.set_draw_func(move |_, context, width, height| {
        let [r, g, b] = [color.r, color.g, color.b].map(|channel| f64::from(channel) / 255.0);
        let (x, y) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
        context.arc(x, y, x.min(y), 0.0, TAU);
        context.set_source_rgb(r, g, b);
        let _ = context.fill();
    });
    area
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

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
                "efeito",
                Status::Ready(Lighting {
                    mode: Mode::Other,
                    ..lighting
                }),
            ),
        ];
        let theme = gtk::IconTheme::for_display(&gtk::gdk::Display::default().unwrap());
        for (name, status) in screens {
            let content = page(&status);
            if let Some(page) = content.downcast_ref::<adw::StatusPage>()
                && let Some(icon) = page.icon_name().filter(|icon| !icon.is_empty())
            {
                assert!(theme.has_icon(&icon), "ícone ausente: {icon}");
            }
            let view = adw::ToolbarView::builder().content(&content).build();
            view.add_top_bar(&adw::HeaderBar::new());
            let window = adw::Window::builder()
                .title("gf75")
                .default_width(480)
                .default_height(560)
                .content(&view)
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
