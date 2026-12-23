// SPDX-License-Identifier: GPL-3.0-or-later

use std::thread;
use std::time::Instant;

use crate::direct::{Pace, Pacer};

use crate::model::{Mismatch, Revision};
use crate::protocol::{
    Config, DirectFrame, EffectAccess, Limits, Palette, REPORT_LEN, ReadCommand, Signature,
    WriteCommand,
};
use crate::protocol::{MULTICOLOR, Report};
use crate::states::States;
use crate::transport::{DeviceNode, HidTransport, Transport};
use crate::{Effect, Error, Rgb};

/// Tentativas de uma mesma leitura. Gravações nunca são repetidas.
const READ_ATTEMPTS: usize = 3;

/// F75 conectado pelo cabo, com o modelo já confirmado.
pub struct Keyboard {
    transport: Box<dyn Transport>,
    rejected_replies: Vec<Error>,
    read_attempts: usize,
    limits: Limits,
    pacer: Pacer,
    revision: Revision,
}

/// Estado da iluminação em um dado momento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub config: Config,
    pub palette: Palette,
}

/// O que os LEDs estão mostrando.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Off,
    Fixed,
    /// Um dos efeitos nativos validados.
    Effect(Effect),
    /// Efeito não validado ou cores por tecla, fora do controle do GF75.
    Other,
}

/// O que o GF75 pode mostrar nos LEDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Fixed,
    Effect(Effect),
}

impl Style {
    const fn number(self) -> u8 {
        match self {
            Self::Fixed => 1,
            Self::Effect(effect) => effect.number(),
        }
    }

    /// `false` nos efeitos com padrão de cores próprio.
    pub const fn accepts_color(self) -> bool {
        match self {
            Self::Fixed => true,
            Self::Effect(effect) => effect.accepts_color(),
        }
    }
}

/// Ajustes guardados de um efeito.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Settings {
    /// `None` no modo multicolorido ou com padrão de cores próprio.
    pub color: Option<Rgb>,
    /// De 0 a 9.
    pub brightness: u8,
    /// De 0, mais lenta, a 4.
    pub speed: u8,
}

/// Resumo da iluminação. Cor e brilho são sempre os da cor fixa; os dos efeitos
/// ficam em `effects`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lighting {
    pub mode: Mode,
    /// `None` no modo multicolorido.
    pub color: Option<Rgb>,
    /// De 0 a 9.
    pub brightness: u8,
    /// Cor guardada em [`Palette::custom_slot`], mesmo que não esteja em uso.
    pub custom_slot: Rgb,
    /// Ajustes dos efeitos nativos, a partir do 2. Use [`Self::settings`].
    pub effects: [Settings; 17],
}

impl Lighting {
    /// Estado a mostrar quando o teclado nunca foi lido: cor fixa branca no
    /// brilho máximo, e os efeitos também em branco.
    pub fn fallback() -> Self {
        const WHITE: Rgb = Rgb::new(0xff, 0xff, 0xff);
        let mut effects = [Settings::default(); 17];
        for (effect, settings) in Effect::all().zip(&mut effects) {
            *settings = Settings {
                color: effect.accepts_color().then_some(WHITE),
                brightness: 9,
                speed: 2,
            };
        }
        Self {
            mode: Mode::Fixed,
            color: Some(WHITE),
            brightness: 9,
            custom_slot: WHITE,
            effects,
        }
    }

    pub fn settings(&self, style: Style) -> Settings {
        match style {
            Style::Fixed => Settings {
                color: self.color,
                brightness: self.brightness,
                speed: 0,
            },
            Style::Effect(effect) => self.effects[usize::from(effect.number()) - 2],
        }
    }

    /// Efeito aceso agora, se for um dos que o GF75 controla.
    pub fn style(&self) -> Option<Style> {
        match self.mode {
            Mode::Fixed => Some(Style::Fixed),
            Mode::Effect(effect) => Some(Style::Effect(effect)),
            Mode::Off | Mode::Other => None,
        }
    }
}

/// Ajustes a aplicar juntos. `None` mantém o que está no teclado.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Change {
    pub power: Option<bool>,
    /// A que efeito os ajustes se referem. Sem ele, valem para o que está aceso ou,
    /// se não houver um conhecido, para a cor fixa.
    pub style: Option<Style>,
    pub color: Option<Rgb>,
    /// Usa várias cores no efeito, em vez de `color`. Não vale para a cor fixa.
    pub multicolor: bool,
    /// De 0 a 9.
    pub brightness: Option<u8>,
    /// De 0 a 4. Não muda nada na cor fixa.
    pub speed: Option<u8>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Junta dois pedidos; onde ambos ajustam o mesmo item, vale o mais novo.
    /// Ajustes de um efeito não passam para outro.
    pub fn then(self, newer: Self) -> Self {
        let power = newer.power.or(self.power);
        if newer.style.is_some() && newer.style != self.style {
            return Self { power, ..newer };
        }
        let recolored = newer.color.is_some() || newer.multicolor;
        let colors = if recolored { newer } else { self };
        Self {
            power,
            style: self.style,
            color: colors.color,
            multicolor: colors.multicolor,
            brightness: newer.brightness.or(self.brightness),
            speed: newer.speed.or(self.speed),
        }
    }
}

impl Snapshot {
    pub fn lighting(&self) -> Lighting {
        let Self { config, palette } = self;
        let mut effects = [Settings::default(); 17];
        for (effect, settings) in Effect::all().zip(&mut effects) {
            let number = effect.number();
            *settings = Settings {
                color: config
                    .color_index(number)
                    .filter(|_| effect.accepts_color())
                    .and_then(|index| palette.color(number, index)),
                brightness: config.brightness(number).unwrap_or_default(),
                speed: config.speed(number).unwrap_or_default(),
            };
        }
        Lighting {
            effects,
            mode: match config.effect() {
                _ if config.is_per_key() => Mode::Other,
                0 => Mode::Off,
                1 => Mode::Fixed,
                number => Effect::new(number)
                    .filter(|effect| effect.is_validated())
                    .map_or(Mode::Other, Mode::Effect),
            },
            color: config
                .color_index(1)
                .and_then(|index| palette.color(1, index)),
            brightness: config.brightness(1).unwrap_or_default(),
            custom_slot: palette.custom_slot(),
        }
    }
}

impl Snapshot {
    /// Mesmo estado com os ajustes de `change` na cor fixa.
    fn with_fixed_change(&self, change: &Change) -> Result<Self, Error> {
        if change.multicolor {
            return Err(Error::InvalidEffectColor {
                effect: Style::Fixed.number(),
                index: MULTICOLOR,
            });
        }
        let mut next = self.clone();
        if let Some(color) = change.color {
            let position = self.palette.find_factory(1, color).unwrap_or_else(|| {
                next.palette = self.palette.with_first_fixed_color(color);
                0
            });
            next.config = next.config.with_palette_color(position);
        }
        if let Some(level) = change.brightness {
            next.config = next.config.with_fixed_brightness(level)?;
        }
        Ok(next)
    }

