#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

if [[ -f Cargo.toml ]]; then
    echo "==> Building Forgram in release mode..."
    cargo build --locked --release --workspace
    bin_dir=target/release
else
    bin_dir=bin
fi
for binary in forgram forgram-cli; do
    [[ -x "$bin_dir/$binary" ]] || { echo "Missing $bin_dir/$binary" >&2; exit 1; }
done

echo "==> Installing binaries to ~/.local/bin ..."
mkdir -p "$HOME/.local/bin"
install -m 755 "$bin_dir"/forgram "$HOME/.local/bin/forgram"
install -m 755 "$bin_dir"/forgram-cli "$HOME/.local/bin/forgram-cli"

echo "==> Installing desktop entry & icon ..."
mkdir -p "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/scalable/apps"
install -m 644 assets/forgram.svg "$HOME/.local/share/icons/hicolor/scalable/apps/forgram.svg"
desktop="$HOME/.local/share/applications/forgram.desktop"
install -m 644 forgram.desktop "$desktop"
# Desktop sessions may not include ~/.local/bin on PATH.
awk -v exe="$HOME/.local/bin/forgram" '/^Exec=/{ $0 = "Exec=\"" exe "\"" } { print }' forgram.desktop > "$desktop"
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$HOME/.local/share/applications" || true
fi

echo ""
echo "Installed successfully!"
echo "  GUI:  forgram (also available in your Linux desktop app launcher)"
echo "  CLI:  forgram-cli --help"
echo "  MCP:  forgram-cli mcp"
echo "  API:  forgram-cli serve-api --bind 127.0.0.1:7826"
echo ""
echo "Optional (recommended for 1ms FTDI latency & /dev/obd-adapter symlink):"
echo "  sudo cp udev/99-vlinker-fs.rules /etc/udev/rules.d/"
echo "  sudo udevadm control --reload-rules && sudo udevadm trigger"
echo "  sudo usermod -aG uucp \"\$USER\"   # Arch/Omarchy (use 'dialout' on Ubuntu/Debian)"
