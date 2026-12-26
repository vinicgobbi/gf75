// SPDX-License-Identifier: GPL-3.0-or-later

//! Janela de preferências.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;

use crate::session::{self, Request};
use crate::settings::Preferences;
use crate::update;

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/br/dev/vinicgobbi/gf75/preferences_dialog.ui")]
    pub struct PreferencesDialog {
        #[template_child]
        pub background_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub background_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub autostart_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub updates_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub check_updates_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub prereleases_row: TemplateChild<adw::SwitchRow>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PreferencesDialog {
        const NAME: &'static str = "Gf75PreferencesDialog";
        type Type = super::PreferencesDialog;
        type ParentType = adw::PreferencesDialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for PreferencesDialog {}
    impl WidgetImpl for PreferencesDialog {}
    impl AdwDialogImpl for PreferencesDialog {}
    impl PreferencesDialogImpl for PreferencesDialog {}
}

glib::wrapper! {
    pub struct PreferencesDialog(ObjectSubclass<imp::PreferencesDialog>)
        @extends adw::PreferencesDialog, adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl PreferencesDialog {
    pub fn new(preferences: &Preferences) -> Self {
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        let available = preferences.is_available();
        imp.background_group.set_sensitive(available);
        imp.background_row.set_active(preferences.background());
        imp.autostart_row
            .set_active(session::autostart_enabled(preferences));
        connect(
            &imp.background_row,
            &dialog,
            preferences,
            // Desligar não depende de autorização.
            |on| on.then_some(Request::Background),
            Preferences::set_background,
        );
        connect(
            &imp.autostart_row,
            &dialog,
            preferences,
            |on| Some(Request::Autostart(on)),
            Preferences::set_autostart,
        );

        imp.updates_group
            .set_visible(update::channel().checks_updates());
        imp.updates_group.set_sensitive(available);
        imp.check_updates_row
            .set_active(preferences.check_updates());
        imp.prereleases_row.set_active(preferences.prereleases());
        let saved = preferences.clone();
        imp.check_updates_row
            .connect_active_notify(move |row| saved.set_check_updates(row.is_active()));
        let saved = preferences.clone();
        imp.prereleases_row
            .connect_active_notify(move |row| saved.set_prereleases(row.is_active()));
        dialog
    }
}

/// Só guarda a escolha se o sistema aceitar. Senão, desfaz e explica.
fn connect(
    row: &adw::SwitchRow,
    dialog: &PreferencesDialog,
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
        let (preferences, _) = crate::settings::tests::in_memory();
        for on in [true, false] {
            let dialog = PreferencesDialog::new(&preferences);
            let row = &dialog.imp().background_row;
            assert_eq!(row.is_active(), !on);
            row.set_active(on);
            wait();
            assert_eq!(preferences.background(), on);
            assert!(row.is_sensitive());
        }

        let dialog = PreferencesDialog::new(&preferences);
        let (automatic, prereleases) = (
            &dialog.imp().check_updates_row,
            &dialog.imp().prereleases_row,
        );
        assert!(automatic.is_active() && !prereleases.is_active());
        automatic.set_active(false);
        prereleases.set_active(true);
        assert!(!preferences.check_updates() && preferences.prereleases());

        // Sem onde guardar, as opções ficam desativadas.
        let dialog = PreferencesDialog::new(&Preferences::default());
        let imp = dialog.imp();
        for row in [
            &imp.background_row,
            &imp.autostart_row,
            &imp.check_updates_row,
            &imp.prereleases_row,
        ] {
            assert!(!row.is_sensitive());
        }
    }
}
