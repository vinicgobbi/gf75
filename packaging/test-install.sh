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
	# As imagens de contêiner deixam as traduções de fora.
	rm -f /etc/dpkg/dpkg.cfg.d/excludes
	apt-get update -qq
	apt-get install -qq -y --no-install-recommends /packages/*.deb locales >/dev/null
	localedef -i pt_PT -f UTF-8 pt_PT.UTF-8
	remove='apt-get purge -qq -y gf75'
else
	dnf install -q -y --setopt=install_weak_deps=False /packages/*.rpm glibc-langpack-pt
	remove='dnf remove -q -y gf75'
fi

echo '- bibliotecas'
if ldd /usr/bin/gf75 | grep 'not found'; then exit 1; fi
echo '- execução'
gf75 --help | grep -q -- --background
echo '- tradução, também em português de Portugal'
LC_ALL=pt_PT.UTF-8 gf75 --help | grep -q 'Inicia sem abrir a janela'
grep -q '^Comment\[pt\]=' "/usr/share/applications/$id.desktop"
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
test ! -e /usr/share/locale/pt_BR/LC_MESSAGES/gf75.mo
echo "ok: $(. /etc/os-release && echo "$PRETTY_NAME")"
