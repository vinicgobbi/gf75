// SPDX-License-Identifier: GPL-3.0-or-later

//! Decide se há mídia tocando, sem confiar só no `PlaybackStatus` (issue #41).
//!
//! Navegadores costumam continuar informando `Playing` depois que a mídia parou.
//! Por isso um player em `Playing` é só candidato: a reprodução se confirma pelo
//! áudio do monitor ou pela `Position` andando, e é suspensa quando a `Position`
//! para, quando o stream do app some ou depois de um tempo em silêncio. O tempo
//! entra por parâmetro, então tudo aqui é testável sem relógio real.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Silêncio que suspende a reação no modo por mídia.
pub const DEFAULT_SILENCE_TIMEOUT: Duration = Duration::from_secs(10);
/// Intervalo entre as leituras da `Position`.
pub const POSITION_INTERVAL: Duration = Duration::from_secs(1);
/// Áudio contínuo que confirma um candidato.
const AUDIO_CONFIRMATION: Duration = Duration::from_millis(500);
/// Leituras seguidas da `Position` sem avanço que suspendem o player.
const STALLED_READS: u8 = 3;
/// Avanço mínimo da `Position` entre duas leituras para contar como andando. Fica
/// bem abaixo do intervalo, mas acima de arredondamentos dos players.
const MIN_ADVANCE: Duration = Duration::from_millis(100);

/// Estado informado pelo player em `PlaybackStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    Stopped,
}

impl PlaybackStatus {
    /// Interpreta o valor do MPRIS. Valores fora da especificação contam como parado.
    pub fn parse(value: &str) -> Self {
        match value {
            "Playing" => Self::Playing,
            "Paused" => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

/// O que aconteceu com um player. `player` é o nome MPRIS no barramento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaEvent {
    /// O player apareceu no barramento (ou já estava lá ao iniciar).
    Appeared {
        player: String,
        pid: Option<u32>,
    },
    Vanished {
        player: String,
    },
    Status {
        player: String,
        status: PlaybackStatus,
    },
    /// Mudou a faixa (`Metadata`), sinal de atividade do player.
    TrackChanged {
        player: String,
    },
    /// O usuário pulou para outro ponto da mídia.
    Seeked {
        player: String,
        position: Duration,
    },
    /// Leitura da `Position`. `None` quando o player não informa a posição.
    Position {
        player: String,
        position: Option<Duration>,
    },
    /// O stream de áudio do app apareceu ou sumiu no PipeWire.
    Stream {
        player: String,
        present: bool,
    },
}

/// Conclusão sobre a mídia, somando todos os players.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaState {
    /// Nenhum player tocando de verdade.
    Stopped,
    /// Algum player diz que está tocando, mas ainda falta confirmar.
    Candidate,
    /// Mídia tocando: a reação deve ficar ativa.
    Playing,
}

/// Por que um player em `Playing` deixou de contar como tocando.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Suspension {
    /// A `Position` parou de andar.
    Stalled,
    /// Silêncio no monitor pelo tempo configurado.
    Silence,
    /// O stream de áudio do app sumiu do PipeWire.
    StreamGone,
}

/// Situação de um player, para diagnóstico.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerPhase {
    /// `Paused` ou `Stopped`.
    Idle,
    Candidate,
    Playing,
    Suspended(Suspension),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    /// Desde quando o player é candidato.
    Candidate(Instant),
    /// Desde quando a reprodução está confirmada.
    Playing(Instant),
    Suspended(Suspension),
}

#[derive(Debug, Default)]
struct Position {
    /// Última leitura e quando foi feita.
    last: Option<(Duration, Instant)>,
    /// `Some(false)` quando o player não informa a posição.
    supported: Option<bool>,
    stalled: u8,
}

#[derive(Debug)]
struct Player {
    pid: Option<u32>,
    phase: Phase,
    position: Position,
    /// Presença do stream do app. `None` enquanto não se sabe.
    stream: Option<bool>,
}

impl Player {
    fn new(pid: Option<u32>) -> Self {
        Self {
            pid,
            phase: Phase::Idle,
            position: Position::default(),
            stream: None,
        }
    }

