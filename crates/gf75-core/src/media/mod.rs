// SPDX-License-Identifier: GPL-3.0-or-later

//! Detecção de mídia tocando, para o modo "por mídia" da reação ao áudio (issue #22).

mod detector;
mod mpris;

pub use detector::{
    DEFAULT_SILENCE_TIMEOUT, MediaDetector, MediaEvent, MediaState, POSITION_INTERVAL,
    PlaybackStatus, PlayerPhase, Suspension,
};
pub use mpris::{MediaError, MprisMonitor};