    /// Mesmo estado com os ajustes de `change` no efeito. A cor também o seleciona.
    fn with_effect_change(&self, effect: Effect, change: &Change) -> Result<Self, Error> {
        let mut next = self.clone();
        if change.multicolor {
            next.config = next.config.with_effect_color(effect, MULTICOLOR)?;
        } else if let Some(color) = change.color {
            let position = match self.palette.find_factory(effect.number(), color) {
                Some(position) => position,
                None => {
                    next.palette = self.palette.with_first_effect_color(effect, color)?;
                    0
                }
            };
            next.config = next.config.with_effect_color(effect, position)?;
        }
        if let Some(level) = change.brightness {
            next.config = next.config.with_effect_brightness(effect, level)?;
        }
        if let Some(speed) = change.speed {
            next.config = next.config.with_effect_speed(effect, speed)?;
        }
        Ok(next)
    }
}

impl Config {
    fn with_style(&self, style: Style) -> Self {
        match style {
            Style::Fixed => self.with_fixed_effect(),
            Style::Effect(effect) => self.with_native_effect(effect),
        }
    }
}

impl Keyboard {
    /// Aplica vários ajustes de uma vez, gravando só o que mudou.
    ///
    /// Uma cor ou um efeito liga os LEDs, a não ser que `power` peça o contrário.
    /// Se a cor já existir na paleta, só é selecionada. Senão, ocupa a primeira
    /// posição do efeito. A da cor fixa é a de [`Palette::custom_slot`]; guarde o
    /// valor anterior para poder devolvê-lo com [`Self::restore_custom_slot`].
    ///
    /// Desligar junto com ajustes de um efeito nativo só desliga.
    ///
    /// Em uma revisão sem os efeitos testados, eles são recusados com
    /// [`Error::UntestedRevision`], e os ajustes sem `style` valem para a cor fixa.
    pub fn change(&mut self, change: &Change) -> Result<(), Error> {
        if change.is_empty() {
            return Ok(());
        }
        let current = self.snapshot()?;
        let style = change
            .style
            .or_else(|| self.visible(&current).style())
            .unwrap_or(Style::Fixed);
        if style != Style::Fixed && change.power != Some(false) && !self.effects_allowed() {
            return Err(Error::UntestedRevision(self.revision.clone()));
        }
        let mut next = match style {
            Style::Fixed => current.with_fixed_change(change)?,
            Style::Effect(effect) => current.with_effect_change(effect, change)?,
        };
        match change.power {
            // Os ajustes de um efeito só podem ser gravados com ele aceso.
            Some(false) if style != Style::Fixed => {
                next.clone_from(&current);
                next.config = next.config.with_leds_off();
            }
            Some(false) => next.config = next.config.with_leds_off(),
            Some(true) => next.config = next.config.with_style(style),
            None if change.style.is_some() => next.config = next.config.with_style(style),
            None => {}
        }
        self.apply(&current, &next)
    }

    /// Mostra a cor em todas as teclas, ligando os LEDs se preciso.
    pub fn set_color(&mut self, color: Rgb) -> Result<(), Error> {
        self.change(&Change {
            style: Some(Style::Fixed),
            color: Some(color),
            ..Change::default()
        })
    }

    /// Muda o brilho da cor fixa, de 0 a 9, sem ligar os LEDs nem trocar o efeito.
    pub fn set_brightness(&mut self, level: u8) -> Result<(), Error> {
        self.change_config(|config| config.with_fixed_brightness(level))
    }

    /// Liga os LEDs com a última cor fixa.
    pub fn turn_on(&mut self) -> Result<(), Error> {
        self.change_config(|config| Ok(config.with_fixed_effect()))
    }

    pub fn turn_off(&mut self) -> Result<(), Error> {
        self.change_config(|config| Ok(config.with_leds_off()))
    }

    /// Devolve uma cor à posição usada pela cor livre, mantendo o modo atual.
    pub fn restore_custom_slot(&mut self, color: Rgb) -> Result<(), Error> {
        let current = self.snapshot()?;
        let next = Snapshot {
            config: current.config.clone(),
            palette: current.palette.with_first_fixed_color(color),
        };
        self.apply(&current, &next)
    }

    fn change_config(
        &mut self,
        change: impl FnOnce(&Config) -> Result<Config, Error>,
    ) -> Result<(), Error> {
        let current = self.config()?;
        let next = change(&current)?;
        self.replace(WriteCommand::Config, &current.0, &next.0)
    }

    /// Leva o teclado de um estado a outro, gravando só o que mudou.
    ///
    /// A paleta só é gravada com a cor fixa ou um efeito validado aceso: há relato
    /// de que o teclado a descarta com os LEDs desligados.
    fn apply(&mut self, current: &Snapshot, next: &Snapshot) -> Result<(), Error> {
        let mut config = current.config.clone();
        if current.palette != next.palette {
            if self.visible(current).style().is_none() {
                let fixed = config.with_fixed_effect();
                self.replace(WriteCommand::Config, &config.0, &fixed.0)?;
                config = fixed;
            }
            self.replace(WriteCommand::Palette, &current.palette.0, &next.palette.0)?;
        }
        if self.limits.effects != EffectAccess::All {
            self.limits.returning = Some([current.config.0[9], current.config.0[10]]);
        }
        let result = self.replace(WriteCommand::Config, &config.0, &next.config.0);
        self.limits.returning = None;
        result
    }

    /// Grava e confere, se houver diferença.
    fn replace<const N: usize>(
        &mut self,
        command: WriteCommand,
        current: &[u8; N],
        next: &[u8; N],
    ) -> Result<(), Error> {
        if current == next {
            return Ok(());
        }
        self.write_over(command, current, next)
    }

    /// Abre o teclado e lê a assinatura. Falha se não for a do F75.
    pub fn open(node: &DeviceNode) -> Result<Self, Error> {
        Self::identify(Box::new(HidTransport::open(node)?), node.revision().clone())
    }

    /// Revisão do teclado e se ela é conhecida.
    pub fn revision(&self) -> &Revision {
        &self.revision
    }

    fn identify(transport: Box<dyn Transport>, revision: Revision) -> Result<Self, Error> {
        let effects = if revision.features.effects {
            EffectAccess::Validated
        } else {
            EffectAccess::FixedOnly
        };
        let mut keyboard = Self {
            transport,
            rejected_replies: Vec::new(),
            read_attempts: READ_ATTEMPTS,
            limits: effects.into(),
            pacer: Pacer::new(),
            revision,
        };
        let signature = Signature(keyboard.read(ReadCommand::Signature)?);
        if signature != Signature::f75() {
            return Err(Error::Unrecognized(Mismatch::Reply(signature)));
        }
        Ok(keyboard)
    }

    /// Lê configuração e paleta duas vezes e exige resultados iguais.
    pub fn snapshot(&mut self) -> Result<Snapshot, Error> {
        Ok(Snapshot {
            config: self.config()?,
            palette: self.palette()?,
        })
    }

