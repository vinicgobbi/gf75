// SPDX-License-Identifier: GPL-3.0-or-later

//! Escolhas do usuário, guardadas com GSettings.

use std::time::{Duration, SystemTime};

use gf75_core::{
    Activation, Change, ColorSource, DEFAULT_REACTION_COLOR, Effect, Lighting, Mode,
    ReactionEffect, ReactionSettings, Rgb, Settings, Style, Version,
};
use gtk::prelude::*;
use gtk::{gio, glib};

use crate::APP_ID;

const COLOR: &str = "color";
const BRIGHTNESS: &str = "brightness";
const EFFECT: &str = "effect";
const SPEED: &str = "speed";
const MULTICOLOR: &str = "multicolor";
const ORIGINAL_SLOT: &str = "original-slot-color";
const LAST_LIGHTING: &str = "last-lighting";
/// Versão do formato guardado em `last-lighting`.
const LIGHTING_FORMAT: &str = "1";
const SYNC: &str = "sync-accent-color";
const BACKGROUND: &str = "run-in-background";
const AUTOSTART: &str = "autostart";
const REACTION: &str = "audio-reaction";
const REACTION_SOURCE: &str = "audio-color-source";
const REACTION_EFFECT: &str = "audio-effect";
const REACTION_COLOR: &str = "audio-color";
const REACTION_COLORS: &str = "audio-colors";
const SILENCE_TIMEOUT: &str = "audio-silence-timeout";
const CHECK_UPDATES: &str = "check-updates";
const PRERELEASES: &str = "include-prereleases";
const LAST_CHECK: &str = "last-update-check";
const IGNORED_VERSION: &str = "ignored-version";
const REACTION_KEYS: [&str; 6] = [
    REACTION,
    REACTION_SOURCE,
    REACTION_EFFECT,
    REACTION_COLOR,
    REACTION_COLORS,
    SILENCE_TIMEOUT,
];

/// De onde vem a cor da reação, sem as cores em si.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SourceKind {
    #[default]
    System,
    Custom,
    Multicolor,
    Gradient,
}

/// Escolhas da reação como guardadas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionChoices {
    pub activation: Activation,
    pub source: SourceKind,
    pub effect: ReactionEffect,
    pub color: Option<Rgb>,
    pub colors: Vec<Rgb>,
}

