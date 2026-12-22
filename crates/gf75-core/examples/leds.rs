// SPDX-License-Identifier: GPL-3.0-or-later

//! Mapeia as posições do modo direto para as teclas do layout (issue #38).
//!
//! `varrer` acende uma posição por vez e pergunta qual tecla acendeu. `conferir`
//! pinta o teclado a partir de um mapa pronto. Sem `--executar`, só mostra o que
//! seria enviado, sem abrir o teclado. Nada é gravado na configuração nem na
//! paleta: o teclado volta sozinho ao efeito nativo quando os quadros param.

mod backup;
mod console;

use std::collections::BTreeMap;
use std::error::Error;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use console::{Input, changes, create_report, interpret, prompt};
use gf75_core::{DeviceNode, DirectFrame, Key, Keyboard, Layout, Rgb, Snapshot};

const USAGE: &str = "uso: leds <arquivo de backup> varrer [mapa a continuar] [--executar]
     leds <arquivo de backup> conferir <mapa> [--executar]";
/// Hipótese do keylux: a ordem segue as colunas da matriz, de 6 posições cada.
const ROWS: usize = 6;
const WHITE: Rgb = Rgb::new(0xff, 0xff, 0xff);
const BLACK: Rgb = Rgb::new(0, 0, 0);
/// Uma cor por fileira, de cima para baixo.
const ROW_COLORS: [Rgb; ROWS] = [
    Rgb::new(0xff, 0x00, 0x00),
    Rgb::new(0xff, 0x80, 0x00),
    Rgb::new(0xff, 0xff, 0x00),
    Rgb::new(0x00, 0xff, 0x00),
    Rgb::new(0x00, 0x40, 0xff),
    Rgb::new(0xff, 0x00, 0xff),
];
/// Ritmo enquanto o usuário responde. Quadros iguais só são reenviados para
/// manter o modo direto.
const TICK: Duration = Duration::from_millis(100);
/// Tempo para o teclado voltar ao efeito nativo antes da releitura.
const REST: Duration = Duration::from_secs(3);
/// Linha do mapa: `led 12 = esc`, ou `led 13 = -` se nada acendeu.
const ENTRY: &str = "led ";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Posição do quadro e a tecla que acendeu, se alguma.
type Map = BTreeMap<usize, Option<String>>;