    /// Resumo da iluminação. Em uma revisão sem os efeitos testados, um efeito
    /// nativo aparece como [`Mode::Other`].
    pub fn lighting(&mut self) -> Result<Lighting, Error> {
        let snapshot = self.snapshot()?;
        Ok(self.visible(&snapshot))
    }

    /// A iluminação e os estados trocados no próprio teclado, na mesma leitura. Em
    /// uma revisão não testada, os estados ficam vazios.
    pub fn lighting_and_states(&mut self) -> Result<(Lighting, States), Error> {
        let snapshot = self.snapshot()?;
        let states = if self.revision.known {
            States::read(&snapshot.config)
        } else {
            States::default()
        };
        Ok((self.visible(&snapshot), states))
    }

    fn visible(&self, snapshot: &Snapshot) -> Lighting {
        let mut lighting = snapshot.lighting();
        if matches!(lighting.mode, Mode::Effect(_)) && !self.effects_allowed() {
            lighting.mode = Mode::Other;
        }
        lighting
    }

    fn effects_allowed(&self) -> bool {
        self.limits.effects != EffectAccess::FixedOnly
    }

    /// Desliga as releituras: a primeira resposta malformada vira erro.
    pub fn disable_read_retries(&mut self) {
        self.read_attempts = 1;
    }

    /// Libera os efeitos nativos ainda não testados. Só para a ferramenta que os
    /// valida no teclado de referência.
    pub fn allow_unvalidated_effects(&mut self) {
        self.limits.effects = EffectAccess::All;
    }

    /// Libera o modo direto em uma revisão não testada. Só para a ferramenta que o
    /// valida.
    pub fn allow_untested_direct_mode(&mut self) {
        self.revision.features.direct = true;
    }

    /// Envia um quadro do modo direto, que substitui o efeito nativo sem gravar
    /// nada. Chame a cada quadro, mesmo que repetido: um quadro igual ao último só
    /// é reenviado para manter o modo direto. Se o anterior foi há pouco tempo,
    /// espera o necessário para não passar da taxa.
    ///
    /// Devolve `false` se o quadro não precisou ser enviado. Depois de uma falha,
    /// o próximo é sempre enviado.
    pub fn send_frame(&mut self, frame: &DirectFrame) -> Result<bool, Error> {
        if !self.revision.features.direct {
            return Err(Error::UntestedRevision(self.revision.clone()));
        }
        match self.pacer.plan(frame, Instant::now()) {
            Pace::Skip => return Ok(false),
            Pace::Wait(wait) => thread::sleep(wait),
            Pace::Send => {}
        }
        let result = self.transport.stream(&frame.request());
        self.pacer.sent(frame, Instant::now());
        if result.is_err() {
            self.pacer.stop();
        }
        result.map(|()| true)
    }

    /// Para o envio. Cerca de 2 s depois do último quadro, o teclado volta sozinho
    /// ao efeito nativo; nada é gravado.
    pub fn stop_frames(&mut self) {
        self.pacer.stop();
    }

    /// Quadros por segundo do modo direto, de 1 a [`MAX_FRAME_RATE`]. O padrão é
    /// [`DEFAULT_FRAME_RATE`].
    ///
    /// [`MAX_FRAME_RATE`]: crate::MAX_FRAME_RATE
    /// [`DEFAULT_FRAME_RATE`]: crate::DEFAULT_FRAME_RATE
    pub fn set_frame_rate(&mut self, rate: u8) -> Result<(), Error> {
        self.pacer.set_rate(rate)
    }

    /// O modo direto ainda pode estar segurando os LEDs. Enquanto isso, as
    /// gravações são recusadas.
    pub fn direct_mode_active(&self) -> bool {
        self.pacer.holds_leds(Instant::now())
    }

    /// Respostas malformadas descartadas até agora, para diagnóstico.
    pub fn rejected_replies(&self) -> &[Error] {
        &self.rejected_replies
    }

    pub fn config(&mut self) -> Result<Config, Error> {
        self.read_stable(ReadCommand::Config).map(Config)
    }

    pub fn palette(&mut self) -> Result<Palette, Error> {
        self.read_stable(ReadCommand::Palette).map(Palette)
    }

    /// Grava a configuração, mesmo que igual à atual, e confere o resultado.
    pub fn write_config(&mut self, next: &Config) -> Result<(), Error> {
        self.write(WriteCommand::Config, &next.0)
    }

    /// Grava a paleta, mesmo que igual à atual, e confere o resultado.
    pub fn write_palette(&mut self, next: &Palette) -> Result<(), Error> {
        self.write(WriteCommand::Palette, &next.0)
    }

    /// Lê o estado atual, recusa mudanças não documentadas, grava e relê.
    fn write<const N: usize>(
        &mut self,
        command: WriteCommand,
        next: &[u8; N],
    ) -> Result<(), Error> {
        let current = self.read_stable(command.read_back())?;
        self.write_over(command, &current, next)
    }

    /// `current` deve ter acabado de ser lido.
    fn write_over<const N: usize>(
        &mut self,
        command: WriteCommand,
        current: &[u8; N],
        next: &[u8; N],
    ) -> Result<(), Error> {
        if self.direct_mode_active() {
            return Err(Error::DirectModeActive);
        }
        let request = command.request(current, next, self.limits)?;
        self.transport.write(&request)?;
        if self.read::<N>(command.read_back())? != *next {
            return Err(Error::VerifyFailed(command));
        }
        Ok(())
    }

    fn read_stable<const N: usize>(&mut self, command: ReadCommand) -> Result<[u8; N], Error> {
        let first = self.read(command)?;
        if self.read(command)? != first {
            return Err(Error::UnstableRead(command));
        }
        Ok(first)
    }

    fn read<const N: usize>(&mut self, command: ReadCommand) -> Result<[u8; N], Error> {
        let mut attempt = 1;
        loop {
            match self.read_once(command) {
                Err(error) if error.is_malformed_reply() => {
                    self.rejected_replies.push(error.clone());
                    if attempt >= self.read_attempts {
                        return Err(error);
                    }
                    attempt += 1;
                }
                result => return result,
            }
        }
    }

    fn read_once<const N: usize>(&mut self, command: ReadCommand) -> Result<[u8; N], Error> {
        let mut reply: Report = [0; REPORT_LEN];
        let received = self.transport.exchange(&command.request(), &mut reply)?;
        command.parse(&reply[..received.min(REPORT_LEN)])
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::VecDeque, rc::Rc};

    use super::*;
    use crate::model::Features;

    /// Teclado de uma revisão com todos os recursos testados.
    fn identify(transport: Box<dyn Transport>) -> Result<Keyboard, Error> {
        let features = Features {
            effects: true,
            direct: true,
        };
        Keyboard::identify(
            transport,
            Revision {
                features,
                ..Revision::default()
            },
        )
    }

