// SPDX-License-Identifier: GPL-3.0-or-later

use crate::protocol::{Config, Palette, REPORT_LEN, ReadCommand, Signature};
use crate::transport::{DeviceNode, HidTransport, Transport};
use crate::{Error, protocol::Report};

/// F75 conectado pelo cabo, com o modelo já confirmado.
pub struct Keyboard {
    transport: Box<dyn Transport>,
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
        let mut keyboard = Self { transport };
        let signature = Signature(keyboard.read(ReadCommand::Signature)?);
        if signature != Signature::F75 {
            return Err(Error::UnknownModel(signature));
        }
        Ok(keyboard)
    }

    /// Lê configuração e paleta duas vezes e exige resultados iguais.
    pub fn snapshot(&mut self) -> Result<Snapshot, Error> {
        Ok(Snapshot {
            config: Config(self.read_stable(ReadCommand::Config)?),
            palette: Palette(self.read_stable(ReadCommand::Palette)?),
        })
    }

    fn read_stable<const N: usize>(&mut self, command: ReadCommand) -> Result<[u8; N], Error> {
        let first = self.read(command)?;
        if self.read(command)? != first {
            return Err(Error::UnstableRead(command));
        }
        Ok(first)
    }

    fn read<const N: usize>(&mut self, command: ReadCommand) -> Result<[u8; N], Error> {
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
        let (transport, sent) = simulate(vec![signature(0xcd), truncated]);
        let result = Keyboard::identify(transport).unwrap().snapshot();
        assert!(matches!(result, Err(Error::ShortReply { .. })));
        assert_eq!(commands(&sent), [0x82, 0x84]);

        let (transport, _) = simulate(vec![signature(0xcd)]);
        let result = Keyboard::identify(transport).unwrap().snapshot();
        assert_eq!(result, Err(Error::Hid("desconectado".into())));
    }
}
