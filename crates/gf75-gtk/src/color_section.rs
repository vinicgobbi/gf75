// SPDX-License-Identifier: GPL-3.0-or-later

//! Cores predefinidas e amostras, as mesmas nas abas da iluminação e da reação.

use std::f64::consts::TAU;

use gf75_core::{Accent, Rgb};
use gtk::gdk;
use gtk::prelude::*;

use crate::i18n::tr;
use crate::keyboard_preview::HIGH_CONTRAST_EDGE;

/// Cores puras, que ficam mais fiéis nos LEDs. Com exceção de laranja, roxo e
/// rosa, todas já existem na paleta de fábrica do teclado.
pub const PRESETS: [((&str, &str), Rgb); 10] = [
    (("Red", "Vermelho"), Rgb::new(0xff, 0x00, 0x00)),
    (("Orange", "Laranja"), Rgb::new(0xff, 0x60, 0x00)),
    (("Yellow", "Amarelo"), Rgb::new(0xff, 0xff, 0x00)),
    (("Green", "Verde"), Rgb::new(0x00, 0xff, 0x00)),
    (("Cyan", "Ciano"), Rgb::new(0x00, 0xff, 0xff)),
    (("Blue", "Azul"), Rgb::new(0x00, 0x00, 0xff)),
    (("Purple", "Roxo"), Rgb::new(0x80, 0x00, 0xff)),
    (("Magenta", "Magenta"), Rgb::new(0xff, 0x00, 0xff)),
    (("Pink", "Rosa"), Rgb::new(0xff, 0x40, 0x80)),
    (("White", "Branco"), Rgb::new(0xff, 0xff, 0xff)),
];

/// De onde vem a cor do sistema ou por que ela não pode ser usada agora.
pub fn accent_description(accent: Accent) -> &'static str {
    match accent {
        Accent::Checking => tr(
            "Checking the accent color…",
            "Consultando a cor de destaque…",
        ),
        Accent::NoPortal => tr(
            "A system component is missing. See the GF75 page for help",
            "Falta um componente do sistema. Veja a ajuda na página do GF75",
        ),
        Accent::Unsupported => tr(
            "Your desktop environment does not provide an accent color",
            "Seu ambiente não fornece uma cor de destaque",
        ),
        Accent::Unset => tr(
            "No accent color is set in the system settings",
            "Nenhuma cor de destaque definida nas configurações do sistema",
        ),
        Accent::Available(_) => tr(
            "Follows the accent color chosen in Settings",
            "Segue a cor de destaque definida nas Configurações",
        ),
    }
}

/// Nome de uma das cores predefinidas, no idioma em uso.
pub fn color_name(color: Rgb) -> Option<&'static str> {
    PRESETS
        .iter()
        .find(|(_, preset)| *preset == color)
        .map(|((english, portuguese), _)| tr(english, portuguese))
}

/// Cor em palavras, para o leitor de tela: a predefinida ou a de tom mais próximo.
pub fn describe_color(color: Rgb) -> String {
    if let Some(name) = color_name(color) {
        return name.to_lowercase();
    }
    let (found, saturation) = hue_saturation(color);
    if saturation < 0.2 {
        return tr("near white", "quase branco").to_owned();
    }
    let distance = |other: Rgb| {
        let gap = (hue_saturation(other).0 - found).abs();
        gap.min(1.0 - gap)
    };
    let ((english, portuguese), _) = PRESETS
        .iter()
        .filter(|(_, preset)| hue_saturation(*preset).1 > 0.0)
        .min_by(|(_, a), (_, b)| distance(*a).total_cmp(&distance(*b)))
        .expect("há cores predefinidas");
    format!(
        "{} {}",
        tr("a shade of", "tom de"),
        tr(english, portuguese).to_lowercase()
    )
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

/// Grade com as cores predefinidas e o multicolorido, em um grupo de botões.
pub struct ColorGrid {
    pub grid: gtk::FlowBox,
    pub presets: Vec<(gtk::ToggleButton, Rgb)>,
    pub multicolor: gtk::ToggleButton,
    pub multicolor_cell: gtk::FlowBoxChild,
}

impl ColorGrid {
    pub fn new() -> Self {
        let grid = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .min_children_per_line(5)
            .max_children_per_line(10)
            .homogeneous(true)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        let mut presets: Vec<(gtk::ToggleButton, Rgb)> = Vec::new();
        for ((english, portuguese), color) in PRESETS {
            let name = tr(english, portuguese);
            let button = gtk::ToggleButton::builder()
                .tooltip_text(name)
                .css_classes(["circular", "flat"])
                .halign(gtk::Align::Center)
                .build();
            button.update_property(&[gtk::accessible::Property::Label(name)]);
            button.set_child(Some(&swatch(Some(color), &button)));
            button.set_group(presets.first().map(|(first, _)| first));
            grid.append(&button);
            presets.push((button, color));
        }
        let name = tr("Multicolor", "Multicolorido");
        let multicolor = gtk::ToggleButton::builder()
            .tooltip_text(name)
            .css_classes(["circular", "flat"])
            .halign(gtk::Align::Center)
            .build();
        multicolor.update_property(&[gtk::accessible::Property::Label(name)]);
        multicolor.set_child(Some(&swatch(None, &multicolor)));
        multicolor.set_group(presets.first().map(|(first, _)| first));
        let multicolor_cell = gtk::FlowBoxChild::builder().child(&multicolor).build();
        grid.append(&multicolor_cell);
        // O foco fica nos botões, não nas células que os contêm.
        let mut cell = grid.first_child();
        while let Some(widget) = cell {
            widget.set_focusable(false);
            cell = widget.next_sibling();
        }

        Self {
            grid,
            presets,
            multicolor,
            multicolor_cell,
        }
    }
}

/// Botão da cor livre, que abre a janela de escolha.
pub fn color_button() -> gtk::ColorDialogButton {
    gtk::ColorDialogButton::builder()
        .dialog(
            &gtk::ColorDialog::builder()
                .title(tr("Choose Color", "Escolher cor"))
                .with_alpha(false)
                .build(),
        )
        .valign(gtk::Align::Center)
        .build()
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
pub fn swatch(color: Option<Rgb>, button: &gtk::ToggleButton) -> gtk::DrawingArea {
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
        let blue = tr("a shade of blue", "tom de azul");
        let white = tr("near white", "quase branco");
        for (color, expected) in [
            (Rgb::new(0xff, 0x00, 0x00), tr("red", "vermelho")),
            (Rgb::new(0x35, 0x84, 0xe4), blue),
            (Rgb::new(0x00, 0x00, 0x40), blue),
            (
                Rgb::new(0x3a, 0x94, 0x4a),
                tr("a shade of green", "tom de verde"),
            ),
            // O matiz dá a volta: um vermelho levemente rosado continua vermelho.
            (
                Rgb::new(0xff, 0x00, 0x08),
                tr("a shade of red", "tom de vermelho"),
            ),
            (Rgb::new(0xf0, 0xf0, 0xe8), white),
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
