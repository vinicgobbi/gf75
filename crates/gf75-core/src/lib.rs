// SPDX-License-Identifier: GPL-3.0-or-later

//! Comunicação com o teclado Epomaker x Aula F75, sem dependência de GTK.
//!
//! O protocolo e os comandos permitidos estão em `docs/protocolo.md`. A API
//! pública não oferece envio de bytes arbitrários.

mod accent;
mod audio;
mod bus;
mod channel;
mod color;
mod detect;
mod direct;
mod draft;
mod effect;
mod engine;
mod error;
mod identity;
mod keyboard;
mod layout;
mod media;
mod model;
mod notes;
mod policy;
mod preview;
mod protocol;
mod reaction;
mod sleep;
mod states;
mod transport;
mod update;

pub use accent::{Accent, AccentError, AccentPortal, AccentWatcher, SessionPortal};
pub use audio::{Analyzer, AudioError, AudioSource, BANDS, Capture, Levels, SILENCE_DB, SPECTRUM};
pub use channel::Channel;
pub use color::Rgb;
pub use detect::{Connection, Watcher};
pub use direct::{DEFAULT_FRAME_RATE, MAX_FRAME_RATE, RELEASE_TIME as DIRECT_RELEASE_TIME};
pub use draft::Draft;
pub use effect::Effect;
pub use engine::{Backend, MediaSource, ReactionEngine, ReactionSettings, SystemBackend};
pub use error::Error;
pub use identity::{HidInterface, UsbIdentity};
pub use keyboard::{Change, Keyboard, Lighting, Mode, Settings, Snapshot, Style};
pub use layout::{Case, Key, Knob, Layout, LayoutError, Rect};
pub use media::{
    DEFAULT_SILENCE_TIMEOUT, MediaDetector, MediaError, MediaEvent, MediaState, MprisMonitor,
    POSITION_INTERVAL, PlaybackStatus, PlayerPhase, Suspension,
};
pub use model::{Features, Mismatch, Revision};
pub use notes::{Block, Span};
pub use policy::{Activation, ReactionPolicy};
pub use preview::{Accuracy, Frame, Led, Scene, StaticScene};
pub use protocol::{Config, DirectFrame, Palette, ReadCommand, Signature, WriteCommand};
pub use reaction::{
    ColorSource, DEFAULT_REACTION_COLOR, IDLE_LEVEL, Reaction, ReactionEffect, ReactionFrame,
};
/// Versões do app, no formato SemVer.
pub use semver::Version;
pub use sleep::SleepWatcher;
pub use states::{KnobMode, States, System};
pub use transport::DeviceNode;
pub use update::{
    RELEASES_URL, Release, UpdateError, Updates, is_check_due, read_releases, read_response,
};
