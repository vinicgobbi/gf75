// SPDX-License-Identifier: GPL-3.0-or-later

//! Valida o modo direto (comando `0x08`) no F75, um passo por vez (issue #36).
//!
//! Sem `--executar`, só mostra o que seria enviado, a partir do backup e sem
//! abrir o teclado. A ferramenta nunca grava a configuração nem a paleta: depois
//! de cada passo, relê os dois blocos e para se algum diferir do backup.

mod backup;

use std::error::Error;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gf75_core::{DeviceNode, DirectFrame, Keyboard, MAX_FRAME_RATE, Rgb, Snapshot};

const USAGE: &str = "uso: direto <arquivo de backup> <passos | todos> [--executar]
passos: quadro, sequencia, heartbeat, digitacao, cabo";
const BLUE: Rgb = Rgb::new(0x35, 0x84, 0xe4);
const ORANGE: Rgb = Rgb::new(0xed, 0x5b, 0x00);
const RED: Rgb = Rgb::new(0xff, 0x00, 0x00);
const GREEN: Rgb = Rgb::new(0x00, 0xff, 0x00);
/// Ritmo dos passos que não medem a taxa: 10 quadros por segundo.
const BASE_INTERVAL: Duration = Duration::from_millis(100);
const SEQUENCE_TIME: Duration = Duration::from_secs(5);
/// Intervalos testados para o heartbeat, do menor ao maior.
const HEARTBEATS_MS: [u64; 6] = [100, 200, 400, 800, 1600, 3200];
const HEARTBEAT_TIME: Duration = Duration::from_secs(6);
/// Tempo sem quadros entre os testes, para o teclado voltar ao efeito nativo.
const REST: Duration = Duration::from_secs(2);
/// Nunca acima de 20: o keylux relata perda de teclas a 25.
const TYPING_FPS: [u64; 3] = [10, 15, 20];
const TYPING_TIME: Duration = Duration::from_secs(60);
/// Um Enter repetido pelo teclado chega em poucos milissegundos; o de uma pessoa
/// leva bem mais.
const REPEATED_KEY: Duration = Duration::from_millis(50);
const SENTENCE: &str = "um pequeno jabuti xereta viu dez cegonhas felizes 0123456789";
const CABLE_TIME: Duration = Duration::from_secs(60);
const REOPEN_ATTEMPTS: u32 = 10;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Frame,
    Sequence,
    Heartbeat,
    Typing,
    Cable,
}

impl Step {
    const ALL: [Self; 5] = [
        Self::Frame,
        Self::Sequence,
        Self::Heartbeat,
        Self::Typing,
        Self::Cable,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Frame => "quadro",
            Self::Sequence => "sequencia",
            Self::Heartbeat => "heartbeat",
            Self::Typing => "digitacao",
            Self::Cable => "cabo",
        }
    }

    fn plan(self, color: Rgb) -> String {
        match self {
            Self::Frame => format!(
                "um quadro {color}; depois, a {} FPS, metade das posições em {RED} e metade em {GREEN}",
                fps(BASE_INTERVAL)
            ),
            Self::Sequence => format!(
                "{color} a {} FPS por {} s, e parar",
                fps(BASE_INTERVAL),
                SEQUENCE_TIME.as_secs()
            ),
            Self::Heartbeat => format!(
                "{color} por {} s com intervalos de {HEARTBEATS_MS:?} ms, até a cor não se manter",
                HEARTBEAT_TIME.as_secs()
            ),
            Self::Typing => format!(
                "cores em movimento a {TYPING_FPS:?} FPS, {} s cada, conferindo a digitação",
                TYPING_TIME.as_secs()
            ),
            Self::Cable => format!(
                "{color} a {} FPS até o cabo ser desconectado (no máximo {} s)",
                fps(BASE_INTERVAL),
                CABLE_TIME.as_secs()
            ),
        }
    }
}

enum Outcome {
    Continue,
    /// O usuário pediu para parar, ou o resultado impede os próximos passos.
    Stop,
}

/// Linha digitada e o momento em que chegou.
struct Line {
    at: Instant,
    text: String,
}

/// Linhas digitadas, lidas em outra thread para o envio não parar enquanto o
/// usuário responde.
struct Input(Receiver<Line>);

