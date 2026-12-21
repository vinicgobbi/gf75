// SPDX-License-Identifier: GPL-3.0-or-later

//! Comunicação com o teclado em uma thread própria, para não travar a interface.

use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use gf75_core::{Connection, DeviceNode, Error, Keyboard, Lighting};

/// Ao conectar o cabo, a regra udev pode demorar um pouco para liberar o acesso.
const OPEN_ATTEMPTS: u32 = 5;
const OPEN_INTERVAL: Duration = Duration::from_millis(300);

/// Situação do teclado, como mostrada na janela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Disconnected,
    Receiver,
    Bluetooth,
    /// Cabo conectado, lendo o estado.
    Reading,
    Ready(Lighting),
    NoPermission,
    Failed(String),
}

enum Event {
    Connection(Connection),
    Retry,
}

/// Envia pedidos à thread do teclado.
pub struct Worker(Sender<Event>);

impl Worker {
    /// `on_status` é chamada na thread do teclado.
    pub fn start(on_status: impl Fn(Status) + Send + 'static) -> Self {
        let (sender, events) = mpsc::channel();
        let connections = sender.clone();
        thread::spawn(move || {
            let _watcher = Connection::watch(move |connection| {
                let _ = connections.send(Event::Connection(connection));
            });
            let mut connection = Connection::Disconnected;
            for event in events {
                if let Event::Connection(new) = event {
                    connection = new;
                }
                if connection == Connection::Cable {
                    on_status(Status::Reading);
                }
                on_status(status(connection, || retry(OPEN_INTERVAL, read_keyboard)));
            }
        });
        Self(sender)
    }

    /// Tenta ler o teclado novamente.
    pub fn retry(&self) {
        let _ = self.0.send(Event::Retry);
    }
}

fn read_keyboard() -> Result<Lighting, Error> {
    let mut keyboard = Keyboard::open(&DeviceNode::locate()?)?;
    Ok(keyboard.snapshot()?.lighting())
}

/// Só usa `read` no cabo; nos outros modos nada é enviado.
fn status(connection: Connection, read: impl FnOnce() -> Result<Lighting, Error>) -> Status {
    match connection {
        Connection::Disconnected => Status::Disconnected,
        Connection::Receiver => Status::Receiver,
        Connection::Bluetooth => Status::Bluetooth,
        Connection::Cable => match read() {
            Ok(lighting) => Status::Ready(lighting),
            Err(Error::PermissionDenied(_)) => Status::NoPermission,
            Err(Error::NotFound) => Status::Disconnected,
            Err(error) => Status::Failed(error.to_string()),
        },
    }
}

/// Repete só enquanto faltar permissão.
fn retry<T>(interval: Duration, mut action: impl FnMut() -> Result<T, Error>) -> Result<T, Error> {
    for _ in 1..OPEN_ATTEMPTS {
        match action() {
            Err(Error::PermissionDenied(_)) => thread::sleep(interval),
            result => return result,
        }
    }
    action()
}

#[cfg(test)]
mod tests {
    use gf75_core::{Mode, Rgb};

    use super::*;

    const LIGHTING: Lighting = Lighting {
        mode: Mode::Fixed,
        color: Some(Rgb::new(0x35, 0x84, 0xe4)),
        brightness: 9,
    };

    fn denied() -> Error {
        Error::PermissionDenied("/dev/hidraw1".into())
    }

    #[test]
    fn so_le_o_teclado_no_cabo() {
        for (connection, expected) in [
            (Connection::Disconnected, Status::Disconnected),
            (Connection::Receiver, Status::Receiver),
            (Connection::Bluetooth, Status::Bluetooth),
        ] {
            let result = status(connection, || panic!("não pode acessar o teclado"));
            assert_eq!(result, expected);
        }
        assert_eq!(
            status(Connection::Cable, || Ok(LIGHTING)),
            Status::Ready(LIGHTING)
        );
    }

    #[test]
    fn traduz_as_falhas_do_cabo() {
        for (error, expected) in [
            (denied(), Status::NoPermission),
            (Error::NotFound, Status::Disconnected),
            (
                Error::Ambiguous(2),
                Status::Failed(Error::Ambiguous(2).to_string()),
            ),
        ] {
            assert_eq!(status(Connection::Cable, || Err(error)), expected);
        }
    }

    #[test]
    fn insiste_so_enquanto_falta_permissao() {
        let mut calls = 0;
        let result = retry(Duration::ZERO, || {
            calls += 1;
            if calls < 3 { Err(denied()) } else { Ok(calls) }
        });
        assert_eq!(result, Ok(3));

        let mut calls = 0;
        let result = retry(Duration::ZERO, || {
            calls += 1;
            Err::<(), _>(denied())
        });
        assert_eq!((result, calls), (Err(denied()), OPEN_ATTEMPTS));

        let mut calls = 0;
        let result = retry(Duration::ZERO, || {
            calls += 1;
            Err::<(), _>(Error::NotFound)
        });
        assert_eq!((result, calls), (Err(Error::NotFound), 1));
    }
}