    /// O mesmo teclado, em uma revisão não testada.
    fn untested((mut keyboard, writes): (Keyboard, Sent)) -> (Keyboard, Sent) {
        keyboard.limits = EffectAccess::FixedOnly.into();
        keyboard.revision = Revision::default();
        (keyboard, writes)
    }
    use crate::Effect;

    #[test]
    fn o_padrao_e_branco_no_brilho_maximo() {
        let fallback = Lighting::fallback();
        let white = Some(Rgb::new(0xff, 0xff, 0xff));
        assert_eq!(fallback.style(), Some(Style::Fixed));
        assert_eq!((fallback.color, fallback.brightness), (white, 9));
        for effect in Effect::all() {
            let settings = fallback.settings(Style::Effect(effect));
            assert_eq!(settings.brightness, 9);
            let expected = if effect.accepts_color() { white } else { None };
            assert_eq!(settings.color, expected, "{}", effect.number());
        }
    }

    /// Teclado simulado: entrega as respostas na ordem e registra os pedidos.
    struct Simulated {
        replies: VecDeque<Vec<u8>>,
        sent: Rc<RefCell<Vec<Report>>>,
    }

    impl Transport for Simulated {
        fn exchange(&mut self, request: &Report, reply: &mut Report) -> Result<usize, Error> {
            self.sent.borrow_mut().push(*request);
            let data = self
                .replies
                .pop_front()
                .ok_or_else(|| Error::Hid("desconectado".into()))?;
            reply[..data.len()].copy_from_slice(&data);
            Ok(data.len())
        }

        fn write(&mut self, _: &Report) -> Result<(), Error> {
            panic!("a leitura não pode gravar");
        }

        fn stream(&mut self, request: &Report) -> Result<(), Error> {
            self.sent.borrow_mut().push(*request);
            Ok(())
        }
    }

    type Sent = Rc<RefCell<Vec<Report>>>;

    fn simulate(replies: Vec<Vec<u8>>) -> (Box<dyn Transport>, Sent) {
        let sent = Sent::default();
        let transport = Simulated {
            replies: replies.into(),
            sent: sent.clone(),
        };
        (Box::new(transport), sent)
    }

    fn reply(command: ReadCommand, fields: &[(usize, u8)]) -> Vec<u8> {
        let mut data = command.request().to_vec();
        for &(offset, value) in fields {
            data[8 + offset] = value;
        }
        data
    }

    fn signature(model: u8) -> Vec<u8> {
        reply(ReadCommand::Signature, &[(0, 0x03), (5, model)])
    }

    fn config(brightness: u8) -> Vec<u8> {
        reply(
            ReadCommand::Config,
            &[
                (10, 1),
                (58, brightness),
                (59, 0x40),
                (126, 0x5a),
                (127, 0xa5),
            ],
        )
    }

    fn palette() -> Vec<u8> {
        reply(
            ReadCommand::Palette,
            &[
                (21, 0x35),
                (22, 0x84),
                (23, 0xe4),
                (39, 1),
                (40, 2),
                (41, 3),
                (506, 0x5a),
                (507, 0xa5),
            ],
        )
    }

    fn commands(sent: &Sent) -> Vec<u8> {
        sent.borrow().iter().map(|request| request[1]).collect()
    }

    #[test]
    fn modo_direto_envia_so_quadros_novos() {
        let (transport, sent) = simulate(vec![signature(0xcd)]);
        let mut keyboard = identify(transport).unwrap();
        let frame = DirectFrame::solid(Rgb::new(1, 2, 3));
        assert!(!keyboard.direct_mode_active());
        assert_eq!(keyboard.send_frame(&frame), Ok(true));
        assert_eq!(keyboard.send_frame(&frame), Ok(false));
        assert!(keyboard.direct_mode_active());
        assert_eq!(commands(&sent), [0x82, 0x08]);
        assert_eq!(sent.borrow()[1], frame.request());
    }

    #[test]
    fn modo_direto_nunca_passa_da_taxa() {
        let (transport, sent) = simulate(vec![signature(0xcd)]);
        let mut keyboard = identify(transport).unwrap();
        assert_eq!(
            keyboard.set_frame_rate(21),
            Err(Error::InvalidFrameRate(21))
        );
        keyboard.set_frame_rate(20).unwrap();
        let start = Instant::now();
        for level in 0..3 {
            let frame = DirectFrame::solid(Rgb::new(level, 0, 0));
            assert_eq!(keyboard.send_frame(&frame), Ok(true));
        }
        assert!(start.elapsed() >= std::time::Duration::from_millis(100));
        assert_eq!(commands(&sent), [0x82, 0x08, 0x08, 0x08]);
    }

    #[test]
    fn modo_direto_reenvia_depois_de_falhar() {
        let (transport, sent) = simulate(vec![signature(0xcd)]);
        let failing = Failing {
            inner: transport,
            fail_next: true,
        };
        let mut keyboard = identify(Box::new(failing)).unwrap();
        let frame = DirectFrame::solid(Rgb::new(1, 2, 3));
        assert!(keyboard.send_frame(&frame).is_err());
        assert_eq!(keyboard.send_frame(&frame), Ok(true));
        assert_eq!(commands(&sent), [0x82, 0x08]);
    }

    /// Falha no primeiro quadro, como ao desconectar o cabo.
    struct Failing {
        inner: Box<dyn Transport>,
        fail_next: bool,
    }

    impl Transport for Failing {
        fn exchange(&mut self, request: &Report, reply: &mut Report) -> Result<usize, Error> {
            self.inner.exchange(request, reply)
        }

        fn write(&mut self, request: &Report) -> Result<(), Error> {
            self.inner.write(request)
        }

        fn stream(&mut self, request: &Report) -> Result<(), Error> {
            if std::mem::take(&mut self.fail_next) {
                return Err(Error::Hid("desconectado".into()));
            }
            self.inner.stream(request)
        }
    }

    #[test]
    fn le_o_estado_somente_com_comandos_de_leitura() {
        let (transport, sent) = simulate(vec![
            signature(0xcd),
            config(7),
            config(7),
            palette(),
            palette(),
        ]);
        let state = identify(transport).unwrap().snapshot().unwrap();

        assert_eq!(state.config.effect(), 1);
        assert_eq!(state.config.brightness(1), Some(7));
        assert_eq!(state.config.color_index(1), Some(0));
        assert!(!state.config.is_per_key());
        assert_eq!(state.palette.color(1, 0), Some(Rgb::new(0x35, 0x84, 0xe4)));
        assert_eq!(state.palette.color(1, 6), Some(Rgb::new(1, 2, 3)));
        assert_eq!(state.palette.color(1, 7), None);
        for effect in [0, 19, 21, 255] {
            assert_eq!(state.config.brightness(effect), None);
            assert_eq!(state.palette.color(effect, 0), None);
        }
        assert_eq!(commands(&sent), [0x82, 0x84, 0x84, 0x8a, 0x8a]);
    }

