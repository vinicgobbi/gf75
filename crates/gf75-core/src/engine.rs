// SPDX-License-Identifier: GPL-3.0-or-later

//! Junta captura, análise, detecção de mídia e quadros nos dois modos de
//! ativação da reação ao áudio (issue #42).
//!
//! O motor não fala com o teclado: a cada [`ReactionEngine::tick`], devolve o
//! quadro a enviar, ou nada quando o teclado deve mostrar o efeito nativo. Quem
//! chama envia o quadro pela mesma thread das leituras e gravações. A captura e
//! o monitor MPRIS só ficam abertos enquanto a política pede.

use std::time::{Duration, Instant};

use crate::{
    Activation, Analyzer, AudioSource, Capture, ColorSource, DEFAULT_REACTION_COLOR,
    DEFAULT_SILENCE_TIMEOUT, Layout, Levels, MediaDetector, MediaEvent, MprisMonitor,
    POSITION_INTERVAL, Reaction, ReactionEffect, ReactionFrame, ReactionPolicy, Rgb,
};

/// Espera antes de tentar de novo abrir a captura ou o monitor que falharam.
const RETRY_INTERVAL: Duration = Duration::from_secs(5);

/// Escolhas do usuário para a reação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionSettings {
    pub activation: Activation,
    pub source: ColorSource,
    /// Cor usada com [`ColorSource::System`] se o sistema nunca informou a dele.
    pub fallback: Rgb,
    pub effect: ReactionEffect,
    /// Silêncio que encerra a reação no modo por mídia.
    pub silence_timeout: Duration,
}

impl Default for ReactionSettings {
    fn default() -> Self {
        Self {
            activation: Activation::Off,
            source: ColorSource::System,
            fallback: DEFAULT_REACTION_COLOR,
            effect: ReactionEffect::Pulse,
            silence_timeout: DEFAULT_SILENCE_TIMEOUT,
        }
    }
}

/// Eventos de mídia, substituível nos testes.
pub trait MediaSource {
    /// Eventos que chegaram desde a última chamada.
    fn events(&mut self) -> Vec<MediaEvent>;
    fn read_position(&mut self, player: &str) -> Option<MediaEvent>;
}

impl MediaSource for MprisMonitor {
    fn events(&mut self) -> Vec<MediaEvent> {
        MprisMonitor::events(self).try_iter().collect()
    }

    fn read_position(&mut self, player: &str) -> Option<MediaEvent> {
        MprisMonitor::read_position(self, player)
    }
}

/// Abre a captura e o monitor de mídia. Nos testes, fontes sintéticas.
pub trait Backend {
    type Audio: AudioSource;
    type Media: MediaSource;
    fn open_audio(&mut self) -> Result<Self::Audio, String>;
    fn open_media(&mut self) -> Result<Self::Media, String>;
}

/// PipeWire e MPRIS de verdade.
#[derive(Debug, Default)]
pub struct SystemBackend;

impl Backend for SystemBackend {
    type Audio = Capture;
    type Media = MprisMonitor;

    fn open_audio(&mut self) -> Result<Capture, String> {
        Capture::start().map_err(|error| error.to_string())
    }

    fn open_media(&mut self) -> Result<MprisMonitor, String> {
        MprisMonitor::start().map_err(|error| error.to_string())
    }
}

/// Recurso aberto sob demanda, com nova tentativa espaçada depois de falhar.
struct OnDemand<T> {
    value: Option<T>,
    retry_at: Option<Instant>,
}

impl<T> OnDemand<T> {
    const fn new() -> Self {
        Self {
            value: None,
            retry_at: None,
        }
    }

    /// Abre se preciso. Devolve `true` se acabou de abrir.
    fn ensure(
        &mut self,
        now: Instant,
        what: &str,
        open: impl FnOnce() -> Result<T, String>,
    ) -> bool {
        if self.value.is_some() || self.retry_at.is_some_and(|at| now < at) {
            return false;
        }
        match open() {
            Ok(value) => {
                self.value = Some(value);
                self.retry_at = None;
                true
            }
            Err(error) => {
                eprintln!("gf75: {what} indisponível: {error}");
                self.retry_at = Some(now + RETRY_INTERVAL);
                false
            }
        }
    }

    /// Fecha. Devolve `true` se estava aberto.
    fn close(&mut self) -> bool {
        self.retry_at = None;
        self.value.take().is_some()
    }
}

/// Orquestra a reação. Vive numa thread só, a mesma que envia os quadros.
pub struct ReactionEngine<B: Backend = SystemBackend> {
    backend: B,
    policy: ReactionPolicy,
    detector: MediaDetector,
    reaction: Reaction,
    analyzer: Analyzer,
    audio: OnDemand<B::Audio>,
    media: OnDemand<B::Media>,
    levels: Levels,
    last_tick: Option<Instant>,
    next_position: Option<Instant>,
}

