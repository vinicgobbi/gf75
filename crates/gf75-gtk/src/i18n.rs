// SPDX-License-Identifier: GPL-3.0-or-later

//! Textos em inglês e português, conforme o idioma do sistema.

use std::sync::OnceLock;

use gf75_core::{Error, Mismatch};
use gtk::glib;

/// Escolhe o texto do idioma em uso: português, ou inglês em todos os outros.
pub fn tr(english: &'static str, portuguese: &'static str) -> &'static str {
    if is_portuguese() { portuguese } else { english }
}

pub fn is_portuguese() -> bool {
    static PORTUGUESE: OnceLock<bool> = OnceLock::new();
    *PORTUGUESE.get_or_init(|| prefers_portuguese(&glib::language_names()))
}

/// `names` vem na ordem de preferência do usuário. Vale o primeiro idioma que o
/// app oferece.
fn prefers_portuguese(names: &[impl AsRef<str>]) -> bool {
    names
        .iter()
        .map(|name| name.as_ref().split(['_', '.', '@']).next().unwrap_or(""))
        .find(|language| ["pt", "en"].contains(language))
        == Some("pt")
}

/// O que aconteceu ao ler o teclado e o que fazer, sem termos internos.
pub fn read_failure(error: &Error) -> &'static str {
    match error {
        Error::Ambiguous(_) => tr(
            "More than one keyboard found. Leave only one connected.",
            "Mais de um teclado encontrado. Deixe só um conectado.",
        ),
        _ => tr(
            "Could not read the keyboard. Reconnect the cable and try again.",
            "Não foi possível ler o teclado. Reconecte o cabo e tente de novo.",
        ),
    }
}

/// O que aconteceu ao aplicar os ajustes e o que fazer. O aviso tem uma linha só:
/// em 360 px cabem uns 38 caracteres.
pub fn apply_failure(error: &Error) -> &'static str {
    match error {
        Error::Ambiguous(_) => tr(
            "Several keyboards. Leave only one.",
            "Há mais de um teclado. Deixe só um.",
        ),
        Error::DirectModeActive => tr(
            "Not applied. Stop the audio reaction.",
            "Não aplicado. Pare a reação ao áudio.",
        ),
        Error::UntestedRevision(_) => tr(
            "Effect not available. Use Static.",
            "Efeito indisponível. Use o Estático.",
        ),
        _ => tr(
            "Not applied. Reconnect the cable.",
            "Não aplicado. Reconecte o cabo.",
        ),
    }
}

/// Detalhe técnico do erro, para o relato. Aparece só nos Detalhes do teclado. As
/// mensagens do núcleo são em português.
pub fn describe(error: &Error) -> String {
    if is_portuguese() {
        error.to_string()
    } else {
        describe_in_english(error)
    }
}

fn describe_in_english(error: &Error) -> String {
    match error {
        Error::NotFound => "no F75 found on the USB cable".into(),
        Error::Ambiguous(count) => {
            format!("{count} compatible keyboards found; connect only one")
        }
        Error::PermissionDenied(node) => {
            format!("no permission to access {node}; install the GF75 udev rule")
        }
        Error::Unrecognized(mismatch) => format!(
            "the keyboard is not a supported F75: {}",
            mismatch_in_english(mismatch)
        ),
        Error::ShortReply { .. }
        | Error::HeaderMismatch { .. }
        | Error::MissingTrailer { .. }
        | Error::UnstableRead(_) => format!("unexpected reply from the keyboard: {error:?}"),
        Error::InvalidBlock(_) | Error::ProtectedByte { .. } => {
            format!("unsafe change refused, nothing was sent: {error:?}")
        }
        Error::VerifyFailed(_) => format!("the keyboard did not keep the change: {error:?}"),
        Error::InvalidBrightness(level) => format!("brightness {level} is not between 0 and 9"),
        Error::InvalidSpeed(speed) => format!("speed {speed} is not between 0 and 4"),
        Error::InvalidEffectColor { effect, index } => {
            format!("effect {effect} does not accept color index {index}")
        }
        Error::InvalidColor(text) => format!("invalid color: {text}; use #RRGGBB"),
        Error::UntestedRevision(revision) => format!(
            "not tested on this keyboard’s USB revision ({}); nothing was sent",
            revision.usb.as_deref().unwrap_or("unknown")
        ),
        Error::DirectModeActive => {
            "the keyboard is still in direct mode; nothing was written".into()
        }
        Error::InvalidFrameRate(rate) => {
            format!("{rate} frames per second is not between 1 and 20")
        }
        Error::Hid(message) => format!("HID communication failed: {message}"),
    }
}

