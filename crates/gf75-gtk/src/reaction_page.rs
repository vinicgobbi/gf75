// SPDX-License-Identifier: GPL-3.0-or-later

//! Aba da reação ao áudio (issue #43).
//!
//! Ao contrário da iluminação, que espera o "Aplicar", as escolhas daqui valem na
//! hora: nada é gravado no teclado, então não há o que confirmar. Elas ficam no
//! GSettings, e o worker acompanha cada mudança.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::color_section::{ColorGrid, accent_description, color_button, from_rgba, to_rgba};
use crate::i18n::tr;
use crate::keyboard_preview::KeyboardPreview;
use crate::settings::{Preferences, ReactionChoices, SourceKind};
use adw::prelude::*;
use gf75_core::{
    Accent, Activation, DEFAULT_REACTION_COLOR as DEFAULT_COLOR, Frame, Layout, Lighting,
    ReactionEffect, Rgb, StaticScene,
};

/// Gradiente oferecido ao escolher "Várias cores" pela primeira vez.
const DEFAULT_GRADIENT: [Rgb; 2] = [Rgb::new(0xff, 0x00, 0x00), Rgb::new(0x00, 0x00, 0xff)];
const MIN_COLORS: usize = 2;
const MAX_COLORS: usize = 8;

/// Na mesma ordem da lista de `mode`.
const ACTIVATIONS: [Activation; 3] = [Activation::Off, Activation::Always, Activation::Media];

/// Cor do gradiente, com o seletor e o botão de remover.
struct ColorRow {
    row: adw::ActionRow,
    button: gtk::ColorDialogButton,
    remove: gtk::Button,
}

pub struct ReactionPage {
    pub page: adw::PreferencesPage,
    preview: KeyboardPreview,
    /// Diz por que a reação não está disponível.
    unsupported: adw::PreferencesGroup,
    reaction: adw::PreferencesGroup,
    mode: adw::ComboRow,
    effect: adw::ComboRow,
    /// Explica o ícone de microfone, enquanto a reação está ligada.
    microphone: adw::ActionRow,
    silence: adw::SpinRow,
    /// Como na iluminação: cor do sistema, grade, outra cor e, além dela, o
    /// gradiente de várias cores.
    sync: adw::SwitchRow,
    palette: ColorGrid,
    custom: gtk::ColorDialogButton,
    /// Marcado quando o gradiente está em uso.
    gradient_check: gtk::CheckButton,
    /// Par de `gradient_check` que não aparece: representa todas as outras cores,
    /// para ele ser um botão de opção, que não se desmarca com outro clique.
    other_check: gtk::CheckButton,
    colors: adw::PreferencesGroup,
    rows: RefCell<Vec<ColorRow>>,
    add: adw::ActionRow,
    preferences: Preferences,
    /// Ignora os avisos dos controles enquanto as escolhas são mostradas neles.
    updating: Cell<bool>,
    /// Estado do teclado sem a reação, mostrado quando ela não está enviando.
    still: Cell<Option<Lighting>>,
    live: Cell<bool>,
    /// O modo direto foi testado na revisão do teclado conectado.
    supported: Cell<bool>,
    accent: Cell<Accent>,
    /// O sistema já informou uma cor. A última continua valendo se ela sumir.
    accent_seen: Cell<bool>,
}

