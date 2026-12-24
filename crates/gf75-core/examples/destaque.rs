// SPDX-License-Identifier: GPL-3.0-or-later

//! Mostra se o ambiente fornece a cor de destaque. Não abre o teclado.
//!
//! Uso: `cargo run -p gf75-core --example destaque`

use gf75_core::{Accent, AccentPortal, SessionPortal};

fn main() {
    let mut portal = SessionPortal::new();
    println!("situação: {:?}", Accent::read(&mut portal));
    match portal.read_accent() {
        Ok(channels) => println!("valor do portal: {channels:?}"),
        Err(error) => println!("{error}"),
    }
}
