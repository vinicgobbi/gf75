// SPDX-License-Identifier: GPL-3.0-or-later

//! Comunicação com o teclado em uma thread própria, para não travar a interface.
//!
//! A mesma thread envia os quadros da reação ao áudio, para que um quadro nunca
//! se misture com uma leitura ou gravação.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use gf75_core::{
    Change, Connection, DEFAULT_FRAME_RATE, DIRECT_RELEASE_TIME, DeviceNode, DirectFrame, Error,
    Frame, Keyboard, Layout, Lighting, Mismatch, ReactionEngine, ReactionFrame, ReactionSettings,
    Revision, Rgb, SleepWatcher, States,
};

/// Ao conectar o cabo, a regra udev pode demorar um pouco para liberar o acesso.
const OPEN_ATTEMPTS: u32 = 5;
const OPEN_INTERVAL: Duration = Duration::from_millis(300);
/// Limite para terminar uma gravação ao encerrar o app.
const FINISH_TIMEOUT: Duration = Duration::from_secs(5);
/// Intervalo entre os ticks da reação ao áudio.
const FRAME_INTERVAL: Duration = Duration::from_millis(1000 / DEFAULT_FRAME_RATE as u64);
/// Com uma gravação esperando o modo direto soltar os LEDs, de quanto em quanto
/// conferir.
const RELEASE_POLL: Duration = Duration::from_millis(100);
/// Depois de uma falha ao enviar um quadro, espera antes de tentar de novo.
const FRAME_RETRY: Duration = Duration::from_secs(1);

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
    /// Cabo conectado, mas o app não enxerga os dispositivos, como no Flatpak sem
    /// essa permissão.
    NoDeviceAccess,
    /// O teclado no cabo não é um F75 compatível.
    Unrecognized(Mismatch),
    Failed(Error),
    /// Os ajustes falharam. O estado atual do teclado vem em seguida.
    ApplyFailed(Error),
    /// Revisão do teclado no cabo, ou `None` se ele não corresponde ao F75. Vem dos
    /// dados do sistema, antes da leitura, e não substitui a situação atual.
    Revision(Option<Revision>),
    /// Estados trocados no próprio teclado, quando mudam. Também não substitui a
    /// situação atual, que vem em seguida.
    States(States),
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
    Reaction(ReactionSettings),
    Accent(Rgb),
    /// `true` antes de suspender, `false` ao voltar.
    Sleep(bool),
}

/// Envia pedidos à thread do teclado.
#[derive(Clone)]
pub struct Worker {
    events: Sender<Event>,
    /// Gravações pedidas que ainda não terminaram.
    writes: Arc<AtomicUsize>,
}

