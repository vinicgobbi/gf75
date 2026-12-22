// SPDX-License-Identifier: GPL-3.0-or-later

//! Posição e tamanho das teclas, lidos de um arquivo de dados.
//!
//! O formato está em `docs/layout.md`. O layout só descreve o teclado para a
//! interface: nada aqui é enviado ao teclado.

use std::collections::HashSet;
use std::fmt;

use serde::Deserialize;

use crate::DirectFrame;

/// Versão do formato que este código entende.
const FORMAT: u32 = 1;

/// Folga para comparar medidas, que vêm em frações de u.
const EPSILON: f32 = 1e-4;

const F75: &str = include_str!("../../../data/layouts/f75.toml");

/// Retângulo em u (1u = 19,05 mm), a partir do canto superior esquerdo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    fn overlaps(&self, other: &Self) -> bool {
        self.x + EPSILON < other.x + other.width
            && other.x + EPSILON < self.x + self.width
            && self.y + EPSILON < other.y + other.height
            && other.y + EPSILON < self.y + self.height
    }

    fn fits(&self, width: f32, height: f32) -> bool {
        self.x >= -EPSILON
            && self.y >= -EPSILON
            && self.x + self.width <= width + EPSILON
            && self.y + self.height <= height + EPSILON
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    /// Nome estável e sem espaços, como `esc` ou `space`.
    pub id: String,
    /// Texto impresso na tecla. Pode ser vazio.
    pub label: String,
    pub rect: Rect,
    /// Posição da tecla no quadro do modo direto ([`DirectFrame`]), quando o mapa
    /// de LEDs é conhecido.
    pub led: Option<u16>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Knob {
    pub id: String,
    /// Centro, em u.
    pub x: f32,
    pub y: f32,
    pub diameter: f32,
}

impl Knob {
    fn bounds(&self) -> Rect {
        let radius = self.diameter / 2.0;
        Rect {
            x: self.x - radius,
            y: self.y - radius,
            width: self.diameter,
            height: self.diameter,
        }
    }
}

/// Gabinete em volta das teclas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Case {
    /// Área ocupada pelas teclas e pelo knob, em u.
    pub width: f32,
    pub height: f32,
    /// Borda em volta dessa área.
    pub padding: f32,
    pub radius: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub id: String,
    pub name: String,
    pub case: Case,
    pub keys: Vec<Key>,
    pub knobs: Vec<Knob>,
}

impl Layout {
    /// Layout do F75, embutido no programa.
    pub fn f75() -> Self {
        Self::parse(F75).expect("o layout embutido do F75 é válido")
    }

    /// Lê e confere um layout.
    pub fn parse(text: &str) -> Result<Self, LayoutError> {
        let raw: RawLayout =
            toml::from_str(text).map_err(|error| LayoutError::Syntax(error.to_string()))?;
        raw.build()
    }

    pub fn key(&self, id: &str) -> Option<&Key> {
        self.keys.iter().find(|key| key.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    Syntax(String),
    UnsupportedFormat(u32),
    /// Nome vazio ou com caracteres fora de `a-z`, `0-9` e `_`.
    InvalidId(String),
    DuplicateId(String),
    DuplicateLed(u16),
    /// Posição além das que o quadro do modo direto tem.
    LedOutOfRange(u16),
    /// Medida negativa, nula ou que não é um número.
    InvalidSize(String),
    Overlap(String, String),
    OutsideCase(String),
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "layout inválido: {error}"),
            Self::UnsupportedFormat(format) => {
                write!(f, "formato de layout {format} não suportado")
            }
            Self::InvalidId(id) => write!(f, "nome inválido: {id:?}"),
            Self::DuplicateId(id) => write!(f, "nome repetido: {id}"),
            Self::DuplicateLed(led) => write!(f, "LED {led} usado em mais de uma tecla"),
            Self::LedOutOfRange(led) => write!(
                f,
                "LED {led} fora do quadro, que tem {} posições",
                DirectFrame::LEDS
            ),
            Self::InvalidSize(id) => write!(f, "medida inválida em {id}"),
            Self::Overlap(a, b) => write!(f, "{a} e {b} se sobrepõem"),
            Self::OutsideCase(id) => write!(f, "{id} fica fora do gabinete"),
        }
    }
}

