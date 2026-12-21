// SPDX-License-Identifier: GPL-3.0-or-later

//! Cor de destaque do sistema, lida só pelo XDG Desktop Portal.

use std::future::poll_fn;
use std::pin::pin;

use ashpd::desktop::Color;
use ashpd::desktop::settings::Settings;
use ashpd::zbus::export::futures_core::Stream;
use ashpd::{Error, PortalError};
use gf75_core::Rgb;
use gtk::glib;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Accent {
    /// Ainda sem resposta do portal.
    #[default]
    Loading,
    Color(Rgb),
    /// O portal respondeu, mas não há cor definida.
    Unset,
    /// Sem portal, ou ele falhou.
    Unavailable,
}

impl Accent {
    /// Informa a cor atual e, depois, cada troca. Termina se o portal faltar.
    pub async fn watch(mut on_change: impl FnMut(Self)) {
        let result = async {
            let settings = Settings::new().await?;
            // Escuta antes de ler, para não perder uma troca entre os dois.
            let mut changes = pin!(settings.receive_accent_color_changed().await?);
            on_change(settings.accent_color().await.into());
            while let Some(color) = poll_fn(|context| changes.as_mut().poll_next(context)).await {
                on_change(Ok(color).into());
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            glib::g_info!("gf75", "Cor de destaque indisponível: {error}");
            on_change(Err(error).into());
        }
    }

    pub fn color(self) -> Option<Rgb> {
        match self {
            Self::Color(color) => Some(color),
            _ => None,
        }
    }
}

impl From<Result<Color, Error>> for Accent {
    fn from(result: Result<Color, Error>) -> Self {
        match result {
            Ok(color) => match to_rgb([color.red(), color.green(), color.blue()]) {
                Some(color) => Self::Color(color),
                None => Self::Unset,
            },
            Err(Error::Portal(PortalError::NotFound(_))) => Self::Unset,
            Err(_) => Self::Unavailable,
        }
    }
}

/// Pela especificação do portal, um valor fora de 0 a 1 indica cor não definida.
fn to_rgb(channels: [f64; 3]) -> Option<Rgb> {
    if !channels.iter().all(|value| (0.0..=1.0).contains(value)) {
        return None;
    }
    let [r, g, b] = channels.map(|value| (value * 255.0).round() as u8);
    Some(Rgb::new(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converte_o_valor_do_portal() {
        // Azul do GNOME, como devolvido pelo portal.
        let blue = [
            0.207_843_139_767_646_8,
            0.517_647_087_574_005_1,
            0.894_117_653_369_903_6,
        ];
        assert_eq!(to_rgb(blue), Some(Rgb::new(0x35, 0x84, 0xe4)));
        assert_eq!(to_rgb([0.0, 1.0, 0.5]), Some(Rgb::new(0, 255, 128)));
    }

    #[test]
    fn valor_fora_do_intervalo_nao_e_cor() {
        for invalid in [-1.0, -0.001, 1.001, f64::NAN, f64::INFINITY] {
            for channel in 0..3 {
                let mut channels = [0.5; 3];
                channels[channel] = invalid;
                assert_eq!(to_rgb(channels), None, "{channels:?}");
            }
        }
        assert_eq!(
            Accent::from(Ok(Color::new(-1.0, -1.0, -1.0))),
            Accent::Unset
        );
    }

    #[test]
    fn distingue_cor_ausente_de_portal_ausente() {
        let missing = Error::Portal(PortalError::NotFound("accent-color".into()));
        assert_eq!(Accent::from(Err(missing)), Accent::Unset);
        assert_eq!(Accent::from(Err(Error::NoResponse)), Accent::Unavailable);
    }
}