    fn reports_playing(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// Volta a candidato se estava suspenso pelo motivo aceito.
    fn resume(&mut self, now: Instant, accepts: impl Fn(Suspension) -> bool) {
        if let Phase::Suspended(reason) = self.phase
            && accepts(reason)
        {
            self.phase = Phase::Candidate(now);
        }
    }

    fn suspend(&mut self, reason: Suspension) {
        if matches!(self.phase, Phase::Candidate(_) | Phase::Playing(_)) {
            self.phase = Phase::Suspended(reason);
        }
    }

    fn confirm(&mut self, now: Instant) {
        if let Phase::Candidate(_) = self.phase {
            self.phase = Phase::Playing(now);
        }
    }
}

/// Máquina de estados que junta os eventos MPRIS, o stream e o nível do áudio.
#[derive(Debug)]
pub struct MediaDetector {
    players: BTreeMap<String, Player>,
    silence_timeout: Duration,
    /// Desde quando o áudio está acima do limiar, sem interrupção.
    audible_since: Option<Instant>,
    /// Desde quando o áudio está em silêncio, sem interrupção.
    silent_since: Option<Instant>,
}

impl Default for MediaDetector {
    fn default() -> Self {
        Self::new(DEFAULT_SILENCE_TIMEOUT)
    }
}

impl MediaDetector {
    pub fn new(silence_timeout: Duration) -> Self {
        Self {
            players: BTreeMap::new(),
            silence_timeout,
            audible_since: None,
            silent_since: None,
        }
    }

    pub fn set_silence_timeout(&mut self, timeout: Duration) {
        self.silence_timeout = timeout;
    }

    pub fn silence_timeout(&self) -> Duration {
        self.silence_timeout
    }

    pub fn handle(&mut self, event: MediaEvent, now: Instant) {
        match event {
            MediaEvent::Appeared { player, pid } => {
                self.players
                    .entry(player)
                    .and_modify(|known| known.pid = pid.or(known.pid))
                    .or_insert_with(|| Player::new(pid));
            }
            MediaEvent::Vanished { player } => {
                self.players.remove(&player);
            }
            MediaEvent::Status { player, status } => {
                let player = self.player(player);
                match status {
                    PlaybackStatus::Playing => match player.phase {
                        Phase::Idle => {
                            player.phase = Phase::Candidate(now);
                            player.position = Position {
                                supported: player.position.supported,
                                ..Position::default()
                            };
                        }
                        // Repetir `Playing` é atividade do player.
                        _ => player.resume(now, |_| true),
                    },
                    PlaybackStatus::Paused | PlaybackStatus::Stopped => {
                        player.phase = Phase::Idle;
                        player.position.stalled = 0;
                    }
                }
            }
            MediaEvent::TrackChanged { player } => {
                self.player(player).resume(now, |_| true);
            }
            MediaEvent::Seeked { player, position } => {
                let player = self.player(player);
                player.position.last = Some((position, now));
                player.position.stalled = 0;
                player.resume(now, |_| true);
            }
            MediaEvent::Position { player, position } => {
                Self::read_position(self.player(player), position, now);
            }
            MediaEvent::Stream { player, present } => {
                let player = self.player(player);
                let seen = player.stream == Some(true);
                player.stream = Some(present);
                if present {
                    player.resume(now, |_| true);
                } else if seen {
                    // Só conta o sumiço de um stream que já foi visto: sem isso, um
                    // app cujo stream não se identifica nunca seria confirmado.
                    player.suspend(Suspension::StreamGone);
                }
            }
        }
        self.update(now);
    }

    /// Informa o nível do áudio de saída. `silent` vem de [`crate::Levels`].
    pub fn audio(&mut self, silent: bool, now: Instant) {
        if silent {
            self.audible_since = None;
            self.silent_since.get_or_insert(now);
        } else {
            self.silent_since = None;
            if self.audible_since.is_none() {
                self.audible_since = Some(now);
                for player in self.players.values_mut() {
                    player.resume(now, |reason| reason == Suspension::Silence);
                }
            }
        }
        self.update(now);
    }

    /// A captura foi fechada: o nível do áudio deixa de ser conhecido.
    pub fn audio_stopped(&mut self, now: Instant) {
        self.audible_since = None;
        self.silent_since = None;
        self.update(now);
    }

    /// Avança o relógio sem evento novo, para os prazos de silêncio.
    pub fn tick(&mut self, now: Instant) {
        self.update(now);
    }

