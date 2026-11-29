#!/usr/bin/env bash
# Installs Neuro Karaoke Player for this user: ~/.local/bin, the app menu entry, the icon and
# the neurokaraoke:// link handler. Run from the unpacked folder. `./install.sh --uninstall`
# removes it again (settings and caches stay).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
bin="$HOME/.local/bin/neurokaraoke"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
entry="$data/applications/neurokaraoke.desktop"
icon="$data/icons/hicolor/256x256/apps/neurokaraoke.png"

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$bin" "$entry" "$icon"
    command -v update-desktop-database >/dev/null && update-desktop-database "$data/applications" || true
    echo "Removed Neuro Karaoke Player."
    exit 0
fi

mkdir -p "$(dirname "$bin")" "$(dirname "$entry")" "$(dirname "$icon")"
install -m 755 "$here/neurokaraoke" "$bin"
install -m 644 "$here/neurokaraoke.png" "$icon"
cat > "$entry" <<EOF
[Desktop Entry]
Type=Application
Name=NeuroKaraoke
Comment=Neuro-sama karaoke player
Exec="$bin" %u
Icon=neurokaraoke
Terminal=false
Categories=AudioVideo;Audio;Player;
MimeType=x-scheme-handler/neurokaraoke;
StartupWMClass=neurokaraoke
EOF
command -v update-desktop-database >/dev/null && update-desktop-database "$data/applications" || true
command -v xdg-mime >/dev/null && xdg-mime default neurokaraoke.desktop x-scheme-handler/neurokaraoke || true
echo "Installed to $bin"
if command -v fc-list >/dev/null && [ -z "$(fc-list :lang=ja 2>/dev/null | head -1)" ]; then
    echo "Note: no Japanese font found; song titles in Japanese won't show."
    echo "      Install one, for example: sudo apt install fonts-noto-cjk"
fi
