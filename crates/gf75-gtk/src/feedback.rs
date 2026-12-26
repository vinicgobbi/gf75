// SPDX-License-Identifier: GPL-3.0-or-later

//! Avisos passageiros e abertura de links, iguais em todas as janelas.

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::tr;

/// Onde os avisos aparecem.
pub trait ToastPlace {
    fn add(&self, toast: adw::Toast);
}

impl ToastPlace for adw::ToastOverlay {
    fn add(&self, toast: adw::Toast) {
        self.add_toast(toast);
    }
}

/// Mostra um aviso. O texto aparece como está, sem interpretar marcação.
pub fn show_toast(place: &impl ToastPlace, title: &str) -> adw::Toast {
    show(place, title, adw::ToastPriority::Normal)
}

/// Mostra um aviso mesmo com outro ainda na tela.
pub fn show_urgent_toast(place: &impl ToastPlace, title: &str) -> adw::Toast {
    show(place, title, adw::ToastPriority::High)
}

fn show(place: &impl ToastPlace, title: &str, priority: adw::ToastPriority) -> adw::Toast {
    let toast = adw::Toast::builder()
        .use_markup(false)
        .title(title)
        .priority(priority)
        .build();
    place.add(toast.clone());
    toast
}

/// Abre um link no navegador. Se falhar, avisa em `toasts`.
pub fn open_link(toasts: &adw::ToastOverlay, url: &str) {
    let window = toasts.root().and_downcast::<gtk::Window>();
    let opened = url.to_owned();
    gtk::UriLauncher::new(url).launch(
        window.as_ref(),
        gio::Cancellable::NONE,
        glib::clone!(
            #[weak]
            toasts,
            move |result| finish_link(&toasts, &opened, result)
        ),
    );
}

fn finish_link(toasts: &adw::ToastOverlay, url: &str, result: Result<(), glib::Error>) {
    let Err(error) = result else {
        return;
    };
    // Quem desistiu de escolher o navegador já sabe que o link não abriu.
    if error.matches(gtk::DialogError::Dismissed) || error.matches(gtk::DialogError::Cancelled) {
        return;
    }
    glib::g_warning!("gf75", "Não foi possível abrir {url}: {error}");
    show_toast(toasts, tr("Could not open the link in the browser"));
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Se há um texto visível na janela, como o de um aviso.
    pub fn shows(widget: &impl IsA<gtk::Widget>, text: &str) -> bool {
        let widget = widget.upcast_ref::<gtk::Widget>();
        if let Some(label) = widget.downcast_ref::<gtk::Label>() {
            return label.is_mapped() && label.text() == text;
        }
        std::iter::successors(widget.first_child(), gtk::Widget::next_sibling)
            .any(|child| shows(&child, text))
    }

    /// Não abre links de verdade, o que mostraria o navegador de quem testa.
    pub fn check_feedback() {
        let toasts = adw::ToastOverlay::new();
        let window = adw::Window::builder().content(&toasts).build();
        window.present();

        let toast = show_toast(&toasts, "a <b> & c");
        assert!(shows(&toasts, "a <b> & c"), "a marcação aparece como texto");
        toast.dismiss();

        let message = tr("Could not open the link in the browser");
        let error = |kind| Err(glib::Error::new(kind, "teste"));
        let url = "https://exemplo.invalid";
        finish_link(&toasts, url, Ok(()));
        finish_link(&toasts, url, error(gtk::DialogError::Dismissed));
        finish_link(&toasts, url, error(gtk::DialogError::Cancelled));
        crate::window::tests::wait(std::time::Duration::from_millis(400));
        assert!(!shows(&toasts, message));
        finish_link(&toasts, url, error(gtk::DialogError::Failed));
        crate::window::tests::wait(std::time::Duration::from_millis(100));
        assert!(shows(&toasts, message));
        window.destroy();
    }
}