    pub fn state(&self) -> MediaState {
        let phases = || self.players.values().map(|player| player.phase);
        if phases().any(|phase| matches!(phase, Phase::Playing(_))) {
            MediaState::Playing
        } else if phases().any(|phase| matches!(phase, Phase::Candidate(_))) {
            MediaState::Candidate
        } else {
            MediaState::Stopped
        }
    }

    /// Se o áudio precisa ser capturado: para confirmar candidatos, acompanhar a
    /// reprodução e perceber a volta do som depois de um silêncio. Players parados
    /// pela `Position` ou pelo stream não mantêm a captura aberta.
    pub fn needs_audio(&self) -> bool {
        self.players.values().any(|player| {
            matches!(
                player.phase,
                Phase::Candidate(_) | Phase::Playing(_) | Phase::Suspended(Suspension::Silence)
            )
        })
    }

    /// Players cuja `Position` deve ser lida a cada [`POSITION_INTERVAL`]: os que
    /// dizem estar tocando e não avisaram que não informam a posição.
    pub fn position_wanted(&self) -> impl Iterator<Item = &str> {
        self.players
            .iter()
            .filter(|(_, player)| {
                player.reports_playing() && player.position.supported != Some(false)
            })
            .map(|(name, _)| name.as_str())
    }

    /// Players conhecidos e a situação de cada um.
    pub fn players(&self) -> impl Iterator<Item = (&str, PlayerPhase, Option<u32>)> {
        self.players.iter().map(|(name, player)| {
            let phase = match player.phase {
                Phase::Idle => PlayerPhase::Idle,
                Phase::Candidate(_) => PlayerPhase::Candidate,
                Phase::Playing(_) => PlayerPhase::Playing,
                Phase::Suspended(reason) => PlayerPhase::Suspended(reason),
            };
            (name.as_str(), phase, player.pid)
        })
    }

    fn player(&mut self, name: String) -> &mut Player {
        self.players
            .entry(name)
            .or_insert_with(|| Player::new(None))
    }

    fn read_position(player: &mut Player, position: Option<Duration>, now: Instant) {
        let Some(position) = position else {
            player.position.supported = Some(false);
            player.position.last = None;
            return;
        };
        player.position.supported = Some(true);
        let previous = player.position.last.replace((position, now));
        let Some((before, _)) = previous else {
            return;
        };
        if position >= before + MIN_ADVANCE {
            player.position.stalled = 0;
            player.resume(now, |reason| reason == Suspension::Stalled);
            player.confirm(now);
        } else if position >= before {
            player.position.stalled = player.position.stalled.saturating_add(1);
            if player.position.stalled >= STALLED_READS {
                player.suspend(Suspension::Stalled);
            }
        } else {
            // Voltou sem `Seeked`: troca de faixa ou seek não anunciado.
            player.position.stalled = 0;
        }
    }

