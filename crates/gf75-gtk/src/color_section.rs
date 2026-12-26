// SPDX-License-Identifier: GPL-3.0-or-later

//! Seção de cores, a mesma nas abas da iluminação e da reação.

use std::cell::{Cell, OnceCell};
use std::f64::consts::TAU;
use std::sync::OnceLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gf75_core::{Accent, Rgb};
use gtk::{gdk, glib};

use crate::i18n::{mark, tr, tr_with};
use crate::keyboard_preview::HIGH_CONTRAST_EDGE;

/// Cores puras, que ficam mais fiéis nos LEDs. Com exceção de laranja, roxo e
/// rosa, todas já existem na paleta de fábrica do teclado.
pub const PRESETS: [(&str, Rgb); 10] = [
    (mark("Red"), Rgb::new(0xff, 0x00, 0x00)),
    (mark("Orange"), Rgb::new(0xff, 0x60, 0x00)),
    (mark("Yellow"), Rgb::new(0xff, 0xff, 0x00)),
    (mark("Green"), Rgb::new(0x00, 0xff, 0x00)),
    (mark("Cyan"), Rgb::new(0x00, 0xff, 0xff)),
    (mark("Blue"), Rgb::new(0x00, 0x00, 0xff)),
    (mark("Purple"), Rgb::new(0x80, 0x00, 0xff)),
    (mark("Magenta"), Rgb::new(0xff, 0x00, 0xff)),
    (mark("Pink"), Rgb::new(0xff, 0x40, 0x80)),
    (mark("White"), Rgb::new(0xff, 0xff, 0xff)),
];

/// De onde vem a cor do sistema ou por que ela não pode ser usada agora.
fn accent_description(accent: Accent) -> &'static str {
    match accent {
        Accent::Checking => tr("Checking the accent color…"),
        Accent::NoPortal => tr("A system component is missing. See the GF75 page for help."),
        Accent::Unsupported => tr("Your desktop environment does not provide an accent color"),
        Accent::Unset => tr("No accent color is set in the system settings"),
        Accent::Available(_) => tr("Follows the accent color chosen in Settings"),
    }
}

/// Nome de uma das cores predefinidas, no idioma em uso.
pub fn color_name(color: Rgb) -> Option<&'static str> {
    PRESETS
        .iter()
        .find(|(_, preset)| *preset == color)
        .map(|(name, _)| tr(name))
}

/// Cor em palavras, para o leitor de tela: a predefinida ou a de tom mais próximo.
pub fn describe_color(color: Rgb) -> String {
    if let Some(name) = color_name(color) {
        return name.to_lowercase();
    }
    let (found, saturation) = hue_saturation(color);
    if saturation < 0.2 {
        return tr("near white").to_owned();
    }
    let distance = |other: Rgb| {
        let gap = (hue_saturation(other).0 - found).abs();
        gap.min(1.0 - gap)
    };
    let (name, _) = PRESETS
        .iter()
        .filter(|(_, preset)| hue_saturation(*preset).1 > 0.0)
        .min_by(|(_, a), (_, b)| distance(*a).total_cmp(&distance(*b)))
        .expect("há cores predefinidas");
    // TRANSLATORS: goes inside “All keys in {color}”.
    tr_with("a shade of {color}", &[("color", &tr(name).to_lowercase())])
}

/// Matiz e saturação, de 0 a 1. O `gtk::rgb_to_hsv` só funciona depois do
/// `gtk::init`.
fn hue_saturation(color: Rgb) -> (f32, f32) {
    let [r, g, b] = [color.r, color.g, color.b].map(f32::from);
    let max = r.max(g).max(b);
    let range = max - r.min(g).min(b);
    if range == 0.0 {
        return (0.0, 0.0);
    }
    let sector = if max == r {
        ((g - b) / range).rem_euclid(6.0)
    } else if max == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    (sector / 6.0, range / max)
}

/// Amostra do modo multicolorido.
const RAINBOW: [Rgb; 6] = [
    Rgb::new(0xff, 0x00, 0x00),
    Rgb::new(0xff, 0xff, 0x00),
    Rgb::new(0x00, 0xff, 0x00),
    Rgb::new(0x00, 0xff, 0xff),
    Rgb::new(0x00, 0x00, 0xff),
    Rgb::new(0xff, 0x00, 0xff),
];

