// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{CString, OsStr};
use std::fs::OpenOptions;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::{fmt, io, thread, time::Duration};

use hidapi::{HidApi, HidDevice, MAX_REPORT_DESCRIPTOR_SIZE};

use crate::Error;
use crate::detect::lighting_nodes;
use crate::protocol::Report;

/// Intervalo antes de cada mensagem. Sem ele, o teclado já devolveu resposta inválida.
const REQUEST_GAP: Duration = Duration::from_millis(100);
const REPLY_DELAY: Duration = Duration::from_millis(25);
/// O firmware reaplica a iluminação algum tempo depois da gravação.
const WRITE_DELAY: Duration = Duration::from_millis(400);

/// Coleção do fabricante com o feature report `0x06` de 519 bytes.
const LIGHTING_COLLECTION: [u8; 39] = [
    0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x06, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08,
    0x95, 0x07, 0x09, 0x02, 0x81, 0x00, 0x15, 0x00, 0x26, 0xff, 0x00, 0x19, 0x01, 0x29, 0x02, 0x75,
    0x08, 0x96, 0x07, 0x02, 0xb1, 0x02, 0xc0,
];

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

/// Nó hidraw do canal de iluminação, no cabo USB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceNode(CString);

impl DeviceNode {
    /// Procura o teclado nos dados do sistema, sem abrir o dispositivo.
    pub fn locate() -> Result<Self, Error> {
        Self::single(lighting_nodes()?)
    }

    fn single(mut paths: Vec<String>) -> Result<Self, Error> {
        match paths.len() {
            0 => Err(Error::NotFound),
            1 => CString::new(paths.remove(0))
                .map(Self)
                .map_err(|error| Error::Hid(error.to_string())),
            count => Err(Error::Ambiguous(count)),
        }
    }
}

impl fmt::Display for DeviceNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.to_string_lossy())
    }
}

pub(crate) struct HidTransport(HidDevice);

impl HidTransport {
    pub(crate) fn open(node: &DeviceNode) -> Result<Self, Error> {
        let device = HidApi::new()?
            .open_path(&node.0)
            .map_err(|error| open_error(node, error.into()))?;
        let mut descriptor = [0; MAX_REPORT_DESCRIPTOR_SIZE];
        let len = device.get_report_descriptor(&mut descriptor)?;
        if !has_lighting_collection(&descriptor[..len]) {
            return Err(Error::UnexpectedDescriptor);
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
fn open_error(node: &DeviceNode, original: Error) -> Error {
    let path = Path::new(OsStr::from_bytes(node.0.as_bytes()));
    match OpenOptions::new().read(true).write(true).open(path) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            Error::PermissionDenied(node.to_string())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Error::NotFound,
        _ => original,
    }
}

fn has_lighting_collection(descriptor: &[u8]) -> bool {
    descriptor
        .windows(LIGHTING_COLLECTION.len())
        .any(|window| window == LIGHTING_COLLECTION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exige_exatamente_um_teclado() {
        let node = DeviceNode::single(vec!["/dev/hidraw1".into()]);
        assert_eq!(node.unwrap().to_string(), "/dev/hidraw1");
        assert_eq!(DeviceNode::single(vec![]), Err(Error::NotFound));
        assert_eq!(
            DeviceNode::single(vec!["/dev/hidraw1".into(), "/dev/hidraw5".into()]),
            Err(Error::Ambiguous(2))
        );
    }

    #[test]
    fn identifica_a_causa_da_falha_ao_abrir() {
        let original = || Error::Hid("falha".into());
        let node = |path: &str| DeviceNode(CString::new(path).unwrap());

        assert_eq!(
            open_error(&node("/nao/existe"), original()),
            Error::NotFound
        );
        assert_eq!(open_error(&node("/dev/null"), original()), original());

        // Só o root pode abrir este arquivo para escrita.
        let protected = "/etc/passwd";
        if OpenOptions::new().write(true).open(protected).is_err() {
            assert_eq!(
                open_error(&node(protected), original()),
                Error::PermissionDenied(protected.into())
            );
        }
    }

    #[test]
    fn exige_o_canal_de_iluminacao_no_descritor() {
        let mut descriptor = vec![0x05, 0x01];
        descriptor.extend(LIGHTING_COLLECTION);
        assert!(has_lighting_collection(&descriptor));

        descriptor[36] ^= 1;
        assert!(!has_lighting_collection(&descriptor));
        assert!(!has_lighting_collection(&[]));
    }
}
