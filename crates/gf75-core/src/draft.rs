// SPDX-License-Identifier: GPL-3.0-or-later

//! Configuração em edição, separada da que está aplicada no teclado.
//!
//! Nada aqui fala com o teclado: o [`Draft`] só diz o que mostrar e o que
//! enviar quando o usuário pedir.

use crate::{Change, Lighting, Mode, Rgb, Settings, Style};

/// Iluminação lida do teclado com os ajustes ainda não aplicados por cima.
///
/// Os ajustes são normalizados a cada mudança: um ajuste igual ao que já está no
/// teclado deixa de ser ajuste, e os que não podem ser gravados juntos são
/// descartados. Sem o teclado, a base é o último estado conhecido; os ajustes
/// continuam e são normalizados de novo quando o teclado for lido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// Estado do teclado conectado.
    applied: Option<Lighting>,
    /// Último estado lido, ou um padrão, para mostrar sem o teclado.
    known: Option<Lighting>,
    /// Ajustes ainda não gravados.
    edits: Change,
    /// Efeito a mostrar, e a ligar, enquanto os LEDs estão desligados. O teclado
    /// não guarda qual efeito estava em uso ao desligar.
    last_style: Style,
    /// Cor que prevalece sobre a escolhida, como a cor do sistema.
    follow: Option<Rgb>,
    /// O teclado conectado só aceita a cor fixa.
    fixed_only: bool,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            applied: None,
            known: None,
            edits: Change::default(),
            last_style: Style::Fixed,
            follow: None,
            fixed_only: false,
        }
    }
}

impl Draft {
    pub fn new() -> Self {
        Self::default()
    }

    /// Estado do teclado conectado, `None` sem o teclado.
    pub fn applied(&self) -> Option<&Lighting> {
        self.applied.as_ref()
    }

    /// O que está por baixo dos ajustes: o teclado conectado ou, sem ele, o
    /// último estado conhecido.
    pub fn base(&self) -> Option<&Lighting> {
        self.applied.as_ref().or(self.known.as_ref())
    }

    /// Se os ajustes podem ser aplicados agora.
    pub fn is_connected(&self) -> bool {
        self.applied.is_some()
    }

    /// Ajustes ainda não aplicados, já normalizados.
    pub fn edits(&self) -> Change {
        self.edits
    }

    pub fn is_dirty(&self) -> bool {
        !self.edits.is_empty()
    }

    /// Recebe o estado lido do teclado, mantendo os ajustes ainda não gravados.
    pub fn set_applied(&mut self, lighting: Lighting) {
        if let Some(style) = lighting.style() {
            self.last_style = style;
        }
        self.applied = Some(lighting);
        self.known = Some(lighting);
        self.normalize();
    }

    /// Estado a mostrar enquanto o teclado não estiver conectado, como o último
    /// lido em outra vez que o app foi aberto.
    pub fn set_known(&mut self, lighting: Lighting) {
        self.known = Some(lighting);
        if self.applied.is_none() {
            if let Some(style) = lighting.style() {
                self.last_style = style;
            }
            self.normalize();
        }
    }

    /// Esquece o teclado conectado. Os ajustes ficam, sobre o último estado lido.
    pub fn disconnect(&mut self) {
        self.applied = None;
        self.normalize();
    }

    /// Altera os ajustes. O resultado é normalizado em seguida.
    pub fn edit(&mut self, change: impl FnOnce(&mut Change)) {
        change(&mut self.edits);
        self.normalize();
    }

    /// Troca todos os ajustes, por exemplo pela última escolha guardada. Só
    /// ficam os que diferem do teclado.
    pub fn set_edits(&mut self, change: Change) {
        self.edits = change;
        self.normalize();
    }

    /// Volta para o que está aplicado no teclado. A cor seguida, se houver,
    /// continua valendo.
    pub fn discard(&mut self) {
        self.set_edits(Change::default());
    }

    /// Cor que deve prevalecer sobre a escolhida, ou `None` para usar a escolhida.
    /// Sem ela, a cor seguida que ainda não foi aplicada deixa de ser ajuste.
    pub fn set_follow(&mut self, color: Option<Rgb>) {
        if color.is_none() && self.follow.is_some() {
            self.edits.color = None;
        }
        self.follow = color;
        self.normalize();
    }

