#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

echo "==> Building Forgram (GUI + CLI/API/MCP) in release mode..."
cargo build --release --workspace

echo "==> Installing binaries to ~/.local/bin ..."
mkdir -p "$HOME/.local/bin"
install -m 755 target/release/forgram "$HOME/.local/bin/forgram"
install -m 755 target/release/forgram-cli "$HOME/.local/bin/forgram-cli"

echo "==> Installing desktop entry & icon ..."
mkdir -p "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/scalable/apps"
install -m 644 assets/forgram.svg "$HOME/.local/share/icons/hicolor/scalable/apps/forgram.svg"
install -m 644 forgram.desktop "$HOME/.local/share/applications/forgram.desktop"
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
