// SPDX-License-Identifier: GPL-3.0-or-later

//! Transforma os níveis do áudio em quadros da reação (issue #40).
//!
//! O mesmo [`ReactionFrame`] vira o [`DirectFrame`] enviado ao teclado e o
//! [`Frame`] da prévia, então os dois mostram a mesma coisa.

use crate::{Accuracy, DirectFrame, Frame, Layout, Led, Levels, Rgb};

/// Brilho percebido em silêncio e piso do brilho com som. Mantém o teclado aceso,
/// de leve, para a reação não parecer o teclado desligado.
const IDLE_BRIGHTNESS: f32 = 0.4;
/// Brilho em silêncio, já como luz no [`Led::level`].
pub const IDLE_LEVEL: f32 = IDLE_BRIGHTNESS * IDLE_BRIGHTNESS;

/// De onde vem a cor da reação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorSource {
    /// A cor de destaque do sistema, informada por [`Reaction::set_accent`].
    System,
    /// Uma cor escolhida pelo usuário.
    Custom(Rgb),
    /// Várias cores em gradiente, da esquerda para a direita do teclado. Com uma
    /// só, ela vale para todas as teclas; sem nenhuma, usa a do sistema.
    Gradient(Vec<Rgb>),
}

/// Cor e brilho de cada tecla, na ordem de [`Layout::keys`].
#[derive(Debug, Clone, PartialEq)]
pub struct ReactionFrame {
    leds: Vec<Led>,
    /// Posição no quadro do modo direto de cada tecla, quando conhecida.
    positions: Vec<Option<u16>>,
}

impl ReactionFrame {
    pub fn leds(&self) -> &[Led] {
        &self.leds
    }

    /// Quadro para o teclado. Posições sem tecla ficam apagadas.
    pub fn direct(&self) -> DirectFrame {
        let mut colors = [Rgb::new(0, 0, 0); DirectFrame::LEDS];
        for (led, position) in self.leds.iter().zip(&self.positions) {
            if let Some(slot) = position.and_then(|position| colors.get_mut(usize::from(position)))
            {
                *slot = scale(led.color, led.level);
            }
        }
        DirectFrame::from_colors(colors)
    }

    /// Quadro para a prévia, que mostra exatamente o que vai ao teclado.
    pub fn preview(&self) -> Frame {
        Frame {
            leds: self.leds.clone(),
            accuracy: Accuracy::Exact,
        }
    }
}

/// Monta os quadros da reação para um layout.
#[derive(Debug, Clone)]
pub struct Reaction {
    /// Centro horizontal de cada tecla, de 0 (a mais à esquerda) a 1.
    spread: Vec<f32>,
    positions: Vec<Option<u16>>,
    source: ColorSource,
    accent: Rgb,
    /// Cor de cada tecla para a fonte atual, recalculada só quando ela muda.
    colors: Vec<Rgb>,
}

