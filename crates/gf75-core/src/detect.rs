// SPDX-License-Identifier: GPL-3.0-or-later

//! Detecção do teclado pelos dados do sistema, sem abrir nenhum dispositivo.

use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;
use std::{fs, io, thread};

use crate::Error;

pub(crate) const HIDRAW_CLASS: &str = "/sys/class/hidraw";
const POLL_INTERVAL: Duration = Duration::from_secs(2);

const BUS_USB: u32 = 0x03;
const BUS_BLUETOOTH: u32 = 0x05;
pub(crate) const CABLE: Id = (BUS_USB, 0x258a, 0x010c);
const RECEIVER: Id = (BUS_USB, 0x3554, 0xfa09);
/// "AULA-F75 5.0 KB" e "AULA-F75 3.0 KB".
const BLUETOOTH: [Id; 2] = [
    (BUS_BLUETOOTH, 0x3554, 0xfa07),
    (BUS_BLUETOOTH, 0x3554, 0xfa08),
];
const LIGHTING_INTERFACE: &str = "/input1";

/// Barramento, fabricante e produto.
pub(crate) type Id = (u32, u32, u32);

/// Como o teclado está conectado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Disconnected,
    /// Cabo USB. Outros modelos usam o mesmo identificador; o modelo só é
    /// confirmado ao abrir o [`Keyboard`](crate::Keyboard).
    Cable,
    /// Receptor 2.4 GHz conectado. Não prova que o teclado está ligado.
    Receiver,
    Bluetooth,
}

impl Connection {
    pub fn detect() -> Result<Self, Error> {
        Ok(Self::from_nodes(&scan(Path::new(HIDRAW_CLASS))?))
    }

    /// Chama `on_change` com o estado atual e a cada conexão ou desconexão, em
    /// uma thread própria. Uma reconexão rápida também gera uma chamada.
    pub fn watch(on_change: impl FnMut(Self) + Send + 'static) -> Watcher {
        watch(Path::new(HIDRAW_CLASS), POLL_INTERVAL, on_change)
    }

    /// O cabo tem prioridade por ser o único modo com controle. O receptor fica
    /// por último porque pode estar conectado com o teclado em outro modo.
    fn from_nodes(nodes: &[Node]) -> Self {
        if nodes.iter().any(Node::is_lighting) {
            Self::Cable
        } else if nodes.iter().any(|node| BLUETOOTH.contains(&node.id)) {
            Self::Bluetooth
        } else if nodes.iter().any(|node| node.id == RECEIVER) {
            Self::Receiver
        } else {
            Self::Disconnected
        }
    }
}

/// Mantém a observação ativa. Descartar este valor a encerra.
#[must_use = "a observação termina quando este valor é descartado"]
pub struct Watcher(#[expect(dead_code, reason = "encerra a thread ao ser descartado")] Sender<()>);

fn watch(
    root: &Path,
    interval: Duration,
    mut on_change: impl FnMut(Connection) + Send + 'static,
) -> Watcher {
    let (sender, stopped) = mpsc::channel();
    let root = root.to_owned();
    thread::spawn(move || {
        let mut last = None;
        loop {
            // Uma falha passageira mantém o último estado conhecido.
            if let Ok(nodes) = scan(&root)
                && last.as_ref() != Some(&nodes)
            {
                on_change(Connection::from_nodes(&nodes));
                last = Some(nodes);
            }
            if stopped.recv_timeout(interval) != Err(RecvTimeoutError::Timeout) {
                return;
            }
        }
    });
    Watcher(sender)
}

/// Nós hidraw do canal de iluminação, como `/dev/hidraw1`.
pub(crate) fn lighting_nodes() -> Result<Vec<String>, Error> {
    let nodes = scan(Path::new(HIDRAW_CLASS))?;
    Ok(nodes
        .iter()
        .filter(|node| node.is_lighting())
        .map(|node| format!("/dev/{}", node.name))
        .collect())
}

/// Um dispositivo hidraw do F75.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Node {
    name: String,
    id: Id,
    phys: String,
    /// Muda a cada conexão, mesmo que o nome se repita.
    instance: String,
}

impl Node {
    fn is_lighting(&self) -> bool {
        self.id == CABLE && self.phys.ends_with(LIGHTING_INTERFACE)
    }
}

fn scan(root: &Path) -> Result<Vec<Node>, Error> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(Error::Hid(error.to_string())),
    };
    // Um nó pode sumir durante a leitura; nesse caso, é ignorado.
    let mut nodes: Vec<Node> = entries
        .flatten()
        .filter_map(|entry| {
            let device = entry.path().join("device");
            let uevent = fs::read_to_string(device.join("uevent")).ok()?;
            let id = parse_id(property(&uevent, "HID_ID")?)?;
            (id == CABLE || id == RECEIVER || BLUETOOTH.contains(&id)).then_some(())?;
            Some(Node {
                name: entry.file_name().into_string().ok()?,
                id,
                phys: property(&uevent, "HID_PHYS").unwrap_or_default().into(),
                instance: device
                    .canonicalize()
                    .ok()?
                    .file_name()?
                    .to_str()?
                    .to_owned(),
            })
        })
        .collect();
    nodes.sort_unstable();
    Ok(nodes)
}

pub(crate) fn property<'a>(uevent: &'a str, name: &str) -> Option<&'a str> {
    uevent
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
}

