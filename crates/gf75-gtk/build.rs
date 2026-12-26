// SPDX-License-Identifier: GPL-3.0-or-later

//! Compila o esquema do GSettings, para o app rodar sem ser instalado, e os
//! recursos da interface, um arquivo por idioma.
//!
//! Os idiomas são separados aqui só até a interface usar o gettext (issue #85).

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;

const DATA: &str = "../../data";
const TRANSLATION: &str = "../../po/pt_BR.po";
const TEMPLATES: &str = "resources";
const METAINFO: &str = "br.dev.vinicgobbi.gf75.metainfo.xml";
const PREFIX: &str = "/br/dev/vinicgobbi/gf75";

fn main() {
    let target = std::env::var("OUT_DIR").expect("definido pelo Cargo");
    let target = Path::new(&target);
    println!("cargo::rerun-if-changed={DATA}/br.dev.vinicgobbi.gf75.gschema.xml");
    run(Command::new("glib-compile-schemas")
        .arg("--strict")
        .arg("--targetdir")
        .args([target, Path::new(DATA)]));

    println!("cargo::rerun-if-changed={DATA}/{METAINFO}");
    println!("cargo::rerun-if-changed={TRANSLATION}");
    println!("cargo::rerun-if-changed={TEMPLATES}");
    let translation = read_translation(&read(TRANSLATION));
    compile_resources(target, "en", None);
    compile_resources(target, "pt_BR", Some(&translation));
}

fn run(command: &mut Command) {
    let program = command.get_program().to_owned();
    let status = command
        .status()
        .unwrap_or_else(|_| panic!("{program:?} não encontrado; ele vem com o GLib"));
    assert!(status.success(), "{program:?} falhou");
}

fn read(file: impl AsRef<Path>) -> String {
    let file = file.as_ref();
    fs::read_to_string(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
}

/// Sem `translation`, os textos ficam em inglês, como nos templates.
fn compile_resources(target: &Path, language: &str, translation: Option<&HashMap<String, String>>) {
    let folder = target.join(language);
    fs::create_dir_all(&folder).expect("OUT_DIR aceita pastas");
    let write = |name: &str, text: &str| fs::write(folder.join(name), text).expect("OUT_DIR");

    let mut names: Vec<String> = fs::read_dir(TEMPLATES)
        .expect("pasta dos templates")
        .map(|entry| entry.expect("template").file_name())
        .map(|name| name.into_string().expect("nome em UTF-8"))
        .filter(|name| name.ends_with(".ui"))
        .collect();
    names.sort();
    for name in &names {
        let template = read(Path::new(TEMPLATES).join(name));
        let text = match translation {
            Some(translation) => translate(name, &template, translation),
            None => template,
        };
        write(name, &text);
    }
    let metainfo = read(Path::new(DATA).join(METAINFO));
    write("metainfo.xml", &localize(&metainfo, translation.is_some()));
    names.push("metainfo.xml".to_owned());

    let files: String = names
        .iter()
        .map(|name| format!("<file>{name}</file>"))
        .collect();
    let list =
        format!(r#"<gresources><gresource prefix="{PREFIX}">{files}</gresource></gresources>"#);
    write("gresource.xml", &list);
    run(Command::new("glib-compile-resources")
        .arg("--sourcedir")
        .arg(&folder)
        .arg("--target")
        .arg(target.join(format!("{language}.gresource")))
        .arg(folder.join("gresource.xml")));
}

/// Lê os pares de uma linha só, a única forma usada no arquivo.
fn read_translation(text: &str) -> HashMap<String, String> {
    let value = |line: &str, key: &str| {
        let value = line.strip_prefix(key)?.strip_prefix(" \"")?;
        value.strip_suffix('"').map(str::to_owned)
    };
    let mut source = String::new();
    let mut pairs = HashMap::new();
    for line in text.lines() {
        if let Some(text) = value(line, "msgid") {
            source = text;
        } else if let Some(text) = value(line, "msgstr")
            && !source.is_empty()
        {
            pairs.insert(source.clone(), text);
        }
    }
    pairs
}

/// Troca cada texto marcado com `translatable`. Falha se faltar a tradução.
fn translate(name: &str, template: &str, translation: &HashMap<String, String>) -> String {
    const MARK: &str = " translatable=\"yes\">";
    let mut parts = template.split(MARK);
    let mut result = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (source, rest) = part.split_once('<').expect("texto sem fechamento");
        let text = translation
            .get(source)
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| panic!("{name}: falta traduzir {source:?} em {TRANSLATION}"));
        result.push_str(&format!(">{text}<{rest}"));
    }
    result
}

/// Deixa um idioma só no metainfo. O sistema escolheria pelo idioma exato, e quem
/// usa o português de Portugal veria as notas em inglês. A linha traduzida vem logo
/// depois da original.
fn localize(metainfo: &str, portuguese: bool) -> String {
    const LANGUAGE: &str = " xml:lang=\"pt_BR\"";
    let mut lines: Vec<String> = Vec::new();
    for line in metainfo.lines() {
        if !line.contains(LANGUAGE) {
            lines.push(line.to_owned());
        } else if portuguese {
            let line = line.replacen(LANGUAGE, "", 1);
            let tag = |line: &str| line.trim().split(['>', ' ']).next().map(str::to_owned);
            let original = lines.pop().expect("tradução sem original");
            assert_eq!(tag(&original), tag(&line), "tradução longe da original");
            lines.push(line);
        }
    }
    lines.join("\n")
}
