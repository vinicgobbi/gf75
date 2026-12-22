// SPDX-License-Identifier: GPL-3.0-or-later

//! Quando a reação ao áudio assume os LEDs (issue #42).
//!
//! O modo direto é volátil: sem quadros, o teclado volta sozinho ao efeito
//! nativo em cerca de 2 s. Por isso devolver o efeito ao fechar o app, ao
//! suspender ou ao desconectar o cabo é só parar de enviar, e a política diz
//! apenas quando enviar.

use std::fmt;
use std::str::FromStr;

use crate::MediaState;

/// Como a reação é ativada.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Activation {
    /// Sem reação: o teclado mostra o efeito nativo.
    #[default]
    Off,
    /// Assume os LEDs o tempo todo, enquanto o app estiver aberto.
    Always,
    /// Assume os LEDs só enquanto há mídia tocando.
    Media,
}

impl Activation {
    pub fn is_enabled(self) -> bool {
        self != Self::Off
    }
}

impl fmt::Display for Activation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Off => "off",
            Self::Always => "always",
            Self::Media => "media",
        })
    }
}

impl FromStr for Activation {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "off" => Ok(Self::Off),
            "always" => Ok(Self::Always),
            "media" => Ok(Self::Media),
            _ => Err(()),
        }
    }
}

/// Junta o modo, a conexão, a suspensão e a mídia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReactionPolicy {
    activation: Activation,
    cable: bool,
    asleep: bool,
    media: MediaState,
}

impl ReactionPolicy {
    /// Começa sem cabo: a conexão é informada pelo vigia.
    pub fn new(activation: Activation) -> Self {
        Self {
            activation,
            cable: false,
            asleep: false,
            media: MediaState::Stopped,
        }
    }

    pub fn activation(&self) -> Activation {
        self.activation
    }

    pub fn set_activation(&mut self, activation: Activation) {
        self.activation = activation;
        if activation != Activation::Media {
            self.media = MediaState::Stopped;
        }
    }

    /// Só o cabo USB permite o controle dos LEDs.
    pub fn set_cable(&mut self, cable: bool) {
        self.cable = cable;
    }

    /// `PrepareForSleep` do logind: `true` antes de suspender, `false` ao voltar.
    pub fn set_asleep(&mut self, asleep: bool) {
        self.asleep = asleep;
    }

    pub fn set_media(&mut self, media: MediaState) {
        self.media = media;
    }

    /// Se os quadros devem ser enviados agora.
    pub fn sends_frames(&self) -> bool {
        self.usable()
            && match self.activation {
                Activation::Off => false,
                Activation::Always => true,
                Activation::Media => self.media == MediaState::Playing,
            }
    }

    /// Se a captura do áudio deve estar aberta. `media_needs_audio` vem de
    /// [`MediaDetector::needs_audio`](crate::MediaDetector::needs_audio).
    pub fn captures(&self, media_needs_audio: bool) -> bool {
        self.usable()
            && match self.activation {
                Activation::Off => false,
                Activation::Always => true,
                Activation::Media => media_needs_audio,
            }
    }

    /// Se os players MPRIS devem ser acompanhados.
    pub fn watches_media(&self) -> bool {
        self.usable() && self.activation == Activation::Media
    }

    fn usable(&self) -> bool {
        self.cable && !self.asleep
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connected(activation: Activation) -> ReactionPolicy {
        let mut policy = ReactionPolicy::new(activation);
        policy.set_cable(true);
        policy
    }

    #[test]
    fn desligada_nunca_assume_os_leds() {
        let mut policy = connected(Activation::Off);
        policy.set_media(MediaState::Playing);
        assert!(!policy.sends_frames());
        assert!(!policy.captures(true));
        assert!(!policy.watches_media());
    }

    #[test]
    fn sempre_ativo_envia_e_captura_sem_mpris() {
        let policy = connected(Activation::Always);
        assert!(policy.sends_frames());
        assert!(policy.captures(false));
        assert!(!policy.watches_media());
    }

    #[test]
    fn por_midia_so_envia_com_midia_tocando() {
        let mut policy = connected(Activation::Media);
        assert!(policy.watches_media());
        assert!(!policy.sends_frames());
        assert!(!policy.captures(false));
        // O detector pede o áudio para confirmar um candidato.
        policy.set_media(MediaState::Candidate);
        assert!(!policy.sends_frames());
        assert!(policy.captures(true));

        policy.set_media(MediaState::Playing);
        assert!(policy.sends_frames());
        policy.set_media(MediaState::Stopped);
        assert!(!policy.sends_frames());
    }

    #[test]
    fn sem_cabo_nada_acontece_e_ao_reconectar_retoma() {
        for activation in [Activation::Always, Activation::Media] {
            let mut policy = ReactionPolicy::new(activation);
            policy.set_media(MediaState::Playing);
            assert!(!policy.sends_frames(), "{activation}");
            assert!(!policy.captures(true), "{activation}");
            assert!(!policy.watches_media(), "{activation}");

            policy.set_cable(true);
            assert!(policy.sends_frames(), "{activation}");
            policy.set_cable(false);
            assert!(!policy.sends_frames(), "{activation}");
        }
    }

    #[test]
    fn suspender_para_e_voltar_retoma() {
        let mut policy = connected(Activation::Always);
        policy.set_asleep(true);
        assert!(!policy.sends_frames());
        assert!(!policy.captures(true));
        policy.set_asleep(false);
        assert!(policy.sends_frames());
    }

    #[test]
    fn trocar_de_modo_muda_o_envio() {
        let mut policy = connected(Activation::Media);
        policy.set_media(MediaState::Playing);
        assert!(policy.sends_frames());

        policy.set_activation(Activation::Off);
        assert!(!policy.sends_frames());
        // Voltar ao modo por mídia espera o detector de novo.
        policy.set_activation(Activation::Media);
        assert!(!policy.sends_frames());
        policy.set_activation(Activation::Always);
        assert!(policy.sends_frames());
    }

    #[test]
    fn nome_do_modo_vai_e_volta() {
        for activation in [Activation::Off, Activation::Always, Activation::Media] {
            assert_eq!(activation.to_string().parse(), Ok(activation));
        }
        assert_eq!("sempre".parse::<Activation>(), Err(()));
    }
}
