// SPDX-License-Identifier: GPL-3.0-or-later

//! Transforma os níveis do áudio em quadros da reação (issues #40 e #45).
//!
//! O mesmo [`ReactionFrame`] vira o [`DirectFrame`] enviado ao teclado e o
//! [`Frame`] da prévia, então os dois mostram a mesma coisa.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use crate::preview::hue;
use crate::{Accuracy, DirectFrame, Frame, Layout, Led, Levels, Rgb, SPECTRUM};

/// Brilho percebido em silêncio e piso do brilho com som no [`ReactionEffect::Pulse`].
/// Mantém o teclado aceso, de leve, para a reação não parecer o teclado desligado.
const IDLE_BRIGHTNESS: f32 = 0.4;
/// Brilho em silêncio do [`ReactionEffect::Pulse`], já como luz no [`Led::level`].
pub const IDLE_LEVEL: f32 = IDLE_BRIGHTNESS * IDLE_BRIGHTNESS;
/// Brilho percebido das teclas apagadas nos outros efeitos: baixo, para as barras,
/// as ondas e as faíscas aparecerem, mas sem o teclado parecer desligado.
const FLOOR_BRIGHTNESS: f32 = 0.2;
/// Subida do pulso acima da média recente que conta como batida, nas ondas.
const ONSET: f32 = 0.2;
/// A média recente do pulso, para achar as batidas.
const ONSET_AVERAGE: Duration = Duration::from_millis(300);
/// Intervalo mínimo entre duas ondas.
const ONSET_GAP: Duration = Duration::from_millis(150);
/// Velocidade da onda, em fileiras por segundo, e largura, em fileiras.
const WAVE_SPEED: f32 = 9.0;
const WAVE_WIDTH: f32 = 1.2;
/// Ondas ao mesmo tempo. Com mais batidas, a mais antiga some.
const MAX_WAVES: usize = 6;
/// Faixas mais agudas do espectro, que acendem as faíscas.
const SPARK_BANDS: usize = 6;
/// Faíscas por segundo com os agudos no máximo.
const SPARK_RATE: f32 = 45.0;
/// Tempo para a faísca cair a ~37% do brilho.
const SPARK_DECAY: Duration = Duration::from_millis(300);
/// Abaixo disso, a faísca se apaga de vez, para o quadro parar em silêncio.
const SPARK_MIN: f32 = 0.01;
/// O maior passo de tempo de um quadro. Depois de uma pausa longa, as ondas e
/// faíscas não saltam de uma vez.
const MAX_STEP: Duration = Duration::from_millis(250);

/// Cor da reação enquanto o usuário não escolher outra e o sistema não informar a
/// dele. É o azul da paleta do app.
pub const DEFAULT_REACTION_COLOR: Rgb = Rgb::new(0x00, 0x00, 0xff);

/// De onde vem a cor da reação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorSource {
    /// A cor de destaque do sistema, informada por [`Reaction::set_accent`]. Até a
    /// primeira, vale a de [`Reaction::set_fallback`].
    System,
    /// Uma cor escolhida pelo usuário.
    Custom(Rgb),
    /// O multicolorido do teclado: arco-íris da esquerda para a direita, começando
    /// no vermelho, igual ao da prévia da iluminação.
    Rainbow,
    /// Várias cores em gradiente, da esquerda para a direita do teclado. Com uma
    /// só, ela vale para todas as teclas; sem nenhuma, usa a do sistema.
    Gradient(Vec<Rgb>),
}

/// Como as teclas reagem ao som. A cor de cada tecla vem sempre da [`ColorSource`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReactionEffect {
    /// O teclado todo pulsa com o som.
    #[default]
    Pulse,
    /// Cada coluna é uma faixa de frequência, com os graves à esquerda, e as barras
    /// sobem de baixo para cima.
    Spectrum,
    /// O espectro espelhado, com os graves no meio e os agudos nas bordas.
    Center,
    /// Uma barra de volume que sobe de baixo para cima no teclado todo.
    Meter,
    /// Cada batida solta uma onda que sobe da fileira de baixo e some.
    Waves,
    /// Os agudos acendem teclas ao acaso, que se apagam aos poucos.
    Sparks,
}

