# SPDX-License-Identifier: GPL-3.0-or-later
"""Mostra as notas de uma versão, tiradas do CHANGELOG.md. Falha se não houver nenhuma.

O `cz changelog` não serve aqui: na versão final, ele deixa de fora as mudanças que
saíram antes nas versões de teste.
"""

import pathlib
import sys

version = sys.argv[1]
sections = pathlib.Path("CHANGELOG.md").read_text(encoding="utf-8").split("\n## ")
for section in sections:
    section = section.removeprefix("## ")
    if section.split(" ", 1)[0].strip() == f"v{version}":
        if "\n- " not in section:
            sys.exit(f"a versão {version} não tem nenhuma mudança nas notas")
        print(f"## {section.strip()}")
        break
else:
    sys.exit(f"a versão {version} não está no CHANGELOG.md")
