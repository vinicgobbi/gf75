// SPDX-License-Identifier: GPL-3.0-or-later

//! Avisa quando o sistema vai suspender e quando volta, pelo `PrepareForSleep`
//! do logind (issue #42).
//!
//! Não pede para atrasar a suspensão: basta parar os quadros, porque o teclado
//! volta sozinho ao efeito nativo, e desligado na suspensão ele já inicia nele.

use std::sync::Arc;
use std::thread::{self, JoinHandle};

use zbus::message::Type;
use zbus::{Connection, MatchRule, MessageStream};

use crate::bus::{self, Stop};

/// Mantém a observação ativa. Descartar este valor a encerra.
#[must_use = "a observação termina quando este valor é descartado"]
pub struct SleepWatcher {
    stop: Arc<Stop>,
    thread: Option<JoinHandle<()>>,
}

impl SleepWatcher {
    /// Chama `on_change` com `true` antes de suspender e com `false` ao voltar,
    /// em uma thread própria. Sem o logind, nada é chamado.
    pub fn start(on_change: impl FnMut(bool) + Send + 'static) -> Self {
        let stop = Arc::new(Stop::default());
        let thread = thread::Builder::new()
            .name("gf75-suspensao".into())
            .spawn({
                let stop = Arc::clone(&stop);
                move || listen(&stop, on_change)
            })
            .ok();
        Self { stop, thread }
    }
}

impl Drop for SleepWatcher {
    fn drop(&mut self) {
        self.stop.request();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(stop: &Stop, mut on_change: impl FnMut(bool)) {
    let result: zbus::Result<()> = zbus::block_on(async {
        let connection = Connection::system().await?;
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.login1")
            .path("/org/freedesktop/login1")
            .interface("org.freedesktop.login1.Manager")
            .member("PrepareForSleep")
            .build()?;
        let mut streams = [MessageStream::for_match_rule(rule, &connection, None).await?];
        while let Some(message) = bus::next(&mut streams, stop).await {
            if let Ok(start) = message?.body().deserialize::<bool>() {
                on_change(start);
            }
        }
        Ok(())
    });
    if let Err(error) = result {
        eprintln!("gf75: aviso de suspensão indisponível: {error}");
    }
}
