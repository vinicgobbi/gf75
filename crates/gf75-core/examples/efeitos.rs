// SPDX-License-Identifier: GPL-3.0-or-later

//! Testa os efeitos nativos no F75, um por vez, com perguntas (issue #20).
//!
//! Sem `--executar`, só mostra o que seria gravado, a partir do backup e sem
//! abrir o teclado. O teclado precisa estar no estado do backup, que é
//! restaurado ao fim de cada efeito. A paleta nunca é gravada.

mod backup;

use std::error::Error;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use gf75_core::{Config, DeviceNode, Effect, Keyboard};

const USAGE: &str = "uso: efeitos <arquivo de backup> <números de 2 a 18 | todos> [--executar]";
/// Efeito que já foi visto funcionando no teclado de referência.
const FIRST: u8 = 6;
const TEST_BRIGHTNESS: u8 = 3;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Uma gravação e o que perguntar depois dela.
struct Step {
    title: String,
    config: Config,
    questions: &'static [&'static str],
}

enum Outcome {
    Finished,
    /// O usuário pediu para parar ou a digitação foi afetada.
    Stopped,
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let execute = args.last().is_some_and(|arg| arg == "--executar");
    if execute {
        args.pop();
    }
    let result = match args.split_first() {
        Some((path, numbers)) if !numbers.is_empty() => run(path, numbers, execute),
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

fn run(path: &str, numbers: &[String], execute: bool) -> Result<()> {
    let base = backup::load(path)?;
    if !base.config.is_fixed() {
        return Err("o backup precisa ter a cor fixa ativa".into());
    }
    let effects = parse(numbers)?;
    if !execute {
        for effect in effects {
            println!("{}", heading(effect));
            let mut before = base.config.clone();
            for step in steps(effect, &base.config)? {
                println!("  {}: {}", step.title, changes(&before, &step.config));
                before = step.config;
            }
            println!("  restaurar: {}", changes(&before, &base.config));
        }
        println!("\nNada foi enviado. Use --executar para testar no teclado.");
        return Ok(());
    }

    let mut keyboard = Keyboard::open(&DeviceNode::locate()?)?;
    keyboard.disable_read_retries();
    if !keyboard.rejected_replies().is_empty() {
        return Err("resposta malformada na identificação; nada foi gravado".into());
    }
    if keyboard.snapshot()? != base {
        return Err("o teclado não está no estado do backup; nada foi gravado".into());
    }
    keyboard.allow_unvalidated_effects();

    let (mut report, report_path) = create_report(path)?;
    println!("Não use os atalhos de iluminação do teclado durante o teste.");
    println!("Responda q para restaurar e sair. Se algo der errado, use:");
    println!("  cargo run -p gf75-core --example validar -- restaurar {path} --executar");

    let mut input = io::stdin().lock();
    for effect in effects {
        println!("\n{}", heading(effect));
        writeln!(report, "{}", heading(effect))?;
        // Falha de comunicação encerra sem novas gravações; o resto restaura antes.
        let outcome = test(&mut keyboard, effect, &base.config, &mut input, &mut report)?;
        keyboard.write_config(&base.config)?;
        if keyboard.snapshot()? != base {
            return Err("o teclado não voltou ao estado do backup".into());
        }
        println!("  Estado original restaurado e conferido.");
        let stopped = matches!(outcome, Outcome::Stopped);
        if stopped {
            writeln!(report, "  interrompido")?;
        }
        report.sync_all()?;
        if stopped {
            break;
        }
    }
    println!("\nRespostas: {}", report_path.display());
    Ok(())
}

fn test(
    keyboard: &mut Keyboard,
    effect: Effect,
    base: &Config,
    input: &mut impl BufRead,
    report: &mut File,
) -> Result<Outcome> {
    for (index, step) in steps(effect, base)?.into_iter().enumerate() {
        keyboard.write_config(&step.config)?;
        println!("  {}", step.title);
        let mut lit = false;
        for question in step.questions {
            let Some(answer) = ask(question, input)? else {
                return Ok(Outcome::Stopped);
            };
            writeln!(report, "  {} | {question} {answer}", step.title)?;
            lit |= answer == "s";
        }
        let Some(typing) = ask("A digitação continua normal? [s/n]", input)? else {
            return Ok(Outcome::Stopped);
        };
        writeln!(report, "  {} | digitação normal: {typing}", step.title)?;
        if typing != "s" {
            println!("  Digitação afetada: restaurando e parando.");
            return Ok(Outcome::Stopped);
        }
        if index == 0 && !lit {
            println!("  O efeito não acendeu: não será testado além disso.");
            return Ok(Outcome::Finished);
        }
        if index == 0 {
            let Some(note) = ask("Descreva a animação:", input)? else {
                return Ok(Outcome::Stopped);
            };
            writeln!(report, "  descrição: {note}")?;
        }
    }
    Ok(Outcome::Finished)
}

fn steps(effect: Effect, base: &Config) -> Result<Vec<Step>> {
    let selected = base.with_native_effect(effect);
    let mut steps = vec![
        Step {
            title: "selecionar".into(),
            config: selected.clone(),
            questions: &[
                "Acende com o teclado parado? [s/n]",
                "Acende ou muda ao digitar? [s/n]",
            ],
        },
        Step {
            title: format!("brilho {TEST_BRIGHTNESS}"),
            config: selected.with_effect_brightness(effect, TEST_BRIGHTNESS)?,
            questions: &["Ficou mais fraco? [s/n]"],
        },
        Step {
            title: "velocidade 0".into(),
            config: selected.with_effect_speed(effect, 0)?,
            questions: &["Ficou mais lento, mais rápido ou igual?"],
        },
        Step {
            title: format!("velocidade {}", Effect::MAX_SPEED),
            config: selected.with_effect_speed(effect, Effect::MAX_SPEED)?,
            questions: &["Em relação à anterior, mais lento, mais rápido ou igual?"],
        },
    ];
    if effect.accepts_color() {
        steps.push(Step {
            title: "cor 1".into(),
            config: selected.with_effect_color(effect, 1)?,
            questions: &["Quais cores aparecem? (esperado: só verde)"],
        });
        steps.push(Step {
            title: "cor 7".into(),
            config: selected.with_effect_color(effect, 7)?,
            questions: &["Quais cores aparecem? (esperado: várias)"],
        });
    }
    Ok(steps)
}

/// `None` se o usuário pediu para sair ou a entrada acabou.
fn ask(question: &str, input: &mut impl BufRead) -> io::Result<Option<String>> {
    let yes_or_no = question.ends_with("[s/n]");
    loop {
        print!("    {question} ");
        io::stdout().flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let answer = line.trim();
        match answer.to_lowercase().as_str() {
            "q" => return Ok(None),
            "s" | "n" if yes_or_no => return Ok(Some(answer.to_lowercase())),
            "" => {}
            _ if yes_or_no => {}
            _ => return Ok(Some(answer.into())),
        }
    }
}

fn parse(numbers: &[String]) -> Result<Vec<Effect>> {
    if numbers == ["todos"] {
        let mut effects: Vec<Effect> = Effect::all().collect();
        effects.sort_by_key(|effect| (effect.number() != FIRST, !effect.accepts_color()));
        return Ok(effects);
    }
    numbers
        .iter()
        .map(|text| {
            text.parse()
                .ok()
                .and_then(Effect::new)
                .ok_or_else(|| format!("efeito inválido: {text}\n{USAGE}").into())
        })
        .collect()
}

fn heading(effect: Effect) -> String {
    let color = if effect.accepts_color() {
        "aceita cor"
    } else {
        "padrão próprio, cor nunca alterada"
    };
    format!(
        "Efeito {} ({}): {color}",
        effect.number(),
        effect.official_name()
    )
}

fn changes(before: &Config, after: &Config) -> String {
    let list: Vec<String> = before
        .as_bytes()
        .iter()
        .zip(after.as_bytes())
        .enumerate()
        .filter(|(_, (old, new))| old != new)
        .map(|(offset, (old, new))| format!("byte {offset}: {old:02x} -> {new:02x}"))
        .collect();
    if list.is_empty() {
        "sem mudanças".into()
    } else {
        list.join(", ")
    }
}

/// Fica ao lado do backup, em uma pasta que o git ignora.
fn create_report(backup: &str) -> Result<(File, PathBuf)> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let path = Path::new(backup).with_file_name(format!("efeitos-{seconds}.txt"));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    Ok((file, path))
}
