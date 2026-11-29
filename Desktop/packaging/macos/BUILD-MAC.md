# Building Neuro Karaoke Player on a Mac

This is a test build. It has never been built on a Mac before, so it may stop with an
error. If it does, send back `build-log.txt` (step 3 makes it).

## 1. Install the tools (once)

Open **Terminal** and run:

```sh
xcode-select --install
```

Click **Install** in the window that pops up and wait for it to finish. Then install Rust:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Press Enter to accept the defaults, then **close Terminal and open it again**.

## 2. Unzip

Unzip the archive, then in Terminal go into the folder (type `cd `, drag the unzipped folder
onto the Terminal window, press Enter).

## 3. Build

```sh
bash packaging/macos/package.sh 2>&1 | tee build-log.txt
```

The first build takes about 10–15 minutes. It builds for both Apple silicon and Intel Macs.
When it finishes, the last line names the file it made:

```
dist/NeuroKaraokePlayer-<version>-macos.dmg
```

## 4. Install and open

1. Open the `.dmg` in `dist/` and drag **Neuro Karaoke Player** into Applications.
2. The app isn't signed by Apple, so the first time: **right-click the app → Open → Open**.
   If macOS still blocks it, go to **System Settings → Privacy & Security**, scroll down
   and click **Open Anyway**.

## Known limits on Mac

- **Signing in:** "Continue with Discord" should bring you back to the app once it's in
  Applications and has been opened once. If the browser doesn't offer to open the app, use
  the **pairing code** option and tell me.
- Nothing else is known to be broken, but nothing has been tested on a Mac yet either.
  Things worth trying: Discord sign-in, playing songs, volume, the media keys / Now Playing
  widget, the menu bar icon, Listen Along, chat, copying an invite code, opening links, and
  whether the window has rounded corners and the red/yellow/green buttons work.

## What to send back

- `build-log.txt` if the build fails.
- Screenshots of anything that looks wrong, and a few words on what you did before it
  happened.
- Roughly how much memory it uses: open **Activity Monitor**, find
  `neurokaraoke`, and note the **Memory** column after a few minutes of playing.
