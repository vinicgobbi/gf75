// SPDX-License-Identifier: GPL-3.0-or-later

//! Disponibilidade da cor de destaque do sistema.
//!
//! Só o XDG Desktop Portal é consultado, e só a resposta dele vale, nunca o nome
//! do ambiente gráfico. As situações possíveis estão em `docs/accent-color.md`.

use std::fmt;
use std::time::Duration;

use zbus::{Connection, DBusError, OwnedVariant, Variant};

use crate::Rgb;

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.Settings";
const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "accent-color";
/// A primeira consulta pode iniciar o portal e os backends dele.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// Se o ambiente fornece a cor de destaque e, sem ela, o motivo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Accent {
    /// Ainda sem resposta do portal.
    #[default]
    Checking,
    /// O portal não existe ou não respondeu.
    NoPortal,
    /// O portal existe, mas o ambiente não implementa a cor de destaque.
    Unsupported,
    /// O ambiente tem a cor de destaque, mas nenhuma foi definida.
    Unset,
    Available(Rgb),
}

impl Accent {
    /// Consulta o portal e classifica a resposta.
    pub fn read(portal: &mut impl AccentPortal) -> Self {
        match portal.read_accent() {
            Ok(channels) => to_rgb(channels).map_or(Self::Unset, Self::Available),
            Err(AccentError::NoPortal(_)) => Self::NoPortal,
            Err(AccentError::Unsupported(_)) => Self::Unsupported,
        }
    }

    /// A cor, só quando o ambiente a fornece.
    pub fn color(self) -> Option<Rgb> {
        match self {
            Self::Available(color) => Some(color),
            _ => None,
        }
    }
}

/// Por que o portal não devolveu um valor. O texto é só para diagnóstico.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccentError {
    NoPortal(String),
    Unsupported(String),
}

impl fmt::Display for AccentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPortal(message) => write!(f, "portal indisponível: {message}"),
            Self::Unsupported(message) => write!(f, "cor de destaque sem suporte: {message}"),
        }
    }
}

impl std::error::Error for AccentError {}

/// De onde vem a cor de destaque, substituível nos testes.
pub trait AccentPortal {
    /// Vermelho, verde e azul como o portal informou, ainda sem validar.
    fn read_accent(&mut self) -> Result<[f64; 3], AccentError>;
}

/// O portal da sessão do usuário.
#[derive(Default)]
pub struct SessionPortal {
    /// Refeita na consulta seguinte se falhar.
    connection: Option<Connection>,
}

impl SessionPortal {
    pub fn new() -> Self {
        Self::default()
    }
}

impl AccentPortal for SessionPortal {
    /// Bloqueia até a resposta, por no máximo alguns segundos.
    fn read_accent(&mut self) -> Result<[f64; 3], AccentError> {
        let reply = zbus::block_on(async {
            let connection = match &self.connection {
                Some(connection) => connection.clone(),
                None => {
                    let connection = zbus::conn::Builder::session()
                        .method_timeout(CALL_TIMEOUT)
                        .build()
                        .await?;
                    self.connection.insert(connection).clone()
                }
            };
            // `ReadOne` só existe na versão 2 da interface; `Read`, nas duas.
            connection
                .call_method(
                    Some(DESTINATION),
                    PATH,
                    Some(INTERFACE),
                    "Read",
                    &(NAMESPACE, KEY),
                )
                .await?
                .body()
                .deserialize::<OwnedVariant>()
        });
        match reply {
            Ok(value) => channels(&value).ok_or_else(|| {
                AccentError::Unsupported("o valor não é formado por três números".into())
            }),
            Err(error) => {
                let error = classify(&error);
                if matches!(error, AccentError::NoPortal(_)) {
                    self.connection = None;
                }
                Err(error)
            }
        }
    }
}

/// O `Read` devolve o valor dentro de mais uma camada de variante.
fn channels(value: &Variant<'_>) -> Option<[f64; 3]> {
    if let Variant::Variant(inner) = value {
        return channels(inner);
    }
    // A conversão do zbus entra em pânico se a estrutura tiver menos campos.
    if value.value_signature().to_string() != "(ddd)" {
        return None;
    }
    let (r, g, b) = value.downcast_ref::<(f64, f64, f64)>().ok()?;
    Some([r, g, b])
}

fn classify(error: &zbus::Error) -> AccentError {
    let unsupported = match error {
        zbus::Error::MethodError(name, ..) => is_unsupported(name.as_str()),
        zbus::Error::FDO(error) => is_unsupported(error.name().as_str()),
        _ => false,
    };
    if unsupported {
        AccentError::Unsupported(error.to_string())
    } else {
        AccentError::NoPortal(error.to_string())
    }
}

