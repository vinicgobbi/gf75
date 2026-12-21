// SPDX-License-Identifier: GPL-3.0-or-later

//! Formato das mensagens, conforme `docs/protocolo.md`.

use std::fmt;

use crate::{Error, Rgb};

pub(crate) const REPORT_LEN: usize = 520;
const REPORT_ID: u8 = 0x06;
const HEADER_LEN: usize = 8;
const TRAILER: [u8; 2] = [0x5a, 0xa5];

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

    /// Únicos bytes que uma gravação pode mudar.
    const fn is_writable(self, offset: usize) -> bool {
        match self {
            Self::Config => matches!(offset, 9 | 10 | 58 | 59),
            Self::Palette => matches!(offset, 21..=23),
        }
    }

    /// Monta a gravação, recusando mudanças fora dos bytes permitidos.
    pub(crate) fn request<const N: usize>(
        self,
        current: &[u8; N],
        next: &[u8; N],
    ) -> Result<Report, Error> {
        if N != self.read_back().payload_len() {
            return Err(Error::InvalidBlock(self));
        }
        if let Some(offset) = (0..N).find(|&i| current[i] != next[i] && !self.is_writable(i)) {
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

/// Assinatura de 6 bytes que identifica o modelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signature(pub(crate) [u8; 6]);

impl Signature {
    pub const F75: Self = Self([0x03, 0x00, 0x00, 0x00, 0x00, 0xcd]);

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
        self.with_palette_color(FixedColor::First)
    }

    pub(crate) fn with_palette_color(&self, color: FixedColor) -> Self {
        let mut next = self.with_fixed_effect();
        next.0[59] = (next.0[59] & 0xf0) | color.index();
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

    /// Índice da cor do efeito na paleta. O valor 7 é o modo multicolorido.
    pub fn color_index(&self, effect: u8) -> Option<u8> {
        Some(self.0[effect_offset(effect)? + 1] & 0x0f)
    }

    pub const fn as_bytes(&self) -> &[u8; 128] {
        &self.0
    }
}

/// Posição da cor fixa na paleta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FixedColor {
    /// Usada pelo gf75 para a cor livre. É a única que ele altera.
    First,
    /// Uma das outras seis, de 1 a 6.
    Factory(u8),
}

impl FixedColor {
    const fn index(self) -> u8 {
        match self {
            Self::First => 0,
            Self::Factory(index) => index,
        }
    }
}

/// Paleta dos efeitos, com a assinatura `5a a5` já validada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette(pub(crate) [u8; 512]);

impl Palette {
    /// Recria um bloco salvo em backup.
    pub fn from_bytes(bytes: [u8; 512]) -> Result<Self, Error> {
        if bytes[506..508] != TRAILER || bytes[483..489] != Signature::F75.0 {
            return Err(Error::InvalidBlock(WriteCommand::Palette));
        }
        Ok(Self(bytes))
    }

    /// Posição que já tem a cor, sem contar a primeira, que é reservada à cor livre.
    pub(crate) fn find_factory(&self, color: Rgb) -> Option<FixedColor> {
        (1..=6)
            .find(|&index| self.color(1, index) == Some(color))
            .map(FixedColor::Factory)
    }

    /// Cor na posição que o gf75 usa para a cor livre. De fábrica, vermelho.
    pub fn custom_slot(&self) -> Rgb {
        Rgb::new(self.0[21], self.0[22], self.0[23])
    }

    /// Mesma paleta com outra cor na primeira posição da cor fixa.
    pub fn with_first_fixed_color(&self, color: Rgb) -> Self {
        let mut next = self.clone();
        next.0[21..24].copy_from_slice(&[color.r, color.g, color.b]);
        next
    }

    /// Cor do efeito no índice dado. `None` fora da paleta (modo multicolorido).
    pub fn color(&self, effect: u8, index: u8) -> Option<Rgb> {
        effect_offset(effect)?;
        if index > 6 {
            return None;
        }
        let start = 21 * usize::from(effect) + 3 * usize::from(index);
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
    fn gravacao_so_muda_bytes_documentados() {
        fn writable<const N: usize>(command: WriteCommand) -> Vec<usize> {
            let current = [0u8; N];
            (0..N)
                .filter(|&offset| {
                    let mut next = current;
                    next[offset] = 1;
                    command.request(&current, &next).is_ok()
                })
                .collect()
        }
        assert_eq!(writable::<128>(WriteCommand::Config), [9, 10, 58, 59]);
        assert_eq!(writable::<512>(WriteCommand::Palette), [21, 22, 23]);
    }

    #[test]
    fn gravacao_recusa_tamanho_de_outro_bloco() {
        assert_eq!(
            WriteCommand::Palette.request(&[0; 128], &[0; 128]),
            Err(Error::InvalidBlock(WriteCommand::Palette))
        );
    }

    #[test]
    fn backup_sem_assinatura_e_recusado() {
        assert!(Config::from_bytes([0; 128]).is_err());
        let mut palette = [0; 512];
        palette[506..508].copy_from_slice(&TRAILER);
        assert!(Palette::from_bytes(palette).is_err(), "falta o modelo");
        palette[483..489].copy_from_slice(&Signature::F75.0);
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
