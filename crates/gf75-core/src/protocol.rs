// SPDX-License-Identifier: GPL-3.0-or-later

//! Formato das mensagens, conforme `docs/protocolo.md`.

use std::fmt;

use crate::model::Model;
use crate::{Effect, Error, Rgb};

pub(crate) const REPORT_LEN: usize = 520;
const REPORT_ID: u8 = 0x06;
const HEADER_LEN: usize = 8;
const TRAILER: [u8; 2] = [0x5a, 0xa5];
/// Índice de cor do modo multicolorido.
pub(crate) const MULTICOLOR: u8 = 7;

pub(crate) type Report = [u8; REPORT_LEN];

/// Comandos de leitura permitidos. Não alteram a configuração do teclado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadCommand {
    Signature,
    Config,
    Palette,
}

impl ReadCommand {
    pub const ALL: [Self; 3] = [Self::Signature, Self::Config, Self::Palette];

    /// Primeiros bytes do pedido. O restante dos 520 bytes é zero.
    pub const fn header(self) -> [u8; HEADER_LEN] {
        let (command, sub) = match self {
            Self::Signature => (0x82, 0x01),
            Self::Config => (0x84, 0x00),
            Self::Palette => (0x8a, 0x00),
        };
        let [low, high] = (self.payload_len() as u16).to_le_bytes();
        [REPORT_ID, command, sub, 0x00, 0x01, 0x00, low, high]
    }

    const fn payload_len(self) -> usize {
        match self {
            Self::Signature => 6,
            Self::Config => 128,
            Self::Palette => 512,
        }
    }

    const fn trailer_offset(self) -> Option<usize> {
        match self {
            Self::Signature => None,
            Self::Config => Some(126),
            Self::Palette => Some(506),
        }
    }

    pub(crate) fn request(self) -> Report {
        let mut report = [0; REPORT_LEN];
        report[..HEADER_LEN].copy_from_slice(&self.header());
        report
    }

    /// Valida a resposta e devolve só os dados, sem o cabeçalho.
    pub(crate) fn parse<const N: usize>(self, reply: &[u8]) -> Result<[u8; N], Error> {
        let expected = HEADER_LEN + self.payload_len();
        let short = Error::ShortReply {
            command: self,
            received: reply.len(),
            expected,
        };
        if reply.len() < expected {
            return Err(short);
        }

        let (header, rest) = reply.split_at(HEADER_LEN);
        if header != self.header() {
            let mut received = [0; HEADER_LEN];
            received.copy_from_slice(header);
            return Err(Error::HeaderMismatch {
                command: self,
                received,
            });
        }

        let payload = &rest[..self.payload_len()];
        if let Some(offset) = self.trailer_offset() {
            let received = [payload[offset], payload[offset + 1]];
            if received != TRAILER {
                return Err(Error::MissingTrailer {
                    command: self,
                    received,
                });
            }
        }
        payload.try_into().map_err(|_| short)
    }
}

impl fmt::Display for ReadCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Signature => "assinatura do modelo",
            Self::Config => "configuração",
            Self::Palette => "paleta",
        })
    }
}

/// Comandos de gravação permitidos, validados no teclado de referência.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteCommand {
    Config,
    Palette,
}

impl WriteCommand {
    pub const ALL: [Self; 2] = [Self::Config, Self::Palette];

    /// Primeiros bytes da gravação. O bloco completo vem em seguida.
    pub const fn header(self) -> [u8; HEADER_LEN] {
        let command = match self {
            Self::Config => 0x04,
            Self::Palette => 0x0a,
        };
        let mut header = self.read_back().header();
        header[1] = command;
        header
    }

    /// Leitura do mesmo bloco.
    pub(crate) const fn read_back(self) -> ReadCommand {
        match self {
            Self::Config => ReadCommand::Config,
            Self::Palette => ReadCommand::Palette,
        }
    }