impl Worker {
    /// `on_status` e `on_frame` são chamadas na thread do teclado. `on_frame`
    /// recebe cada quadro da reação enviado ao teclado, para a prévia, e `None`
    /// quando a reação para de enviar.
    pub fn start(
        settings: ReactionSettings,
        on_status: impl Fn(Status) + Send + 'static,
        on_frame: impl Fn(Option<Frame>) + Send + 'static,
    ) -> Self {
        let (sender, events) = mpsc::channel();
        let (connections, sleeps) = (sender.clone(), sender.clone());
        let writes = Arc::new(AtomicUsize::new(0));
        let pending = writes.clone();
        thread::spawn(move || {
            let _watcher = Connection::watch(move |connection| {
                let _ = connections.send(Event::Connection(connection));
            });
            let _sleep = SleepWatcher::start(move |asleep| {
                let _ = sleeps.send(Event::Sleep(asleep));
            });
            let mut engine = ReactionEngine::new(&Layout::f75(), settings, None);
            serve(
                &events,
                &mut Cable::default(),
                &mut engine,
                &pending,
                on_status,
                on_frame,
            );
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

    /// Troca as escolhas da reação ao áudio.
    pub fn configure(&self, settings: ReactionSettings) {
        let _ = self.events.send(Event::Reaction(settings));
    }

    /// Cor de destaque do sistema, uma das fontes de cor da reação.
    pub fn set_accent(&self, accent: Rgb) {
        let _ = self.events.send(Event::Accent(accent));
    }

    /// Se há uma gravação pedida que ainda não terminou.
    pub fn is_writing(&self) -> bool {
        self.writes.load(Ordering::SeqCst) > 0
    }

    /// Espera as gravações pedidas, para o app não encerrar no meio delas.
    ///
    /// Uma leitura em andamento não segura o encerramento: interrompê-la não
    /// altera o teclado, e esperar por ela atrasa a saída do processo, que
    /// recusaria quem tentasse abrir o app de novo nesse meio-tempo. Os quadros
    /// da reação também não: sem eles, o teclado volta sozinho ao efeito nativo.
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
    fn read(&mut self) -> Result<(Lighting, States), Error>;
    fn apply(&mut self, change: &Change) -> Result<(), Error>;
    fn send_frame(&mut self, frame: &DirectFrame) -> Result<(), Error>;
    /// Para os quadros. O teclado volta sozinho ao efeito nativo.
    fn stop_frames(&mut self);
    /// Se o modo direto ainda pode estar segurando os LEDs. Enquanto isso, nada
    /// é lido nem gravado.
    fn holds_leds(&mut self) -> bool;
    /// Revisão do teclado no cabo, se ele corresponder ao F75. Não abre o teclado.
    fn revision(&mut self) -> Option<Revision>;
}

/// A reação ao áudio, substituível nos testes.
trait Reactor {
    fn configure(&mut self, settings: ReactionSettings);
    fn set_accent(&mut self, accent: Rgb);
    fn set_cable(&mut self, cable: bool);
    fn set_asleep(&mut self, asleep: bool);
    fn is_running(&self) -> bool;
    fn tick(&mut self, now: Instant) -> Option<ReactionFrame>;
}

impl Reactor for ReactionEngine {
    fn configure(&mut self, settings: ReactionSettings) {
        ReactionEngine::configure(self, settings);
    }

    fn set_accent(&mut self, accent: Rgb) {
        ReactionEngine::set_accent(self, accent);
    }

    fn set_cable(&mut self, cable: bool) {
        ReactionEngine::set_cable(self, cable);
    }

    fn set_asleep(&mut self, asleep: bool) {
        ReactionEngine::set_asleep(self, asleep);
    }

    fn is_running(&self) -> bool {
        ReactionEngine::is_running(self)
    }

    fn tick(&mut self, now: Instant) -> Option<ReactionFrame> {
        ReactionEngine::tick(self, now)
    }
}

/// Abre o teclado a cada operação: ele pode ser reconectado a qualquer momento.
/// Só os quadros usam o teclado aberto, enquanto o modo direto segura os LEDs.
#[derive(Default)]
struct Cable {
    streaming: Option<Keyboard>,
    /// Último quadro tentado, mesmo que tenha falhado.
    last_frame: Option<Instant>,
}

impl Cable {
    fn open() -> Result<Keyboard, Error> {
        Keyboard::open(&DeviceNode::locate()?)
    }
}

impl Device for Cable {
    fn read(&mut self) -> Result<(Lighting, States), Error> {
        retry(OPEN_INTERVAL, || Self::open()?.lighting_and_states())
    }

    fn apply(&mut self, change: &Change) -> Result<(), Error> {
        Self::open()?.change(change)
    }

    fn send_frame(&mut self, frame: &DirectFrame) -> Result<(), Error> {
        self.last_frame = Some(Instant::now());
        let keyboard = match &mut self.streaming {
            Some(keyboard) => keyboard,
            None => self.streaming.insert(Self::open()?),
        };
        let result = keyboard.send_frame(frame);
        if result.is_err() {
            // Talvez o cabo tenha saído: o próximo quadro abre de novo.
            self.streaming = None;
        }
        result.map(|_| ())
    }

    fn stop_frames(&mut self) {
        if let Some(keyboard) = &mut self.streaming {
            keyboard.stop_frames();
        }
    }

    fn holds_leds(&mut self) -> bool {
        let holds = self
            .last_frame
            .is_some_and(|at| at.elapsed() < DIRECT_RELEASE_TIME);
        if !holds {
            self.streaming = None;
        }
        holds
    }

    fn revision(&mut self) -> Option<Revision> {
        DeviceNode::locate()
            .ok()
            .map(|node| node.revision().clone())
    }
}

/// Atende os eventos até que todos os remetentes sejam descartados.
fn serve(
    events: &Receiver<Event>,
    device: &mut impl Device,
    reactor: &mut impl Reactor,
    writes: &AtomicUsize,
    on_status: impl Fn(Status),
    on_frame: impl Fn(Option<Frame>),
) {
    let mut connection = Connection::Disconnected;
    // Gravação esperando o modo direto soltar os LEDs, e quantos pedidos ela junta.
    let mut deferred: Option<(Change, usize)> = None;
    let mut sending = false;
    let mut next_tick = Instant::now();
    let mut frame_retry: Option<Instant> = None;
    let mut queued: Option<Event> = None;
    let mut revision: Option<Revision> = None;
    let mut states = States::default();
    loop {
        let first = match queued.take() {
            Some(event) => Some(event),
            None => {
                let wait = if reactor.is_running() {
                    Some(next_tick.saturating_duration_since(Instant::now()))
                } else if deferred.is_some() || sending {
                    Some(RELEASE_POLL)
                } else {
                    None
                };
                match wait {
                    None => match events.recv() {
                        Ok(event) => Some(event),
                        Err(_) => return,
                    },
                    Some(wait) => match events.recv_timeout(wait) {
                        Ok(event) => Some(event),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => return,
                    },
                }
            }
        };
        let had_events = first.is_some();

        // Junta o que se acumulou enquanto o teclado estava ocupado.
        let mut announce = false;
        let mut check_frames = false;
        let mut change: Option<Change> = None;
        let mut finished = None;
        let mut requests = 0;
        for event in first.into_iter().chain(events.try_iter()) {
            match event {
                Event::Connection(new) => {
                    connection = new;
                    announce = true;
                    change = None;
                    // Ajustes pedidos antes da reconexão eram para o estado anterior.
                    if let Some((_, count)) = deferred.take() {
                        writes.fetch_sub(count, Ordering::SeqCst);
                    }
                    check_frames = true;
                }
                Event::Retry => {
                    announce = true;
                    check_frames = true;
                }
                Event::Refresh => check_frames = true,
                Event::Apply(new) => {
                    requests += 1;
                    change = Some(change.unwrap_or_default().then(new));
                }
                Event::Finish(done) => finished = Some(done),
                Event::Reaction(settings) => reactor.configure(settings),
                Event::Accent(accent) => reactor.set_accent(accent),
                Event::Sleep(asleep) => reactor.set_asleep(asleep),
            }
        }

        if check_frames {
            let cable = connection == Connection::Cable;
            let found = cable.then(|| device.revision()).flatten();
            // Sem suporte, a reação nem começa: senão ela bloquearia os ajustes.
            reactor.set_cable(found.as_ref().is_some_and(|found| found.features.direct));
            let changed = found != revision;
            revision = found;
            if cable && (announce || changed) {
                on_status(Status::Revision(revision.clone()));
            }
        }
        if connection == Connection::Cable {
            if announce {
                on_status(Status::Reading);
            }
            if let Some(change) = change {
                if sending {
                    // A reação está com os LEDs: nada é gravado. O pedido deixa de
                    // estar pendente antes do aviso.
                    writes.fetch_sub(requests, Ordering::SeqCst);
                    requests = 0;
                    on_status(Status::ApplyFailed(Error::DirectModeActive));
                } else {
                    let (earlier, count) = deferred.take().unwrap_or_default();
                    deferred = Some((earlier.then(change), count + requests));
                    requests = 0;
                }
            }
        }
        // Gravados, recusados ou descartados, esses pedidos já não estão pendentes.
        writes.fetch_sub(requests, Ordering::SeqCst);

        if let Some(done) = finished {
            device.stop_frames();
            finish_deferred(device, &mut deferred, connection, writes, &on_status);
            let _ = done.send(());
            return;
        }
        if connection != Connection::Cable
            && let Some((_, count)) = deferred.take()
        {
            writes.fetch_sub(count, Ordering::SeqCst);
        }
        if !sending && deferred.is_some() && !device.holds_leds() {
            apply_deferred(device, &mut deferred, writes, &on_status);
        }

        // Com mais pedidos na fila, o estado de agora já estaria desatualizado.
        queued = events.try_recv().ok();
        if queued.is_none() && had_events && !device.holds_leds() {
            let mut found = States::default();
            let current = status(connection, || {
                let (lighting, states) = device.read()?;
                found = states;
                Ok(lighting)
            });
            if found != states {
                states = found;
                on_status(Status::States(states));
            }
            on_status(current);
        }

        // A leitura ao conectar vem antes do primeiro quadro.
        let now = Instant::now();
        if reactor.is_running() && now >= next_tick && queued.is_none() {
            next_tick = now + FRAME_INTERVAL;
            let frame = reactor
                .tick(now)
                .filter(|_| connection == Connection::Cable);
            match frame {
                Some(frame) if frame_retry.is_none_or(|at| now >= at) => {
                    sending = true;
                    frame_retry = device
                        .send_frame(&frame.direct())
                        .err()
                        .map(|_| now + FRAME_RETRY);
                    on_frame(Some(frame.preview()));
                }
                Some(_) => {}
                None => {
                    if sending {
                        device.stop_frames();
                        on_frame(None);
                    }
                    sending = false;
                }
            }
        } else if !reactor.is_running() && sending {
            device.stop_frames();
            on_frame(None);
            sending = false;
        }
    }
}

/// Aplica a gravação adiada, agora que os LEDs foram soltos.
fn apply_deferred(
    device: &mut impl Device,
    deferred: &mut Option<(Change, usize)>,
    writes: &AtomicUsize,
    on_status: &impl Fn(Status),
) {
    if let Some((change, count)) = deferred.take() {
        if let Err(error) = device.apply(&change) {
            on_status(Status::ApplyFailed(error));
        }
        writes.fetch_sub(count, Ordering::SeqCst);
    }
}

/// Ao encerrar, espera o modo direto soltar os LEDs para gravar o que ficou.
fn finish_deferred(
    device: &mut impl Device,
    deferred: &mut Option<(Change, usize)>,
    connection: Connection,
    writes: &AtomicUsize,
    on_status: &impl Fn(Status),
) {
    let Some((_, count)) = deferred else {
        return;
    };
    if connection != Connection::Cable {
        writes.fetch_sub(*count, Ordering::SeqCst);
        *deferred = None;
        return;
    }
    let deadline = Instant::now() + FINISH_TIMEOUT;
    while device.holds_leds() && Instant::now() < deadline {
        thread::sleep(RELEASE_POLL);
    }
    apply_deferred(device, deferred, writes, on_status);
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
            Err(Error::NodeMissing(_)) => Status::NoDeviceAccess,
            Err(Error::NotFound) => Status::Disconnected,
            Err(Error::Unrecognized(mismatch)) => Status::Unrecognized(mismatch),
            Err(error) => Status::Failed(error),
        },
    }
}

/// Repete só enquanto faltar acesso: ao conectar o cabo, o nó e a permissão dele
/// podem demorar um instante.
fn retry<T>(interval: Duration, mut action: impl FnMut() -> Result<T, Error>) -> Result<T, Error> {
    for _ in 1..OPEN_ATTEMPTS {
        match action() {
            Err(Error::PermissionDenied(_) | Error::NodeMissing(_)) => thread::sleep(interval),
            result => return result,
        }
    }
    action()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use std::sync::atomic::AtomicBool;

    use gf75_core::{Activation, Features, Mode, Settings};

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

    fn revision(known: bool) -> Revision {
        Revision {
            usb: Some("1100".into()),
            known,
            features: Features {
                effects: known,
                direct: known,
            },
        }
    }

    /// Avisos de uma conexão pelo cabo, com a leitura.
    fn connected(known: bool) -> [Status; 3] {
        [
            Status::Revision(Some(revision(known))),
            Status::Reading,
            Status::Ready(LIGHTING),
        ]
    }

    fn denied() -> Error {
        Error::PermissionDenied("/dev/hidraw1".into())
    }

    fn missing() -> Error {
        Error::NodeMissing("/dev/hidraw1".into())
    }

    #[derive(Default)]
    struct Fake {
        reads: usize,
        applied: Vec<Change>,
        fail: bool,
        /// Ordem das operações no teclado.
        log: Vec<&'static str>,
        frames: usize,
        /// Se o modo direto ainda segura os LEDs, controlado pelo teste.
        holding: Arc<AtomicBool>,
        /// Revisão em que a reação não foi testada.
        untested: bool,
        states: States,
        /// Avisa o teste de cada operação, para ele esperar sem pausas fixas.
        signal: Option<Sender<&'static str>>,
    }

    impl Fake {
        fn note(&mut self, operation: &'static str) {
            self.log.push(operation);
            if let Some(signal) = &self.signal {
                let _ = signal.send(operation);
            }
        }
    }

    impl Device for Fake {
        fn read(&mut self) -> Result<(Lighting, States), Error> {
            self.reads += 1;
            self.note("read");
            Ok((LIGHTING, self.states))
        }

        fn apply(&mut self, change: &Change) -> Result<(), Error> {
            self.applied.push(*change);
            self.note("apply");
            if self.fail {
                return Err(Error::Hid("falha".into()));
            }
            Ok(())
        }

        fn send_frame(&mut self, _: &DirectFrame) -> Result<(), Error> {
            self.frames += 1;
            self.note("frame");
            Ok(())
        }

        fn stop_frames(&mut self) {
            self.note("stop");
        }

        fn holds_leds(&mut self) -> bool {
            self.holding.load(Ordering::SeqCst)
        }

        fn revision(&mut self) -> Option<Revision> {
            Some(revision(!self.untested))
        }
    }

    /// Reação que envia quadros sempre que ligada, com o cabo e acordada.
    #[derive(Default)]
    struct FakeReactor {
        on: bool,
        cable: bool,
        asleep: bool,
        accent: Option<Rgb>,
    }

    impl FakeReactor {
        fn on() -> Self {
            Self {
                on: true,
                ..Self::default()
            }
        }
    }

    impl Reactor for FakeReactor {
        fn configure(&mut self, settings: ReactionSettings) {
            self.on = settings.activation.is_enabled();
        }

        fn set_accent(&mut self, accent: Rgb) {
            self.accent = Some(accent);
        }

        fn set_cable(&mut self, cable: bool) {
            self.cable = cable;
        }

        fn set_asleep(&mut self, asleep: bool) {
            self.asleep = asleep;
        }

        fn is_running(&self) -> bool {
            self.on && self.cable && !self.asleep
        }

        fn tick(&mut self, _: Instant) -> Option<ReactionFrame> {
            let mut reaction = gf75_core::Reaction::new(
                &Layout::f75(),
                gf75_core::ColorSource::System,
                self.accent.unwrap_or(BLUE),
            );
            self.is_running()
                .then(|| reaction.frame(&gf75_core::Levels::default(), Duration::ZERO))
        }
    }

    /// Entrega todos os eventos de uma vez, como se tivessem se acumulado.
    fn run(device: &mut Fake, batch: Vec<Event>) -> Vec<Status> {
        run_with(device, &mut FakeReactor::default(), batch)
    }

    fn run_with(device: &mut Fake, reactor: &mut FakeReactor, batch: Vec<Event>) -> Vec<Status> {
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
        serve(
            &events,
            device,
            reactor,
            &writes,
            |status| statuses.borrow_mut().push(status),
            |_| {},
        );
        assert_eq!(writes.into_inner(), 0, "pedido de gravação ainda pendente");
        statuses.into_inner()
    }

    /// Worker numa thread, para conversar com ele passo a passo.
    struct Live {
        worker: Worker,
        operations: Receiver<&'static str>,
        statuses: Receiver<Status>,
        /// Se cada aviso à prévia trazia um quadro.
        previews: Receiver<bool>,
        holding: Arc<AtomicBool>,
        serving: thread::JoinHandle<Fake>,
    }

    impl Live {
        fn start(mut reactor: FakeReactor) -> Self {
            let (events, received) = mpsc::channel();
            let (signal, operations) = mpsc::channel();
            let (report, statuses) = mpsc::channel();
            let (frames, previews) = mpsc::channel();
            let holding = Arc::new(AtomicBool::new(false));
            let writes = Arc::new(AtomicUsize::new(0));
            let mut device = Fake {
                holding: holding.clone(),
                signal: Some(signal),
                ..Fake::default()
            };
            let pending = writes.clone();
            let serving = thread::spawn(move || {
                serve(
                    &received,
                    &mut device,
                    &mut reactor,
                    &pending,
                    |status| {
                        let _ = report.send(status);
                    },
                    |frame| {
                        let _ = frames.send(frame.is_some());
                    },
                );
                device
            });
            Self {
                worker: Worker { events, writes },
                operations,
                statuses,
                previews,
                holding,
                serving,
            }
        }

        fn send(&self, event: Event) {
            self.worker.events.send(event).unwrap();
        }

        /// Espera a operação, ignorando as outras.
        fn expect(&self, operation: &str) {
            loop {
                let seen = self
                    .operations
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap_or_else(|_| panic!("sem a operação {operation}"));
                if seen == operation {
                    return;
                }
            }
        }

        fn expect_status(&self, expected: &Status) {
            loop {
                let seen = self
                    .statuses
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap_or_else(|_| panic!("sem o status {expected:?}"));
                if &seen == expected {
                    return;
                }
            }
        }

        fn expect_next(&self, expected: &Status) {
            let seen = self.statuses.recv_timeout(Duration::from_secs(5));
            assert_eq!(seen.as_ref(), Ok(expected));
        }

        fn stop(self) -> Fake {
            drop(self.worker);
            self.serving.join().unwrap()
        }
    }

    fn reaction(activation: Activation) -> Event {
        Event::Reaction(ReactionSettings {
            activation,
            ..ReactionSettings::default()
        })
    }

    #[test]
    fn revisao_nao_testada_aplica_ajustes_sem_iniciar_a_reacao() {
        let mut device = Fake {
            untested: true,
            ..Fake::default()
        };
        let mut reactor = FakeReactor::on();
        let statuses = run_with(
            &mut device,
            &mut reactor,
            vec![
                Event::Connection(Connection::Cable),
                Event::Refresh,
                Event::Apply(COLOR),
            ],
        );
        assert!(!reactor.is_running());
        assert_eq!(device.frames, 0);
        assert_eq!(device.applied, [COLOR]);
        assert_eq!(statuses, connected(false));
    }

    #[test]
    fn os_estados_sao_avisados_antes_da_situacao_e_so_ao_mudar() {
        let states = States {
            win_locked: Some(true),
            ..States::default()
        };
        let mut device = Fake {
            states,
            ..Fake::default()
        };
        let [revision, reading, ready] = connected(true);
        let statuses = run(&mut device, vec![Event::Connection(Connection::Cable)]);
        assert_eq!(statuses, [revision, reading, Status::States(states), ready]);
        assert_eq!(device.reads, 1);
    }

    #[test]
    fn a_revisao_so_e_avisada_de_novo_ao_reconectar() {
        let live = Live::start(FakeReactor::default());
        live.send(Event::Connection(Connection::Cable));
        for expected in connected(true) {
            live.expect_next(&expected);
        }
        live.send(Event::Refresh);
        live.expect_next(&Status::Ready(LIGHTING));
        live.send(Event::Connection(Connection::Bluetooth));
        live.expect_next(&Status::Bluetooth);
        live.send(Event::Connection(Connection::Cable));
        live.expect_next(&Status::Revision(Some(revision(true))));
        live.stop();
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
            serve(
                &received,
                &mut Fake::default(),
                &mut FakeReactor::default(),
                &writes,
                |_| {},
                |_| {},
            );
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
        assert_eq!(statuses, connected(true));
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
                Status::Revision(Some(revision(true))),
                Status::Reading,
                Status::ApplyFailed(Error::Hid("falha".into())),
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
            (missing(), Status::NoDeviceAccess),
            (Error::NotFound, Status::Disconnected),
            (
                Error::Unrecognized(Mismatch::Descriptor),
                Status::Unrecognized(Mismatch::Descriptor),
            ),
            (Error::Ambiguous(2), Status::Failed(Error::Ambiguous(2))),
        ] {
            assert_eq!(status(Connection::Cable, || Err(error)), expected);
        }
    }

