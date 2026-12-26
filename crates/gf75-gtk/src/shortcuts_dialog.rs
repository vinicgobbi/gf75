// SPDX-License-Identifier: GPL-3.0-or-later

//! Atalhos do app, na janela padrão da plataforma.

use adw::prelude::*;

const DIALOG: &str = "/br/dev/vinicgobbi/gf75/shortcuts_dialog.ui";
const WINDOW: &str = "/br/dev/vinicgobbi/gf75/shortcuts_window.ui";

pub fn show_shortcuts(parent: &impl IsA<gtk::Window>) {
    // O AdwShortcutsDialog é da 1.8, mais nova que a mínima. Vem do template, e não
    // de uma chamada direta, para o app abrir também com a 1.5.
    if (adw::major_version(), adw::minor_version()) >= (1, 8) {
        dialog().present(Some(parent.upcast_ref::<gtk::Window>()));
    } else {
        let window = window();
        window.set_transient_for(Some(parent));
        window.present();
    }
}

fn dialog() -> adw::Dialog {
    gtk::Builder::from_resource(DIALOG)
        .object("shortcuts")
        .expect("diálogo de atalhos")
}

fn window() -> gtk::Window {
    gtk::Builder::from_resource(WINDOW)
        .object("shortcuts")
        .expect("janela de atalhos")
}

#[cfg(test)]
pub mod tests {
    use gtk::gio;

    use super::*;

    /// Chamado pelo teste com sessão gráfica, em `window`.
    pub fn check_shortcuts(parent: &impl IsA<gtk::Window>, wait: impl Fn()) {
        window().destroy();
        show_shortcuts(parent);
        wait();

        // As duas versões listam os mesmos atalhos.
        let lines = |path| {
            let data = gio::resources_lookup_data(path, gio::ResourceLookupFlags::NONE).unwrap();
            String::from_utf8_lossy(&data)
                .lines()
                .map(|line| line.trim().to_owned())
                .filter(|line| line.contains("\"title\"") || line.contains("\"accelerator\""))
                .collect::<Vec<_>>()
        };
        assert!(lines(DIALOG).len() > 2);
        assert_eq!(lines(DIALOG), lines(WINDOW));
    }
}
