// SPDX-License-Identifier: GPL-3.0-or-later

//! Compila o esquema do GSettings e as traduções, para o app rodar sem ser
//! instalado, e os recursos da interface.

use std::fs;
use std::path::Path;
use std::process::Command;

const DATA: &str = "../../data";
const TRANSLATIONS: &str = "../../po";
const TEMPLATES: &str = "resources";
const ID: &str = "br.dev.vinicgobbi.gf75";
const PREFIX: &str = "/br/dev/vinicgobbi/gf75";

fn main() {
    let target = std::env::var("OUT_DIR").expect("definido pelo Cargo");
    let target = Path::new(&target);
    println!("cargo::rerun-if-changed={DATA}/{ID}.gschema.xml");
    run(Command::new("glib-compile-schemas")
        .arg("--strict")
        .arg("--targetdir")
        .args([target, Path::new(DATA)]));

    println!("cargo::rerun-if-changed={DATA}/{ID}.metainfo.xml");
    println!("cargo::rerun-if-changed={DATA}/{ID}.desktop");
    println!("cargo::rerun-if-changed={TRANSLATIONS}");
    println!("cargo::rerun-if-changed={TEMPLATES}");
    run(Command::new("sh")
        .arg(format!("{TRANSLATIONS}/compile.sh"))
        .arg(target));
    compile_resources(target);
}

fn run(command: &mut Command) {
    let program = command.get_program().to_owned();
    let status = command
        .status()
        .unwrap_or_else(|_| panic!("{program:?} não encontrado"));
    assert!(status.success(), "{program:?} falhou");
}

/// Os templates e o metainfo já traduzido, que a janela Sobre mostra.
fn compile_resources(target: &Path) {
    let mut names: Vec<String> = fs::read_dir(TEMPLATES)
        .expect("pasta dos templates")
        .map(|entry| entry.expect("template").file_name())
        .map(|name| name.into_string().expect("nome em UTF-8"))
        .filter(|name| name.ends_with(".ui"))
        .collect();
    names.sort();
    let files: String = names
        .iter()
        .map(|name| format!("<file>{name}</file>"))
        .collect();
    let list = format!(
        r#"<gresources><gresource prefix="{PREFIX}">{files}<file alias="metainfo.xml">{ID}.metainfo.xml</file></gresource></gresources>"#
    );
    let source = target.join("gresource.xml");
    fs::write(&source, list).expect("OUT_DIR aceita arquivos");
    run(Command::new("glib-compile-resources")
        .arg("--sourcedir")
        .arg(TEMPLATES)
        .arg("--sourcedir")
        .arg(target)
        .arg("--target")
        .arg(target.join("gf75.gresource"))
        .arg(source));
}
