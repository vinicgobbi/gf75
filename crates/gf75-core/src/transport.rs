// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{CString, OsStr};
use std::fs::OpenOptions;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::{fmt, io, thread, time::Duration};

use hidapi::{HidApi, HidDevice, MAX_REPORT_DESCRIPTOR_SIZE};

use crate::Error;
use crate::identity::UsbIdentity;
use crate::model::{Mismatch, Model, Revision};
use crate::protocol::Report;

/// Intervalo antes de cada mensagem. Sem ele, o teclado já devolveu resposta inválida.
const REQUEST_GAP: Duration = Duration::from_millis(100);
const REPLY_DELAY: Duration = Duration::from_millis(25);
/// O firmware reaplica a iluminação algum tempo depois da gravação.
const WRITE_DELAY: Duration = Duration::from_millis(400);

/// Troca de mensagens com o teclado, substituível por uma simulação nos testes.
pub(crate) trait Transport {
    /// Envia o pedido e grava a resposta em `reply`, devolvendo seu tamanho.
    fn exchange(&mut self, request: &Report, reply: &mut Report) -> Result<usize, Error>;

    /// Envia uma gravação e aguarda o firmware aplicá-la.
    fn write(&mut self, request: &Report) -> Result<(), Error>;

    /// Envia um quadro do modo direto, sem esperar resposta. O ritmo é controlado
    /// por quem chama.
    fn stream(&mut self, request: &Report) -> Result<(), Error>;
}

/// Nó hidraw do canal de iluminação, no cabo USB, de um teclado cujos dados do
/// sysfs correspondem à assinatura do F75.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceNode {
    path: CString,
    revision: Revision,
}

impl DeviceNode {
    /// Procura o teclado nos dados do sistema, sem abrir o dispositivo.
    pub fn locate() -> Result<Self, Error> {
        Self::select(&UsbIdentity::collect()?)
    }

    pub fn revision(&self) -> &Revision {
        &self.revision
    }

    /// Exige exatamente um teclado que corresponda à assinatura. Os que ainda não
    /// têm a interface de iluminação são ignorados.
    fn select(keyboards: &[UsbIdentity]) -> Result<Self, Error> {
        let mut found = Vec::new();
        let mut mismatch = None;
        for keyboard in keyboards {
            let Some(interface) = Model::f75().lighting(keyboard) else {
                continue;
            };
            match keyboard.check() {
                Ok(revision) => found.push((&interface.node, revision)),
                Err(reason) => mismatch = mismatch.or(Some(reason)),
            }
        }
        match found.len() {
            0 => Err(mismatch.map_or(Error::NotFound, Error::Unrecognized)),
            1 => {
                let (node, revision) = found.remove(0);
                let path = CString::new(format!("/dev/{node}"))
                    .map_err(|error| Error::Hid(error.to_string()))?;
                Ok(Self { path, revision })
            }
            count => Err(Error::Ambiguous(count)),
        }
    }
}

impl fmt::Display for DeviceNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.path.to_string_lossy())
    }
}

pub(crate) struct HidTransport(HidDevice);

impl HidTransport {
    pub(crate) fn open(node: &DeviceNode) -> Result<Self, Error> {
        let device = HidApi::new()?
            .open_path(&node.path)
            .map_err(|error| open_error(node, error.into(), DeviceNode::locate))?;
        let mut descriptor = [0; MAX_REPORT_DESCRIPTOR_SIZE];
        let len = device.get_report_descriptor(&mut descriptor)?;
        // O nó pode ter passado a outro dispositivo depois da conferência no sysfs.
        if !Model::f75().has_collection(&descriptor[..len]) {
            return Err(Error::Unrecognized(Mismatch::Descriptor));
        }
        Ok(Self(device))
    }
}

