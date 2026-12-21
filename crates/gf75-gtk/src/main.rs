// SPDX-License-Identifier: GPL-3.0-or-later

mod accent;
mod controls;
mod preferences;
mod window;
mod worker;

use adw::prelude::*;
use gtk::{gio, glib};

const APP_ID: &str = "br.dev.vinicgobbi.gf75";

fn main() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.add_action_entries([gio::ActionEntry::builder("quit")
        .activate(|app: &adw::Application, _, _| app.quit())
        .build()]);
    app.set_accels_for_action("app.quit", &["<Control>q"]);
    app.set_accels_for_action("window.close", &["<Control>w"]);
    app.set_accels_for_action("win.preferences", &["<Control>comma"]);
    // Com a janela fechada em segundo plano, abrir o app de novo a mostra.
    app.connect_activate(|app| match app.active_window() {
        Some(window) => window.present(),
        None => window::show(app),
    });
    app.run()
}
