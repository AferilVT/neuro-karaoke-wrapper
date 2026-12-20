# Changelog

## 2.0.0

The desktop app, rebuilt from scratch in Rust. It replaces the Electron app with one small native
program for Windows, Linux and macOS that starts in about a second and uses around 40–60 MB of
memory instead of several hundred.

### Everything from the website

- Home with the live radio, the latest setlist and this week's trending songs.
- Setlists, Artists, Explore (community playlists), Search across every song, Soundbites, Quotes,
  Videos and Stats.
- Library: sign in with a pairing code or Discord to sync favourites and playlists, create and
  edit playlists, and see your profile and badges.
- Radio with its live chat (sign in to talk), and Listen Along: join a room or host your own,
  with co-hosts, room chat and a shared queue.
- The daily Bandle song quiz with streaks and the leaderboard.

### Player

- Now Playing with synced lyrics, song info and credits, and a full-screen view.
- Queue panel with Play next / Add to queue on every song.
- One click plays a song from any list; the song already playing just keeps going.
- Sound panel: 10-band equalizer, crossfade, bass, reverb, pitch and speed.
- Sleep timer, with presets or your own length.

### Desktop

- Short animations when pages, menus and panels open, with a switch in Settings to turn them off.
- Follows the computer's proxy setting, like a browser does, so VPN and proxy apps work with it.
- Radio chat and Listen Along switch to the server for China when the main one can't be reached.
- New look: floating panels, a grouped sidebar that can collapse to icons, and themes for Neuro,
  Evil and the Twins (Auto follows whoever sings the current song).
- Media keys and the system media controls, a tray icon (closing keeps the music playing),
  Discord status and always-on-top.
- Report a bug from inside the app; the report goes straight to the developers.
- The saved sign-in is encrypted for your Windows account; on Linux and macOS only your user
  can read the file.
- Updates: the app tells you about a new release and, once you agree, installs it and restarts
  (Windows, AppImage and tarball installs; elsewhere it opens the download page).
- Windows: the exe installs itself for your user and uninstalls from Apps & features.
- Linux (x86_64 and arm64): .deb, .rpm, AppImage, Flatpak, a tarball, an Arch package (x86_64)
  and a Nix flake, for glibc 2.31 and newer.
- Linux: the .deb and .rpm replace the old 1.8.x app. After a package update, starting the app
  closes the old version if it is still running.
- macOS: native window with traffic lights, and Discord sign-in links.
