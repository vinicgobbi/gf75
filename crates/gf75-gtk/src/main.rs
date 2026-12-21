// SPDX-License-Identifier: GPL-3.0-or-later

mod accent;
mod controls;
mod preferences;
mod window;
mod worker;

use adw::prelude::*;
use gtk::glib;

const APP_ID: &str = "br.dev.vinicgobbi.gf75";

fn main() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| match app.active_window() {
        Some(window) => window.present(),
        None => window::show(app),
    });
    app.run()
}
