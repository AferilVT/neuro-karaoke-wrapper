# Neuro Karaoke Player

![Page Views](https://count.getloli.com/get/@aferilvt:neuro-karaoke-wrapper?theme=booru-jaypee)

<p align="center">⚠️ <strong>Translators needed for Android app! Check <a href="https://github.com/AferilVT/neuro-karaoke-wrapper/blob/main/Android/TRANSLATING.md">TRANSLATING.md</a> for more details</strong> ⚠️</p>

A cross-platform karaoke player for [neurokaraoke.com](https://neurokaraoke.com) — available as a desktop app and an Android app (Jetpack Compose).
All credits go to the website creator "Soul". These are companion apps for the website with extra features.

Check [wiki](https://github.com/AferilVT/neuro-karaoke-wrapper/wiki) for API documentation

## Features

### Desktop
<details>
  <summary>Click to expand!</summary>
  <ul>
    <li><strong>System Tray Integration</strong> — Minimize to tray, single-click to show/hide</li>
    <li><strong>Media Key Support</strong> — Control playback with your keyboard's media keys</li>
    <li><strong>Always on Top</strong> — Pin the window above other applications</li>
    <li><strong>Song Title Detection</strong> — Shows current song in window title and tray tooltip</li>
    <li><strong>Discord Rich Presence</strong> — Shows your current song as an activity in Discord (requires login with Discord)</li>
    <li><strong>Auto-Updater</strong> — Automatic update detection with splash screen and progress bar</li>
  </ul>
</details>

### Android
<details>
  <summary>Click to expand!</summary>
  <ul>
    <li><strong>Android TV</strong> — Full 10-foot Leanback UI: D-pad navigation, immersive now-playing, TV-native browse grids</li>
    <li><strong>Browse Setlists &amp; Playlists</strong> — Grid view with 2x2 cover previews, detailed playlist screens</li>
    <li><strong>Search All Songs</strong> — Search across all playlists with real-time results</li>
    <li><strong>Media Playback</strong> — Background playback with lock screen controls and media notifications</li>
    <li><strong>Queue Management</strong> — View and interact with the playback queue</li>
    <li><strong>Synced Lyrics</strong> — Auto-scrolling lyrics from NeuroKaraoke API with lrclib.net fallback</li>
    <li><strong>Radio</strong> — Live 24/7 Neuro station with synced lyrics and metadata</li>
    <li><strong>Video Gallery</strong> — Watchalongs &amp; Karaoke videos streamed natively over HLS</li>
    <li><strong>Audio Caching</strong> — 500MB disk cache for smooth offline-capable playback</li>
    <li><strong>Equalizer &amp; Bass Boost</strong> — 5-band EQ with presets (Normal, Bass, Rock, Pop, Jazz, Classical)</li>
    <li><strong>User Playlists</strong> — Create custom playlists, add/remove songs, play all or shuffle</li>
    <li><strong>Artists Browser</strong> — Browse songs by original artist, sorted by cover count, with Last.fm images</li>
    <li><strong>Library Tab</strong> — Favorites, Playlists, and Downloads unified in one screen with user profile</li>
    <li><strong>Local Music</strong> — Import and play .mp3 files from your device</li>
    <li><strong>Settings</strong> — Crossfade, gapless playback, volume normalization, autoplay</li>
    <li><strong>Download Notifications</strong> — Progress and completion notifications for song downloads</li>
    <li><strong>Playback Persistence</strong> — Remembers last played song and position across app restarts</li>
    <li><strong>Theme Support</strong> — Neuro (cyan), Evil (pink), Duet (purple), and Auto (switches based on current song)</li>
    <li><strong>Sign-in</strong> — Username &amp; password or Discord OAuth2, on both phone and TV</li>
    <li><strong>Neurolings</strong> — Shimeji-style desktop-pet mascots on TV (mascot packs from <a href="THIRD_PARTY_NOTICES.md">NeurolingsCE, GPL-3.0</a>)</li>
  </ul>
</details>

## Installation

### Windows
Download and run `Neuro.Karaoke.Setup.exe` from the [latest release](../../releases/latest).

### macOS
Download `Neuro.Karaoke.Player.Setup.dmg` from the [latest release](../../releases/latest), open it, and drag the app to your Applications folder.

Apple Silicon users can also download `Neuro.Karaoke.Player.Setup.Apple.Silicon.zip`.

> **Note:** The app is unsigned. On first launch, right-click the app and select "Open" to bypass Gatekeeper, or go to System Settings → Privacy & Security and click "Open Anyway".

### Linux

Available for both **x86_64** and **arm64** architectures in many formats. Download from the [latest release](../../releases/latest).

```bash
# Debian/Ubuntu
sudo dpkg -i ./Neuro.Karaoke.Player-*.deb
# Fedora/RHEL
sudo rpm -i ./Neuro.Karaoke.Player-*.rpm
# Arch/Manjaro
yay -Syu neuro-karaoke-app


# Flatpak
sudo flatpak install ./Neuro.Karaoke.Player-*.flatpak
# AppImage
chmod +x ./Neuro.Karaoke.Player-*.AppImage
./Neuro.Karaoke.Player-*.AppImage
```
#### Nix

The repository provides a flake with a package for `x86_64-linux` and `aarch64-linux`.

Run without installing:

```bash
nix run github:AferilVT/neuro-karaoke-wrapper
```

Install into your profile:

```bash
nix profile install github:AferilVT/neuro-karaoke-wrapper
```

##### NixOS / Home Manager (flakes)

```nix
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    neuro-karaoke-wrapper.url = "github:AferilVT/neuro-karaoke-wrapper";
    neuro-karaoke-wrapper.inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { self, nixpkgs, neuro-karaoke-wrapper, ... }: {
    nixosConfigurations.myhost = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        ({ pkgs, ... }: {
          environment.systemPackages = [
            neuro-karaoke-wrapper.packages.${pkgs.stdenv.hostPlatform.system}.default
          ];
        })
      ];
    };
  };
}
```

For Home Manager use `home.packages` instead of `environment.systemPackages`.

Alternatively, use the overlay:

```nix
nixpkgs.overlays = [ neuro-karaoke-wrapper.overlays.default ];
environment.systemPackages = [ pkgs.neuro-karaoke-wrapper ];
```

##### Proxy

The package accepts an optional `proxy` argument. It sets `HTTP_PROXY`/`HTTPS_PROXY` only for this application:

```nix
environment.systemPackages = [
  (neuro-karaoke-wrapper.packages.${pkgs.stdenv.hostPlatform.system}.default.override {
    proxy = "http://127.0.0.1:2080";
  })
];
```

If you use the overlay, `pkgs.neuro-karaoke-wrapper.override { proxy = "..."; }` works too.

### Android
Download `Neuro.Karaoke.Player.apk` from the [latest release](../../releases/latest) and install it on your device.

## Development
### Android (`./Android/`)
#### Prerequisites
- Android Studio
- Android device or emulator
#### Setup
1. Open the project in Android Studio
2. Connect a device or start an emulator
3. Click **Run**, or build from the command line:
   ```bash
   ./gradlew assembleDebug
   ```
#### Building
```bash
./gradlew assembleDebug
```
#### Tech Stack
- **Kotlin** - Primary language
- **Jetpack Compose** - UI toolkit with Material3
- **Media3 / ExoPlayer** - Audio playback with MediaSession
- **MediaSessionService** - Background playback and notification controls
- **Coil** - Image loading
- **Jetpack Navigation** - Screen navigation
- **Coroutines & Flow** - Asynchronous programming
- **Android AudioFX** - Equalizer and BassBoost effects
## License

Neuro Karaoke is licensed under the **GNU General Public License v3.0** — see
[LICENSE](LICENSE). It bundles GPL-3.0 components (the NeurolingsCE mascot packs
by Luda, and a Neurolings animation engine ported from Shimeji-ee), so the
project as a whole is GPL-3.0. Third-party attributions are listed in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
