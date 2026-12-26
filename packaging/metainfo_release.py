# SPDX-License-Identifier: GPL-3.0-or-later
"""Registra a versão nova no metainfo e a tradução dela no .po. Chamado pelo commitizen antes do commit."""

import datetime
import os
import pathlib
import re
import subprocess
import sys
import tomllib
from xml.sax.saxutils import escape

FILE = pathlib.Path("data/br.dev.vinicgobbi.gf75.metainfo.xml")
TRANSLATION = pathlib.Path("po/pt_BR.po")
HIGHLIGHTS = pathlib.Path("packaging/destaques.toml")
URL = "https://github.com/vinicgobbi/gf75/releases/tag/v"

version = os.environ["CZ_PRE_NEW_VERSION"]
testing = "-" in version
today = datetime.datetime.now(datetime.timezone.utc).date().isoformat()

source = HIGHLIGHTS.read_text(encoding="utf-8")
highlights = tomllib.loads(source)
english, portuguese = highlights["en"], highlights["pt_BR"]
if len(english) != len(portuguese):
    raise SystemExit(f"{HIGHLIGHTS}: os dois idiomas precisam ter os mesmos itens")
if not english and not testing:
    raise SystemExit(f"{HIGHLIGHTS}: escreva os destaques da versão {version}")

description = ""
if english:
    items = "".join(f"          <li>{escape(text)}</li>\n" for text in english)
    description = f"      <description>\n        <ul>\n{items}        </ul>\n      </description>\n"
kind = ' type="development"' if testing else ""
entry = (
    # No AppStream, o til ordena a versão de teste antes da final.
    f'    <release version="{version.replace("-", "~")}" date="{today}"{kind}>\n'
    f"{description}"
    f'      <url type="details">{URL}{version}</url>\n'
    "    </release>\n"
)

text = FILE.read_text(encoding="utf-8")
marker = "  <releases>\n"
if text.count(marker) != 1:
    raise SystemExit(f"{FILE}: esperava uma única lista de versões")
FILE.write_text(text.replace(marker, marker + entry), encoding="utf-8")


def quote(text):
    escaped = text.replace("\\", "\\\\").replace('"', '\\"')
    return f'"{escaped}"'


# Os destaques de uma versão de teste já estão lá quando a final os repete.
known = subprocess.run(
    ["msgcat", "--no-wrap", TRANSLATION], check=True, capture_output=True, text=True
).stdout
with TRANSLATION.open("a", encoding="utf-8") as file:
    for en, pt in dict(zip(english, portuguese)).items():
        if f"msgid {quote(en)}\n" not in known:
            file.write(f"\nmsgid {quote(en)}\nmsgstr {quote(pt)}\n")
subprocess.run([sys.executable, "po/update.py"], check=True)

# Os destaques das versões de teste continuam valendo para a final.
if not testing:
    comments = re.match(r"(?:#.*\n|\n)*", source).group()
    HIGHLIGHTS.write_text(f"{comments}en = []\npt_BR = []\n", encoding="utf-8")