impl ReactionPage {
    pub fn new(preferences: Preferences) -> Rc<Self> {
        let mode = adw::ComboRow::builder()
            .title(tr("React to Audio", "Reagir ao áudio"))
            .model(&gtk::StringList::new(&[
                tr("Off", "Desligado"),
                tr("Always", "Sempre"),
                tr("While Media Plays", "Com mídia tocando"),
            ]))
            // Ao lado do título, a escolha seria cortada em janelas estreitas.
            .use_subtitle(true)
            .build();
        let effect = adw::ComboRow::builder()
            .title(tr("Effect", "Efeito"))
            .model(&gtk::StringList::new(&ReactionEffect::ALL.map(effect_name)))
            .build();
        let microphone = adw::ActionRow::builder()
            .title(tr("Microphone Icon", "Ícone de microfone"))
            .subtitle(tr(
                "GNOME shows it while the sound is read. The microphone is not used.",
                "O GNOME o mostra enquanto o som é lido. O microfone não é usado.",
            ))
            .activatable(false)
            .build();
        microphone.add_prefix(&gtk::Image::from_icon_name(
            "audio-input-microphone-symbolic",
        ));
        let silence = adw::SpinRow::builder()
            .title(tr("Silence Before Stopping", "Silêncio para parar"))
            .subtitle(tr(
                "Seconds without sound before the keyboard returns to its effect",
                "Segundos sem som até o teclado voltar ao efeito dele",
            ))
            .adjustment(&gtk::Adjustment::new(10.0, 1.0, 120.0, 1.0, 5.0, 0.0))
            .build();
        let reaction = adw::PreferencesGroup::builder()
            .title(tr("Audio Reaction", "Reação ao áudio"))
            .description(tr(
                "The keys light up with the computer's sound. Works only over the USB \
                 cable, and nothing is written to the keyboard: when the reaction stops \
                 or the app closes, it returns to its own effect.",
                "As teclas acendem com o som do computador. Funciona só pelo cabo USB, e \
                 nada é gravado no teclado: quando a reação para ou o app fecha, ele volta \
                 ao efeito dele.",
            ))
            .build();
        reaction.add(&mode);
        reaction.add(&effect);
        reaction.add(&silence);
        reaction.add(&microphone);

        let sync = adw::SwitchRow::builder()
            .title(tr("Use System Color", "Usar cor do sistema"))
            .build();
        let palette = ColorGrid::new();
        // Com o multicolorido são 11, em duas linhas parecidas.
        palette.grid.set_max_children_per_line(6);
        let grid_row = adw::PreferencesRow::builder()
            .child(&palette.grid)
            .activatable(false)
            .focusable(false)
            .build();
        let custom = color_button();
        let custom_row = adw::ActionRow::builder()
            .title(tr("Other Color", "Outra cor"))
            .activatable_widget(&custom)
            // O foco fica no botão, sem uma segunda parada na linha.
            .focusable(false)
            .build();
        custom_row.add_suffix(&custom);
        let other_check = gtk::CheckButton::builder().active(true).build();
        let gradient_check = gtk::CheckButton::builder()
            .group(&other_check)
            .valign(gtk::Align::Center)
            .build();
        let gradient = adw::ActionRow::builder()
            .title(tr("Several Colors", "Várias cores"))
            .subtitle(tr(
                "From the left to the right of the keyboard",
                "Da esquerda para a direita do teclado",
            ))
            .activatable_widget(&gradient_check)
            .focusable(false)
            .build();
        gradient.add_suffix(&gradient_check);
        let colors = adw::PreferencesGroup::builder()
            .title(tr("Color", "Cor"))
            .build();
        colors.add(&sync);
        colors.add(&grid_row);
        colors.add(&custom_row);
        colors.add(&gradient);
        let add = adw::ActionRow::builder()
            .title(tr("Add Color", "Adicionar cor"))
            .activatable(true)
            .build();
        add.add_prefix(&gtk::Image::from_icon_name("list-add-symbolic"));
        colors.add(&add);

        let preview = KeyboardPreview::new(Layout::f75());
        let shown = adw::PreferencesGroup::new();
        shown.add(&preview);

        let reason = adw::ActionRow::builder()
            .title(tr("Not Available", "Indisponível"))
            .subtitle(tr(
                "The audio reaction was not tested on this keyboard's revision",
                "A reação ao áudio não foi testada na revisão deste teclado",
            ))
            .activatable(false)
            .build();
        reason.add_prefix(&gtk::Image::from_icon_name("dialog-information-symbolic"));
        let unsupported = adw::PreferencesGroup::builder().visible(false).build();
        unsupported.add(&reason);

        let page = adw::PreferencesPage::new();
        page.add(&shown);
        page.add(&unsupported);
        page.add(&reaction);
        page.add(&colors);

        let page = Rc::new(Self {
            page,
            preview,
            unsupported,
            reaction,
            mode,
            effect,
            microphone,
            silence,
            sync,
            palette,
            custom,
            gradient_check,
            other_check,
            colors,
            rows: RefCell::default(),
            add,
            preferences,
            updating: Cell::default(),
            still: Cell::default(),
            live: Cell::default(),
            supported: Cell::new(true),
            accent: Cell::default(),
            accent_seen: Cell::default(),
        });
        page.connect();
        page.refresh();
        page
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.mode.connect_selected_notify(move |row| {
            if let Some(page) = weak.upgrade()
                && !page.updating.get()
                && let Some(activation) = ACTIVATIONS.get(row.selected() as usize)
            {
                page.preferences.set_activation(*activation);
                page.refresh();
            }
        });

        let weak = Rc::downgrade(self);
        self.effect.connect_selected_notify(move |row| {
            if let Some(page) = weak.upgrade()
                && !page.updating.get()
                && let Some(effect) = ReactionEffect::ALL.get(row.selected() as usize)
            {
                page.preferences.set_reaction_effect(*effect);
                page.refresh();
            }
        });

        let weak = Rc::downgrade(self);
        self.silence.connect_value_notify(move |row| {
            if let Some(page) = weak.upgrade()
                && !page.updating.get()
            {
                page.preferences
                    .set_silence_seconds(row.value().round() as u32);
            }
        });

        let weak = Rc::downgrade(self);
        self.sync.connect_active_notify(move |row| {
            if let Some(page) = weak.upgrade()
                && !page.updating.get()
            {
                if row.is_active() {
                    page.preferences.set_source_kind(SourceKind::System);
                } else {
                    // Sem a cor do sistema, volta a valer a cor escolhida.
                    page.choose_color(page.preferences.reaction_choices().color);
                }
                page.refresh();
            }
        });

        for (button, color) in &self.palette.presets {
            let (weak, color) = (Rc::downgrade(self), *color);
            button.connect_clicked(move |_| {
                if let Some(page) = weak.upgrade()
                    && !page.updating.get()
                {
                    page.choose_color(Some(color));
                    page.refresh();
                }
            });
        }

        let weak = Rc::downgrade(self);
        self.palette.multicolor.connect_clicked(move |_| {
            if let Some(page) = weak.upgrade()
                && !page.updating.get()
            {
                page.preferences.set_source_kind(SourceKind::Multicolor);
                page.refresh();
            }
        });

        // Só muda quando o usuário confirma a cor na janela de escolha.
        let weak = Rc::downgrade(self);
        self.custom.connect_rgba_notify(move |button| {
            if let Some(page) = weak.upgrade()
                && !page.updating.get()
            {
                page.choose_color(Some(from_rgba(&button.rgba())));
                page.refresh();
            }
        });

        let weak = Rc::downgrade(self);
        self.gradient_check.connect_active_notify(move |check| {
            if let Some(page) = weak.upgrade()
                && !page.updating.get()
                && check.is_active()
            {
                // A primeira escolha já começa com cores, para a reação mudar na hora.
                if page.preferences.reaction_choices().colors.len() < MIN_COLORS {
                    page.preferences.set_reaction_colors(&DEFAULT_GRADIENT);
                }
                page.preferences.set_source_kind(SourceKind::Gradient);
                page.refresh();
            }
        });

        let weak = Rc::downgrade(self);
        self.add.connect_activated(move |_| {
            if let Some(page) = weak.upgrade() {
                let mut colors = page.preferences.reaction_choices().colors;
                if colors.len() < MAX_COLORS {
                    // Repete a última, para o usuário só trocar a que acabou de surgir.
                    colors.push(colors.last().copied().unwrap_or(DEFAULT_COLOR));
                    page.preferences.set_reaction_colors(&colors);
                    page.refresh();
                }
            }
        });
    }

