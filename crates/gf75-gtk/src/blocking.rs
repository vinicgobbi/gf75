// SPDX-License-Identifier: GPL-3.0-or-later

//! Acesso a arquivos fora da thread principal.

use gtk::gio;

/// Faz um trabalho que espera o disco sem parar a interface.
pub async fn unblock<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match gio::spawn_blocking(work).await {
        Ok(result) => result,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
