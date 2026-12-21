#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Instala o pacote da pasta /packages, confere e remove. Feito para contêineres
# descartáveis: altera o sistema em que roda.
set -eu

id=br.dev.vinicgobbi.gf75
rule=/usr/lib/udev/rules.d/70-gf75.rules
if command -v apt-get >/dev/null; then
	export DEBIAN_FRONTEND=noninteractive
	apt-get update -qq
	apt-get install -qq -y --no-install-recommends /packages/*.deb >/dev/null
	remove='apt-get purge -qq -y gf75'
else
	dnf install -q -y --setopt=install_weak_deps=False /packages/*.rpm
	remove='dnf remove -q -y gf75'
fi

echo '- bibliotecas'
if ldd /usr/bin/gf75 | grep 'not found'; then exit 1; fi
echo '- execução'
gf75 --help | grep -q -- --background
echo '- arquivos'
for file in "$rule" "/usr/share/applications/$id.desktop" "/usr/share/metainfo/$id.metainfo.xml"; do
	test -f "$file"
done
echo '- esquema de preferências compilado'
grep -q "$id" /usr/share/glib-2.0/schemas/gschemas.compiled

$remove >/dev/null
echo '- remoção'
test ! -e /usr/bin/gf75
test ! -e "$rule"
echo "ok: $(. /etc/os-release && echo "$PRETTY_NAME")"
