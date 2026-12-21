// SPDX-License-Identifier: GPL-3.0-or-later

//! Controla a iluminação do F75 com as mesmas operações da interface.
//!
//! `estado` só lê; os demais comandos gravam no teclado.

use std::process::ExitCode;

use gf75_core::{Change, DeviceNode, Effect, Error, Keyboard, Style};

const USAGE: &str = "uso: luz estado | cor #RRGGBB | devolver #RRGGBB | brilho 0-9 | efeito 2-18 | ligar | desligar";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    // Valida tudo antes de abrir o teclado.
    type Action = Box<dyn FnOnce(&mut Keyboard) -> Result<(), Error>>;
    let action: Action = match *args {
        ["estado"] => Box::new(|_| Ok(())),
        ["cor", color] => {
            let color = color.parse()?;
            Box::new(move |keyboard| keyboard.set_color(color))
        }
        ["devolver", color] => {
            let color = color.parse()?;
            Box::new(move |keyboard| keyboard.restore_custom_slot(color))
        }
        ["brilho", level] => {
            let level = level.parse()?;
            Box::new(move |keyboard| keyboard.set_brightness(level))
        }
        ["efeito", number] => {
            let effect = Effect::new(number.parse()?).ok_or(USAGE)?;
            let change = Change {
                style: Some(Style::Effect(effect)),
                ..Change::default()
            };
            Box::new(move |keyboard| keyboard.change(&change))
        }
        ["ligar"] => Box::new(Keyboard::turn_on),
        ["desligar"] => Box::new(Keyboard::turn_off),
        _ => return Err(USAGE.into()),
    };

    let mut keyboard = Keyboard::open(&DeviceNode::locate()?)?;
    action(&mut keyboard)?;
    let snapshot = keyboard.snapshot()?;
    let lighting = snapshot.lighting();
    println!("Modo: {:?}", lighting.mode);
    if let Some(style) = lighting.style() {
        println!("{:?}", lighting.settings(style));
    }
    println!("Posição da cor livre: {}", snapshot.palette.custom_slot());
    for rejected in keyboard.rejected_replies() {
        println!("Resposta descartada: {rejected}");
    }
    Ok(())
}