    /// Em uma revisão em que a reação não foi testada, as escolhas ficam guardadas,
    /// mas não podem ser mudadas.
    pub fn set_supported(self: &Rc<Self>, supported: bool) {
        if self.supported.replace(supported) != supported {
            self.unsupported.set_visible(!supported);
            self.reaction.set_sensitive(supported);
            self.colors.set_sensitive(supported);
            self.refresh();
        }
    }

    /// Sem uma cor do sistema, a opção fica desativada e explica o motivo. Ela
    /// continua ligada se for a escolha guardada, porque será retomada.
    pub fn set_accent(self: &Rc<Self>, accent: Accent) {
        self.accent.set(accent);
        if accent.color().is_some() {
            self.accent_seen.set(true);
        }
        self.refresh();
    }

    /// A cor única em uso, para marcar na grade. Com a cor do sistema, só há uma
    /// se ele nunca informou a dele: a reserva, como na reação.
    fn single_color(&self, choices: &ReactionChoices) -> Option<Rgb> {
        match choices.source {
            SourceKind::Custom => choices.color,
            SourceKind::System
                if !self.accent_seen.get() && self.accent.get() != Accent::Checking =>
            {
                Some(choices.color.unwrap_or(DEFAULT_COLOR))
            }
            _ => None,
        }
    }

