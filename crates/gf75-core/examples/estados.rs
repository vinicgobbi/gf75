// SPDX-License-Identifier: GPL-3.0-or-later

//! Mostra o que muda na configuração quando um estado é trocado no próprio
//! teclado, como o modo Mac ou a trava da tecla Win (issue #55).
//!
//! Só lê: usa os comandos `0x82`, `0x84` e `0x8a`, já validados, e nunca grava. Os
//! reports de entrada, que também levam as teclas, não são lidos. Sem `--executar`,
//! só mostra os passos, sem abrir o teclado.

mod backup;
mod console;

use std::error::Error;
use std::fs::{self, File};
use std::io::Write;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use console::{Input, changes, create_report, interpret, prompt};
use gf75_core::{DeviceNode, Keyboard, Snapshot};

const USAGE: &str = "uso: estados <arquivo de backup> <sistema | win | knob | todos> [--executar]";
/// Tempo para o teclado guardar o estado novo antes da leitura.
const SETTLE: Duration = Duration::from_secs(1);

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// O que fazer no teclado e como conferir que funcionou, sem depender da leitura.
type Action = (&'static str, &'static str);

const WINDOWS: Action = (
    "Pressione Fn + W (modo Windows).",
    "Segurando Fn, a tecla W acende? [s/n]",
);
const MAC: Action = (
    "Pressione Fn + E (modo Mac).",
    "Segurando Fn, a tecla E acende? [s/n]",
);
const ANDROID: Action = (
    "Pressione Fn + Q (modo Android).",
    "Segurando Fn, a tecla Q acende? [s/n]",
);
const LOCK: Action = (
    "Pressione Fn + Win, para travar a tecla Win.",
    "A tecla Win parou de funcionar? [s/n]",
);
const UNLOCK: Action = (
    "Pressione Fn + Win de novo, para destravar.",
    "A tecla Win voltou a funcionar? [s/n]",
);
// O manual cita uma luz no knob, que o teclado de referência não tem. O giro só é
// conferido depois da leitura, porque no modo jogo ele muda o brilho.
const OFFICE: Action = (
    "Deixe o knob no modo escritório: se girá-lo não mudar o volume, segure-o por 3 a 5 s.",
    "Girar o knob muda o volume? [s/n]",
);
const GAME: Action = (
    "Segure o knob por 3 a 5 s, para passar ao modo jogo.",
    "Girar o knob muda o brilho das teclas, e não o volume? Depois, volte ao brilho de antes. [s/n]",
);

/// Cada ida e volta é feita duas vezes, para descartar coincidências. Todos os
/// testes terminam no estado mais comum.
const TESTS: [(&str, &[Action]); 3] = [
    (
        "sistema",
        &[
            WINDOWS, MAC, WINDOWS, ANDROID, WINDOWS, MAC, WINDOWS, ANDROID, WINDOWS,
        ],
    ),
    ("win", &[LOCK, UNLOCK, LOCK, UNLOCK]),
    ("knob", &[OFFICE, GAME, OFFICE, GAME, OFFICE]),
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [backup, name] => run(backup, name, false),
        [backup, name, "--executar"] => run(backup, name, true),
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

fn run(backup: &str, name: &str, execute: bool) -> Result<()> {
    let tests: Vec<_> = TESTS
        .into_iter()
        .filter(|(test, _)| name == "todos" || name == *test)
        .collect();
    if tests.is_empty() {
        return Err(USAGE.into());
    }
    let saved = backup::load(backup)?;
    if !execute {
        for (test, actions) in tests {
            println!("{test}:");
            for (action, _) in actions {
                println!("  {action}");
            }
        }
        println!("\nNada foi enviado. Use --executar para ler o teclado a cada passo.");
        return Ok(());
    }
    // O app também fala com o teclado, e as respostas se misturariam.
    if app_is_running() {
        return Err("encerre o GF75 pelo menu antes de começar".into());
    }

    let node = DeviceNode::locate()?;
    let mut keyboard = Keyboard::open(&node)?;
    let start = keyboard.snapshot()?;
    let (mut report, path) = create_report(backup, "estados")?;
    println!("Teclado: {node}\nRelatório: {}", path.display());
    println!("Nada é gravado no teclado. Para parar, Ctrl + C.\n");
    note(&mut report, "inicio, em relação ao backup", &saved, &start)?;

    let input = Input::spawn();
    let mut previous = start.clone();
    for (test, actions) in tests {
        println!("\n{test}");
        writeln!(report, "\n[{test}]")?;
        for (action, check) in actions {
            println!("\n  {action}");
            input.discard_pending();
            prompt("Depois, solte as teclas e pressione Enter.")?;
            // O texto é ignorado: um atalho que não funcione digita a letra dele.
            if input.recv().is_none() {
                return Err("a entrada acabou".into());
            }
            thread::sleep(SETTLE);
            let current = keyboard.snapshot()?;
            note(&mut report, action, &previous, &current)?;
            previous = current;
            let Some(answer) = ask(&input, check)? else {
                return finish(&mut keyboard, &mut report, &start);
            };
            writeln!(report, "  {check} {answer}")?;
        }
    }
    finish(&mut keyboard, &mut report, &start)
}

/// Compara o fim com o começo, para o que ficou trocado não passar despercebido.
fn finish(keyboard: &mut Keyboard, report: &mut File, start: &Snapshot) -> Result<()> {
    println!();
    note(
        report,
        "fim, em relação ao início",
        start,
        &keyboard.snapshot()?,
    )?;
    for rejected in keyboard.rejected_replies() {
        writeln!(report, "resposta descartada: {rejected}")?;
        println!("Resposta descartada: {rejected}");
    }
    Ok(())
}

fn note(report: &mut File, label: &str, before: &Snapshot, after: &Snapshot) -> Result<()> {
    let changed = changes(before, after);
    let changed = if changed.is_empty() {
        "nada mudou"
    } else {
        &changed
    };
    println!("    {label}: {changed}");
    writeln!(report, "{label}: {changed}")?;
    Ok(())
}

/// `None` se o usuário pediu para sair.
fn ask(input: &Input, question: &str) -> Result<Option<String>> {
    loop {
        input.discard_pending();
        prompt(question)?;
        let line = input.recv().ok_or("a entrada acabou")?;
        if let Some(answer) = interpret(question, &line.text) {
            return Ok(answer);
        }
    }
}

fn app_is_running() -> bool {
    fs::read_dir("/proc").is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            fs::read_to_string(entry.path().join("comm")).is_ok_and(|name| name.trim() == "gf75")
        })
    })
}
