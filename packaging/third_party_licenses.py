# SPDX-License-Identifier: GPL-3.0-or-later
"""Reúne as licenças das bibliotecas Rust embutidas no programa.

Falha se alguma tiver licença fora da lista conferida ou não trouxer o texto.
"""

import json
import pathlib
import re
import subprocess
import sys

# Compatíveis com a GPL-3.0-or-later.
ALLOWED = {"MIT", "Apache-2.0", "Unlicense", "Unicode-3.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib"}
ALLOWED_EXCEPTIONS = {"LLVM-exception"}
# Publicadas sem o texto. São usadas sob a Apache-2.0, uma das opções que oferecem,
# e vão junto do texto padrão dela.
APACHE_WITHOUT_TEXT = {"basic-udev"}
# Publicadas sem o texto, que fica no repositório delas. A cópia em packaging/licenses
# vale só para a versão conferida: outra versão volta a falhar até ser conferida.
#   cookie-factory 0.3.3: LICENSES/MIT.txt de github.com/rust-bakery/cookie-factory, d36b805
TEXT_FROM_UPSTREAM = {("cookie-factory", "0.3.3")}
UPSTREAM = pathlib.Path(__file__).parent / "licenses"
FILES = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense)", re.IGNORECASE)

metadata = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1",
         "--filter-platform", "x86_64-unknown-linux-gnu"]
    )
)
packages = {package["id"]: package for package in metadata["packages"]}
nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}

# Só o que entra no programa: sem dependências de compilação, teste ou macros.
pending = [id for id, package in packages.items() if package["name"] == "gf75-gtk"]
used = set()
while pending:
    id = pending.pop()
    if id in used or any("proc-macro" in target["kind"] for target in packages[id]["targets"]):
        continue
    used.add(id)
    pending += [
        dependency["pkg"]
        for dependency in nodes[id]["deps"]
        if any(kind["kind"] is None for kind in dependency["dep_kinds"])
    ]

problems = []
texts = {}
apache = []
for package in sorted((packages[id] for id in used if packages[id]["source"]), key=lambda p: p["name"]):
    name = f"{package['name']} {package['version']}"
    license = package["license"] or ""
    terms = set(re.split(r"\s+(?:OR|AND|WITH)\s+|[()/]", license)) - {""}
    if not terms or terms - ALLOWED - ALLOWED_EXCEPTIONS:
        problems.append(f"{name}: licença não conferida: {license or 'ausente'}")
    root = pathlib.Path(package["manifest_path"]).parent
    files = sorted(file for file in root.iterdir() if file.is_file() and FILES.match(file.name))
    if not files and (package["name"], package["version"]) in TEXT_FROM_UPSTREAM:
        files = [UPSTREAM / f"{package['name']}-{package['version']}.txt"]
    if not files and package["name"] in APACHE_WITHOUT_TEXT and "Apache-2.0" in terms:
        apache.append(f"{name} (usada sob Apache-2.0; autoria: {', '.join(package['authors'])})")
    elif not files:
        problems.append(f"{name}: sem o texto da licença ({license})")
    for file in files:
        text = file.read_text(encoding="utf-8", errors="replace").strip()
        texts.setdefault(text, []).append(f"{name} ({license})")

if apache:
    standard = next((text for text in texts if text.startswith("Apache License") and "END OF TERMS" in text), None)
    if standard is None:
        problems.append("texto padrão da Apache-2.0 não encontrado")
    else:
        texts[standard] += apache

if problems:
    sys.exit("\n".join(problems))

print("Bibliotecas Rust embutidas no GF75 e suas licenças.")
print("A biblioteca padrão do Rust também está incluída, sob MIT OR Apache-2.0.")
for text, names in texts.items():
    print("\n" + "=" * 80)
    print("\n".join(dict.fromkeys(names)))
    print("-" * 80 + "\n")
    print(text)