    /// Diz se os efeitos nativos podem ser aplicados. Sem eles, um efeito já
    /// escolhido é descartado, com os ajustes que eram dele.
    pub fn set_effects_allowed(&mut self, allowed: bool) {
        self.fixed_only = !allowed;
        self.normalize();
    }

    /// Efeito aceso na base ou, com os LEDs desligados, o que será ligado.
    /// `None` em um modo que o GF75 não controla.
    fn base_style(&self) -> Option<Style> {
        let base = self.base()?;
        match base.mode {
            Mode::Off => Some(self.last_style),
            _ => base.style(),
        }
    }

    /// Efeito mostrado, com os ajustes por cima. `None` em um modo que o GF75
    /// não controla, enquanto nenhum efeito ou cor for escolhido.
    pub fn style(&self) -> Option<Style> {
        self.edits
            .style
            .or_else(|| self.base_style())
            .or(self.edits.color.map(|_| Style::Fixed))
    }

    /// Ajustes a enviar, dizendo sempre a que efeito se referem.
    pub fn pending(&self) -> Change {
        let only_off = self.edits
            == Change {
                power: Some(false),
                ..Change::default()
            };
        Change {
            style: self.style().filter(|_| !only_off),
            ..self.edits
        }
    }

    /// Ajuste que leva a cor seguida ao teclado, sem os outros ajustes.
    ///
    /// Com os LEDs desligados ou em um efeito com cores próprias, não há nada a
    /// acompanhar.
    pub fn follow_change(&self) -> Option<Change> {
        let color = self.follow?;
        let applied = self.applied?;
        let style = applied.style().filter(|style| style.accepts_color())?;
        (applied.settings(style).color != Some(color)).then(|| Change {
            style: Some(style),
            color: Some(color),
            ..Change::default()
        })
    }

    /// Como a iluminação ficaria com os ajustes aplicados. `None` sem uma base,
    /// lida ou conhecida.
    ///
    /// Em um modo que o GF75 não controla, o modo continua o mesmo e os ajustes
    /// valem para a cor fixa, como no teclado. A cor guardada em
    /// [`Lighting::custom_slot`] fica como foi lida.
    pub fn preview(&self) -> Option<Lighting> {
        let mut preview = *self.base()?;
        let edits = self.edits;
        let style = self.style();
        let on = edits.power.unwrap_or(preview.mode != Mode::Off);
        let target = style.unwrap_or(Style::Fixed);

        let mut settings = preview.settings(target);
        if edits.multicolor {
            settings.color = None;
        } else if let Some(color) = edits.color {
            settings.color = Some(color);
        }
        if let Some(level) = edits.brightness {
            settings.brightness = level;
        }
        if let Some(speed) = edits.speed {
            settings.speed = speed;
        }
        set_settings(&mut preview, target, settings);

        preview.mode = match style {
            _ if !on => Mode::Off,
            Some(Style::Fixed) => Mode::Fixed,
            Some(Style::Effect(effect)) => Mode::Effect(effect),
            None => preview.mode,
        };
        Some(preview)
    }

