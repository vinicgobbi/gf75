// SPDX-License-Identifier: GPL-3.0-or-later

//! Dados que identificam o teclado no cabo USB, lidos só do sysfs: nenhum
//! dispositivo é aberto e nada é enviado.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::Error;
use crate::detect::{HIDRAW_CLASS, parse_id, property};
use crate::model::{Mismatch, Model, Revision};

/// Um teclado com o `258a:010c`, que outros modelos também usam.
///
/// Um dado que o sistema não informou fica como `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbIdentity {
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    /// `bcdDevice`, como `1100`. Não há confirmação de que seja a versão de firmware.
    pub revision: Option<String>,
    /// Em ordem de número.
    pub interfaces: Vec<HidInterface>,
}

/// Uma interface HID do teclado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidInterface {
    /// Nome do nó, como `hidraw1`.
    pub node: String,
    pub number: u8,
    /// Descritor HID completo.
    pub descriptor: Vec<u8>,
}

impl UsbIdentity {
    /// Todos os teclados com o `258a:010c` conectados pelo cabo.
    pub fn collect() -> Result<Vec<Self>, Error> {
        collect(Path::new(HIDRAW_CLASS))
    }

    /// Confere os dados com a assinatura do F75. Mesmo que correspondam, o modelo só
    /// é confirmado ao abrir o [`Keyboard`](crate::Keyboard).
    pub fn check(&self) -> Result<Revision, Mismatch> {
        Model::f75().check(self)
    }

    fn read(usb: &Path, mut interfaces: Vec<HidInterface>) -> Self {
        interfaces.sort_unstable_by_key(|interface| interface.number);
        Self {
            manufacturer: attribute(usb, "manufacturer"),
            product: attribute(usb, "product"),
            revision: attribute(usb, "bcdDevice"),
            interfaces,
        }
    }
}

fn collect(root: &Path) -> Result<Vec<UsbIdentity>, Error> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(Error::Hid(error.to_string())),
    };
    let mut keyboards: BTreeMap<PathBuf, Vec<HidInterface>> = BTreeMap::new();
    // Um nó pode sumir durante a leitura; nesse caso, é ignorado.
    for (usb, interface) in entries
        .flatten()
        .filter_map(|entry| read_interface(&entry.path()))
    {
        keyboards.entry(usb).or_default().push(interface);
    }
    Ok(keyboards
        .into_iter()
        .map(|(usb, interfaces)| UsbIdentity::read(&usb, interfaces))
        .collect())
}

/// Diretório do teclado no sysfs e a interface a que o nó pertence. O dispositivo
/// HID fica dentro da interface USB, que fica dentro do teclado.
fn read_interface(node: &Path) -> Option<(PathBuf, HidInterface)> {
    let device = node.join("device").canonicalize().ok()?;
    let uevent = fs::read_to_string(device.join("uevent")).ok()?;
    (parse_id(property(&uevent, "HID_ID")?)? == Model::f75().id()).then_some(())?;
    let interface = device.parent()?;
    let number = attribute(interface, "bInterfaceNumber")?;
    Some((
        interface.parent()?.to_owned(),
        HidInterface {
            node: node.file_name()?.to_str()?.to_owned(),
            number: u8::from_str_radix(&number, 16).ok()?,
            descriptor: fs::read(device.join("report_descriptor")).ok()?,
        },
    ))
}

fn attribute(dir: &Path, name: &str) -> Option<String> {
    let text = fs::read_to_string(dir.join(name)).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
impl UsbIdentity {
    /// Dados do teclado de referência, com a iluminação no nó indicado.
    pub(crate) fn sample(node: &str) -> Self {
        let interface = |node: &str, number, descriptor: &[u8]| HidInterface {
            node: node.into(),
            number,
            descriptor: descriptor.to_vec(),
        };
        Self {
            manufacturer: Some("BY Tech".into()),
            product: Some("Gaming Keyboard".into()),
            revision: Some("1100".into()),
            interfaces: vec![
                interface("hidraw0", 0, include_bytes!("../testdata/f75-input0.bin")),
                interface(node, 1, include_bytes!("../testdata/f75-input1.bin")),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// Descritores do teclado de referência, copiados do sysfs.
    const KEYS: &[u8] = include_bytes!("../testdata/f75-input0.bin");
    const LIGHTS: &[u8] = include_bytes!("../testdata/f75-input1.bin");
    const F75: &str = "0003:0000258A:0000010C";

    /// Imita os diretórios do sysfs usados na coleta.
    struct FakeSys(PathBuf);

    impl FakeSys {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let root =
                std::env::temp_dir().join(format!("gf75-identity-{}-{id}", std::process::id()));
            fs::create_dir_all(root.join("class")).unwrap();
            Self(root)
        }

        fn interface(&self, node: &str, port: &str, id: &str, number: &str, descriptor: &[u8]) {
            let interface = self.usb(port).join(format!("{port}:1.{number}"));
            let device = interface.join(node);
            fs::create_dir_all(&device).unwrap();
            fs::write(interface.join("bInterfaceNumber"), format!("{number}\n")).unwrap();
            fs::write(device.join("uevent"), format!("HID_ID={id}\n")).unwrap();
            fs::write(device.join("report_descriptor"), descriptor).unwrap();
            let class = self.0.join("class").join(node);
            fs::create_dir(&class).unwrap();
            symlink(&device, class.join("device")).unwrap();
        }

        fn attributes(&self, port: &str, values: &[(&str, &str)]) {
            for (name, value) in values {
                fs::write(self.usb(port).join(name), format!("{value}\n")).unwrap();
            }
        }

        fn usb(&self, port: &str) -> PathBuf {
            self.0.join("devices").join(port)
        }

        fn collect(&self) -> Vec<UsbIdentity> {
            collect(&self.0.join("class")).unwrap()
        }
    }

    impl Drop for FakeSys {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reune_os_dados_do_teclado_de_referencia() {
        let sys = FakeSys::new();
        sys.interface("hidraw2", "1-1", F75, "01", LIGHTS);
        sys.interface("hidraw0", "1-1", F75, "00", KEYS);
        sys.interface("hidraw3", "1-2", "0003:0000046D:0000B034", "00", KEYS);
        sys.attributes(
            "1-1",
            &[
                ("manufacturer", "BY Tech"),
                ("product", "Gaming Keyboard"),
                ("bcdDevice", "1100"),
            ],
        );
        assert_eq!(sys.collect(), [UsbIdentity::sample("hidraw2")]);
    }

    #[test]
    fn separa_dois_teclados_e_aceita_dados_ausentes() {
        let sys = FakeSys::new();
        sys.interface("hidraw0", "1-1", F75, "01", LIGHTS);
        sys.interface("hidraw1", "1-2", F75, "01", LIGHTS);
        sys.attributes("1-2", &[("manufacturer", ""), ("bcdDevice", "1200")]);

        let found = sys.collect();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].revision, None);
        assert_eq!(found[1].manufacturer, None);
        assert_eq!(found[1].product, None);
        assert_eq!(found[1].revision.as_deref(), Some("1200"));
    }

    #[test]
    fn ignora_o_que_nao_e_o_teclado_no_cabo() {
        assert_eq!(collect(Path::new("/nao/existe")), Ok(vec![]));

        let sys = FakeSys::new();
        sys.interface("hidraw0", "1-1", "0003:00003554:0000FA09", "01", LIGHTS);
        sys.interface("hidraw1", "1-2", "0005:0000258A:0000010C", "01", LIGHTS);
        fs::create_dir(sys.0.join("class/hidraw9")).unwrap();
        assert_eq!(sys.collect(), []);
    }
}