    #[test]
    fn para_diante_de_outro_modelo() {
        let (transport, sent) = simulate(vec![signature(0xc6)]);
        assert!(matches!(
            identify(transport),
            Err(Error::Unrecognized(Mismatch::Reply(_)))
        ));
        assert_eq!(commands(&sent), [0x82]);
    }

    #[test]
    fn para_diante_de_leituras_diferentes() {
        let (transport, sent) = simulate(vec![signature(0xcd), config(7), config(8)]);
        let result = identify(transport).unwrap().snapshot();
        assert_eq!(result, Err(Error::UnstableRead(ReadCommand::Config)));
        assert_eq!(commands(&sent), [0x82, 0x84, 0x84]);
    }

    #[test]
    fn para_diante_de_resposta_truncada_ou_desconexao() {
        let mut truncated = config(7);
        truncated.truncate(9);
        let (transport, sent) = simulate(vec![
            signature(0xcd),
            truncated.clone(),
            truncated.clone(),
            truncated,
        ]);
        let result = identify(transport).unwrap().snapshot();
        assert!(matches!(result, Err(Error::ShortReply { .. })));
        assert_eq!(commands(&sent), [0x82, 0x84, 0x84, 0x84]);

        let (transport, _) = simulate(vec![signature(0xcd)]);
        let result = identify(transport).unwrap().snapshot();
        assert_eq!(result, Err(Error::Hid("desconectado".into())));
    }

    #[test]
    fn rele_apos_cabecalho_invalido() {
        // Cabeçalho recebido do teclado de referência em 2026-12-21.
        let mut invalid = palette();
        invalid[..8].copy_from_slice(&[0x21, 0, 0, 0, 1, 0, 0, 2]);
        let (transport, sent) = simulate(vec![
            signature(0xcd),
            config(7),
            config(7),
            invalid,
            palette(),
            palette(),
        ]);
        let mut keyboard = identify(transport).unwrap();
        keyboard.snapshot().unwrap();

        assert_eq!(keyboard.rejected_replies().len(), 1);
        assert_eq!(commands(&sent), [0x82, 0x84, 0x84, 0x8a, 0x8a, 0x8a]);
    }

    #[test]
    fn sem_releituras_para_na_primeira_resposta_malformada() {
        let mut truncated = config(7);
        truncated.truncate(9);
        let (transport, sent) = simulate(vec![signature(0xcd), truncated, config(7)]);
        let mut keyboard = identify(transport).unwrap();
        keyboard.disable_read_retries();
        assert!(matches!(keyboard.snapshot(), Err(Error::ShortReply { .. })));
        assert_eq!(commands(&sent), [0x82, 0x84]);
    }

    /// Teclado simulado com memória, para testar gravações.
    struct Memory {
        config: Vec<u8>,
        palette: Vec<u8>,
        effect: u8,
        ignore_writes: bool,
        writes: Rc<RefCell<Vec<Report>>>,
    }

    impl Transport for Memory {
        fn exchange(&mut self, request: &Report, reply: &mut Report) -> Result<usize, Error> {
            let data = match request[1] {
                0x82 => signature(0xcd),
                0x84 => self.config.clone(),
                0x8a => self.palette.clone(),
                other => panic!("comando não permitido: {other:#04x}"),
            };
            reply[..data.len()].copy_from_slice(&data);
            Ok(data.len())
        }

        fn write(&mut self, request: &Report) -> Result<(), Error> {
            self.writes.borrow_mut().push(*request);
            let (target, len) = match request[1] {
                0x04 => (&mut self.config, 128),
                0x0a => (&mut self.palette, 512),
                other => panic!("comando não permitido: {other:#04x}"),
            };
            // Relato do cloudglides: com os LEDs desligados, a paleta é descartada.
            let discarded = request[1] == 0x0a && self.effect == 0;
            if request[1] == 0x04 {
                self.effect = request[8 + 10];
            }
            if !self.ignore_writes && !discarded {
                target[8..8 + len].copy_from_slice(&request[8..8 + len]);
            }
            Ok(())
        }

        fn stream(&mut self, request: &Report) -> Result<(), Error> {
            self.writes.borrow_mut().push(*request);
            Ok(())
        }
    }

    fn with_memory(config: Vec<u8>, ignore_writes: bool) -> (Keyboard, Sent) {
        let writes = Sent::default();
        let memory = Memory {
            effect: config[8 + 10],
            config,
            palette: palette(),
            ignore_writes,
            writes: writes.clone(),
        };
        (identify(Box::new(memory)).unwrap(), writes)
    }

    #[test]
    fn recusa_gravar_enquanto_o_modo_direto_segura_os_leds() {
        let (mut keyboard, writes) = with_memory(config(9), false);
        keyboard
            .send_frame(&DirectFrame::solid(Rgb::new(1, 2, 3)))
            .unwrap();
        keyboard.stop_frames();
        assert_eq!(keyboard.set_brightness(3), Err(Error::DirectModeActive));
        assert_eq!(keyboard.turn_off(), Err(Error::DirectModeActive));
        assert_eq!(commands(&writes), [0x08], "só o quadro, nenhuma gravação");
    }

    #[test]
    fn regrava_o_mesmo_conteudo() {
        let (mut keyboard, writes) = with_memory(config(9), false);
        let before = keyboard.snapshot().unwrap();
        keyboard.write_config(&before.config).unwrap();
        keyboard.write_palette(&before.palette).unwrap();

        assert_eq!(keyboard.snapshot().unwrap(), before);
        assert_eq!(commands(&writes), [0x04, 0x0a]);
        assert_eq!(writes.borrow()[0][8..136], before.config.as_bytes()[..]);
        assert!(writes.borrow()[0][136..].iter().all(|&b| b == 0));
        assert_eq!(writes.borrow()[1][8..], before.palette.as_bytes()[..]);
    }

    #[test]
    fn muda_cor_brilho_e_liga_desliga() {
        let (mut keyboard, _) = with_memory(config(9), false);
        let before = keyboard.snapshot().unwrap();
        let color = Rgb::new(1, 2, 3);
        keyboard
            .write_palette(&before.palette.with_first_fixed_color(color))
            .unwrap();
        let next = before.config.with_first_fixed_color();
        keyboard
            .write_config(&next.with_fixed_brightness(4).unwrap())
            .unwrap();

        let after = keyboard.snapshot().unwrap();
        assert_eq!(after.palette.color(1, 0), Some(color));
        assert_eq!(after.config.brightness(1), Some(4));
        assert_eq!(after.config.as_bytes()[59], 0x40, "velocidade preservada");

        keyboard
            .write_config(&after.config.with_leds_off())
            .unwrap();
        assert_eq!(keyboard.config().unwrap().effect(), 0);
        keyboard
            .write_config(&after.config.with_fixed_effect())
            .unwrap();
        assert_eq!(keyboard.snapshot().unwrap(), after);
    }