    #[test]
    fn insiste_so_enquanto_falta_acesso() {
        let mut calls = 0;
        let result = retry(Duration::ZERO, || {
            calls += 1;
            if calls < 3 { Err(denied()) } else { Ok(calls) }
        });
        assert_eq!(result, Ok(3));

        for error in [denied(), missing()] {
            let mut calls = 0;
            let result = retry(Duration::ZERO, || {
                calls += 1;
                Err::<(), _>(error.clone())
            });
            assert_eq!((result, calls), (Err(error), OPEN_ATTEMPTS));
        }

        // Desconectado no meio: o nó some um instante antes do teclado.
        let mut calls = 0;
        let result = retry(Duration::ZERO, || {
            calls += 1;
            Err::<(), _>(if calls < 2 {
                missing()
            } else {
                Error::NotFound
            })
        });
        assert_eq!((result, calls), (Err(Error::NotFound), 2));

        let mut calls = 0;
        let result = retry(Duration::ZERO, || {
            calls += 1;
            Err::<(), _>(Error::NotFound)
        });
        assert_eq!((result, calls), (Err(Error::NotFound), 1));
    }

    #[test]
    fn reacao_le_o_teclado_antes_do_primeiro_quadro() {
        let mut device = Fake::default();
        let statuses = run_with(
            &mut device,
            &mut FakeReactor::on(),
            vec![Event::Connection(Connection::Cable)],
        );
        assert_eq!(statuses, connected(true));
        assert_eq!(device.log, ["read", "frame"]);
    }

