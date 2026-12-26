// SPDX-License-Identifier: GPL-3.0-or-later

//! Janelas de preferências e de informações do app.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::tr;
use crate::news;
use crate::preferences::Preferences;
use crate::session::{self, Request};
use crate::update;

pub fn preferences_dialog(preferences: &Preferences) -> adw::PreferencesDialog {
    let dialog = build(preferences).0;
    if update::channel().checks_updates() {
        add_updates(&dialog, preferences);
    }
    dialog
}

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
    if let Some(highlights) = news::highlights(version) {
        dialog.set_release_notes_version(version);
        dialog.set_release_notes(&highlights);
    }
    dialog
}

/// Opções da verificação de atualizações, na mesma página das outras.
fn add_updates(dialog: &adw::PreferencesDialog, preferences: &Preferences) -> [adw::SwitchRow; 2] {
    let automatic = adw::SwitchRow::builder()
        .title(tr("Check Automatically", "Verificar automaticamente"))
        .subtitle(tr(
            "Looks for new versions on GitHub once a day. Nothing is downloaded or installed.",
            "Procura versões novas no GitHub uma vez por dia. Nada é baixado nem instalado.",
        ))
        .active(preferences.check_updates())
        .build();
    let prereleases = adw::SwitchRow::builder()
        .title(tr("Include Test Versions", "Incluir versões de teste"))
        .subtitle(tr(
            "They come out earlier and may have problems.",
            "Elas saem antes e podem ter problemas.",
        ))
        .active(preferences.prereleases())
        .build();
    let saved = preferences.clone();
    automatic.connect_active_notify(move |row| saved.set_check_updates(row.is_active()));
    let saved = preferences.clone();
    prereleases.connect_active_notify(move |row| saved.set_prereleases(row.is_active()));

    let group = adw::PreferencesGroup::builder()
        .title(tr("Updates", "Atualizações"))
        .sensitive(preferences.is_available())
        .build();
    group.add(&automatic);
    group.add(&prereleases);
    if let Some(page) = dialog.visible_page() {
        page.add(&group);
    }
    [automatic, prereleases]
}

/// A janela e as chaves de segundo plano e início automático.
fn build(preferences: &Preferences) -> (adw::PreferencesDialog, [adw::SwitchRow; 2]) {
    let background = adw::SwitchRow::builder()
        .title(tr(
            "Keep Running in Background",
            "Continuar em segundo plano",
        ))
        .subtitle(tr(
            "Closing the window keeps the system color in sync. \
                 To exit, open the app and choose Quit in the menu.",
            "Fechar a janela mantém a sincronização com a cor do sistema. \
                 Para sair, abra o app e escolha Encerrar no menu.",
        ))
        .active(preferences.background())
        .build();
    let autostart = adw::SwitchRow::builder()
        .title(tr("Start at Login", "Iniciar com a sessão"))
        .subtitle(tr(
            "Applies the system color at login, without opening the window.",
            "Aplica a cor do sistema ao entrar, sem abrir a janela.",
        ))
        .active(session::autostart_enabled(preferences))
        .build();

    let group = adw::PreferencesGroup::new();
    group.add(&background);
    group.add(&autostart);
    group.set_sensitive(preferences.is_available());
    let page = adw::PreferencesPage::new();
    page.add(&group);
    let dialog = adw::PreferencesDialog::builder()
        .title(tr("Preferences", "Preferências"))
        .build();
    dialog.add(&page);

    connect(
        &background,
        &dialog,
        preferences,
        // Desligar não depende de autorização.
        |on| on.then_some(Request::Background),
        Preferences::set_background,
    );
    connect(
        &autostart,
        &dialog,
        preferences,
        |on| Some(Request::Autostart(on)),
        Preferences::set_autostart,
    );
    (dialog, [background, autostart])
}

/// Só guarda a escolha se o sistema aceitar. Senão, desfaz e explica.
fn connect(
    row: &adw::SwitchRow,
    dialog: &adw::PreferencesDialog,
    preferences: &Preferences,
    request: fn(bool) -> Option<Request>,
    save: fn(&Preferences, bool),
) {
    let reverting = Rc::new(Cell::new(false));
    let (dialog, preferences) = (dialog.downgrade(), preferences.clone());
    row.connect_active_notify(move |row| {
        if reverting.get() {
            return;
        }
        let on = row.is_active();
        let Some(request) = request(on) else {
            save(&preferences, on);
            return;
        };
        // Um pedido por vez.
        row.set_sensitive(false);
        let (row, dialog) = (row.clone(), dialog.clone());
        let (preferences, reverting) = (preferences.clone(), reverting.clone());
        glib::spawn_future_local(async move {
            match session::request(request, &preferences).await {
                Ok(()) => save(&preferences, on),
                Err(message) => {
                    reverting.set(true);
                    row.set_active(!on);
                    reverting.set(false);
                    if let Some(dialog) = dialog.upgrade() {
                        let toast = adw::Toast::new(&message);
                        toast.set_use_markup(false);
                        dialog.add_toast(toast);
                    }
                }
            }
            row.set_sensitive(true);
        });
    });
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Não mexe no início automático, que criaria um arquivo na conta de quem testa.
    pub fn check_dialog(wait: impl Fn()) {
        let (preferences, _) = crate::preferences::tests::in_memory();
        for on in [true, false] {
            let (_dialog, [row, _]) = build(&preferences);
            assert_eq!(row.is_active(), !on);
            row.set_active(on);
            wait();
            assert_eq!(preferences.background(), on);
            assert!(row.is_sensitive());
        }

        let (dialog, _) = build(&preferences);
        let [automatic, prereleases] = add_updates(&dialog, &preferences);
        assert!(automatic.is_active() && !prereleases.is_active());
        assert!(automatic.root().is_some() || automatic.parent().is_some());
        automatic.set_active(false);
        prereleases.set_active(true);
        assert!(!preferences.check_updates() && preferences.prereleases());

        // Sem onde guardar, as opções ficam desativadas.
        let (_dialog, rows) = build(&Preferences::default());
        assert!(rows.iter().all(|row| !row.is_sensitive()));
    }
}