impl ReactionEffect {
    pub const ALL: [Self; 6] = [
        Self::Pulse,
        Self::Spectrum,
        Self::Center,
        Self::Meter,
        Self::Waves,
        Self::Sparks,
    ];
}

impl fmt::Display for ReactionEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pulse => "pulse",
            Self::Spectrum => "spectrum",
            Self::Center => "center",
            Self::Meter => "meter",
            Self::Waves => "waves",
            Self::Sparks => "sparks",
        })
    }
}

impl FromStr for ReactionEffect {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|effect| effect.to_string() == text)
            .ok_or(())
    }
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

/// Uma onda, desde a batida que a soltou.
#[derive(Debug, Clone, Copy)]
struct Wave {
    age: f32,
    strength: f32,
}

/// O que os efeitos animados guardam entre um quadro e o seguinte.
#[derive(Debug, Clone)]
struct Motion {
    /// Média recente do pulso, para achar as batidas.
    average: f32,
    since_onset: f32,
    waves: Vec<Wave>,
    /// Brilho de cada faísca, por tecla.
    sparks: Vec<f32>,
    /// Fração de faísca acumulada, para a taxa valer em qualquer FPS.
    pending: f32,
    /// Gerador xorshift: as faíscas só precisam parecer ao acaso.
    seed: u32,
}

impl Motion {
    fn new(keys: usize) -> Self {
        Self {
            average: 0.0,
            since_onset: f32::INFINITY,
            waves: Vec::new(),
            sparks: vec![0.0; keys],
            pending: 0.0,
            seed: 0x9e37_79b9,
        }
    }

    fn random(&mut self) -> u32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed
    }
}

/// Monta os quadros da reação para um layout.
#[derive(Debug, Clone)]
pub struct Reaction {
    /// Centro horizontal de cada tecla, de 0 (a mais à esquerda) a 1.
    spread: Vec<f32>,
    /// Cor de cada tecla no multicolorido.
    rainbow: Vec<Rgb>,
    /// Fileira de cada tecla, de 0 (a de baixo) até `rows - 1`.
    row: Vec<f32>,
    rows: f32,
    positions: Vec<Option<u16>>,
    source: ColorSource,
    /// Última cor do sistema. `None` se ele nunca informou uma.
    accent: Option<Rgb>,
    /// Usada no lugar da cor do sistema enquanto ela nunca foi informada.
    fallback: Rgb,
    effect: ReactionEffect,
    /// Cor de cada tecla para a fonte atual, recalculada só quando ela muda.
    colors: Vec<Rgb>,
    motion: Motion,
}

