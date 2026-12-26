// SPDX-License-Identifier: GPL-3.0-or-later

//! Aba da reação ao áudio (issue #43).
//!
//! Ao contrário da iluminação, que espera o "Aplicar", as escolhas daqui valem na
//! hora: nada é gravado no teclado, então não há o que confirmar. Elas ficam no
//! GSettings, e o worker acompanha cada mudança.

use std::cell::{Cell, OnceCell, RefCell};

use adw::prelude::*;
use adw::subclass::prelude::*;
use gf75_core::{
    Accent, Activation, DEFAULT_REACTION_COLOR as DEFAULT_COLOR, Frame, Lighting, ReactionEffect,
    Rgb, StaticScene,
};
use gtk::glib;

use crate::color_section::{ColorChoice, ColorSection, color_button, from_rgba, to_rgba};
use crate::i18n::tr;
use crate::keyboard_preview::KeyboardPreview;
use crate::settings::{Preferences, ReactionChoices, SourceKind};

/// Gradiente oferecido ao escolher "Várias cores" pela primeira vez.
const DEFAULT_GRADIENT: [Rgb; 2] = [Rgb::new(0xff, 0x00, 0x00), Rgb::new(0x00, 0x00, 0xff)];
const MIN_COLORS: usize = 2;
const MAX_COLORS: usize = 8;

/// Na mesma ordem da lista de `mode_row`.
const ACTIVATIONS: [Activation; 3] = [Activation::Off, Activation::Always, Activation::Media];