/// Converte, por exemplo, `0003:0000258A:0000010C`.
pub(crate) fn parse_id(text: &str) -> Option<Id> {
    let mut parts = text.split(':').map(|part| u32::from_str_radix(part, 16));
    let id = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    parts.next().is_none().then_some(id)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    const CABLE_KEYS: (&str, &str) = ("0003:0000258A:0000010C", "usb-1/input0");
    const CABLE_LIGHTS: (&str, &str) = ("0003:0000258A:0000010C", "usb-1/input1");
    const DONGLE: (&str, &str) = ("0003:00003554:0000FA09", "usb-2/input1");
    const WIRELESS: (&str, &str) = ("0005:00003554:0000FA07", "aa:bb:cc:dd:ee:ff");
    const WIRELESS_3_0: (&str, &str) = ("0005:00003554:0000FA08", "aa:bb:cc:dd:ee:ff");
    const MOUSE: (&str, &str) = ("0005:0000046D:0000B034", "aa:bb:cc:dd:ee:00");

    /// Imita `/sys/class/hidraw` em um diretório temporário.
    struct FakeSys(PathBuf);

    impl FakeSys {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!("gf75-{}-{id}", std::process::id()));
            fs::create_dir_all(root.join("class")).unwrap();
            Self(root)
        }

        fn with(devices: &[(&str, &str)]) -> Self {
            let sys = Self::new();
            for (index, &device) in devices.iter().enumerate() {
                sys.plug(&format!("hidraw{index}"), device, &format!("dev.{index}"));
            }
            sys
        }

        fn class(&self) -> PathBuf {
            self.0.join("class")
        }

        /// O nó só aparece depois de completo, como no sistema real.
        fn plug(&self, name: &str, (id, phys): (&str, &str), instance: &str) {
            let device = self.0.join("devices").join(instance);
            fs::create_dir_all(&device).unwrap();
            let uevent = format!("DRIVER=hid-generic\nHID_ID={id}\nHID_PHYS={phys}\n");
            fs::write(device.join("uevent"), uevent).unwrap();
            let node = self.0.join("nodes").join(instance);
            fs::create_dir_all(&node).unwrap();
            symlink(&device, node.join("device")).unwrap();
            symlink(&node, self.class().join(name)).unwrap();
        }

        fn unplug(&self, name: &str) {
            fs::remove_file(self.class().join(name)).unwrap();
        }

        fn detect(&self) -> Connection {
            Connection::from_nodes(&scan(&self.class()).unwrap())
        }
    }

    impl Drop for FakeSys {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn distingue_os_modos_de_conexao() {
        for (devices, expected) in [
            (&[][..], Connection::Disconnected),
            (&[MOUSE], Connection::Disconnected),
            (&[MOUSE, CABLE_KEYS, CABLE_LIGHTS], Connection::Cable),
            (&[DONGLE, MOUSE], Connection::Receiver),
            (&[WIRELESS], Connection::Bluetooth),
            (&[WIRELESS_3_0], Connection::Bluetooth),
        ] {
            assert_eq!(FakeSys::with(devices).detect(), expected, "{devices:?}");
        }
    }

    #[test]
    fn prioriza_cabo_e_depois_bluetooth() {
        let all = FakeSys::with(&[DONGLE, WIRELESS, CABLE_LIGHTS]);
        assert_eq!(all.detect(), Connection::Cable);
        assert_eq!(
            FakeSys::with(&[DONGLE, WIRELESS]).detect(),
            Connection::Bluetooth
        );
    }

    #[test]
    fn exige_a_interface_de_iluminacao_e_o_barramento_certo() {
        assert_eq!(
            FakeSys::with(&[CABLE_KEYS]).detect(),
            Connection::Disconnected
        );
        let wrong_bus = ("0005:0000258A:0000010C", "usb-1/input1");
        assert_eq!(
            FakeSys::with(&[wrong_bus]).detect(),
            Connection::Disconnected
        );
    }

    #[test]
    fn ignora_dados_ausentes_ou_invalidos() {
        assert_eq!(scan(Path::new("/nao/existe")), Ok(vec![]));
        assert_eq!(parse_id("0003:258A"), None);
        assert_eq!(parse_id("0003:258A:010C:1"), None);
        assert_eq!(parse_id("x:258A:010C"), None);
        assert_eq!(parse_id("0003:0000258A:0000010C"), Some(CABLE));

        let sys = FakeSys::with(&[("lixo", ""), CABLE_LIGHTS]);
        fs::create_dir(sys.class().join("hidraw9")).unwrap();
        assert_eq!(sys.detect(), Connection::Cable);
    }

    #[test]
    fn avisa_a_cada_mudanca_e_reconexao() {
        const WAIT: Duration = Duration::from_secs(5);
        let sys = FakeSys::new();
        let (sender, events) = mpsc::channel();
        let watcher = watch(&sys.class(), Duration::from_millis(5), move |connection| {
            let _ = sender.send(connection);
        });

        assert_eq!(events.recv_timeout(WAIT), Ok(Connection::Disconnected));
        sys.plug("hidraw0", CABLE_LIGHTS, "dev.1");
        assert_eq!(events.recv_timeout(WAIT), Ok(Connection::Cable));

        // Mesmo nome e mesmo modo, mas outra instância.
        let class = sys.class();
        sys.plug("hidraw7", CABLE_LIGHTS, "dev.2");
        assert_eq!(events.recv_timeout(WAIT), Ok(Connection::Cable));
        fs::rename(class.join("hidraw7"), class.join("hidraw0")).unwrap();
        assert_eq!(events.recv_timeout(WAIT), Ok(Connection::Cable));

        sys.unplug("hidraw0");
        assert_eq!(events.recv_timeout(WAIT), Ok(Connection::Disconnected));

        drop(watcher);
        assert_eq!(
            events.recv_timeout(WAIT),
            Err(RecvTimeoutError::Disconnected),
            "a thread deve terminar"
        );
    }
}
