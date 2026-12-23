// SPDX-License-Identifier: GPL-3.0-or-later

//! Estados trocados no próprio teclado, lidos da configuração (issue #55).
//!
//! O GF75 só os mostra: gravar esses bytes não foi testado, e o núcleo recusa.

use crate::Config;

/// Um campo é `None` se o teclado informar um valor desconhecido ou se a revisão
/// dele não tiver sido testada.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct States {
    pub system: Option<System>,
    /// Se a tecla Win está travada.
    pub win_locked: Option<bool>,
    pub knob: Option<KnobMode>,
}

/// Sistema escolhido com `Fn + W`, `Fn + Q` ou `Fn + E`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Windows,
    Android,
    Mac,
}

/// O que o knob faz ao ser girado. Segurá-lo por 3 a 5 s troca o modo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnobMode {
    /// Muda o volume.
    Office,
    /// Muda o brilho das teclas.
    Game,
}

impl States {
    pub(crate) fn read(config: &Config) -> Self {
        let bytes = config.as_bytes();
        Self {
            system: match bytes[27] {
                0 => Some(System::Windows),
                1 => Some(System::Android),
                2 => Some(System::Mac),
                _ => None,
            },
            win_locked: match bytes[15] {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            knob: match bytes[26] {
                0 => Some(KnobMode::Office),
                1 => Some(KnobMode::Game),
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(fields: &[(usize, u8)]) -> States {
        let mut bytes = [0; 128];
        bytes[126..].copy_from_slice(&[0x5a, 0xa5]);
        for &(offset, value) in fields {
            bytes[offset] = value;
        }
        States::read(&Config::from_bytes(bytes).unwrap())
    }

    #[test]
    fn cada_estado_vem_do_byte_documentado() {
        let usual = States {
            system: Some(System::Windows),
            win_locked: Some(false),
            knob: Some(KnobMode::Office),
        };
        assert_eq!(read(&[]), usual);
        for (offset, value, expected) in [
            (
                27,
                1,
                States {
                    system: Some(System::Android),
                    ..usual
                },
            ),
            (
                27,
                2,
                States {
                    system: Some(System::Mac),
                    ..usual
                },
            ),
            (
                15,
                1,
                States {
                    win_locked: Some(true),
                    ..usual
                },
            ),
            (
                26,
                1,
                States {
                    knob: Some(KnobMode::Game),
                    ..usual
                },
            ),
            // Sem relação com os estados neste teclado.
            (0, 1, usual),
            (18, 2, usual),
        ] {
            assert_eq!(read(&[(offset, value)]), expected, "byte {offset}");
        }
    }

    #[test]
    fn valor_desconhecido_nao_vira_estado() {
        assert_eq!(read(&[(15, 2), (26, 2), (27, 3)]), States::default());
    }
}
