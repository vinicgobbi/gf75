// SPDX-License-Identifier: GPL-3.0-or-later

//! Comunicação com o teclado em uma thread própria, para não travar a interface.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use gf75_core::{Change, Connection, DeviceNode, Error, Keyboard, Lighting};

use crate::i18n::describe;

/// Ao conectar o cabo, a regra udev pode demorar um pouco para liberar o acesso.
const OPEN_ATTEMPTS: u32 = 5;
const OPEN_INTERVAL: Duration = Duration::from_millis(300);
/// Limite para terminar uma gravação ao encerrar o app.
const FINISH_TIMEOUT: Duration = Duration::from_secs(5);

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
    /// Os ajustes falharam. O estado atual do teclado vem em seguida.
    ApplyFailed(String),
}

enum Event {
    Connection(Connection),
    /// Lê de novo, mostrando o progresso.
    Retry,
    /// Lê de novo sem trocar a tela.
    Refresh,
    Apply(Change),
    /// Termina o que já foi pedido, avisa e para.
    Finish(Sender<()>),
}

/// Envia pedidos à thread do teclado.
#[derive(Clone)]
pub struct Worker {
    events: Sender<Event>,
    /// Gravações pedidas que ainda não terminaram.
    writes: Arc<AtomicUsize>,
}

impl Worker {
    /// `on_status` é chamada na thread do teclado.
    pub fn start(on_status: impl Fn(Status) + Send + 'static) -> Self {
        let (sender, events) = mpsc::channel();
        let connections = sender.clone();
        let writes = Arc::new(AtomicUsize::new(0));
        let pending = writes.clone();
        thread::spawn(move || {
            let _watcher = Connection::watch(move |connection| {
                let _ = connections.send(Event::Connection(connection));
            });
            serve(&events, &mut Cable, &pending, on_status);
        });
        Self {
            events: sender,
            writes,
        }
    }

    /// Tenta ler o teclado novamente.
    pub fn retry(&self) {
        let _ = self.events.send(Event::Retry);
    }

    /// Atualiza o estado, que pode ter mudado pelo próprio teclado.
    pub fn refresh(&self) {
        let _ = self.events.send(Event::Refresh);
    }

