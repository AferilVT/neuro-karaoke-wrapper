# Neuro Karaoke Player

A native desktop player for the Neuro-sama and Evil Neuro karaoke covers on
[NeuroKaraoke](https://neurokaraoke.com), written in Rust with [GPUI](https://www.gpui.rs). It runs
on Windows, Linux and macOS.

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
- **Feedback:** report a bug from inside the app.

## Install

| System | File | How |
|---|---|---|
| Windows 10/11 (x64) | `Neuro.Karaoke.Setup.exe` | Run it. It installs itself for your user (Start menu, desktop shortcut, Apps & features) and can be uninstalled from there. |
| Debian, Ubuntu, Mint, Pop!_OS | `Neuro.Karaoke.Player-<cpu>.deb` | `sudo apt install ./Neuro.Karaoke.Player-<cpu>.deb` |
| Fedora, openSUSE | `Neuro.Karaoke.Player-<cpu>.rpm` | `sudo dnf install ./Neuro.Karaoke.Player-<cpu>.rpm` (openSUSE: `sudo zypper install`) |
| Arch, CachyOS, EndeavourOS, Manjaro | `Neuro.Karaoke.Player-x86_64.pkg.tar.zst` | `sudo pacman -U Neuro.Karaoke.Player-x86_64.pkg.tar.zst` |
| Any Linux | `Neuro.Karaoke.Player-<cpu>.AppImage` | `chmod +x` it and run it; nothing to install. |
| Any Linux | `Neuro.Karaoke.Player-<cpu>.tar.gz` | Unpack and run `./install.sh` (installs to `~/.local`, no root). |
| Any Linux (Flatpak) | `Neuro.Karaoke.Player-<cpu>.flatpak` | `flatpak install --user ./Neuro.Karaoke.Player-<cpu>.flatpak` |
| macOS (Intel and Apple silicon) | `Neuro.Karaoke.Player.Setup.dmg` | Open it and drag the app to Applications. It isn't notarized: on first start, allow it under System Settings, Privacy & Security. |
| macOS (Apple silicon only, smaller) | `Neuro.Karaoke.Player.Setup.Apple.Silicon.zip` | Unzip and move the app to Applications. |

In Linux file names, `<cpu>` is `x86_64` (most PCs) or `arm64`. The Linux builds run on glibc 2.31 or newer (Ubuntu 20.04, Debian 11, Fedora 32 and later). Every
Linux build expects ALSA (PipeWire and PulseAudio provide it), fontconfig, a Vulkan graphics
driver (Mesa provides one), a CJK font for Japanese titles (such as Noto Sans CJK) and
`xdg-utils`; the packages pull these in. The tray icon needs a
StatusNotifier host: KDE and most desktops have one, GNOME needs the AppIndicator extension.

Windows builds aren't code-signed yet, so SmartScreen may ask you to confirm the first run
("More info", then "Run anyway").

## Updates

The app looks for a newer release shortly after starting and once a day (turn this off in
Settings), and installs nothing without asking. After "Update now" it downloads the new version,
checks it against the release's `SHA256SUMS`, replaces itself and restarts. That works for the
installed Windows copy, the AppImage and the tarball install. The `.deb`, `.rpm`, Arch, Flatpak, Nix and macOS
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
- Flatpak: `packaging/flatpak/build.sh`, after the Linux script.
- Nix: `nix build` in the repository root.
- macOS: `packaging/macos/BUILD-MAC.md`.

Run the tests with `cargo test --workspace`.

## License

GPL-3.0-only. See [LICENSE](LICENSE).
