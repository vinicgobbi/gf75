// SPDX-License-Identifier: GPL-3.0-or-later

//! Intensidade e bandas de frequência do áudio, sem depender de onde ele vem.

use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::Arc;
use std::time::Duration;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// Amostras analisadas de cada vez: ~43 ms a 48 kHz, com resolução de ~23 Hz,
/// fina o bastante para separar os graves.
pub const WINDOW: usize = 2048;
/// Abaixo disso, em dBFS, o nível é zero.
const FLOOR_DB: f32 = -60.0;
/// Abaixo disso, em dBFS, o áudio conta como silêncio.
pub const SILENCE_DB: f32 = -50.0;
/// Subida rápida, para acompanhar as batidas, e descida mais lenta, para não
/// piscar.
const ATTACK: Duration = Duration::from_millis(20);
const DECAY: Duration = Duration::from_millis(250);
/// Graves, médios e agudos, em Hz.
const BAND_LIMITS: [(f32, f32); BANDS] = [(20.0, 250.0), (250.0, 4000.0), (4000.0, 16000.0)];
pub const BANDS: usize = 3;

/// Origem das amostras, substituível por amostras sintéticas nos testes.
pub trait AudioSource {
    /// Taxa das amostras, em Hz. `None` enquanto o formato não foi negociado.
    fn sample_rate(&self) -> Option<u32>;

    /// Move para `out` as amostras mono que chegaram desde a última chamada.
    fn drain(&mut self, out: &mut Vec<f32>);
}

/// Níveis de um instante, já suavizados. Os níveis vão de 0 a 1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Levels {
    pub intensity: f32,
    /// Graves, médios e agudos.
    pub bands: [f32; BANDS],
    /// Nível da janela atual em dBFS, sem suavização.
    pub rms_db: f32,
    /// Abaixo de [`SILENCE_DB`].
    pub silent: bool,
}

pub struct Analyzer {
    rate: Option<u32>,
    samples: VecDeque<f32>,
    incoming: Vec<f32>,
    window: Vec<f32>,
    fft: Arc<dyn Fft<f32>>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    smoothed: Levels,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl Analyzer {
    pub fn new() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(WINDOW);
        let scratch = vec![Complex::default(); fft.get_inplace_scratch_len()];
        // Janela de Hann, para o som de uma banda não vazar para as outras.
        let window = (0..WINDOW)
            .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f32 / WINDOW as f32).cos())
            .collect();
        Self {
            rate: None,
            samples: VecDeque::from(vec![0.0; WINDOW]),
            incoming: Vec::new(),
            window,
            fft,
            spectrum: vec![Complex::default(); WINDOW],
            scratch,
            smoothed: Levels {
                rms_db: f32::NEG_INFINITY,
                silent: true,
                ..Levels::default()
            },
        }
    }

    /// Lê o que chegou da origem e devolve os níveis. `elapsed` é o tempo desde a
    /// chamada anterior, usado na suavização.
    pub fn update(&mut self, source: &mut impl AudioSource, elapsed: Duration) -> Levels {
        let rate = source.sample_rate();
        if rate != self.rate {
            // Com outra taxa, as amostras antigas já não correspondem às bandas.
            self.samples.iter_mut().for_each(|sample| *sample = 0.0);
            self.rate = rate;
        }
        self.incoming.clear();
        source.drain(&mut self.incoming);
        let keep = self.incoming.len().min(WINDOW);
        self.samples.drain(..keep);
        self.samples
            .extend(&self.incoming[self.incoming.len() - keep..]);

        let target = self.measure();
        self.smooth(target, elapsed)
    }

    /// Níveis da janela atual, sem suavização.
    fn measure(&mut self) -> Levels {
        let power = self.samples.iter().map(|s| s * s).sum::<f32>() / WINDOW as f32;
        let rms_db = 10.0 * power.log10();
        let Some(rate) = self.rate else {
            return Levels {
                rms_db,
                silent: true,
                ..Levels::default()
            };
        };

        for ((bin, sample), weight) in self
            .spectrum
            .iter_mut()
            .zip(&self.samples)
            .zip(&self.window)
        {
            *bin = Complex::new(sample * weight, 0.0);
        }
        self.fft
            .process_with_scratch(&mut self.spectrum, &mut self.scratch);

        // Potência de um seno de amplitude 1 com a janela de Hann, somada nas
        // frequências positivas: o nível máximo de uma banda.
        let reference = 3.0 * (WINDOW * WINDOW) as f32 / 32.0;
        let resolution = rate as f32 / WINDOW as f32;
        let nyquist = WINDOW / 2;
        let mut bands = [0.0; BANDS];
        for (level, (low, high)) in bands.iter_mut().zip(BAND_LIMITS) {
            let first = ((low / resolution).ceil() as usize).max(1);
            let last = ((high / resolution).ceil() as usize).min(nyquist);
            let power: f32 = self.spectrum[first.min(last)..last]
                .iter()
                .map(Complex::norm_sqr)
                .sum();
            *level = normalize(10.0 * (power / reference).log10());
        }
        Levels {
            intensity: normalize(rms_db + 3.0),
            bands,
            rms_db,
            silent: rms_db < SILENCE_DB,
        }
    }

    fn smooth(&mut self, target: Levels, elapsed: Duration) -> Levels {
        let follow = |current: &mut f32, target: f32| {
            let time = if target > *current { ATTACK } else { DECAY };
            let alpha = 1.0 - (-elapsed.as_secs_f32() / time.as_secs_f32()).exp();
            *current += (target - *current) * alpha;
        };
        follow(&mut self.smoothed.intensity, target.intensity);
        for (current, target) in self.smoothed.bands.iter_mut().zip(target.bands) {
            follow(current, target);
        }
        self.smoothed.rms_db = target.rms_db;
        self.smoothed.silent = target.silent;
        self.smoothed
    }
}

