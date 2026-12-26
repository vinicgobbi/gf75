// SPDX-License-Identifier: GPL-3.0-or-later

//! Templates da interface e metainfo, embutidos no programa pelo `build.rs`.

use std::sync::Once;

use gtk::{gio, glib};

pub const METAINFO: &str = "/br/dev/vinicgobbi/gf75/metainfo.xml";

/// Registra os recursos. Precisa vir antes de qualquer janela.
pub fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let bytes: &'static [u8] = include_bytes!(concat!(env!("OUT_DIR"), "/gf75.gresource"));
        let resource = gio::Resource::from_data(&glib::Bytes::from_static(bytes))
            .expect("recursos gerados pelo build.rs");
        gio::resources_register(&resource);
    });
}
