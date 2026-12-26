// SPDX-License-Identifier: GPL-3.0-or-later

mod controls;
mod details;
mod dialog;
mod i18n;
mod news;
mod palette;
mod preferences;
mod preview;
mod reaction;
mod session;
mod update;
mod window;
mod worker;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::tr;

const APP_ID: &str = "br.dev.vinicgobbi.gf75";

fn main() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    app.add_main_option(
        session::BACKGROUND_OPTION,
        glib::Char::from(0),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        tr(
            "Start without opening the window",
            "Inicia sem abrir a janela",
        ),
        None,
    );
    app.add_action_entries([gio::ActionEntry::builder("quit")
        .activate(|app: &adw::Application, _, _| {
            let confirmed = app.clone();
            if !window::hold_quit(move || confirmed.quit()) {
                app.quit();
            }
        })
        .build()]);
    app.set_accels_for_action("app.quit", &["<Control>q"]);
    app.set_accels_for_action("window.close", &["<Control>w"]);
    app.set_accels_for_action("win.apply", &["<Control>s"]);
    app.set_accels_for_action("win.preferences", &["<Control>comma"]);
    app.set_accels_for_action("win.shortcuts", &["<Control>question"]);
    // Com a janela fechada em segundo plano, abrir o app de novo a mostra.
    app.connect_activate(|app| match app.active_window() {
        Some(window) => window.present(),
        None => window::build(app, false).present(),
    });
    app.connect_startup(|_| {
        gtk::Window::set_default_icon_name(APP_ID);
        session::repair_autostart();
    });
    app.connect_command_line(|app, command| {
        let hidden = command.options_dict().contains(session::BACKGROUND_OPTION);
        if !hidden {
            app.activate();
        } else if app.active_window().is_none() {
            window::build(app, true);
        }
        glib::ExitCode::SUCCESS
    });
    app.connect_shutdown(|app| {
        for window in app.windows() {
            window.set_visible(false);
        }
        window::finish();
    });
    app.run()
}
