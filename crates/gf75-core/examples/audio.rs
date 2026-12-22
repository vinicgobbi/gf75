// SPDX-License-Identifier: GPL-3.0-or-later

//! Mostra os níveis do áudio de saída e mede o consumo de CPU (issue #39).
//!
//! Não abre o teclado: só captura o monitor da saída padrão pelo PipeWire.
//!
//! ```sh
//! cargo run -p gf75-core --example audio -- 30
//! ```

use std::error::Error;
use std::io::{self, Write};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use gf75_core::{Analyzer, AudioSource, BANDS, Capture, DEFAULT_FRAME_RATE};

const USAGE: &str = "uso: audio [segundos, padrão 20]";
const BAR: usize = 30;
/// O Linux sempre conta o tempo de CPU em `/proc` em centésimos de segundo.
const TICKS_PER_SECOND: f64 = 100.0;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => run(20),
        [seconds] => seconds.parse().map_err(|_| USAGE.into()).and_then(run),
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

fn run(seconds: u64) -> Result<()> {
    let interval = Duration::from_secs(1) / u32::from(DEFAULT_FRAME_RATE);
    let duration = Duration::from_secs(seconds);
    let mut capture = Capture::start()?;
    let mut analyzer = Analyzer::new();
    println!(
        "Capturando a saída padrão por {seconds} s, a {DEFAULT_FRAME_RATE} análises por segundo."
    );
    println!("Toque algo e troque de saída, se quiser conferir que a captura acompanha.\n");

    let cpu_start = cpu_time()?;
    let start = Instant::now();
    let mut last = start;
    let mut frames = 0u32;
    let mut silent_frames = 0u32;
    let mut stdout = io::stdout().lock();
    while start.elapsed() < duration {
        let now = Instant::now();
        let levels = analyzer.update(&mut capture, now - last);
        last = now;
        frames += 1;
        silent_frames += u32::from(levels.silent);
        let rate = capture
            .sample_rate()
            .map_or("-".into(), |rate| format!("{rate} Hz"));
        let names = ["graves", "médios", "agudos"];
        let bands: Vec<String> = (0..BANDS)
            .map(|band| format!("{} {}", names[band], bar(levels.bands[band], 10)))
            .collect();
        write!(
            stdout,
            "\r{rate:>9}  {} {:>6.1} dBFS  pulso {}  {}  espectro {}  {}",
            bar(levels.intensity, BAR),
            levels.rms_db.max(-99.0),
            bar(levels.pulse, 10),
            bands.join("  "),
            spectrum(&levels.spectrum),
            if levels.silent {
                "silêncio"
            } else {
                "        "
            }
        )?;
        stdout.flush()?;
        thread::sleep((start + interval * frames).saturating_duration_since(Instant::now()));
    }
    let cpu = cpu_time()? - cpu_start;
    let wall = start.elapsed().as_secs_f64();
    drop(capture);
    println!(
        "\n\n{frames} análises, {silent_frames} em silêncio. CPU: {:.2} s em {wall:.1} s ({:.1}% de um núcleo).",
        cpu,
        100.0 * cpu / wall
    );
    Ok(())
}

/// Uma coluna por faixa, dos graves aos agudos, como as barras do efeito Espectro.
fn spectrum(levels: &[f32]) -> String {
    const BLOCKS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let columns: String = levels
        .iter()
        .map(|level| BLOCKS[(level.clamp(0.0, 1.0) * 8.0).round() as usize])
        .collect();
    format!("[{columns}]")
}

fn bar(level: f32, width: usize) -> String {
    let filled = (level.clamp(0.0, 1.0) * width as f32).round() as usize;
    format!("[{}{}]", "#".repeat(filled), " ".repeat(width - filled))
}

/// Tempo de CPU do processo, em segundos, somando usuário e sistema.
fn cpu_time() -> Result<f64> {
    let stat = std::fs::read_to_string("/proc/self/stat")?;
    // O nome do processo vem entre parênteses e pode ter espaços.
    let fields: Vec<&str> = stat
        .rsplit_once(") ")
        .ok_or("formato inesperado em /proc/self/stat")?
        .1
        .split_whitespace()
        .collect();
    // utime e stime são os campos 14 e 15, contando o pid e o nome.
    let ticks: u64 = fields[11].parse::<u64>()? + fields[12].parse::<u64>()?;
    Ok(ticks as f64 / TICKS_PER_SECOND)
}