    /// Únicas mudanças que uma gravação pode fazer.
    fn allows(self, current: &[u8], next: &[u8], offset: usize, limits: Limits) -> bool {
        match self {
            Self::Config => allows_config_change(current, next, offset, limits),
            Self::Palette => allows_palette_change(offset, limits.effects),
        }
    }

    /// Monta a gravação, recusando mudanças não permitidas.
    pub(crate) fn request<const N: usize>(
        self,
        current: &[u8; N],
        next: &[u8; N],
        limits: impl Into<Limits>,
    ) -> Result<Report, Error> {
        let limits = limits.into();
        if N != self.read_back().payload_len() {
            return Err(Error::InvalidBlock(self));
        }
        if let Some(offset) =
            (0..N).find(|&i| current[i] != next[i] && !self.allows(current, next, i, limits))
        {
            return Err(Error::ProtectedByte {
                command: self,
                offset,
            });
        }
        let mut report = [0; REPORT_LEN];
        report[..HEADER_LEN].copy_from_slice(&self.header());
        report[HEADER_LEN..HEADER_LEN + N].copy_from_slice(next);
        Ok(report)
    }
}

impl fmt::Display for WriteCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Config => "gravação da configuração",
            Self::Palette => "gravação da paleta",
        })
    }
}

/// Quais efeitos nativos podem ser selecionados e ajustados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EffectAccess {
    /// Nenhum: só a cor fixa e os LEDs desligados. Para revisões não testadas.
    FixedOnly,
    Validated,
    /// Só para testar os efeitos no teclado de referência.
    All,
}

/// O que uma gravação pode mudar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(crate) effects: EffectAccess,
    /// Modo (bytes 9 e 10) que já estava ativo no teclado e pode voltar.
    pub(crate) returning: Option<[u8; 2]>,
}

impl From<EffectAccess> for Limits {
    fn from(effects: EffectAccess) -> Self {
        Self {
            effects,
            returning: None,
        }
    }
}

/// `offset` é um byte que difere entre os dois blocos de configuração.
fn allows_config_change(current: &[u8], next: &[u8], offset: usize, limits: Limits) -> bool {
    let effects = limits.effects;
    let value = next[offset];
    let returning = limits.returning == Some([next[9], next[10]]);
    match offset {
        9 | 10 if returning => true,
        9 => value == 0,
        10 => {
            value <= 1
                || Effect::new(value).is_some_and(|effect| match effects {
                    EffectAccess::FixedOnly => false,
                    EffectAccess::Validated => effect.is_validated(),
                    EffectAccess::All => true,
                })
        }
        // Ajustes da cor fixa e do efeito que está saindo ou entrando.
        _ => [1, current[10], next[10]].into_iter().any(|number| {
            if number != 1 && effects == EffectAccess::FixedOnly {
                return false;
            }
            let Some(settings) = effect_offset(number) else {
                return false;
            };
            if offset == settings {
                return value <= 9;
            }
            let same_color = value & 0x0f == current[offset] & 0x0f;
            let accepts_color = Effect::new(number).is_none_or(Effect::accepts_color);
            offset == settings + 1
                && value >> 4 <= Effect::MAX_SPEED
                && (same_color || accepts_color && value & 0x0f <= MULTICOLOR)
        }),
    }
}

/// Só a primeira cor da cor fixa e dos efeitos que aceitam cor.
fn allows_palette_change(offset: usize, effects: EffectAccess) -> bool {
    let is_first_color = |number: u8| {
        let start = first_color_offset(number);
        (start..start + 3).contains(&offset)
    };
    is_first_color(1)
        || Effect::all()
            .filter(|effect| match effects {
                EffectAccess::FixedOnly => false,
                EffectAccess::All => effect.accepts_color() && effect.is_validated(),
                EffectAccess::Validated => effect.accepts_free_color(),
            })
            .any(|effect| is_first_color(effect.number()))
}

/// Posição na paleta da primeira das sete cores do efeito.
fn first_color_offset(effect: u8) -> usize {
    21 * usize::from(effect)
}