    #[test]
    fn reacao_so_envia_pelo_cabo_e_acordado() {
        for connection in [
            Connection::Disconnected,
            Connection::Receiver,
            Connection::Bluetooth,
        ] {
            let mut device = Fake::default();
            run_with(
                &mut device,
                &mut FakeReactor::on(),
                vec![Event::Connection(connection)],
            );
            assert_eq!(device.frames, 0, "{connection:?}");
        }

        let mut device = Fake::default();
        run_with(
            &mut device,
            &mut FakeReactor::on(),
            vec![Event::Connection(Connection::Cable), Event::Sleep(true)],
        );
        assert_eq!(device.frames, 0, "suspendendo");
    }

    #[test]
    fn recusa_gravar_enquanto_a_reacao_envia_quadros() {
        let live = Live::start(FakeReactor::on());
        live.send(Event::Connection(Connection::Cable));
        live.expect("frame");
        live.holding.store(true, Ordering::SeqCst);

        live.worker.apply(COLOR);
        live.expect_status(&Status::ApplyFailed(Error::DirectModeActive));
        assert!(!live.worker.is_writing());
        let device = live.stop();
        assert_eq!(device.applied, []);
    }

    #[test]
    fn grava_depois_que_o_modo_direto_solta_os_leds() {
        let live = Live::start(FakeReactor::on());
        live.send(Event::Connection(Connection::Cable));
        live.expect("frame");
        live.holding.store(true, Ordering::SeqCst);

        // A reação foi desligada, mas o teclado ainda está no modo direto.
        live.send(reaction(Activation::Off));
        live.expect("stop");
        live.worker.apply(COLOR);
        assert!(live.worker.is_writing(), "a gravação espera");

        live.holding.store(false, Ordering::SeqCst);
        live.expect("apply");
        let writes = live.worker.writes.clone();
        let device = live.stop();
        assert_eq!(device.applied, [COLOR]);
        assert_eq!(writes.load(Ordering::SeqCst), 0);
        assert!(
            device.log.iter().rposition(|op| *op == "frame")
                < device.log.iter().position(|op| *op == "apply")
        );
    }

