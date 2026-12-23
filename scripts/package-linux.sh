#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -sm) == 'Linux x86_64' ]]
version=$(target/release/forgram-cli --version | awk '{print $NF}')
[[ "v$version" == "${1:?pass a version tag such as v0.1.0}" ]]
name="forgram-$1-linux-x86_64"
stage=$(mktemp -d "$PWD/target/package-linux.XXXXXX")
mkdir -p "$stage/$name/bin"
cp target/release/{forgram,forgram-cli} "$stage/$name/bin/"
cp -r assets udev LICENSE README.md SECURITY.md install.sh forgram.desktop "$stage/$name/"
tar -C "$stage" -czf "target/$name.tar.gz" "$name"
cd target
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
sha256sum -c "$name.tar.gz.sha256"
mkdir "$stage/test"
tar -xzf "$name.tar.gz" -C "$stage/test"
export HOME="$stage/home" XDG_DATA_HOME="$stage/home/.local/share"
"$stage/test/$name/install.sh"
"$HOME/.local/bin/forgram-cli" --sim bronco scan >/dev/null
"$HOME/.local/bin/forgram-cli" --sim f150 mods preview f150_global_windows 1
desktop-file-validate "$HOME/.local/share/applications/forgram.desktop"