impl Default for ReactionChoices {
    fn default() -> Self {
        Self {
            activation: Activation::Off,
            source: SourceKind::System,
            effect: ReactionEffect::Pulse,
            color: None,
            colors: Vec::new(),
        }
    }
}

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

    /// Escolhas da reação ao áudio. Valores inválidos, editados por fora, valem
    /// como o padrão: reação desligada e cor do sistema.
    pub fn reaction(&self) -> ReactionSettings {
        let Some(settings) = &self.0 else {
            return ReactionSettings::default();
        };
        let source = match settings.string(REACTION_SOURCE).as_str() {
            "custom" => self
                .color(REACTION_COLOR)
                .map_or(ColorSource::System, ColorSource::Custom),
            "multicolor" => ColorSource::Rainbow,
            "colors" => ColorSource::Gradient(
                settings
                    .strv(REACTION_COLORS)
                    .iter()
                    .filter_map(|color| color.parse().ok())
                    .collect(),
            ),
            _ => ColorSource::System,
        };
        let seconds = u64::try_from(settings.int(SILENCE_TIMEOUT))
            .unwrap_or(10)
            .max(1);
        ReactionSettings {
            fallback: self.color(REACTION_COLOR).unwrap_or(DEFAULT_REACTION_COLOR),
            activation: settings.string(REACTION).parse().unwrap_or(Activation::Off),
            source,
            effect: settings.string(REACTION_EFFECT).parse().unwrap_or_default(),
            silence_timeout: Duration::from_secs(seconds),
        }
    }

    /// Escolhas da reação como guardadas, para mostrar nos controles. Ao
    /// contrário de [`Self::reaction`], mantém a cor definida e as cores do
    /// gradiente mesmo quando a fonte em uso é outra.
    pub fn reaction_choices(&self) -> ReactionChoices {
        let Some(settings) = &self.0 else {
            return ReactionChoices::default();
        };
        ReactionChoices {
            activation: settings.string(REACTION).parse().unwrap_or_default(),
            source: match settings.string(REACTION_SOURCE).as_str() {
                "custom" => SourceKind::Custom,
                "multicolor" => SourceKind::Multicolor,
                "colors" => SourceKind::Gradient,
                _ => SourceKind::System,
            },
            effect: settings.string(REACTION_EFFECT).parse().unwrap_or_default(),
            color: self.color(REACTION_COLOR),
            colors: settings
                .strv(REACTION_COLORS)
                .iter()
                .filter_map(|color| color.parse().ok())
                .collect(),
        }
    }

    pub fn set_activation(&self, activation: Activation) {
        self.set(REACTION, activation.to_string());
    }

    pub fn set_source_kind(&self, source: SourceKind) {
        self.set(
            REACTION_SOURCE,
            match source {
                SourceKind::System => "system",
                SourceKind::Custom => "custom",
                SourceKind::Multicolor => "multicolor",
                SourceKind::Gradient => "colors",
            },
        );
    }

    pub fn set_reaction_effect(&self, effect: ReactionEffect) {
        self.set(REACTION_EFFECT, effect.to_string());
    }

    pub fn set_reaction_color(&self, color: Rgb) {
        self.set(REACTION_COLOR, color.to_string());
    }

    pub fn set_reaction_colors(&self, colors: &[Rgb]) {
        let colors: Vec<String> = colors.iter().map(Rgb::to_string).collect();
        self.set(REACTION_COLORS, colors);
    }

    /// Mostra e guarda o tempo de silêncio, sem código no meio.
    pub fn bind_silence_seconds(&self, row: &adw::SpinRow) {
        self.bind(SILENCE_TIMEOUT, row, "value");
    }

    #[cfg(test)]
    pub fn set_silence_seconds(&self, seconds: u32) {
        self.set(
            SILENCE_TIMEOUT,
            i32::try_from(seconds.clamp(1, 120)).unwrap_or(10),
        );
    }

    /// Chama `on_change` com as escolhas da reação sempre que alguma mudar, pela
    /// interface ou por fora, como pelo `gsettings`.
    pub fn connect_reaction(&self, on_change: impl Fn(ReactionSettings) + 'static) {
        let Some(settings) = &self.0 else {
            return;
        };
        let preferences = self.clone();
        let on_change = std::rc::Rc::new(on_change);
        for key in REACTION_KEYS {
            let (preferences, on_change) = (preferences.clone(), on_change.clone());
            settings.connect_changed(Some(key), move |_, _| on_change(preferences.reaction()));
        }
    }

    /// Guarda a cor da posição livre só na primeira vez, antes de o app trocá-la.
    pub fn remember_original_slot(&self, color: Rgb) {
        if self.color(ORIGINAL_SLOT).is_none() {
            self.set(ORIGINAL_SLOT, color.to_string());
        }
    }

    /// Último estado lido do teclado. Um valor inválido ou de outra versão
    /// conta como ausente.
    pub fn last_lighting(&self) -> Option<Lighting> {
        decode(&self.0.as_ref()?.string(LAST_LIGHTING))
    }

    /// Guarda o estado lido, só se mudou.
    pub fn save_lighting(&self, lighting: &Lighting) {
        if self.last_lighting().as_ref() != Some(lighting) {
            self.set(LAST_LIGHTING, encode(lighting));
        }
    }

    /// Se o app pode procurar atualizações sozinho. Sem onde guardar a data da
    /// última verificação, só pelo menu.
    pub fn check_updates(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|settings| settings.boolean(CHECK_UPDATES))
    }

    pub fn bind_check_updates(&self, row: &adw::SwitchRow) {
        self.bind(CHECK_UPDATES, row, "active");
    }

    #[cfg(test)]
    pub fn set_check_updates(&self, on: bool) {
        self.set(CHECK_UPDATES, on);
    }

    pub fn prereleases(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|settings| settings.boolean(PRERELEASES))
    }

    pub fn bind_prereleases(&self, row: &adw::SwitchRow) {
        self.bind(PRERELEASES, row, "active");
    }

    #[cfg(test)]
    pub fn set_prereleases(&self, on: bool) {
        self.set(PRERELEASES, on);
    }

    pub fn last_check(&self) -> Option<SystemTime> {
        let seconds = u64::try_from(self.0.as_ref()?.int64(LAST_CHECK)).ok()?;
        SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
    }

    pub fn set_last_check(&self, time: SystemTime) {
        if let Ok(elapsed) = time.duration_since(SystemTime::UNIX_EPOCH) {
            self.set(LAST_CHECK, elapsed.as_secs() as i64);
        }
    }

    pub fn ignored_version(&self) -> Option<Version> {
        Version::parse(&self.0.as_ref()?.string(IGNORED_VERSION)).ok()
    }

    pub fn set_ignored_version(&self, version: &Version) {
        self.set(IGNORED_VERSION, version.to_string());
    }

    /// Avisa quando muda a opção de segundo plano.
    pub fn connect_background(&self, on_change: impl Fn() + 'static) {
        if let Some(settings) = &self.0 {
            settings.connect_changed(Some(BACKGROUND), move |_, _| on_change());
        }
    }

    /// Avisa quando muda o que conta como atualização.
    pub fn connect_updates(&self, on_change: impl Fn() + Clone + 'static) {
        if let Some(settings) = &self.0 {
            for key in [PRERELEASES, IGNORED_VERSION] {
                let on_change = on_change.clone();
                settings.connect_changed(Some(key), move |_, _| on_change());
            }
        }
    }

    /// Um valor inválido, editado por fora, conta como ausente.
    fn color(&self, key: &str) -> Option<Rgb> {
        self.0.as_ref()?.string(key).parse().ok()
    }

    fn number(&self, key: &str) -> Option<u8> {
        u8::try_from(self.0.as_ref()?.int(key)).ok()
    }

    /// Liga uma opção direta a uma propriedade, nos dois sentidos.
    fn bind(&self, key: &str, object: &impl IsA<glib::Object>, property: &str) {
        if let Some(settings) = &self.0 {
            settings.bind(key, object, property).build();
        }
    }

    fn set(&self, key: &str, value: impl Into<glib::Variant>) {
        if let Some(settings) = &self.0
            && let Err(error) = settings.set_value(key, &value.into())
        {
            glib::g_warning!("gf75", "Não foi possível guardar {key}: {error}");
        }
    }
}

