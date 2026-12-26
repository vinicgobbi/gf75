// SPDX-License-Identifier: GPL-3.0-or-later

//! Janela com as informações do app.

use crate::i18n::tr;
use crate::news_dialog;

pub fn about_dialog() -> adw::AboutDialog {
    let version = env!("CARGO_PKG_VERSION");
    let dialog = adw::AboutDialog::builder()
        .application_name("GF75")
        .application_icon(crate::APP_ID)
        .version(version)
        .developer_name("Vinícius Gobbi")
        .comments(tr(
            "Lighting control for the Epomaker x Aula F75 keyboard.\n\n\
                 Independent project, not affiliated with Epomaker or Aula.",
            "Controle da iluminação do teclado Epomaker x Aula F75.\n\n\
                 Projeto independente, sem vínculo com Epomaker ou Aula.",
        ))
        .website("https://github.com/vinicgobbi/gf75")
        .issue_url("https://github.com/vinicgobbi/gf75/issues")
        .copyright("© 2026 Vinícius Gobbi")
        .license_type(gtk::License::Gpl30)
        .build();
    if let Some(highlights) = news_dialog::highlights(version) {
        dialog.set_release_notes_version(version);
        dialog.set_release_notes(&highlights);
    }
    dialog
}
