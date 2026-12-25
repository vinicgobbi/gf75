#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Gera o .deb e o .rpm em target/packages, a partir de target/release/gf75.
# Os dois usam o mesmo binário, compilado no Ubuntu 24.04 para servir também a
# distribuições mais novas. Precisa de dpkg-dev, file, rpm
# e python3.
set -eu

cd "$(dirname "$0")/.."
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
# Nos pacotes, o til ordena uma versão de teste antes da final. Os nomes dos arquivos
# ficam com o hífen, porque o GitHub troca o til por ponto.
package_version=$(printf %s "$version" | tr - '~')
maintainer='Vinícius Gobbi <vinicgobbi@gmail.com>'
work=$(pwd)/target/packaging
out=$(pwd)/target/packages
rm -rf "$work" "$out"
mkdir -p "$work" "$out"

root=$work/root
make install DESTDIR="$root" PREFIX=/usr
strip "$root/usr/bin/gf75"
python3 packaging/third_party_licenses.py >"$work/THIRD-PARTY-LICENSES"

# --- .deb
deb=$work/deb
cp -r "$root" "$deb"
install -Dm644 LICENSE "$deb/usr/share/doc/gf75/copyright"
install -Dm644 "$work/THIRD-PARTY-LICENSES" -t "$deb/usr/share/doc/gf75"
mkdir "$deb/DEBIAN" "$work/debian"
# O dpkg-shlibdeps só funciona ao lado de um debian/control.
printf 'Source: gf75\n\nPackage: gf75\nArchitecture: amd64\n' >"$work/debian/control"
depends=$(cd "$work" && dpkg-shlibdeps -O deb/usr/bin/gf75 | sed -n 's/^shlibs:Depends=//p')
[ -n "$depends" ]
cat >"$deb/DEBIAN/control" <<EOF
Package: gf75
Version: $package_version
Architecture: amd64
Maintainer: $maintainer
Installed-Size: $(du -sk "$root" | cut -f1)
Depends: $depends
Recommends: xdg-desktop-portal
Section: utils
Priority: optional
Homepage: https://github.com/vinicgobbi/gf75
Description: Lighting control for the Aula F75 keyboard
 Controls the RGB lighting of the Epomaker x Aula F75 keyboard over the USB cable
 and can keep it in sync with the accent color of the desktop.
EOF
for script in postinst postrm; do
	cat >"$deb/DEBIAN/$script" <<'EOF'
#!/bin/sh
set -e
# Vale para a regra udev. Em contêineres não há udev em execução.
udevadm control --reload 2>/dev/null || true
EOF
	chmod 755 "$deb/DEBIAN/$script"
done
dpkg-deb --root-owner-group --build "$deb" "$out/gf75_${version}_amd64.deb"

# --- .rpm
rpmbuild -bb --target x86_64 \
	--define "_topdir $work/rpm" \
	--define "_rpmdir $out" \
	--define "_build_name_fmt %%{NAME}-$version-%%{RELEASE}.%%{ARCH}.rpm" \
	--define "app_version $package_version" \
	--define "app_root $root" \
	--define "app_license $(pwd)/LICENSE" \
	--define "app_third_party $work/THIRD-PARTY-LICENSES" \
	packaging/gf75.spec

cd "$out"
sha256sum -- *.deb *.rpm >SHA256SUMS
cat SHA256SUMS
