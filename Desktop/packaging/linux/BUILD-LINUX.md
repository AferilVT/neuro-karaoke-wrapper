# Building Neuro Karaoke Player on Linux

This is a test build. If the build stops with an error, keep `build-log.txt` (step 3 makes it).
The package names below are for Arch-based systems (CachyOS, EndeavourOS, Manjaro). On
Debian/Ubuntu, see the top of `packaging/linux/package.sh`.

## 1. Install the tools (once)

```sh
sudo pacman -S --needed base-devel rustup alsa-lib fontconfig libxkbcommon libxcb wayland \
    vulkan-icd-loader libx11 libxcursor libxrandr libxi xdg-utils noto-fonts-cjk wl-clipboard xclip
rustup default stable
```

CachyOS may already ship Rust as the `rust` package; if pacman says `rustup` conflicts with
it, skip `rustup` and the `rustup default stable` line.

## 2. Unzip

```sh
unzip NeuroKaraoke-1.9.0-linux-source.zip
cd NeuroKaraoke-linux-source
```

## 3. Build

```sh
bash packaging/linux/package.sh 2>&1 | tee build-log.txt
```

The first build takes a few minutes. The last line names the file it made:
`dist/Neuro.Karaoke.Player-x86_64.tar.gz` (`-arm64` on arm64).

## 4. Install and open

```sh
cd dist/neurokaraoke-*-linux-x86_64
./install.sh
```

That copies the app to `~/.local/bin/neurokaraoke` and adds it to the app menu (as
**NeuroKaraoke**) with the `neurokaraoke://` link handler. `./install.sh --uninstall` removes it
again.

## Things worth trying

- **"Continue with Discord"**: the browser should hand you back to the app. If it doesn't,
  the pairing code still works.
- Playing songs, volume, seeking, the media keys / desktop media widget (MPRIS).
- The tray icon (KDE shows it; GNOME needs the AppIndicator extension. Without a tray,
  closing the window quits).
- Window: dragging the title bar, the minimise / maximise / close buttons, resizing from the
  edges, double-clicking the title bar. Corners depend on your desktop.
- Japanese song titles showing (needs `noto-fonts-cjk`).
- Listen Along, chat, copying an invite code, opening links.
- Memory: `ps -o rss= -C neurokaraoke` (KB) after a few minutes of playing.
