// SPDX-License-Identifier: GPL-3.0-or-later

//! Acompanha os players MPRIS no barramento de sessão e traduz o que eles
//! anunciam em [`MediaEvent`] para o [`MediaDetector`](super::MediaDetector).
//!
//! Os sinais chegam numa thread própria, que fica dentro do `zbus::block_on` e
//! por isso conduz a conexão dela. A leitura da `Position` usa outra conexão,
//! conduzida por quem chama [`MprisMonitor::read_position`], para que uma
//! consulta nunca dependa da thread dos sinais.

use std::collections::HashMap;
use std::fmt;
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use futures_core::Stream;
use zbus::fdo::{DBusProxy, PropertiesProxy};
use zbus::message::Type;
use zbus::names::{BusName, InterfaceName};
use zbus::{Connection, MatchRule, Message, MessageStream, OwnedVariant};

use super::{MediaEvent, PlaybackStatus};

/// Namespace dos nomes MPRIS no barramento.
const NAMESPACE: &str = "org.mpris.MediaPlayer2";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// Um player travado não pode segurar quem lê a posição.
const CALL_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaError {
    /// Não foi possível usar o barramento de sessão.
    Unavailable(String),
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(message) => write!(f, "barramento de sessão indisponível: {message}"),
        }
    }
}

impl std::error::Error for MediaError {}