    /// Deixa nos ajustes só o que muda algo no teclado e pode ser gravado junto.
    fn normalize(&mut self) {
        let Some(&applied) = self.base() else {
            return;
        };
        if self.fixed_only {
            self.last_style = Style::Fixed;
            if matches!(self.edits.style, Some(Style::Effect(_))) {
                // Ligar era parte da escolha do efeito; desligar vale sem ele.
                self.edits = Change {
                    power: self.edits.power.filter(|on| !on),
                    ..Change::default()
                };
            }
        }
        let applied_on = applied.mode != Mode::Off;
        let mut edits = self.edits;
        let on = edits.power.unwrap_or(applied_on);

        if !applied_on {
            if let Some(style) = edits.style.take() {
                self.last_style = style;
            }
            edits.style = Some(self.last_style).filter(|style| on && *style != Style::Fixed);
        } else if edits.style == applied.style() {
            edits.style = None;
        }
        self.edits = edits;

        let target = self.style();
        let accepts_color = target.is_none_or(Style::accepts_color);
        let is_effect = matches!(target, Some(Style::Effect(_)));
        let current = target.map(|style| applied.settings(style));
        // Em um modo desconhecido, a cor guardada não é a que os LEDs mostram.
        let applied_color = current
            .filter(|_| applied.mode != Mode::Other || edits.style.is_some())
            .and_then(|settings| settings.color);
        edits.color = self
            .follow
            .or(edits.color)
            .filter(|color| accepts_color && Some(*color) != applied_color);
        edits.multicolor &=
            is_effect && accepts_color && edits.color.is_none() && applied_color.is_some();
        edits.brightness = edits
            .brightness
            .filter(|level| current.is_none_or(|settings| settings.brightness != *level));
        edits.speed = edits
            .speed
            .filter(|speed| is_effect && current.is_some_and(|settings| settings.speed != *speed));
        if !on && is_effect {
            // Os ajustes de um efeito só podem ser gravados com ele aceso.
            edits = Change {
                style: edits.style,
                ..Change::default()
            };
        }
        // Uma cor sozinha ligaria os LEDs, então "desligado" precisa ir junto.
        let keep_off = !on && edits.color.is_some();
        edits.power = (on != applied_on || keep_off).then_some(on);
        self.edits = edits;
    }
}

