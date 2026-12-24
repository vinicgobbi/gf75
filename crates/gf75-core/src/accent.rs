// SPDX-License-Identifier: GPL-3.0-or-later

//! Disponibilidade da cor de destaque do sistema.
//!
//! Só o XDG Desktop Portal é consultado, e só a resposta dele vale, nunca o nome
//! do ambiente gráfico. As situações possíveis estão em `docs/accent-color.md`.

use std::fmt;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use zbus::message::Type;
use zbus::{Connection, DBusError, MatchRule, MessageStream, OwnedVariant, Variant};

use crate::Rgb;
use crate::bus::{self, Stop};

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.Settings";
const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "accent-color";
/// A primeira consulta pode iniciar o portal e os backends dele.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// Nomes dos backends do portal, que podem iniciar depois dele.
const BACKENDS: &str = "org.freedesktop.impl.portal.desktop";
/// Quanto uma falha do portal precisa durar para contar, e não ser só um reinício.
const RESTART_GRACE: Duration = Duration::from_secs(2);
/// Sem o portal, de quanto em quanto tempo tentar de novo sem nenhum aviso.
const RETRY: Duration = Duration::from_secs(60);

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

/// Acompanha a cor de destaque enquanto existir. Descartar este valor encerra os
/// avisos.
#[must_use = "a observação termina quando este valor é descartado"]
pub struct AccentWatcher {
    wakes: Sender<Wake>,
    stop: Arc<Stop>,
    listener: Option<JoinHandle<()>>,
}

impl AccentWatcher {
    /// Chama `on_change` com a situação atual e, depois, a cada mudança, em uma
    /// thread própria.
    pub fn start(on_change: impl FnMut(Accent) + Send + 'static) -> Self {
        let stop = Arc::new(Stop::default());
        let (wakes, receiver) = mpsc::channel();
        let listener = thread::Builder::new()
            .name("gf75-destaque-sinais".into())
            .spawn({
                let (stop, wakes) = (Arc::clone(&stop), wakes.clone());
                move || listen(&stop, &wakes)
            })
            .ok();
        // Não é esperada ao encerrar: uma consulta pode levar segundos.
        let follower = thread::Builder::new()
            .name("gf75-destaque".into())
            .spawn(move || {
                // Só lê depois de escutar, para não perder uma troca entre os dois.
                if wait(&receiver, None) != Wake::Stopped {
                    let wait = |timeout| wait(&receiver, timeout);
                    follow(&mut SessionPortal::new(), wait, on_change);
                }
            });
        if let Err(error) = follower {
            eprintln!("gf75: cor de destaque indisponível: {error}");
        }
        Self {
            wakes,
            stop,
            listener,
        }
    }
}

impl Drop for AccentWatcher {
    fn drop(&mut self) {
        let _ = self.wakes.send(Wake::Stopped);
        self.stop.request();
        if let Some(listener) = self.listener.take() {
            let _ = listener.join();
        }
    }
}

/// Por que a espera por uma mudança terminou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wake {
    /// Algo pode ter mudado: é preciso ler de novo.
    Changed,
    TimedOut,
    Stopped,
}

/// Espera o próximo aviso, juntando os que chegaram seguidos.
fn wait(wakes: &Receiver<Wake>, timeout: Option<Duration>) -> Wake {
    let first = match timeout {
        Some(timeout) => wakes.recv_timeout(timeout),
        None => wakes.recv().map_err(|_| RecvTimeoutError::Disconnected),
    };
    match first {
        Ok(first) => wakes
            .try_iter()
            .chain([first])
            .find(|wake| *wake == Wake::Stopped)
            .unwrap_or(Wake::Changed),
        Err(RecvTimeoutError::Timeout) => Wake::TimedOut,
        Err(RecvTimeoutError::Disconnected) => Wake::Stopped,
    }
}

/// Lê a cor a cada aviso e informa só o que mudou, até a espera ser encerrada.
///
/// Uma falha do portal depois de uma resposta só vale se durar mais que
/// [`RESTART_GRACE`]. Uma cor retirada pelo ambiente ([`Accent::Unset`]) vale na hora.
fn follow(
    portal: &mut impl AccentPortal,
    mut wait: impl FnMut(Option<Duration>) -> Wake,
    mut on_change: impl FnMut(Accent),
) {
    let mut last = Accent::Checking;
    let mut confirmed = false;
    loop {
        let accent = Accent::read(portal);
        let failed = matches!(accent, Accent::NoPortal | Accent::Unsupported);
        let doubtful = failed && accent != last && last != Accent::Checking && !confirmed;
        if accent != last && !doubtful {
            last = accent;
            on_change(accent);
        }
        let timeout = if doubtful {
            Some(RESTART_GRACE)
        } else {
            (last == Accent::NoPortal).then_some(RETRY)
        };
        confirmed = match wait(timeout) {
            Wake::Changed => false,
            Wake::TimedOut => doubtful,
            Wake::Stopped => return,
        };
    }
}

