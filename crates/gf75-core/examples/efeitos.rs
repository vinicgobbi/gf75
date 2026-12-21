// SPDX-License-Identifier: GPL-3.0-or-later

//! Testa os efeitos nativos no F75, um por vez, com perguntas (issue #20).
//!
//! Sem `--executar`, só mostra o que seria gravado, a partir do backup e sem
//! abrir o teclado. O teclado precisa estar no estado do backup, que é
//! restaurado ao fim de cada efeito. A paleta só é gravada com `--cor-livre`, e
//! só na primeira cor dos efeitos que aceitam cor.

mod backup;

use std::error::Error;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use gf75_core::{DeviceNode, Effect, Keyboard, Rgb, Snapshot};

const USAGE: &str =
    "uso: efeitos <arquivo de backup> <números de 2 a 18 | todos> [--cor-livre] [--executar]";
/// Efeito que já foi visto funcionando no teclado de referência.
const FIRST: u8 = 6;
const SELECT: &str = "selecionar";
const TEST_BRIGHTNESS: u8 = 3;
const BLUE: Rgb = Rgb::new(0x35, 0x84, 0xe4);
const ORANGE: Rgb = Rgb::new(0xed, 0x5b, 0x00);

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Uma gravação e o que perguntar depois dela.
struct Step {
    title: String,
    state: Snapshot,
    questions: &'static [&'static str],
}

enum Outcome {
    Finished,
    /// O usuário pediu para parar ou a digitação foi afetada.
    Stopped,
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut flag = |name: &str| {
        let count = args.len();
        args.retain(|arg| arg != name);
        args.len() < count
    };
    let (execute, free_color) = (flag("--executar"), flag("--cor-livre"));
    let result = match args.split_first() {
        Some((path, numbers)) if !numbers.is_empty() => run(path, numbers, free_color, execute),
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

fn run(path: &str, numbers: &[String], free_color: bool, execute: bool) -> Result<()> {
    let base = backup::load(path)?;
    if !base.config.is_fixed() {
        return Err("o backup precisa ter a cor fixa ativa".into());
    }
    let effects = parse(numbers, free_color)?;
    let steps = if free_color { color_steps } else { steps };
    if !execute {
        for effect in effects {
            println!("{}", heading(effect));
            let mut before = base.clone();
            for step in steps(effect, &base)? {
                println!("  {}: {}", step.title, changes(&before, &step.state));
                before = step.state;
            }
            println!("  restaurar: {}", changes(&before, &base));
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
        let steps = steps(effect, &base)?;
        let outcome = test(&mut keyboard, &base, steps, &mut input, &mut report)?;
        let current = keyboard.snapshot()?;
        write(&mut keyboard, &current, &base)?;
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
    base: &Snapshot,
    steps: Vec<Step>,
    input: &mut impl BufRead,
    report: &mut File,
) -> Result<Outcome> {
    let mut before = base.clone();
    for step in steps {
        write(keyboard, &before, &step.state)?;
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
        let selecting = step.title == SELECT;
        if selecting && !lit {
            println!("  O efeito não acendeu: não será testado além disso.");
            return Ok(Outcome::Finished);
        }
        if selecting {
            let Some(note) = ask("Descreva a animação:", input)? else {
                return Ok(Outcome::Stopped);
            };
            writeln!(report, "  descrição: {note}")?;
        }
        before = step.state;
    }
    Ok(Outcome::Finished)
}

/// Grava só os blocos diferentes. A paleta vem primeiro, com os LEDs acesos.
fn write(keyboard: &mut Keyboard, current: &Snapshot, next: &Snapshot) -> Result<()> {
    if current.palette != next.palette {
        keyboard.write_palette(&next.palette)?;
    }
    if current.config != next.config {
        keyboard.write_config(&next.config)?;
    }
    Ok(())
}

/// Testa a primeira cor do efeito na paleta, trocando-a com o efeito ativo.
fn color_steps(effect: Effect, base: &Snapshot) -> Result<Vec<Step>> {
    let first = Snapshot {
        config: base
            .config
            .with_native_effect(effect)
            .with_effect_color(effect, 0)?,
        palette: base.palette.clone(),
    };
    let with_color = |color| -> Result<Snapshot> {
        Ok(Snapshot {
            config: first.config.clone(),
            palette: base.palette.with_first_effect_color(effect, color)?,
        })
    };
    Ok(vec![
        Step {
            title: "primeira cor".into(),
            questions: &["Quais cores aparecem? (esperado: só vermelho)"],
            state: first.clone(),
        },
        Step {
            title: format!("cor livre {BLUE}"),
            questions: &["Quais cores aparecem? (esperado: só azul)"],
            state: with_color(BLUE)?,
        },
        Step {
            title: format!("cor livre {ORANGE}"),
            questions: &["Quais cores aparecem? (esperado: só laranja)"],
            state: with_color(ORANGE)?,
        },
    ])
}

fn steps(effect: Effect, base: &Snapshot) -> Result<Vec<Step>> {
    let selected = base.config.with_native_effect(effect);
    let state = |config| Snapshot {
        config,
        palette: base.palette.clone(),
    };
    let mut steps = vec![
        Step {
            title: SELECT.into(),
            state: state(selected.clone()),
            questions: &[
                "Acende com o teclado parado? [s/n]",
                "Acende ou muda ao digitar? [s/n]",
            ],
        },
        Step {
            title: format!("brilho {TEST_BRIGHTNESS}"),
            state: state(selected.with_effect_brightness(effect, TEST_BRIGHTNESS)?),
            questions: &["Ficou mais fraco? [s/n]"],
        },
        Step {
            title: "velocidade 0".into(),
            state: state(selected.with_effect_speed(effect, 0)?),
            questions: &["Ficou mais lento, mais rápido ou igual?"],
        },
        Step {
            title: format!("velocidade {}", Effect::MAX_SPEED),
            state: state(selected.with_effect_speed(effect, Effect::MAX_SPEED)?),
            questions: &["Em relação à anterior, mais lento, mais rápido ou igual?"],
        },
    ];
    if effect.accepts_color() {
        steps.push(Step {
            title: "cor 1".into(),
            state: state(selected.with_effect_color(effect, 1)?),
            questions: &["Quais cores aparecem? (esperado: só verde)"],
        });
        steps.push(Step {
            title: "cor 7".into(),
            state: state(selected.with_effect_color(effect, 7)?),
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

fn parse(numbers: &[String], free_color: bool) -> Result<Vec<Effect>> {
    let allowed = |effect: &Effect| !free_color || effect.accepts_color() && effect.is_validated();
    if numbers == ["todos"] {
        let mut effects: Vec<Effect> = Effect::all().filter(allowed).collect();
        effects.sort_by_key(|effect| (effect.number() != FIRST, !effect.accepts_color()));
        return Ok(effects);
    }
    numbers
        .iter()
        .map(|text| {
            text.parse()
                .ok()
                .and_then(Effect::new)
                .filter(allowed)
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

fn changes(before: &Snapshot, after: &Snapshot) -> String {
    let blocks: [(&str, &[u8], &[u8]); 2] = [
        (
            "paleta",
            before.palette.as_bytes(),
            after.palette.as_bytes(),
        ),
        (
            "configuração",
            before.config.as_bytes(),
            after.config.as_bytes(),
        ),
    ];
    let mut list = Vec::new();
    for (name, old, new) in blocks {
        for (offset, (old, new)) in old.iter().zip(new).enumerate() {
            if old != new {
                list.push(format!("{name} {offset}: {old:02x} -> {new:02x}"));
            }
        }
    }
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