impl Reaction {
    pub fn new(layout: &Layout, source: ColorSource, accent: Rgb) -> Self {
        let centers: Vec<f32> = layout
            .keys
            .iter()
            .map(|key| key.rect.x + key.rect.width / 2.0)
            .collect();
        let left = centers.iter().copied().fold(f32::INFINITY, f32::min);
        let right = centers.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let width = right - left;
        let spread = centers
            .iter()
            .map(|center| {
                if width > 0.0 {
                    ((center - left) / width).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            })
            .collect();
        let mut reaction = Self {
            spread,
            positions: layout.keys.iter().map(|key| key.led).collect(),
            source,
            accent,
            colors: Vec::new(),
        };
        reaction.paint();
        reaction
    }

    pub fn source(&self) -> &ColorSource {
        &self.source
    }

    pub fn set_source(&mut self, source: ColorSource) {
        if source != self.source {
            self.source = source;
            self.paint();
        }
    }

    /// Cor de destaque atual do sistema. Só muda o quadro com [`ColorSource::System`]
    /// ou um gradiente vazio.
    pub fn set_accent(&mut self, accent: Rgb) {
        if accent != self.accent {
            self.accent = accent;
            self.paint();
        }
    }

    /// Quadro para os níveis atuais. O brilho segue o [`Levels::pulse`], que varia
    /// com a música em qualquer volume. Em silêncio, o quadro é sempre o mesmo, no
    /// [`IDLE_LEVEL`], para o teclado não piscar com ruído.
    pub fn frame(&self, levels: &Levels) -> ReactionFrame {
        let brightness = if levels.silent {
            IDLE_BRIGHTNESS
        } else {
            IDLE_BRIGHTNESS + (1.0 - IDLE_BRIGHTNESS) * levels.pulse.clamp(0.0, 1.0)
        };
        // O olho percebe a luz com um expoente perto de 2: sem a curva, metade do
        // brilho pareceria quase o máximo nos LEDs.
        let level = brightness * brightness;
        ReactionFrame {
            leds: self
                .colors
                .iter()
                .map(|&color| Led { color, level })
                .collect(),
            positions: self.positions.clone(),
        }
    }

    fn paint(&mut self) {
        self.colors = match &self.source {
            ColorSource::System => vec![self.accent; self.spread.len()],
            ColorSource::Custom(color) => vec![*color; self.spread.len()],
            ColorSource::Gradient(stops) if stops.is_empty() => {
                vec![self.accent; self.spread.len()]
            }
            ColorSource::Gradient(stops) => self
                .spread
                .iter()
                .map(|&position| gradient(stops, position))
                .collect(),
        };
    }
}

/// Cor na posição de 0 a 1 de um gradiente com paradas igualmente espaçadas.
fn gradient(stops: &[Rgb], position: f32) -> Rgb {
    let [first, ..] = stops else {
        return Rgb::new(0, 0, 0);
    };
    if stops.len() == 1 {
        return *first;
    }
    let scaled = position.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let index = (scaled.floor() as usize).min(stops.len() - 2);
    let fraction = scaled - index as f32;
    let (from, to) = (stops[index], stops[index + 1]);
    let mix =
        |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * fraction).round() as u8;
    Rgb::new(mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b))
}