impl Transport for HidTransport {
    fn exchange(&mut self, request: &Report, reply: &mut Report) -> Result<usize, Error> {
        thread::sleep(REQUEST_GAP);
        self.0.send_feature_report(request)?;
        thread::sleep(REPLY_DELAY);
        reply.fill(0);
        reply[0] = request[0];
        Ok(self.0.get_feature_report(reply)?)
    }

    fn write(&mut self, request: &Report) -> Result<(), Error> {
        thread::sleep(REQUEST_GAP);
        self.0.send_feature_report(request)?;
        thread::sleep(WRITE_DELAY);
        Ok(())
    }

    fn stream(&mut self, request: &Report) -> Result<(), Error> {
        Ok(self.0.send_feature_report(request)?)
    }
}

/// A hidapi só informa a causa em texto; aqui ela é identificada pelo sistema.
///
/// Sem o nó, `locate` diz se o teclado foi desconectado durante a leitura ou se
/// continua conectado, com o acesso bloqueado.
fn open_error(
    node: &DeviceNode,
    original: Error,
    locate: impl FnOnce() -> Result<DeviceNode, Error>,
) -> Error {
    let path = Path::new(OsStr::from_bytes(node.path.as_bytes()));
    match OpenOptions::new().read(true).write(true).open(path) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            Error::PermissionDenied(node.to_string())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => match locate() {
            Ok(current) if current.path == node.path => Error::NodeMissing(node.to_string()),
            _ => Error::NotFound,
        },
        _ => original,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exige_exatamente_um_teclado() {
        let f75 = |node: &str| UsbIdentity::sample(node);
        let node = DeviceNode::select(&[f75("hidraw1")]).unwrap();
        assert_eq!(node.to_string(), "/dev/hidraw1");
        assert!(node.revision().known);
        assert_eq!(DeviceNode::select(&[]), Err(Error::NotFound));
        assert_eq!(
            DeviceNode::select(&[f75("hidraw1"), f75("hidraw5")]),
            Err(Error::Ambiguous(2))
        );
    }

    #[test]
    fn so_localiza_teclado_que_corresponde_a_assinatura() {
        let f75 = UsbIdentity::sample("hidraw1");
        let mut other = UsbIdentity::sample("hidraw5");
        other.product = Some("Outro".into());
        assert_eq!(
            DeviceNode::select(&[other.clone()]),
            Err(Error::Unrecognized(Mismatch::Product(Some("Outro".into()))))
        );
        let node = DeviceNode::select(&[other, f75.clone()]).unwrap();
        assert_eq!(node.to_string(), "/dev/hidraw1");

        // A interface de iluminação aparece por último ao conectar o cabo.
        let mut connecting = f75;
        connecting.interfaces.pop();
        assert_eq!(DeviceNode::select(&[connecting]), Err(Error::NotFound));
    }

    #[test]
    fn identifica_a_causa_da_falha_ao_abrir() {
        let original = || Error::Hid("falha".into());
        let node = |path: &str| DeviceNode {
            path: CString::new(path).unwrap(),
            revision: Revision::default(),
        };

        let unused = || panic!("só procura de novo se o nó não existe");
        assert_eq!(
            open_error(&node("/dev/null"), original(), unused),
            original()
        );

        // Desconectado, ou reconectado em outro nó, durante a leitura.
        for located in [Err(Error::NotFound), Ok(node("/dev/hidraw7"))] {
            assert_eq!(
                open_error(&node("/nao/existe"), original(), || located),
                Error::NotFound
            );
        }
        assert_eq!(
            open_error(&node("/nao/existe"), original(), || Ok(node("/nao/existe"))),
            Error::NodeMissing("/nao/existe".into())
        );

        // Só o root pode abrir este arquivo para escrita.
        let protected = "/etc/passwd";
        if OpenOptions::new().write(true).open(protected).is_err() {
            assert_eq!(
                open_error(&node(protected), original(), unused),
                Error::PermissionDenied(protected.into())
            );
        }
    }
}