/// `1|modo|cor|brilho|posição livre|efeitos`, com os 17 efeitos separados por
/// vírgula, cada um como `cor:brilho:velocidade`. Sem cor, `-`.
fn encode(lighting: &Lighting) -> String {
    let color =
        |color: Option<Rgb>| color.map_or_else(|| "-".to_owned(), |color| color.to_string());
    let mode = match lighting.mode {
        Mode::Off => "off".to_owned(),
        Mode::Fixed => "fixed".to_owned(),
        Mode::Effect(effect) => effect.number().to_string(),
        Mode::Other => "other".to_owned(),
    };
    let effects: Vec<String> = lighting
        .effects
        .iter()
        .map(|settings| {
            format!(
                "{}:{}:{}",
                color(settings.color),
                settings.brightness,
                settings.speed
            )
        })
        .collect();
    [
        LIGHTING_FORMAT.to_owned(),
        mode,
        color(lighting.color),
        lighting.brightness.to_string(),
        lighting.custom_slot.to_string(),
        effects.join(","),
    ]
    .join("|")
}

fn decode(text: &str) -> Option<Lighting> {
    let color = |text: &str| match text {
        "-" => Some(None),
        text => text.parse().ok().map(Some),
    };
    let level = |text: &str, max: u8| text.parse::<u8>().ok().filter(|value| *value <= max);
    let parts: Vec<&str> = text.split('|').collect();
    let [format, mode, fixed, brightness, slot, effects] = parts[..] else {
        return None;
    };
    if format != LIGHTING_FORMAT {
        return None;
    }
    let mode = match mode {
        "off" => Mode::Off,
        "fixed" => Mode::Fixed,
        "other" => Mode::Other,
        number => {
            let effect = Effect::new(number.parse().ok()?)?;
            // Um efeito que deixou de ser controlado pelo app conta como desconhecido.
            if effect.is_validated() {
                Mode::Effect(effect)
            } else {
                Mode::Other
            }
        }
    };
    let mut parsed = [Settings::default(); 17];
    let effects: Vec<&str> = effects.split(',').collect();
    if effects.len() != parsed.len() {
        return None;
    }
    for (settings, text) in parsed.iter_mut().zip(effects) {
        let [effect_color, effect_brightness, speed] = text.split(':').collect::<Vec<_>>()[..]
        else {
            return None;
        };
        *settings = Settings {
            color: color(effect_color)?,
            brightness: level(effect_brightness, 9)?,
            speed: level(speed, Effect::MAX_SPEED)?,
        };
    }
    Some(Lighting {
        mode,
        color: color(fixed)?,
        brightness: level(brightness, 9)?,
        custom_slot: slot.parse().ok()?,
        effects: parsed,
    })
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
    fn guarda_e_le_o_ultimo_estado() {
        let (preferences, settings) = in_memory();
        assert_eq!(preferences.last_lighting(), None);
        let mut lighting = Lighting::fallback();
        lighting.effects[4] = Settings {
            color: None,
            brightness: 3,
            speed: 4,
        };
        for mode in [
            Mode::Off,
            Mode::Fixed,
            Mode::Other,
            Mode::Effect(Effect::new(6).unwrap()),
        ] {
            lighting.mode = mode;
            lighting.color = (mode != Mode::Off).then_some(BLUE);
            preferences.save_lighting(&lighting);
            assert_eq!(preferences.last_lighting(), Some(lighting), "{mode:?}");
        }
        assert!(
            settings
                .string(LAST_LIGHTING)
                .starts_with("1|6|#3584E4|9|#FFFFFF|")
        );
    }

    #[test]
    fn ignora_estado_guardado_invalido() {
        let valid = encode(&Lighting::fallback());
        let effects = valid.rsplit('|').next().unwrap().to_owned();
        let cases = [
            String::new(),
            "lixo".into(),
            valid.replacen("1|", "2|", 1),
            valid.replace("|fixed|", "|19|"),
            valid.replace("|fixed|", "|azul|"),
            valid.replacen("|9|", "|10|", 1),
            valid.replace(&effects, "-:9:2"),
            valid.replacen(":9:2", ":9:5", 1),
            valid.replacen("#FFFFFF", "#GGGGGG", 1),
            format!("{valid}|extra"),
        ];
        for text in &cases {
            assert_eq!(decode(text), None, "{text}");
        }
        assert_eq!(decode(&valid), Some(Lighting::fallback()));
        // O efeito 9 não acendeu na validação e não é controlado pelo app.
        assert_eq!(
            decode(&valid.replace("|fixed|", "|9|")).map(|lighting| lighting.mode),
            Some(Mode::Other)
        );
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
    fn le_as_escolhas_da_reacao() {
        let (preferences, settings) = in_memory();
        assert_eq!(preferences.reaction(), ReactionSettings::default());

        settings.set_string(REACTION, "media").unwrap();
        settings.set_string(REACTION_SOURCE, "custom").unwrap();
        settings.set_string(REACTION_COLOR, "#ff0000").unwrap();
        settings.set_int(SILENCE_TIMEOUT, 30).unwrap();
        settings.set_string(REACTION_EFFECT, "waves").unwrap();
        let reaction = preferences.reaction();
        assert_eq!(reaction.activation, Activation::Media);
        assert_eq!(reaction.source, ColorSource::Custom(RED));
        assert_eq!(reaction.effect, ReactionEffect::Waves);
        assert_eq!(reaction.silence_timeout, Duration::from_secs(30));

        // Com a cor do sistema, a escolhida fica de reserva.
        assert_eq!(reaction.fallback, RED);
        settings.set_string(REACTION_SOURCE, "system").unwrap();
        assert_eq!(preferences.reaction().source, ColorSource::System);
        assert_eq!(preferences.reaction().fallback, RED);
        settings.set_string(REACTION_SOURCE, "custom").unwrap();

        // Cor definida inválida volta à do sistema.
        settings.set_string(REACTION_COLOR, "vermelho").unwrap();
        assert_eq!(preferences.reaction().source, ColorSource::System);

        settings.set_string(REACTION_SOURCE, "colors").unwrap();
        settings
            .set_strv(REACTION_COLORS, ["#ff0000", "azul", "#3584e4"])
            .unwrap();
        assert_eq!(
            preferences.reaction().source,
            ColorSource::Gradient(vec![RED, BLUE])
        );
    }

    #[test]
    fn guarda_as_escolhas_da_reacao() {
        let (preferences, _) = in_memory();
        assert_eq!(preferences.reaction_choices(), ReactionChoices::default());

        preferences.set_activation(Activation::Always);
        preferences.set_source_kind(SourceKind::Gradient);
        preferences.set_reaction_color(RED);
        preferences.set_reaction_colors(&[RED, BLUE]);
        preferences.set_silence_seconds(500);
        preferences.set_reaction_effect(ReactionEffect::Spectrum);
        let choices = preferences.reaction_choices();
        assert_eq!(
            choices,
            ReactionChoices {
                activation: Activation::Always,
                source: SourceKind::Gradient,
                effect: ReactionEffect::Spectrum,
                color: Some(RED),
                colors: vec![RED, BLUE],
            }
        );
        assert_eq!(
            preferences.reaction().silence_timeout,
            Duration::from_secs(120)
        );
        // A cor definida continua guardada com o gradiente em uso.
        assert_eq!(
            preferences.reaction().source,
            ColorSource::Gradient(vec![RED, BLUE])
        );
        preferences.set_source_kind(SourceKind::Custom);
        assert_eq!(preferences.reaction().source, ColorSource::Custom(RED));
        preferences.set_source_kind(SourceKind::Multicolor);
        assert_eq!(preferences.reaction().source, ColorSource::Rainbow);
        assert_eq!(
            preferences.reaction_choices().source,
            SourceKind::Multicolor
        );
    }

    #[test]
    fn avisa_quando_a_reacao_muda() {
        // O aviso chega pelo contexto da thread em que as preferências foram
        // criadas: um contexto próprio não depende dos outros testes.
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| {
                let (preferences, settings) = in_memory();
                let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
                let record = seen.clone();
                preferences.connect_reaction(move |reaction| {
                    record.borrow_mut().push(reaction.activation)
                });
                settings.set_string(REACTION, "always").unwrap();
                while context.iteration(false) {}
                settings.set_string(REACTION, "off").unwrap();
                while context.iteration(false) {}
                assert_eq!(*seen.borrow(), [Activation::Always, Activation::Off]);
            })
            .unwrap();
    }

    #[test]
    fn guarda_as_escolhas_de_atualizacao() {
        let (preferences, settings) = in_memory();
        assert!(preferences.check_updates());
        assert!(!preferences.prereleases());
        assert_eq!(preferences.last_check(), Some(SystemTime::UNIX_EPOCH));
        assert_eq!(preferences.ignored_version(), None);

        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let version = Version::parse("0.8.0-beta.1").unwrap();
        preferences.set_check_updates(false);
        preferences.set_last_check(time);
        preferences.set_prereleases(true);
        preferences.set_ignored_version(&version);
        assert!(!preferences.check_updates());
        assert!(preferences.prereleases());
        assert_eq!(preferences.last_check(), Some(time));
        assert_eq!(preferences.ignored_version(), Some(version));

        // Valores inválidos, editados por fora.
        settings.set_string(IGNORED_VERSION, "1.x").unwrap();
        settings.set_int64(LAST_CHECK, -5).unwrap();
        assert_eq!(preferences.ignored_version(), None);
        assert_eq!(preferences.last_check(), None);

        // Sem o esquema, nada é verificado sozinho.
        assert!(!Preferences::default().check_updates());
    }

    #[test]
    fn avisa_quando_muda_o_que_conta_como_atualizacao() {
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| {
                let (preferences, _) = in_memory();
                let changes = std::rc::Rc::new(std::cell::Cell::new(0));
                let count = changes.clone();
                preferences.connect_updates(move || count.set(count.get() + 1));
                preferences.set_check_updates(false);
                while context.iteration(false) {}
                assert_eq!(changes.get(), 0);
                preferences.set_prereleases(true);
                while context.iteration(false) {}
                assert_eq!(changes.get(), 1);
                preferences.set_ignored_version(&Version::new(0, 8, 0));
                while context.iteration(false) {}
                assert_eq!(changes.get(), 2);
            })
            .unwrap();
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
        assert_eq!(preferences.reaction(), ReactionSettings::default());
    }
}
