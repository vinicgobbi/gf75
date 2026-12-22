// SPDX-License-Identifier: GPL-3.0-or-later

//! Captura do áudio que sai pela saída padrão, pelo monitor do PipeWire.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use spa::param::format::{MediaSubtype, MediaType};
use spa::param::format_utils;
use spa::pod::Pod;

use super::AudioSource;

/// Amostras guardadas no máximo, cerca de 1 s a 48 kHz. Se ninguém as ler, as
/// mais antigas são descartadas.
const MAX_BUFFERED: usize = 48_000;
/// Uma entrega a cada ~21 ms a 48 kHz: poucas o bastante para gastar pouca CPU,
/// frequentes o bastante para 20 quadros por segundo.
const LATENCY: &str = "1024/48000";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioError {
    /// Não foi possível conectar ao PipeWire ou criar o stream.
    Unavailable(String),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(message) => write!(f, "PipeWire indisponível: {message}"),
        }
    }
}

impl std::error::Error for AudioError {}

impl From<pw::Error> for AudioError {
    fn from(error: pw::Error) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// O que a thread do PipeWire entrega à de quem lê.
#[derive(Default)]
struct Shared {
    samples: Mutex<VecDeque<f32>>,
    /// Zero enquanto o formato não foi negociado.
    rate: AtomicU32,
}

/// Captura em andamento. Ao ser descartada, desconecta o stream.
///
/// O stream não escolhe um dispositivo: o gerenciador de sessão do PipeWire o
/// liga ao monitor da saída padrão e o move quando ela muda. Ele é passivo: não
/// mantém a saída ativa, e sem som tocando nada chega.
pub struct Capture {
    shared: Arc<Shared>,
    quit: pw::channel::Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    pub fn start() -> Result<Self, AudioError> {
        let shared = Arc::new(Shared::default());
        let (quit, quit_receiver) = pw::channel::channel();
        let (ready, started) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("gf75-audio".into())
            .spawn({
                let shared = shared.clone();
                move || run(&shared, quit_receiver, &ready)
            })
            .map_err(|error| AudioError::Unavailable(error.to_string()))?;
        match started.recv() {
            Ok(Ok(())) => Ok(Self {
                shared,
                quit,
                thread: Some(thread),
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => {
                let _ = thread.join();
                Err(AudioError::Unavailable(
                    "a captura terminou ao iniciar".into(),
                ))
            }
        }
    }
}

impl AudioSource for Capture {
    fn sample_rate(&self) -> Option<u32> {
        Some(self.shared.rate.load(Ordering::Relaxed)).filter(|&rate| rate > 0)
    }

    fn drain(&mut self, out: &mut Vec<f32>) {
        let mut samples = self
            .shared
            .samples
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        out.extend(samples.drain(..));
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // Se a thread já terminou, não há quem receber.
        let _ = self.quit.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Formato negociado com o PipeWire.
#[derive(Default)]
struct Format {
    info: spa::param::audio::AudioInfoRaw,
}

/// Roda na thread do PipeWire até receber o pedido de parar.
fn run(
    shared: &Arc<Shared>,
    quit: pw::channel::Receiver<()>,
    ready: &mpsc::Sender<Result<(), AudioError>>,
) {
    pw::init();
    let mainloop = match connect(shared) {
        Ok(running) => running,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let Running {
        mainloop,
        _context,
        _core,
        _stream,
        _listener,
    } = mainloop;
    let _quit = quit.attach(mainloop.loop_(), {
        let mainloop = mainloop.clone();
        move |()| mainloop.quit()
    });
    let _ = ready.send(Ok(()));
    mainloop.run();
}

/// Objetos que precisam viver enquanto o laço roda.
struct Running {
    mainloop: pw::main_loop::MainLoopRc,
    _context: pw::context::ContextRc,
    _core: pw::core::CoreRc,
    _stream: pw::stream::StreamRc,
    _listener: pw::stream::StreamListener<Format>,
}

fn connect(shared: &Arc<Shared>) -> Result<Running, AudioError> {
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(None)?;
    let props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE => "Music",
        *pw::keys::STREAM_CAPTURE_SINK => "true",
        *pw::keys::NODE_PASSIVE => "true",
        *pw::keys::NODE_LATENCY => LATENCY,
        *pw::keys::NODE_NAME => "gf75",
        *pw::keys::NODE_DESCRIPTION => "GF75: reação ao áudio",
    };
    let stream = pw::stream::StreamRc::new(core.clone(), "gf75-audio", props)?;

    let rate_shared = shared.clone();
    let samples_shared = shared.clone();
    let listener = stream
        .add_local_listener_with_user_data(Format::default())
        .param_changed(move |_, format, id, param| {
            let Some(param) = param else { return };
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let Ok((MediaType::Audio, MediaSubtype::Raw)) = format_utils::parse_format(param)
            else {
                return;
            };
            if format.info.parse(param).is_ok() {
                rate_shared
                    .rate
                    .store(format.info.rate(), Ordering::Relaxed);
            }
        })
        .process(move |stream, format| {
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            let channels = format.info.channels() as usize;
            let Some(data) = buffer.datas_mut().first_mut() else {
                return;
            };
            if channels == 0 {
                return;
            }
            let offset = data.chunk().offset() as usize;
            let size = data.chunk().size() as usize;
            let Some(bytes) = data.data() else { return };
            let Some(bytes) = bytes.get(offset..offset + size) else {
                return;
            };
            let mut samples = samples_shared
                .samples
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            samples.extend(downmix(bytes, channels));
            let excess = samples.len().saturating_sub(MAX_BUFFERED);
            samples.drain(..excess);
        })
        .register()?;

    // Só o tipo das amostras é fixado; taxa e canais seguem os da saída.
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::F32LE);
    let object = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    };
    let values = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(object),
    )
    .map_err(|error| AudioError::Unavailable(format!("{error:?}")))?
    .0
    .into_inner();
    let pod = Pod::from_bytes(&values)
        .ok_or_else(|| AudioError::Unavailable("formato inválido".into()))?;
    stream.connect(
        spa::utils::Direction::Input,
        None,
        pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
        &mut [pod],
    )?;

    Ok(Running {
        mainloop,
        _context: context,
        _core: core,
        _stream: stream,
        _listener: listener,
    })
}

/// Média dos canais de amostras `f32` intercaladas.
fn downmix(bytes: &[u8], channels: usize) -> impl Iterator<Item = f32> + '_ {
    let (frames, _) = bytes.as_chunks::<4>();
    frames.chunks_exact(channels).map(move |frame| {
        frame
            .iter()
            .map(|&sample| f32::from_le_bytes(sample))
            .sum::<f32>()
            / channels as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistura_os_canais_em_um() {
        let bytes: Vec<u8> = [0.5f32, -0.5, 1.0, 0.0, 0.25]
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect();
        let mono: Vec<f32> = downmix(&bytes, 2).collect();
        assert_eq!(mono, [0.0, 0.5], "o quadro incompleto é descartado");
        assert_eq!(downmix(&bytes, 1).count(), 5);
    }
}