impl ReactionEngine<SystemBackend> {
    pub fn new(layout: &Layout, settings: ReactionSettings, accent: Option<Rgb>) -> Self {
        Self::with_backend(SystemBackend, layout, settings, accent)
    }
}

impl<B: Backend> ReactionEngine<B> {
    pub fn with_backend(
        backend: B,
        layout: &Layout,
        settings: ReactionSettings,
        accent: Option<Rgb>,
    ) -> Self {
        Self {
            backend,
            policy: ReactionPolicy::new(settings.activation),
            detector: MediaDetector::new(settings.silence_timeout),
            reaction: {
                let mut reaction = Reaction::new(layout, settings.source, accent);
                reaction.set_effect(settings.effect);
                reaction.set_fallback(settings.fallback);
                reaction
            },
            analyzer: Analyzer::new(),
            audio: OnDemand::new(),
            media: OnDemand::new(),
            levels: silent(),
            last_tick: None,
            next_position: None,
        }
    }

    pub fn configure(&mut self, settings: ReactionSettings) {
        self.policy.set_activation(settings.activation);
        self.detector.set_silence_timeout(settings.silence_timeout);
        self.reaction.set_source(settings.source);
        self.reaction.set_fallback(settings.fallback);
        self.reaction.set_effect(settings.effect);
    }

    /// Cor de destaque do sistema, a fonte de cor [`ColorSource::System`].
    pub fn set_accent(&mut self, accent: Rgb) {
        self.reaction.set_accent(accent);
    }

    pub fn set_cable(&mut self, cable: bool) {
        self.policy.set_cable(cable);
    }

    pub fn set_asleep(&mut self, asleep: bool) {
        self.policy.set_asleep(asleep);
    }

    pub fn activation(&self) -> Activation {
        self.policy.activation()
    }

    /// Se o motor precisa de ticks agora. Sem isso, quem chama pode só esperar
    /// pelo próximo evento.
    pub fn is_running(&self) -> bool {
        self.policy.watches_media()
            || self.policy.sends_frames()
            || self.audio.value.is_some()
            || self.media.value.is_some()
    }

    /// Se a captura do áudio está aberta, o que acende o ícone de microfone.
    pub fn is_capturing(&self) -> bool {
        self.audio.value.is_some()
    }

    /// Avança tudo até `now`. Devolve o quadro a enviar, ou `None` para deixar o
    /// teclado voltar ao efeito nativo.
    pub fn tick(&mut self, now: Instant) -> Option<ReactionFrame> {
        let elapsed = self
            .last_tick
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        self.last_tick = Some(now);
        self.follow_media(now);

        let wants_audio = self.policy.captures(self.detector.needs_audio());
        if wants_audio {
            let backend = &mut self.backend;
            if self
                .audio
                .ensure(now, "captura do áudio", || backend.open_audio())
            {
                self.analyzer = Analyzer::new();
            }
        } else if self.audio.close() {
            self.detector.audio_stopped(now);
            self.levels = silent();
        }
        if let Some(audio) = &mut self.audio.value {
            self.levels = self.analyzer.update(audio, elapsed);
            self.detector.audio(self.levels.silent, now);
        }

        self.detector.tick(now);
        if self.policy.watches_media() {
            self.policy.set_media(self.detector.state());
        }
        if !self.policy.sends_frames() {
            // Ao voltar, a reação começa sem as ondas e faíscas de antes.
            self.reaction.reset();
            return None;
        }
        Some(self.reaction.frame(&self.levels, elapsed))
    }

    fn follow_media(&mut self, now: Instant) {
        if !self.policy.watches_media() {
            if self.media.close() {
                // Ao reabrir, o monitor anuncia de novo os players presentes.
                self.detector = MediaDetector::new(self.detector.silence_timeout());
                self.next_position = None;
            }
            return;
        }
        let backend = &mut self.backend;
        self.media
            .ensure(now, "monitor MPRIS", || backend.open_media());
        let Some(media) = &mut self.media.value else {
            return;
        };
        for event in media.events() {
            self.detector.handle(event, now);
        }
        if self.next_position.is_none_or(|at| now >= at) {
            self.next_position = Some(now + POSITION_INTERVAL);
            let players: Vec<String> = self.detector.position_wanted().map(str::to_owned).collect();
            for player in players {
                if let Some(event) = media.read_position(&player) {
                    self.detector.handle(event, now);
                }
            }
        }
        self.policy.set_media(self.detector.state());
    }
}

