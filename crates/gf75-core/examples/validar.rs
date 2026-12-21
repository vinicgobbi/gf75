// SPDX-License-Identifier: GPL-3.0-or-later

//! Testes de gravação no F75, um passo por vez (issue #5).
//!
//! Sem `--executar`, só mostra o que seria gravado, a partir do backup e sem
//! abrir o teclado. Cada passo exige que o teclado esteja no estado do backup;
//! `restaurar` volta a esse estado.

use std::error::Error;
use std::process::ExitCode;

use gf75_core::{Config, DeviceNode, Keyboard, Palette, Rgb, Snapshot, WriteCommand};

const USAGE: &str = "uso: validar <passo> <arquivo de backup> [--executar]
passos: regravar-config, brilho, regravar-paleta, cor, desligar, restaurar";
const TEST_BRIGHTNESS: u8 = 3;
const TEST_COLOR: Rgb = Rgb::new(0x35, 0x84, 0xe4);

type Result<T> = std::result::Result<T, Box<dyn Error>>;

enum Write {
    Config(Config),
    Palette(Box<Palette>),
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [step, backup] => run(step, backup, false),
        [step, backup, "--executar"] => run(step, backup, true),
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

fn run(step: &str, backup: &str, execute: bool) -> Result<()> {
    let base = load(backup)?;
    let writes = writes(step, &base)?;
    if step == "restaurar" {
        println!("Restaurar o backup (só grava os blocos diferentes).");
    }
    for write in &writes {
        describe(write, &base);
    }
    if !execute {
        println!("\nNada foi enviado. Use --executar para gravar no teclado.");
        return Ok(());
    }

    let mut keyboard = Keyboard::open(&DeviceNode::locate()?)?;
    if !keyboard.rejected_replies().is_empty() {
        return Err("resposta malformada na identificação; nada foi gravado".into());
    }
    keyboard.disable_read_retries();
    let result = if step == "restaurar" {
        restore(&mut keyboard, &base)
    } else {
        apply(&mut keyboard, &base, &writes)
    };
    for rejected in keyboard.rejected_replies() {
        println!("Resposta descartada: {rejected}");
    }
    result?;
    println!("\nGravado e conferido por leitura.");
    Ok(())
}

fn apply(keyboard: &mut Keyboard, base: &Snapshot, writes: &[Write]) -> Result<()> {
    if keyboard.snapshot()? != *base {
        return Err("o teclado não está no estado do backup; nada foi gravado".into());
    }
    println!("Estado inicial igual ao backup. Gravando.");
    for write in writes {
        match write {
            Write::Config(config) => keyboard.write_config(config)?,
            Write::Palette(palette) => keyboard.write_palette(palette)?,
        }
    }
    Ok(())
}

fn writes(step: &str, base: &Snapshot) -> Result<Vec<Write>> {
    let Snapshot { config, palette } = base;
    if config.effect() != 1 || config.is_per_key() {
        return Err("o backup precisa ter a cor fixa ativa".into());
    }
    Ok(match step {
        "regravar-config" => vec![Write::Config(config.clone())],
        "brilho" => vec![Write::Config(
            config.with_fixed_brightness(TEST_BRIGHTNESS)?,
        )],
        "regravar-paleta" => vec![Write::Palette(Box::new(palette.clone()))],
        "cor" => vec![
            Write::Palette(Box::new(palette.with_first_fixed_color(TEST_COLOR))),
            Write::Config(config.with_first_fixed_color()),
        ],
        "desligar" => vec![Write::Config(config.with_leds_off())],
        "restaurar" => vec![],
        _ => return Err(USAGE.into()),
    })
}

/// A configuração vem primeiro: a paleta pode não ser legível com os LEDs desligados.
fn restore(keyboard: &mut Keyboard, base: &Snapshot) -> Result<()> {
    if keyboard.config()? != base.config {
        keyboard.write_config(&base.config)?;
    }
    if keyboard.palette()? != base.palette {
        keyboard.write_palette(&base.palette)?;
    }
    Ok(())
}

fn describe(write: &Write, base: &Snapshot) {
    let (command, before, after): (_, &[u8], &[u8]) = match write {
        Write::Config(next) => (
            WriteCommand::Config,
            base.config.as_bytes(),
            next.as_bytes(),
        ),
        Write::Palette(next) => (
            WriteCommand::Palette,
            base.palette.as_bytes(),
            next.as_bytes(),
        ),
    };
    println!(
        "{command}: {:02x?} + {} bytes",
        command.header(),
        after.len()
    );
    let mut changed = false;
    for (offset, (old, new)) in before.iter().zip(after).enumerate() {
        if old != new {
            println!("  byte {offset}: {old:02x} -> {new:02x}");
            changed = true;
        }
    }
    if !changed {
        println!("  conteúdo igual ao backup");
    }
}

fn load(path: &str) -> Result<Snapshot> {
    let text = std::fs::read_to_string(path)?;
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .ok_or_else(|| format!("campo {name} ausente no backup"))
    };
    Ok(Snapshot {
        config: Config::from_bytes(decode(field("configuracao")?)?)?,
        palette: Palette::from_bytes(decode(field("paleta")?)?)?,
    })
}

fn decode<const N: usize>(text: &str) -> Result<[u8; N]> {
    if !text.is_ascii() || text.len() != 2 * N {
        return Err("tamanho inválido no backup".into());
    }
    let mut bytes = [0; N];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * index..2 * index + 2], 16)?;
    }
    Ok(bytes)
}