    fn update(&mut self, now: Instant) {
        if let Some(since) = self.audible_since
            && now.duration_since(since) >= AUDIO_CONFIRMATION
        {
            for player in self.players.values_mut() {
                player.confirm(now);
            }
        }
        if let Some(silent_since) = self.silent_since {
            for player in self.players.values_mut() {
                let (Phase::Candidate(since) | Phase::Playing(since)) = player.phase else {
                    continue;
                };
                if now.duration_since(silent_since.max(since)) >= self.silence_timeout {
                    player.suspend(Suspension::Silence);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIREFOX: &str = "org.mpris.MediaPlayer2.firefox.instance_1_42";
    const SPOTIFY: &str = "org.mpris.MediaPlayer2.spotify";

    struct Clock {
        start: Instant,
    }

    impl Clock {
        fn new() -> Self {
            Self {
                start: Instant::now(),
            }
        }

        fn at(&self, millis: u64) -> Instant {
            self.start + Duration::from_millis(millis)
        }
    }

    fn status(player: &str, status: PlaybackStatus) -> MediaEvent {
        MediaEvent::Status {
            player: player.to_owned(),
            status,
        }
    }

    fn position(player: &str, millis: u64) -> MediaEvent {
        MediaEvent::Position {
            player: player.to_owned(),
            position: Some(Duration::from_millis(millis)),
        }
    }

    fn phase(detector: &MediaDetector, name: &str) -> PlayerPhase {
        detector
            .players()
            .find(|(player, ..)| *player == name)
            .map(|(_, phase, _)| phase)
            .expect("player conhecido")
    }

    /// Áudio de `from` a `to` (ms), uma leitura a cada 100 ms, como o analisador.
    fn audio(detector: &mut MediaDetector, clock: &Clock, silent: bool, from: u64, to: u64) {
        for millis in (from..=to).step_by(100) {
            detector.audio(silent, clock.at(millis));
        }
    }

    #[test]
    fn playing_sozinho_e_so_candidato() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        detector.handle(status(FIREFOX, PlaybackStatus::Playing), clock.at(0));

        assert_eq!(detector.state(), MediaState::Candidate);
        assert!(detector.needs_audio());
        assert_eq!(detector.position_wanted().collect::<Vec<_>>(), [FIREFOX]);
    }

    #[test]
    fn audio_confirma_depois_de_meio_segundo() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        detector.handle(status(SPOTIFY, PlaybackStatus::Playing), clock.at(0));

        audio(&mut detector, &clock, false, 100, 500);
        assert_eq!(detector.state(), MediaState::Candidate);
        detector.audio(false, clock.at(600));
        assert_eq!(detector.state(), MediaState::Playing);
    }

    #[test]
    fn audio_interrompido_nao_confirma() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        detector.handle(status(SPOTIFY, PlaybackStatus::Playing), clock.at(0));

        for millis in (0..2000).step_by(100) {
            // Som a cada 300 ms, nunca 500 ms seguidos.
            detector.audio(millis % 300 != 0, clock.at(millis));
        }
        assert_eq!(detector.state(), MediaState::Candidate);
    }

    #[test]
    fn position_andando_confirma() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        detector.handle(status(SPOTIFY, PlaybackStatus::Playing), clock.at(0));

        detector.handle(position(SPOTIFY, 10_000), clock.at(1000));
        assert_eq!(detector.state(), MediaState::Candidate);
        detector.handle(position(SPOTIFY, 11_000), clock.at(2000));
        assert_eq!(detector.state(), MediaState::Playing);
    }

    #[test]
    fn navegador_travado_em_playing_e_suspenso() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        detector.handle(status(FIREFOX, PlaybackStatus::Playing), clock.at(0));
        audio(&mut detector, &clock, false, 0, 5000);
        detector.handle(position(FIREFOX, 60_000), clock.at(1000));
        detector.handle(position(FIREFOX, 61_000), clock.at(2000));
        assert_eq!(detector.state(), MediaState::Playing);

        // O vídeo foi pausado na página, mas o navegador continua em `Playing`.
        for (read, millis) in (6000..=9000).step_by(1000).enumerate() {
            detector.handle(position(FIREFOX, 64_000), clock.at(millis));
            detector.audio(true, clock.at(millis));
            let expected = if read < 3 {
                PlayerPhase::Playing
            } else {
                PlayerPhase::Suspended(Suspension::Stalled)
            };
            assert_eq!(phase(&detector, FIREFOX), expected, "leitura {read}");
        }
        assert_eq!(detector.state(), MediaState::Stopped);
        assert!(!detector.needs_audio());
        // Continua lendo a posição para perceber a volta.
        assert_eq!(detector.position_wanted().count(), 1);

        detector.handle(position(FIREFOX, 65_000), clock.at(10_000));
        assert_eq!(detector.state(), MediaState::Playing);
    }

    #[test]
    fn navegador_travado_sem_position_para_pelo_silencio() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        detector.handle(status(FIREFOX, PlaybackStatus::Playing), clock.at(0));
        detector.handle(
            MediaEvent::Position {
                player: FIREFOX.to_owned(),
                position: None,
            },
            clock.at(0),
        );
        audio(&mut detector, &clock, false, 0, 3000);
        assert_eq!(detector.state(), MediaState::Playing);
        assert_eq!(detector.position_wanted().count(), 0);

        audio(&mut detector, &clock, true, 3100, 13_000);
        assert_eq!(detector.state(), MediaState::Playing);
        detector.tick(clock.at(13_100));
        assert_eq!(
            phase(&detector, FIREFOX),
            PlayerPhase::Suspended(Suspension::Silence)
        );
        // A captura continua para perceber o som de volta.
        assert!(detector.needs_audio());

