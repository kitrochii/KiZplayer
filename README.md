# KiZPlayer NEO

**English** · [Русский README](README.ru.md) · [Releases](https://github.com/kitrochii/KiZplayer/releases) · [Discussions](https://github.com/kitrochii/KiZplayer/discussions)

A native music player for **Windows and Linux**. Drop in a song and watch its cover turn into pixel art, the lyrics type themselves in time, and 48 spectrum bars move with the audio. Export the same view as an MP4.

**[Download for Windows x64](https://github.com/kitrochii/KiZplayer/releases/latest/download/KiZPlayer-NEO-1.0.0-windows-x64.zip)** · **[Download for Linux x86_64](https://github.com/kitrochii/KiZplayer/releases/latest/download/KiZPlayer-NEO-1.0.0-linux-x86_64.AppImage)** · [SHA-256 checksums](https://github.com/kitrochii/KiZplayer/releases/latest/download/SHA256SUMS.txt)

![KiZPlayer NEO playing greyrock — фобии at 00:56, with a pixel cover, synchronized lyrics, spectrum and library](docs/player.png)

<details>
<summary>Watch an 8-second demo · Crush 40 — Open Your Heart</summary>

![KiZPlayer NEO focus mode with synchronized lyrics and a live spectrum](docs/demo.gif)

</details>

## Try it in a minute

1. **Windows 10/11:** extract the entire ZIP into a new folder and run `KiZPlayer-NEO.exe`. **Linux:** make the AppImage executable and run it using the commands below.
2. Press play on **First Light**, a demo synthesized locally, or drag an audio file into the window. No account or browser extension is needed. Use **EN / RU** at the bottom right to switch languages.
3. Click the artwork to cycle through seven styles. Click **LYRICS** to load an LRC file or find synced lyrics. Click a timed line to jump to it.
4. Drag the divider to give the artwork more space. Double-click to reset. Click the active **Player** or **Studio** tab again for focus mode.

```sh
chmod +x KiZPlayer-NEO-1.0.0-linux-x86_64.AppImage
./KiZPlayer-NEO-1.0.0-linux-x86_64.AppImage
```

Linux needs glibc 2.35+, X11 or XWayland, OpenGL and ALSA. Without FUSE, add `--appimage-extract-and-run`. On Windows, if the window fails to open, try `KiZPlayer-NEO-DX12.cmd` in the same folder and check `%LOCALAPPDATA%\KiZplayer\startup.log`. Both portable builds include Node.js and FFmpeg.

**Moving from `KiZplayer.exe` to `KiZPlayer-NEO.exe`?** This includes the first NEO 1.0.0 build. Quit the old player from the tray and extract the new ZIP into an empty folder once. If you have your own `native\telegram-api.json`, copy it to the same location in the new folder. Leave `%LOCALAPPDATA%\KiZplayer` in place. Start `KiZPlayer-NEO.exe`. Future updates work from Studio.

**Tray:** closing the window keeps playback and exports running if a tray is available. Left-click the icon to play or pause; right-click to reopen or quit. Linux needs StatusNotifierItem support, such as AppIndicator on GNOME.

## Find a recording and keep it

Choose **Multi-search**, enter an artist and song, and press `Enter`. Exact matches can appear while other catalogs are still loading. Paste a track link to open a specific recording.

| Source | What you can do |
| --- | --- |
| Local files | Play MP3, WAV, FLAC, M4A, OGG and AAC |
| YouTube Music, SoundCloud, Bandcamp | Search together or separately and play available recordings |
| Audius | Search public tracks or use as an automatic fallback |
| Spotify | Import track and playlist metadata; audio comes from other catalogs |
| Deezer, iTunes | Browse the catalog and listen to previews |

The player can use only audio streams the service makes publicly available. A search result may have no playable stream in your region. With **Automatically find another source** enabled under **Studio → Services → Network and diagnostics**, KiZPlayer NEO looks for a recording with a matching artist, title, version and duration. Some tracks have no suitable alternative.

- **Replace a track:** click the spectrum or right-click a row in a playlist, favorites or the queue. KiZPlayer NEO saves the choice immediately for that original online ID everywhere. Picking another version updates the same choice. Right-click a replaced row and choose **Restore original** to undo it.
- **Search:** keyword searches request up to 200 SoundCloud tracks and 100 YouTube Music songs. Combined search keeps the first strong hit in place while other catalogs load. The result count appears under the search bar.
- In **Playlists**, click the magnifying glass or press `Ctrl+Shift+F` to filter a playlist, favorites, files or the queue. Enter title and artist words in any order. The filter works offline and matches both original and replacement tracks. Playing a match queues the full list. Press `Esc` or click × to close the filter.
- **Build a library:** click a heart to add a favorite, or right-click for playlist and queue actions. **Playlists → Import** supports public Spotify, SoundCloud, YouTube Music, Yandex Music and VK Music playlists. Drop a Spotify CSV or JSON export or a local M3U or M3U8 playlist into the window to preview it offline. [Import guide](docs/services.md#importing-playlists)
- **Listen offline:** choose **Cache all** to download available recordings in the background. Click again to stop after the current track. Retry only failed downloads from the report. Local files stay in place; preview services cache previews only.
- **Queue:** the next song preloads during playback. If a track fails to start and you leave the player idle for 30 seconds, it can advance to the next song. Pausing, cancelling a download or repeating one song disables the timer. The player skips at most two unavailable tracks in a row.

## Studio and controls

**EQ presets.** Choose Flat, Bass boost, Vocals, Speech, Rock, Electronic, Acoustic, Night or `kitrochii preset` (+2, −1, 0, +1, +1 dB). Use **Save as…** to store your settings locally. Enter an existing name to overwrite it.

**Lyrics → Look up lyrics online automatically.** Turn this off to use only saved lyrics and cached results when changing tracks. Manual search stays available. For local audio, the player checks for a matching UTF-8 LRC, then TXT file (up to 2 MB).

**Lyrics → Match lyrics to cover art.** The player adjusts the cover hue for readability. With full video color matching off, this option also tints just the lyrics in MP4 exports.

**Panel layout.** Drag the divider to see the ratio or choose a preset under **Studio → System → Panels**. A wide player pane can place lyrics beside the cover. Network diagnostics and account settings are under **Services**.

**Preview a replacement.** Open **Replace track** and select **Cached** or **Files**. Play previews up to 15 seconds without changing the queue. Click the row to apply the choice. An arrow opens the provider’s page for an uncached result. Local file overrides stay on this device.

**Themes.** Choose **Terminal**, **Porcelain** or **Linen** in **Studio → Style → Themes**. Select **New theme** to copy the current colors, name your palette and adjust background, text and accent. Check the preview and save. Select a custom theme to edit or delete it. Themes stay on this device.

| Control | Action |
| --- | --- |
| `Space` · `←` / `→` | Play or pause · seek five seconds |
| `Ctrl+O` · `Ctrl+F` · `Esc` | Open files · search · leave full screen |
| `Ctrl` + wheel or `+` / `−` · `Ctrl+0` | Zoom · reset to 100% |
| Volume percentage | Type a number or drag in 1% steps |
| `− LRC` / `+ LRC` | Hide or show lyrics without affecting video exports |
| Repeat · shuffle | Cycle off / all / one · Previous retraces playback history, Next follows it forward before shuffling again |

**Artwork and lyrics.** Choose pixels, mosaic, colored characters, dots, hatching, sketch or the original image. Switch between character, word and line display. **Auto search** checks for another version of the lyrics. A matching `.lrc` beside a local track loads automatically. In narrow windows, switch between the cover, music and Studio tabs.

**Audio.** Adjust 60, 250, 1,000, 4,000 and 12,000 Hz by ±12 dB during playback. Double-click a band to reset it. The equalizer does not alter cached files or exports. Choose the best compatible quality or AAC at 96/64 kbps for new YouTube Music and SoundCloud downloads.

**Video.** Export a local file or a fully downloaded track as H.264/AAC at 24 fps. Choose the 720×1080 terminal view, 4:5, 9:16 or 1:1. Use the interface accent or colors from the artwork. LRC timestamps drive the timing; plain text lines are spaced evenly. Previews and browser audio cannot be exported.

## Network, sync and storage

Search and playback run on your computer. KiZPlayer NEO requests lyrics from LRCLIB directly in Rust. It starts Node.js adapters on demand for YouTube Music and other online catalogs. **Network and diagnostics → Apply and test** checks whether each catalog responds, whether it provides a public audio stream URL and whether FFmpeg starts. This check does not download tracks.

A TUN VPN normally needs no port. If an unwanted system proxy is detected, try direct mode. For an explicit local HTTP/Mixed proxy, enter its port.

SoundCloud covers use the same network settings. If a cover is missing, keep the track visible for a minute to allow a retry. If several services report certificate errors, check the device clock and HTTPS filtering. A 403 means the service refused the request; a 429 means it asked you to slow down.

[Discord Rich Presence](docs/services.md#discord-rpc), [Telegram Cloud](docs/services.md#telegram-cloud) and [browser playback](docs/services.md#browser-playback-beta) are optional. Telegram can sync online playlists, favorites and recording choices. The queue, current song, position and search session stay local.

Settings and playlists live in `native.json`, the session in `session.json`, and audio in `Music` under `%LOCALAPPDATA%\KiZplayer` or `${XDG_DATA_HOME:-~/.local/share}/KiZplayer`.

Portable builds check GitHub Releases on startup and every six hours, verify SHA-256 and offer installation in **Studio**. Updates need write access to the application folder. Source checkouts are protected.

On Windows the installer checks and unpacks the archive, waits for the running copy to exit and preserves `native\telegram-api.json`. On Linux the player replaces the AppImage in its current directory. Both installers keep the previous version until the new window and player initialize. If startup fails, the installer tries to restore the previous version. If a file blocks the rollback, the backup remains in `.kiz-update-*/previous` beside the executable or AppImage.

## Build from source

Install stable Rust through rustup and Node.js 22.16+ with npm. To run from source, put FFmpeg on `PATH`, install the dependencies below and run `cargo run --locked --release --manifest-path native/Cargo.toml`. Run all commands from the project root.

### Linux

On Ubuntu 22.04 or newer, install the build tools and run the tests before packaging.

```sh
sudo apt install build-essential pkg-config libasound2-dev libgl1-mesa-dev fonts-dejavu-core ffmpeg imagemagick curl xz-utils libarchive-tools
npm ci --prefix native --omit=dev --ignore-scripts
npm test --prefix native
node --test packaging/tests/*.test.mjs
cargo test --locked --release --manifest-path native/Cargo.toml
bash packaging/linux.sh
```

[CI](https://github.com/kitrochii/KiZplayer/actions/workflows/linux.yml) builds `dist/KiZPlayer-NEO-1.0.0-linux-x86_64.AppImage`, checks that the updater can replace it and tests startup under Xvfb.

### Windows

Use the x64 MSVC Rust toolchain, Visual Studio Build Tools with C++, the Windows SDK and the `tar.exe` included with Windows. Run these commands in PowerShell.

```powershell
npm.cmd ci --prefix native --omit=dev --ignore-scripts
npm.cmd test --prefix native
node --test packaging/tests/*.test.mjs
.\native\build.ps1 -CargoArgs @('test','--locked','--release')
.\native\build.ps1
node .\packaging\portable.mjs
```

The executable is `dist\KiZPlayer-NEO\KiZPlayer-NEO.exe`. The versioned ZIP and `SHA256SUMS.txt` are in `dist\`. The first build needs internet access. Packaging checks SHA-256 for Node.js and FFmpeg and caches the downloads in `dist/downloads/`. After changing the source, rebuild and run `node .\packaging\portable.mjs --reuse`.

### Source layout

| Path | Responsibility |
| --- | --- |
| `native/src/` | Rust UI (egui), playback (rodio), spectrum (rustfft), local playlist import, browser controls and video rendering |
| `native/src/catalog/lyrics/` | LRCLIB requests, matching and the YouTube Music adapter connection |
| `native/src/updates/` | GitHub release checks, downloads, installation and rollback |
| `native/media.mjs` | Catalogs and YouTube Music lyrics in `native/catalog/` |
| `native/services.mjs` | Online playlist import in `native/import/` and Telegram sync in `native/cloud/` |
| `native/update.mjs` | Verified browser download for Spotify playlist imports |
| [`native/locales/`](native/locales/) | Russian and English CSV files validated and embedded by Cargo |

The portable packages use `tools/node` and `tools/ffmpeg` (both with `.exe` on Windows). [Third-party components and licenses](packaging/NOTICE.txt) are listed alongside the packaging scripts.

## Credits

Visual inspiration: [ZergonPlayer](https://player.zergon.win/) by [@NaixZergon](https://t.me/NaixZergon). The screenshot shows **greyrock — фобии** playing in KiZPlayer NEO. The recording is not bundled.