fn set_settings(lighting: &mut Lighting, style: Style, settings: Settings) {
    match style {
        Style::Fixed => {
            lighting.color = settings.color;
            lighting.brightness = settings.brightness;
        }
        Style::Effect(effect) => lighting.effects[usize::from(effect.number()) - 2] = settings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Effect;

    const RED: Rgb = Rgb::new(0xff, 0x00, 0x00);
    const GREEN: Rgb = Rgb::new(0x00, 0xff, 0x00);
    const BLUE: Rgb = Rgb::new(0x35, 0x84, 0xe4);
    const YELLOW: Rgb = Rgb::new(0xff, 0xff, 0x00);

    fn fixed(mode: Mode, color: Option<Rgb>, brightness: u8) -> Lighting {
        Lighting {
            mode,
            color,
            brightness,
            custom_slot: RED,
            effects: Default::default(),
        }
    }

    /// Cor fixa vermelha e todos os efeitos com a mesma cor, brilho 7 e velocidade 3.
    fn effects(mode: Mode, color: Option<Rgb>) -> Lighting {
        Lighting {
            mode,
            color: Some(RED),
            brightness: 9,
            custom_slot: RED,
            effects: [Settings {
                color,
                brightness: 7,
                speed: 3,
            }; 17],
        }
    }

    fn effect(number: u8) -> Effect {
        Effect::new(number).unwrap()
    }

    fn style(number: u8) -> Option<Style> {
        Some(Style::Effect(effect(number)))
    }

    fn draft(lighting: Lighting) -> Draft {
        let mut draft = Draft::new();
        draft.set_applied(lighting);
        draft
    }

    #[test]
    fn mostrar_o_estado_nao_cria_ajustes() {
        let mut draft = Draft::new();
        for state in [
            fixed(Mode::Fixed, Some(BLUE), 9),
            fixed(Mode::Off, Some(BLUE), 3),
            fixed(Mode::Other, None, 0),
            effects(Mode::Effect(effect(6)), None),
        ] {
            draft.set_applied(state);
            assert!(!draft.is_dirty(), "{state:?}");
            assert_eq!(draft.preview(), Some(state));
        }
    }

    #[test]
    fn sem_leitura_nao_ha_previa_nem_normalizacao() {
        let mut draft = Draft::new();
        draft.edit(|edits| edits.brightness = Some(4));
        assert_eq!(draft.preview(), None);
        assert_eq!(draft.edits().brightness, Some(4));
        assert_eq!(draft.follow_change(), None);
    }

    #[test]
    fn ajustes_sobrevivem_a_releitura_e_viram_um_pedido() {
        let mut draft = draft(fixed(Mode::Fixed, Some(YELLOW), 9));
        draft.edit(|edits| edits.color = Some(BLUE));
        draft.edit(|edits| edits.brightness = Some(4));
        draft.set_applied(fixed(Mode::Fixed, Some(YELLOW), 9));
        let expected = Change {
            style: Some(Style::Fixed),
            color: Some(BLUE),
            brightness: Some(4),
            ..Change::default()
        };
        assert_eq!(draft.pending(), expected);
        assert_eq!(draft.preview(), Some(fixed(Mode::Fixed, Some(BLUE), 4)));

        // Depois de gravados, deixam de ser ajustes.
        draft.set_applied(fixed(Mode::Fixed, Some(BLUE), 4));
        assert!(!draft.is_dirty());
    }

    #[test]
    fn voltar_ao_valor_do_teclado_limpa_o_ajuste() {
        let mut draft = draft(fixed(Mode::Fixed, Some(BLUE), 4));
        draft.edit(|edits| edits.power = Some(false));
        assert!(draft.is_dirty());
        assert_eq!(draft.preview().unwrap().mode, Mode::Off);
        draft.edit(|edits| edits.power = Some(true));
        assert!(!draft.is_dirty());
    }

    #[test]
    fn descartar_volta_ao_aplicado() {
        let state = fixed(Mode::Fixed, Some(BLUE), 4);
        let mut draft = draft(state);
        draft.edit(|edits| {
            edits.color = Some(RED);
            edits.brightness = Some(9);
        });
        assert_ne!(draft.preview(), Some(state));
        draft.discard();
        assert!(!draft.is_dirty());
        assert_eq!(draft.preview(), Some(state));
    }

    #[test]
    fn desligado_com_cor_escolhida_nao_liga_os_leds() {
        let mut draft = draft(fixed(Mode::Off, Some(BLUE), 4));
        draft.edit(|edits| {
            edits.color = Some(RED);
            edits.power = Some(true);
        });
        assert_eq!(draft.edits().power, Some(true));
        draft.edit(|edits| edits.power = Some(false));
        assert_eq!(draft.edits().power, Some(false));
        assert_eq!(draft.edits().color, Some(RED));
        let preview = draft.preview().unwrap();
        assert_eq!((preview.mode, preview.color), (Mode::Off, Some(RED)));
    }

    #[test]
    fn modo_desconhecido_ignora_a_cor_guardada() {
        let mut draft = draft(fixed(Mode::Other, Some(RED), 4));
        assert_eq!(draft.style(), None);
        draft.edit(|edits| edits.color = Some(RED));
        assert_eq!(draft.edits().color, Some(RED));
        assert_eq!(draft.style(), Some(Style::Fixed));
        assert_eq!(draft.preview().unwrap().mode, Mode::Fixed);
    }

    #[test]
    fn a_ultima_escolha_so_vale_no_que_difere() {
        let choice = Change {
            color: Some(BLUE),
            brightness: Some(7),
            ..Change::default()
        };
        let mut draft = draft(fixed(Mode::Fixed, Some(BLUE), 4));
        draft.set_edits(choice);
        assert_eq!(draft.edits().color, None);
        assert_eq!(draft.edits().brightness, Some(7));

        draft.set_applied(fixed(Mode::Off, None, 7));
        draft.set_edits(choice);
        assert_eq!(draft.edits().power, Some(false), "não liga os LEDs");
    }

    #[test]
    fn a_cor_seguida_prevalece_e_acompanha_so_o_que_aceita_cor() {
        let mut draft = draft(fixed(Mode::Fixed, Some(YELLOW), 9));
        draft.set_follow(Some(BLUE));
        assert_eq!(draft.edits().color, Some(BLUE));
        draft.edit(|edits| edits.color = Some(RED));
        assert_eq!(draft.edits().color, Some(BLUE), "segue enquanto ligada");
        draft.set_follow(None);
        draft.edit(|edits| edits.color = None);
        assert!(!draft.is_dirty());

        draft.set_follow(Some(BLUE));
        let follow = Some(Change {
            style: Some(Style::Fixed),
            color: Some(BLUE),
            ..Change::default()
        });
        for (mode, color, expected) in [
            (Mode::Fixed, Some(YELLOW), follow),
            (Mode::Fixed, None, follow),
            (Mode::Fixed, Some(BLUE), None),
            (Mode::Off, Some(YELLOW), None),
            (Mode::Other, Some(YELLOW), None),
        ] {
            draft.set_applied(fixed(mode, color, 9));
            assert_eq!(draft.follow_change(), expected, "{mode:?} {color:?}");
        }
    }

    #[test]
    fn a_cor_seguida_nao_leva_os_outros_ajustes() {
        let mut draft = draft(fixed(Mode::Fixed, Some(YELLOW), 9));
        draft.edit(|edits| edits.brightness = Some(2));
        draft.set_follow(Some(BLUE));
        assert_eq!(
            draft.follow_change(),
            Some(Change {
                style: Some(Style::Fixed),
                color: Some(BLUE),
                ..Change::default()
            })
        );
        assert_eq!(draft.edits().brightness, Some(2));
    }

    #[test]
    fn escolher_um_efeito_descarta_os_ajustes_do_anterior() {
        let mut draft = draft(effects(Mode::Fixed, None));
        draft.edit(|edits| edits.color = Some(BLUE));
        draft.edit(|edits| {
            *edits = Change {
                power: Some(true),
                style: style(6),
                ..Change::default()
            }
        });
        draft.edit(|edits| edits.speed = Some(0));
        let swirl = Change {
            style: style(6),
            speed: Some(0),
            ..Change::default()
        };
        assert_eq!(draft.pending(), swirl);

        let preview = draft.preview().unwrap();
        assert_eq!(preview.mode, Mode::Effect(effect(6)));
        assert_eq!(
            preview.settings(Style::Effect(effect(6))),
            Settings {
                color: None,
                brightness: 7,
                speed: 0,
            }
        );
        assert_eq!(preview.color, Some(RED), "a cor fixa não muda");
    }

    #[test]
    fn cor_e_multicolorido_se_excluem() {
        let mut draft = draft(effects(Mode::Effect(effect(6)), Some(RED)));
        draft.edit(|edits| {
            edits.color = None;
            edits.multicolor = true;
        });
        assert!(draft.pending().multicolor);
        assert_eq!(
            draft
                .preview()
                .unwrap()
                .settings(Style::Effect(effect(6)))
                .color,
            None
        );
        draft.edit(|edits| {
            edits.color = Some(GREEN);
            edits.multicolor = false;
        });
        assert!(!draft.pending().multicolor);
        assert_eq!(draft.pending().color, Some(GREEN));
        draft.edit(|edits| edits.color = Some(RED));
        assert!(!draft.is_dirty());
    }

    #[test]
    fn desligado_lembra_o_efeito() {
        let mut draft = draft(effects(Mode::Effect(effect(6)), Some(RED)));
        draft.edit(|edits| edits.power = Some(false));
        assert_eq!(
            draft.pending(),
            Change {
                power: Some(false),
                ..Change::default()
            }
        );
        draft.set_applied(effects(Mode::Off, Some(RED)));
        assert!(!draft.is_dirty());
        assert_eq!(draft.style(), style(6));
        draft.edit(|edits| edits.power = Some(true));
        assert_eq!(
            draft.pending(),
            Change {
                power: Some(true),
                style: style(6),
                ..Change::default()
            }
        );
        assert_eq!(draft.preview().unwrap().mode, Mode::Effect(effect(6)));
        draft.edit(|edits| edits.power = Some(false));
        assert!(!draft.is_dirty());
    }

    #[test]
    fn sem_os_efeitos_so_a_cor_fixa_pode_ser_pedida() {
        // O efeito escolhido sem o teclado cai ao conectar, com os ajustes dele.
        let mut draft = Draft::new();
        draft.set_known(effects(Mode::Effect(effect(6)), Some(RED)));
        draft.edit(|edits| {
            edits.style = style(5);
            edits.power = Some(true);
            edits.brightness = Some(2);
        });
        assert!(draft.is_dirty());
        draft.set_effects_allowed(false);
        draft.set_applied(effects(Mode::Other, Some(RED)));
        assert!(!draft.is_dirty());

        // Uma cor vale para a cor fixa.
        draft.edit(|edits| edits.color = Some(BLUE));
        assert_eq!(draft.pending().style, Some(Style::Fixed));
        assert_eq!(draft.pending().color, Some(BLUE));
        draft.discard();

        // Religar não volta ao efeito visto antes, e a última escolha guardada
        // com um efeito não é oferecida.
        draft.set_applied(effects(Mode::Off, Some(RED)));
        draft.edit(|edits| edits.power = Some(true));
        assert_eq!(draft.pending().style, Some(Style::Fixed));
        draft.set_edits(Change {
            style: style(6),
            power: Some(true),
            ..Change::default()
        });
        assert!(!draft.is_dirty());

        // Desligar continua valendo.
        draft.set_applied(effects(Mode::Fixed, Some(RED)));
        draft.set_edits(Change {
            style: style(6),
            power: Some(false),
            ..Change::default()
        });
        assert_eq!(draft.edits().power, Some(false));
    }

    #[test]
    fn efeito_desligado_nao_guarda_ajustes() {
        let mut draft = draft(effects(Mode::Off, Some(RED)));
        draft.set_edits(Change {
            style: style(6),
            brightness: Some(2),
            ..Change::default()
        });
        assert!(!draft.is_dirty());
    }

    #[test]
    fn efeitos_com_cores_proprias_nao_recebem_cor() {
        let mut draft = draft(effects(Mode::Fixed, None));
        draft.set_follow(Some(BLUE));
        for number in [3, 15, 16, 17] {
            draft.disconnect();
            draft.set_applied(effects(Mode::Effect(effect(number)), None));
            assert!(!draft.is_dirty(), "{number}");
            assert_eq!(draft.follow_change(), None);
        }
    }

    #[test]
    fn desconectar_mantem_os_ajustes_sobre_o_ultimo_estado() {
        let state = fixed(Mode::Fixed, Some(BLUE), 4);
        let mut draft = draft(state);
        draft.edit(|edits| edits.brightness = Some(2));
        draft.disconnect();
        assert!(!draft.is_connected());
        assert_eq!(draft.applied(), None);
        assert_eq!(draft.base(), Some(&state));
        assert_eq!(draft.edits().brightness, Some(2));
        assert_eq!(draft.preview().unwrap().brightness, 2);
        assert_eq!(
            draft.follow_change(),
            None,
            "sem teclado, nada a acompanhar"
        );

        // Ajustes feitos sem o teclado valem ao conectar, se ainda forem diferentes.
        draft.edit(|edits| edits.color = Some(RED));
        draft.set_applied(fixed(Mode::Fixed, Some(RED), 9));
        assert!(draft.is_connected());
        assert_eq!(draft.edits().color, None, "o teclado já está vermelho");
        assert_eq!(draft.edits().brightness, Some(2));
    }

    #[test]
    fn o_estado_conhecido_serve_de_base_sem_o_teclado() {
        let mut draft = Draft::new();
        assert_eq!(draft.preview(), None);
        let known = effects(Mode::Effect(effect(6)), Some(RED));
        draft.set_known(known);
        assert!(!draft.is_connected());
        assert_eq!(draft.preview(), Some(known));
        assert_eq!(draft.style(), style(6));
        draft.edit(|edits| edits.speed = Some(0));
        assert_eq!(draft.pending().speed, Some(0));

        // Com o teclado conectado, o estado conhecido não muda a base.
        let real = fixed(Mode::Fixed, Some(BLUE), 9);
        draft.set_applied(real);
        draft.set_known(fixed(Mode::Off, None, 1));
        assert_eq!(draft.base(), Some(&real));
    }

    #[test]
    fn sem_a_cor_seguida_ela_deixa_de_ser_ajuste() {
        let mut draft = Draft::new();
        draft.set_applied(fixed(Mode::Fixed, Some(RED), 9));
        draft.edit(|edits| edits.brightness = Some(3));
        draft.set_follow(Some(BLUE));
        assert_eq!(draft.edits().color, Some(BLUE));
        draft.set_follow(None);
        assert_eq!(draft.edits().color, None);
        assert_eq!(draft.edits().brightness, Some(3), "os outros ficam");
        assert_eq!(draft.follow_change(), None);

        // Uma cor escolhida depois não é apagada.
        draft.edit(|edits| edits.color = Some(GREEN));
        draft.set_follow(None);
        assert_eq!(draft.edits().color, Some(GREEN));
    }
}