    #[test]
    fn suspender_para_os_quadros_e_voltar_retoma() {
        let live = Live::start(FakeReactor::on());
        live.send(Event::Connection(Connection::Cable));
        live.expect("frame");

        live.send(Event::Sleep(true));
        live.expect("stop");
        live.send(Event::Sleep(false));
        live.expect("frame");

        // A prévia recebe os quadros e o aviso de que pararam.
        let previews: Vec<bool> = live.previews.try_iter().collect();
        assert!(previews.contains(&true));
        assert!(previews.contains(&false), "{previews:?}");

        // Desconectar também para; reconectar retoma, com uma nova leitura antes.
        live.send(Event::Connection(Connection::Disconnected));
        live.expect("stop");
        live.send(Event::Connection(Connection::Cable));
        live.expect("read");
        live.expect("frame");
        live.stop();
    }

    #[test]
    fn cor_de_destaque_vai_para_a_reacao() {
        let mut device = Fake::default();
        let mut reactor = FakeReactor::default();
        run_with(
            &mut device,
            &mut reactor,
            vec![
                Event::Accent(Rgb::new(1, 2, 3)),
                reaction(Activation::Always),
            ],
        );
        assert_eq!(reactor.accent, Some(Rgb::new(1, 2, 3)));
        assert!(reactor.on);
        assert_eq!(device.applied, [], "a cor não é gravada");
    }

    #[test]
    fn encerrar_para_os_quadros_sem_esperar() {
        let (done, finished) = mpsc::channel();
        let mut device = Fake::default();
        run_with(
            &mut device,
            &mut FakeReactor::on(),
            vec![Event::Connection(Connection::Cable), Event::Finish(done)],
        );
        assert_eq!(device.log, ["stop"]);
        assert_eq!(finished.try_recv(), Ok(()));
    }
}