    pub fn is_supported(&self) -> bool {
        self.supported.get()
    }

    /// Uma cor só, que deixa de seguir a do sistema. Sem uma cor, a padrão.
    fn choose_color(&self, color: Option<Rgb>) {
        self.preferences
            .set_reaction_color(color.unwrap_or(DEFAULT_COLOR));
        self.preferences.set_source_kind(SourceKind::Custom);
    }

    /// Mostra as escolhas guardadas, que também podem ter mudado por fora.
    pub fn refresh(self: &Rc<Self>) {
        let choices = self.preferences.reaction_choices();
        self.updating.set(true);
        let index = |found: Option<usize>| found.unwrap_or(0) as u32;
        self.mode.set_selected(index(
            ACTIVATIONS
                .iter()
                .position(|activation| *activation == choices.activation),
        ));
        self.effect.set_selected(index(
            ReactionEffect::ALL
                .iter()
                .position(|effect| *effect == choices.effect),
        ));
        self.effect.set_subtitle(effect_description(choices.effect));
        self.microphone
            .set_visible(choices.activation.is_enabled() && self.supported.get());
        self.silence
            .set_visible(choices.activation == Activation::Media);
        self.silence.set_value(f64::from(choices.silence_seconds));
        self.sync.set_active(choices.source == SourceKind::System);
        let accent = self.accent.get();
        self.sync.set_sensitive(accent.color().is_some());
        self.sync.set_subtitle(accent_description(accent));
        let single = self.single_color(&choices);
        for (button, preset) in &self.palette.presets {
            button.set_active(single == Some(*preset));
        }
        self.palette
            .multicolor
            .set_active(choices.source == SourceKind::Multicolor);
        self.custom
            .set_rgba(&to_rgba(choices.color.unwrap_or(DEFAULT_COLOR)));
        if choices.source == SourceKind::Gradient {
            self.gradient_check.set_active(true);
        } else {
            self.other_check.set_active(true);
        }
        self.show_colors(&choices);
        self.updating.set(false);
    }

    /// Uma linha por cor do gradiente. Só recria as linhas quando o número muda,
    /// para não destruir o seletor que acabou de avisar a mudança.
    fn show_colors(self: &Rc<Self>, choices: &ReactionChoices) {
        let gradient = choices.source == SourceKind::Gradient;
        if self.rows.borrow().len() != choices.colors.len() {
            for old in self.rows.take() {
                self.colors.remove(&old.row);
            }
            self.colors.remove(&self.add);
            let rows: Vec<ColorRow> = (0..choices.colors.len())
                .map(|index| self.color_row(index))
                .collect();
            for row in &rows {
                self.colors.add(&row.row);
            }
            self.colors.add(&self.add);
            self.rows.replace(rows);
        }
        let removable = choices.colors.len() > MIN_COLORS;
        for (row, color) in self.rows.borrow().iter().zip(&choices.colors) {
            row.row.set_visible(gradient);
            row.button.set_rgba(&to_rgba(*color));
            row.remove.set_sensitive(removable);
        }
        self.add.set_visible(gradient);
        self.add.set_sensitive(choices.colors.len() < MAX_COLORS);
    }