impl Input {
    fn spawn() -> Self {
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

    /// Descarta o que foi digitado antes da pergunta.
    fn discard_pending(&self) {
        while self.0.try_recv().is_ok() {}
    }
}

/// Teclado aberto, a cor do teste e o arquivo de respostas.
struct Session {
    keyboard: Keyboard,
    input: Input,
    report: File,
    color: Rgb,
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let count = args.len();
    args.retain(|arg| arg != "--executar");
    let execute = args.len() < count;
    let result = match args.split_first() {
        Some((path, names)) if !names.is_empty() => run(path, names, execute),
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

fn run(path: &str, names: &[String], execute: bool) -> Result<()> {
    let base = backup::load(path)?;
    if !base.config.is_fixed() {
        return Err("o backup precisa ter a cor fixa ativa".into());
    }
    let steps = parse(names)?;
    // A cor do teste precisa ser diferente da cor fixa, para ver a troca.
    let color = if base.lighting().color == Some(BLUE) {
        ORANGE
    } else {
        BLUE
    };

    println!(
        "Modo direto: {:02x?} + {} bytes ({} posições RGB)",
        DirectFrame::header(),
        3 * DirectFrame::LEDS,
        DirectFrame::LEDS
    );
    println!("Nenhuma gravação de configuração ou paleta. Releitura após cada passo.");
    for step in &steps {
        println!("  {}: {}", step.name(), step.plan(color));
    }
    if !execute {
        println!("\nNada foi enviado. Use --executar para testar no teclado.");
        return Ok(());
    }

    let mut keyboard = Keyboard::open(&DeviceNode::locate()?)?;
    if !keyboard.rejected_replies().is_empty() {
        return Err("resposta malformada na identificação; nada foi enviado".into());
    }
    if keyboard.snapshot()? != base {
        return Err("o teclado não está no estado do backup; nada foi enviado".into());
    }
    keyboard.set_frame_rate(MAX_FRAME_RATE)?;

    let (report, report_path) = create_report(path)?;
    let mut session = Session {
        keyboard,
        input: Input::spawn(),
        report,
        color,
    };
    println!("\nNão use os atalhos de iluminação do teclado durante o teste.");
    println!("Responda q para sair. Ao parar os quadros, o teclado deve voltar sozinho");
    println!("ao efeito nativo. Se a configuração mudar, restaure com:");
    println!("  cargo run -p gf75-core --example validar -- restaurar {path} --executar");

    for step in steps {
        println!("\n== {} ==", step.name());
        writeln!(session.report, "== {}", step.name())?;
        let outcome = match step {
            Step::Frame => frame(&mut session)?,
            Step::Sequence => sequence(&mut session)?,
            Step::Heartbeat => heartbeat(&mut session)?,
            Step::Typing => typing(&mut session)?,
            Step::Cable => cable(&mut session)?,
        };
        check(&mut session, &base, path)?;
        session.report.sync_all()?;
        if matches!(outcome, Outcome::Stop) {
            writeln!(session.report, "  interrompido")?;
            break;
        }
    }
    session.report.sync_all()?;
    println!("\nRespostas: {}", report_path.display());
    Ok(())
}

/// Espera o teclado voltar ao efeito nativo e confere os dois blocos.
fn check(session: &mut Session, base: &Snapshot, path: &str) -> Result<()> {
    thread::sleep(REST);
    let current = session.keyboard.snapshot()?;
    for rejected in session.keyboard.rejected_replies() {
        writeln!(session.report, "  resposta descartada: {rejected}")?;
    }
    if current != *base {
        let diff = changes(base, &current);
        writeln!(session.report, "  ESTADO MUDOU: {diff}")?;
        session.report.sync_all()?;
        return Err(format!(
            "a configuração ou a paleta mudou ({diff}). Nada mais será enviado.\n\
             Restaure com: cargo run -p gf75-core --example validar -- restaurar {path} --executar"
        )
        .into());
    }
    println!("  Configuração e paleta iguais ao backup.");
    writeln!(session.report, "  configuração e paleta iguais ao backup")?;
    Ok(())
}

fn frame(session: &mut Session) -> Result<Outcome> {
    let solid = DirectFrame::solid(session.color);
    println!(
        "  Um quadro {} será enviado. Tecle Enter assim que o teclado voltar ao efeito nativo.",
        session.color
    );
    session.input.discard_pending();
    session.keyboard.send_frame(&solid)?;
    let Some(back) = time_until_enter(session, Instant::now())? else {
        return Ok(Outcome::Stop);
    };
    let Some(changed) = ask(
        session,
        &format!("As teclas chegaram a mudar para {}? [s/n]", session.color),
    )?
    else {
        return Ok(Outcome::Stop);
    };
    record(session, "um quadro: mudou", &changed)?;
    record(session, "um quadro: volta ao nativo", &back)?;

    let mut colors = [GREEN; DirectFrame::LEDS];
    colors[..DirectFrame::LEDS / 2].fill(RED);
    let split = DirectFrame::from_colors(colors);
    println!(
        "  Enviando metade das posições em vermelho e metade em verde, a {} FPS.",
        fps(BASE_INTERVAL)
    );
    let frames = |_| split.clone();
    let Some(two) = ask_streaming(session, "Aparecem duas cores? [s/n]", BASE_INTERVAL, frames)?
    else {
        return Ok(Outcome::Stop);
    };
    let Some(where_) = ask_streaming(
        session,
        "Descreva onde aparece cada cor:",
        BASE_INTERVAL,
        frames,
    )?
    else {
        return Ok(Outcome::Stop);
    };
    record(session, "dividido: duas cores", &two)?;
    record(session, "dividido: descrição", &where_)?;
    Ok(Outcome::Continue)
}

fn sequence(session: &mut Session) -> Result<Outcome> {
    println!(
        "  Enviando {} a {} FPS por {} s...",
        session.color,
        fps(BASE_INTERVAL),
        SEQUENCE_TIME.as_secs()
    );
    println!("  Ao fim, tecle Enter assim que o teclado voltar ao efeito nativo.");
    session.input.discard_pending();
    let frames = alternating(session.color);
    let (sent, last) = stream_for(session, BASE_INTERVAL, SEQUENCE_TIME, frames)?;
    println!("  Envio parado ({sent} quadros).");
    let Some(back) = time_until_enter(session, last)? else {
        return Ok(Outcome::Stop);
    };
    record(session, "quadros enviados", &sent.to_string())?;
    record(session, "volta ao nativo", &back)?;
    let Some(shown) = ask(session, "A cor apareceu durante o envio? [s/n]")? else {
        return Ok(Outcome::Stop);
    };
    record(session, "cor apareceu", &shown)?;
    if shown == "n" {
        println!("  O 0x08 não agiu sem o modo por tecla. Pare e reavalie a etapa (#36).");
        record(session, "conclusão", "0x08 não age sem o modo por tecla")?;
        return Ok(Outcome::Stop);
    }
    let Some(stable) = ask(session, "Ficou estável, sem piscar? [s/n]")? else {
        return Ok(Outcome::Stop);
    };
    record(session, "estável", &stable)?;
    Ok(Outcome::Continue)
}

fn heartbeat(session: &mut Session) -> Result<Outcome> {
    let mut longest = None;
    for millis in HEARTBEATS_MS {
        let interval = Duration::from_millis(millis);
        println!(
            "  Intervalo de {millis} ms por {} s...",
            HEARTBEAT_TIME.as_secs()
        );
        stream_for(
            session,
            interval,
            HEARTBEAT_TIME,
            alternating(session.color),
        )?;
        let Some(held) = ask(
            session,
            "A cor se manteve o tempo todo, sem voltar ao efeito nativo? [s/n]",
        )?
        else {
            return Ok(Outcome::Stop);
        };
        record(session, &format!("{millis} ms: manteve"), &held)?;
        if held == "n" {
            break;
        }
        longest = Some(millis);
        thread::sleep(REST);
    }
    let result = longest.map_or("nenhum".into(), |millis| format!("{millis} ms"));
    println!("  Maior intervalo que manteve o modo direto: {result}.");
    record(session, "heartbeat", &result)?;
    Ok(Outcome::Continue)
}

fn typing(session: &mut Session) -> Result<Outcome> {
    println!("  Digite no próprio F75. Os quadros mudam de cor o tempo todo.");
    for rate in TYPING_FPS {
        let interval = Duration::from_millis(1000 / rate);
        println!(
            "\n  {rate} FPS: digite a frase e tecle Enter, repetindo até passar {} s.",
            TYPING_TIME.as_secs()
        );
        session.input.discard_pending();
        let start = Instant::now();
        let (mut right, mut typos) = (0, 0);
        let mut previous = start;
        let mut show = true;
        while start.elapsed() < TYPING_TIME {
            if show {
                println!("    {SENTENCE}");
            }
            show = true;
            let Some(Line { at, text }) = read_streaming(session, interval, rainbow)? else {
                return Ok(Outcome::Stop);
            };
            let gap = at.saturating_duration_since(previous);
            previous = at;
            let remaining = TYPING_TIME.saturating_sub(start.elapsed()).as_secs();
            let text = text.trim();
            if text.is_empty() {
                record(
                    session,
                    &format!("{rate} FPS: linha vazia"),
                    &format!("{} ms após a anterior", gap.as_millis()),
                )?;
                if gap >= REPEATED_KEY {
                    show = false;
                    continue;
                }
                println!("    Enter repetido em {} ms.", gap.as_millis());
            } else if text == SENTENCE {
                right += 1;
                println!("    Certo ({right}). Faltam {remaining} s.");
                continue;
            } else {
                println!("    Esperado: {SENTENCE}\n    Recebido: {text}");
            }
            let Some(own) = ask_streaming(
                session,
                "Foi erro seu de digitação? [s/n]",
                interval,
                rainbow,
            )?
            else {
                return Ok(Outcome::Stop);
            };
            record(session, &format!("{rate} FPS: diferença"), text)?;
            record(session, &format!("{rate} FPS: erro do usuário"), &own)?;
            if own == "n" {
                println!("  Possível perda ou repetição de tecla: envio parado.");
                println!("  Se o teclado não responder, desconecte e reconecte o cabo.");
                record(session, &format!("{rate} FPS"), "falha na digitação")?;
                return Ok(Outcome::Stop);
            }
            typos += 1;
        }
        let Some(odd) = ask(session, "Notou alguma tecla falhando ou repetindo? [s/n]")? else {
            return Ok(Outcome::Stop);
        };
        let summary = format!("{right} frases certas, {typos} erros do usuário, anomalia: {odd}");
        record(session, &format!("{rate} FPS"), &summary)?;
        if odd == "s" {
            println!("  Digitação afetada: parando antes de aumentar a taxa.");
            return Ok(Outcome::Stop);
        }
        thread::sleep(REST);
    }
    Ok(Outcome::Continue)
}

fn cable(session: &mut Session) -> Result<Outcome> {
    let frames = alternating(session.color);
    let mut sent = 0;
    println!(
        "  Desconecte o cabo do F75 enquanto os quadros são enviados (até {} s).",
        CABLE_TIME.as_secs()
    );
    let start = Instant::now();
    let failure = loop {
        if start.elapsed() >= CABLE_TIME {
            break None;
        }
        if let Err(error) = session.keyboard.send_frame(&frames(sent)) {
            break Some(error);
        }
        sent += 1;
        thread::sleep(BASE_INTERVAL);
    };
    let Some(error) = failure else {
        println!("  O envio não falhou; o cabo não foi desconectado.");
        record(session, "cabo", "não desconectado")?;
        return Ok(Outcome::Stop);
    };
    println!("  Envio interrompido, como esperado: {error}");
    record(session, "falha ao desconectar", &error.to_string())?;
    println!("  Reconecte o cabo e tecle Enter.");
    session.input.discard_pending();
    if session.input.0.recv().is_err() {
        return Ok(Outcome::Stop);
    }
    session.keyboard = reopen()?;
    session.keyboard.set_frame_rate(MAX_FRAME_RATE)?;
    let Some(native) = ask(
        session,
        "O teclado voltou no efeito nativo, com a mesma cor e brilho? [s/n]",
    )?
    else {
        return Ok(Outcome::Stop);
    };
    record(session, "volta após reconectar", &native)?;
    Ok(Outcome::Continue)
}

/// O nó hidraw pode mudar ao reconectar.
fn reopen() -> Result<Keyboard> {
    let mut last = None;
    for _ in 0..REOPEN_ATTEMPTS {
        match DeviceNode::locate().and_then(|node| Keyboard::open(&node)) {
            Ok(keyboard) => return Ok(keyboard),
            Err(error) => last = Some(error),
        }
        thread::sleep(Duration::from_secs(1));
    }
    Err(format!("o teclado não voltou: {}", last.expect("houve tentativas")).into())
}

/// Envia quadros no ritmo dado por um tempo. Devolve quantos foram enviados e
/// quando saiu o último.
fn stream_for(
    session: &mut Session,
    interval: Duration,
    duration: Duration,
    frames: impl Fn(u64) -> DirectFrame,
) -> Result<(u64, Instant)> {
    let start = Instant::now();
    let mut sent = 0;
    loop {
        session.keyboard.send_frame(&frames(sent))?;
        let last = Instant::now();
        sent += 1;
        let next = interval * u32::try_from(sent)?;
        if next >= duration {
            return Ok((sent, last));
        }
        thread::sleep((start + next).saturating_duration_since(Instant::now()));
    }
}

/// Tempo entre `since` e o Enter, em texto. `None` se o usuário pediu para sair.
fn time_until_enter(session: &mut Session, since: Instant) -> Result<Option<String>> {
    let Ok(line) = session.input.0.recv() else {
        return Ok(None);
    };
    if line.text.trim().eq_ignore_ascii_case("q") {
        return Ok(None);
    }
    let elapsed = line.at.saturating_duration_since(since);
    println!("    {} ms.", elapsed.as_millis());
    Ok(Some(format!(
        "{} ms (medido pelo Enter)",
        elapsed.as_millis()
    )))
}

/// Envia quadros no ritmo dado até chegar uma linha. `None` se a entrada acabou.
fn read_streaming(
    session: &mut Session,
    interval: Duration,
    frames: impl Fn(u64) -> DirectFrame,
) -> Result<Option<Line>> {
    let mut sent = 0;
    loop {
        session.keyboard.send_frame(&frames(sent))?;
        sent += 1;
        match session.input.0.recv_timeout(interval) {
            Ok(line) => return Ok(Some(line)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
        }
    }
}

/// Pergunta sem enviar quadros. `None` se o usuário pediu para sair.
fn ask(session: &mut Session, question: &str) -> Result<Option<String>> {
    loop {
        prompt(question)?;
        let Ok(line) = session.input.0.recv() else {
            return Ok(None);
        };
        if let Some(answer) = interpret(question, &line.text) {
            return Ok(answer);
        }
    }
}

/// Pergunta enquanto envia quadros, para o modo direto não cair.
fn ask_streaming(
    session: &mut Session,
    question: &str,
    interval: Duration,
    frames: impl Fn(u64) -> DirectFrame,
) -> Result<Option<String>> {
    loop {
        prompt(question)?;
        let Some(line) = read_streaming(session, interval, &frames)? else {
            return Ok(None);
        };
        if let Some(answer) = interpret(question, &line.text) {
            return Ok(answer);
        }
    }
}

fn prompt(question: &str) -> io::Result<()> {
    print!("    {question} ");
    io::stdout().flush()
}

/// `None` pede a pergunta de novo; `Some(None)`, sair.
fn interpret(question: &str, line: &str) -> Option<Option<String>> {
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

fn record(session: &mut Session, item: &str, answer: &str) -> io::Result<()> {
    writeln!(session.report, "  {item}: {answer}")
}

/// Alterna entre a cor e uma quase igual. O `gf75-core` não reenvia um quadro
/// igual ao anterior, e aqui cada quadro precisa ser enviado no ritmo pedido.
fn alternating(color: Rgb) -> impl Fn(u64) -> DirectFrame {
    let near = Rgb::new(color.r, color.g, color.b ^ 1);
    move |index| DirectFrame::solid(if index % 2 == 0 { color } else { near })
}

/// Arco-íris que se desloca a cada quadro, para todos mudarem de conteúdo.
fn rainbow(index: u64) -> DirectFrame {
    let mut colors = [Rgb::new(0, 0, 0); DirectFrame::LEDS];
    for (position, color) in (0u64..).zip(colors.iter_mut()) {
        *color = hue((index * 8 + position * 3) % 360);
    }
    DirectFrame::from_colors(colors)
}

/// Cor saturada no matiz dado, de 0 a 359 graus.
fn hue(degrees: u64) -> Rgb {
    let rising = u8::try_from(degrees % 60 * 255 / 60).unwrap_or(u8::MAX);
    let falling = u8::MAX - rising;
    match degrees / 60 {
        0 => Rgb::new(255, rising, 0),
        1 => Rgb::new(falling, 255, 0),
        2 => Rgb::new(0, 255, rising),
        3 => Rgb::new(0, falling, 255),
        4 => Rgb::new(rising, 0, 255),
        _ => Rgb::new(255, 0, falling),
    }
}

fn fps(interval: Duration) -> u128 {
    1000 / interval.as_millis()
}

fn parse(names: &[String]) -> Result<Vec<Step>> {
    if names == ["todos"] {
        return Ok(Step::ALL.to_vec());
    }
    names
        .iter()
        .map(|name| {
            Step::ALL
                .into_iter()
                .find(|step| step.name() == name)
                .ok_or_else(|| format!("passo inválido: {name}\n{USAGE}").into())
        })
        .collect()
}

fn changes(before: &Snapshot, after: &Snapshot) -> String {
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
fn create_report(backup: &str) -> Result<(File, PathBuf)> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let path = Path::new(backup).with_file_name(format!("direto-{seconds}.txt"));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    Ok((file, path))
}
