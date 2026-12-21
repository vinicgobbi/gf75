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

/// Paleta dos efeitos, com a assinatura `5a a5` já validada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette(pub(crate) [u8; 512]);

impl Palette {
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
