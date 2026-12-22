// SPDX-License-Identifier: GPL-3.0-or-later

//! Intensidade, bandas e espectro do áudio, sem depender de onde ele vem.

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
/// Faixa abaixo do som recente que vai de 0 a 1 no [`Levels::pulse`], em dB.
/// Entre uma batida e o intervalo, a música costuma cair de 6 a 15 dB.
const PULSE_RANGE_DB: f32 = 12.0;
/// A referência do som recente sobe rápido com o som mais alto e desce devagar,
/// para se ajustar ao volume sem acompanhar cada batida.
const REFERENCE_ATTACK: Duration = Duration::from_millis(100);
const REFERENCE_RELEASE: Duration = Duration::from_secs(4);
/// Subida rápida, para acompanhar as batidas, e descida mais lenta, para não
/// piscar.
const ATTACK: Duration = Duration::from_millis(20);
const DECAY: Duration = Duration::from_millis(250);
/// Sem amostras novas por esse tempo, o áudio conta como silêncio. Quando nada
/// toca, o PipeWire para de entregar amostras, e a janela ficaria com o fim do
/// último som. Os pacotes chegam a cada ~20 ms, então isso não ocorre com som.
const STARVED: Duration = Duration::from_millis(200);
/// Graves, médios e agudos, em Hz.
const BAND_LIMITS: [(f32, f32); BANDS] = [(20.0, 250.0), (250.0, 4000.0), (4000.0, 16000.0)];
pub const BANDS: usize = 3;
/// Faixas do [`Levels::spectrum`], espaçadas por igual na escala logarítmica,
/// como o ouvido percebe, de [`SPECTRUM_LOW`] a [`SPECTRUM_HIGH`] Hz.
pub const SPECTRUM: usize = 16;
const SPECTRUM_LOW: f32 = 40.0;
const SPECTRUM_HIGH: f32 = 16_000.0;
/// Faixa abaixo da faixa mais forte do som recente que vai de 0 a 1 no espectro,
/// em dB.
const SPECTRUM_RANGE_DB: f32 = 30.0;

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
    /// Nível em relação ao som dos últimos segundos: perto de 1 nas partes mais
    /// fortes e caindo nos intervalos, seja qual for o volume. É o que faz a
    /// reação variar com a música.
    pub pulse: f32,
    /// Graves, médios e agudos.
    pub bands: [f32; BANDS],
    /// Faixas de frequência, dos graves aos agudos, em relação à faixa mais forte
    /// dos últimos segundos. Com isso, as barras de um espectro variam em
    /// qualquer volume, como no ajuste automático de sensibilidade do cava.
    pub spectrum: [f32; SPECTRUM],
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
    /// Som recente, em dBFS, para o [`Levels::pulse`]. `None` até o primeiro som.
    reference_db: Option<f32>,
    /// Potência de cada faixa do espectro na janela atual, em dB.
    spectrum_db: [f32; SPECTRUM],
    /// Faixa mais forte do som recente, em dB, para o [`Levels::spectrum`].
    spectrum_reference_db: Option<f32>,
    /// Tempo desde as últimas amostras recebidas.
    starved: Duration,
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
            reference_db: None,
            spectrum_db: [f32::NEG_INFINITY; SPECTRUM],
            spectrum_reference_db: None,
            starved: Duration::ZERO,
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
        if self.incoming.is_empty() {
            self.starved += elapsed;
            if self.starved >= STARVED {
                self.samples.iter_mut().for_each(|sample| *sample = 0.0);
            }
        } else {
            self.starved = Duration::ZERO;
        }
        let keep = self.incoming.len().min(WINDOW);
        self.samples.drain(..keep);
        self.samples
            .extend(&self.incoming[self.incoming.len() - keep..]);

        let mut target = self.measure();
        target.pulse = self.pulse(&target, elapsed);
        target.spectrum = self.spectrum(&target, elapsed);
        self.smooth(target, elapsed)
    }

    /// Níveis da janela atual, sem suavização.
    fn measure(&mut self) -> Levels {
        let power = self.samples.iter().map(|s| s * s).sum::<f32>() / WINDOW as f32;
        let rms_db = 10.0 * power.log10();
        self.spectrum_db = [f32::NEG_INFINITY; SPECTRUM];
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
        let step = (SPECTRUM_HIGH / SPECTRUM_LOW).powf(1.0 / SPECTRUM as f32);
        for (index, db) in self.spectrum_db.iter_mut().enumerate() {
            let low = SPECTRUM_LOW * step.powi(index as i32);
            let first = ((low / resolution).ceil() as usize).clamp(1, nyquist - 1);
            // Pelo menos uma frequência da FFT, mesmo nos graves, onde as faixas
            // são mais estreitas que a resolução.
            let last = ((low * step / resolution).ceil() as usize).clamp(first + 1, nyquist);
            let power: f32 = self.spectrum[first..last]
                .iter()
                .map(Complex::norm_sqr)
                .sum();
            *db = 10.0 * (power / reference).log10();
        }
        Levels {
            intensity: normalize(rms_db + 3.0),
            // Dependem do som recente: calculados em `pulse` e em `spectrum`.
            pulse: 0.0,
            spectrum: [0.0; SPECTRUM],
            bands,
            rms_db,
            silent: rms_db < SILENCE_DB,
        }
    }

    /// Nível da janela em relação à referência do som recente, que também avança.
    /// Em silêncio, a referência fica parada e o nível é zero.
    fn pulse(&mut self, target: &Levels, elapsed: Duration) -> f32 {
        if target.silent || !target.rms_db.is_finite() {
            return 0.0;
        }
        let reference = self.reference_db.get_or_insert(target.rms_db);
        let time = if target.rms_db > *reference {
            REFERENCE_ATTACK
        } else {
            REFERENCE_RELEASE
        };
        let alpha = 1.0 - (-elapsed.as_secs_f32() / time.as_secs_f32()).exp();
        *reference += (target.rms_db - *reference) * alpha;
        ((target.rms_db - (*reference - PULSE_RANGE_DB)) / PULSE_RANGE_DB).clamp(0.0, 1.0)
    }

    /// Faixas do espectro em relação à faixa mais forte do som recente, que também
    /// avança. Em silêncio, a referência fica parada e as faixas são zero.
    fn spectrum(&mut self, target: &Levels, elapsed: Duration) -> [f32; SPECTRUM] {
        let strongest = self
            .spectrum_db
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        if target.silent || !strongest.is_finite() {
            return [0.0; SPECTRUM];
        }
        let reference = self.spectrum_reference_db.get_or_insert(strongest);
        let time = if strongest > *reference {
            REFERENCE_ATTACK
        } else {
            REFERENCE_RELEASE
        };
        let alpha = 1.0 - (-elapsed.as_secs_f32() / time.as_secs_f32()).exp();
        *reference += (strongest - *reference) * alpha;
        let bottom = *reference - SPECTRUM_RANGE_DB;
        self.spectrum_db.map(|db| {
            if db.is_finite() {
                ((db - bottom) / SPECTRUM_RANGE_DB).clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
    }

    fn smooth(&mut self, target: Levels, elapsed: Duration) -> Levels {
        let follow = |current: &mut f32, target: f32| {
            let time = if target > *current { ATTACK } else { DECAY };
            let alpha = 1.0 - (-elapsed.as_secs_f32() / time.as_secs_f32()).exp();
            *current += (target - *current) * alpha;
        };
        follow(&mut self.smoothed.intensity, target.intensity);
        follow(&mut self.smoothed.pulse, target.pulse);
        for (current, target) in self.smoothed.bands.iter_mut().zip(target.bands) {
            follow(current, target);
        }
        for (current, target) in self.smoothed.spectrum.iter_mut().zip(target.spectrum) {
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

    /// Analisa `amplitude` por `millis`, em passos de quadro, e devolve o último nível.
    fn play(analyzer: &mut Analyzer, amplitude: f32, millis: u64) -> Levels {
        let step = Duration::from_millis(66);
        let mut levels = Levels::default();
        for _ in 0..millis / 66 {
            levels = analyzer.update(&mut sine(440.0, amplitude), step);
        }
        levels
    }

    #[test]
    fn pulso_varia_com_a_musica_em_qualquer_volume() {
        for loud in [1.0, 0.1, 0.02] {
            let mut analyzer = Analyzer::new();
            // Som forte por um tempo: o pulso fica no máximo.
            let strong = play(&mut analyzer, loud, 2000).pulse;
            assert!(strong > 0.95, "{loud}: {strong}");
            // Um intervalo 6 dB abaixo cai para perto da metade.
            let gap = play(&mut analyzer, loud / 2.0, 500).pulse;
            assert!(gap > 0.35 && gap < 0.65, "{loud}: {gap}");
            // A batida seguinte volta ao máximo.
            let beat = play(&mut analyzer, loud, 200).pulse;
            assert!(beat > 0.9, "{loud}: {beat}");
        }
    }

    #[test]
    fn pulso_se_ajusta_a_uma_parte_mais_baixa() {
        let mut analyzer = Analyzer::new();
        play(&mut analyzer, 1.0, 2000);
        // Logo depois de cair 12 dB, o pulso desce, limitado só pela suavização.
        let drop = play(&mut analyzer, 0.25, 600).pulse;
        assert!(drop < 0.2, "logo depois da queda de 12 dB: {drop}");
        let adapted = play(&mut analyzer, 0.25, 15_000).pulse;
        assert!(adapted > 0.9, "depois de alguns segundos: {adapted}");
    }

    #[test]
    fn silencio_zera_o_pulso_sem_mexer_na_referencia() {
        let mut analyzer = Analyzer::new();
        play(&mut analyzer, 0.5, 2000);
        let quiet = play(&mut analyzer, 0.0, 10_000);
        assert!(quiet.silent && quiet.pulse < 0.01, "{}", quiet.pulse);
        // O som volta no mesmo volume: no máximo de novo, sem reaprender.
        let back = play(&mut analyzer, 0.5, 200).pulse;
        assert!(back > 0.9, "{back}");
    }

    /// Faixa do espectro com o maior nível.
    fn peak(levels: &Levels) -> usize {
        (0..SPECTRUM)
            .max_by(|&a, &b| levels.spectrum[a].total_cmp(&levels.spectrum[b]))
            .unwrap()
    }

    #[test]
    fn espectro_vai_dos_graves_aos_agudos() {
        let mut last = 0;
        for frequency in [50.0, 120.0, 400.0, 1000.0, 3000.0, 8000.0, 14_000.0] {
            let levels = settled(sine(frequency, 0.3));
            let band = peak(&levels);
            assert!(band >= last, "{frequency} Hz na faixa {band}, antes {last}");
            assert!(levels.spectrum[band] > 0.95, "{frequency} Hz: {levels:?}");
            last = band;
        }
        assert_eq!(peak(&settled(sine(50.0, 0.3))), 0);
        assert_eq!(peak(&settled(sine(14_000.0, 0.3))), SPECTRUM - 1);
    }

    #[test]
    fn espectro_nao_depende_do_volume() {
        let loud = settled(sine(1000.0, 1.0));
        let quiet = settled(sine(1000.0, 0.01));
        assert_eq!(peak(&loud), peak(&quiet));
        assert!(quiet.spectrum[peak(&quiet)] > 0.95, "{quiet:?}");
        // Longe do seno, as faixas ficam baixas, nos dois volumes.
        assert!(loud.spectrum[0] < 0.3 && quiet.spectrum[0] < 0.3);
    }

    #[test]
    fn silencio_zera_o_espectro() {
        let mut analyzer = Analyzer::new();
        analyzer.update(&mut sine(1000.0, 0.5), SETTLED);
        let mut silence = Synthetic {
            rate: Some(RATE),
            samples: vec![0.0; WINDOW],
        };
        let levels = analyzer.update(&mut silence, SETTLED);
        assert_eq!(levels.spectrum, [0.0; SPECTRUM]);
    }

    #[test]
    fn sem_formato_nao_ha_bandas() {
        let mut source = sine(440.0, 1.0);
        source.rate = None;
        let levels = settled(source);
        assert!(levels.silent);
        assert_eq!(levels.bands, [0.0; BANDS]);
        assert_eq!(levels.spectrum, [0.0; SPECTRUM]);
    }

    #[test]
    fn sem_amostras_novas_conta_como_silencio() {
        let mut analyzer = Analyzer::new();
        let step = Duration::from_millis(66);
        analyzer.update(&mut sine(1000.0, 0.5), SETTLED);
        let mut idle = Synthetic {
            rate: Some(RATE),
            samples: Vec::new(),
        };
        // Um quadro sem amostras ainda é o som de antes: os pacotes podem atrasar.
        let late = analyzer.update(&mut idle, step);
        assert!(!late.silent);
        // Depois de um tempo, é silêncio, e o espectro não fica parado no fim do som.
        let mut levels = late;
        for _ in 0..4 {
            levels = analyzer.update(&mut idle, step);
        }
        assert!(levels.silent);
        // Os níveis descem com a suavização, até zerar.
        let levels = analyzer.update(&mut idle, SETTLED);
        assert!(levels.silent);
        assert!(
            levels.spectrum.iter().all(|band| *band < 0.01),
            "{levels:?}"
        );
        assert!(levels.pulse < 0.01, "{}", levels.pulse);
        // O som volta assim que as amostras voltam.
        assert!(!analyzer.update(&mut sine(1000.0, 0.5), step).silent);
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
