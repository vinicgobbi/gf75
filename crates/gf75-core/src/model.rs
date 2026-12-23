// SPDX-License-Identifier: GPL-3.0-or-later

//! Assinatura do F75, lida de `data/devices/f75.toml` e embutida no programa.

use std::fmt;
use std::sync::LazyLock;

use serde::Deserialize;

use crate::detect::{BUS_USB, Id};
use crate::identity::{HidInterface, UsbIdentity};
use crate::protocol::Signature;

/// Versão do formato que este código entende.
const FORMAT: u32 = 1;

static F75: LazyLock<Model> = LazyLock::new(|| {
    Model::parse(include_str!("../../../data/devices/f75.toml"))
        .expect("a assinatura embutida do F75 é válida")
});

/// O que o teclado conectado tem de diferente do F75.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mismatch {
    /// Nome do fabricante informado pelo USB, se houver.
    Manufacturer(Option<String>),
    /// Nome do produto informado pelo USB, se houver.
    Product(Option<String>),
    /// O descritor HID não tem o canal de iluminação esperado.
    Descriptor,
    /// Resposta de outro modelo ao pedido da assinatura.
    Reply(Signature),
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = |name: &Option<String>| name.clone().unwrap_or_else(|| "não informado".into());
        match self {
            Self::Manufacturer(found) => write!(f, "fabricante USB inesperado: {}", name(found)),
            Self::Product(found) => write!(f, "produto USB inesperado: {}", name(found)),
            Self::Descriptor => write!(f, "descritor HID inesperado"),
            Self::Reply(signature) => write!(f, "assinatura de modelo desconhecida: {signature}"),
        }
    }
}

/// Revisão de um teclado que corresponde à assinatura.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Revision {
    /// `bcdDevice`, como `1100`. Não há confirmação de que seja a versão de firmware.
    pub usb: Option<String>,
    /// O `bcdDevice` e os descritores são os de uma revisão testada.
    pub known: bool,
    pub features: Features,
}