/// O que o teclado tem de diferente do F75.
pub fn describe_mismatch(mismatch: &Mismatch) -> String {
    if is_portuguese() {
        mismatch.to_string()
    } else {
        mismatch_in_english(mismatch)
    }
}

fn mismatch_in_english(mismatch: &Mismatch) -> String {
    match mismatch {
        Mismatch::Manufacturer(name) => format!(
            "unexpected USB manufacturer: {}",
            name.as_deref().unwrap_or("none")
        ),
        Mismatch::Product(name) => format!(
            "unexpected USB product: {}",
            name.as_deref().unwrap_or("none")
        ),
        Mismatch::Descriptor => "unexpected HID descriptor".into(),
        Mismatch::Reply(signature) => format!("unknown model signature: {signature}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segue_a_ordem_de_preferencia() {
        for (names, portuguese) in [
            (&["pt_BR.UTF-8", "pt_BR", "pt", "C"][..], true),
            (&["pt_PT", "pt", "C"], true),
            (&["en_US.UTF-8", "en_US", "en", "C"], false),
            (&["fr_FR", "fr", "pt_BR", "pt", "C"], true),
            (&["fr", "en", "pt", "C"], false),
            (&["de_DE", "de", "C"], false),
            (&["C"], false),
            (&[], false),
        ] {
            assert_eq!(prefers_portuguese(names), portuguese, "{names:?}");
        }
    }

    /// Os avisos não mostram bytes, comandos nem a estrutura do erro.
    #[test]
    fn avisos_nao_mostram_detalhes_internos() {
        for error in [
            Error::Ambiguous(2),
            Error::DirectModeActive,
            Error::UntestedRevision(Default::default()),
            Error::PermissionDenied("/dev/hidraw1".into()),
            Error::Hid("hid_error".into()),
        ] {
            assert!(apply_failure(&error).chars().count() <= 38);
            for text in [read_failure(&error), apply_failure(&error)] {
                assert_eq!(text.matches('.').count(), 2, "o que houve e o que fazer");
                assert!(!text.contains(&describe(&error)));
                for term in ["HID", "hid", "udev", "/dev", "byte", "{", "["] {
                    assert!(!text.contains(term), "{text}");
                }
            }
        }
    }

    /// As regras de pontuação do guia da interface, nos textos dos templates.
    #[test]
    fn textos_seguem_o_guia() {
        let texts = include_str!("../../../po/pt_BR.po")
            .lines()
            .filter_map(|line| {
                line.strip_prefix("msgid ")
                    .or_else(|| line.strip_prefix("msgstr "))
            })
            .map(|text| text.trim_matches('"'))
            .filter(|text| !text.is_empty());
        for text in texts {
            assert!(!text.contains('\''), "apóstrofo reto: {text}");
            assert!(!text.contains("GNOME"), "ambiente gráfico: {text}");
            let sentences = text.contains(". ");
            assert_eq!(text.ends_with('.'), sentences, "ponto final: {text}");
        }
    }

    #[test]
    fn descreve_erros_em_ingles() {
        assert_eq!(
            describe_in_english(&Error::Ambiguous(2)),
            "2 compatible keyboards found; connect only one"
        );
        assert_eq!(
            describe_in_english(&Error::Unrecognized(Mismatch::Product(Some("X".into())))),
            "the keyboard is not a supported F75: unexpected USB product: X"
        );
    }
}