/// Cor do gradiente, com o seletor e o botão de remover.
pub struct ColorRow {
    row: adw::ActionRow,
    button: gtk::ColorDialogButton,
    remove: gtk::Button,
}

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/br/dev/vinicgobbi/gf75/reaction_page.ui")]
    pub struct ReactionPage {
        #[template_child]
        pub preview: TemplateChild<KeyboardPreview>,
        /// Diz por que a reação não está disponível.
        #[template_child]
        pub unsupported_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub reaction_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub mode_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub effect_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub silence_row: TemplateChild<adw::SpinRow>,
        /// Explica o ícone de microfone, enquanto a reação está ligada.
        #[template_child]
        pub microphone_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub color_section: TemplateChild<ColorSection>,
        /// Marcado quando o gradiente está em uso.
        #[template_child]
        pub gradient_check: TemplateChild<gtk::CheckButton>,
        #[template_child]
        pub other_check: TemplateChild<gtk::CheckButton>,
        #[template_child]
        pub add_row: TemplateChild<adw::ActionRow>,
        pub rows: RefCell<Vec<ColorRow>>,
        pub preferences: OnceCell<Preferences>,
        /// Ignora os avisos dos controles enquanto as escolhas são mostradas neles.
        pub updating: Cell<bool>,
        /// Estado do teclado sem a reação, mostrado quando ela não está enviando.
        pub still: Cell<Option<Lighting>>,
        pub live: Cell<bool>,
        /// O modo direto não foi testado na revisão do teclado conectado.
        pub unsupported: Cell<bool>,
        pub accent: Cell<Accent>,
        /// O sistema já informou uma cor. A última continua valendo se ela sumir.
        pub accent_seen: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ReactionPage {
        const NAME: &'static str = "Gf75ReactionPage";
        type Type = super::ReactionPage;
        type ParentType = adw::PreferencesPage;

        fn class_init(klass: &mut Self::Class) {
            KeyboardPreview::ensure_type();
            ColorSection::ensure_type();
            klass.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for ReactionPage {
        fn constructed(&self) {
            self.parent_constructed();
            let effects = ReactionEffect::ALL.map(effect_name);
            self.effect_row
                .set_model(Some(&gtk::StringList::new(&effects)));
        }
    }
    impl WidgetImpl for ReactionPage {}
    impl PreferencesPageImpl for ReactionPage {}
}

glib::wrapper! {
    pub struct ReactionPage(ObjectSubclass<imp::ReactionPage>)
        @extends adw::PreferencesPage, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for ReactionPage {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl ReactionPage {
    /// Mostra as escolhas guardadas e passa a gravar as mudanças. Só uma vez.
    pub fn set_preferences(&self, preferences: Preferences) {
        if self.imp().preferences.set(preferences).is_ok() {
            self.refresh();
            self.connect_controls();
        }
    }

    fn preferences(&self) -> &Preferences {
        let preferences = self.imp().preferences.get();
        preferences.expect("definidas ao criar a janela")
    }

    fn connect_controls(&self) {
        let imp = self.imp();
        imp.mode_row.connect_selected_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |row| {
                if let Some(activation) = ACTIVATIONS.get(row.selected() as usize) {
                    page.change(|preferences| preferences.set_activation(*activation));
                }
            }
        ));
        imp.effect_row.connect_selected_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |row| {
                if let Some(effect) = ReactionEffect::ALL.get(row.selected() as usize) {
                    page.change(|preferences| preferences.set_reaction_effect(*effect));
                }
            }
        ));
        imp.silence_row.connect_value_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |row| {
                if !page.imp().updating.get() {
                    page.preferences()
                        .set_silence_seconds(row.value().round() as u32);
                }
            }
        ));
        imp.color_section.connect_chosen(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |choice| page.change(|preferences| choose(preferences, choice))
        ));
        imp.gradient_check.connect_active_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |check| {
                if check.is_active() {
                    page.change(|preferences| {
                        // A primeira escolha já começa com cores, para a reação mudar
                        // na hora.
                        if preferences.reaction_choices().colors.len() < MIN_COLORS {
                            preferences.set_reaction_colors(&DEFAULT_GRADIENT);
                        }
                        preferences.set_source_kind(SourceKind::Gradient);
                    });
                }
            }
        ));
        imp.add_row.connect_activated(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| {
                page.change_colors(|colors| {
                    if colors.len() < MAX_COLORS {
                        // Repete a última, para o usuário só trocar a que surgiu.
                        colors.push(colors.last().copied().unwrap_or(DEFAULT_COLOR));
                    }
                });
            }
        ));
    }

    /// Grava uma mudança do usuário e mostra o resultado.
    fn change(&self, change: impl FnOnce(&Preferences)) {
        if !self.imp().updating.get() {
            change(self.preferences());
            self.refresh();
        }
    }

    fn change_colors(&self, change: impl FnOnce(&mut Vec<Rgb>)) {
        self.change(|preferences| {
            let mut colors = preferences.reaction_choices().colors;
            change(&mut colors);
            preferences.set_reaction_colors(&colors);
        });
    }

    /// Em uma revisão em que a reação não foi testada, as escolhas ficam guardadas,
    /// mas não podem ser mudadas.
    pub fn set_supported(&self, supported: bool) {
        let imp = self.imp();
        if imp.unsupported.replace(!supported) == supported {
            imp.unsupported_group.set_visible(!supported);
            imp.reaction_group.set_sensitive(supported);
            imp.color_section.set_sensitive(supported);
            self.refresh();
        }
    }

    /// Sem uma cor do sistema, a opção fica desativada e explica o motivo. Ela
    /// continua ligada se for a escolha guardada, porque será retomada.
    pub fn set_accent(&self, accent: Accent) {
        let imp = self.imp();
        imp.accent.set(accent);
        if accent.color().is_some() {
            imp.accent_seen.set(true);
        }
        self.refresh();
    }

    /// A cor única em uso, para marcar na grade. Com a cor do sistema, só há uma
    /// se ele nunca informou a dele: a reserva, como na reação.
    fn single_color(&self, choices: &ReactionChoices) -> Option<Rgb> {
        let imp = self.imp();
        match choices.source {
            SourceKind::Custom => choices.color,
            SourceKind::System
                if !imp.accent_seen.get() && imp.accent.get() != Accent::Checking =>
            {
                Some(choices.color.unwrap_or(DEFAULT_COLOR))
            }
            _ => None,
        }
    }

    pub fn is_supported(&self) -> bool {
        !self.imp().unsupported.get()
    }

    /// Mostra as escolhas guardadas, que também podem ter mudado por fora.
    pub fn refresh(&self) {
        let imp = self.imp();
        let choices = self.preferences().reaction_choices();
        imp.updating.set(true);
        let index = |found: Option<usize>| found.unwrap_or(0) as u32;
        imp.mode_row.set_selected(index(
            ACTIVATIONS
                .iter()
                .position(|activation| *activation == choices.activation),
        ));
        imp.effect_row.set_selected(index(
            ReactionEffect::ALL
                .iter()
                .position(|effect| *effect == choices.effect),
        ));
        imp.effect_row
            .set_subtitle(effect_description(choices.effect));
        imp.microphone_row
            .set_visible(choices.activation.is_enabled() && !imp.unsupported.get());
        imp.silence_row
            .set_visible(choices.activation == Activation::Media);
        imp.silence_row
            .set_value(f64::from(choices.silence_seconds));
        imp.color_section
            .show_system(choices.source == SourceKind::System);
        imp.color_section.set_accent(imp.accent.get());
        imp.color_section.show_color(
            self.single_color(&choices),
            choices.source == SourceKind::Multicolor,
        );
        imp.color_section
            .show_custom(choices.color.unwrap_or(DEFAULT_COLOR));
        if choices.source == SourceKind::Gradient {
            imp.gradient_check.set_active(true);
        } else {
            imp.other_check.set_active(true);
        }
        self.show_colors(&choices);
        imp.updating.set(false);
    }

    /// Uma linha por cor do gradiente. Só recria as linhas quando o número muda,
    /// para não destruir o seletor que acabou de avisar a mudança.
    fn show_colors(&self, choices: &ReactionChoices) {
        let imp = self.imp();
        let gradient = choices.source == SourceKind::Gradient;
        if imp.rows.borrow().len() != choices.colors.len() {
            for old in imp.rows.take() {
                imp.color_section.remove(&old.row);
            }
            imp.color_section.remove(&*imp.add_row);
            let rows: Vec<ColorRow> = (0..choices.colors.len())
                .map(|index| self.color_row(index))
                .collect();
            for row in &rows {
                imp.color_section.add(&row.row);
            }
            imp.color_section.add(&*imp.add_row);
            imp.rows.replace(rows);
        }
        let removable = choices.colors.len() > MIN_COLORS;
        for (row, color) in imp.rows.borrow().iter().zip(&choices.colors) {
            row.row.set_visible(gradient);
            row.button.set_rgba(&to_rgba(*color));
            row.remove.set_sensitive(removable);
        }
        imp.add_row.set_visible(gradient);
        imp.add_row.set_sensitive(choices.colors.len() < MAX_COLORS);
    }

    fn color_row(&self, index: usize) -> ColorRow {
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

        button.connect_rgba_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |button| {
                page.change_colors(|colors| {
                    if let Some(slot) = colors.get_mut(index) {
                        *slot = from_rgba(&button.rgba());
                    }
                });
            }
        ));
        remove.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| {
                page.change_colors(|colors| {
                    if colors.len() > MIN_COLORS && index < colors.len() {
                        colors.remove(index);
                    }
                });
            }
        ));
        ColorRow {
            row,
            button,
            remove,
        }
    }

    /// Estado do teclado sem a reação, como mostrado na aba da iluminação.
    pub fn set_still(&self, lighting: Lighting) {
        let imp = self.imp();
        imp.still.set(Some(lighting));
        if !imp.live.get() {
            imp.preview.set_scene(StaticScene::new(lighting));
        }
    }

    /// Quadro da reação no teclado agora, ou `None` quando ela parou.
    pub fn show_live(&self, frame: Option<Frame>) {
        let imp = self.imp();
        imp.live.set(frame.is_some());
        match frame {
            Some(frame) => imp.preview.show_live(frame),
            None => {
                if let Some(lighting) = imp.still.get() {
                    imp.preview.set_scene(StaticScene::new(lighting));
                }
            }
        }
    }
}