/// Quadro do modo direto (comando `0x08`): uma cor por posição de LED, enviada em
/// tempo real. As fontes indicam que não é gravado na memória do teclado, o que
/// ainda está em validação (issue #36).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectFrame([Rgb; DirectFrame::LEDS]);

impl DirectFrame {
    /// Posições do quadro, segundo o keylux. Nem todas são teclas.
    pub const LEDS: usize = 126;
    const PAYLOAD_LEN: usize = 3 * Self::LEDS;

    /// Primeiros bytes do envio. As cores vêm em seguida, intercaladas em RGB.
    pub const fn header() -> [u8; HEADER_LEN] {
        let [low, high] = (Self::PAYLOAD_LEN as u16).to_le_bytes();
        [REPORT_ID, 0x08, 0x00, 0x00, 0x01, 0x00, low, high]
    }

    /// Mesma cor em todas as posições.
    pub const fn solid(color: Rgb) -> Self {
        Self([color; Self::LEDS])
    }

    pub const fn from_colors(colors: [Rgb; Self::LEDS]) -> Self {
        Self(colors)
    }

    pub const fn colors(&self) -> &[Rgb; Self::LEDS] {
        &self.0
    }

    pub(crate) fn request(&self) -> Report {
        let mut report = [0; REPORT_LEN];
        report[..HEADER_LEN].copy_from_slice(&Self::header());
        let (chunks, _) = report[HEADER_LEN..HEADER_LEN + Self::PAYLOAD_LEN].as_chunks_mut::<3>();
        for (chunk, color) in chunks.iter_mut().zip(&self.0) {
            chunk.copy_from_slice(&[color.r, color.g, color.b]);
        }
        report
    }
}

/// Assinatura de 6 bytes que identifica o modelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signature(pub(crate) [u8; 6]);

impl Signature {
    /// A do F75, conforme `data/devices/f75.toml`.
    pub fn f75() -> Self {
        Model::f75().reply()
    }

    pub const fn as_bytes(&self) -> &[u8; 6] {
        &self.0
    }
}

impl fmt::Display for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02x} {b:02x} {c:02x} {d:02x} {e:02x} {g:02x}")
    }
}

/// Posição do brilho do efeito; a velocidade e a cor ficam no byte seguinte.
fn effect_offset(effect: u8) -> Option<usize> {
    (1..=18)
        .contains(&effect)
        .then(|| 56 + 2 * usize::from(effect))
}

/// Bloco de configuração, com a assinatura `5a a5` já validada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config(pub(crate) [u8; 128]);

impl Config {
    /// Recria um bloco salvo em backup.
    pub fn from_bytes(bytes: [u8; 128]) -> Result<Self, Error> {
        if bytes[126..] != TRAILER {
            return Err(Error::InvalidBlock(WriteCommand::Config));
        }
        Ok(Self(bytes))
    }

    /// Mesma configuração com outro brilho na cor fixa, de 0 a 9.
    pub fn with_fixed_brightness(&self, level: u8) -> Result<Self, Error> {
        if level > 9 {
            return Err(Error::InvalidBrightness(level));
        }
        let mut next = self.clone();
        next.0[58] = level;
        Ok(next)
    }

    /// Mesma configuração com a cor fixa ativa, usando a primeira cor da paleta.
    pub fn with_first_fixed_color(&self) -> Self {
        self.with_palette_color(0)
    }

    /// `index` é a posição da cor na paleta, de 0 a 6.
    pub(crate) fn with_palette_color(&self, index: u8) -> Self {
        let mut next = self.with_fixed_effect();
        next.0[59] = (next.0[59] & 0xf0) | index;
        next
    }

    /// Cor fixa ativa, e não outro efeito, cores por tecla ou LEDs desligados.
    pub fn is_fixed(&self) -> bool {
        !self.is_per_key() && self.effect() == 1
    }

    /// Mesma configuração com a cor fixa ativa.
    pub fn with_fixed_effect(&self) -> Self {
        self.with_effect(1)
    }

