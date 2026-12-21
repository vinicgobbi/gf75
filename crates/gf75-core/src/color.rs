// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

/// Cor RGB com 8 bits por canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exibe_em_hexadecimal_com_zeros_a_esquerda() {
        assert_eq!(Rgb::new(0x35, 0x84, 0xE4).to_string(), "#3584E4");
        assert_eq!(Rgb::new(0, 1, 255).to_string(), "#0001FF");
    }
}
