// SPDX-License-Identifier: GPL-3.0-or-later

use adw::prelude::*;
use gtk::glib;

const APP_ID: &str = "br.dev.vinicgobbi.gf75";

fn main() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(show_window);
    app.run()
}

fn show_window(app: &adw::Application) {
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }

    let status = adw::StatusPage::builder()
        .icon_name("input-keyboard-symbolic")
        .title("gf75")
        .description("O controle da iluminação ainda não está disponível.")
        .build();

    let view = adw::ToolbarView::builder().content(&status).build();
    view.add_top_bar(&adw::HeaderBar::new());

    adw::ApplicationWindow::builder()
        .application(app)
        .title("gf75")
        .default_width(480)
        .default_height(560)
        .content(&view)
        .build()
        .present();
}
