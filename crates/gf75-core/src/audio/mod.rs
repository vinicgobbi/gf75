// SPDX-License-Identifier: GPL-3.0-or-later

//! Áudio de saída do computador, para a reação ao áudio (issue #22).

mod analysis;
mod capture;

pub use analysis::{Analyzer, AudioSource, BANDS, Levels, SILENCE_DB, SPECTRUM};
pub use capture::{AudioError, Capture};