/// O que o usuário escolheu na seção.
#[derive(Clone, Copy, Debug, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "Gf75ColorChoice")]
pub enum ColorChoice {
    /// Ligou ou desligou a cor do sistema.
    System(bool),
    Color(Rgb),
    Multicolor,
}

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/br/dev/vinicgobbi/gf75/color_section.ui")]
    pub struct ColorSection {
        #[template_child]
        pub system_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub palette_box: TemplateChild<gtk::FlowBox>,
        #[template_child]
        pub custom_button: TemplateChild<gtk::ColorDialogButton>,
        pub presets: OnceCell<Vec<(gtk::ToggleButton, Rgb)>>,
        pub multicolor: OnceCell<gtk::ToggleButton>,
        /// Ignora os avisos dos controles enquanto uma escolha é mostrada neles.
        pub updating: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ColorSection {
        const NAME: &'static str = "Gf75ColorSection";
        type Type = super::ColorSection;
        type ParentType = adw::PreferencesGroup;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for ColorSection {
        fn signals() -> &'static [glib::subclass::Signal] {
            static SIGNALS: OnceLock<Vec<glib::subclass::Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| {
                vec![
                    glib::subclass::Signal::builder("chosen")
                        .param_types([ColorChoice::static_type()])
                        .build(),
                ]
            })
        }

        fn constructed(&self) {
            self.parent_constructed();
            self.obj().fill_palette();
            self.obj().connect_controls();
        }
    }
    impl WidgetImpl for ColorSection {}
    impl PreferencesGroupImpl for ColorSection {}
}

glib::wrapper! {
    pub struct ColorSection(ObjectSubclass<imp::ColorSection>)
        @extends adw::PreferencesGroup, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for ColorSection {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl ColorSection {
    /// As cores predefinidas e o multicolorido, em um grupo de botões.
    fn fill_palette(&self) {
        let imp = self.imp();
        let mut presets: Vec<(gtk::ToggleButton, Rgb)> = Vec::new();
        for (name, color) in PRESETS {
            let button = palette_button(tr(name), Some(color));
            button.set_group(presets.first().map(|(first, _)| first));
            imp.palette_box.append(&button);
            presets.push((button, color));
        }
        let multicolor = palette_button(tr("Multicolor"), None);
        multicolor.set_group(presets.first().map(|(first, _)| first));
        imp.palette_box.append(&multicolor);
        // O foco fica nos botões, não nas células que os contêm.
        let mut cell = imp.palette_box.first_child();
        while let Some(widget) = cell {
            widget.set_focusable(false);
            cell = widget.next_sibling();
        }
        let _ = imp.presets.set(presets);
        let _ = imp.multicolor.set(multicolor);
        self.offer_multicolor(true);
    }

    fn connect_controls(&self) {
        let imp = self.imp();
        imp.system_row.connect_active_notify(glib::clone!(
            #[weak(rename_to = section)]
            self,
            move |row| section.choose(ColorChoice::System(row.is_active()))
        ));
        for (button, color) in self.presets() {
            let color = *color;
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = section)]
                self,
                move |_| section.choose(ColorChoice::Color(color))
            ));
        }
        self.multicolor().connect_clicked(glib::clone!(
            #[weak(rename_to = section)]
            self,
            move |_| section.choose(ColorChoice::Multicolor)
        ));
        describe_button(&imp.custom_button);
        // Só muda quando o usuário confirma a cor na janela de escolha.
        imp.custom_button.connect_rgba_notify(glib::clone!(
            #[weak(rename_to = section)]
            self,
            move |button| section.choose(ColorChoice::Color(from_rgba(&button.rgba())))
        ));
    }

    fn choose(&self, choice: ColorChoice) {
        if !self.imp().updating.get() {
            self.emit_by_name::<()>("chosen", &[&choice]);
        }
    }

    /// Avisa só das escolhas do usuário, não das mostradas pelos métodos abaixo.
    pub fn connect_chosen(&self, on_chosen: impl Fn(ColorChoice) + 'static) {
        self.connect_closure(
            "chosen",
            false,
            glib::closure_local!(move |_: Self, choice: ColorChoice| on_chosen(choice)),
        );
    }

    fn update(&self, change: impl FnOnce(&imp::ColorSection)) {
        let imp = self.imp();
        let before = imp.updating.replace(true);
        change(imp);
        imp.updating.set(before);
    }

    /// Se a cor do sistema está em uso.
    pub fn show_system(&self, on: bool) {
        self.update(|imp| imp.system_row.set_active(on));
    }

    /// Marca a cor em uso na grade, se for uma das predefinidas, ou o multicolorido.
    pub fn show_color(&self, color: Option<Rgb>, multicolor: bool) {
        self.update(|_| {
            for (button, preset) in self.presets() {
                button.set_active(color == Some(*preset));
            }
            self.multicolor().set_active(multicolor);
        });
    }

    /// A cor mostrada em "Outra cor".
    pub fn show_custom(&self, color: Rgb) {
        self.update(|imp| imp.custom_button.set_rgba(&to_rgba(color)));
    }

    /// Sem uma cor do sistema, a opção fica desativada e explica o motivo.
    pub fn set_accent(&self, accent: Accent) {
        let row = &self.imp().system_row;
        row.set_sensitive(accent.color().is_some());
        row.set_subtitle(accent_description(accent));
    }

    /// Se o multicolorido aparece na grade.
    pub fn offer_multicolor(&self, offered: bool) {
        if let Some(cell) = self.multicolor().parent() {
            cell.set_visible(offered);
        }
        // Com ele são 11, em duas linhas parecidas.
        self.imp()
            .palette_box
            .set_max_children_per_line(if offered { 6 } else { 10 });
    }

    fn presets(&self) -> &[(gtk::ToggleButton, Rgb)] {
        self.imp().presets.get().map_or(&[], Vec::as_slice)
    }

    fn multicolor(&self) -> &gtk::ToggleButton {
        self.imp()
            .multicolor
            .get()
            .expect("criado com a seção, em constructed")
    }
}