impl From<zbus::Error> for MediaError {
    fn from(error: zbus::Error) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<zbus::fdo::Error> for MediaError {
    fn from(error: zbus::fdo::Error) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// Pedido de parada para a thread dos sinais, que dorme dentro do `block_on`.
#[derive(Default)]
struct Stop {
    requested: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl Stop {
    fn request(&self) {
        self.requested.store(true, Ordering::Release);
        if let Some(waker) = self.waker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            waker.wake();
        }
    }
}

/// Monitor dos players MPRIS. Ao ser descartado, encerra a thread dos sinais.
pub struct MprisMonitor {
    events: Receiver<MediaEvent>,
    stop: Arc<Stop>,
    thread: Option<JoinHandle<()>>,
    reader: Connection,
}

impl MprisMonitor {
    /// Conecta ao barramento de sessão. Os players já presentes chegam como
    /// [`MediaEvent::Appeared`] seguido do estado atual.
    pub fn start() -> Result<Self, MediaError> {
        let reader = zbus::block_on(session())?;
        let stop = Arc::new(Stop::default());
        let (events, receiver) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("gf75-mpris".into())
            .spawn({
                let stop = Arc::clone(&stop);
                move || listen(&events, &stop, &ready)
            })
            .map_err(|error| MediaError::Unavailable(error.to_string()))?;
        match started.recv() {
            Ok(Ok(())) => Ok(Self {
                events: receiver,
                stop,
                thread: Some(thread),
                reader,
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => {
                let _ = thread.join();
                Err(MediaError::Unavailable("a thread do MPRIS terminou".into()))
            }
        }
    }

    /// Eventos recebidos até agora. Desconectado quando a thread terminou, por
    /// exemplo porque o barramento caiu.
    pub fn events(&self) -> &Receiver<MediaEvent> {
        &self.events
    }

    /// Lê a `Position` do player. `None` quando a leitura falhou por um motivo
    /// passageiro; um player que não informa a posição gera o evento com
    /// `position: None`.
    pub fn read_position(&self, player: &str) -> Option<MediaEvent> {
        let reply = zbus::block_on(async {
            let proxy = PropertiesProxy::builder(&self.reader)
                .destination(player)
                .path(PATH)
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build()
                .await?;
            proxy
                .get(InterfaceName::from_static_str_unchecked(PLAYER), "Position")
                .await
        });
        let position = match reply {
            Ok(value) => micros(&value),
            // Falha na conexão, prazo estourado ou player saindo: tentar de novo.
            Err(
                zbus::fdo::Error::ZBus(_)
                | zbus::fdo::Error::ServiceUnknown(_)
                | zbus::fdo::Error::NameHasNoOwner(_)
                | zbus::fdo::Error::NoReply(_)
                | zbus::fdo::Error::Timeout(_),
            ) => return None,
            // Qualquer outra resposta de erro do player: ele não informa a posição.
            Err(_) => None,
        };
        Some(MediaEvent::Position {
            player: player.to_owned(),
            position,
        })
    }
}

impl Drop for MprisMonitor {
    fn drop(&mut self) {
        self.stop.request();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn session() -> zbus::Result<Connection> {
    zbus::conn::Builder::session()
        .method_timeout(CALL_TIMEOUT)
        .build()
        .await
}

/// Posição em microssegundos, como o MPRIS define. Negativa ou de outro tipo
/// conta como não informada.
fn micros(value: &OwnedVariant) -> Option<Duration> {
    let micros = i64::try_from(value).ok()?;
    u64::try_from(micros).ok().map(Duration::from_micros)
}

fn listen(events: &Sender<MediaEvent>, stop: &Stop, ready: &Sender<Result<(), MediaError>>) {
    let result = zbus::block_on(async {
        let mut players = match Players::connect().await {
            Ok(players) => players,
            Err(error) => {
                let _ = ready.send(Err(error));
                return Ok(());
            }
        };
        let _ = ready.send(Ok(()));
        players.announce(events).await;
        players.serve(events, stop).await
    });
    if let Err(error) = result {
        eprintln!("gf75: monitor MPRIS encerrado: {error}");
    }
}

struct Players {
    connection: Connection,
    dbus: DBusProxy<'static>,
    streams: [MessageStream; 3],
    /// Dono único de cada nome MPRIS: os sinais chegam com o nome único.
    owners: HashMap<String, String>,
}

impl Players {
    async fn connect() -> Result<Self, MediaError> {
        let connection = session().await?;
        let dbus = DBusProxy::new(&connection).await?;
        let rules = [
            MatchRule::builder()
                .msg_type(Type::Signal)
                .sender("org.freedesktop.DBus")
                .interface("org.freedesktop.DBus")
                .member("NameOwnerChanged")
                .arg0ns(NAMESPACE)
                .build()?,
            MatchRule::builder()
                .msg_type(Type::Signal)
                .path(PATH)
                .interface("org.freedesktop.DBus.Properties")
                .member("PropertiesChanged")
                .arg(0, PLAYER)
                .build()?,
            MatchRule::builder()
                .msg_type(Type::Signal)
                .path(PATH)
                .interface(PLAYER)
                .member("Seeked")
                .build()?,
        ];
        let mut streams = Vec::with_capacity(rules.len());
        for rule in rules {
            streams.push(MessageStream::for_match_rule(rule, &connection, None).await?);
        }
        let streams = streams
            .try_into()
            .unwrap_or_else(|_| unreachable!("três regras, três streams"));
        Ok(Self {
            connection,
            dbus,
            streams,
            owners: HashMap::new(),
        })
    }

    /// Anuncia os players que já estavam no barramento.
    async fn announce(&mut self, events: &Sender<MediaEvent>) {
        let Ok(names) = self.dbus.list_names().await else {
            return;
        };
        for name in names {
            if is_player(name.as_str())
                && let Ok(owner) = self.dbus.get_name_owner(name.inner().clone()).await
            {
                self.appeared(name.to_string(), owner.to_string(), events)
                    .await;
            }
        }
    }

    async fn serve(&mut self, events: &Sender<MediaEvent>, stop: &Stop) -> Result<(), MediaError> {
        loop {
            let Some(message) = self.next(stop).await else {
                return Ok(());
            };
            let message = message?;
            if !self.handle(&message, events).await {
                // Ninguém mais escuta os eventos.
                return Ok(());
            }
        }
    }

    /// Próxima mensagem de qualquer um dos streams. `None` ao pedir a parada ou
    /// quando a conexão terminou.
    async fn next(&mut self, stop: &Stop) -> Option<zbus::Result<Message>> {
        poll_fn(|cx| {
            *stop.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(cx.waker().clone());
            if stop.requested.load(Ordering::Acquire) {
                return Poll::Ready(None);
            }
            for stream in &mut self.streams {
                match Pin::new(stream).poll_next(cx) {
                    Poll::Ready(item) => return Poll::Ready(item),
                    Poll::Pending => {}
                }
            }
            Poll::Pending
        })
        .await
    }

    /// Trata um sinal. Devolve `false` quando o receptor dos eventos sumiu.
    async fn handle(&mut self, message: &Message, events: &Sender<MediaEvent>) -> bool {
        let header = message.header();
        let member = header.member().map(|member| member.as_str().to_owned());
        let sender = header.sender().map(|sender| sender.as_str().to_owned());
        match member.as_deref() {
            Some("NameOwnerChanged") => {
                let Ok((name, old, new)) = message.body().deserialize::<(String, String, String)>()
                else {
                    return true;
                };
                if !is_player(&name) {
                    return true;
                }
                if !old.is_empty() && self.owners.remove(&name).is_some() && new.is_empty() {
                    return events.send(MediaEvent::Vanished { player: name }).is_ok();
                }
                if !new.is_empty() {
                    self.appeared(name, new, events).await;
                }
                true
            }
            Some("PropertiesChanged") => {
                let Ok((_, changed, invalidated)) =
                    message
                        .body()
                        .deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>()
                else {
                    return true;
                };
                for player in self.names_of(sender.as_deref()) {
                    let status = match changed.get("PlaybackStatus") {
                        Some(value) => <&str>::try_from(value).ok().map(PlaybackStatus::parse),
                        None if invalidated.iter().any(|name| name == "PlaybackStatus") => {
                            self.status(&player).await
                        }
                        None => None,
                    };
                    if let Some(status) = status {
                        let event = MediaEvent::Status {
                            player: player.clone(),
                            status,
                        };
                        if events.send(event).is_err() {
                            return false;
                        }
                    }
                    if (changed.contains_key("Metadata")
                        || invalidated.iter().any(|name| name == "Metadata"))
                        && events.send(MediaEvent::TrackChanged { player }).is_err()
                    {
                        return false;
                    }
                }
                true
            }
            Some("Seeked") => {
                let Ok(micros) = message.body().deserialize::<i64>() else {
                    return true;
                };
                let position = Duration::from_micros(u64::try_from(micros).unwrap_or(0));
                self.names_of(sender.as_deref())
                    .into_iter()
                    .all(|player| events.send(MediaEvent::Seeked { player, position }).is_ok())
            }
            _ => true,
        }
    }

    async fn appeared(&mut self, name: String, owner: String, events: &Sender<MediaEvent>) {
        let pid = match BusName::try_from(owner.as_str()) {
            Ok(bus) => self.dbus.get_connection_unix_process_id(bus).await.ok(),
            Err(_) => None,
        };
        self.owners.insert(name.clone(), owner);
        let status = self.status(&name).await;
        let _ = events.send(MediaEvent::Appeared {
            player: name.clone(),
            pid,
        });
        if let Some(status) = status {
            let _ = events.send(MediaEvent::Status {
                player: name,
                status,
            });
        }
    }

    async fn status(&self, player: &str) -> Option<PlaybackStatus> {
        let proxy = PropertiesProxy::builder(&self.connection)
            .destination(player.to_owned())
            .path(PATH)
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
            .ok()?;
        let value = proxy
            .get(
                InterfaceName::from_static_str_unchecked(PLAYER),
                "PlaybackStatus",
            )
            .await
            .ok()?;
        <&str>::try_from(&value).ok().map(PlaybackStatus::parse)
    }

    /// Nomes MPRIS do dono que mandou o sinal.
    fn names_of(&self, sender: Option<&str>) -> Vec<String> {
        let Some(sender) = sender else {
            return Vec::new();
        };
        self.owners
            .iter()
            .filter(|(_, owner)| owner.as_str() == sender)
            .map(|(name, _)| name.clone())
            .collect()
    }
}

fn is_player(name: &str) -> bool {
    name.strip_prefix(NAMESPACE)
        .is_some_and(|rest| rest.starts_with('.') && rest.len() > 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconhece_so_nomes_de_players() {
        assert!(is_player("org.mpris.MediaPlayer2.spotify"));
        assert!(is_player("org.mpris.MediaPlayer2.firefox.instance_1_42"));
        assert!(!is_player("org.mpris.MediaPlayer2"));
        assert!(!is_player("org.mpris.MediaPlayer2."));
        assert!(!is_player("org.mpris.MediaPlayer2Extra"));
        assert!(!is_player(":1.42"));
    }

    #[test]
    fn posicao_negativa_conta_como_nao_informada() {
        let value = |micros: i64| OwnedVariant::from(micros);
        assert_eq!(micros(&value(1_500_000)), Some(Duration::from_millis(1500)));
        assert_eq!(micros(&value(-1)), None);
    }
}
