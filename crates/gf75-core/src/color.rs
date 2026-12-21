// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::str::FromStr;

use crate::Error;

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

impl FromStr for Rgb {
    type Err = Error;

    /// Aceita `#RRGGBB`, com ou sem `#`.
    fn from_str(text: &str) -> Result<Self, Error> {
        let digits = text.strip_prefix('#').unwrap_or(text);
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::InvalidColor(text.to_owned()));
        }
        let value =
            u32::from_str_radix(digits, 16).map_err(|_| Error::InvalidColor(text.to_owned()))?;
        let [_, r, g, b] = value.to_be_bytes();
        Ok(Self::new(r, g, b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_o_mesmo_formato_que_exibe() {
        let color = Rgb::new(0x35, 0x84, 0xE4);
        assert_eq!(color.to_string().parse(), Ok(color));
        assert_eq!("3584e4".parse(), Ok(color));
        for invalid in ["", "#", "#12345", "#1234567", "+12345", "#12345g", "ééé"] {
            assert!(invalid.parse::<Rgb>().is_err(), "{invalid}");
        }
    }

    #[test]
    fn exibe_em_hexadecimal_com_zeros_a_esquerda() {
        assert_eq!(Rgb::new(0x35, 0x84, 0xE4).to_string(), "#3584E4");
        assert_eq!(Rgb::new(0, 1, 255).to_string(), "#0001FF");
    }
}
