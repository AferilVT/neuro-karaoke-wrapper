# Performance baseline (Plan 1)

> Historical: these numbers are for the Slint front end, which GPUI replaced on 2026-12-11. The
> 60 MB memory cap was dropped with that move.

Measured 2026-11-16 on Windows 11 (26100), release builds, window 1296×760.

Scenario: launch, open the Evil Halloween setlist, play a song for about 6 s, pause, wait 30 s, then read `Get-Process`.

## Memory

| Build | Private bytes | Working set |
|---|---:|---:|
| Avalonia (`DesktopNative`, Release, net10.0) | 274.8 MB | 318.1 MB |
| Rust, Slint femtovg (OpenGL) | 158.1 MB | 125.1 MB |
| **Rust, Slint software renderer (shipped)** | **18.7 MB** | **42.7 MB** |

Idle on the setlist grid, before playing: Avalonia 206.6 / 237.8 MB, Rust (software) 16.9 / 39.4 MB.

Most of femtovg's roughly 140 MB is OpenGL driver allocation, not app data. `crates/nk-app/Cargo.toml` now builds Slint without `renderer-femtovg`. This also shrinks the exe from 13.9 MB to 13.2 MB.

## Startup (`NK_PERF=1`, ms since `main`)

| Milestone | femtovg | software |
|---|---:|---:|
| `window_created` | 160–180 | 5–7 |
| `setlists_ready` | 1320–1640 | 1070–1590 |

`setlists_ready` is dominated by the API. `GET /api/playlists` (472 KB) alone takes 0.95–1.10 s with curl, so the app's own overhead is about 100–200 ms. To get a cold start under 1 s, cache the catalog on disk and refresh in the background. That's a Plan 2 item.

## CPU (percent of one core)

| | femtovg 1296 | software 1296 | femtovg 1920×1040 | software 1920×1040 |
|---|---:|---:|---:|---:|
| Grid scroll (wheel every 40 ms) | 26 % | 32 % | 38 % | 65 % |
| Playing, idle UI | 1.3 % | 0.5 % | 2.2 % | 0.0 % |

Software rendering costs more while scrolling a large window, but stays well under one core with no visible jank. Steady playback is cheaper with software. To revisit femtovg (for example for 4K or animations), build with the feature back on. `SLINT_BACKEND=winit-femtovg` only works when femtovg is compiled in.

## High DPI and full-grid scroll (review fix pass)

All 116 setlist cards scrolled through, down and back up, at `SLINT_SCALE_FACTOR=2`, window 1920×1040:

| | Private | Working set |
|---|---:|---:|
| Top of the grid, fresh | 22.3 MB | 43.6 MB |
| After a full scroll down and back up | 47.3 MB | 70.0 MB |

This is the ceiling, and it is bounded:
- `CardsModel` keeps at most 24 MB of decoded covers (always at least 48 covers), evicting the least recently displayed first.
- `ImageCache` holds 16 MB.
- The rest is the baseline.

At 100% scaling the whole catalog fits in about 15 MB of covers and nothing is evicted (18.7 MB private after a full scroll). Evicted covers come back from the ImageCache when scrolled into view. CPU over 10 s idle afterwards was 0.1 s, so covers are not reloading in a loop.

Note: the "grid scroll" CPU row above used synthetic wheel events. Those turned out not to reach the window, so that row measures nothing. Re-measured by dragging the scrollbar over the whole grid and back (about 16 position updates per second, covers loading as they come into view): the software renderer at 1920×1040 used **7% of one core** over 15.7 s. femtovg is no longer compiled in, so there is no new femtovg number for comparison.

## Plan 2: disk catalog cache

`NK_PERF=1`, ms since `main`, release build. The cache is at `cache_dir/nk-desktop/catalog.json` (about 3 MB of uncompressed JSON).

| Run | `setlists_ready` |
|---|---:|
| Cold (no cache, network only) | 1318 |
| Warm (from cache) | 42–51 |
| Offline with cache (`NK_API_BASE=http://127.0.0.1:9`) | 59 |

The network refresh rebuilds the UI only when the setlists' content changed. Play counts alone don't count: they change between launches seconds apart.

## Plan 2: all browse screens

Scenario (release build, warm start from the disk cache): open Evil Halloween, play about 6 s, pause. Then, scrolling by dragging the scrollbar:
1. Search: scroll the 300 results to the end.
2. Artists: scroll the 770-artist list to the end (at scale 2, about halfway).
3. Explore: load a second page and scroll to the end.

