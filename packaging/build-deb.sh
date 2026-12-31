#!/bin/sh
# Builds dist/fluesterpost_VERSION_amd64.deb. VERSION comes from core/Cargo.toml.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' core/Cargo.toml)
uuid=fluesterpost@gabweb.github.io
(cd core && cargo build --release --locked)

root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
chmod 755 "$root"
extension=$root/usr/share/gnome-shell/extensions/$uuid
doc=$root/usr/share/doc/fluesterpost
mkdir -p "$root/DEBIAN" "$extension" "$doc"
install -Dm755 core/target/release/fluesterpost-core "$root/usr/lib/fluesterpost/fluesterpost-core"
install -m644 ubuntu/extension/*.js ubuntu/extension/metadata.json ubuntu/extension/stylesheet.css "$extension"
install -Dm644 -t "$root/usr/share/glib-2.0/schemas" ubuntu/extension/schemas/*.gschema.xml
install -m644 LICENSE "$doc/copyright"
python3 packaging/licenses.py "$doc/licenses"
cat > "$root/DEBIAN/control" <<CONTROL
Package: fluesterpost
Version: $version
Architecture: amd64
Maintainer: Gabweb <Gabweb@users.noreply.github.com>
Section: sound
Priority: optional
Homepage: https://github.com/Gabweb/fluesterpost
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: gnome-shell (>= 46~), gnome-shell (<< 47~), pipewire-bin, libc6 (>= 2.39)
Description: Local dictation at the cursor
 Press a shortcut, speak, and the text appears at the cursor.
 Speech recognition runs on this computer, without network.
CONTROL
mkdir -p dist
chmod -R u=rwX,go=rX "$root/usr"
dpkg-deb --root-owner-group --build "$root" "dist/fluesterpost_${version}_amd64.deb"