    #[test]
    fn nao_envia_mudanca_em_byte_protegido() {
        let (mut keyboard, writes) = with_memory(config(9), false);
        let mut next = keyboard.config().unwrap();
        next.0[24] = 9;
        assert_eq!(
            keyboard.write_config(&next),
            Err(Error::ProtectedByte {
                command: WriteCommand::Config,
                offset: 24,
            })
        );
        assert!(writes.borrow().is_empty());
    }

    #[test]
    fn efeito_nao_validado_exige_liberacao_e_volta_ao_backup() {
        let (mut keyboard, writes) = with_memory(config(9), false);
        let base = keyboard.config().unwrap();
        let effect = Effect::all().find(|effect| !effect.is_validated()).unwrap();
        let selected = base.with_native_effect(effect);
        assert!(matches!(
            keyboard.write_config(&selected),
            Err(Error::ProtectedByte { offset: 10, .. })
        ));
        assert!(writes.borrow().is_empty());

        keyboard.allow_unvalidated_effects();
        keyboard.write_config(&selected).unwrap();
        let adjusted = selected
            .with_effect_brightness(effect, 3)
            .and_then(|config| config.with_effect_speed(effect, 4))
            .and_then(|config| config.with_effect_color(effect, 2))
            .unwrap();
        keyboard.write_config(&adjusted).unwrap();
        keyboard.write_config(&base).unwrap();
        assert_eq!(keyboard.config().unwrap(), base);
        assert_eq!(commands(&writes), [0x04; 3]);
    }

    #[test]
    fn nao_grava_sobre_leitura_invalida() {
        let (mut keyboard, writes) = with_memory(ReadCommand::Config.request().to_vec(), false);
        let mut bytes = [0; 128];
        bytes[126..].copy_from_slice(&[0x5a, 0xa5]);
        let next = Config::from_bytes(bytes).unwrap();
        assert!(matches!(
            keyboard.write_config(&next),
            Err(Error::MissingTrailer { .. })
        ));
        assert!(writes.borrow().is_empty());
    }

    #[test]
    fn detecta_gravacao_sem_efeito() {
        let (mut keyboard, _) = with_memory(config(9), true);
        let next = keyboard.config().unwrap().with_fixed_brightness(1).unwrap();
        assert_eq!(
            keyboard.write_config(&next),
            Err(Error::VerifyFailed(WriteCommand::Config))
        );
    }

    #[test]
    fn recusa_brilho_fora_da_faixa() {
        let (mut keyboard, _) = with_memory(config(9), false);
        let config = keyboard.config().unwrap();
        assert_eq!(
            config.with_fixed_brightness(10),
            Err(Error::InvalidBrightness(10))
        );
    }

    const BLUE: Rgb = Rgb::new(0x35, 0x84, 0xe4);
    const ORANGE: Rgb = Rgb::new(0xed, 0x5b, 0x00);
    const GREEN: Rgb = Rgb::new(0, 0xff, 0);
    const RED: Rgb = Rgb::new(0xff, 0, 0);

    /// Teclado com a paleta de fábrica, amarelo no brilho máximo.
    fn factory(fields: &[(usize, u8)]) -> (Keyboard, Sent) {
        let mut config = config(9);
        config[8 + 59] = 0x33;
        for &(offset, value) in fields {
            config[8 + offset] = value;
        }
        let mut palette = palette();
        let colors = [
            0xff0000u32,
            0x00ff00,
            0x0000ff,
            0xffff00,
            0xff00ff,
            0x00ffff,
            0xffffff,
        ];
        // As mesmas sete cores em todos os efeitos, como no teclado de referência.
        for (index, color) in colors.iter().cycle().take(23 * 7).enumerate() {
            let start = 8 + 3 * index;
            palette[start..start + 3].copy_from_slice(&color.to_be_bytes()[1..]);
        }
        let writes = Sent::default();
        let memory = Memory {
            effect: config[8 + 10],
            config,
            palette,
            ignore_writes: false,
            writes: writes.clone(),
        };
        (identify(Box::new(memory)).unwrap(), writes)
    }

    fn lighting(keyboard: &mut Keyboard) -> Lighting {
        keyboard.snapshot().unwrap().lighting()
    }

    #[test]
    fn resume_a_iluminacao() {
        let yellow = Some(Rgb::new(0xff, 0xff, 0));
        for (fields, mode, color) in [
            (&[][..], Mode::Fixed, yellow),
            (&[(10, 0)], Mode::Off, yellow),
            (&[(10, 6)], Mode::Effect(effect(6)), yellow),
            (&[(10, 9)], Mode::Other, yellow),
            (&[(9, 1), (10, 21)], Mode::Other, yellow),
            (&[(59, 0x37)], Mode::Fixed, None),
        ] {
            let (mut keyboard, _) = factory(fields);
            let state = lighting(&mut keyboard);
            assert_eq!((state.mode, state.color), (mode, color), "{fields:?}");
            assert_eq!((state.brightness, state.custom_slot), (9, RED));
        }
    }

    #[test]
    fn cor_livre_usa_a_primeira_posicao() {
        let (mut keyboard, writes) = factory(&[]);
        let before = keyboard.snapshot().unwrap();
        keyboard.set_color(BLUE).unwrap();
        assert_eq!(lighting(&mut keyboard).color, Some(BLUE));
        assert_eq!(commands(&writes), [0x0a, 0x04]);

        // Com a posição já selecionada, basta trocar a paleta.
        keyboard.set_color(ORANGE).unwrap();
        assert_eq!(lighting(&mut keyboard).color, Some(ORANGE));
        assert_eq!(commands(&writes), [0x0a, 0x04, 0x0a]);

        let after = keyboard.snapshot().unwrap();
        let changed =
            |a: &[u8], b: &[u8]| -> Vec<usize> { (0..a.len()).filter(|&i| a[i] != b[i]).collect() };
        assert_eq!(changed(&before.config.0, &after.config.0), [59]);
        assert_eq!(after.config.0[59], 0x30, "velocidade preservada");
        assert!(
            changed(&before.palette.0, &after.palette.0)
                .iter()
                .all(|i| (21..24).contains(i))
        );
    }

    #[test]
    fn cor_existente_nao_altera_a_paleta() {
        let (mut keyboard, writes) = factory(&[]);
        keyboard.set_color(GREEN).unwrap();
        assert_eq!(lighting(&mut keyboard).color, Some(GREEN));
        assert_eq!(commands(&writes), [0x04]);
    }

    #[test]
    fn estado_igual_nao_grava() {
        let (mut keyboard, writes) = factory(&[]);
        keyboard.set_color(Rgb::new(0xff, 0xff, 0)).unwrap();
        keyboard.set_brightness(9).unwrap();
        keyboard.turn_on().unwrap();
        keyboard.restore_custom_slot(RED).unwrap();
        assert!(writes.borrow().is_empty());
    }

