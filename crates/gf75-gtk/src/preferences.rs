// SPDX-License-Identifier: GPL-3.0-or-later

//! Escolhas do usuário, guardadas com GSettings.

use gf75_core::{Change, Rgb};
use gtk::prelude::*;
use gtk::{gio, glib};

use crate::APP_ID;

const COLOR: &str = "color";
const BRIGHTNESS: &str = "brightness";
const ORIGINAL_SLOT: &str = "original-slot-color";
const SYNC: &str = "sync-accent-color";
const BACKGROUND: &str = "run-in-background";
const AUTOSTART: &str = "autostart";

/// Sem o esquema instalado, o app funciona, mas não guarda nada.
#[derive(Clone, Default)]
pub struct Preferences(Option<gio::Settings>);

impl Preferences {
    pub fn load() -> Self {
        let schema = schema();
        if schema.is_none() {
            glib::g_warning!("gf75", "Esquema do GSettings ausente: nada será guardado");
        }
        Self(
            schema.map(|schema| gio::Settings::new_full(&schema, gio::SettingsBackend::NONE, None)),
        )
    }

    /// Se há onde guardar as escolhas.
    pub fn is_available(&self) -> bool {
        self.0.is_some()
    }

    /// Última cor e último brilho aplicados pelo app.
    pub fn choice(&self) -> Change {
        let brightness = self.0.as_ref().map(|settings| settings.int(BRIGHTNESS));
        Change {
            power: None,
            color: self.color(COLOR),
            brightness: brightness
                .and_then(|level| u8::try_from(level).ok())
                .filter(|level| (1..=9).contains(level)),
        }
    }

    /// Guarda só o que foi ajustado.
    pub fn save_choice(&self, change: &Change) {
        if let Some(color) = change.color {
            self.set(COLOR, color.to_string());
        }
        if let Some(level) = change.brightness {
            self.set(BRIGHTNESS, i32::from(level));
        }
    }

    pub fn forget_choice(&self) {
        if let Some(settings) = &self.0 {
            settings.reset(COLOR);
            settings.reset(BRIGHTNESS);
        }
    }

    /// Se a cor do teclado deve seguir a cor de destaque do sistema.
    pub fn sync(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|settings| settings.boolean(SYNC))
    }

    pub fn set_sync(&self, on: bool) {
        self.set(SYNC, on);
    }

    /// Se fechar a janela deve manter o app em execução.
    pub fn background(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|settings| settings.boolean(BACKGROUND))
    }

    pub fn set_background(&self, on: bool) {
        self.set(BACKGROUND, on);
    }

    /// Última escolha aceita pelo sistema para o início automático.
    pub fn autostart(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|settings| settings.boolean(AUTOSTART))
    }

    pub fn set_autostart(&self, on: bool) {
        self.set(AUTOSTART, on);
    }

    /// Guarda a cor da posição livre só na primeira vez, antes de o app trocá-la.
    pub fn remember_original_slot(&self, color: Rgb) {
        if self.color(ORIGINAL_SLOT).is_none() {
            self.set(ORIGINAL_SLOT, color.to_string());
        }
    }

    /// Um valor inválido, editado por fora, conta como ausente.
    fn color(&self, key: &str) -> Option<Rgb> {
        self.0.as_ref()?.string(key).parse().ok()
    }

    fn set(&self, key: &str, value: impl Into<glib::Variant>) {
        if let Some(settings) = &self.0
            && let Err(error) = settings.set_value(key, &value.into())
        {
            glib::g_warning!("gf75", "Não foi possível guardar {key}: {error}");
        }
    }
}

fn schema() -> Option<gio::SettingsSchema> {
    let installed = gio::SettingsSchemaSource::default();
    // Em desenvolvimento, vale o esquema recém-compilado, não o instalado.
    let source = if cfg!(debug_assertions) {
        gio::SettingsSchemaSource::from_directory(env!("OUT_DIR"), installed.as_ref(), true)
            .ok()
            .or(installed)
    } else {
        installed
    };
    source?.lookup(APP_ID, true)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const BLUE: Rgb = Rgb::new(0x35, 0x84, 0xe4);
    const RED: Rgb = Rgb::new(0xff, 0, 0);

    /// Guarda em memória, sem tocar nas preferências reais.
    pub fn in_memory() -> (Preferences, gio::Settings) {
        let backend = gio::memory_settings_backend_new();
        let settings = gio::Settings::new_full(&schema().unwrap(), Some(&backend), None);
        (Preferences(Some(settings.clone())), settings)
    }

    #[test]
    fn guarda_so_o_que_foi_ajustado() {
        let (preferences, _) = in_memory();
        assert_eq!(preferences.choice(), Change::default());

        let mut change = Change {
            power: Some(true),
            color: Some(BLUE),
            brightness: None,
        };
        preferences.save_choice(&change);
        change.power = None;
        assert_eq!(preferences.choice(), change);

        preferences.save_choice(&Change {
            brightness: Some(4),
            ..Change::default()
        });
        change.brightness = Some(4);
        assert_eq!(preferences.choice(), change);

        preferences.forget_choice();
        assert_eq!(preferences.choice(), Change::default());
    }

    #[test]
    fn guarda_a_cor_original_uma_unica_vez() {
        let (preferences, _) = in_memory();
        preferences.remember_original_slot(RED);
        preferences.remember_original_slot(BLUE);
        assert_eq!(preferences.color(ORIGINAL_SLOT), Some(RED));
        preferences.forget_choice();
        assert_eq!(preferences.color(ORIGINAL_SLOT), Some(RED));
    }

    #[test]
    fn guarda_a_sincronizacao() {
        let (preferences, _) = in_memory();
        assert!(!preferences.sync());
        preferences.set_sync(true);
        assert!(preferences.sync());
        preferences.forget_choice();
        assert!(preferences.sync(), "não faz parte da última escolha");
    }

    #[test]
    fn ignora_cor_invalida() {
        let (preferences, settings) = in_memory();
        settings.set_string(COLOR, "azul").unwrap();
        assert_eq!(preferences.choice(), Change::default());
    }

    #[test]
    fn funciona_sem_o_esquema() {
        let preferences = Preferences::default();
        preferences.save_choice(&Change {
            color: Some(BLUE),
            ..Change::default()
        });
        preferences.remember_original_slot(RED);
        assert_eq!(preferences.choice(), Change::default());
    }
}