/// Avisa quando a cor pode ter mudado. O valor que vem no sinal não é usado,
/// porque nem todo ambiente o manda no formato certo.
fn listen(stop: &Stop, wakes: &Sender<Wake>) {
    let result: zbus::Result<()> = zbus::block_on(async {
        let connection = Connection::session().await?;
        let owner_changed = || {
            MatchRule::builder()
                .msg_type(Type::Signal)
                .sender("org.freedesktop.DBus")
                .interface("org.freedesktop.DBus")
                .member("NameOwnerChanged")
        };
        let rules = [
            MatchRule::builder()
                .msg_type(Type::Signal)
                .path(PATH)
                .interface(INTERFACE)
                .member("SettingChanged")
                .arg(0, NAMESPACE)
                .arg(1, KEY)
                .build()?,
            owner_changed().arg(0, DESTINATION).build()?,
            owner_changed().arg0ns(BACKENDS).build()?,
        ];
        let mut streams = Vec::with_capacity(rules.len());
        for rule in rules {
            streams.push(MessageStream::for_match_rule(rule, &connection, None).await?);
        }
        let _ = wakes.send(Wake::Changed);
        while let Some(message) = bus::next(&mut streams, stop).await {
            message?;
            let _ = wakes.send(Wake::Changed);
        }
        Ok(())
    });
    if let Err(error) = result {
        eprintln!("gf75: avisos da cor de destaque indisponíveis: {error}");
        // Mesmo sem os avisos, a situação atual precisa ser lida.
        let _ = wakes.send(Wake::Changed);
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

    const COLOR: Reply = Ok([0.0, 1.0, 0.5]);
    const OTHER: Reply = Ok([1.0, 0.0, 0.0]);
    const UNSET: Reply = Ok([-1.0; 3]);
    const GREEN: Accent = Accent::Available(Rgb::new(0, 255, 128));
    const RED: Accent = Accent::Available(Rgb::new(255, 0, 0));

    type Reply = Result<[f64; 3], AccentError>;

    fn no_portal() -> Reply {
        Err(AccentError::NoPortal(String::new()))
    }

    fn unsupported() -> Reply {
        Err(AccentError::Unsupported(String::new()))
    }

    struct Script(std::vec::IntoIter<Reply>);

    impl AccentPortal for Script {
        fn read_accent(&mut self) -> Reply {
            self.0.next().expect("leitura a mais")
        }
    }

    /// Segue o roteiro: cada resposta do portal e como terminou a espera depois
    /// dela. Devolve as mudanças informadas e os prazos pedidos.
    fn run(steps: Vec<(Reply, Wake)>) -> (Vec<Accent>, Vec<Option<Duration>>) {
        let (replies, wakes): (Vec<_>, Vec<_>) = steps.into_iter().unzip();
        let mut wakes = wakes.into_iter();
        let (mut changes, mut timeouts) = (Vec::new(), Vec::new());
        follow(
            &mut Script(replies.into_iter()),
            |timeout| {
                timeouts.push(timeout);
                wakes.next().unwrap_or(Wake::Stopped)
            },
            |accent| changes.push(accent),
        );
        (changes, timeouts)
    }

    #[test]
    fn a_cor_aparece_some_e_volta() {
        use Wake::{Changed, Stopped};
        let (changes, timeouts) = run(vec![
            (UNSET, Changed),
            (COLOR, Changed),
            (UNSET, Changed),
            (COLOR, Changed),
            (OTHER, Stopped),
        ]);
        assert_eq!(changes, [Accent::Unset, GREEN, Accent::Unset, GREEN, RED]);
        assert_eq!(timeouts, [None; 5], "com o portal, só espera os avisos");
    }

    #[test]
    fn aviso_sem_mudanca_nao_e_informado() {
        use Wake::{Changed, Stopped};
        let (changes, _) = run(vec![(COLOR, Changed), (COLOR, Changed), (COLOR, Stopped)]);
        assert_eq!(changes, [GREEN]);
    }

    #[test]
    fn reinicio_do_portal_nao_e_perda_da_cor() {
        use Wake::{Changed, Stopped};
        let (changes, timeouts) = run(vec![
            (COLOR, Changed),
            (no_portal(), Changed),
            // O portal já responde, mas o backend ainda não.
            (unsupported(), Changed),
            (COLOR, Stopped),
        ]);
        assert_eq!(changes, [GREEN]);
        assert_eq!(
            timeouts,
            [None, Some(RESTART_GRACE), Some(RESTART_GRACE), None]
        );
    }

    #[test]
    fn falha_que_dura_e_perda_da_cor() {
        use Wake::{Changed, Stopped, TimedOut};
        for (failure, expected, timeout) in [
            (no_portal as fn() -> Reply, Accent::NoPortal, Some(RETRY)),
            (unsupported, Accent::Unsupported, None),
        ] {
            let (changes, timeouts) = run(vec![
                (COLOR, Changed),
                (failure(), TimedOut),
                (failure(), Changed),
                (COLOR, Stopped),
            ]);
            assert_eq!(changes, [GREEN, expected, GREEN]);
            assert_eq!(timeouts, [None, Some(RESTART_GRACE), timeout, None]);
        }
    }

    #[test]
    fn a_primeira_resposta_vale_na_hora() {
        use Wake::{Changed, Stopped, TimedOut};
        // Sem o portal ao abrir, tenta de novo até ele aparecer.
        let (changes, timeouts) = run(vec![
            (no_portal(), TimedOut),
            (no_portal(), Changed),
            (COLOR, Stopped),
        ]);
        assert_eq!(changes, [Accent::NoPortal, GREEN]);
        assert_eq!(timeouts, [Some(RETRY), Some(RETRY), None]);
        assert_eq!(run(vec![(unsupported(), Stopped)]).0, [Accent::Unsupported]);
    }

    #[test]
    fn a_espera_junta_os_avisos_seguidos() {
        let (sender, wakes) = mpsc::channel();
        for _ in 0..3 {
            sender.send(Wake::Changed).unwrap();
        }
        assert_eq!(wait(&wakes, None), Wake::Changed);
        assert_eq!(wait(&wakes, Some(Duration::ZERO)), Wake::TimedOut);
        sender.send(Wake::Changed).unwrap();
        sender.send(Wake::Stopped).unwrap();
        assert_eq!(wait(&wakes, None), Wake::Stopped);
        drop(sender);
        assert_eq!(wait(&wakes, None), Wake::Stopped);
    }
}
