// SPDX-License-Identifier: GPL-3.0-or-later

//! Mostra os dados que identificam o teclado no cabo USB, lidos só do sysfs.
//! Não abre o dispositivo nem envia nada, e não precisa da regra udev.
//!
//! ```sh
//! cargo run -p gf75-core --example identidade
//! ```

use std::process::ExitCode;

use gf75_core::{Error, UsbIdentity};

fn main() -> ExitCode {
    match UsbIdentity::collect() {
        Ok(keyboards) if keyboards.is_empty() => {
            eprintln!("{}", Error::NotFound);
            ExitCode::FAILURE
        }
        Ok(keyboards) => {
            keyboards.iter().for_each(show);
            println!(
                "Outros modelos podem ter os mesmos dados: só a leitura do modelo confirma o F75."
            );
            println!("Nada foi enviado ao teclado.");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Interrompido: {error}");
            ExitCode::FAILURE
        }
    }
}

fn show(keyboard: &UsbIdentity) {
    let text = |value: &Option<String>| value.clone().unwrap_or_else(|| "não informado".into());
    println!("Teclado 258a:010c");
    println!("  Fabricante: {}", text(&keyboard.manufacturer));
    println!("  Produto: {}", text(&keyboard.product));
    println!("  Revisão USB (bcdDevice): {}", text(&keyboard.revision));
    for interface in &keyboard.interfaces {
        println!(
            "  Interface {}: descritor de {} bytes",
            interface.number,
            interface.descriptor.len()
        );
        for row in interface.descriptor.chunks(16) {
            let row: Vec<String> = row.iter().map(|byte| format!("{byte:02x}")).collect();
            println!("    {}", row.join(" "));
        }
    }
    match keyboard.check() {
        Ok(revision) if revision.known => {
            println!("  Corresponde ao F75, em uma revisão conhecida")
        }
        Ok(_) => println!("  Corresponde ao F75, em uma revisão desconhecida"),
        Err(mismatch) => println!("  Não corresponde ao F75: {mismatch}"),
    }
    println!();
}
