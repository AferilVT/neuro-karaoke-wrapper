# Neuro Karaoke Player

A native desktop player for the Neuro-sama and Evil Neuro karaoke covers on
[NeuroKaraoke](https://neurokaraoke.com), written in Rust. It runs on Windows, Linux and macOS
and uses about 40–60 MB of memory.

## What it does

- **Listen:** setlists, search across every song, artists, community playlists (Explore), the
  24/7 radio and its chat, soundbites, quotes and watchalong videos.
- **Your library:** sign in to keep favourites and playlists in sync with the website, and see
  your profile and badges.
- **Together:** Listen Along rooms (join one, or host your own) and the daily Bandle song quiz.
- **Now Playing:** synced lyrics, cover art backdrop and a full-screen view.
- **Sound:** a 10-band equalizer, crossfade, bass, reverb, pitch and speed, plus a sleep timer.
- **Desktop:** media keys and the OS media controls, a tray icon, Discord status, and themes
  that follow whoever sings the current song (Neuro, Evil or the Twins).

## Install

| System | File | How |
|---|---|---|
| Windows 10/11 (x64) | `NeuroKaraoke-<version>-windows-x64.exe` | Run it. It installs itself for your user (Start menu, desktop shortcut, Apps & features) and can be uninstalled from there. |
| Debian, Ubuntu, Mint, Pop!_OS | `neurokaraoke_<version>_amd64.deb` | `sudo apt install ./neurokaraoke_<version>_amd64.deb` |
| Fedora, openSUSE | `neurokaraoke-<version>-1.x86_64.rpm` | `sudo dnf install ./neurokaraoke-<version>-1.x86_64.rpm` (openSUSE: `sudo zypper install`) |
| Arch, CachyOS, EndeavourOS, Manjaro | `neurokaraoke-<version>-1-x86_64.pkg.tar.zst` | `sudo pacman -U neurokaraoke-<version>-1-x86_64.pkg.tar.zst` |
| Any Linux | `NeuroKaraoke-<version>-x86_64.AppImage` | `chmod +x` it and run it; nothing to install. |
| Any Linux | `neurokaraoke-<version>-linux-x86_64.tar.gz` | Unpack and run `./install.sh` (installs to `~/.local`, no root). |
| macOS (Intel and Apple silicon) | `NeuroKaraokePlayer-<version>-macos.dmg` | Open it and drag the app to Applications. It isn't notarized: on first start, allow it under System Settings, Privacy & Security. |
| macOS (Apple silicon only, smaller) | `NeuroKaraokePlayer-<version>-macos-apple-silicon.zip` | Unzip and move the app to Applications. |

The Linux builds run on glibc 2.31 or newer (Ubuntu 20.04, Debian 11, Fedora 32 and later). Every
Linux build expects ALSA (PipeWire and PulseAudio provide it), fontconfig, a CJK font for
Japanese titles (such as Noto Sans CJK) and `xdg-utils`; the packages pull these in. For
copying, install `wl-clipboard` (Wayland) or `xclip` (X11). The tray icon needs a
StatusNotifier host: KDE and most desktops have one, GNOME needs the AppIndicator extension.

Windows builds aren't code-signed yet, so SmartScreen may ask you to confirm the first run
("More info", then "Run anyway").

## Updates

The app looks for a newer release shortly after starting and once a day (turn this off in
Settings), and installs nothing without asking. After "Update now" it downloads the new version,
checks it against the release's `SHA256SUMS`, replaces itself and restarts. That works for the
installed Windows copy, the AppImage and the tarball install. The `.deb`, `.rpm`, Arch and macOS
builds, and a Windows exe that wasn't installed, get a button to the download page instead.

## Your data

Settings, your sign-in and a cached copy of the song list are kept in your user folder only:
`%APPDATA%\nk-desktop` on Windows, `~/.config/nk-desktop` on Linux and
`~/Library/Application Support/nk-desktop` on macOS. Covers are cached in memory, not on disk.
Uninstalling on Windows offers to remove this folder too.

## Building from source

- Windows: `packaging/windows/package.ps1` (MSVC toolchain).
- Linux: `packaging/linux/package.sh` builds every Linux format; `packaging/linux/BUILD-LINUX.md`
  explains a plain build. On Arch, `makepkg` with `packaging/arch/PKGBUILD` works too.
- macOS: `packaging/macos/BUILD-MAC.md`.

Run the tests with `cargo test --workspace`.

## License

GPL-3.0-only. See [LICENSE](LICENSE).