        audio(&mut detector, &clock, false, 20_000, 20_500);
        assert_eq!(detector.state(), MediaState::Playing);
    }

    #[test]
    fn candidato_que_nunca_toca_e_suspenso_pelo_silencio() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        // O app abriu com o navegador já travado em `Playing`.
        audio(&mut detector, &clock, true, 0, 30_000);
        detector.handle(status(FIREFOX, PlaybackStatus::Playing), clock.at(30_000));
        assert_eq!(detector.state(), MediaState::Candidate);

        detector.tick(clock.at(39_900));
        assert_eq!(detector.state(), MediaState::Candidate);
        detector.tick(clock.at(40_000));
        assert_eq!(
            phase(&detector, FIREFOX),
            PlayerPhase::Suspended(Suspension::Silence)
        );
    }

    #[test]
    fn passagem_silenciosa_nao_interrompe() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        detector.handle(status(SPOTIFY, PlaybackStatus::Playing), clock.at(0));
        audio(&mut detector, &clock, false, 0, 2000);

        audio(&mut detector, &clock, true, 2100, 11_000);
        assert_eq!(detector.state(), MediaState::Playing);
        audio(&mut detector, &clock, false, 11_100, 12_000);
        assert_eq!(detector.state(), MediaState::Playing);
    }

    #[test]
    fn tempo_de_silencio_e_configuravel() {
        let clock = Clock::new();
        let mut detector = MediaDetector::new(Duration::from_secs(3));
        assert_eq!(detector.silence_timeout(), Duration::from_secs(3));
        detector.handle(status(SPOTIFY, PlaybackStatus::Playing), clock.at(0));
        audio(&mut detector, &clock, false, 0, 1000);

        audio(&mut detector, &clock, true, 1100, 4000);
        assert_eq!(detector.state(), MediaState::Playing);
        detector.tick(clock.at(4100));
        assert_eq!(detector.state(), MediaState::Stopped);

        detector.set_silence_timeout(Duration::from_secs(20));
        audio(&mut detector, &clock, false, 5000, 6000);
        audio(&mut detector, &clock, true, 6100, 20_000);
        assert_eq!(detector.state(), MediaState::Playing);
    }

    #[test]
    fn player_sem_position_nao_conta_como_parado() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        detector.handle(status(SPOTIFY, PlaybackStatus::Playing), clock.at(0));
        audio(&mut detector, &clock, false, 0, 1000);

        for millis in (1000..=8000).step_by(1000) {
            detector.handle(
                MediaEvent::Position {
                    player: SPOTIFY.to_owned(),
                    position: None,
                },
                clock.at(millis),
            );
            detector.audio(false, clock.at(millis));
        }
        assert_eq!(detector.state(), MediaState::Playing);
        assert_eq!(detector.position_wanted().count(), 0);
    }

    #[test]
    fn seek_nao_conta_como_parada_e_retoma() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        detector.handle(status(FIREFOX, PlaybackStatus::Playing), clock.at(0));
        detector.handle(position(FIREFOX, 0), clock.at(0));
        detector.handle(position(FIREFOX, 1000), clock.at(1000));
        assert_eq!(detector.state(), MediaState::Playing);

        // Seek para trás e leituras seguintes andando: nada de parada.
        detector.handle(
            MediaEvent::Seeked {
                player: FIREFOX.to_owned(),
                position: Duration::from_millis(200),
            },
            clock.at(1500),
        );
        detector.handle(position(FIREFOX, 700), clock.at(2000));
        assert_eq!(detector.state(), MediaState::Playing);

        // Parado pela `Position` e então um seek do usuário: volta a candidato.
        for millis in [3000, 4000, 5000, 6000] {
            detector.handle(position(FIREFOX, 1700), clock.at(millis));
        }
        assert_eq!(
            phase(&detector, FIREFOX),
            PlayerPhase::Suspended(Suspension::Stalled)
        );
        detector.handle(
            MediaEvent::Seeked {
                player: FIREFOX.to_owned(),
                position: Duration::from_secs(90),
            },
            clock.at(6500),
        );
        assert_eq!(detector.state(), MediaState::Candidate);
        detector.handle(position(FIREFOX, 90_500), clock.at(7000));
        assert_eq!(detector.state(), MediaState::Playing);
    }

    #[test]
    fn position_voltando_sem_seek_nao_conta_como_parada() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        detector.handle(status(SPOTIFY, PlaybackStatus::Playing), clock.at(0));
        detector.handle(position(SPOTIFY, 100_000), clock.at(0));
        detector.handle(position(SPOTIFY, 101_000), clock.at(1000));
        // Faixa nova sem `Seeked`: a posição recomeça.
        for (index, millis) in [2000, 3000, 4000].into_iter().enumerate() {
            let at = [0, 100_000, 100_000][index];
            detector.handle(position(SPOTIFY, at), clock.at(millis));
        }
        assert_eq!(phase(&detector, SPOTIFY), PlayerPhase::Playing);
    }

    #[test]
    fn dois_players_sao_acompanhados_separadamente() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        detector.handle(status(FIREFOX, PlaybackStatus::Playing), clock.at(0));
        detector.handle(status(SPOTIFY, PlaybackStatus::Playing), clock.at(0));
        for (index, millis) in (0..=4000).step_by(1000).enumerate() {
            let index = index as u64;
            // O navegador está travado; o Spotify anda.
            detector.handle(position(FIREFOX, 30_000), clock.at(millis));
            detector.handle(position(SPOTIFY, 1000 * index), clock.at(millis));
        }
        assert_eq!(
            phase(&detector, FIREFOX),
            PlayerPhase::Suspended(Suspension::Stalled)
        );
        assert_eq!(phase(&detector, SPOTIFY), PlayerPhase::Playing);
        assert_eq!(detector.state(), MediaState::Playing);

        // O Spotify pausa: não sobra mídia tocando.
        detector.handle(status(SPOTIFY, PlaybackStatus::Paused), clock.at(4500));
        assert_eq!(detector.state(), MediaState::Stopped);
        assert_eq!(detector.position_wanted().collect::<Vec<_>>(), [FIREFOX]);

        // O Spotify sai do barramento.
        detector.handle(
            MediaEvent::Vanished {
                player: SPOTIFY.to_owned(),
            },
            clock.at(5000),
        );
        assert_eq!(detector.players().count(), 1);
    }

    #[test]
    fn stream_que_some_suspende_e_que_volta_retoma() {
        let clock = Clock::new();
        let mut detector = MediaDetector::default();
        let stream = |present| MediaEvent::Stream {
            player: FIREFOX.to_owned(),
            present,
        };
        detector.handle(status(FIREFOX, PlaybackStatus::Playing), clock.at(0));
        // Sem ter visto o stream, o sumiço não conta.
        detector.handle(stream(false), clock.at(0));
        assert_eq!(detector.state(), MediaState::Candidate);

        detector.handle(stream(true), clock.at(100));
        audio(&mut detector, &clock, false, 100, 700);
        assert_eq!(detector.state(), MediaState::Playing);

        detector.handle(stream(false), clock.at(1000));
        assert_eq!(
            phase(&detector, FIREFOX),
            PlayerPhase::Suspended(Suspension::StreamGone)
        );
        assert!(!detector.needs_audio());

        // Volta em silêncio: candidato. Com o som ainda presente, confirmaria na hora.
        detector.audio(true, clock.at(1500));
        detector.handle(stream(true), clock.at(2000));
        assert_eq!(detector.state(), MediaState::Candidate);
    }

    #[test]
    fn troca_de_faixa_retoma_um_player_suspenso() {
        let clock = Clock::new();
        let mut detector = MediaDetector::new(Duration::from_secs(1));
        detector.handle(status(FIREFOX, PlaybackStatus::Playing), clock.at(0));
        audio(&mut detector, &clock, true, 0, 1000);
        assert_eq!(detector.state(), MediaState::Stopped);

        detector.handle(
            MediaEvent::TrackChanged {
                player: FIREFOX.to_owned(),
            },
            clock.at(1500),
        );
        assert_eq!(detector.state(), MediaState::Candidate);
        // O silêncio conta de novo a partir da retomada.
        detector.tick(clock.at(2400));
        assert_eq!(detector.state(), MediaState::Candidate);
        detector.tick(clock.at(2500));
        assert_eq!(detector.state(), MediaState::Stopped);
    }

    #[test]
    fn status_desconhecido_conta_como_parado() {
        assert_eq!(PlaybackStatus::parse("Playing"), PlaybackStatus::Playing);
        assert_eq!(PlaybackStatus::parse("Paused"), PlaybackStatus::Paused);
        assert_eq!(PlaybackStatus::parse("Buffering"), PlaybackStatus::Stopped);
    }
}
