# SPDX-License-Identifier: GPL-3.0-or-later
"""Registra a versão nova no metainfo. Chamado pelo commitizen antes do commit."""

import datetime
import os
import pathlib

FILE = pathlib.Path("data/br.dev.vinicgobbi.gf75.metainfo.xml")
URL = "https://github.com/vinicgobbi/gf75/releases/tag/v"

version = os.environ["CZ_PRE_NEW_VERSION"]
today = datetime.datetime.now(datetime.timezone.utc).date().isoformat()
entry = (
    f'    <release version="{version}" date="{today}">\n'
    f'      <url type="details">{URL}{version}</url>\n'
    "    </release>\n"
)

text = FILE.read_text(encoding="utf-8")
marker = "  <releases>\n"
if text.count(marker) != 1:
    raise SystemExit(f"{FILE}: esperava uma única lista de versões")
FILE.write_text(text.replace(marker, marker + entry), encoding="utf-8")