struct Session {
    keyboard: Keyboard,
    input: Input,
    report: File,
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let count = args.len();
    args.retain(|arg| arg != "--executar");
    let execute = args.len() < count;
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [backup, "varrer"] => scan(backup, None, execute),
        [backup, "varrer", map] => scan(backup, Some(map), execute),
        [backup, "conferir", map] => verify(backup, map, execute),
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

fn scan(backup: &str, resume: Option<&str>, execute: bool) -> Result<()> {
    let base = backup::load(backup)?;
    let layout = Layout::f75();
    let rows = rows(&layout);
    let mut map = match resume {
        Some(path) => load_map(path, &layout)?,
        None => Map::new(),
    };
    let first = map.keys().next_back().map_or(0, |last| last + 1);
    if first >= DirectFrame::LEDS {
        return Err("o mapa já tem todas as posições".into());
    }
    println!(
        "Varredura das posições {first} a {}: uma por vez em branco, as outras apagadas.",
        DirectFrame::LEDS - 1
    );
    println!("Nenhuma gravação de configuração ou paleta.");
    if !execute {
        println!("\nNada foi enviado. Use --executar para testar no teclado.");
        return Ok(());
    }

    let keyboard = connect(&base)?;
    let (report, report_path) = match resume {
        Some(path) => (
            OpenOptions::new().append(true).open(path)?,
            PathBuf::from(path),
        ),
        None => create_report(backup, "leds")?,
    };
    let mut session = Session::new(keyboard, report);
    println!("\nResponda com o nome ou a legenda da tecla (ex.: esc, F1, left_shift),");
    println!("\"nada\" se nenhuma acendeu, Enter para aceitar o palpite ou q para parar.");
    println!("Mapa: {}", report_path.display());

    for index in first..DirectFrame::LEDS {
        let mut colors = [BLACK; DirectFrame::LEDS];
        colors[index] = WHITE;
        let frame = DirectFrame::from_colors(colors);
        let guess = predict(index, &map, &rows);
        let Some(key) = ask_key(&mut session, &layout, &map, index, guess, &frame)? else {
            break;
        };
        writeln!(
            session.report,
            "{ENTRY}{index} = {}",
            key.as_deref().unwrap_or("-")
        )?;
        session.report.sync_all()?;
        map.insert(index, key);
    }

    session.keyboard.stop_frames();
    let missing: Vec<&str> = layout
        .keys
        .iter()
        .filter(|key| !map.values().flatten().any(|id| *id == key.id))
        .map(|key| key.id.as_str())
        .collect();
    if missing.is_empty() {
        println!("\nTodas as {} teclas foram encontradas.", layout.keys.len());
    } else {
        println!("\nTeclas ainda sem posição: {}", missing.join(", "));
    }
    check(&mut session, &base)
}

/// `None` se o usuário pediu para parar; `Some(None)` se nada acendeu.
fn ask_key(
    session: &mut Session,
    layout: &Layout,
    map: &Map,
    index: usize,
    guess: Option<&Key>,
    frame: &DirectFrame,
) -> Result<Option<Option<String>>> {
    let hint = guess.map_or(String::new(), |key| format!(" [Enter = {}]", describe(key)));
    loop {
        prompt(&format!("Posição {index}: qual tecla acendeu?{hint}"))?;
        let Some(text) = read_streaming(session, frame)? else {
            return Ok(None);
        };
        let answer = text.trim().to_lowercase();
        let key = match answer.as_str() {
            "q" => return Ok(None),
            "nada" | "-" => return Ok(Some(None)),
            "" => match guess {
                Some(key) => key,
                None => continue,
            },
            _ => {
                let found = find(layout, &answer);
                match found[..] {
                    [key] => key,
                    [] => {
                        println!("    Nenhuma tecla com esse nome ou legenda.");
                        continue;
                    }
                    _ => {
                        let ids: Vec<&str> = found.iter().map(|key| key.id.as_str()).collect();
                        println!("    Mais de uma tecla; use o nome: {}", ids.join(", "));
                        continue;
                    }
                }
            }
        };
        if let Some((other, _)) = map.iter().find(|(_, id)| id.as_deref() == Some(&key.id)) {
            println!("    {} já está na posição {other}.", key.id);
            continue;
        }
        return Ok(Some(Some(key.id.clone())));
    }
}

fn verify(backup: &str, path: &str, execute: bool) -> Result<()> {
    let base = backup::load(backup)?;
    let layout = Layout::f75();
    let map = load_map(path, &layout)?;
    let mapped: Vec<(&Key, usize)> = layout
        .keys
        .iter()
        .filter_map(|key| {
            let index = map.iter().find(|(_, id)| id.as_deref() == Some(&key.id))?.0;
            Some((key, *index))
        })
        .collect();
    println!(
        "Conferência de {} de {} teclas: uma cor por fileira e um gradiente da esquerda para a direita.",
        mapped.len(),
        layout.keys.len()
    );
    println!("Nenhuma gravação de configuração ou paleta.");
    if !execute {
        println!("\nNada foi enviado. Use --executar para testar no teclado.");
        return Ok(());
    }

    let keyboard = connect(&base)?;
    let (report, report_path) = create_report(backup, "leds-conferencia")?;
    let mut session = Session::new(keyboard, report);
    writeln!(session.report, "mapa: {path}")?;

    let rows = rows(&layout);
    let by_row = paint(&mapped, |key| {
        let row = rows
            .iter()
            .position(|row| row.iter().any(|other| other.id == key.id))
            .unwrap_or(0);
        ROW_COLORS[row % ROWS]
    });
    let width = layout.case.width;
    let gradient = paint(&mapped, |key| {
        let center = key.rect.x + key.rect.width / 2.0;
        // De vermelho, à esquerda, a magenta, à direita.
        let degrees = (center / width * 300.0).clamp(0.0, 359.0);
        hue(degrees as u16)
    });
    for (name, frame, question) in [
        (
            "fileiras",
            by_row,
            "Cada fileira está em uma cor só (vermelho, laranja, amarelo, verde, azul, magenta), sem teclas apagadas? [s/n]",
        ),
        (
            "gradiente",
            gradient,
            "As cores mudam aos poucos da esquerda para a direita, sem teclas fora da ordem? [s/n]",
        ),
    ] {
        println!("\n  {name}");
        let Some(right) = ask_streaming(&mut session, question, &frame)? else {
            break;
        };
        writeln!(session.report, "{name}: {right}")?;
        if right == "n" {
            let Some(wrong) = ask_streaming(&mut session, "Quais teclas estão erradas?", &frame)?
            else {
                break;
            };
            writeln!(session.report, "{name}, erradas: {wrong}")?;
        }
        session.report.sync_all()?;
    }
    session.keyboard.stop_frames();
    check(&mut session, &base)?;
    println!("\nRespostas: {}", report_path.display());
    Ok(())
}

impl Session {
    fn new(keyboard: Keyboard, report: File) -> Self {
        Self {
            keyboard,
            input: Input::spawn(),
            report,
        }
    }
}

/// Abre o teclado e exige o estado do backup.
fn connect(base: &Snapshot) -> Result<Keyboard> {
    let mut keyboard = Keyboard::open(&DeviceNode::locate()?)?;
    if !keyboard.rejected_replies().is_empty() {
        return Err("resposta malformada na identificação; nada foi enviado".into());
    }
    if keyboard.snapshot()? != *base {
        return Err("o teclado não está no estado do backup; nada foi enviado".into());
    }
    Ok(keyboard)
}

/// Espera o teclado voltar ao efeito nativo e confere os dois blocos.
fn check(session: &mut Session, base: &Snapshot) -> Result<()> {
    thread::sleep(REST);
    let current = session.keyboard.snapshot()?;
    if current != *base {
        let diff = changes(base, &current);
        writeln!(session.report, "ESTADO MUDOU: {diff}")?;
        return Err(format!("a configuração ou a paleta mudou: {diff}").into());
    }
    println!("Configuração e paleta iguais ao backup.");
    Ok(())
}

/// Mantém o quadro aceso até chegar uma linha. `None` se a entrada acabou.
fn read_streaming(session: &mut Session, frame: &DirectFrame) -> Result<Option<String>> {
    session.input.discard_pending();
    loop {
        session.keyboard.send_frame(frame)?;
        match session.input.recv_timeout(TICK) {
            Ok(Some(line)) => return Ok(Some(line.text)),
            Ok(None) => {}
            Err(()) => return Ok(None),
        }
    }
}

fn ask_streaming(
    session: &mut Session,
    question: &str,
    frame: &DirectFrame,
) -> Result<Option<String>> {
    loop {
        prompt(question)?;
        let Some(text) = read_streaming(session, frame)? else {
            return Ok(None);
        };
        if let Some(answer) = interpret(question, &text) {
            return Ok(answer);
        }
    }
}

/// Palpite pela hipótese das colunas: a posição `index` fica na fileira
/// `index % 6`, logo à direita da última tecla encontrada nessa fileira.
fn predict<'a>(index: usize, map: &Map, rows: &[Vec<&'a Key>]) -> Option<&'a Key> {
    let row = &rows.get(index % ROWS)?;
    let previous = (0..index)
        .rev()
        .filter(|earlier| earlier % ROWS == index % ROWS)
        .find_map(|earlier| map.get(&earlier)?.as_deref());
    let next = match previous {
        Some(id) => {
            let position = row.iter().position(|key| key.id == id)?;
            row.get(position + 1)?
        }
        None => row.first()?,
    };
    let taken = map.values().flatten().any(|id| *id == next.id);
    (!taken).then_some(*next)
}