/// Cor com o brilho aplicado, como o teclado a recebe.
fn scale(color: Rgb, level: f32) -> Rgb {
    let level = level.clamp(0.0, 1.0);
    let channel = |value: u8| (f32::from(value) * level).round() as u8;
    Rgb::new(channel(color.r), channel(color.g), channel(color.b))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCENT: Rgb = Rgb::new(0x35, 0x84, 0xe4);
    const RED: Rgb = Rgb::new(0xff, 0x00, 0x00);
    const BLUE: Rgb = Rgb::new(0x00, 0x00, 0xff);
    const GREEN: Rgb = Rgb::new(0x00, 0xff, 0x00);

    fn levels(pulse: f32, silent: bool) -> Levels {
        Levels {
            intensity: pulse,
            pulse,
            bands: [pulse; 3],
            spectrum: [pulse; crate::SPECTRUM],
            rms_db: if silent { -70.0 } else { -10.0 },
            silent,
        }
    }

    fn colors(reaction: &Reaction) -> Vec<Rgb> {
        reaction
            .frame(&levels(1.0, false))
            .leds()
            .iter()
            .map(|led| led.color)
            .collect()
    }

    fn color_of(layout: &Layout, frame: &ReactionFrame, id: &str) -> Rgb {
        let index = layout
            .keys
            .iter()
            .position(|key| key.id == id)
            .expect("tecla");
        frame.leds()[index].color
    }

    #[test]
    fn cor_do_sistema_segue_o_destaque() {
        let layout = Layout::f75();
        let mut reaction = Reaction::new(&layout, ColorSource::System, ACCENT);
        assert!(colors(&reaction).iter().all(|&color| color == ACCENT));

        reaction.set_accent(GREEN);
        assert!(colors(&reaction).iter().all(|&color| color == GREEN));
    }

    #[test]
    fn cor_definida_ignora_o_destaque() {
        let layout = Layout::f75();
        let mut reaction = Reaction::new(&layout, ColorSource::Custom(RED), ACCENT);
        reaction.set_accent(GREEN);
        assert!(colors(&reaction).iter().all(|&color| color == RED));
    }

    #[test]
    fn gradiente_vai_da_esquerda_para_a_direita() {
        let layout = Layout::f75();
        let reaction = Reaction::new(&layout, ColorSource::Gradient(vec![RED, BLUE]), ACCENT);
        let frame = reaction.frame(&levels(1.0, false));

        assert_eq!(color_of(&layout, &frame, "esc"), RED);
        let right = color_of(&layout, &frame, "right");
        assert!(right.b > 0xf0 && right.r < 0x10, "{right}");
        // No meio do teclado, uma mistura das duas.
        let middle = color_of(&layout, &frame, "g");
        assert!(middle.r > 0x40 && middle.b > 0x40, "{middle}");
        // Mais à direita, mais azul.
        assert!(color_of(&layout, &frame, "left").b < right.b);
    }

    #[test]
    fn gradiente_com_tres_cores_passa_pela_do_meio() {
        assert_eq!(gradient(&[RED, GREEN, BLUE], 0.0), RED);
        assert_eq!(gradient(&[RED, GREEN, BLUE], 0.5), GREEN);
        assert_eq!(gradient(&[RED, GREEN, BLUE], 1.0), BLUE);
        assert_eq!(gradient(&[RED, BLUE], 0.5), Rgb::new(0x80, 0x00, 0x80));
    }

    #[test]
    fn gradiente_com_uma_ou_nenhuma_cor() {
        let layout = Layout::f75();
        let single = Reaction::new(&layout, ColorSource::Gradient(vec![GREEN]), ACCENT);
        assert!(colors(&single).iter().all(|&color| color == GREEN));
        let empty = Reaction::new(&layout, ColorSource::Gradient(Vec::new()), ACCENT);
        assert!(colors(&empty).iter().all(|&color| color == ACCENT));
    }

    #[test]
    fn brilho_acompanha_o_pulso() {
        let layout = Layout::f75();
        let reaction = Reaction::new(&layout, ColorSource::Custom(RED), ACCENT);
        let level = |pulse| reaction.frame(&levels(pulse, false)).leds()[0].level;

        assert_eq!(level(0.0), IDLE_LEVEL);
        assert_eq!(level(1.0), 1.0);
        assert!(level(0.25) < level(0.5) && level(0.5) < level(0.75));
        assert_eq!(level(2.0), 1.0);
        // Com a curva de percepção, metade do pulso fica bem abaixo da metade da luz.
        assert!(level(0.5) < 0.5, "{}", level(0.5));
    }

    #[test]
    fn silencio_gera_sempre_o_mesmo_quadro() {
        let layout = Layout::f75();
        let reaction = Reaction::new(&layout, ColorSource::System, ACCENT);
        // Ruído abaixo do limiar, com intensidade oscilando, não muda o quadro.
        let quiet = reaction.frame(&levels(0.02, true)).direct();
        let noisy = reaction.frame(&levels(0.09, true)).direct();
        assert_eq!(quiet, noisy);
        assert!(
            quiet
                .colors()
                .iter()
                .any(|color| *color != Rgb::new(0, 0, 0))
        );
    }

    #[test]
    fn quadro_direto_usa_o_mapa_de_leds() {
        let layout = Layout::f75();
        let reaction = Reaction::new(&layout, ColorSource::Custom(RED), ACCENT);
        let direct = reaction.frame(&levels(1.0, false)).direct();

        let lit: Vec<usize> = direct
            .colors()
            .iter()
            .enumerate()
            .filter(|(_, color)| **color != Rgb::new(0, 0, 0))
            .map(|(index, _)| index)
            .collect();
        let mut mapped: Vec<usize> = layout
            .keys
            .iter()
            .filter_map(|key| key.led.map(usize::from))
            .collect();
        mapped.sort_unstable();
        assert_eq!(lit, mapped);
        assert!(
            direct
                .colors()
                .iter()
                .all(|color| *color == RED || *color == Rgb::new(0, 0, 0))
        );
    }

    #[test]
    fn brilho_e_aplicado_no_quadro_direto() {
        let layout = Layout::f75();
        let reaction = Reaction::new(&layout, ColorSource::Custom(Rgb::new(200, 100, 0)), ACCENT);
        let direct = reaction.frame(&levels(0.0, true)).direct();
        let led = layout
            .key("esc")
            .and_then(|key| key.led)
            .expect("esc tem LED");
        assert_eq!(direct.colors()[usize::from(led)], Rgb::new(32, 16, 0));
    }

    #[test]
    fn previa_mostra_o_mesmo_que_o_teclado() {
        let layout = Layout::f75();
        let reaction = Reaction::new(&layout, ColorSource::Gradient(vec![RED, BLUE]), ACCENT);
        let frame = reaction.frame(&levels(0.5, false));
        let preview = frame.preview();
        let direct = frame.direct();

        assert_eq!(preview.accuracy, Accuracy::Exact);
        assert_eq!(preview.leds.len(), layout.keys.len());
        for (key, led) in layout.keys.iter().zip(&preview.leds) {
            if let Some(position) = key.led {
                assert_eq!(
                    scale(led.color, led.level),
                    direct.colors()[usize::from(position)]
                );
            }
        }
    }
}
