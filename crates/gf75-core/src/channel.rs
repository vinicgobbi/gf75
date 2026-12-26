// SPDX-License-Identifier: GPL-3.0-or-later

//! De onde o app foi instalado, e se é ele quem deve procurar atualizações.

/// Canal de instalação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// Compilado a partir do código.
    Source,
    /// `.deb` ou `.rpm` baixado da página de releases, sem repositório.
    Release,
    /// Pacote mantido por uma distribuição.
    Distro,
    Flatpak,
}

impl Channel {
    /// `built_for` é o canal informado na compilação. Um nome desconhecido conta
    /// como distribuição: na dúvida, o app não acessa a rede.
    pub fn new(built_for: Option<&str>, in_flatpak: bool) -> Self {
        match built_for.unwrap_or_default() {
            _ if in_flatpak => Self::Flatpak,
            "" => Self::Source,
            "release" => Self::Release,
            _ => Self::Distro,
        }
    }

    /// Se o app deve procurar versões novas. Nos outros canais, a loja ou o
    /// gerenciador de pacotes já cuida disso.
    pub fn checks_updates(self) -> bool {
        matches!(self, Self::Source | Self::Release)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifica_o_canal() {
        for (built_for, in_flatpak, channel, checks) in [
            (None, false, Channel::Source, true),
            (Some(""), false, Channel::Source, true),
            (Some("release"), false, Channel::Release, true),
            (Some("distro"), false, Channel::Distro, false),
            (Some("outro"), false, Channel::Distro, false),
            (None, true, Channel::Flatpak, false),
            (Some("release"), true, Channel::Flatpak, false),
        ] {
            let found = Channel::new(built_for, in_flatpak);
            assert_eq!(found, channel, "{built_for:?}");
            assert_eq!(found.checks_updates(), checks, "{built_for:?}");
        }
    }
}