fn palette_button(name: &str, color: Option<Rgb>) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::builder()
        .tooltip_text(name)
        .css_classes(["circular", "flat"])
        .halign(gtk::Align::Center)
        .build();
    button.update_property(&[gtk::accessible::Property::Label(name)]);
    button.set_child(Some(&swatch(color, &button)));
    button
}

/// Os controles, para os testes das abas agirem como o usuário.
#[cfg(test)]
impl ColorSection {
    pub fn system_row(&self) -> adw::SwitchRow {
        self.imp().system_row.get()
    }

    pub fn custom_button(&self) -> gtk::ColorDialogButton {
        self.imp().custom_button.get()
    }

    pub fn preset(&self, index: usize) -> gtk::ToggleButton {
        self.presets()[index].0.clone()
    }

    pub fn multicolor_button(&self) -> gtk::ToggleButton {
        self.multicolor().clone()
    }

    pub fn offers_multicolor(&self) -> bool {
        self.multicolor()
            .parent()
            .is_some_and(|cell| cell.is_visible())
    }

    /// As cores marcadas na grade.
    pub fn marked(&self) -> Vec<Rgb> {
        self.presets()
            .iter()
            .filter(|(button, _)| button.is_active())
            .map(|(_, color)| *color)
            .collect()
    }
}

/// Botão da cor livre, que abre a janela de escolha.
pub fn color_button() -> gtk::ColorDialogButton {
    let button = gtk::ColorDialogButton::builder()
        .dialog(
            &gtk::ColorDialog::builder()
                .title(tr("Choose Color"))
                .with_alpha(false)
                .build(),
        )
        .valign(gtk::Align::Center)
        .build();
    describe_button(&button);
    button
}

/// Mantém a cor escolhida na descrição do botão, para o leitor de tela.
fn describe_button(button: &gtk::ColorDialogButton) {
    let describe = |button: &gtk::ColorDialogButton| {
        // A linha descreve o botão com o subtítulo dela, vazio, que valeria sobre a cor.
        button.reset_relation(gtk::AccessibleRelation::DescribedBy);
        let color = describe_color(from_rgba(&button.rgba()));
        button.update_property(&[gtk::accessible::Property::Description(&color)]);
    };
    describe(button);
    button.connect_rgba_notify(describe);
}

