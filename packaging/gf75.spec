# SPDX-License-Identifier: GPL-3.0-or-later
#
# Empacota os arquivos já instalados por packaging/build.sh.

# O binário já vem pronto, então não há o que extrair para depuração.
%global debug_package %{nil}
%global __strip /bin/true

Name:           gf75
Version:        %{app_version}
Release:        1
Summary:        Lighting control for the Aula F75 keyboard
Summary(pt_BR): Controle da iluminação do teclado Aula F75
License:        GPL-3.0-or-later
URL:            https://github.com/vinicgobbi/gf75
Recommends:     xdg-desktop-portal

%description
Controls the RGB lighting of the Epomaker x Aula F75 keyboard over the USB cable
and can keep it in sync with the accent color of the desktop.

%description -l pt_BR
Controla a iluminação RGB do teclado Epomaker x Aula F75 pelo cabo USB e pode
mantê-la igual à cor de destaque do sistema.

%install
cp -a %{app_root}/. %{buildroot}/
install -Dm644 %{app_license} %{buildroot}/usr/share/licenses/gf75/LICENSE
install -Dm644 %{app_third_party} %{buildroot}/usr/share/licenses/gf75/THIRD-PARTY-LICENSES

%post
udevadm control --reload >/dev/null 2>&1 || :

%postun
udevadm control --reload >/dev/null 2>&1 || :

%files
%license /usr/share/licenses/gf75/LICENSE
%license /usr/share/licenses/gf75/THIRD-PARTY-LICENSES
/usr/bin/gf75
/usr/lib/udev/rules.d/70-gf75.rules
/usr/share/applications/br.dev.vinicgobbi.gf75.desktop
/usr/share/glib-2.0/schemas/br.dev.vinicgobbi.gf75.gschema.xml
/usr/share/icons/hicolor/scalable/apps/br.dev.vinicgobbi.gf75.svg
/usr/share/icons/hicolor/symbolic/apps/br.dev.vinicgobbi.gf75-symbolic.svg
/usr/share/locale/pt/LC_MESSAGES/gf75.mo
/usr/share/locale/pt_BR/LC_MESSAGES/gf75.mo
/usr/share/metainfo/br.dev.vinicgobbi.gf75.metainfo.xml
