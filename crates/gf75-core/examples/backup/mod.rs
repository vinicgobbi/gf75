// SPDX-License-Identifier: GPL-3.0-or-later

//! Leitura dos backups criados pela ferramenta `probe`.

use std::error::Error;

use gf75_core::{Config, Palette, Snapshot};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn load(path: &str) -> Result<Snapshot> {
    let text = std::fs::read_to_string(path)?;
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .ok_or_else(|| format!("campo {name} ausente no backup"))
    };
    Ok(Snapshot {
        config: Config::from_bytes(decode(field("configuracao")?)?)?,
        palette: Palette::from_bytes(decode(field("paleta")?)?)?,
    })
}

fn decode<const N: usize>(text: &str) -> Result<[u8; N]> {
    if !text.is_ascii() || text.len() != 2 * N {
        return Err("tamanho inválido no backup".into());
    }
    let mut bytes = [0; N];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * index..2 * index + 2], 16)?;
    }
    Ok(bytes)
}