Return to Setlists, wait 30 s, then read `Get-Process`.

| Scale | Window | Private | Working set | Warm `setlists_ready` |
|---|---|---:|---:|---:|
| 1 | 1296×760 | 38.9 MB | 66.8 MB | 42 ms |
| 2 (`SLINT_SCALE_FACTOR=2`) | 1920×1040 | 40.0 MB | 67.7 MB | 82 ms |

Both are within the Plan 2 gate (≤ 60 MB private, warm start < 1 s). Offline with the cache (`NK_API_BASE=http://127.0.0.1:9`): `setlists_ready` 70 ms. Artists still list without bios; Explore shows an inline error.

What keeps this bounded:
- Leaving a screen detaches its list models and drops their decoded covers (`CoverSlots`, at most 24 MB and at least 48 covers per list).
- Queued cover downloads for a screen you've left are dropped (`JobQueue::retire_below`).
- The newest requests load first.

The release exe grew from 13.2 MB to 14.1 MB, mostly symphonia's AAC/MP4 support, which Explore's user-uploaded `.m4a` songs need.

### Peak per screen (review fix pass)

Measured right after each step of the same scenario at scale 2, rather than only after settling on Setlists:

| After | Private | Working set |
|---|---:|---:|
| Search, scrolled to the end | 37.5 MB | 64.4 MB |
| Artists, dragged as far as the over-tall window allowed | 45.5 MB | 73.1 MB |
| Explore, two pages, scrolled to the end | **48.8 MB** | 76.5 MB |
| Back on Setlists, 30 s later | 45.8 MB | 73.5 MB |

The scale-2 window (1520 px tall) is taller than the 1400 px work area, so the scenario's Artists drag stops halfway. A separate run used a window that fits (2592×1400 physical) and dragged the 770-artist list to the very end (Zooey Deschanel): 38.6 MB private, 61.9 MB working set, unchanged 20 s later. The peak is 48.8 MB, on Explore, which is under the 60 MB gate. The per-list budget stays at 24 MB.

Leaving Explore 0.3 s after opening it (covers still queued) and returning: every cover loads again (43.4 MB private).

## Plan 3: library and now playing

Release build, warm catalog cache, signed out. No pairing code was available to the automated run, so Library shows the sign-in panel. The scenario:
1. The Plan 2 browse steps.
2. Library.
3. Resume the song and open Now Playing (Haunted, LRCLIB lyrics, highlight moving), then wait 30 s. This is the spec's metric.
4. Back to Setlists for 30 s.

| After | Scale 1 private | Scale 1 WS | Scale 2 private | Scale 2 WS |
|---|---:|---:|---:|---:|
| Search end | 28.7 MB | 56.2 MB | 38.8 MB | 65.7 MB |
| Artists end | 33.0 MB | 61.1 MB | 44.9 MB | 72.8 MB |
| Explore end | 45.0 MB | 73.1 MB | **49.6 MB** | 77.1 MB |
| Library (signed out) | 37.9 MB | 66.2 MB | 45.9 MB | 73.6 MB |
| **Now Playing, 30 s idle** | **38.2 MB** | 66.5 MB | not measured | — |
| Setlists, 30 s later | 38.9 MB | 67.1 MB | 45.9 MB | 73.7 MB |

**Gate met:** Now Playing idle is 38.2 MB private at scale 1, against the ≤ 60 MB gate. The overall peak is 49.6 MB at scale 2, on Explore.

**Scale-2 Now Playing gap:** this machine's display is 1920×1080 at 135%. At scale 2, Windows clamps the window to the app's 600 px logical minimum height, which is about 1240 physical px. That puts the player bar, the only way into Now Playing, below the visible screen, so the click can't be automated.
- The Now Playing screen holds one 280 px hero cover (decoded at 560 px, about 1.2 MB) and some lyric strings.
- Leaving it drops the cover.

**Warm start:** `setlists_ready` is 48 ms at scale 1 and 47–70 ms at scale 2. Session restore runs on a worker after the catalog load starts, so it doesn't delay the first screen. A stored-token start wasn't measured because no token was available.

**Exe:** 14.5 MB, up from 14.1 MB (base64, auth, library, lyrics, two screens).
