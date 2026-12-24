// SPDX-License-Identifier: GPL-3.0-or-later

//! Mostra se o ambiente fornece a cor de destaque. Não abre o teclado.
//!
//! Uso: `cargo run -p gf75-core --example destaque [segundos]`
//!
//! Com um tempo, continua mostrando cada mudança até ele acabar.

use std::thread;
use std::time::{Duration, Instant};

use gf75_core::{Accent, AccentPortal, AccentWatcher, SessionPortal};

fn main() {
    let seconds = std::env::args()
        .nth(1)
        .map(|text| text.parse().expect("o tempo é um número de segundos"));
    if let Some(seconds) = seconds {
        let start = Instant::now();
        let _watcher = AccentWatcher::start(move |accent| {
            println!("{:6.2} s  {accent:?}", start.elapsed().as_secs_f32());
        });
        thread::sleep(Duration::from_secs(seconds));
        return;
    }
    let mut portal = SessionPortal::new();
    println!("situação: {:?}", Accent::read(&mut portal));
    match portal.read_accent() {
        Ok(channels) => println!("valor do portal: {channels:?}"),
        Err(error) => println!("{error}"),
    }
}