impl Reaction {
    pub fn new(layout: &Layout, source: ColorSource, accent: impl Into<Option<Rgb>>) -> Self {
        let centers: Vec<f32> = layout
            .keys
            .iter()
            .map(|key| key.rect.x + key.rect.width / 2.0)
            .collect();
        let (row, rows) = rows(layout);
        let mut reaction = Self {
            spread: spread(&centers),
            // Pela largura da caixa, como a prévia, para as cores serem as mesmas.
            rainbow: centers
                .iter()
                .map(|center| hue((center / layout.case.width).clamp(0.0, 1.0)))
                .collect(),
            row,
            rows,
            positions: layout.keys.iter().map(|key| key.led).collect(),
            source,
            accent: accent.into(),
            fallback: DEFAULT_REACTION_COLOR,
            effect: ReactionEffect::default(),
            colors: Vec::new(),
            motion: Motion::new(layout.keys.len()),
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

    pub fn effect(&self) -> ReactionEffect {
        self.effect
    }

    /// Troca o efeito. As ondas e faíscas do anterior somem.
    pub fn set_effect(&mut self, effect: ReactionEffect) {
        if effect != self.effect {
            self.effect = effect;
            self.reset();
        }
    }

    /// Esquece as ondas e faíscas, para a reação recomeçar sem elas.
    pub fn reset(&mut self) {
        self.motion = Motion::new(self.spread.len());
    }

    /// Cor de destaque atual do sistema. Só muda o quadro com [`ColorSource::System`]
    /// ou um gradiente vazio.
    pub fn set_accent(&mut self, accent: Rgb) {
        if self.accent != Some(accent) {
            self.accent = Some(accent);
            self.paint();
        }
    }

    /// Cor usada no lugar da do sistema enquanto ele não informar nenhuma. Depois
    /// da primeira, vale sempre a última informada.
    pub fn set_fallback(&mut self, fallback: Rgb) {
        if fallback != self.fallback {
            self.fallback = fallback;
            self.paint();
        }
    }

    /// Quadro para os níveis atuais, `elapsed` depois do anterior. Em silêncio,
    /// os efeitos param em um quadro fixo, depois de as ondas e faíscas sumirem,
    /// para o teclado não piscar com ruído.
    pub fn frame(&mut self, levels: &Levels, elapsed: Duration) -> ReactionFrame {
        let step = elapsed.min(MAX_STEP).as_secs_f32();
        let brightness = match self.effect {
            ReactionEffect::Pulse => self.pulse(levels),
            ReactionEffect::Spectrum => {
                self.bars(|reaction, key| spectrum_at(levels, reaction.spread[key]))
            }
            ReactionEffect::Center => self.bars(|reaction, key| {
                spectrum_at(levels, (reaction.spread[key] - 0.5).abs() * 2.0)
            }),
            ReactionEffect::Meter => {
                self.bars(|_, _| if levels.silent { 0.0 } else { levels.pulse })
            }
            ReactionEffect::Waves => self.waves(levels, step),
            ReactionEffect::Sparks => self.sparks(levels, step),
        };
        // O olho percebe a luz com um expoente perto de 2: sem a curva, metade do
        // brilho pareceria quase o máximo nos LEDs.
        ReactionFrame {
            leds: self
                .colors
                .iter()
                .zip(brightness)
                .map(|(&color, brightness)| {
                    let brightness = brightness.clamp(0.0, 1.0);
                    Led {
                        color,
                        level: brightness * brightness,
                    }
                })
                .collect(),
            positions: self.positions.clone(),
        }
    }

    /// O brilho segue o [`Levels::pulse`], que varia com a música em qualquer
    /// volume. Em silêncio, fica no [`IDLE_LEVEL`].
    fn pulse(&self, levels: &Levels) -> Vec<f32> {
        let brightness = if levels.silent {
            IDLE_BRIGHTNESS
        } else {
            IDLE_BRIGHTNESS + (1.0 - IDLE_BRIGHTNESS) * levels.pulse.clamp(0.0, 1.0)
        };
        vec![brightness; self.spread.len()]
    }

    /// Barras que sobem de baixo para cima, com a altura de cada tecla de 0 a 1.
    /// A tecla do topo da barra acende em parte, para a barra subir suave.
    fn bars(&self, height: impl Fn(&Self, usize) -> f32) -> Vec<f32> {
        (0..self.spread.len())
            .map(|key| {
                let lit =
                    (height(self, key).clamp(0.0, 1.0) * self.rows - self.row[key]).clamp(0.0, 1.0);
                lift(lit)
            })
            .collect()
    }

    fn waves(&mut self, levels: &Levels, step: f32) -> Vec<f32> {
        let motion = &mut self.motion;
        let life = (self.rows + WAVE_WIDTH) / WAVE_SPEED;
        for wave in &mut motion.waves {
            wave.age += step;
        }
        motion.waves.retain(|wave| wave.age < life);
        motion.since_onset += step;
        let pulse = if levels.silent { 0.0 } else { levels.pulse };
        if pulse - motion.average > ONSET && motion.since_onset >= ONSET_GAP.as_secs_f32() {
            if motion.waves.len() == MAX_WAVES {
                motion.waves.remove(0);
            }
            motion.waves.push(Wave {
                age: 0.0,
                strength: pulse,
            });
            motion.since_onset = 0.0;
        }
        motion.average += (pulse - motion.average) * follow(step, ONSET_AVERAGE);

        self.row
            .iter()
            .map(|&row| {
                let lit = self
                    .motion
                    .waves
                    .iter()
                    .map(|wave| {
                        // Começa meia fileira abaixo da de baixo e passa da de cima.
                        let front = wave.age * WAVE_SPEED - WAVE_WIDTH / 2.0;
                        let shape = (1.0 - (row - front).abs() / WAVE_WIDTH).max(0.0);
                        shape * wave.strength * (1.0 - wave.age / life)
                    })
                    .fold(0.0, f32::max);
                lift(lit)
            })
            .collect()
    }

    fn sparks(&mut self, levels: &Levels, step: f32) -> Vec<f32> {
        let motion = &mut self.motion;
        let fade = (-step / SPARK_DECAY.as_secs_f32()).exp();
        for spark in &mut motion.sparks {
            *spark *= fade;
            if *spark < SPARK_MIN {
                *spark = 0.0;
            }
        }
        let treble = if levels.silent {
            0.0
        } else {
            levels.spectrum[SPECTRUM - SPARK_BANDS..]
                .iter()
                .sum::<f32>()
                / SPARK_BANDS as f32
        };
        // Ao quadrado, para os agudos fracos quase não soltarem faíscas.
        motion.pending += SPARK_RATE * treble * treble * step;
        let keys = motion.sparks.len();
        while motion.pending >= 1.0 && keys > 0 {
            motion.pending -= 1.0;
            let key = motion.random() as usize % keys;
            motion.sparks[key] = 1.0;
        }
        if treble == 0.0 {
            motion.pending = 0.0;
        }
        motion.sparks.iter().map(|&spark| lift(spark)).collect()
    }

    fn paint(&mut self) {
        let accent = self.accent.unwrap_or(self.fallback);
        self.colors = match &self.source {
            ColorSource::System => vec![accent; self.spread.len()],
            ColorSource::Custom(color) => vec![*color; self.spread.len()],
            ColorSource::Rainbow => self.rainbow.clone(),
            ColorSource::Gradient(stops) if stops.is_empty() => {
                vec![accent; self.spread.len()]
            }
            ColorSource::Gradient(stops) => self
                .spread
                .iter()
                .map(|&position| gradient(stops, position))
                .collect(),
        };
    }
}

/// Do aceso de 0 a 1 para o brilho percebido, a partir do piso dos efeitos.
fn lift(lit: f32) -> f32 {
    FLOOR_BRIGHTNESS + (1.0 - FLOOR_BRIGHTNESS) * lit.clamp(0.0, 1.0)
}

/// Fração do caminho até o alvo em `step` segundos, com a constante `time`.
fn follow(step: f32, time: Duration) -> f32 {
    1.0 - (-step / time.as_secs_f32()).exp()
}

/// Faixa do espectro na posição de 0 (graves) a 1 (agudos). Zero em silêncio.
fn spectrum_at(levels: &Levels, position: f32) -> f32 {
    if levels.silent {
        return 0.0;
    }
    let band = ((position.clamp(0.0, 1.0) * SPECTRUM as f32) as usize).min(SPECTRUM - 1);
    levels.spectrum[band]
}

/// Centro horizontal de cada tecla, de 0 (a mais à esquerda) a 1.
fn spread(centers: &[f32]) -> Vec<f32> {
    let left = centers.iter().copied().fold(f32::INFINITY, f32::min);
    let right = centers.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let width = right - left;
    centers
        .iter()
        .map(|center| {
            if width > 0.0 {
                ((center - left) / width).clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
        .collect()
}

/// Fileira de cada tecla, contada de baixo, e o número de fileiras. Teclas com
/// centros a menos de meia tecla na vertical ficam na mesma fileira.
fn rows(layout: &Layout) -> (Vec<f32>, f32) {
    let centers: Vec<f32> = layout
        .keys
        .iter()
        .map(|key| key.rect.y + key.rect.height / 2.0)
        .collect();
    let mut sorted = centers.clone();
    sorted.sort_by(f32::total_cmp);
    // Centro de cima de cada fileira, de cima para baixo.
    let mut tops: Vec<f32> = Vec::new();
    for center in sorted {
        if tops.last().is_none_or(|top| center - top > 0.5) {
            tops.push(center);
        }
    }
    let count = tops.len();
    let row = centers
        .iter()
        .map(|center| {
            let from_top = tops.iter().rposition(|top| top <= center).unwrap_or(0);
            (count - 1 - from_top) as f32
        })
        .collect();
    (row, count.max(1) as f32)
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
    /// Um quadro a 15 por segundo.
    const STEP: Duration = Duration::from_millis(66);

    fn levels(pulse: f32, silent: bool) -> Levels {
        Levels {
            intensity: pulse,
            pulse,
            bands: [pulse; 3],
            spectrum: [pulse; SPECTRUM],
            rms_db: if silent { -70.0 } else { -10.0 },
            silent,
        }
    }

    fn colors(reaction: &mut Reaction) -> Vec<Rgb> {
        reaction
            .frame(&levels(1.0, false), STEP)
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

    const FLOOR: f32 = FLOOR_BRIGHTNESS * FLOOR_BRIGHTNESS;

    fn spectrum(bands: [f32; SPECTRUM]) -> Levels {
        Levels {
            spectrum: bands,
            ..levels(0.5, false)
        }
    }

    fn level_of(layout: &Layout, frame: &ReactionFrame, id: &str) -> f32 {
        let index = layout
            .keys
            .iter()
            .position(|key| key.id == id)
            .expect("tecla");
        frame.leds()[index].level
    }

    fn with_effect(layout: &Layout, effect: ReactionEffect) -> Reaction {
        let mut reaction = Reaction::new(layout, ColorSource::Custom(RED), ACCENT);
        reaction.set_effect(effect);
        reaction
    }

    /// Avança `frames` quadros com os mesmos níveis e devolve o último.
    fn run(reaction: &mut Reaction, levels: &Levels, frames: usize) -> ReactionFrame {
        let mut frame = reaction.frame(levels, STEP);
        for _ in 1..frames {
            frame = reaction.frame(levels, STEP);
        }
        frame
    }

    #[test]
    fn efeito_tem_nome_estavel() {
        for effect in ReactionEffect::ALL {
            assert_eq!(effect.to_string().parse(), Ok(effect));
        }
        assert_eq!("waves".parse(), Ok(ReactionEffect::Waves));
        assert_eq!("cava".parse::<ReactionEffect>(), Err(()));
        assert_eq!(ReactionEffect::default(), ReactionEffect::Pulse);
    }

    #[test]
    fn fileiras_contam_de_baixo_para_cima() {
        let layout = Layout::f75();
        let reaction = Reaction::new(&layout, ColorSource::System, ACCENT);
        assert_eq!(reaction.rows, 6.0);
        let row = |id: &str| {
            let index = layout.keys.iter().position(|key| key.id == id).unwrap();
            reaction.row[index]
        };
        assert_eq!(row("space"), 0.0);
        assert_eq!(row("right"), 0.0);
        assert_eq!(row("up"), 1.0);
        assert_eq!(row("g"), 2.0);
        assert_eq!(row("esc"), 5.0);
        assert_eq!(row("f12"), 5.0);
    }

    #[test]
    fn espectro_sobe_nas_colunas_da_sua_faixa() {
        let layout = Layout::f75();
        let mut reaction = with_effect(&layout, ReactionEffect::Spectrum);

        // Só os graves, no máximo: a coluna da esquerda acende inteira.
        let mut bass = [0.0; SPECTRUM];
        bass[0] = 1.0;
        let frame = reaction.frame(&spectrum(bass), STEP);
        assert_eq!(level_of(&layout, &frame, "left_ctrl"), 1.0);
        assert_eq!(level_of(&layout, &frame, "esc"), 1.0);
        assert_eq!(level_of(&layout, &frame, "right"), FLOOR);
        assert_eq!(level_of(&layout, &frame, "g"), FLOOR);

        // Todas na metade: as três fileiras de baixo acendem.
        let frame = reaction.frame(&spectrum([0.5; SPECTRUM]), STEP);
        for id in ["space", "right", "up", "g"] {
            assert_eq!(level_of(&layout, &frame, id), 1.0, "{id}");
        }
        for id in ["esc", "f6", "5"] {
            assert_eq!(level_of(&layout, &frame, id), FLOOR, "{id}");
        }

        // A tecla do topo da barra acende em parte.
        let frame = reaction.frame(&spectrum([0.25; SPECTRUM]), STEP);
        let top = level_of(&layout, &frame, "up");
        assert!(top > FLOOR && top < 1.0, "{top}");
    }

    #[test]
    fn centro_espelha_o_espectro() {
        let layout = Layout::f75();
        let mut reaction = with_effect(&layout, ReactionEffect::Center);
        let mut bass = [0.0; SPECTRUM];
        bass[0] = 1.0;
        let frame = reaction.frame(&spectrum(bass), STEP);
        let mut middle = 0;
        for (index, led) in frame.leds().iter().enumerate() {
            let near_middle = (reaction.spread[index] - 0.5).abs() * 2.0 * (SPECTRUM as f32) < 1.0;
            let expected = if near_middle { 1.0 } else { FLOOR };
            assert_eq!(led.level, expected, "{}", layout.keys[index].id);
            middle += usize::from(near_middle);
        }
        assert!(middle > 0);
        assert_eq!(level_of(&layout, &frame, "esc"), FLOOR);

        // Os agudos ficam nas duas bordas.
        let mut treble = [0.0; SPECTRUM];
        treble[SPECTRUM - 1] = 1.0;
        let frame = reaction.frame(&spectrum(treble), STEP);
        assert_eq!(level_of(&layout, &frame, "left_ctrl"), 1.0);
        assert_eq!(level_of(&layout, &frame, "right"), 1.0);
    }

    #[test]
    fn medidor_segue_o_pulso() {
        let layout = Layout::f75();
        let mut reaction = with_effect(&layout, ReactionEffect::Meter);
        let frame = reaction.frame(&levels(0.0, false), STEP);
        assert!(frame.leds().iter().all(|led| led.level == FLOOR));
        let frame = reaction.frame(&levels(1.0, false), STEP);
        assert!(frame.leds().iter().all(|led| led.level == 1.0));
        let frame = reaction.frame(&levels(0.5, false), STEP);
        assert_eq!(level_of(&layout, &frame, "space"), 1.0);
        assert_eq!(level_of(&layout, &frame, "esc"), FLOOR);
    }

    #[test]
    fn ondas_sobem_a_cada_batida() {
        let layout = Layout::f75();
        let mut reaction = with_effect(&layout, ReactionEffect::Waves);
        // Som baixo e constante: nenhuma onda.
        let frame = run(&mut reaction, &levels(0.1, false), 30);
        assert!(frame.leds().iter().all(|led| led.level == FLOOR));

        // A batida solta uma onda, que passa primeiro em baixo e depois em cima.
        let mut bottom = Vec::new();
        let mut top = Vec::new();
        for _ in 0..20 {
            let frame = reaction.frame(&levels(1.0, false), STEP);
            bottom.push(level_of(&layout, &frame, "space"));
            top.push(level_of(&layout, &frame, "esc"));
        }
        let peak = |levels: &[f32]| {
            levels
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(frame, _)| frame)
                .unwrap()
        };
        assert!(bottom[0] > 0.3, "{bottom:?}");
        assert!(top[peak(&top)] > 0.1, "{top:?}");
        assert!(peak(&bottom) < peak(&top), "{bottom:?} {top:?}");
        // Com o som forte e constante, não há batida nova: a onda some.
        assert!(
            top[19] == FLOOR && bottom[19] == FLOOR,
            "{bottom:?} {top:?}"
        );

        // Depois de um intervalo, a próxima batida solta outra.
        run(&mut reaction, &levels(0.1, false), 10);
        let frame = reaction.frame(&levels(1.0, false), STEP);
        assert!(level_of(&layout, &frame, "space") > 0.3);
    }

    #[test]
    fn faiscas_seguem_os_agudos() {
        let layout = Layout::f75();
        let mut reaction = with_effect(&layout, ReactionEffect::Sparks);
        // Sem agudos, nenhuma faísca.
        let frame = run(&mut reaction, &spectrum([0.0; SPECTRUM]), 30);
        assert!(frame.leds().iter().all(|led| led.level == FLOOR));

        // Agudos fortes acendem várias teclas, em lugares diferentes.
        let lit = |frame: &ReactionFrame| {
            frame
                .leds()
                .iter()
                .enumerate()
                .filter(|(_, led)| led.level > 0.5)
                .map(|(index, _)| index)
                .collect::<Vec<_>>()
        };
        let first = lit(&run(&mut reaction, &spectrum([1.0; SPECTRUM]), 3));
        assert!(first.len() >= 4, "{first:?}");
        let later = lit(&run(&mut reaction, &spectrum([1.0; SPECTRUM]), 15));
        assert!(later.len() >= 4 && later != first, "{first:?} {later:?}");

        // Elas se apagam aos poucos.
        let fading = reaction.frame(&levels(0.0, true), STEP);
        assert!(fading.leds().iter().any(|led| led.level > FLOOR));
        let gone = run(&mut reaction, &levels(0.0, true), 45);
        assert!(gone.leds().iter().all(|led| led.level == FLOOR));
    }

    #[test]
    fn silencio_para_cada_efeito_em_um_quadro_fixo() {
        let layout = Layout::f75();
        for effect in ReactionEffect::ALL {
            let mut reaction = with_effect(&layout, effect);
            for pulse in [0.1, 1.0, 0.2, 0.9, 0.1, 1.0] {
                run(&mut reaction, &levels(pulse, false), 3);
            }
            let quiet = run(&mut reaction, &levels(0.02, true), 45).direct();
            let noisy = reaction.frame(&levels(0.09, true), STEP).direct();
            assert_eq!(quiet, noisy, "{effect}");
            assert!(
                quiet
                    .colors()
                    .iter()
                    .any(|color| *color != Rgb::new(0, 0, 0)),
                "{effect}: o teclado não fica apagado"
            );
        }
    }

    #[test]
    fn trocar_de_efeito_esquece_as_ondas() {
        let layout = Layout::f75();
        let mut reaction = with_effect(&layout, ReactionEffect::Waves);
        run(&mut reaction, &levels(0.1, false), 10);
        reaction.frame(&levels(1.0, false), STEP);
        assert!(!reaction.motion.waves.is_empty());
        reaction.set_effect(ReactionEffect::Sparks);
        reaction.set_effect(ReactionEffect::Waves);
        assert!(reaction.motion.waves.is_empty());
        let frame = reaction.frame(&levels(1.0, false), STEP);
        // Sem a média de antes, o som forte conta como batida de novo.
        assert!(level_of(&layout, &frame, "space") > 0.3);
    }

    #[test]
    fn cor_do_sistema_segue_o_destaque() {
        let layout = Layout::f75();
        let mut reaction = Reaction::new(&layout, ColorSource::System, ACCENT);
        assert!(colors(&mut reaction).iter().all(|&color| color == ACCENT));

        reaction.set_accent(GREEN);
        assert!(colors(&mut reaction).iter().all(|&color| color == GREEN));
    }

    #[test]
    fn sem_a_cor_do_sistema_usa_a_reserva() {
        let layout = Layout::f75();
        let mut reaction = Reaction::new(&layout, ColorSource::System, None);
        let all = |reaction: &mut Reaction, expected| {
            colors(reaction).iter().all(|&color| color == expected)
        };
        assert!(all(&mut reaction, DEFAULT_REACTION_COLOR));
        reaction.set_fallback(RED);
        assert!(all(&mut reaction, RED));

        // Depois da primeira cor do sistema, a reserva não volta.
        reaction.set_accent(GREEN);
        reaction.set_fallback(BLUE);
        assert!(all(&mut reaction, GREEN));
    }

    #[test]
    fn cor_definida_ignora_o_destaque() {
        let layout = Layout::f75();
        let mut reaction = Reaction::new(&layout, ColorSource::Custom(RED), ACCENT);
        reaction.set_accent(GREEN);
        assert!(colors(&mut reaction).iter().all(|&color| color == RED));
    }

    #[test]
    fn gradiente_vai_da_esquerda_para_a_direita() {
        let layout = Layout::f75();
        let mut reaction = Reaction::new(&layout, ColorSource::Gradient(vec![RED, BLUE]), ACCENT);
        let frame = reaction.frame(&levels(1.0, false), STEP);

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
    fn multicolorido_e_o_mesmo_da_previa() {
        let layout = Layout::f75();
        let mut reaction = Reaction::new(&layout, ColorSource::Rainbow, ACCENT);
        reaction.set_accent(GREEN);
        let frame = reaction.frame(&levels(1.0, false), STEP);
        let lighting = crate::Lighting {
            mode: crate::Mode::Fixed,
            color: None,
            brightness: 9,
            custom_slot: RED,
            effects: [crate::Settings {
                color: None,
                brightness: 9,
                speed: 0,
            }; 17],
        };
        let still =
            crate::Scene::frame(&crate::StaticScene::new(lighting), &layout, Duration::ZERO);
        let colors: Vec<Rgb> = frame.leds().iter().map(|led| led.color).collect();
        let expected: Vec<Rgb> = still.leds.iter().map(|led| led.color).collect();
        assert_eq!(colors, expected);
        assert_eq!(
            color_of(&layout, &frame, "esc").r,
            0xff,
            "começa no vermelho"
        );
        assert_ne!(
            color_of(&layout, &frame, "esc"),
            color_of(&layout, &frame, "right")
        );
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
        let mut single = Reaction::new(&layout, ColorSource::Gradient(vec![GREEN]), ACCENT);
        assert!(colors(&mut single).iter().all(|&color| color == GREEN));
        let mut empty = Reaction::new(&layout, ColorSource::Gradient(Vec::new()), ACCENT);
        assert!(colors(&mut empty).iter().all(|&color| color == ACCENT));
    }

    #[test]
    fn brilho_acompanha_o_pulso() {
        let layout = Layout::f75();
        let mut reaction = Reaction::new(&layout, ColorSource::Custom(RED), ACCENT);
        let mut level = |pulse| reaction.frame(&levels(pulse, false), STEP).leds()[0].level;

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
        let mut reaction = Reaction::new(&layout, ColorSource::System, ACCENT);
        // Ruído abaixo do limiar, com intensidade oscilando, não muda o quadro.
        let quiet = reaction.frame(&levels(0.02, true), STEP).direct();
        let noisy = reaction.frame(&levels(0.09, true), STEP).direct();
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
        let mut reaction = Reaction::new(&layout, ColorSource::Custom(RED), ACCENT);
        let direct = reaction.frame(&levels(1.0, false), STEP).direct();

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
        let mut reaction =
            Reaction::new(&layout, ColorSource::Custom(Rgb::new(200, 100, 0)), ACCENT);
        let direct = reaction.frame(&levels(0.0, true), STEP).direct();
        let led = layout
            .key("esc")
            .and_then(|key| key.led)
            .expect("esc tem LED");
        assert_eq!(direct.colors()[usize::from(led)], Rgb::new(32, 16, 0));
    }

    #[test]
    fn previa_mostra_o_mesmo_que_o_teclado() {
        let layout = Layout::f75();
        let mut reaction = Reaction::new(&layout, ColorSource::Gradient(vec![RED, BLUE]), ACCENT);
        let frame = reaction.frame(&levels(0.5, false), STEP);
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