pub fn to_rgba(color: Rgb) -> gdk::RGBA {
    let [r, g, b] = [color.r, color.g, color.b].map(|channel| f32::from(channel) / 255.0);
    gdk::RGBA::new(r, g, b, 1.0)
}

pub fn from_rgba(rgba: &gdk::RGBA) -> Rgb {
    let [r, g, b] = [rgba.red(), rgba.green(), rgba.blue()]
        .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8);
    Rgb::new(r, g, b)
}

/// Amostra decorativa, marcada quando o botão está ativo. O nome da cor fica nele.
/// Sem uma cor, mostra várias.
fn swatch(color: Option<Rgb>, button: &gtk::ToggleButton) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(28)
        .content_height(28)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    let redraw = area.downgrade();
    button.connect_toggled(move |_| {
        if let Some(area) = redraw.upgrade() {
            area.queue_draw();
        }
    });
    let redraw = area.downgrade();
    adw::StyleManager::default().connect_high_contrast_notify(move |_| {
        if let Some(area) = redraw.upgrade() {
            area.queue_draw();
        }
    });
    let button = button.downgrade();
    area.set_draw_func(move |area, context, width, height| {
        let (x, y) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
        let radius = x.min(y) - 0.5;
        let channels =
            |color: Rgb| [color.r, color.g, color.b].map(|channel| f64::from(channel) / 255.0);
        // Preto ou branco, o que contrastar mais com a cor.
        let mut ink = 0.0;
        if let Some(color) = color {
            let [r, g, b] = channels(color);
            if 0.299 * r + 0.587 * g + 0.114 * b <= 0.5 {
                ink = 1.0;
            }
            context.arc(x, y, radius, 0.0, TAU);
            context.set_source_rgb(r, g, b);
            let _ = context.fill();
        } else {
            let slice = TAU / RAINBOW.len() as f64;
            for (index, color) in RAINBOW.into_iter().enumerate() {
                let [r, g, b] = channels(color);
                let start = slice * index as f64;
                context.move_to(x, y);
                context.arc(x, y, radius, start, start + slice);
                context.set_source_rgb(r, g, b);
                let _ = context.fill();
            }
        }
        context.new_path();
        context.arc(x, y, radius, 0.0, TAU);
        // Contorno para as cores parecidas com o fundo aparecerem.
        let edge = area.color();
        let high_contrast = adw::StyleManager::default().is_high_contrast();
        context.set_source_rgba(
            edge.red().into(),
            edge.green().into(),
            edge.blue().into(),
            if high_contrast {
                HIGH_CONTRAST_EDGE.into()
            } else {
                0.25
            },
        );
        context.set_line_width(1.0);
        let _ = context.stroke();

        if button.upgrade().is_some_and(|button| button.is_active()) {
            context.set_source_rgb(ink, ink, ink);
            context.set_line_width(3.0);
            context.move_to(x - 6.0, y);
            context.line_to(x - 1.5, y + 4.5);
            context.line_to(x + 6.5, y - 4.5);
            let _ = context.stroke();
        }
    });
    area
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descreve_a_cor_pelo_tom() {
        let shade = |name| {
            let name: &str = tr(name);
            tr_with("a shade of {color}", &[("color", &name.to_lowercase())])
        };
        let blue = shade("Blue");
        let white = tr("near white").to_owned();
        for (color, expected) in [
            (Rgb::new(0xff, 0x00, 0x00), tr("Red").to_lowercase()),
            (Rgb::new(0x35, 0x84, 0xe4), blue.clone()),
            (Rgb::new(0x00, 0x00, 0x40), blue),
            (Rgb::new(0x3a, 0x94, 0x4a), shade("Green")),
            // O matiz dá a volta: um vermelho levemente rosado continua vermelho.
            (Rgb::new(0xff, 0x00, 0x08), shade("Red")),
            (Rgb::new(0xf0, 0xf0, 0xe8), white.clone()),
            (Rgb::new(0x80, 0x80, 0x80), white),
        ] {
            assert_eq!(describe_color(color), expected, "{color}");
        }
    }

    #[test]
    fn converte_cores_sem_perda() {
        for value in 0..=u8::MAX {
            let color = Rgb::new(value, 255 - value, value / 2);
            assert_eq!(from_rgba(&to_rgba(color)), color);
        }
    }
}
