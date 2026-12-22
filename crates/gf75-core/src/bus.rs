// SPDX-License-Identifier: GPL-3.0-or-later

//! Peças comuns para escutar sinais D-Bus numa thread própria.
//!
//! A thread fica dentro do `zbus::block_on`, que conduz a conexão dela enquanto
//! espera. Para encerrá-la, o [`Stop`] acorda a espera e a faz terminar.

use std::future::poll_fn;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Poll, Waker};

use futures_core::Stream;
use zbus::{Message, MessageStream};

/// Pedido de parada para uma thread que espera sinais.
#[derive(Default)]
pub(crate) struct Stop {
    requested: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl Stop {
    pub(crate) fn request(&self) {
        self.requested.store(true, Ordering::Release);
        if let Some(waker) = self.waker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            waker.wake();
        }
    }
}

/// Próxima mensagem de qualquer um dos streams. `None` ao pedir a parada ou
/// quando a conexão terminou.
pub(crate) async fn next(
    streams: &mut [MessageStream],
    stop: &Stop,
) -> Option<zbus::Result<Message>> {
    poll_fn(|cx| {
        *stop.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(cx.waker().clone());
        if stop.requested.load(Ordering::Acquire) {
            return Poll::Ready(None);
        }
        for stream in streams.iter_mut() {
            if let Poll::Ready(item) = Pin::new(stream).poll_next(cx) {
                return Poll::Ready(item);
            }
        }
        Poll::Pending
    })
    .await
}
