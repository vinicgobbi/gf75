// SPDX-License-Identifier: GPL-3.0-or-later

use crate::protocol::{Config, Palette, REPORT_LEN, ReadCommand, Signature, WriteCommand};
use crate::transport::{DeviceNode, HidTransport, Transport};
use crate::{Error, protocol::Report};

/// Tentativas de uma mesma leitura. Gravações nunca são repetidas.
const READ_ATTEMPTS: usize = 3;

/// F75 conectado pelo cabo, com o modelo já confirmado.
pub struct Keyboard {
    transport: Box<dyn Transport>,
    rejected_replies: Vec<Error>,
    read_attempts: usize,
}

/// Estado da iluminação em um dado momento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub config: Config,
    pub palette: Palette,
}

impl Keyboard {
    /// Abre o teclado e lê a assinatura. Falha se não for a do F75.
    pub fn open(node: &DeviceNode) -> Result<Self, Error> {
        Self::identify(Box::new(HidTransport::open(node)?))
    }

    fn identify(transport: Box<dyn Transport>) -> Result<Self, Error> {
        let mut keyboard = Self {
            transport,
            rejected_replies: Vec::new(),
            read_attempts: READ_ATTEMPTS,
        };
        let signature = Signature(keyboard.read(ReadCommand::Signature)?);
        if signature != Signature::F75 {
            return Err(Error::UnknownModel(signature));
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

    /// Desliga as releituras: a primeira resposta malformada vira erro.
    pub fn disable_read_retries(&mut self) {
        self.read_attempts = 1;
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

    /// Grava a configuração e confere o resultado.
    pub fn write_config(&mut self, next: &Config) -> Result<(), Error> {
        self.write(WriteCommand::Config, &next.0)
    }

    /// Grava a paleta e confere o resultado.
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
        let request = command.request(&current, next)?;
        self.transport.write(&request)?;
        if self.read_stable::<N>(command.read_back())? != *next {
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
    use crate::Rgb;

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
    fn le_o_estado_somente_com_comandos_de_leitura() {
        let (transport, sent) = simulate(vec![
            signature(0xcd),
            config(7),
            config(7),
            palette(),
            palette(),
        ]);
        let state = Keyboard::identify(transport).unwrap().snapshot().unwrap();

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
            Keyboard::identify(transport),
            Err(Error::UnknownModel(_))
        ));
        assert_eq!(commands(&sent), [0x82]);
    }

    #[test]
    fn para_diante_de_leituras_diferentes() {
        let (transport, sent) = simulate(vec![signature(0xcd), config(7), config(8)]);
        let result = Keyboard::identify(transport).unwrap().snapshot();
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
        let result = Keyboard::identify(transport).unwrap().snapshot();
        assert!(matches!(result, Err(Error::ShortReply { .. })));
        assert_eq!(commands(&sent), [0x82, 0x84, 0x84, 0x84]);

        let (transport, _) = simulate(vec![signature(0xcd)]);
        let result = Keyboard::identify(transport).unwrap().snapshot();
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
        let mut keyboard = Keyboard::identify(transport).unwrap();
        keyboard.snapshot().unwrap();

        assert_eq!(keyboard.rejected_replies().len(), 1);
        assert_eq!(commands(&sent), [0x82, 0x84, 0x84, 0x8a, 0x8a, 0x8a]);
    }

    #[test]
    fn sem_releituras_para_na_primeira_resposta_malformada() {
        let mut truncated = config(7);
        truncated.truncate(9);
        let (transport, sent) = simulate(vec![signature(0xcd), truncated, config(7)]);
        let mut keyboard = Keyboard::identify(transport).unwrap();
        keyboard.disable_read_retries();
        assert!(matches!(keyboard.snapshot(), Err(Error::ShortReply { .. })));
        assert_eq!(commands(&sent), [0x82, 0x84]);
    }

    /// Teclado simulado com memória, para testar gravações.
    struct Memory {
        config: Vec<u8>,
        palette: Vec<u8>,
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
            if !self.ignore_writes {
                target[8..8 + len].copy_from_slice(&request[8..8 + len]);
            }
            Ok(())
        }
    }

    fn with_memory(config: Vec<u8>, ignore_writes: bool) -> (Keyboard, Sent) {
        let writes = Sent::default();
        let memory = Memory {
            config,
            palette: palette(),
            ignore_writes,
            writes: writes.clone(),
        };
        (Keyboard::identify(Box::new(memory)).unwrap(), writes)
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
}
