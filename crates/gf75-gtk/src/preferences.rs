// SPDX-License-Identifier: GPL-3.0-or-later

//! Escolhas do usuário, guardadas com GSettings.

use gf75_core::{Change, Effect, Rgb, Style};
use gtk::prelude::*;
use gtk::{gio, glib};

use crate::APP_ID;

const COLOR: &str = "color";
const BRIGHTNESS: &str = "brightness";
const EFFECT: &str = "effect";
const SPEED: &str = "speed";
const MULTICOLOR: &str = "multicolor";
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

    /// Último efeito aplicado pelo app, com os ajustes dele.
    pub fn choice(&self) -> Change {
        let choice = Change {
            power: None,
            style: self
                .number(EFFECT)
                .and_then(Effect::new)
                .filter(|effect| effect.is_validated())
                .map(Style::Effect),
            color: self.color(COLOR),
            multicolor: self
                .0
                .as_ref()
                .is_some_and(|settings| settings.boolean(MULTICOLOR)),
            brightness: self
                .number(BRIGHTNESS)
                .filter(|level| (1..=9).contains(level)),
            speed: self
                .number(SPEED)
                .filter(|speed| (1..=5).contains(speed))
                .map(|speed| speed - 1),
        };
        // Versões anteriores só guardavam os ajustes da cor fixa.
        let fixed = self.number(EFFECT) == Some(1) || !choice.is_empty();
        Change {
            style: choice.style.or(fixed.then_some(Style::Fixed)),
            ..choice
        }
    }

    /// Guarda só o que foi ajustado. Trocar de efeito esquece os ajustes do anterior.
    pub fn save_choice(&self, change: &Change) {
        if let Some(style) = change.style {
            if self.choice().style != Some(style) {
                self.forget_choice();
            }
            let number = match style {
                Style::Fixed => 1,
                Style::Effect(effect) => effect.number(),
            };
            self.set(EFFECT, i32::from(number));
        }
        if change.color.is_some() || change.multicolor {
            self.set(MULTICOLOR, change.multicolor);
        }
        if change.multicolor
            && let Some(settings) = &self.0
        {
            settings.reset(COLOR);
        }
        if let Some(speed) = change.speed {
            self.set(SPEED, i32::from(speed) + 1);
        }
        if let Some(color) = change.color {
            self.set(COLOR, color.to_string());
        }
        if let Some(level) = change.brightness {
            self.set(BRIGHTNESS, i32::from(level));
        }
    }

    pub fn forget_choice(&self) {
        if let Some(settings) = &self.0 {
            for key in [EFFECT, COLOR, MULTICOLOR, BRIGHTNESS, SPEED] {
                settings.reset(key);
            }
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

    fn number(&self, key: &str) -> Option<u8> {
        u8::try_from(self.0.as_ref()?.int(key)).ok()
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
            style: Some(Style::Fixed),
            color: Some(BLUE),
            ..Change::default()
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
    fn guarda_o_efeito_com_os_ajustes_dele() {
        let (preferences, settings) = in_memory();
        let swirl = Change {
            style: Effect::new(6).map(Style::Effect),
            color: Some(BLUE),
            brightness: Some(3),
            speed: Some(0),
            ..Change::default()
        };
        preferences.save_choice(&swirl);
        assert_eq!(preferences.choice(), swirl);

        preferences.save_choice(&Change {
            multicolor: true,
            style: swirl.style,
            ..Change::default()
        });
        let expected = Change {
            color: None,
            multicolor: true,
            ..swirl
        };
        assert_eq!(preferences.choice(), expected);

        let rainbow = Change {
            style: Effect::new(3).map(Style::Effect),
            ..Change::default()
        };
        preferences.save_choice(&rainbow);
        assert_eq!(preferences.choice(), rainbow);

        // Desligar não muda a escolha, e um efeito não validado é ignorado.
        preferences.save_choice(&Change {
            power: Some(false),
            ..Change::default()
        });
        assert_eq!(preferences.choice(), rainbow);
        settings.set_int(EFFECT, 9).unwrap();
        assert_eq!(preferences.choice(), Change::default());
    }

    #[test]
    fn escolha_da_versao_anterior_vale_para_a_cor_fixa() {
        let (preferences, settings) = in_memory();
        settings.set_string(COLOR, "#3584e4").unwrap();
        assert_eq!(preferences.choice().style, Some(Style::Fixed));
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