    /// Mesma configuração com os LEDs desligados.
    pub fn with_leds_off(&self) -> Self {
        self.with_effect(0)
    }

    /// Mesma configuração com um efeito nativo ativo, mantendo os ajustes dele.
    pub fn with_native_effect(&self, effect: Effect) -> Self {
        self.with_effect(effect.number())
    }

    /// Mesma configuração com outro brilho no efeito, de 0 a 9.
    pub fn with_effect_brightness(&self, effect: Effect, level: u8) -> Result<Self, Error> {
        if level > 9 {
            return Err(Error::InvalidBrightness(level));
        }
        let mut next = self.clone();
        next.0[56 + 2 * usize::from(effect.number())] = level;
        Ok(next)
    }

    /// Mesma configuração com outra velocidade no efeito, de 0 a 4.
    pub fn with_effect_speed(&self, effect: Effect, speed: u8) -> Result<Self, Error> {
        if speed > Effect::MAX_SPEED {
            return Err(Error::InvalidSpeed(speed));
        }
        let mut next = self.clone();
        let byte = &mut next.0[57 + 2 * usize::from(effect.number())];
        *byte = speed << 4 | *byte & 0x0f;
        Ok(next)
    }

    /// Mesma configuração com outra cor da paleta no efeito. O índice 7 é o modo
    /// multicolorido. Falha se o efeito tiver um padrão de cores próprio.
    pub fn with_effect_color(&self, effect: Effect, index: u8) -> Result<Self, Error> {
        if index > MULTICOLOR || !effect.accepts_color() {
            return Err(Error::InvalidEffectColor {
                effect: effect.number(),
                index,
            });
        }
        let mut next = self.clone();
        let byte = &mut next.0[57 + 2 * usize::from(effect.number())];
        *byte = *byte & 0xf0 | index;
        Ok(next)
    }

    fn with_effect(&self, effect: u8) -> Self {
        let mut next = self.clone();
        next.0[9] = 0;
        next.0[10] = effect;
        next
    }

    /// Cores por tecla ativas, em vez de um efeito do firmware.
    pub const fn is_per_key(&self) -> bool {
        self.0[9] != 0
    }

    /// Efeito atual: 0 desligado, 1 cor fixa.
    pub const fn effect(&self) -> u8 {
        self.0[10]
    }

    /// Brilho do efeito, de 0 a 9. `None` se o efeito não tiver ajustes.
    pub fn brightness(&self, effect: u8) -> Option<u8> {
        Some(self.0[effect_offset(effect)?])
    }

    /// Velocidade do efeito, de 0 a 4 nos valores conhecidos.
    pub fn speed(&self, effect: u8) -> Option<u8> {
        Some(self.0[effect_offset(effect)? + 1] >> 4)
    }

    /// Índice da cor do efeito na paleta. O valor 7 é o modo multicolorido.
    pub fn color_index(&self, effect: u8) -> Option<u8> {
        Some(self.0[effect_offset(effect)? + 1] & 0x0f)
    }

    pub const fn as_bytes(&self) -> &[u8; 128] {
        &self.0
    }
}

/// Paleta dos efeitos, com a assinatura `5a a5` já validada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette(pub(crate) [u8; 512]);

impl Palette {
    /// Recria um bloco salvo em backup.
    pub fn from_bytes(bytes: [u8; 512]) -> Result<Self, Error> {
        if bytes[506..508] != TRAILER || bytes[483..489] != Signature::f75().0 {
            return Err(Error::InvalidBlock(WriteCommand::Palette));
        }
        Ok(Self(bytes))
    }

    /// Posição do efeito que já tem a cor, sem contar a primeira, que é reservada
    /// à cor livre.
    pub(crate) fn find_factory(&self, effect: u8, color: Rgb) -> Option<u8> {
        (1..=6).find(|&index| self.color(effect, index) == Some(color))
    }

    /// Cor na posição que o GF75 usa para a cor livre. De fábrica, vermelho.
    pub fn custom_slot(&self) -> Rgb {
        Rgb::new(self.0[21], self.0[22], self.0[23])
    }

