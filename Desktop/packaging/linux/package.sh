#!/usr/bin/env bash
# Builds the Linux release once, for this machine's processor (x86_64 or arm64), and packs it
# every way into dist/ (<cpu> is x86_64 or arm64):
#   Neuro.Karaoke.Player-<cpu>.tar.gz        any distro (install.sh puts it in ~/.local)
#   Neuro.Karaoke.Player-<cpu>.bin           the bare binary, for the app's own updates
#   Neuro.Karaoke.Player-<cpu>.deb           Debian, Ubuntu, Mint, Pop!_OS
#   Neuro.Karaoke.Player-<cpu>.rpm           Fedora, openSUSE (needs rpmbuild)
#   Neuro.Karaoke.Player-<cpu>.AppImage      any distro, no install (needs appimagetool)
#   Neuro.Karaoke.Player-x86_64.pkg.tar.zst  Arch, CachyOS, EndeavourOS, Manjaro (x86_64 only)
# The file names carry no version: the website and the app's updater look for these.
# The Flatpak is built from the .bin by packaging/flatpak/build.sh.
#
# With cargo-zigbuild and zig on PATH the binary is linked against glibc $NK_GLIBC (default
# 2.31: Ubuntu 20.04+, Debian 11+, Fedora 32+), so one build runs on older distros too.
# Without them it is a plain `cargo build` and needs the build machine's glibc or newer.
#
# Build needs (Debian/Ubuntu names):
#   build-essential pkg-config libasound2-dev libfontconfig1-dev libxkbcommon-dev
#   libxkbcommon-x11-dev libxcb1-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev
# Optional tools: rpm (rpmbuild), appimagetool + its type2 runtime ($APPIMAGETOOL,
# $APPIMAGE_RUNTIME; default ~/.local/appimage/), Python 3.14+ for the Arch package.
#
# The app needs at runtime: ALSA (or PipeWire/Pulse's ALSA plugin), fontconfig, a CJK font such
# as fonts-noto-cjk (Japanese titles), xdg-utils (links, browser) and wl-clipboard or xclip
# (copying). A tray icon needs a StatusNotifier host (KDE, most others; GNOME needs the
# AppIndicator extension); without one, closing the window quits.
set -euo pipefail
cd "$(dirname "$0")/../.."
root="$PWD"
source packaging/release-env.sh

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(uname -m)
case "$arch" in
    x86_64) cpu=x86_64; deb_arch=amd64 ;;
    aarch64) cpu=arm64; deb_arch=arm64 ;;
    *) echo "unsupported processor: $arch" >&2; exit 1 ;;
esac
file="Neuro.Karaoke.Player-$cpu"
glibc="${NK_GLIBC:-2.31}"
target=$arch-unknown-linux-gnu
if command -v cargo-zigbuild >/dev/null && command -v zig >/dev/null; then
    # The build machine's libasound.so was built against its own (newer) glibc; at run time the
    # user's libasound is loaded, which matches theirs, so don't check its symbols against $glibc.
    export RUSTFLAGS="$RUSTFLAGS -C link-arg=-Wl,--allow-shlib-undefined"
    cargo zigbuild --release --locked -p nk-gpui --target "$target.$glibc"
    bin="target/$target/release/neurokaraoke"
else
    echo "cargo-zigbuild/zig not found: plain build, needs this machine's glibc or newer" >&2
    cargo build --release --locked -p nk-gpui
    bin=target/release/neurokaraoke
    glibc=$(ldd --version | head -1 | grep -o '[0-9]\+\.[0-9]\+$')
fi
# The newest glibc symbol version the binary asks for is its real floor.
need=$(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -t. -k1,1n -k2,2n -u | tail -1)
echo "binary needs glibc $need"
mkdir -p dist
desktop=packaging/linux/neurokaraoke.desktop
icon=crates/nk-gpui/assets/icon-256.png

# A staged /usr tree shared by the .deb and the .rpm.
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
usr="$stage/usr"
install -Dm755 "$bin" "$usr/bin/neurokaraoke"
install -Dm644 "$desktop" "$usr/share/applications/neurokaraoke.desktop"
install -Dm644 "$icon" "$usr/share/icons/hicolor/256x256/apps/neurokaraoke.png"
install -Dm644 LICENSE "$usr/share/licenses/neurokaraoke/LICENSE"

# ---- tarball ----
name="neurokaraoke-$version-linux-$cpu"   # the folder inside the tarball
rm -rf "dist/$name"
mkdir -p "dist/$name"
install -m755 "$bin" packaging/linux/install.sh "dist/$name/"
install -m644 "$icon" "dist/$name/neurokaraoke.png"
install -m644 LICENSE README.md "dist/$name/"
tar -C dist --owner=0 --group=0 --numeric-owner -czf "dist/$file.tar.gz" "$name"
rm -rf "dist/$name"
echo "dist/$file.tar.gz"