    /// Grava os ajustes no teclado.
    pub fn apply(&self, change: Change) {
        self.writes.fetch_add(1, Ordering::SeqCst);
        if self.events.send(Event::Apply(change)).is_err() {
            self.writes.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Se há uma gravação pedida que ainda não terminou.
    pub fn is_writing(&self) -> bool {
        self.writes.load(Ordering::SeqCst) > 0
    }

    /// Espera as gravações pedidas, para o app não encerrar no meio delas.
    ///
    /// Uma leitura em andamento não segura o encerramento: interrompê-la não
    /// altera o teclado, e esperar por ela atrasa a saída do processo, que
    /// recusaria quem tentasse abrir o app de novo nesse meio-tempo.
    pub fn finish(&self) {
        if self.writes.load(Ordering::SeqCst) == 0 {
            return;
        }
        let (sender, done) = mpsc::channel();
        if self.events.send(Event::Finish(sender)).is_ok() {
            let _ = done.recv_timeout(FINISH_TIMEOUT);
        }
    }
}

/// Acesso ao teclado, substituível nos testes.
trait Device {
    fn read(&mut self) -> Result<Lighting, Error>;
    fn apply(&mut self, change: &Change) -> Result<(), Error>;
}

/// Abre o teclado a cada operação: ele pode ser reconectado a qualquer momento.
struct Cable;

impl Cable {
    fn open() -> Result<Keyboard, Error> {
        Keyboard::open(&DeviceNode::locate()?)
    }
}

impl Device for Cable {
    fn read(&mut self) -> Result<Lighting, Error> {
        retry(OPEN_INTERVAL, || Ok(Self::open()?.snapshot()?.lighting()))
    }

    fn apply(&mut self, change: &Change) -> Result<(), Error> {
        Self::open()?.change(change)
    }
}

/// Atende os eventos até que todos os remetentes sejam descartados.
fn serve(
    events: &Receiver<Event>,
    device: &mut impl Device,
    writes: &AtomicUsize,
    on_status: impl Fn(Status),
) {
    let mut connection = Connection::Disconnected;
    let mut next = events.recv().ok();
    while let Some(first) = next.take() {
        // Junta o que se acumulou enquanto o teclado estava ocupado.
        let mut announce = false;
        let mut change: Option<Change> = None;
        let mut finished = None;
        let mut requests = 0;
        for event in std::iter::once(first).chain(events.try_iter()) {
            match event {
                Event::Connection(new) => {
                    connection = new;
                    announce = true;
                    change = None;
                }
                Event::Retry => announce = true,
                Event::Refresh => {}
                Event::Apply(new) => {
                    requests += 1;
                    change = Some(change.unwrap_or_default().then(new));
                }
                Event::Finish(done) => finished = Some(done),
            }
        }

        if connection == Connection::Cable {
            if announce {
                on_status(Status::Reading);
            }
            if let Some(change) = change
                && let Err(error) = device.apply(&change)
            {
                on_status(Status::ApplyFailed(describe(&error)));
            }
        }
        // Gravados ou descartados, esses pedidos já não estão pendentes.
        writes.fetch_sub(requests, Ordering::SeqCst);

        if let Some(done) = finished {
            let _ = done.send(());
            return;
        }

        // Com mais pedidos na fila, o estado de agora já estaria desatualizado.
        next = events.try_recv().ok();
        if next.is_none() {
            on_status(status(connection, || device.read()));
            next = events.recv().ok();
        }
    }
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
            Err(error) => Status::Failed(describe(&error)),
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
    use std::cell::RefCell;

    use gf75_core::{Mode, Rgb, Settings};

    use super::*;

    const BLUE: Rgb = Rgb::new(0x35, 0x84, 0xe4);
    const LIGHTING: Lighting = Lighting {
        mode: Mode::Fixed,
        color: Some(BLUE),
        brightness: 9,
        custom_slot: BLUE,
        effects: [Settings {
            color: None,
            brightness: 9,
            speed: 3,
        }; 17],
    };
    const OFF: Change = Change {
        power: Some(false),
        style: None,
        color: None,
        multicolor: false,
        brightness: None,
        speed: None,
    };
    const COLOR: Change = Change {
        power: Some(true),
        color: Some(BLUE),
        brightness: Some(5),
        ..OFF
    };

    fn denied() -> Error {
        Error::PermissionDenied("/dev/hidraw1".into())
    }

    #[derive(Default)]
    struct Fake {
        reads: usize,
        applied: Vec<Change>,
        fail: bool,
    }

    impl Device for Fake {
        fn read(&mut self) -> Result<Lighting, Error> {
            self.reads += 1;
            Ok(LIGHTING)
        }

        fn apply(&mut self, change: &Change) -> Result<(), Error> {
            self.applied.push(*change);
            if self.fail {
                return Err(Error::Hid("falha".into()));
            }
            Ok(())
        }
    }

    /// Entrega todos os eventos de uma vez, como se tivessem se acumulado.
    fn run(device: &mut Fake, batch: Vec<Event>) -> Vec<Status> {
        let (sender, events) = mpsc::channel();
        // Conta como `Worker::apply`, antes de enviar.
        let writes = AtomicUsize::new(
            batch
                .iter()
                .filter(|event| matches!(event, Event::Apply(_)))
                .count(),
        );
        for event in batch {
            sender.send(event).unwrap();
        }
        drop(sender);
        let statuses = RefCell::new(Vec::new());
        serve(&events, device, &writes, |status| {
            statuses.borrow_mut().push(status)
        });
        assert_eq!(writes.into_inner(), 0, "pedido de gravação ainda pendente");
        statuses.into_inner()
    }

    #[test]
    fn encerrar_sem_gravacoes_nao_espera_a_leitura() {
        let (events, received) = mpsc::channel();
        let worker = Worker {
            events,
            writes: Arc::default(),
        };
        worker.refresh();
        let start = std::time::Instant::now();
        worker.finish();
        assert!(start.elapsed() < Duration::from_millis(100));
        assert!(matches!(received.try_recv(), Ok(Event::Refresh)));
        assert!(received.try_recv().is_err(), "não pede para terminar");

        // Com uma gravação pendente, espera a thread chegar ao pedido de terminar.
        // O pedido vem antes da thread: senão ela pode atendê-lo antes da
        // primeira conferência.
        worker.apply(Change::default());
        assert!(worker.is_writing());
        let writes = worker.writes.clone();
        let serving = thread::spawn(move || {
            serve(&received, &mut Fake::default(), &writes, |_| {});
        });
        worker.finish();
        assert!(!worker.is_writing());
        assert_eq!(worker.writes.load(Ordering::SeqCst), 0);
        // Se a thread atendeu a gravação antes do pedido de terminar, ela só para
        // quando todos os remetentes são descartados.
        drop(worker);
        serving.join().unwrap();
    }

    #[test]
    fn pedidos_acumulados_viram_um_so() {
        let mut device = Fake::default();
        let statuses = run(
            &mut device,
            vec![
                Event::Connection(Connection::Cable),
                Event::Apply(COLOR),
                Event::Refresh,
                Event::Apply(OFF),
            ],
        );
        // O mais novo prevalece, sem perder o que só o anterior ajustava.
        let expected = Change {
            power: Some(false),
            ..COLOR
        };
        assert_eq!(device.applied, [expected]);
        assert_eq!(statuses, [Status::Reading, Status::Ready(LIGHTING)]);
        assert_eq!(device.reads, 1);
    }

    #[test]
    fn encerrar_termina_a_gravacao_sem_reler() {
        let (done, finished) = mpsc::channel();
        let mut device = Fake::default();
        run(
            &mut device,
            vec![
                Event::Connection(Connection::Cable),
                Event::Apply(COLOR),
                Event::Finish(done),
            ],
        );
        assert_eq!((device.applied, device.reads), (vec![COLOR], 0));
        assert_eq!(finished.try_recv(), Ok(()));
    }

    #[test]
    fn nunca_acessa_o_teclado_fora_do_cabo() {
        for connection in [
            Connection::Disconnected,
            Connection::Receiver,
            Connection::Bluetooth,
        ] {
            let mut device = Fake::default();
            run(
                &mut device,
                vec![
                    Event::Connection(connection),
                    Event::Apply(COLOR),
                    Event::Refresh,
                    Event::Retry,
                ],
            );
            assert_eq!(
                (device.reads, device.applied),
                (0, vec![]),
                "{connection:?}"
            );
        }
    }

    #[test]
    fn descarta_ajustes_anteriores_a_uma_reconexao() {
        let mut device = Fake::default();
        run(
            &mut device,
            vec![
                Event::Connection(Connection::Cable),
                Event::Apply(OFF),
                Event::Connection(Connection::Cable),
            ],
        );
        assert_eq!(device.applied, []);
    }

    #[test]
    fn falha_ao_aplicar_mostra_o_estado_real() {
        let mut device = Fake {
            fail: true,
            ..Fake::default()
        };
        let statuses = run(
            &mut device,
            vec![Event::Connection(Connection::Cable), Event::Apply(COLOR)],
        );
        assert_eq!(
            statuses,
            [
                Status::Reading,
                Status::ApplyFailed(describe(&Error::Hid("falha".into()))),
                Status::Ready(LIGHTING)
            ]
        );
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
                Status::Failed(describe(&Error::Ambiguous(2))),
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
