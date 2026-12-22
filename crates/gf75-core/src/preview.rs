// SPDX-License-Identifier: GPL-3.0-or-later

//! O que cada tecla mostra, para desenhar a prévia do teclado.
//!
//! A interface só desenha o [`Frame`] e não precisa conhecer o protocolo. Cada
//! forma de acender os LEDs é uma [`Scene`]: nesta versão, só a estática, a
//! partir do [`Lighting`]. Cores por tecla, efeitos animados e LEDs reagindo ao
//! áudio podem virar outras cenas sem mudar quem desenha.

use std::time::Duration;

use crate::{Layout, Lighting, Mode, Rgb, Style};

/// Brilho máximo do teclado.
const MAX_BRIGHTNESS: u8 = 9;

/// Luz de um LED.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Led {
    pub color: Rgb,
    /// De 0, apagado, a 1, brilho máximo. Linear; a curva de percepção fica com
    /// quem desenha.
    pub level: f32,
}

impl Led {
    pub const OFF: Self = Self {
        color: Rgb::new(0, 0, 0),
        level: 0.0,
    };

    pub fn is_lit(&self) -> bool {
        self.level > 0.0
    }
}

/// Quanto a prévia corresponde ao que o teclado mostra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accuracy {
    /// Mostra o que o teclado mostra.
    Exact,
    /// Um efeito animado ou que reage às teclas, mostrado parado.
    Approximate,
    /// Um modo que o GF75 não controla. Os LEDs aparecem apagados.
    Unknown,
}

/// Luz de cada tecla em um instante, na mesma ordem de [`Layout::keys`].
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub leds: Vec<Led>,
    pub accuracy: Accuracy,
}

impl Frame {
    /// Todas as teclas apagadas.
    pub fn off(layout: &Layout, accuracy: Accuracy) -> Self {
        Self {
            leds: vec![Led::OFF; layout.keys.len()],
            accuracy,
        }
    }

    /// Luz da tecla com esse `id`.
    pub fn led(&self, layout: &Layout, id: &str) -> Option<Led> {
        let index = layout.keys.iter().position(|key| key.id == id)?;
        self.leds.get(index).copied()
    }
}

/// Forma de acender os LEDs ao longo do tempo.
pub trait Scene {
    /// Luz de cada tecla no instante `time`, contado do início da cena.
    fn frame(&self, layout: &Layout, time: Duration) -> Frame;

    /// Se o resultado muda com o tempo. Sem animação, quem desenha não precisa
    /// pedir quadros novos.
    fn is_animated(&self) -> bool;
}

/// Cena parada, a partir de um estado da iluminação, como o de
/// [`Draft::preview`](crate::Draft::preview).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaticScene {
    lighting: Lighting,
}

impl StaticScene {
    pub fn new(lighting: Lighting) -> Self {
        Self { lighting }
    }
}

/// O que acende, antes de distribuir pelas teclas.
enum Fill {
    Solid(Rgb),
    /// Arco-íris da esquerda para a direita.
    Rainbow,
}

impl Scene for StaticScene {
    fn frame(&self, layout: &Layout, _time: Duration) -> Frame {
        let lighting = &self.lighting;
        let style = match lighting.mode {
            Mode::Off => return Frame::off(layout, Accuracy::Exact),
            Mode::Other => return Frame::off(layout, Accuracy::Unknown),
            Mode::Fixed => Style::Fixed,
            Mode::Effect(effect) => Style::Effect(effect),
        };
        let settings = lighting.settings(style);
        let level = f32::from(settings.brightness.min(MAX_BRIGHTNESS)) / f32::from(MAX_BRIGHTNESS);
        // Sem uma cor, é o multicolorido ou um efeito com cores próprias.
        let fill = settings.color.map_or(Fill::Rainbow, Fill::Solid);
        let accuracy = match style {
            Style::Fixed => Accuracy::Exact,
            Style::Effect(_) => Accuracy::Approximate,
        };

        let width = layout.case.width;
        let leds = layout
            .keys
            .iter()
            .map(|key| Led {
                color: match fill {
                    Fill::Solid(color) => color,
                    Fill::Rainbow => {
                        let center = key.rect.x + key.rect.width / 2.0;
                        hue((center / width).clamp(0.0, 1.0))
                    }
                },
                level,
            })
            .collect();
        Frame { leds, accuracy }
    }

    fn is_animated(&self) -> bool {
        false
    }
}

