// SPDX-License-Identifier: GPL-3.0-or-later

//! Ritmo do modo direto, conforme a seção "Modo direto" de `docs/protocolo.md`.

use std::time::{Duration, Instant};

use crate::{DirectFrame, Error};

/// Teto validado no teclado de referência. O keylux relata perda de teclas a 25.
pub const MAX_FRAME_RATE: u8 = 20;
pub const DEFAULT_FRAME_RATE: u8 = 15;
/// Com o quadro parado, reenvio bem antes dos cerca de 2 s em que o teclado volta
/// ao efeito nativo.
pub(crate) const KEEP_ALIVE: Duration = Duration::from_millis(500);
/// Depois do último quadro, prazo com folga para o teclado ter voltado ao efeito
/// nativo. Até lá, nenhuma gravação.
pub(crate) const RELEASE_TIME: Duration = Duration::from_secs(3);

/// O que fazer com um quadro pedido agora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pace {
    Send,
    /// Igual ao último, que ainda mantém o modo direto.
    Skip,
    /// Cedo demais para a taxa: esperar e então enviar.
    Wait(Duration),
}

/// Limita a taxa, evita reenviar quadros iguais e lembra até quando o modo direto
/// segura os LEDs.
#[derive(Debug)]
pub(crate) struct Pacer {
    interval: Duration,
    /// Último quadro do envio em curso. `None` depois de parar ou falhar.
    last: Option<DirectFrame>,
    sent_at: Option<Instant>,
}

impl Pacer {
    pub(crate) fn new() -> Self {
        Self {
            interval: interval(DEFAULT_FRAME_RATE),
            last: None,
            sent_at: None,
        }
    }

    /// De 1 a [`MAX_FRAME_RATE`] quadros por segundo.
    pub(crate) fn set_rate(&mut self, rate: u8) -> Result<(), Error> {
        if !(1..=MAX_FRAME_RATE).contains(&rate) {
            return Err(Error::InvalidFrameRate(rate));
        }
        self.interval = interval(rate);
        Ok(())
    }

    pub(crate) fn plan(&self, frame: &DirectFrame, now: Instant) -> Pace {
        let Some(sent_at) = self.sent_at else {
            return Pace::Send;
        };
        let elapsed = now.saturating_duration_since(sent_at);
        if self.last.as_ref() == Some(frame) && elapsed < KEEP_ALIVE {
            return Pace::Skip;
        }
        // Vale também depois de parar: a taxa nunca passa do limite.
        match self.interval.checked_sub(elapsed) {
            Some(wait) if !wait.is_zero() => Pace::Wait(wait),
            _ => Pace::Send,
        }
    }

    pub(crate) fn sent(&mut self, frame: &DirectFrame, at: Instant) {
        self.last = Some(frame.clone());
        self.sent_at = Some(at);
    }

    /// O próximo quadro é enviado mesmo que igual ao último.
    pub(crate) fn stop(&mut self) {
        self.last = None;
    }

    /// O modo direto ainda pode estar segurando os LEDs.
    pub(crate) fn holds_leds(&self, now: Instant) -> bool {
        self.sent_at
            .is_some_and(|at| now.saturating_duration_since(at) < RELEASE_TIME)
    }
}

fn interval(rate: u8) -> Duration {
    Duration::from_secs(1) / u32::from(rate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rgb;

    const MS: Duration = Duration::from_millis(1);

    fn frame(level: u8) -> DirectFrame {
        DirectFrame::solid(Rgb::new(level, 0, 0))
    }

    #[test]
    fn taxa_padrao_e_15_e_o_teto_e_20() {
        let mut pacer = Pacer::new();
        assert_eq!(pacer.interval, Duration::from_secs(1) / 15);
        for rate in [0, 21, 60, 255] {
            assert_eq!(pacer.set_rate(rate), Err(Error::InvalidFrameRate(rate)));
        }
        pacer.set_rate(20).unwrap();
        assert_eq!(pacer.interval, 50 * MS);
        pacer.set_rate(1).unwrap();
        assert_eq!(pacer.interval, 1000 * MS);
    }

    #[test]
    fn espera_o_intervalo_entre_quadros_diferentes() {
        let mut pacer = Pacer::new();
        pacer.set_rate(20).unwrap();
        let start = Instant::now();
        assert_eq!(pacer.plan(&frame(1), start), Pace::Send);
        pacer.sent(&frame(1), start);
        assert_eq!(pacer.plan(&frame(2), start), Pace::Wait(50 * MS));
        assert_eq!(pacer.plan(&frame(2), start + 30 * MS), Pace::Wait(20 * MS));
        assert_eq!(pacer.plan(&frame(2), start + 50 * MS), Pace::Send);
        assert_eq!(pacer.plan(&frame(2), start + 900 * MS), Pace::Send);
    }

    #[test]
    fn quadro_igual_so_e_reenviado_para_manter_o_modo() {
        let mut pacer = Pacer::new();
        let start = Instant::now();
        pacer.sent(&frame(1), start);
        for elapsed in [0, 100, 499] {
            assert_eq!(pacer.plan(&frame(1), start + elapsed * MS), Pace::Skip);
        }
        assert_eq!(pacer.plan(&frame(1), start + KEEP_ALIVE), Pace::Send);
        assert!(
            KEEP_ALIVE < Duration::from_secs(2),
            "o teclado volta em ~2 s"
        );
    }

    #[test]
    fn depois_de_parar_reenvia_o_mesmo_quadro_respeitando_a_taxa() {
        let mut pacer = Pacer::new();
        let start = Instant::now();
        pacer.sent(&frame(1), start);
        pacer.stop();
        assert!(matches!(pacer.plan(&frame(1), start), Pace::Wait(_)));
        assert_eq!(pacer.plan(&frame(1), start + 100 * MS), Pace::Send);
    }

    #[test]
    fn segura_os_leds_ate_o_prazo_depois_do_ultimo_quadro() {
        let mut pacer = Pacer::new();
        let start = Instant::now();
        assert!(!pacer.holds_leds(start));
        pacer.sent(&frame(1), start);
        pacer.stop();
        assert!(pacer.holds_leds(start + 2999 * MS));
        assert!(!pacer.holds_leds(start + RELEASE_TIME));
    }
}