/// Uma cor à mão deixa de seguir a do sistema. Sem uma cor, vale a padrão.
fn choose(preferences: &Preferences, choice: ColorChoice) {
    let color = match choice {
        ColorChoice::System(true) => {
            preferences.set_source_kind(SourceKind::System);
            return;
        }
        ColorChoice::Multicolor => {
            preferences.set_source_kind(SourceKind::Multicolor);
            return;
        }
        // Sem a cor do sistema, volta a valer a cor escolhida.
        ColorChoice::System(false) => preferences.reaction_choices().color,
        ColorChoice::Color(color) => Some(color),
    };
    preferences.set_reaction_color(color.unwrap_or(DEFAULT_COLOR));
    preferences.set_source_kind(SourceKind::Custom);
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

    fn open() -> (ReactionPage, Preferences, gtk::gio::Settings) {
        let (preferences, settings) = crate::settings::tests::in_memory();
        let page = ReactionPage::default();
        page.set_preferences(preferences.clone());
        (page, preferences, settings)
    }

    fn visible_colors(page: &ReactionPage) -> usize {
        page.imp()
            .rows
            .borrow()
            .iter()
            .filter(|row| row.row.is_visible())
            .count()
    }

    /// Chamado pelo teste com sessão gráfica, em `window`.
    pub fn check_reaction() {
        // Começa desligada, sem aviso de microfone e sem o tempo de silêncio.
        let (page, preferences, settings) = open();
        assert_eq!(page.imp().mode_row.selected(), 0);
        assert!(!page.imp().microphone_row.is_visible());
        assert!(!page.imp().silence_row.is_visible());
        assert!(
            page.imp().color_section.system_row().is_active(),
            "começa na cor do sistema"
        );
        assert!(page.imp().color_section.offers_multicolor());
        assert_eq!(visible_colors(&page), 0);
        assert!(!page.imp().add_row.is_visible());

        // Escolher o modo grava na hora e avisa do ícone de microfone.
        page.imp().mode_row.set_selected(1);
        assert_eq!(preferences.reaction().activation, Activation::Always);
        assert!(page.imp().microphone_row.is_visible());
        assert!(!page.imp().silence_row.is_visible());
        page.imp().mode_row.set_selected(2);
        assert_eq!(preferences.reaction().activation, Activation::Media);
        assert!(page.imp().silence_row.is_visible());
        // Sem suporte na revisão, nada pode ser mudado, e a escolha é mantida.
        page.set_supported(false);
        assert!(
            page.imp().unsupported_group.is_visible() && !page.imp().microphone_row.is_visible()
        );
        assert!(
            !page.imp().mode_row.is_sensitive()
                && !page.imp().color_section.system_row().is_sensitive()
        );
        assert_eq!(preferences.reaction().activation, Activation::Media);
        page.set_supported(true);
        assert!(!page.imp().unsupported_group.is_visible() && page.imp().mode_row.is_sensitive());

        page.imp().silence_row.set_value(30.0);
        assert_eq!(preferences.reaction_choices().silence_seconds, 30);

        // O efeito começa no pulso e grava na hora, com a descrição do escolhido.
        assert_eq!(page.imp().effect_row.selected(), 0);
        page.imp().effect_row.set_selected(4);
        assert_eq!(preferences.reaction().effect, ReactionEffect::Waves);
        assert_eq!(
            page.imp().effect_row.subtitle().as_deref(),
            Some(effect_description(ReactionEffect::Waves))
        );

        // Sem a cor do sistema, a opção explica o motivo e a grade marca a reserva.
        let marked = |page: &ReactionPage| page.imp().color_section.marked();
        assert!(
            !page.imp().color_section.system_row().is_sensitive(),
            "ainda consultando"
        );
        assert_eq!(marked(&page), []);
        let mut reasons = Vec::new();
        for accent in [Accent::NoPortal, Accent::Unsupported, Accent::Unset] {
            page.set_accent(accent);
            assert!(
                page.imp().color_section.system_row().is_active()
                    && !page.imp().color_section.system_row().is_sensitive()
            );
            reasons.push(page.imp().color_section.system_row().subtitle().unwrap());
            assert_eq!(marked(&page), [DEFAULT_COLOR]);
            assert_eq!(preferences.reaction().fallback, DEFAULT_COLOR);
        }
        reasons.sort();
        reasons.dedup();
        assert_eq!(reasons.len(), 3, "cada situação tem o seu motivo");
        preferences.set_reaction_color(GREEN);
        page.refresh();
        assert_eq!(marked(&page), [GREEN], "a cor já escolhida vem antes");
        assert_eq!(preferences.reaction().fallback, GREEN);

        // Com a cor, a opção é liberada; se ela sumir, a reação mantém a última.
        page.set_accent(Accent::Available(RED));
        assert!(
            page.imp().color_section.system_row().is_active()
                && page.imp().color_section.system_row().is_sensitive()
        );
        assert_eq!(marked(&page), []);
        page.set_accent(Accent::Unset);
        assert!(
            page.imp().color_section.system_row().is_active()
                && !page.imp().color_section.system_row().is_sensitive()
        );
        assert_eq!(marked(&page), []);
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::System
        );
        page.set_accent(Accent::Available(RED));

        // Uma cor da grade deixa de seguir a do sistema, como na iluminação.
        let red_button = page.imp().color_section.preset(0);
        red_button.emit_clicked();
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::Custom(RED)
        );
        assert!(!page.imp().color_section.system_row().is_active());
        assert!(red_button.is_active());
        assert_eq!(
            from_rgba(&page.imp().color_section.custom_button().rgba()),
            RED
        );

        // O multicolorido é o do teclado.
        page.imp().color_section.multicolor_button().emit_clicked();
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::Rainbow
        );
        assert!(page.imp().color_section.multicolor_button().is_active());
        assert!(!red_button.is_active());

        // Outra cor, fora da grade: nenhuma da grade fica marcada.
        let other = Rgb::new(0x12, 0x34, 0x56);
        page.imp()
            .color_section
            .custom_button()
            .set_rgba(&to_rgba(other));
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::Custom(other)
        );
        assert_eq!(marked(&page), []);
        assert!(!page.imp().color_section.multicolor_button().is_active());

        // Voltar à cor do sistema e sair dela mantém a cor escolhida.
        page.imp().color_section.system_row().set_active(true);
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::System
        );
        page.imp().color_section.system_row().set_active(false);
        assert_eq!(
            preferences.reaction().source,
            gf75_core::ColorSource::Custom(other)
        );

        // Várias cores começa com duas, que não podem ser removidas.
        assert!(!page.imp().gradient_check.is_active());
        page.imp().gradient_check.set_active(true);
        assert!(page.imp().gradient_check.is_active());
        assert!(!page.imp().color_section.system_row().is_active());
        assert_eq!(preferences.reaction_choices().colors, DEFAULT_GRADIENT);
        assert_eq!(visible_colors(&page), 2);
        assert!(
            page.imp()
                .rows
                .borrow()
                .iter()
                .all(|row| !row.remove.is_sensitive())
        );

        // Outra cor o desmarca, e voltar a ele mantém as cores.
        red_button.emit_clicked();
        assert!(!page.imp().gradient_check.is_active() && red_button.is_active());
        assert_eq!(visible_colors(&page), 0);
        page.imp().gradient_check.set_active(true);
        assert!(!red_button.is_active());
        assert_eq!(visible_colors(&page), 2);

        // Adicionar repete a última cor, até o limite.
        page.imp().add_row.emit_by_name::<()>("activated", &[]);
        assert_eq!(
            preferences.reaction_choices().colors,
            [
                DEFAULT_GRADIENT[0],
                DEFAULT_GRADIENT[1],
                DEFAULT_GRADIENT[1]
            ]
        );
        assert!(
            page.imp()
                .rows
                .borrow()
                .iter()
                .all(|row| row.remove.is_sensitive())
        );
        page.imp().rows.borrow()[2].button.set_rgba(&to_rgba(GREEN));
        assert_eq!(preferences.reaction_choices().colors[2], GREEN);
        for _ in 0..10 {
            page.imp().add_row.emit_by_name::<()>("activated", &[]);
        }
        assert_eq!(preferences.reaction_choices().colors.len(), MAX_COLORS);
        assert!(!page.imp().add_row.is_sensitive());

        // Remover tira a cor certa.
        let second = page.imp().rows.borrow()[1].remove.clone();
        second.emit_clicked();
        let colors = preferences.reaction_choices().colors;
        assert_eq!(colors.len(), MAX_COLORS - 1);
        assert_eq!((colors[0], colors[1]), (DEFAULT_GRADIENT[0], GREEN));
        assert!(page.imp().add_row.is_sensitive());

        // Mudanças por fora, como pelo `gsettings`, aparecem ao atualizar.
        settings.set_string("audio-reaction", "off").unwrap();
        settings
            .set_strv("audio-colors", ["#00ff00", "#ff0000"])
            .unwrap();
        page.refresh();
        assert_eq!(page.imp().mode_row.selected(), 0);
        assert_eq!(visible_colors(&page), 2);
        assert_eq!(from_rgba(&page.imp().rows.borrow()[0].button.rgba()), GREEN);

        // A prévia mostra o quadro da reação e, quando ela para, o teclado.
        let lighting = crate::keyboard_preview::tests::lighting(Mode::Fixed, Some(RED), 9);
        page.set_still(lighting);
        let still = page.imp().preview.current_frame().expect("quadro parado");
        assert!(still.leds.iter().all(|led| led.color == RED));
        let mut live = still.clone();
        live.leds.fill(Led {
            color: GREEN,
            level: 0.5,
        });
        live.accuracy = Accuracy::Exact;
        page.show_live(Some(live.clone()));
        assert_eq!(page.imp().preview.current_frame(), Some(live));
        // O teclado mudou durante a reação: aparece só quando ela para.
        page.set_still(crate::keyboard_preview::tests::lighting(Mode::Off, None, 9));
        assert!(page.imp().live.get());
        page.show_live(None);
        let back = page.imp().preview.current_frame().expect("quadro parado");
        assert!(back.leds.iter().all(|led| !led.is_lit()));
    }
}