    /// Mesma paleta com outra cor na primeira posição da cor fixa.
    pub fn with_first_fixed_color(&self, color: Rgb) -> Self {
        self.with_first_color(1, color)
    }

    /// Mesma paleta com outra cor na primeira posição do efeito. Falha se ele
    /// tiver um padrão de cores próprio.
    pub fn with_first_effect_color(&self, effect: Effect, color: Rgb) -> Result<Self, Error> {
        if !effect.accepts_color() {
            return Err(Error::InvalidEffectColor {
                effect: effect.number(),
                index: 0,
            });
        }
        Ok(self.with_first_color(effect.number(), color))
    }

    fn with_first_color(&self, effect: u8, color: Rgb) -> Self {
        let start = first_color_offset(effect);
        let mut next = self.clone();
        next.0[start..start + 3].copy_from_slice(&[color.r, color.g, color.b]);
        next
    }

    /// Cor do efeito no índice dado. `None` fora da paleta (modo multicolorido).
    pub fn color(&self, effect: u8, index: u8) -> Option<Rgb> {
        effect_offset(effect)?;
        if index > 6 {
            return None;
        }
        let start = first_color_offset(effect) + 3 * usize::from(index);
        Some(Rgb::new(
            self.0[start],
            self.0[start + 1],
            self.0[start + 2],
        ))
    }

    pub const fn as_bytes(&self) -> &[u8; 512] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cabecalhos_iguais_aos_documentados() {
        assert_eq!(
            ReadCommand::Signature.header(),
            [0x06, 0x82, 1, 0, 1, 0, 6, 0]
        );
        assert_eq!(
            ReadCommand::Config.header(),
            [0x06, 0x84, 0, 0, 1, 0, 0x80, 0]
        );
        assert_eq!(
            ReadCommand::Palette.header(),
            [0x06, 0x8a, 0, 0, 1, 0, 0, 2]
        );
    }

