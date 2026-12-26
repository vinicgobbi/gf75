#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Junta os textos do código, dos templates e dos metadados nos arquivos .po.

Com --check, não altera nada: falha se falta atualizar ou traduzir algum texto.

O xgettext só lê Rust a partir da versão 0.24, mais nova que a do Ubuntu 26.04. Por
isso, os textos do código são achados aqui: o primeiro argumento de `tr`, `tr_with` e
`mark`, sempre um texto literal. O resto fica com o xgettext.
"""

import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
ID = "br.dev.vinicgobbi.gf75"
CALL = re.compile(r"\b(tr|tr_with|mark)\(\s*(\"(?:[^\"\\]|\\.)*\"|[^\s\"])", re.S)
NOTE = re.compile(r"((?:[ \t]*//[^\n]*\n)*)[^\n]*\Z")
MARKER = "TRANSLATORS:"


def run(*command, **options):
    return subprocess.run(command, check=True, cwd=ROOT, **options)


def unquote(literal):
    """O texto de um literal do Rust, sem as quebras de linha com barra."""
    text = re.sub(r"\\\n\s*", "", literal[1:-1])
    escapes = {"n": "\n", "t": "\t", '"': '"', "\\": "\\"}
    return re.sub(r"\\(.)", lambda found: escapes[found[1]], text)


def quote(text):
    escaped = text.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")
    return f'"{escaped}"'


def extract_rust():
    entries = []
    for file in sorted(ROOT.glob("crates/gf75-gtk/src/**/*.rs")):
        # Os textos dos testes não aparecem para ninguém.
        source = file.read_text(encoding="utf-8").split("#[cfg(test)]\nmod tests")[0]
        source = source.split("#[cfg(test)]\npub mod tests")[0]
        if file.name == "tests.rs":
            continue
        for call in CALL.finditer(source):
            line_start = source.rfind("\n", 0, call.start()) + 1
            line = source[line_start : call.start()]
            if line.lstrip().startswith("//") or line.rstrip().endswith("fn"):
                continue
            # Repassa um texto que já foi marcado em outro lugar.
            if not call[2].startswith('"'):
                continue
            text = unquote(call[2])
            entry = ""
            above = NOTE.search(source[: call.start()])[1]
            if MARKER in above:
                note = " ".join(part.strip().lstrip("/ ") for part in above.splitlines())
                entry += f"#. {note[note.index(MARKER):]}\n"
            entry += f"#: {file.relative_to(ROOT)}\n"
            if call[1] == "tr_with":
                entry += "#, python-brace-format\n"
            entries.append(f'{entry}msgid {quote(text)}\nmsgstr ""\n')
    return "\n".join(entries)


def extract(folder):
    """Junta tudo em um modelo, com cada texto uma vez só."""
    header = (
        '# SPDX-License-Identifier: GPL-3.0-or-later\nmsgid ""\nmsgstr ""\n'
        '"Content-Type: text/plain; charset=UTF-8\\n"\n\n'
    )
    rust, templates, desktop, metainfo, model = (
        folder / name for name in ("rust.pot", "ui.pot", "desktop.pot", "metainfo.pot", "gf75.pot")
    )
    repeated = folder / "repetidos.pot"
    repeated.write_text(header + extract_rust(), encoding="utf-8")
    run("msguniq", "--use-first", "--add-location=file", "-o", rust, repeated)
    common = ["xgettext", "--from-code=UTF-8", "--add-location=file"]
    # As regras do sistema, quando instaladas, passariam na frente das nossas.
    rules = [*common, "--its=po/its/gf75.its"]
    files = sorted(ROOT.glob("crates/gf75-gtk/resources/*.ui"))
    names = [str(file.relative_to(ROOT)) for file in files]
    run(*rules, "-o", templates, *names)
    run(*rules, "-o", metainfo, f"data/{ID}.metainfo.xml")
    keys = ["-k", "-kGenericName", "-kComment", "-kKeywords"]
    run(*common, "-L", "Desktop", *keys, "-o", desktop, f"data/{ID}.desktop")
    run("msgcat", "--use-first", "--add-location=file", "-o", model, rust, templates, desktop, metainfo)
    return model


def main():
    check = sys.argv[1:] == ["--check"]
    failed = False
    with tempfile.TemporaryDirectory() as temporary:
        folder = pathlib.Path(temporary)
        model = extract(folder)
        for file in sorted((ROOT / "po").glob("*.po")):
            merged = folder / file.name
            run("msgmerge", "--quiet", "--no-fuzzy-matching", "--add-location=file", "-o", merged, file, model)
            clean = folder / f"limpo-{file.name}"
            run("msgattrib", "--no-obsolete", "-o", clean, merged)
            missing = run("msgattrib", "--untranslated", merged, capture_output=True, text=True).stdout
            if missing:
                print(f"{file.name}: falta traduzir\n{missing}", file=sys.stderr)
                failed = True
            if not check:
                file.write_bytes(clean.read_bytes())
            elif clean.read_bytes() != file.read_bytes():
                print(f"{file.name}: desatualizado; rode `make update-po`", file=sys.stderr)
                failed = True
    sys.exit(failed)


if __name__ == "__main__":
    main()
