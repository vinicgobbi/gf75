// SPDX-License-Identifier: GPL-3.0-or-later

//! Textos da interface, em inglês no código e traduzidos pelo gettext com os
//! arquivos de `po/`. O `po/update.py` encontra os textos de [`tr`], [`tr_with`] e
//! [`mark`], que por isso precisam ser literais.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use gettextrs::LocaleCategory;
use gf75_core::{Error, Mismatch};
use gtk::glib;

const DOMAIN: &str = "gf75";

/// Escolhe o idioma do sistema. Precisa vir antes de qualquer texto e de qualquer
/// thread: `setlocale` não pode rodar ao mesmo tempo que outra leitura do ambiente.
pub fn init() {
    // Sem o locale instalado, o app funciona em inglês.
    let _ = gettextrs::setlocale(LocaleCategory::LcAll, "");
    let ready = gettextrs::bindtextdomain(DOMAIN, translations())
        .and_then(|_| gettextrs::bind_textdomain_codeset(DOMAIN, "UTF-8"))
        .and_then(|_| gettextrs::textdomain(DOMAIN));
    if let Err(error) = ready {
        glib::g_warning!("gf75", "Traduções indisponíveis: {error}");
    }
}

/// Ao lado do programa instalado, em qualquer prefixo, ou as geradas na compilação.
fn translations() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|program| Some(program.parent()?.parent()?.join("share/locale")))
        .filter(|folder| folder.is_dir())
        .unwrap_or_else(|| Path::new(env!("OUT_DIR")).join("locale"))
}

/// Traduz um texto. O resultado vale até o fim do programa: cada texto é guardado
/// uma vez só.
pub fn tr(text: &'static str) -> &'static str {
    static KNOWN: Mutex<BTreeMap<&str, &str>> = Mutex::new(BTreeMap::new());
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    known.entry(text).or_insert_with(|| {
        let translated = gettextrs::gettext(text);
        if translated == text {
            text
        } else {
            translated.leak()
        }
    })
}

/// Traduz um texto com marcadores, como `{version}`, e põe os valores neles.
pub fn tr_with(text: &'static str, values: &[(&str, &str)]) -> String {
    fill(tr(text), values)
}

/// Marca para tradução um texto de uma constante, traduzido depois com [`tr`].
pub const fn mark(text: &'static str) -> &'static str {
    text
}

/// Um valor com chaves não é interpretado, e um marcador desconhecido fica como está.
fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let mut parts = text.split('{');
    let mut filled = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let found = part.split_once('}').and_then(|(name, rest)| {
            let (_, value) = values.iter().find(|(known, _)| *known == name)?;
            Some((value, rest))
        });
        match found {
            Some((value, rest)) => {
                filled.push_str(value);
                filled.push_str(rest);
            }
            None => {
                filled.push('{');
                filled.push_str(part);
            }
        }
    }
    filled
}

/// O que aconteceu ao ler o teclado e o que fazer, sem termos internos.
pub fn read_failure(error: &Error) -> &'static str {
    match error {
        Error::Ambiguous(_) => tr("More than one keyboard found. Leave only one connected."),
        _ => tr("Could not read the keyboard. Reconnect the cable and try again."),
    }
}

/// O que aconteceu ao aplicar os ajustes e o que fazer. O aviso tem uma linha só:
/// em 360 px cabem uns 38 caracteres.
pub fn apply_failure(error: &Error) -> &'static str {
    match error {
        Error::Ambiguous(_) => tr("Several keyboards. Leave only one."),
        Error::DirectModeActive => tr("Not applied. Stop the audio reaction."),
        Error::UntestedRevision(_) => tr("Effect not available. Use Static."),
        _ => tr("Not applied. Reconnect the cable."),
    }
}