    fn color_row(self: &Rc<Self>, index: usize) -> ColorRow {
        let title = format!("{} {}", tr("Color", "Cor"), index + 1);
        let button = color_button();
        let remove = gtk::Button::builder()
            .icon_name("list-remove-symbolic")
            .tooltip_text(tr("Remove Color", "Remover cor"))
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular"])
            .build();
        remove.update_property(&[gtk::accessible::Property::Label(&format!(
            "{} {}",
            tr("Remove Color", "Remover cor"),
            index + 1
        ))]);
        let row = adw::ActionRow::builder()
            .title(&title)
            .activatable_widget(&button)
            .focusable(false)
            .build();
        row.add_suffix(&button);
        row.add_suffix(&remove);

        let weak = Rc::downgrade(self);
        button.connect_rgba_notify(move |button| {
            if let Some(page) = weak.upgrade()
                && !page.updating.get()
            {
                let mut colors = page.preferences.reaction_choices().colors;
                if let Some(slot) = colors.get_mut(index) {
                    *slot = from_rgba(&button.rgba());
                    page.preferences.set_reaction_colors(&colors);
                }
            }
        });
        let weak = Rc::downgrade(self);
        remove.connect_clicked(move |_| {
            if let Some(page) = weak.upgrade() {
                let mut colors = page.preferences.reaction_choices().colors;
                if colors.len() > MIN_COLORS && index < colors.len() {
                    colors.remove(index);
                    page.preferences.set_reaction_colors(&colors);
                    page.refresh();
                }
            }
        });
        ColorRow {
            row,
            button,
            remove,
        }
    }

    /// Estado do teclado sem a reação, como mostrado na aba da iluminação.
    pub fn set_still(&self, lighting: Lighting) {
        self.still.set(Some(lighting));
        if !self.live.get() {
            self.preview.set_scene(StaticScene::new(lighting));
        }
    }

    /// Quadro da reação no teclado agora, ou `None` quando ela parou.
    pub fn show_live(&self, frame: Option<Frame>) {
        self.live.set(frame.is_some());
        match frame {
            Some(frame) => self.preview.show_live(frame),
            None => {
                if let Some(lighting) = self.still.get() {
                    self.preview.set_scene(StaticScene::new(lighting));
                }
            }
        }
    }
}

fn effect_name(effect: ReactionEffect) -> &'static str {
    match effect {
        ReactionEffect::Pulse => tr("Pulse", "Pulso"),
        ReactionEffect::Spectrum => tr("Spectrum", "Espectro"),
        ReactionEffect::Center => tr("Center", "Centro"),
        ReactionEffect::Meter => tr("Meter", "Medidor"),
        ReactionEffect::Waves => tr("Waves", "Ondas"),
        ReactionEffect::Sparks => tr("Sparks", "Faíscas"),
    }
}

fn effect_description(effect: ReactionEffect) -> &'static str {
    match effect {
        ReactionEffect::Pulse => tr(
            "The whole keyboard pulses with the sound",
            "O teclado todo pulsa com o som",
        ),
        ReactionEffect::Spectrum => tr(
            "Bars by frequency, with the bass on the left",
            "Barras por frequência, com os graves à esquerda",
        ),
        ReactionEffect::Center => tr(
            "Bars by frequency, with the bass in the middle",
            "Barras por frequência, com os graves no meio",
        ),
        ReactionEffect::Meter => tr(
            "A volume bar that rises from the bottom",
            "Uma barra de volume que sobe de baixo",
        ),
        ReactionEffect::Waves => tr(
            "Each beat sends a wave up the keyboard",
            "Cada batida solta uma onda que sobe pelo teclado",
        ),
        ReactionEffect::Sparks => tr(
            "The treble lights up random keys",
            "Os agudos acendem teclas ao acaso",
        ),
    }
}

#[cfg(test)]
pub mod tests {
    use gf75_core::{Accuracy, Led, Mode};

    use super::*;

    const RED: Rgb = Rgb::new(0xff, 0, 0);
    const GREEN: Rgb = Rgb::new(0, 0xff, 0);

    fn open() -> (Rc<ReactionPage>, Preferences, gtk::gio::Settings) {
        let (preferences, settings) = crate::settings::tests::in_memory();
        (
            ReactionPage::new(preferences.clone()),
            preferences,
            settings,
        )
    }