    #[test]
    fn cor_livre_liga_os_leds_antes_da_paleta() {
        for (fields, expected) in [
            (&[(10, 0)][..], &[0x04, 0x0a, 0x04][..]),
            (&[(9, 1), (10, 21)], &[0x04, 0x0a, 0x04]),
            (&[(10, 9)], &[0x04, 0x0a, 0x04]),
            // Com um efeito validado aceso, a paleta já pode ser gravada.
            (&[(10, 6)], &[0x0a, 0x04]),
        ] {
            let (mut keyboard, writes) = factory(fields);
            keyboard.set_color(BLUE).unwrap();
            let state = lighting(&mut keyboard);
            assert_eq!((state.mode, state.color), (Mode::Fixed, Some(BLUE)));
            assert_eq!(commands(&writes), expected, "{fields:?}");
        }
    }

    #[test]
    fn desligar_e_ligar_mantem_cor_e_brilho() {
        let (mut keyboard, _) = factory(&[]);
        keyboard.set_color(BLUE).unwrap();
        keyboard.set_brightness(4).unwrap();
        let before = lighting(&mut keyboard);

        keyboard.turn_off().unwrap();
        assert_eq!(lighting(&mut keyboard).mode, Mode::Off);
        keyboard.set_brightness(5).unwrap();
        assert_eq!(lighting(&mut keyboard).mode, Mode::Off, "brilho não liga");
        keyboard.set_brightness(4).unwrap();
        keyboard.turn_on().unwrap();
        assert_eq!(lighting(&mut keyboard), before);
    }

    #[test]
    fn devolve_a_cor_original_mantendo_o_modo() {
        for fields in [&[][..], &[(10, 0)], &[(10, 6)], &[(9, 1), (10, 21)]] {
            let (mut keyboard, _) = factory(fields);
            let before = keyboard.snapshot().unwrap();
            let original = before.palette.custom_slot();
            assert_eq!(original, RED);

            keyboard.restore_custom_slot(BLUE).unwrap();
            assert_eq!(keyboard.palette().unwrap().custom_slot(), BLUE);
            keyboard.restore_custom_slot(original).unwrap();
            assert_eq!(keyboard.snapshot().unwrap(), before, "{fields:?}");
        }
    }

    #[test]
    fn brilho_invalido_nao_grava() {
        let (mut keyboard, writes) = factory(&[]);
        assert_eq!(
            keyboard.set_brightness(10),
            Err(Error::InvalidBrightness(10))
        );
        assert!(writes.borrow().is_empty());
    }

    #[test]
    fn ajustes_juntos_gravam_uma_vez_cada_bloco() {
        let (mut keyboard, writes) = factory(&[]);
        let change = Change {
            power: Some(true),
            color: Some(BLUE),
            brightness: Some(4),
            ..Change::default()
        };
        keyboard.change(&change).unwrap();
        assert_eq!(commands(&writes), [0x0a, 0x04]);
        let state = lighting(&mut keyboard);
        assert_eq!((state.mode, state.color), (Mode::Fixed, Some(BLUE)));
        assert_eq!((state.brightness, state.custom_slot), (4, BLUE));

        // Repetir os mesmos ajustes, ou não pedir nenhum, não grava.
        keyboard.change(&change).unwrap();
        keyboard.change(&Change::default()).unwrap();
        assert_eq!(commands(&writes), [0x0a, 0x04]);
    }

    #[test]
    fn desligar_junto_com_a_cor_guarda_a_cor() {
        let (mut keyboard, _) = factory(&[]);
        keyboard
            .change(&Change {
                power: Some(false),
                color: Some(BLUE),
                ..Change::default()
            })
            .unwrap();
        let state = lighting(&mut keyboard);
        assert_eq!((state.mode, state.color), (Mode::Off, Some(BLUE)));
    }

    fn effect(number: u8) -> Effect {
        Effect::new(number).unwrap()
    }

    fn on_effect(number: u8) -> Change {
        Change {
            style: Some(Style::Effect(effect(number))),
            ..Change::default()
        }
    }

    #[test]
    fn seleciona_o_efeito_com_seus_ajustes() {
        let (mut keyboard, writes) = factory(&[(68, 9), (69, 0x32)]);
        let before = keyboard.snapshot().unwrap();
        keyboard.change(&on_effect(6)).unwrap();
        let mut expected = before.clone();
        expected.config.0[10] = 6;
        assert_eq!(keyboard.snapshot().unwrap(), expected, "mantém os ajustes");

        let change = Change {
            color: Some(GREEN),
            brightness: Some(3),
            speed: Some(4),
            ..on_effect(6)
        };
        keyboard.change(&change).unwrap();
        keyboard.change(&change).unwrap();
        assert_eq!(commands(&writes), [0x04, 0x04]);
        let state = lighting(&mut keyboard);
        assert_eq!(state.mode, Mode::Effect(effect(6)));
        let expected = Settings {
            color: Some(GREEN),
            brightness: 3,
            speed: 4,
        };
        assert_eq!(state.settings(Style::Effect(effect(6))), expected);
        assert_eq!(
            (state.color, state.brightness),
            (Some(Rgb::new(0xff, 0xff, 0)), 9)
        );

        keyboard
            .change(&Change {
                multicolor: true,
                ..Change::default()
            })
            .unwrap();
        assert_eq!(keyboard.config().unwrap().color_index(6), Some(7));
    }

    #[test]
    fn cor_livre_no_efeito_usa_a_primeira_posicao_dele() {
        for (fields, expected) in [
            (&[(10, 6), (69, 0x32)][..], &[0x0a, 0x04][..]),
            (&[(10, 6), (69, 0x30)], &[0x0a]),
            (&[(10, 1), (69, 0x32)], &[0x0a, 0x04]),
            (&[(10, 0), (69, 0x32)], &[0x04, 0x0a, 0x04]),
        ] {
            let (mut keyboard, writes) = factory(fields);
            let before = keyboard.palette().unwrap();
            keyboard
                .change(&Change {
                    color: Some(BLUE),
                    ..on_effect(6)
                })
                .unwrap();
            assert_eq!(commands(&writes), expected, "{fields:?}");
            let after = keyboard.snapshot().unwrap();
            assert_eq!(after.lighting().mode, Mode::Effect(effect(6)));
            assert_eq!(
                after.lighting().settings(Style::Effect(effect(6))).color,
                Some(BLUE)
            );
            let changed: Vec<usize> = (0..512)
                .filter(|&i| before.0[i] != after.palette.0[i])
                .collect();
            assert_eq!(changed, [126, 127, 128]);
        }
    }

    #[test]
    fn padrao_proprio_nunca_muda_de_cor() {
        for number in [3, 15, 16, 17] {
            let (mut keyboard, writes) = factory(&[(10, number)]);
            for change in [
                Change {
                    color: Some(BLUE),
                    ..on_effect(number)
                },
                Change {
                    color: Some(GREEN),
                    ..Change::default()
                },
                Change {
                    multicolor: true,
                    ..on_effect(number)
                },
            ] {
                let result = keyboard.change(&change);
                assert!(matches!(result, Err(Error::InvalidEffectColor { .. })));
            }
            assert!(writes.borrow().is_empty());
            let change = Change {
                brightness: Some(3),
                speed: Some(1),
                ..on_effect(number)
            };
            keyboard.change(&change).unwrap();
            assert_eq!(commands(&writes), [0x04]);
        }
    }

