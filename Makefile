# SPDX-License-Identifier: GPL-3.0-or-later
#
# make                         compila
# sudo make install            instala em /usr/local
# sudo make uninstall          remove
#
# Empacotadores usam PREFIX=/usr e DESTDIR. No Flatpak, UDEVDIR= (vazio) deixa
# a regra udev de fora, porque ela só funciona no sistema.
#
# CHANNEL diz ao app quem cuida das atualizações. Pacotes mantidos por uma
# distribuição usam `make build CHANNEL=distro`, que desliga a verificação de
# versões novas. Os pacotes da página de releases usam CHANNEL=release.

PREFIX ?= /usr/local
UDEVDIR ?= /usr/lib/udev/rules.d
DESTDIR ?=
CHANNEL ?=

ID := br.dev.vinicgobbi.gf75
BIN := $(DESTDIR)$(PREFIX)/bin/gf75
SHARE := $(DESTDIR)$(PREFIX)/share
ICONS := $(SHARE)/icons/hicolor
FILES := \
	$(SHARE)/applications/$(ID).desktop \
	$(SHARE)/metainfo/$(ID).metainfo.xml \
	$(SHARE)/glib-2.0/schemas/$(ID).gschema.xml \
	$(ICONS)/scalable/apps/$(ID).svg \
	$(ICONS)/symbolic/apps/$(ID)-symbolic.svg
LANGUAGES := pt pt_BR
TRANSLATIONS := $(LANGUAGES:%=$(SHARE)/locale/%/LC_MESSAGES/gf75.mo)
# Traduções, atalho e metainfo prontos para instalar.
PREPARED := target/data
RULE := $(if $(UDEVDIR),$(DESTDIR)$(UDEVDIR)/70-gf75.rules)

.PHONY: build data install uninstall update-po check-data check-ui refresh

build: data
	GF75_CHANNEL='$(CHANNEL)' cargo build --release --locked -p gf75-gtk

data:
	sh po/compile.sh $(PREPARED)

install:
	install -Dm755 target/release/gf75 $(BIN)
	install -Dm644 $(PREPARED)/$(ID).desktop -t $(SHARE)/applications
	install -Dm644 $(PREPARED)/$(ID).metainfo.xml -t $(SHARE)/metainfo
	for language in $(LANGUAGES); do \
		install -Dm644 $(PREPARED)/locale/$$language/LC_MESSAGES/gf75.mo \
			-t $(SHARE)/locale/$$language/LC_MESSAGES || exit 1; \
	done
	install -Dm644 data/$(ID).gschema.xml -t $(SHARE)/glib-2.0/schemas
	install -Dm644 data/icons/$(ID).svg -t $(ICONS)/scalable/apps
	install -Dm644 data/icons/$(ID)-symbolic.svg -t $(ICONS)/symbolic/apps
ifneq ($(UDEVDIR),)
	install -Dm644 data/udev/70-gf75.rules -t $(DESTDIR)$(UDEVDIR)
endif
	@$(MAKE) --no-print-directory refresh

uninstall:
	rm -f $(BIN) $(FILES) $(TRANSLATIONS) $(RULE)
	@$(MAKE) --no-print-directory refresh

# Com DESTDIR, quem atualiza os índices é o gerenciador de pacotes.
refresh:
ifeq ($(DESTDIR),)
	glib-compile-schemas $(SHARE)/glib-2.0/schemas
	-gtk4-update-icon-cache -qtf $(ICONS)
	-update-desktop-database -q $(SHARE)/applications
ifneq ($(UDEVDIR),)
	-udevadm control --reload
endif
endif

# Leva os textos novos do código, dos templates e dos metadados para os .po.
update-po:
	python3 po/update.py

check-data: data
	python3 po/update.py --check
	desktop-file-validate $(PREPARED)/$(ID).desktop
	appstreamcli validate --no-net $(PREPARED)/$(ID).metainfo.xml
	glib-compile-schemas --strict --dry-run data

# Confere os widgets sem abrir janelas na sessão atual. O servidor gráfico só
# aceita conexões locais, na porta 8080 mais o número da tela.
UI_DISPLAY := :75

check-ui:
	cargo test -p gf75-gtk --locked --no-run
	@gtk4-broadwayd --address=127.0.0.1 $(UI_DISPLAY) & server=$$!; \
	trap 'kill $$server' EXIT; \
	sleep 1; \
	GDK_BACKEND=broadway BROADWAY_DISPLAY=$(UI_DISPLAY) GSK_RENDERER=cairo ADW_DISABLE_PORTAL=1 \
	cargo test -p gf75-gtk --locked verifica_a_interface -- --ignored
