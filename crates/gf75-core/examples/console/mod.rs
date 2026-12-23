// SPDX-License-Identifier: GPL-3.0-or-later

//! Perguntas no terminal e arquivo de respostas das ferramentas de validação.

use std::error::Error;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gf75_core::Snapshot;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Linha digitada e o momento em que chegou.
pub struct Line {
    #[allow(dead_code, reason = "nem toda ferramenta mede o tempo das respostas")]
    pub at: Instant,
    pub text: String,
}

/// Linhas digitadas, lidas em outra thread para o envio de quadros não parar
/// enquanto o usuário responde.
pub struct Input(Receiver<Line>);

impl Input {
    pub fn spawn() -> Self {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            for text in io::stdin().lock().lines() {
                let Ok(text) = text else { break };
                let line = Line {
                    at: Instant::now(),
                    text,
                };
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self(receiver)
    }

    /// `None` se a entrada acabou.
    #[allow(dead_code, reason = "nem toda ferramenta espera sem enviar quadros")]
    pub fn recv(&self) -> Option<Line> {
        self.0.recv().ok()
    }

    /// `Ok(None)` se nada chegou no prazo; `Err` se a entrada acabou.
    #[allow(dead_code, reason = "nem toda ferramenta tem prazo para a resposta")]
    pub fn recv_timeout(&self, timeout: Duration) -> std::result::Result<Option<Line>, ()> {
        match self.0.recv_timeout(timeout) {
            Ok(line) => Ok(Some(line)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(()),
        }
    }

    /// Descarta o que foi digitado antes da pergunta.
    pub fn discard_pending(&self) {
        while self.0.try_recv().is_ok() {}
    }
}

pub fn prompt(question: &str) -> io::Result<()> {
    print!("    {question} ");
    io::stdout().flush()
}

/// `None` pede a pergunta de novo; `Some(None)`, sair. Uma pergunta terminada em
/// `[s/n]` só aceita `s` ou `n`.
pub fn interpret(question: &str, line: &str) -> Option<Option<String>> {
    let answer = line.trim();
    let lower = answer.to_lowercase();
    match lower.as_str() {
        "q" => Some(None),
        "" => None,
        "s" | "n" if question.ends_with("[s/n]") => Some(Some(lower)),
        _ if question.ends_with("[s/n]") => None,
        _ => Some(Some(answer.into())),
    }
}

/// Bytes diferentes entre dois estados, para o relato.
pub fn changes(before: &Snapshot, after: &Snapshot) -> String {
    let blocks: [(&str, &[u8], &[u8]); 2] = [
        (
            "configuração",
            before.config.as_bytes(),
            after.config.as_bytes(),
        ),
        (
            "paleta",
            before.palette.as_bytes(),
            after.palette.as_bytes(),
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
    list.join(", ")
}

/// Fica ao lado do backup, em uma pasta que o git ignora.
pub fn create_report(backup: &str, tool: &str) -> Result<(File, PathBuf)> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let path = Path::new(backup).with_file_name(format!("{tool}-{seconds}.txt"));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    Ok((file, path))
}