/// Recursos testados em uma revisão. Cor fixa, brilho e liga/desliga não dependem
/// disso. O padrão é nenhum.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Features {
    /// Efeitos nativos.
    pub effects: bool,
    /// Modo direto, usado pela reação ao áudio.
    pub direct: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Model {
    format: u32,
    #[expect(dead_code, reason = "identifica o arquivo para quem o lê")]
    name: String,
    reply: Hex,
    usb: Usb,
    #[serde(rename = "revision")]
    revisions: Vec<KnownRevision>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Usb {
    vendor: u16,
    product: u16,
    manufacturer_name: String,
    product_name: String,
    interface: u8,
    collection: Hex,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KnownRevision {
    usb: String,
    features: Vec<Feature>,
    #[serde(rename = "interface")]
    interfaces: Vec<KnownInterface>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Feature {
    Effects,
    Direct,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KnownInterface {
    number: u8,
    descriptor: Hex,
}

impl Model {
    pub(crate) fn f75() -> &'static Self {
        &F75
    }

    fn parse(text: &str) -> Result<Self, String> {
        let model: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        if model.format != FORMAT {
            return Err(format!("formato {} não suportado", model.format));
        }
        // Uma coleção vazia estaria em qualquer descritor.
        if model.usb.collection.0.is_empty() {
            return Err("coleção de iluminação vazia".into());
        }
        if model.reply.0.len() != 6 {
            return Err("a resposta do modelo precisa ter 6 bytes".into());
        }
        Ok(model)
    }

    pub(crate) fn id(&self) -> Id {
        (BUS_USB, self.usb.vendor.into(), self.usb.product.into())
    }

    /// Número da interface de iluminação.
    pub(crate) fn interface(&self) -> u8 {
        self.usb.interface
    }

    /// Resposta esperada ao comando `0x82`.
    pub(crate) fn reply(&self) -> Signature {
        let mut bytes = [0; 6];
        bytes.copy_from_slice(&self.reply.0);
        Signature(bytes)
    }

    pub(crate) fn lighting<'a>(&self, keyboard: &'a UsbIdentity) -> Option<&'a HidInterface> {
        keyboard
            .interfaces
            .iter()
            .find(|interface| interface.number == self.usb.interface)
    }

    pub(crate) fn has_collection(&self, descriptor: &[u8]) -> bool {
        let collection = &self.usb.collection.0;
        descriptor
            .windows(collection.len())
            .any(|window| window == collection)
    }

    /// Confere os dados do sysfs. Um dado ausente conta como diferente.
    pub(crate) fn check(&self, keyboard: &UsbIdentity) -> Result<Revision, Mismatch> {
        if keyboard.manufacturer.as_ref() != Some(&self.usb.manufacturer_name) {
            return Err(Mismatch::Manufacturer(keyboard.manufacturer.clone()));
        }
        if keyboard.product.as_ref() != Some(&self.usb.product_name) {
            return Err(Mismatch::Product(keyboard.product.clone()));
        }
        if !self
            .lighting(keyboard)
            .is_some_and(|interface| self.has_collection(&interface.descriptor))
        {
            return Err(Mismatch::Descriptor);
        }
        let known = self
            .revisions
            .iter()
            .find(|revision| revision.matches(keyboard));
        Ok(Revision {
            usb: keyboard.revision.clone(),
            known: known.is_some(),
            features: known.map(KnownRevision::features).unwrap_or_default(),
        })
    }
}

impl KnownRevision {
    fn features(&self) -> Features {
        Features {
            effects: self.features.contains(&Feature::Effects),
            direct: self.features.contains(&Feature::Direct),
        }
    }

    fn matches(&self, keyboard: &UsbIdentity) -> bool {
        keyboard.revision.as_ref() == Some(&self.usb)
            && keyboard.interfaces.len() == self.interfaces.len()
            && self.interfaces.iter().all(|known| {
                keyboard.interfaces.iter().any(|interface| {
                    interface.number == known.number && interface.descriptor == known.descriptor.0
                })
            })
    }
}

/// Bytes escritos em hexadecimal, separados por espaços ou quebras de linha.
#[derive(Debug, Deserialize)]
#[serde(try_from = "String")]
struct Hex(Vec<u8>);

impl TryFrom<String> for Hex {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.split_whitespace()
            .map(|byte| match byte.len() {
                2 => u8::from_str_radix(byte, 16).map_err(|_| format!("byte inválido: {byte}")),
                _ => Err(format!("byte inválido: {byte}")),
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATA: &str = include_str!("../../../data/devices/f75.toml");

    fn sample() -> UsbIdentity {
        UsbIdentity::sample("hidraw1")
    }

    /// Repete os valores para que uma edição no arquivo não passe despercebida.
    #[test]
    fn a_assinatura_embutida_e_a_do_teclado_de_referencia() {
        let model = Model::f75();
        assert_eq!(model.id(), (0x03, 0x258a, 0x010c));
        assert_eq!(model.interface(), 1);
        assert_eq!(model.reply(), Signature([0x03, 0, 0, 0, 0, 0xcd]));
        assert_eq!(
            model.usb.collection.0,
            [
                0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x06, 0x15, 0x00, 0x26, 0xff, 0x00,
                0x75, 0x08, 0x95, 0x07, 0x09, 0x02, 0x81, 0x00, 0x15, 0x00, 0x26, 0xff, 0x00, 0x19,
                0x01, 0x29, 0x02, 0x75, 0x08, 0x96, 0x07, 0x02, 0xb1, 0x02, 0xc0,
            ]
        );
        assert_eq!(
            model.check(&sample()),
            Ok(Revision {
                usb: Some("1100".into()),
                known: true,
                features: Features {
                    effects: true,
                    direct: true
                }
            })
        );
    }

    #[test]
    fn recusa_nomes_diferentes_ou_ausentes() {
        for name in [None, Some("by tech".to_owned())] {
            let mut keyboard = sample();
            keyboard.manufacturer.clone_from(&name);
            assert_eq!(
                keyboard.check(),
                Err(Mismatch::Manufacturer(name.clone())),
                "{name:?}"
            );
            let mut keyboard = sample();
            keyboard.product.clone_from(&name);
            assert_eq!(keyboard.check(), Err(Mismatch::Product(name)));
        }
    }

    #[test]
    fn recusa_descritor_sem_o_canal_de_iluminacao() {
        let mut keyboard = sample();
        let descriptor = &mut keyboard.interfaces[1].descriptor;
        // Tamanho do feature report 0x06.
        let size = descriptor
            .windows(3)
            .position(|bytes| bytes == [0x96, 0x07, 0x02])
            .unwrap();
        descriptor[size + 1] = 0x08;
        assert_eq!(keyboard.check(), Err(Mismatch::Descriptor));

        // O canal certo na interface errada não serve.
        let mut keyboard = sample();
        keyboard.interfaces[0].number = 1;
        keyboard.interfaces[1].number = 0;
        assert_eq!(keyboard.check(), Err(Mismatch::Descriptor));

        keyboard.interfaces.clear();
        assert_eq!(keyboard.check(), Err(Mismatch::Descriptor));
    }

    #[test]
    fn revisao_desconhecida_nao_recusa_o_teclado() {
        let unknown = |keyboard: UsbIdentity| {
            let revision = keyboard.check().unwrap();
            assert_eq!(revision.usb, keyboard.revision);
            assert!(!revision.known, "{keyboard:?}");
            assert_eq!(revision.features, Features::default());
        };
        for usb in [None, Some("1200".to_owned())] {
            let mut keyboard = sample();
            keyboard.revision = usb;
            unknown(keyboard);
        }
        let mut keyboard = sample();
        keyboard.interfaces[0].descriptor.push(0);
        unknown(keyboard);
        let mut keyboard = sample();
        keyboard.interfaces.remove(0);
        unknown(keyboard);
    }

    #[test]
    fn revisao_so_libera_os_recursos_registrados() {
        let data = DATA.replace(r#"["effects", "direct"]"#, r#"["direct"]"#);
        let revision = Model::parse(&data).unwrap().check(&sample()).unwrap();
        assert!(revision.known);
        assert_eq!(
            revision.features,
            Features {
                effects: false,
                direct: true
            }
        );
    }

    #[test]
    fn recusa_arquivo_invalido() {
        let changed = |from: &str, to: &str| {
            assert!(DATA.contains(from), "{from}");
            Model::parse(&DATA.replacen(from, to, 1)).is_err()
        };
        assert!(changed("format = 1", "format = 2"));
        assert!(changed("00 cd\"", "00 xx\""));
        assert!(changed("00 cd\"", "cd\""));
        assert!(changed("00 cd\"", "00 cd 00\""));
        assert!(changed("interface = 1", "interfaces = 1"));
        assert!(changed("[\"effects\"", "[\"efeitos\""));

        let start = DATA.find("collection = ").unwrap();
        let end = start + DATA[start..].find("\n\n").unwrap();
        let empty = format!("{}collection = \"\"{}", &DATA[..start], &DATA[end..]);
        assert_eq!(
            Model::parse(&empty).unwrap_err(),
            "coleção de iluminação vazia"
        );
    }
}