    #[test]
    fn pedidos_sao_de_leitura_e_sem_dados() {
        for command in ReadCommand::ALL {
            let request = command.request();
            assert_eq!(request[0], 0x06, "nunca usar outro report");
            assert_ne!(request[1] & 0x80, 0, "comando deve ser de leitura");
            assert!(request[HEADER_LEN..].iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn cabecalhos_de_gravacao_iguais_aos_documentados() {
        assert_eq!(
            WriteCommand::Config.header(),
            [0x06, 0x04, 0, 0, 1, 0, 0x80, 0]
        );
        assert_eq!(
            WriteCommand::Palette.header(),
            [0x06, 0x0a, 0, 0, 1, 0, 0, 2]
        );
    }

    #[test]
    fn quadro_direto_segue_o_formato_documentado() {
        assert_eq!(DirectFrame::header(), [0x06, 0x08, 0, 0, 1, 0, 0x7a, 0x01]);
        let mut colors = [Rgb::new(0, 0, 0); DirectFrame::LEDS];
        colors[0] = Rgb::new(1, 2, 3);
        colors[125] = Rgb::new(4, 5, 6);
        let request = DirectFrame::from_colors(colors).request();
        assert_eq!(request[0], 0x06, "nunca usar outro report");
        assert_eq!(request[8..11], [1, 2, 3], "RGB intercalado");
        assert_eq!(request[8 + 375..8 + 378], [4, 5, 6]);
        assert!(request[8 + 378..].iter().all(|&b| b == 0));

        let solid = DirectFrame::solid(Rgb::new(7, 8, 9)).request();
        assert!(solid[8..8 + 378].chunks(3).all(|rgb| rgb == [7, 8, 9]));
    }

    /// Bytes de `current` que aceitam algum valor diferente do atual.
    fn writable<const N: usize>(
        command: WriteCommand,
        current: [u8; N],
        limits: impl Into<Limits>,
    ) -> Vec<usize> {
        let limits = limits.into();
        (0..N)
            .filter(|&offset| {
                (0..=255).any(|value| {
                    let mut next = current;
                    next[offset] = value;
                    value != current[offset] && command.request(&current, &next, limits).is_ok()
                })
            })
            .collect()
    }

    #[test]
    fn revisao_nao_testada_so_muda_a_cor_fixa() {
        let mut config = [0; 128];
        config[10] = 6;
        assert_eq!(
            writable(WriteCommand::Config, config, EffectAccess::FixedOnly),
            [10, 58, 59]
        );
        assert_eq!(accepted(6, 10, 6, EffectAccess::FixedOnly), [0, 1]);
        assert_eq!(
            writable(WriteCommand::Palette, [0; 512], EffectAccess::FixedOnly),
            [21, 22, 23]
        );
    }

    /// Valores aceitos em um byte, com o efeito `number` ativo.
    fn accepted(number: u8, offset: usize, before: u8, effects: EffectAccess) -> Vec<u8> {
        let mut current = [0; 128];
        current[10] = number;
        current[offset] = before;
        (0..=255)
            .filter(|&value| {
                let mut next = current;
                next[offset] = value;
                value != before
                    && WriteCommand::Config
                        .request(&current, &next, effects)
                        .is_ok()
            })
            .collect()
    }

    #[test]
    fn gravacao_so_muda_bytes_documentados() {
        let mut config = [0; 128];
        config[9] = 1;
        for (effect, expected) in [
            (0, &[9, 10, 58, 59][..]),
            (1, &[9, 10, 58, 59]),
            (6, &[9, 10, 58, 59, 68, 69]),
            (18, &[9, 10, 58, 59, 92, 93]),
            (19, &[9, 10, 58, 59]),
            (21, &[9, 10, 58, 59]),
        ] {
            config[10] = effect;
            let offsets = writable(WriteCommand::Config, config, EffectAccess::Validated);
            assert_eq!(offsets, expected, "efeito {effect}");
        }
        let first_colors = |effects: &[u8]| -> Vec<usize> {
            effects
                .iter()
                .flat_map(|&effect| (0..3).map(move |i| 21 * usize::from(effect) + i))
                .collect()
        };
        let free: Vec<u8> = Effect::all()
            .filter(|effect| effect.accepts_free_color())
            .map(Effect::number)
            .collect();
        assert_eq!(
            writable(
                WriteCommand::Palette,
                [0; 512],
                Limits {
                    effects: EffectAccess::Validated,
                    returning: Some([0, 6]),
                }
            ),
            first_colors(&[vec![1], free].concat())
        );
        assert_eq!(
            writable(WriteCommand::Palette, [0; 512], EffectAccess::All),
            first_colors(&[1, 2, 4, 5, 6, 7, 8, 10, 11, 12, 13])
        );
    }

    #[test]
    fn gravacao_so_aceita_valores_documentados() {
        use EffectAccess::{All, Validated};
        assert_eq!(accepted(1, 9, 1, All), [0], "cores por tecla");
        assert_eq!(accepted(1, 9, 0, All), [0; 0], "cores por tecla");
        assert_eq!(accepted(0, 10, 0, All), (1..=18).collect::<Vec<_>>());
        let validated: Vec<u8> = Effect::all()
            .filter(|effect| effect.is_validated())
            .map(Effect::number)
            .collect();
        assert_eq!(accepted(0, 10, 0, Validated), [vec![1], validated].concat());
        assert_eq!(accepted(6, 68, 9, All), (0..=8).collect::<Vec<_>>());
    }

    #[test]
    fn gravacao_preserva_as_cores_dos_efeitos_com_padrao_proprio() {
        for effect in Effect::all() {
            let offset = 57 + 2 * usize::from(effect.number());
            let values = accepted(effect.number(), offset, 0x37, EffectAccess::All);
            assert!(values.iter().all(|value| value >> 4 <= 4));
            if effect.accepts_color() {
                assert_eq!(values.len(), 5 * 8 - 1);
            } else {
                assert_eq!(values, [0x07, 0x17, 0x27, 0x47], "{effect:?}");
            }
        }
        let fixed_pattern: Vec<u8> = Effect::all()
            .filter(|effect| !effect.accepts_color())
            .map(Effect::number)
            .collect();
        assert_eq!(fixed_pattern, [3, 15, 16, 17]);
    }

    #[test]
    fn ajustes_do_efeito_mudam_so_o_proprio_byte() {
        let mut bytes = [0; 128];
        bytes[126..].copy_from_slice(&TRAILER);
        bytes[68..70].copy_from_slice(&[9, 0x32]);
        let config = Config::from_bytes(bytes).unwrap();
        let wheel = Effect::new(6).unwrap();
        let changed = |next: Config| -> Vec<(usize, u8)> {
            (0..128)
                .filter(|&i| next.0[i] != bytes[i])
                .map(|i| (i, next.0[i]))
                .collect()
        };
        assert_eq!(changed(config.with_native_effect(wheel)), [(10, 6)]);
        let brightness = config.with_effect_brightness(wheel, 3).unwrap();
        assert_eq!(changed(brightness), [(68, 3)]);
        let speed = config.with_effect_speed(wheel, 4).unwrap();
        assert_eq!(changed(speed), [(69, 0x42)]);
        let color = config.with_effect_color(wheel, 7).unwrap();
        assert_eq!(changed(color), [(69, 0x37)]);

        assert!(config.with_effect_brightness(wheel, 10).is_err());
        assert!(config.with_effect_speed(wheel, 5).is_err());
        assert!(config.with_effect_color(wheel, 8).is_err());
        let rainbow = Effect::new(3).unwrap();
        assert!(config.with_effect_color(rainbow, 0).is_err());

        let palette = Palette([0; 512]);
        let color = Rgb::new(1, 2, 3);
        assert!(palette.with_first_effect_color(rainbow, color).is_err());
        let next = palette.with_first_effect_color(wheel, color).unwrap();
        assert_eq!(next.0[126..129], [1, 2, 3]);
        assert_eq!(next.color(6, 0), Some(color));
        assert_eq!(next.0.iter().filter(|&&byte| byte != 0).count(), 3);
        for number in [0, 1, 19, 20, 21, 255] {
            assert_eq!(Effect::new(number), None);
        }
    }

    #[test]
    fn gravacao_recusa_tamanho_de_outro_bloco() {
        assert_eq!(
            WriteCommand::Palette.request(&[0; 128], &[0; 128], EffectAccess::All),
            Err(Error::InvalidBlock(WriteCommand::Palette))
        );
    }

    #[test]
    fn backup_sem_assinatura_e_recusado() {
        assert!(Config::from_bytes([0; 128]).is_err());
        let mut palette = [0; 512];
        palette[506..508].copy_from_slice(&TRAILER);
        assert!(Palette::from_bytes(palette).is_err(), "falta o modelo");
        palette[483..489].copy_from_slice(&Signature::f75().0);
        assert!(Palette::from_bytes(palette).is_ok());
    }

    #[test]
    fn rejeita_resposta_curta() {
        let reply = ReadCommand::Config.request();
        assert_eq!(
            ReadCommand::Config.parse::<128>(&reply[..9]),
            Err(Error::ShortReply {
                command: ReadCommand::Config,
                received: 9,
                expected: 136,
            })
        );
    }

    #[test]
    fn rejeita_cabecalho_de_outro_comando() {
        let reply = ReadCommand::Palette.request();
        assert!(matches!(
            ReadCommand::Config.parse::<128>(&reply),
            Err(Error::HeaderMismatch { .. })
        ));
    }

    #[test]
    fn rejeita_bloco_zerado() {
        for command in [ReadCommand::Config, ReadCommand::Palette] {
            assert_eq!(
                command.parse::<128>(&command.request()),
                Err(Error::MissingTrailer {
                    command,
                    received: [0, 0],
                })
            );
        }
    }
}
