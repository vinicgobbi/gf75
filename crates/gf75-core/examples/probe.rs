// SPDX-License-Identifier: GPL-3.0-or-later

//! Diagnóstico somente leitura do F75, com backup do estado da iluminação.
//!
//! Sem argumentos, apenas mostra o que seria enviado. Para ler o teclado:
//!
//! ```sh
//! cargo run -p gf75-core --example probe -- --executar
//! ```

use std::error::Error;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use gf75_core::{DeviceNode, Keyboard, ReadCommand, Signature, Snapshot};

const BACKUP_DIR: &str = "backups";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => plan(),
        ["--executar"] => run(),
        _ => Err("uso: probe [--executar]".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Interrompido: {error}");
            ExitCode::FAILURE
        }
    }
}

fn plan() -> Result<(), Box<dyn Error>> {
    println!("Teclado: {}", DeviceNode::locate()?);
    println!("\nPedidos de leitura (520 bytes cada, completados com zeros):");
    for command in ReadCommand::ALL {
        let times = if command == ReadCommand::Signature {
            1
        } else {
            2
        };
        println!("  {}  {command}, {times}x", hex(&command.header(), " "));
    }
    println!("\nNada foi enviado. Use --executar para ler o teclado.");
    Ok(())
}

fn run() -> Result<(), Box<dyn Error>> {
    let node = DeviceNode::locate()?;
    println!("Teclado: {node}");
    let mut keyboard = Keyboard::open(&node)?;
    println!("Modelo: F75 ({})", Signature::f75());

    let result = keyboard.snapshot();
    for rejected in keyboard.rejected_replies() {
        println!("Resposta descartada: {rejected}");
    }
    let state = result?;
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let path = save(Path::new(BACKUP_DIR), seconds, &state)?;

    let (config, effect) = (&state.config, state.config.effect());
    println!("Efeito ativo: {effect}");
    println!("Cores por tecla: {}", config.is_per_key());
    if let (Some(brightness), Some(index)) = (config.brightness(effect), config.color_index(effect))
    {
        println!("Brilho: {brightness}");
        match state.palette.color(effect, index) {
            Some(color) => println!("Cor: {color} (índice {index})"),
            None => println!("Cor: multicolorida (índice {index})"),
        }
    }
    println!("\nConfiguração:");
    for (row, bytes) in state.config.as_bytes().chunks(16).enumerate() {
        println!("  {:3}  {}", row * 16, hex(bytes, " "));
    }
    println!("\nBackup: {}", path.display());
    Ok(())
}

/// Nunca sobrescreve um backup existente.
fn save(dir: &Path, seconds: u64, state: &Snapshot) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("f75-{seconds}.txt"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    writeln!(file, "assinatura={}", hex(Signature::f75().as_bytes(), ""))?;
    writeln!(file, "configuracao={}", hex(state.config.as_bytes(), ""))?;
    writeln!(file, "paleta={}", hex(state.palette.as_bytes(), ""))?;
    file.sync_all()?;
    Ok(path)
}

fn hex(bytes: &[u8], separator: &str) -> String {
    let mut text = String::new();
    for (index, byte) in bytes.iter().enumerate() {
        if index > 0 {
            text.push_str(separator);
        }
        let _ = write!(text, "{byte:02x}");
    }
    text
}
