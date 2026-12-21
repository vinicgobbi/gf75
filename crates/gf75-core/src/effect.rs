// SPDX-License-Identifier: GPL-3.0-or-later

//! Efeitos nativos do firmware, conforme `docs/protocolo.md`.

/// Efeito nativo, de 2 a 18. O desligado (0) e a cor fixa (1) ficam de fora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect(u8);

/// Nomes do software oficial, a partir do efeito 2.
const NAMES: [&str; 17] = [
    "Respire",
    "Rainbow",
    "Flash away",
    "Raindrops",
    "Rainbow wheel",
    "Ripples shining",
    "Stars twinkle",
    "Shadow disappear",
    "Retro snake",
    "Neon stream",
    "Reaction",
    "Sine wave",
    "Retinue scanning",
    "Rotating windmill",
    "Colorful waterfall",
    "Blossoming",
    "Rotating storm",
];

/// Efeitos testados no teclado de referência. O 9, o 14 e o 18 não acenderam.
const VALIDATED: &[u8] = &[2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 15, 16, 17];

impl Effect {
    pub const MAX_SPEED: u8 = 4;

    pub fn new(number: u8) -> Option<Self> {
        (2..=18).contains(&number).then_some(Self(number))
    }

    pub fn all() -> impl Iterator<Item = Self> {
        (2..=18).map(Self)
    }

    pub const fn number(self) -> u8 {
        self.0
    }

    pub const fn official_name(self) -> &'static str {
        NAMES[self.0 as usize - 2]
    }

    /// `false` se o efeito usa um padrão de cores próprio, que nunca é alterado.
    pub const fn accepts_color(self) -> bool {
        !matches!(self.0, 3 | 15 | 16 | 17)
    }

    pub fn is_validated(self) -> bool {
        VALIDATED.contains(&self.0)
    }
}