/// Teclas agrupadas por fileira, de cima para baixo e da esquerda para a direita.
fn rows(layout: &Layout) -> Vec<Vec<&Key>> {
    let mut rows: BTreeMap<i32, Vec<&Key>> = BTreeMap::new();
    for key in &layout.keys {
        // As fileiras do F75 começam em múltiplos de 0,25 u.
        let row = (key.rect.y * 4.0).round() as i32;
        rows.entry(row).or_default().push(key);
    }
    let mut rows: Vec<Vec<&Key>> = rows.into_values().collect();
    for row in &mut rows {
        row.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
    }
    rows
}

fn find<'a>(layout: &'a Layout, answer: &str) -> Vec<&'a Key> {
    let by_id: Vec<&Key> = layout.keys.iter().filter(|key| key.id == answer).collect();
    if !by_id.is_empty() {
        return by_id;
    }
    layout
        .keys
        .iter()
        .filter(|key| !key.label.is_empty() && key.label.to_lowercase() == answer)
        .collect()
}

fn describe(key: &Key) -> String {
    if key.label.is_empty() || key.label.to_lowercase() == key.id {
        key.id.clone()
    } else {
        format!("{} ({})", key.label, key.id)
    }
}

fn load_map(path: &str, layout: &Layout) -> Result<Map> {
    let text = std::fs::read_to_string(path)?;
    let mut map = Map::new();
    for line in text.lines() {
        let Some(entry) = line.trim().strip_prefix(ENTRY) else {
            continue;
        };
        let (index, id) = entry
            .split_once(" = ")
            .ok_or_else(|| format!("linha inválida no mapa: {line}"))?;
        let index: usize = index.parse()?;
        if index >= DirectFrame::LEDS {
            return Err(format!("posição fora do quadro: {index}").into());
        }
        let key = match id {
            "-" => None,
            id if layout.key(id).is_some() => Some(id.to_string()),
            id => return Err(format!("tecla desconhecida no mapa: {id}").into()),
        };
        if map.insert(index, key).is_some() {
            return Err(format!("posição repetida no mapa: {index}").into());
        }
    }
    Ok(map)
}

fn paint(mapped: &[(&Key, usize)], color: impl Fn(&Key) -> Rgb) -> DirectFrame {
    let mut colors = [BLACK; DirectFrame::LEDS];
    for &(key, index) in mapped {
        colors[index] = color(key);
    }
    DirectFrame::from_colors(colors)
}

/// Cor saturada no matiz dado, de 0 a 359 graus.
fn hue(degrees: u16) -> Rgb {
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