    #[test]
    fn efeito_nao_validado_e_cor_fixa_multicolorida_sao_recusados() {
        let (mut keyboard, writes) = factory(&[]);
        for number in [9, 14, 18] {
            assert!(keyboard.change(&on_effect(number)).is_err());
        }
        let multicolor = Change {
            multicolor: true,
            ..Change::default()
        };
        assert!(keyboard.change(&multicolor).is_err());
        assert!(writes.borrow().is_empty());
    }

    #[test]
    fn desligar_com_ajustes_de_efeito_so_desliga() {
        for active in [1, 6] {
            let (mut keyboard, _) = factory(&[(10, active)]);
            let mut expected = keyboard.snapshot().unwrap();
            expected.config.0[10] = 0;
            keyboard
                .change(&Change {
                    power: Some(false),
                    color: Some(BLUE),
                    speed: Some(1),
                    ..on_effect(6)
                })
                .unwrap();
            assert_eq!(keyboard.snapshot().unwrap(), expected);
        }
    }

    #[test]
    fn ajustes_de_um_efeito_nao_passam_para_outro() {
        let swirl = Change {
            color: Some(BLUE),
            speed: Some(1),
            ..on_effect(6)
        };
        let brighter = Change {
            brightness: Some(9),
            ..on_effect(6)
        };
        let both = Change {
            brightness: Some(9),
            ..swirl
        };
        assert_eq!(swirl.then(brighter), both);
        assert_eq!(swirl.then(on_effect(3)), on_effect(3));
        let multicolor = Change {
            multicolor: true,
            ..on_effect(6)
        };
        assert_eq!(swirl.then(multicolor).color, None);
        assert!(!multicolor.then(swirl).multicolor);
        let off = Change {
            power: Some(false),
            ..Change::default()
        };
        assert_eq!(swirl.then(off).style, swirl.style);
    }

    #[test]
    fn ajuste_invalido_nao_grava_nem_os_validos() {
        let (mut keyboard, writes) = factory(&[]);
        let result = keyboard.change(&Change {
            color: Some(BLUE),
            brightness: Some(10),
            ..Change::default()
        });
        assert_eq!(result, Err(Error::InvalidBrightness(10)));
        assert!(writes.borrow().is_empty());
    }

    #[test]
    fn revisao_nao_testada_comeca_so_com_o_basico() {
        let (transport, sent) = simulate(vec![signature(0xcd)]);
        let mut keyboard = Keyboard::identify(transport, Revision::default()).unwrap();
        assert!(!keyboard.effects_allowed());
        let frame = DirectFrame::solid(BLUE);
        assert!(matches!(
            keyboard.send_frame(&frame),
            Err(Error::UntestedRevision(_))
        ));
        assert!(!keyboard.direct_mode_active());
        assert_eq!(commands(&sent), [0x82]);
    }

    #[test]
    fn estados_vem_da_mesma_leitura_e_so_em_revisao_testada() {
        let replies = || vec![config(9), config(9), palette(), palette()];
        let (transport, sent) = simulate([vec![signature(0xcd)], replies(), replies()].concat());
        let mut keyboard = identify(transport).unwrap();
        keyboard.revision.known = true;
        let (lighting, states) = keyboard.lighting_and_states().unwrap();
        assert_eq!(lighting.mode, Mode::Fixed);
        assert_eq!(states.win_locked, Some(false));
        assert_eq!(commands(&sent), [0x82, 0x84, 0x84, 0x8a, 0x8a]);

        keyboard.revision.known = false;
        let (_, states) = keyboard.lighting_and_states().unwrap();
        assert_eq!(states, States::default());
    }

    #[test]
    fn revisao_nao_testada_libera_cor_fixa_brilho_e_liga_desliga() {
        let (mut keyboard, _) = untested(factory(&[]));
        keyboard.set_color(BLUE).unwrap();
        keyboard.set_brightness(3).unwrap();
        let state = keyboard.lighting().unwrap();
        assert_eq!((state.mode, state.color), (Mode::Fixed, Some(BLUE)));
        assert_eq!(state.brightness, 3);
        keyboard.turn_off().unwrap();
        assert_eq!(keyboard.lighting().unwrap().mode, Mode::Off);
        keyboard.turn_on().unwrap();
        assert_eq!(keyboard.lighting().unwrap().mode, Mode::Fixed);
    }

    #[test]
    fn revisao_nao_testada_recusa_efeitos_sem_gravar() {
        let (mut keyboard, writes) = untested(factory(&[]));
        let speed = Change {
            speed: Some(1),
            ..on_effect(6)
        };
        for change in [on_effect(6), speed] {
            assert!(matches!(
                keyboard.change(&change),
                Err(Error::UntestedRevision(_))
            ));
        }
        // A trava vale também para quem grava o bloco diretamente.
        let base = keyboard.config().unwrap();
        let effect = Effect::new(6).unwrap();
        assert!(matches!(
            keyboard.write_config(&base.with_native_effect(effect)),
            Err(Error::ProtectedByte { offset: 10, .. })
        ));
        let palette = keyboard.palette().unwrap();
        let recolored = palette.with_first_effect_color(effect, BLUE).unwrap();
        assert!(matches!(
            keyboard.write_palette(&recolored),
            Err(Error::ProtectedByte { .. })
        ));
        assert!(writes.borrow().is_empty());
    }

    #[test]
    fn efeito_ja_ativo_em_revisao_nao_testada_nao_causa_erro() {
        let active = || untested(factory(&[(10, 6)]));
        let (mut keyboard, writes) = active();
        assert_eq!(keyboard.lighting().unwrap().mode, Mode::Other);
        assert!(writes.borrow().is_empty());

        // O brilho vale para a cor fixa e não troca o efeito nem os ajustes dele.
        let mut expected = keyboard.snapshot().unwrap();
        expected.config.0[58] = 2;
        keyboard
            .change(&Change {
                brightness: Some(2),
                ..Change::default()
            })
            .unwrap();
        assert_eq!(keyboard.snapshot().unwrap(), expected);

        // Uma cor livre passa pela cor fixa e, ao ser devolvida, o efeito volta.
        keyboard.restore_custom_slot(BLUE).unwrap();
        assert_eq!(keyboard.config().unwrap(), expected.config);

        let (mut keyboard, _) = active();
        keyboard.set_color(BLUE).unwrap();
        assert_eq!(keyboard.lighting().unwrap().mode, Mode::Fixed);

        let (mut keyboard, _) = active();
        keyboard
            .change(&Change {
                power: Some(false),
                ..on_effect(6)
            })
            .unwrap();
        assert_eq!(keyboard.lighting().unwrap().mode, Mode::Off);
    }
}