/// De dBFS para 0 a 1, com [`FLOOR_DB`] no zero.
fn normalize(db: f32) -> f32 {
    if db.is_nan() {
        return 0.0;
    }
    ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    /// Tempo longo o bastante para a suavização chegar ao valor final.
    const SETTLED: Duration = Duration::from_secs(10);

    /// Amostras sintéticas, entregues de uma vez.
    struct Synthetic {
        rate: Option<u32>,
        samples: Vec<f32>,
    }

    impl AudioSource for Synthetic {
        fn sample_rate(&self) -> Option<u32> {
            self.rate
        }

        fn drain(&mut self, out: &mut Vec<f32>) {
            out.append(&mut self.samples);
        }
    }

    fn sine(frequency: f32, amplitude: f32) -> Synthetic {
        let samples = (0..WINDOW * 2)
            .map(|n| amplitude * (2.0 * PI * frequency * n as f32 / RATE as f32).sin())
            .collect();
        Synthetic {
            rate: Some(RATE),
            samples,
        }
    }

    fn settled(mut source: Synthetic) -> Levels {
        Analyzer::new().update(&mut source, SETTLED)
    }

    #[test]
    fn silencio_zera_os_niveis() {
        let levels = settled(Synthetic {
            rate: Some(RATE),
            samples: vec![0.0; WINDOW],
        });
        assert!(levels.silent);
        assert_eq!(levels.intensity, 0.0);
        assert_eq!(levels.bands, [0.0; BANDS]);
    }

    #[test]
    fn cada_frequencia_cai_na_sua_banda() {
        for (frequency, band) in [(80.0, 0), (1000.0, 1), (8000.0, 2)] {
            let levels = settled(sine(frequency, 0.5));
            assert!(!levels.silent, "{frequency} Hz");
            let strongest = (0..BANDS)
                .max_by(|&a, &b| levels.bands[a].total_cmp(&levels.bands[b]))
                .unwrap();
            assert_eq!(strongest, band, "{frequency} Hz: {:?}", levels.bands);
            // -6 dBFS, perto de 0,9 numa escala que começa em -60.
            assert!(
                levels.bands[band] > 0.8,
                "{frequency} Hz: {:?}",
                levels.bands
            );
            for other in (0..BANDS).filter(|&other| other != band) {
                assert!(
                    levels.bands[other] < 0.4,
                    "{frequency} Hz: {:?}",
                    levels.bands
                );
            }
        }
    }

    #[test]
    fn intensidade_acompanha_o_volume() {
        let loud = settled(sine(440.0, 1.0)).intensity;
        let quiet = settled(sine(440.0, 0.01)).intensity;
        assert!(loud > 0.95, "{loud}");
        assert!(quiet > 0.0 && quiet < 0.4, "{quiet}");
        assert!(
            settled(sine(440.0, 0.002)).silent,
            "-57 dBFS conta como silêncio"
        );
        assert!(!settled(sine(440.0, 0.01)).silent);
    }

    #[test]
    fn sobe_rapido_e_desce_devagar() {
        let mut analyzer = Analyzer::new();
        let step = Duration::from_millis(66);
        let up = analyzer.update(&mut sine(440.0, 1.0), step).intensity;
        assert!(up > 0.9, "subida em um quadro: {up}");
        let mut silence = Synthetic {
            rate: Some(RATE),
            samples: vec![0.0; WINDOW],
        };
        let down = analyzer.update(&mut silence, step).intensity;
        assert!(down > 0.6 && down < up, "descida em um quadro: {down}");
        let later = analyzer.update(&mut silence, SETTLED).intensity;
        assert!(later < 0.01, "{later}");
    }

    #[test]
    fn sem_formato_nao_ha_bandas() {
        let mut source = sine(440.0, 1.0);
        source.rate = None;
        let levels = settled(source);
        assert!(levels.silent);
        assert_eq!(levels.bands, [0.0; BANDS]);
    }

    #[test]
    fn troca_de_taxa_descarta_o_audio_anterior() {
        let mut analyzer = Analyzer::new();
        analyzer.update(&mut sine(440.0, 1.0), SETTLED);
        let mut other = Synthetic {
            rate: Some(44_100),
            samples: Vec::new(),
        };
        let levels = analyzer.update(&mut other, SETTLED);
        assert!(levels.silent);
        assert!(levels.intensity < 0.01);
    }
}
