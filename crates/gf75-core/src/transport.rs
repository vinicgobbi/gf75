// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{CStr, CString};
use std::{fmt, thread, time::Duration};

use hidapi::{BusType, HidApi, HidDevice, MAX_REPORT_DESCRIPTOR_SIZE};

use crate::Error;
use crate::protocol::Report;

const VENDOR_ID: u16 = 0x258a;
const PRODUCT_ID: u16 = 0x010c;
const LIGHTING_INTERFACE: i32 = 1;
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
}

/// Nó hidraw do canal de iluminação, no cabo USB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceNode(CString);

impl DeviceNode {
    /// Procura o teclado nos dados do sistema, sem abrir o dispositivo.
    pub fn locate() -> Result<Self, Error> {
        let api = HidApi::new()?;
        let paths = api
            .device_list()
            .filter(|d| {
                matches!(d.bus_type(), BusType::Usb)
                    && d.vendor_id() == VENDOR_ID
                    && d.product_id() == PRODUCT_ID
                    && d.interface_number() == LIGHTING_INTERFACE
            })
            .map(|d| d.path());
        Self::single(paths)
    }

    /// O mesmo nó aparece uma vez para cada coleção do descritor.
    fn single<'a>(paths: impl Iterator<Item = &'a CStr>) -> Result<Self, Error> {
        let mut unique: Vec<&CStr> = paths.collect();
        unique.sort_unstable();
        unique.dedup();
        match unique[..] {
            [] => Err(Error::NotFound),
            [path] => Ok(Self(path.to_owned())),
            _ => Err(Error::Ambiguous(unique.len())),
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
        let device = HidApi::new()?.open_path(&node.0)?;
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
    fn agrupa_colecoes_do_mesmo_no() {
        let node = DeviceNode::single([c"/dev/hidraw1", c"/dev/hidraw1"].into_iter());
        assert_eq!(node.unwrap().to_string(), "/dev/hidraw1");
    }

    #[test]
    fn recusa_nenhum_ou_varios_teclados() {
        assert_eq!(DeviceNode::single([].into_iter()), Err(Error::NotFound));
        assert_eq!(
            DeviceNode::single([c"/dev/hidraw1", c"/dev/hidraw5"].into_iter()),
            Err(Error::Ambiguous(2))
        );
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