/// Se o erro vem de um portal que responde, mas não tem a interface ou a chave.
fn is_unsupported(name: &str) -> bool {
    matches!(
        name,
        "org.freedesktop.portal.Error.NotFound"
            | "org.freedesktop.DBus.Error.UnknownMethod"
            | "org.freedesktop.DBus.Error.UnknownInterface"
            | "org.freedesktop.DBus.Error.UnknownObject"
    )
}

/// Pela especificação do portal, um valor fora de 0 a 1 indica cor não definida.
fn to_rgb(channels: [f64; 3]) -> Option<Rgb> {
    if !channels.iter().all(|value| (0.0..=1.0).contains(value)) {
        return None;
    }
    let [r, g, b] = channels.map(|value| (value * 255.0).round() as u8);
    Some(Rgb::new(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Azul do GNOME, como devolvido pelo portal.
    const BLUE: (f64, f64, f64) = (
        0.207_843_139_767_646_8,
        0.517_647_087_574_005_1,
        0.894_117_653_369_903_6,
    );

    struct Simulated(Result<[f64; 3], AccentError>);

    impl AccentPortal for Simulated {
        fn read_accent(&mut self) -> Result<[f64; 3], AccentError> {
            self.0.clone()
        }
    }

    fn read(reply: Result<[f64; 3], AccentError>) -> Accent {
        Accent::read(&mut Simulated(reply))
    }

    #[test]
    fn distingue_as_quatro_situacoes() {
        let blue = Rgb::new(0x35, 0x84, 0xe4);
        for (reply, expected, color) in [
            (
                Err(AccentError::NoPortal(String::new())),
                Accent::NoPortal,
                None,
            ),
            (
                Err(AccentError::Unsupported(String::new())),
                Accent::Unsupported,
                None,
            ),
            (Ok([-1.0; 3]), Accent::Unset, None),
            (
                Ok([BLUE.0, BLUE.1, BLUE.2]),
                Accent::Available(blue),
                Some(blue),
            ),
        ] {
            let accent = read(reply);
            assert_eq!(accent, expected);
            assert_eq!(accent.color(), color);
        }
        assert_eq!(Accent::default().color(), None);
    }

    #[test]
    fn os_limites_do_intervalo_sao_cores() {
        assert_eq!(
            read(Ok([0.0, 1.0, 0.5])),
            Accent::Available(Rgb::new(0, 255, 128))
        );
    }

    #[test]
    fn valor_fora_do_intervalo_nao_e_cor() {
        for invalid in [
            -1.0,
            -0.001,
            1.001,
            255.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            for channel in 0..3 {
                let mut channels = [0.5; 3];
                channels[channel] = invalid;
                assert_eq!(read(Ok(channels)), Accent::Unset, "{channels:?}");
            }
        }
    }

    #[test]
    fn le_o_valor_com_uma_ou_duas_camadas() {
        let expected = Some([BLUE.0, BLUE.1, BLUE.2]);
        let value = Variant::new(BLUE);
        assert_eq!(channels(&value), expected);
        assert_eq!(channels(&Variant::new(value)), expected);
    }

    #[test]
    fn valor_de_outro_tipo_nao_e_lido() {
        for value in [
            Variant::new("blue"),
            Variant::new(1u32),
            Variant::new((0.5, 0.5)),
            Variant::new((0.5, 0.5, 0.5, 1.0)),
            Variant::new((1u32, 0u32, 0u32)),
            // Como o COSMIC manda no sinal de troca.
            Variant::new(vec![0.5, 0.5, 0.5]),
        ] {
            assert_eq!(channels(&value), None, "{value:?}");
        }
    }

    #[test]
    fn separa_portal_ausente_de_falta_de_suporte() {
        for name in [
            "org.freedesktop.portal.Error.NotFound",
            "org.freedesktop.DBus.Error.UnknownMethod",
        ] {
            assert!(is_unsupported(name), "{name}");
        }
        for name in [
            "org.freedesktop.DBus.Error.ServiceUnknown",
            "org.freedesktop.DBus.Error.NameHasNoOwner",
            "org.freedesktop.DBus.Error.NoReply",
            "org.freedesktop.portal.Error.Failed",
        ] {
            assert!(!is_unsupported(name), "{name}");
        }
        assert!(matches!(
            classify(&zbus::Error::Handshake("sem barramento".into())),
            AccentError::NoPortal(_)
        ));
    }
}
