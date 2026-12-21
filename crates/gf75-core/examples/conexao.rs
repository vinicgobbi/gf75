// SPDX-License-Identifier: GPL-3.0-or-later

//! Mostra o modo de conexão do F75 e suas mudanças, sem abrir o teclado.

use std::sync::mpsc;

use gf75_core::Connection;

fn main() {
    println!("Observando a conexão. Ctrl+C para sair.");
    let (sender, changes) = mpsc::channel();
    let _watcher = Connection::watch(move |connection| {
        let _ = sender.send(connection);
    });
    for connection in changes {
        println!(
            "{}",
            match connection {
                Connection::Disconnected => "Teclado não encontrado",
                Connection::Cable => "Cabo USB",
                Connection::Receiver => "Receptor 2.4 GHz conectado",
                Connection::Bluetooth => "Bluetooth",
            }
        );
    }
}