fn silent() -> Levels {
    Levels {
        silent: true,
        rms_db: f32::NEG_INFINITY,
        ..Levels::default()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::f32::consts::PI;
    use std::rc::Rc;

    use super::*;
    use crate::{IDLE_LEVEL, MediaState, PlaybackStatus};

    const RATE: u32 = 48_000;
    const ACCENT: Rgb = Rgb::new(0x35, 0x84, 0xe4);
    const STEP: Duration = Duration::from_millis(66);
    const PLAYER: &str = "org.mpris.MediaPlayer2.spotify";

    /// O que o teste controla e observa nas fontes sintéticas.
    #[derive(Default)]
    struct World {
        loud: bool,
        audio_open: bool,
        media_open: bool,
        audio_opened: u32,
        pending: VecDeque<MediaEvent>,
    }

    type Shared = Rc<RefCell<World>>;

    struct FakeAudio(Shared, u32);

    impl AudioSource for FakeAudio {
        fn sample_rate(&self) -> Option<u32> {
            Some(RATE)
        }

        fn drain(&mut self, out: &mut Vec<f32>) {
            let amplitude = if self.0.borrow().loud { 0.8 } else { 0.0 };
            // Cerca de 66 ms de um seno de 440 Hz.
            for _ in 0..3200 {
                self.1 = self.1.wrapping_add(1);
                out.push(amplitude * (2.0 * PI * 440.0 * self.1 as f32 / RATE as f32).sin());
            }
        }
    }

    impl Drop for FakeAudio {
        fn drop(&mut self) {
            self.0.borrow_mut().audio_open = false;
        }
    }

    struct FakeMedia(Shared);

    impl MediaSource for FakeMedia {
        fn events(&mut self) -> Vec<MediaEvent> {
            self.0.borrow_mut().pending.drain(..).collect()
        }

        fn read_position(&mut self, _: &str) -> Option<MediaEvent> {
            None
        }
    }

    impl Drop for FakeMedia {
        fn drop(&mut self) {
            self.0.borrow_mut().media_open = false;
        }
    }

    struct FakeBackend(Shared);

    impl Backend for FakeBackend {
        type Audio = FakeAudio;
        type Media = FakeMedia;

        fn open_audio(&mut self) -> Result<FakeAudio, String> {
            let mut world = self.0.borrow_mut();
            world.audio_open = true;
            world.audio_opened += 1;
            Ok(FakeAudio(self.0.clone(), 0))
        }

        fn open_media(&mut self) -> Result<FakeMedia, String> {
            self.0.borrow_mut().media_open = true;
            Ok(FakeMedia(self.0.clone()))
        }
    }

    struct Harness {
        engine: ReactionEngine<FakeBackend>,
        world: Shared,
        now: Instant,
    }

    impl Harness {
        fn new(activation: Activation) -> Self {
            let world = Shared::default();
            let settings = ReactionSettings {
                activation,
                ..ReactionSettings::default()
            };
            let engine = ReactionEngine::with_backend(
                FakeBackend(world.clone()),
                &Layout::f75(),
                settings,
                Some(ACCENT),
            );
            Self {
                engine,
                world,
                now: Instant::now(),
            }
        }

        /// Avança `millis` em passos de quadro e devolve o último resultado.
        fn run(&mut self, millis: u64) -> Option<ReactionFrame> {
            let end = self.now + Duration::from_millis(millis);
            let mut last = None;
            while self.now < end {
                self.now += STEP;
                last = self.engine.tick(self.now);
            }
            last
        }

        fn emit(&self, event: MediaEvent) {
            self.world.borrow_mut().pending.push_back(event);
        }

        fn audio_open(&self) -> bool {
            self.world.borrow().audio_open
        }

        fn media_open(&self) -> bool {
            self.world.borrow().media_open
        }
    }

    fn status(status: PlaybackStatus) -> MediaEvent {
        MediaEvent::Status {
            player: PLAYER.to_owned(),
            status,
        }
    }

    #[test]
    fn desligada_nao_abre_nada() {
        let mut harness = Harness::new(Activation::Off);
        harness.engine.set_cable(true);
        assert_eq!(harness.run(1000), None);
        assert!(!harness.audio_open() && !harness.media_open());
        assert!(!harness.engine.is_running());
    }

    #[test]
    fn sempre_ativo_envia_quadros_que_seguem_o_som() {
        let mut harness = Harness::new(Activation::Always);
        harness.engine.set_cable(true);
        let quiet = harness.run(500).expect("quadro em silêncio");
        assert!(harness.audio_open());
        assert!(!harness.media_open());
        assert_eq!(quiet.leds()[0].level, IDLE_LEVEL);

        harness.world.borrow_mut().loud = true;
        let loud = harness.run(500).expect("quadro com som");
        assert!(loud.leds()[0].level > 0.5);
        assert_eq!(loud.leds()[0].color, ACCENT);
    }

    #[test]
    fn sem_cabo_para_e_ao_reconectar_retoma() {
        let mut harness = Harness::new(Activation::Always);
        assert_eq!(harness.run(300), None);
        assert!(!harness.audio_open());

        harness.engine.set_cable(true);
        assert!(harness.run(300).is_some());
        harness.engine.set_cable(false);
        assert_eq!(harness.run(300), None);
        assert!(!harness.audio_open(), "a captura fecha sem o cabo");
        harness.engine.set_cable(true);
        assert!(harness.run(300).is_some());
    }

    #[test]
    fn suspender_para_e_voltar_retoma() {
        let mut harness = Harness::new(Activation::Always);
        harness.engine.set_cable(true);
        assert!(harness.run(300).is_some());

        harness.engine.set_asleep(true);
        assert_eq!(harness.run(300), None);
        assert!(!harness.audio_open());
        harness.engine.set_asleep(false);
        assert!(harness.run(300).is_some());
        assert_eq!(harness.world.borrow().audio_opened, 2);
    }

    #[test]
    fn por_midia_so_assume_com_midia_tocando() {
        let mut harness = Harness::new(Activation::Media);
        harness.engine.set_cable(true);
        assert_eq!(harness.run(300), None);
        assert!(harness.media_open());
        assert!(!harness.audio_open(), "sem mídia, nada de captura");

        harness.world.borrow_mut().loud = true;
        harness.emit(status(PlaybackStatus::Playing));
        assert_eq!(harness.run(200), None, "ainda candidato");
        assert!(harness.audio_open());
        assert!(harness.run(600).is_some(), "confirmado pelo som");

        harness.emit(status(PlaybackStatus::Paused));
        assert_eq!(harness.run(200), None);
        assert!(!harness.audio_open());
        assert!(harness.media_open());
    }

    #[test]
    fn trocar_de_modo_fecha_o_que_sobrou() {
        let mut harness = Harness::new(Activation::Media);
        harness.engine.set_cable(true);
        harness.world.borrow_mut().loud = true;
        harness.emit(status(PlaybackStatus::Playing));
        assert!(harness.run(1000).is_some());

        harness.engine.configure(ReactionSettings {
            activation: Activation::Always,
            ..ReactionSettings::default()
        });
        assert!(harness.run(200).is_some());
        assert!(!harness.media_open());
        assert!(harness.audio_open());

        harness.engine.configure(ReactionSettings::default());
        assert_eq!(harness.run(200), None);
        assert!(!harness.audio_open() && !harness.media_open());
        assert!(!harness.engine.is_running());

        // De volta ao modo por mídia, o player é anunciado de novo pelo monitor.
        harness.engine.configure(ReactionSettings {
            activation: Activation::Media,
            ..ReactionSettings::default()
        });
        assert_eq!(harness.run(200), None);
        assert_eq!(harness.engine.detector.state(), MediaState::Stopped);
    }

    #[test]
    fn sem_a_cor_do_sistema_a_reserva_vem_das_escolhas() {
        let green = Rgb::new(0, 0xff, 0);
        let settings = |fallback| ReactionSettings {
            activation: Activation::Always,
            fallback,
            ..ReactionSettings::default()
        };
        let mut harness = Harness::new(Activation::Always);
        harness.engine = ReactionEngine::with_backend(
            FakeBackend(harness.world.clone()),
            &Layout::f75(),
            settings(green),
            None,
        );
        harness.engine.set_cable(true);
        assert_eq!(harness.run(100).expect("quadro").leds()[0].color, green);
        let red = Rgb::new(0xff, 0, 0);
        harness.engine.configure(settings(red));
        assert_eq!(harness.run(100).expect("quadro").leds()[0].color, red);
    }

    #[test]
    fn fonte_de_cor_e_destaque_mudam_o_quadro() {
        let mut harness = Harness::new(Activation::Always);
        harness.engine.set_cable(true);
        let red = Rgb::new(0xff, 0, 0);
        harness.engine.set_accent(red);
        assert_eq!(harness.run(100).expect("quadro").leds()[0].color, red);

        let green = Rgb::new(0, 0xff, 0);
        harness.engine.configure(ReactionSettings {
            activation: Activation::Always,
            source: ColorSource::Custom(green),
            ..ReactionSettings::default()
        });
        assert_eq!(harness.run(100).expect("quadro").leds()[0].color, green);
    }
}
