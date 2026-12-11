#!/usr/bin/env bash
# Makes dist/Neuro.Karaoke.Player-<cpu>.flatpak from the .bin that packaging/linux/package.sh
# built. Needs flatpak and flatpak-builder; the runtime is fetched from Flathub.
set -euo pipefail
cd "$(dirname "$0")/../.."
case "$(uname -m)" in
    x86_64) cpu=x86_64 ;;
    aarch64) cpu=arm64 ;;
    *) echo "unsupported processor: $(uname -m)" >&2; exit 1 ;;
esac
bin="dist/Neuro.Karaoke.Player-$cpu.bin"
[ -f "$bin" ] || { echo "build first: packaging/linux/package.sh" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/stage"
cp packaging/flatpak/com.neurokaraoke.app.yml "$work/"
cp "$bin" "$work/stage/neurokaraoke"
cp crates/nk-gpui/assets/icon-256.png "$work/stage/icon.png"
cp LICENSE "$work/stage/LICENSE"
sed -e 's|^Exec=.*|Exec=neurokaraoke %u|' -e 's|^Icon=.*|Icon=com.neurokaraoke.app|' \
    packaging/linux/neurokaraoke.desktop > "$work/stage/com.neurokaraoke.app.desktop"

flathub=https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak remote-add --user --if-not-exists flathub "$flathub"
flatpak-builder --user --install-deps-from=flathub --force-clean \
    --state-dir="$work/state" --repo="$work/repo" "$work/build" "$work/com.neurokaraoke.app.yml"
flatpak build-bundle --runtime-repo="$flathub" "$work/repo" "dist/Neuro.Karaoke.Player-$cpu.flatpak" com.neurokaraoke.app
echo "dist/Neuro.Karaoke.Player-$cpu.flatpak"
