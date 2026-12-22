// SPDX-License-Identifier: GPL-3.0-or-later

//! Mostra o que o detector conclui sobre a mídia tocando (issue #41).
//!
//! Não abre o teclado. Acompanha os players MPRIS e, como o modo por mídia fará,
//! só captura o áudio enquanto o detector precisa dele. Tudo vai também para o
//! relatório, com o tempo desde o início.
//!
//! ```sh
//! cargo run -p gf75-core --example midia -- backups/midia.txt 180
//! ```

use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use gf75_core::{
    Analyzer, Capture, DEFAULT_FRAME_RATE, MediaDetector, MediaEvent, MediaState, MprisMonitor,
    POSITION_INTERVAL, PlayerPhase,
};

const USAGE: &str = "uso: midia <relatório> [segundos, padrão 180]";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [report] => run(report, 180),
        [report, seconds] => seconds
            .parse()
            .map_err(|_| USAGE.into())
            .and_then(|seconds| run(report, seconds)),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Interrompido: {error}");
            ExitCode::FAILURE
        }
    }
}

struct Log {
    start: Instant,
    file: BufWriter<File>,
}

impl Log {
    fn line(&mut self, now: Instant, text: &str) -> Result<()> {
        let line = format!(
            "{:>7.1} s  {text}",
            now.duration_since(self.start).as_secs_f64()
        );
        println!("{line}");
        writeln!(self.file, "{line}")?;
        Ok(())
    }
}

fn run(report: &str, seconds: u64) -> Result<()> {
    let file = File::options().write(true).create_new(true).open(report)?;
    let start = Instant::now();
    let mut log = Log {
        start,
        file: BufWriter::new(file),
    };
    let monitor = MprisMonitor::start()?;
    let mut detector = MediaDetector::default();
    let mut capture: Option<Capture> = None;
    let mut analyzer = Analyzer::new();
    let interval = Duration::from_secs(1) / u32::from(DEFAULT_FRAME_RATE);
    let duration = Duration::from_secs(seconds);
    println!("Acompanhando a mídia por {seconds} s. Relatório em {report}.");
    println!("Toque, pause na página, pule trechos e feche abas para ver as conclusões.\n");

    let mut summary = String::new();
    let mut last = start;
    let mut next_position = start;
    let mut next_level = start;
    let mut frames = 0u32;
    while start.elapsed() < duration {
        let now = Instant::now();
        for event in monitor.events().try_iter() {
            if !matches!(event, MediaEvent::Position { .. }) {
                log.line(now, &format!("evento: {}", describe(&event)))?;
            }
            detector.handle(event, now);
        }
        if now >= next_position {
            next_position = now + POSITION_INTERVAL;
            let players: Vec<String> = detector.position_wanted().map(str::to_owned).collect();
            for player in players {
                if let Some(event) = monitor.read_position(&player) {
                    detector.handle(event, now);
                }
            }
        }

        match (detector.needs_audio(), capture.is_some()) {
            (true, false) => {
                capture = Some(Capture::start()?);
                analyzer = Analyzer::new();
                last = now;
                log.line(now, "captura aberta")?;
            }
            (false, true) => {
                capture = None;
                detector.audio_stopped(now);
                log.line(now, "captura fechada")?;
            }
            _ => {}
        }
        if let Some(capture) = &mut capture {
            let levels = analyzer.update(capture, now - last);
            detector.audio(levels.silent, now);
            if now >= next_level {
                next_level = now + Duration::from_secs(1);
                log.line(now, &format!("nível: {:.1} dBFS", levels.rms_db.max(-99.0)))?;
            }
        }
        last = now;
        detector.tick(now);

        let current = describe_state(&detector);
        if current != summary {
            log.line(now, &current)?;
            summary = current;
        }
        frames += 1;
        thread::sleep((start + interval * frames).saturating_duration_since(Instant::now()));
    }
    log.file.flush()?;
    println!("\nFim. Relatório em {report}.");
    Ok(())
}

fn describe(event: &MediaEvent) -> String {
    match event {
        MediaEvent::Appeared { player, pid } => match pid {
            Some(pid) => format!("{} apareceu (pid {pid})", short(player)),
            None => format!("{} apareceu", short(player)),
        },
        MediaEvent::Vanished { player } => format!("{} saiu", short(player)),
        MediaEvent::Status { player, status } => format!("{} {status:?}", short(player)),
        MediaEvent::TrackChanged { player } => format!("{} trocou de faixa", short(player)),
        MediaEvent::Seeked { player, position } => {
            format!(
                "{} pulou para {:.1} s",
                short(player),
                position.as_secs_f64()
            )
        }
        MediaEvent::Position { player, position } => {
            format!("{} posição {position:?}", short(player))
        }
        MediaEvent::Stream { player, present } => {
            format!("{} stream presente: {present}", short(player))
        }
    }
}

fn describe_state(detector: &MediaDetector) -> String {
    let state = match detector.state() {
        MediaState::Stopped => "PARADO",
        MediaState::Candidate => "CANDIDATO",
        MediaState::Playing => "TOCANDO",
    };
    let players: Vec<String> = detector
        .players()
        .map(|(player, phase, _)| {
            let phase = match phase {
                PlayerPhase::Idle => "parado".to_owned(),
                PlayerPhase::Candidate => "candidato".to_owned(),
                PlayerPhase::Playing => "tocando".to_owned(),
                PlayerPhase::Suspended(reason) => format!("suspenso ({reason:?})"),
            };
            format!("{} {phase}", short(player))
        })
        .collect();
    format!("estado: {state}  [{}]", players.join(", "))
}

fn short(player: &str) -> &str {
    player
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(player)
}
