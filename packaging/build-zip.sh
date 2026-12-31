#!/bin/sh
# Builds dist/fluesterpost_VERSION.zip, the extension with the core in it. VERSION comes from core/Cargo.toml. It needs no root:
#   gnome-extensions install --force fluesterpost_VERSION.zip
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' core/Cargo.toml)
(cd core && cargo build --release --locked)

root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
install -m644 ubuntu/extension/*.js ubuntu/extension/metadata.json ubuntu/extension/stylesheet.css "$root"
install -Dm644 -t "$root/schemas" ubuntu/extension/schemas/*.gschema.xml
glib-compile-schemas --strict "$root/schemas"
install -m755 core/target/release/fluesterpost-core "$root"
install -m644 LICENSE "$root"
python3 packaging/licenses.py "$root/licenses"
mkdir -p dist
# Python keeps the permission to execute the core.
python3 -c 'import shutil, sys; shutil.make_archive(sys.argv[1], "zip", sys.argv[2])' "dist/fluesterpost_$version" "$root"