impl std::error::Error for LayoutError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLayout {
    format: u32,
    id: String,
    name: String,
    case: RawCase,
    #[serde(default)]
    row: Vec<RawRow>,
    #[serde(default)]
    knob: Vec<RawKnob>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCase {
    width: f32,
    height: f32,
    #[serde(default)]
    padding: f32,
    #[serde(default)]
    radius: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRow {
    y: f32,
    keys: Vec<RawKey>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKey {
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default = "one")]
    w: f32,
    #[serde(default = "one")]
    h: f32,
    /// Posição absoluta. Sem ela, a tecla vem logo depois da anterior.
    x: Option<f32>,
    /// Espaço antes da tecla.
    #[serde(default)]
    gap: f32,
    led: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKnob {
    id: String,
    x: f32,
    y: f32,
    diameter: f32,
}

fn one() -> f32 {
    1.0
}

fn valid(value: f32) -> bool {
    value.is_finite() && value >= 0.0
}

fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

impl RawLayout {
    fn build(self) -> Result<Layout, LayoutError> {
        if self.format != FORMAT {
            return Err(LayoutError::UnsupportedFormat(self.format));
        }
        let case = Case {
            width: self.case.width,
            height: self.case.height,
            padding: self.case.padding,
            radius: self.case.radius,
        };
        if !positive(case.width)
            || !positive(case.height)
            || !valid(case.padding)
            || !valid(case.radius)
        {
            return Err(LayoutError::InvalidSize("case".into()));
        }

        let mut keys = Vec::new();
        for row in self.row {
            let mut x = 0.0;
            for raw in row.keys {
                let sizes = [raw.w, raw.h].into_iter().all(positive);
                if !sizes || !valid(raw.gap) || !valid(row.y) || raw.x.is_some_and(|x| !valid(x)) {
                    return Err(LayoutError::InvalidSize(raw.id));
                }
                let left = raw.x.unwrap_or(x) + raw.gap;
                x = left + raw.w;
                keys.push(Key {
                    id: raw.id,
                    label: raw.label,
                    rect: Rect {
                        x: left,
                        y: row.y,
                        width: raw.w,
                        height: raw.h,
                    },
                    led: raw.led,
                });
            }
        }
        let knobs: Vec<Knob> = self
            .knob
            .into_iter()
            .map(|raw| Knob {
                id: raw.id,
                x: raw.x,
                y: raw.y,
                diameter: raw.diameter,
            })
            .collect();
        for knob in &knobs {
            if !positive(knob.diameter) || !knob.x.is_finite() || !knob.y.is_finite() {
                return Err(LayoutError::InvalidSize(knob.id.clone()));
            }
        }

        let mut ids = HashSet::new();
        let names = keys
            .iter()
            .map(|key| &key.id)
            .chain(knobs.iter().map(|knob| &knob.id));
        for id in names {
            let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
            if id.is_empty() || !id.chars().all(allowed) {
                return Err(LayoutError::InvalidId(id.clone()));
            }
            if !ids.insert(id) {
                return Err(LayoutError::DuplicateId(id.clone()));
            }
        }
        let mut leds = HashSet::new();
        for led in keys.iter().filter_map(|key| key.led) {
            if usize::from(led) >= DirectFrame::LEDS {
                return Err(LayoutError::LedOutOfRange(led));
            }
            if !leds.insert(led) {
                return Err(LayoutError::DuplicateLed(led));
            }
        }

        let areas: Vec<(&String, Rect)> = keys
            .iter()
            .map(|key| (&key.id, key.rect))
            .chain(knobs.iter().map(|knob| (&knob.id, knob.bounds())))
            .collect();
        for (index, (id, rect)) in areas.iter().enumerate() {
            if !rect.fits(case.width, case.height) {
                return Err(LayoutError::OutsideCase((*id).clone()));
            }
            if let Some((other, _)) = areas[index + 1..]
                .iter()
                .find(|(_, other)| rect.overlaps(other))
            {
                return Err(LayoutError::Overlap((*id).clone(), (*other).clone()));
            }
        }

        Ok(Layout {
            id: self.id,
            name: self.name,
            case,
            keys,
            knobs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
        format = 1
        id = "teste"
        name = "Teste"
        [case]
        width = 3.0
        height = 2.0
    "#;

    fn parse(rows: &str) -> Result<Layout, LayoutError> {
        Layout::parse(&format!("{MINIMAL}\n{rows}"))
    }

    #[test]
    fn todas_as_teclas_do_f75_tem_led() {
        let layout = Layout::f75();
        let mut leds: Vec<u16> = layout.keys.iter().filter_map(|key| key.led).collect();
        assert_eq!(leds.len(), layout.keys.len(), "tecla sem LED");
        leds.sort_unstable();
        leds.dedup();
        assert_eq!(leds.len(), layout.keys.len(), "LED repetido");
        // A ordem segue as colunas da matriz, de 6 posições cada, e as posições
        // a partir de 90 nunca acendem.
        assert!(leds.iter().all(|&led| led < 90));
        for (id, led) in [
            ("esc", 0),
            ("left_ctrl", 5),
            ("q", 8),
            ("f1", 12),
            ("space", 35),
            ("backspace", 79),
            ("right", 89),
        ] {
            assert_eq!(layout.key(id).unwrap().led, Some(led), "{id}");
        }
    }

    #[test]
    fn o_f75_tem_80_teclas_e_o_knob() {
        let layout = Layout::f75();
        assert_eq!(layout.keys.len(), 80);
        assert_eq!(layout.knobs.len(), 1);
        for id in [
            "esc",
            "f12",
            "backspace",
            "delete",
            "page_up",
            "page_down",
            "end",
        ] {
            assert!(layout.key(id).is_some(), "{id}");
        }
        for (id, x) in [
            ("delete", 15.0),
            ("page_up", 15.0),
            ("page_down", 15.0),
            ("end", 15.0),
        ] {
            assert_eq!(layout.key(id).unwrap().rect.x, x, "{id}");
        }
        assert_eq!(layout.key("up").unwrap().rect.x, 14.0);
        assert_eq!(layout.key("left").unwrap().rect.x, 13.0);
        let ctrl = layout.key("right_ctrl").unwrap().rect;
        assert_eq!(ctrl.x + ctrl.width, 12.5, "meia tecla antes das setas");
    }

    #[test]
    fn as_linhas_do_f75_preenchem_a_largura() {
        let layout = Layout::f75();
        let mut rows: Vec<f32> = layout.keys.iter().map(|key| key.rect.y).collect();
        rows.dedup();
        assert_eq!(rows.len(), 6);
        for y in &rows[1..] {
            let end = layout
                .keys
                .iter()
                .filter(|key| key.rect.y == *y)
                .map(|key| key.rect.x + key.rect.width)
                .fold(0.0, f32::max);
            assert_eq!(end, layout.case.width, "linha {y}");
        }
    }

    #[test]
    fn teclas_avancam_sozinhas_com_espacos_e_posicoes() {
        let layout = parse(
            r#"
            [[row]]
            y = 0.25
            keys = [
              { id = "a" },
              { id = "b", w = 0.5, gap = 0.25 },
              { id = "c", x = 2.0 },
            ]
            [[knob]]
            id = "knob"
            x = 0.5
            y = 1.6
            diameter = 0.6
            "#,
        )
        .unwrap();
        let xs: Vec<(f32, f32)> = layout
            .keys
            .iter()
            .map(|key| (key.rect.x, key.rect.width))
            .collect();
        assert_eq!(xs, [(0.0, 1.0), (1.25, 0.5), (2.0, 1.0)]);
        assert_eq!(layout.keys[0].rect.y, 0.25);
        assert_eq!(layout.keys[0].label, "");
        assert_eq!(layout.knobs[0].bounds().y, 1.3);
    }

    #[test]
    fn recusa_layouts_invalidos() {
        let row = |keys: &str| format!("[[row]]\ny = 0.0\nkeys = [{keys}]");
        let cases = [
            (row(r#"{ id = "a" }, { id = "a" }"#), "repetido"),
            (row(r#"{ id = "A" }"#), "nome"),
            (row(r#"{ id = "" }"#), "vazio"),
            (
                row(r#"{ id = "a", led = 1 }, { id = "b", led = 1 }"#),
                "LED",
            ),
            (row(r#"{ id = "a", led = 126 }"#), "LED fora do quadro"),
            (
                row(r#"{ id = "a", w = 2.0 }, { id = "b", x = 1.0 }"#),
                "sobreposição",
            ),
            (row(r#"{ id = "a", w = 4.0 }"#), "fora"),
            (row(r#"{ id = "a", w = 0.0 }"#), "largura nula"),
            (row(r#"{ id = "a", gap = -1.0 }"#), "espaço negativo"),
            (row(r#"{ id = "a", cor = 1 }"#), "campo desconhecido"),
            (
                "[[knob]]\nid = \"k\"\nx = 2.9\ny = 1.0\ndiameter = 1.0".into(),
                "knob fora",
            ),
            (
                format!(
                    "{}\n[[knob]]\nid = \"k\"\nx = 0.5\ny = 0.5\ndiameter = 1.0",
                    row(r#"{ id = "a" }"#)
                ),
                "knob sobre tecla",
            ),
        ];
        for (rows, reason) in cases {
            assert!(parse(&rows).is_err(), "{reason}");
        }
        assert_eq!(
            Layout::parse(&MINIMAL.replace("format = 1", "format = 2")),
            Err(LayoutError::UnsupportedFormat(2))
        );
        assert!(matches!(
            Layout::parse("format ="),
            Err(LayoutError::Syntax(_))
        ));
    }

    #[test]
    fn teclas_vizinhas_nao_se_sobrepoem() {
        let rows = r#"
            [[row]]
            y = 0.0
            keys = [{ id = "a", w = 1.5 }, { id = "b", w = 1.5 }]
            [[row]]
            y = 1.0
            keys = [{ id = "c", w = 3.0 }]
        "#;
        assert!(parse(rows).is_ok());
    }
}