    fn visible_colors(page: &ReactionPage) -> usize {
        page.rows
            .borrow()
            .iter()
            .filter(|row| row.row.is_visible())
            .count()
    }

    /// Chamado pelo teste com sessão gráfica, em `window`.
    pub fn check_reaction() {
        // Começa desligada, sem aviso de microfone e sem o tempo de silêncio.
        let (page, preferences, settings) = open();
        assert_eq!(page.mode.selected(), 0);
        assert!(!page.microphone.is_visible());
        assert!(!page.silence.is_visible());
        assert!(page.sync.is_active(), "começa na cor do sistema");
        assert!(page.palette.multicolor.is_visible());
        assert_eq!(visible_colors(&page), 0);
        assert!(!page.add.is_visible());

        // Escolher o modo grava na hora e avisa do ícone de microfone.
        page.mode.set_selected(1);
        assert_eq!(preferences.reaction().activation, Activation::Always);
        assert!(page.microphone.is_visible());
        assert!(!page.silence.is_visible());
        page.mode.set_selected(2);
        assert_eq!(preferences.reaction().activation, Activation::Media);
        assert!(page.silence.is_visible());
        // Sem suporte na revisão, nada pode ser mudado, e a escolha é mantida.
        page.set_supported(false);
        assert!(page.unsupported.is_visible() && !page.microphone.is_visible());
        assert!(!page.mode.is_sensitive() && !page.sync.is_sensitive());
        assert_eq!(preferences.reaction().activation, Activation::Media);
        page.set_supported(true);
        assert!(!page.unsupported.is_visible() && page.mode.is_sensitive());

        page.silence.set_value(30.0);
        assert_eq!(preferences.reaction_choices().silence_seconds, 30);

        // O efeito começa no pulso e grava na hora, com a descrição do escolhido.
        assert_eq!(page.effect.selected(), 0);
        page.effect.set_selected(4);
        assert_eq!(preferences.reaction().effect, ReactionEffect::Waves);
        assert_eq!(
            page.effect.subtitle().as_deref(),
            Some(effect_description(ReactionEffect::Waves))
        );

        // Sem a cor do sistema, a opção explica o motivo e a grade marca a reserva.
        let marked = |page: &ReactionPage| -> Vec<Rgb> {
            let presets = page.palette.presets.iter();
            presets
                .filter(|(button, _)| button.is_active())
                .map(|(_, color)| *color)
                .collect()
        };
        assert!(!page.sync.is_sensitive(), "ainda consultando");
        assert_eq!(marked(&page), []);
        for accent in [Accent::NoPortal, Accent::Unsupported, Accent::Unset] {
            page.set_accent(accent);
            assert!(page.sync.is_active() && !page.sync.is_sensitive());
            assert_eq!(
                page.sync.subtitle().as_deref(),
                Some(accent_description(accent))
            );
            assert_eq!(marked(&page), [DEFAULT_COLOR]);
            assert_eq!(preferences.reaction().fallback, DEFAULT_COLOR);
        }
        preferences.set_reaction_color(GREEN);
        page.refresh();
        assert_eq!(marked(&page), [GREEN], "a cor já escolhida vem antes");
        assert_eq!(preferences.reaction().fallback, GREEN);

        // Com a cor, a opção é liberada; se ela sumir, a reação mantém a última.
        page.set_accent(Accent::Available(RED));
        assert!(page.sync.is_active() && page.sync.is_sensitive());
        assert_eq!(marked(&page), []);
        page.set_accent(Accent::Unset);
        assert!(page.sync.is_active() && !page.sync.is_sensitive());
        assert_eq!(marked(&page), []);
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::System
        );
        page.set_accent(Accent::Available(RED));

