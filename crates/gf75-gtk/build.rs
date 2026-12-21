// SPDX-License-Identifier: GPL-3.0-or-later

//! Compila o esquema do GSettings, para o app rodar sem ser instalado.

use std::process::Command;

fn main() {
    let schemas = "../../data";
    println!("cargo::rerun-if-changed={schemas}/br.dev.vinicgobbi.gf75.gschema.xml");
    let target = std::env::var("OUT_DIR").expect("definido pelo Cargo");
    let status = Command::new("glib-compile-schemas")
        .args(["--strict", "--targetdir", &target, schemas])
        .status()
        .expect("glib-compile-schemas não encontrado; ele vem com o GLib");
    assert!(status.success(), "esquema do GSettings inválido");
}