/// Cor pura de um matiz, de 0 (vermelho) a 1 (de volta ao vermelho).
pub(crate) fn hue(position: f32) -> Rgb {
    let sector = (position.rem_euclid(1.0) * 6.0).min(5.999_999);
    let rising = sector.fract();
    let falling = 1.0 - rising;
    let (r, g, b) = match sector as u8 {
        0 => (1.0, rising, 0.0),
        1 => (falling, 1.0, 0.0),
        2 => (0.0, 1.0, rising),
        3 => (0.0, falling, 1.0),
        4 => (rising, 0.0, 1.0),
        _ => (1.0, 0.0, falling),
    };
    let channel = |value: f32| (value * 255.0).round() as u8;
    Rgb::new(channel(r), channel(g), channel(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Effect, Settings};

    const BLUE: Rgb = Rgb::new(0x35, 0x84, 0xe4);
    const RED: Rgb = Rgb::new(0xff, 0x00, 0x00);

    fn lighting(mode: Mode, color: Option<Rgb>, brightness: u8) -> Lighting {
        Lighting {
            mode,
            color,
            brightness,
            custom_slot: RED,
            effects: [Settings {
                color: Some(RED),
                brightness: 3,
                speed: 2,
            }; 17],
        }
    }

    fn render(lighting: Lighting) -> (Layout, Frame) {
        let layout = Layout::f75();
        let frame = StaticScene::new(lighting).frame(&layout, Duration::ZERO);
        assert_eq!(frame.leds.len(), layout.keys.len());
        (layout, frame)
    }

    #[test]
    fn cor_fixa_acende_todas_as_teclas_com_o_brilho() {
        let (_, frame) = render(lighting(Mode::Fixed, Some(BLUE), 9));
        assert_eq!(frame.accuracy, Accuracy::Exact);
        assert!(frame.leds.iter().all(|led| *led
            == Led {
                color: BLUE,
                level: 1.0
            }));

        let (_, dim) = render(lighting(Mode::Fixed, Some(BLUE), 3));
        assert!(
            dim.leds
                .iter()
                .all(|led| (led.level - 1.0 / 3.0).abs() < 1e-6)
        );
        let (_, zero) = render(lighting(Mode::Fixed, Some(BLUE), 0));
        assert!(zero.leds.iter().all(|led| !led.is_lit()));
    }

    #[test]
    fn desligado_apaga_tudo() {
        let (_, frame) = render(lighting(Mode::Off, Some(BLUE), 9));
        assert_eq!(frame.accuracy, Accuracy::Exact);
        assert!(frame.leds.iter().all(|led| *led == Led::OFF));
    }

    #[test]
    fn modo_desconhecido_fica_apagado_e_avisa() {
        let (_, frame) = render(lighting(Mode::Other, Some(BLUE), 9));
        assert_eq!(frame.accuracy, Accuracy::Unknown);
        assert!(frame.leds.iter().all(|led| !led.is_lit()));
    }

    #[test]
    fn multicolorido_vai_do_vermelho_pela_largura() {
        let (layout, frame) = render(lighting(Mode::Fixed, None, 9));
        let esc = frame.led(&layout, "esc").unwrap();
        let space = frame.led(&layout, "space").unwrap();
        let right = frame.led(&layout, "right").unwrap();
        assert_eq!(esc.color.r, 0xff, "começa no vermelho");
        assert!(esc.color.b == 0 && esc.color.g < 0x40);
        assert_ne!(space.color, esc.color);
        assert_ne!(right.color, space.color);
        // Teclas na mesma coluna têm a mesma cor.
        assert_eq!(frame.led(&layout, "delete"), frame.led(&layout, "page_up"));
        assert!(frame.leds.iter().all(|led| led.level == 1.0));
    }

    #[test]
    fn efeitos_usam_os_proprios_ajustes_e_sao_aproximados() {
        let effect = |number| Mode::Effect(Effect::new(number).unwrap());
        let (_, frame) = render(lighting(effect(2), Some(BLUE), 9));
        assert_eq!(frame.accuracy, Accuracy::Approximate);
        assert!(frame.leds.iter().all(|led| led.color == RED));
        assert!(
            frame
                .leds
                .iter()
                .all(|led| (led.level - 1.0 / 3.0).abs() < 1e-6)
        );

        // Com cores próprias, ou no multicolorido, mostra o arco-íris.
        let mut own = lighting(effect(3), Some(BLUE), 9);
        own.effects[1].color = None;
        let (layout, frame) = render(own);
        assert_ne!(frame.led(&layout, "esc"), frame.led(&layout, "right"));
        assert_eq!(frame.accuracy, Accuracy::Approximate);
    }

    #[test]
    fn cena_estatica_nao_muda_com_o_tempo() {
        let layout = Layout::f75();
        let scene = StaticScene::new(lighting(Mode::Fixed, None, 5));
        assert!(!scene.is_animated());
        assert_eq!(
            scene.frame(&layout, Duration::ZERO),
            scene.frame(&layout, Duration::from_secs(3))
        );
    }

    #[test]
    fn matiz_percorre_as_cores_puras() {
        assert_eq!(hue(0.0), RED);
        assert_eq!(hue(1.0 / 3.0), Rgb::new(0, 255, 0));
        assert_eq!(hue(2.0 / 3.0), Rgb::new(0, 0, 255));
        assert_eq!(hue(1.0), RED);
        assert_eq!(hue(0.5), Rgb::new(0, 255, 255));
    }

    #[test]
    fn mostra_os_ajustes_em_edicao() {
        let mut draft = crate::Draft::new();
        draft.set_applied(lighting(Mode::Fixed, Some(BLUE), 9));
        draft.edit(|edits| {
            edits.color = Some(RED);
            edits.brightness = Some(3);
        });
        let (layout, frame) = render(draft.preview().unwrap());
        let esc = frame.led(&layout, "esc").unwrap();
        assert_eq!(esc.color, RED);
        assert!((esc.level - 1.0 / 3.0).abs() < 1e-6);

        draft.discard();
        let (_, frame) = render(draft.preview().unwrap());
        assert!(frame.leds.iter().all(|led| led.color == BLUE));
    }

    #[test]
    fn procura_tecla_inexistente() {
        let (layout, frame) = render(lighting(Mode::Fixed, Some(BLUE), 9));
        assert_eq!(frame.led(&layout, "insert"), None);
    }
}