        // Uma cor da grade deixa de seguir a do sistema, como na iluminação.
        let (red_button, red) = page.palette.presets[0].clone();
        assert_eq!(red, RED);
        red_button.emit_clicked();
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::Custom(RED)
        );
        assert!(!page.sync.is_active());
        assert!(red_button.is_active());
        assert_eq!(from_rgba(&page.custom.rgba()), RED);

        // O multicolorido é o do teclado.
        page.palette.multicolor.emit_clicked();
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::Rainbow
        );
        assert!(page.palette.multicolor.is_active());
        assert!(!red_button.is_active());

        // Outra cor, fora da grade: nenhuma da grade fica marcada.
        let other = Rgb::new(0x12, 0x34, 0x56);
        page.custom.set_rgba(&to_rgba(other));
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::Custom(other)
        );
        assert!(
            page.palette
                .presets
                .iter()
                .all(|(button, _)| !button.is_active())
        );
        assert!(!page.palette.multicolor.is_active());

        // Voltar à cor do sistema e sair dela mantém a cor escolhida.
        page.sync.set_active(true);
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::System
        );
        page.sync.set_active(false);
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::Custom(other)
        );

        // Várias cores começa com duas, que não podem ser removidas.
        assert!(!page.gradient_check.is_active());
        page.gradient_check.set_active(true);
        assert!(page.gradient_check.is_active());
        assert!(!page.sync.is_active());
        assert_eq!(preferences.reaction_choices().colors, DEFAULT_GRADIENT);
        assert_eq!(visible_colors(&page), 2);
        assert!(
            page.rows
                .borrow()
                .iter()
                .all(|row| !row.remove.is_sensitive())
        );

        // Outra cor o desmarca, e voltar a ele mantém as cores.
        red_button.emit_clicked();
        assert!(!page.gradient_check.is_active() && red_button.is_active());
        assert_eq!(visible_colors(&page), 0);
        page.gradient_check.set_active(true);
        assert!(!red_button.is_active());
        assert_eq!(visible_colors(&page), 2);

        // Adicionar repete a última cor, até o limite.
        page.add.emit_by_name::<()>("activated", &[]);
        assert_eq!(
            preferences.reaction_choices().colors,
            [
                DEFAULT_GRADIENT[0],
                DEFAULT_GRADIENT[1],
                DEFAULT_GRADIENT[1]
            ]
        );
        assert!(
            page.rows
                .borrow()
                .iter()
                .all(|row| row.remove.is_sensitive())
        );
        page.rows.borrow()[2].button.set_rgba(&to_rgba(GREEN));
        assert_eq!(preferences.reaction_choices().colors[2], GREEN);
        for _ in 0..10 {
            page.add.emit_by_name::<()>("activated", &[]);
        }
        assert_eq!(preferences.reaction_choices().colors.len(), MAX_COLORS);
        assert!(!page.add.is_sensitive());

        // Remover tira a cor certa.
        let second = page.rows.borrow()[1].remove.clone();
        second.emit_clicked();
        let colors = preferences.reaction_choices().colors;
        assert_eq!(colors.len(), MAX_COLORS - 1);
        assert_eq!((colors[0], colors[1]), (DEFAULT_GRADIENT[0], GREEN));
        assert!(page.add.is_sensitive());

        // Mudanças por fora, como pelo `gsettings`, aparecem ao atualizar.
        settings.set_string("audio-reaction", "off").unwrap();
        settings
            .set_strv("audio-colors", ["#00ff00", "#ff0000"])
            .unwrap();
        page.refresh();
        assert_eq!(page.mode.selected(), 0);
        assert_eq!(visible_colors(&page), 2);
        assert_eq!(from_rgba(&page.rows.borrow()[0].button.rgba()), GREEN);

        // A prévia mostra o quadro da reação e, quando ela para, o teclado.
        let lighting = crate::keyboard_preview::tests::lighting(Mode::Fixed, Some(RED), 9);
        page.set_still(lighting);
        let still = page.preview.current_frame().expect("quadro parado");
        assert!(still.leds.iter().all(|led| led.color == RED));
        let mut live = still.clone();
        live.leds.fill(Led {
            color: GREEN,
            level: 0.5,
        });
        live.accuracy = Accuracy::Exact;
        page.show_live(Some(live.clone()));
        assert_eq!(page.preview.current_frame(), Some(live));
        // O teclado mudou durante a reação: aparece só quando ela para.
        page.set_still(crate::keyboard_preview::tests::lighting(Mode::Off, None, 9));
        assert!(page.live.get());
        page.show_live(None);
        let back = page.preview.current_frame().expect("quadro parado");
        assert!(back.leds.iter().all(|led| !led.is_lit()));
    }
}
