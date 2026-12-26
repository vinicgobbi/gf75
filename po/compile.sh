#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Aplica as traduções: gera em $1 as pastas de idioma, o atalho e o metainfo. Usado
# pelo Makefile e pelo build.rs. Precisa do msgfmt, do gettext.
set -eu

id=br.dev.vinicgobbi.gf75
mkdir -p "$1"
out=$(cd "$1" && pwd)
cd "$(dirname "$0")"
command -v msgfmt >/dev/null || { echo 'msgfmt não encontrado: instale o gettext' >&2; exit 1; }

rm -rf "$out/locale" "$out/po"
mkdir "$out/po"
cp ./*.po "$out/po"
# O português de Portugal usa a mesma tradução, até ter uma própria.
[ -e pt.po ] || cp pt_BR.po "$out/po/pt.po"
for file in "$out"/po/*.po; do
	language=$(basename "$file" .po)
	echo "$language" >>"$out/po/LINGUAS"
	mkdir -p "$out/locale/$language/LC_MESSAGES"
	msgfmt --check -o "$out/locale/$language/LC_MESSAGES/gf75.mo" "$file"
done

msgfmt --desktop --keyword= --keyword=GenericName --keyword=Comment --keyword=Keywords \
	--template="../data/$id.desktop" -d "$out/po" -o "$out/$id.desktop"
GETTEXTDATADIRS=$(pwd) msgfmt --xml \
	--template="../data/$id.metainfo.xml" -d "$out/po" -o "$out/$id.metainfo.xml"
