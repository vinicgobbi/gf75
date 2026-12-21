// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

use crate::protocol::{ReadCommand, Signature};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Nenhum teclado compatível no cabo USB.
    NotFound,
    /// Mais de um teclado compatível; não há como saber qual usar.
    Ambiguous(usize),
    /// O descritor HID não tem o canal de iluminação esperado.
    UnexpectedDescriptor,
    /// A assinatura não é a do F75.
    UnknownModel(Signature),
    ShortReply {
        command: ReadCommand,
        received: usize,
        expected: usize,
    },
    HeaderMismatch {
        command: ReadCommand,
        received: [u8; 8],
    },
    MissingTrailer {
        command: ReadCommand,
        received: [u8; 2],
    },
    /// Duas leituras seguidas do mesmo bloco retornaram dados diferentes.
    UnstableRead(ReadCommand),
    Hid(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "nenhum F75 encontrado no cabo USB"),
            Self::Ambiguous(n) => write!(f, "{n} teclados compatíveis encontrados; conecte só um"),
            Self::UnexpectedDescriptor => {
                write!(f, "o descritor HID não corresponde ao esperado para o F75")
            }
            Self::UnknownModel(signature) => {
                write!(f, "assinatura de modelo desconhecida: {signature}")
            }
            Self::ShortReply {
                command,
                received,
                expected,
            } => write!(
                f,
                "resposta curta para {command}: {received} de {expected} bytes"
            ),
            Self::HeaderMismatch { command, received } => {
                write!(f, "cabeçalho inesperado para {command}: {received:02x?}")
            }
            Self::MissingTrailer { command, received } => {
                write!(f, "assinatura 5a a5 ausente em {command}: {received:02x?}")
            }
            Self::UnstableRead(command) => {
                write!(f, "duas leituras de {command} retornaram dados diferentes")
            }
            Self::Hid(message) => write!(f, "falha de comunicação HID: {message}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<hidapi::HidError> for Error {
    fn from(error: hidapi::HidError) -> Self {
        Self::Hid(error.to_string())
    }
}
