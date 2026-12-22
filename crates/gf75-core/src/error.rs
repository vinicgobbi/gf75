// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

use crate::protocol::{ReadCommand, Signature, WriteCommand};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Nenhum teclado compatível no cabo USB.
    NotFound,
    /// Mais de um teclado compatível; não há como saber qual usar.
    Ambiguous(usize),
    /// O usuário não tem acesso ao dispositivo; falta a regra udev.
    PermissionDenied(String),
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
    /// Bloco sem a assinatura esperada; não pode ser usado em gravações.
    InvalidBlock(WriteCommand),
    /// A gravação mudaria um byte fora dos documentados ou usaria um valor não
    /// permitido. Nada foi enviado.
    ProtectedByte {
        command: WriteCommand,
        offset: usize,
    },
    /// O teclado não ficou com o conteúdo gravado.
    VerifyFailed(WriteCommand),
    InvalidBrightness(u8),
    InvalidSpeed(u8),
    /// Índice de cor inexistente ou efeito com padrão de cores próprio.
    InvalidEffectColor {
        effect: u8,
        index: u8,
    },
    InvalidColor(String),
    /// O modo direto ainda pode estar segurando os LEDs; nada foi gravado.
    DirectModeActive,
    /// Taxa do modo direto fora de 1 a 20 quadros por segundo.
    InvalidFrameRate(u8),
    Hid(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "nenhum F75 encontrado no cabo USB"),
            Self::Ambiguous(n) => write!(f, "{n} teclados compatíveis encontrados; conecte só um"),
            Self::PermissionDenied(node) => write!(
                f,
                "sem permissão para acessar {node}; instale a regra udev do GF75"
            ),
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
            Self::InvalidBlock(command) => write!(f, "bloco inválido para {command}"),
            Self::ProtectedByte { command, offset } => write!(
                f,
                "{command} faria uma mudança não permitida no byte {offset}; nada foi enviado"
            ),
            Self::VerifyFailed(command) => {
                write!(f, "o conteúdo lido após {command} difere do enviado")
            }
            Self::InvalidBrightness(level) => write!(f, "brilho {level} fora de 0 a 9"),
            Self::InvalidSpeed(speed) => write!(f, "velocidade {speed} fora de 0 a 4"),
            Self::InvalidEffectColor { effect, index } => {
                write!(f, "o efeito {effect} não aceita a cor de índice {index}")
            }
            Self::InvalidColor(text) => write!(f, "cor inválida: {text}; use #RRGGBB"),
            Self::DirectModeActive => {
                write!(f, "o teclado ainda está no modo direto; nada foi gravado")
            }
            Self::InvalidFrameRate(rate) => {
                write!(f, "taxa de {rate} quadros por segundo fora de 1 a 20")
            }
            Self::Hid(message) => write!(f, "falha de comunicação HID: {message}"),
        }
    }
}

impl std::error::Error for Error {}

impl Error {
    /// Resposta malformada, que pode ser passageira quando o teclado está ocupado.
    pub(crate) const fn is_malformed_reply(&self) -> bool {
        matches!(
            self,
            Self::ShortReply { .. } | Self::HeaderMismatch { .. } | Self::MissingTrailer { .. }
        )
    }
}

impl From<hidapi::HidError> for Error {
    fn from(error: hidapi::HidError) -> Self {
        Self::Hid(error.to_string())
    }
}