# ---- bare binary ----
# What a tarball install downloads to update itself (the app looks for this exact name).
install -m755 "$bin" "dist/$file.bin"
echo "dist/$file.bin"

# ---- .deb ----
deb="$stage/deb"
mkdir -p "$deb/DEBIAN"
cp -a "$usr" "$deb/usr"
mkdir -p "$deb/usr/share/doc/neurokaraoke"
cp LICENSE "$deb/usr/share/doc/neurokaraoke/copyright"
cat > "$deb/DEBIAN/control" <<EOF
Package: neurokaraoke
Version: $version
Architecture: $deb_arch
Maintainer: Neuro Karaoke
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Depends: libc6 (>= $need), libgcc-s1, libasound2t64 | libasound2, libfontconfig1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libvulkan1, mesa-vulkan-drivers | vulkan-icd, xdg-utils
Recommends: fonts-noto-cjk, wl-clipboard | xclip
Conflicts: neuro-karaoke-player
Replaces: neuro-karaoke-player
Section: sound
Priority: optional
Homepage: https://neurokaraoke.com
Description: Neuro-sama karaoke player
 Desktop player for the Neuro-sama and Evil Neuro karaoke covers on
 NeuroKaraoke: setlists, radio, Listen Along, lyrics and more.
EOF
dpkg-deb --root-owner-group -Zxz --build "$deb" "dist/$file.deb" >/dev/null
echo "dist/$file.deb"

# ---- .rpm ----
if command -v rpmbuild >/dev/null; then
    top="$stage/rpm"
    mkdir -p "$top"/{BUILD,RPMS,SPECS,SOURCES,SRPMS}
    cat > "$top/SPECS/neurokaraoke.spec" <<EOF
Name:           neurokaraoke
Version:        $version
Release:        1
Summary:        Neuro-sama karaoke player
License:        GPL-3.0-only
URL:            https://neurokaraoke.com
BuildArch:      $arch
# Linked libraries (libasound, fontconfig, glibc) are found automatically; these are loaded at
# start by the window layer.
Requires:       libxkbcommon.so.0()(64bit), libxkbcommon-x11.so.0()(64bit), libwayland-client.so.0()(64bit)
Requires:       libX11.so.6()(64bit), libX11-xcb.so.1()(64bit), libXcursor.so.1()(64bit), libXi.so.6()(64bit)
Requires:       libxcb.so.1()(64bit), libvulkan.so.1()(64bit)
Requires:       xdg-utils
Recommends:     wl-clipboard
# The old Electron app (1.8.x and earlier).
Obsoletes:      neuro-karaoke-player < 1.9

%global debug_package %{nil}
%global __strip /bin/true

%description
Desktop player for the Neuro-sama and Evil Neuro karaoke covers on NeuroKaraoke:
setlists, radio, Listen Along, lyrics and more.

%install
cp -a $usr %{buildroot}/

%files
%license /usr/share/licenses/neurokaraoke/LICENSE
/usr/bin/neurokaraoke
/usr/share/applications/neurokaraoke.desktop
/usr/share/icons/hicolor/256x256/apps/neurokaraoke.png
EOF
    rpmbuild --quiet -bb --define "_topdir $top" "$top/SPECS/neurokaraoke.spec"
    cp "$top/RPMS/$arch/neurokaraoke-$version-1.$arch.rpm" "dist/$file.rpm"
    echo "dist/$file.rpm"
else
    echo "rpmbuild not found: no .rpm" >&2
fi

# ---- AppImage ----
tool="${APPIMAGETOOL:-$HOME/.local/appimage/appimagetool}"
runtime="${APPIMAGE_RUNTIME:-$HOME/.local/appimage/runtime-$arch}"
if [ -x "$tool" ] && [ -f "$runtime" ]; then
    app="$stage/NeuroKaraoke.AppDir"
    mkdir -p "$app"
    cp -a "$usr" "$app/usr"
    ln -s usr/bin/neurokaraoke "$app/AppRun"
    sed 's|^Exec=.*|Exec=neurokaraoke %u|' "$desktop" > "$app/neurokaraoke.desktop"
    cp "$icon" "$app/neurokaraoke.png"
    out="dist/$file.AppImage"
    ARCH=$arch APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream --runtime-file "$runtime" "$app" "$out" >/dev/null
    echo "$out"
else
    echo "appimagetool or its runtime not found: no AppImage" >&2
fi

# ---- Arch ----
if [ "$arch" != x86_64 ]; then
    echo "no Arch package for $cpu"
elif python3 -c 'import sys; sys.exit(sys.version_info < (3, 14))'; then
    python3 packaging/arch/make-pkg.py --binary "$bin" --glibc "$need"
else
    echo "Python 3.14+ not found: no Arch package" >&2
fi