/// Detalhe técnico do erro, para o relato. Aparece só nos Detalhes do teclado.
pub fn describe(error: &Error) -> String {
    match error {
        Error::NotFound => tr("no F75 found on the USB cable").into(),
        Error::Ambiguous(count) => tr_with(
            "{count} compatible keyboards found; connect only one",
            &[("count", &count.to_string())],
        ),
        Error::PermissionDenied(node) => tr_with(
            "no permission to access {node}; install the GF75 udev rule",
            &[("node", &node.to_string())],
        ),
        Error::NodeMissing(node) => tr_with(
            "the keyboard is connected, but {node} does not exist; allow the app to access devices",
            &[("node", &node.to_string())],
        ),
        Error::Unrecognized(mismatch) => tr_with(
            "the keyboard is not a supported F75: {reason}",
            &[("reason", &describe_mismatch(mismatch))],
        ),
        Error::ShortReply { .. }
        | Error::HeaderMismatch { .. }
        | Error::MissingTrailer { .. }
        | Error::UnstableRead(_) => tr_with(
            "unexpected reply from the keyboard: {detail}",
            &[("detail", &format!("{error:?}"))],
        ),
        Error::InvalidBlock(_) | Error::ProtectedByte { .. } => tr_with(
            "unsafe change refused, nothing was sent: {detail}",
            &[("detail", &format!("{error:?}"))],
        ),
        Error::VerifyFailed(_) => tr_with(
            "the keyboard did not keep the change: {detail}",
            &[("detail", &format!("{error:?}"))],
        ),
        Error::InvalidBrightness(level) => tr_with(
            "brightness {level} is not between 0 and 9",
            &[("level", &level.to_string())],
        ),
        Error::InvalidSpeed(speed) => tr_with(
            "speed {speed} is not between 0 and 4",
            &[("speed", &speed.to_string())],
        ),
        Error::InvalidEffectColor { effect, index } => tr_with(
            "effect {effect} does not accept color index {index}",
            &[
                ("effect", &effect.to_string()),
                ("index", &index.to_string()),
            ],
        ),
        Error::InvalidColor(text) => tr_with(
            "invalid color: {text}; use #RRGGBB",
            &[("text", &text.to_string())],
        ),
        Error::UntestedRevision(revision) => tr_with(
            "not tested on this keyboard’s USB revision ({revision}); nothing was sent",
            &[("revision", revision.usb.as_deref().unwrap_or(tr("unknown")))],
        ),
        Error::DirectModeActive => {
            tr("the keyboard is still in direct mode; nothing was written").into()
        }
        Error::InvalidFrameRate(rate) => tr_with(
            "{rate} frames per second is not between 1 and 20",
            &[("rate", &rate.to_string())],
        ),
        Error::Hid(message) => {
            tr_with("HID communication failed: {detail}", &[("detail", message)])
        }
    }
}

/// O que o teclado tem de diferente do F75.
pub fn describe_mismatch(mismatch: &Mismatch) -> String {
    let name = |name: &Option<String>| name.clone().unwrap_or_else(|| tr("not reported").into());
    match mismatch {
        Mismatch::Manufacturer(found) => tr_with(
            "unexpected USB manufacturer: {name}",
            &[("name", &name(found))],
        ),
        Mismatch::Product(found) => {
            tr_with("unexpected USB product: {name}", &[("name", &name(found))])
        }
        Mismatch::Descriptor => tr("unexpected HID descriptor").into(),
        Mismatch::Reply(signature) => tr_with(
            "unknown model signature: {signature}",
            &[("signature", &signature.to_string())],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preenche_os_marcadores_pelo_nome() {
        let values = [("a", "{b}"), ("b", "2")];
        assert_eq!(fill("{b} de {a}: {c} {", &values), "2 de {b}: {c} {");
        assert_eq!(fill("sem marcador", &values), "sem marcador");
    }

    /// Os avisos não mostram bytes, comandos nem a estrutura do erro.
    #[test]
    fn avisos_nao_mostram_detalhes_internos() {
        for error in [
            Error::Ambiguous(2),
            Error::DirectModeActive,
            Error::UntestedRevision(Default::default()),
            Error::PermissionDenied("/dev/hidraw1".into()),
            Error::NodeMissing("/dev/hidraw1".into()),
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

    /// Pares de texto e tradução do `.po`, sem os que só vêm dos metadados.
    fn messages() -> Vec<(String, String)> {
        let mut messages = Vec::new();
        for entry in include_str!("../../../po/pt_BR.po").split("\n\n").skip(1) {
            if !entry.contains("#: crates/") {
                continue;
            }
            let (source, translation) = entry.split_once("msgstr ").expect("tradução");
            let (_, source) = source.split_once("msgid ").expect("texto");
            let join = |text: &str| -> String {
                text.lines()
                    .map(|line| line.trim().trim_matches('"'))
                    .collect()
            };
            messages.push((join(source), join(translation)));
        }
        messages
    }

    /// As regras de pontuação do guia da interface.
    #[test]
    fn textos_seguem_o_guia() {
        let messages = messages();
        assert!(messages.len() > 150);
        for text in messages.iter().flat_map(|(source, text)| [source, text]) {
            assert!(!text.contains('\''), "apóstrofo reto: {text}");
            assert!(!text.contains("GNOME"), "ambiente gráfico: {text}");
            let sentences = text.replace("\\n", " ").contains(". ");
            assert_eq!(text.ends_with('.'), sentences, "ponto final: {text}");
        }
    }

    #[test]
    fn traducoes_mantem_marcadores_e_teclas_de_acesso() {
        let markers = |text: &str| {
            let mut found: Vec<String> = text
                .split('{')
                .skip(1)
                .filter_map(|part| Some(part.split_once('}')?.0.to_owned()))
                .collect();
            found.sort();
            found
        };
        for (source, text) in messages() {
            assert_eq!(markers(&source), markers(&text), "{source}");
            assert_eq!(source.contains('_'), text.contains('_'), "{source}");
        }
    }

    #[test]
    fn descreve_erros() {
        assert_eq!(
            describe(&Error::Ambiguous(2)),
            "2 compatible keyboards found; connect only one"
        );
        assert_eq!(
            describe(&Error::Unrecognized(Mismatch::Product(Some("X".into())))),
            "the keyboard is not a supported F75: unexpected USB product: X"
        );
    }
}
