# KiZPlayer NEO integrations

[README](../README.md) · [Русская версия](services.ru.md)

## Discord RPC

1. Install Discord desktop. Create an application called KiZPlayer NEO in the [Developer Portal](https://discord.com/developers/applications) and copy its **Application ID**. No bot token is required.
2. Enter the ID under **Studio → Services → Discord RPC**, enable **Show current song in Discord**, and allow activity sharing in Discord.
3. Play a song. KiZPlayer NEO updates Discord on track changes, seeks, pause and resume, including from the tray. After five minutes on pause the activity disappears until playback resumes. Seeking while paused leaves the countdown running.

KiZPlayer NEO sends public artwork URLs, including recovered SoundCloud and Spotify covers. Discord loads images separately. Local artwork stays on your device.

For online music, the title and **Open track** button link to the recording. The artwork and second button link to GitHub. KiZPlayer NEO translates the buttons and pause state; Discord translates its own activity heading. Buttons may only be visible to others. Local file paths are never sent.

## Telegram Cloud

KiZPlayer NEO syncs online playlists, favorites and replacements made through the spectrum, queue, playlists or favorites. For saved tracks, it also sends the source and ID of successful automatic matches. Manual choices take priority. With fallback enabled, the player looks for alternatives if necessary. Use the same version on both devices for consistent behavior. Audio files, local paths, themes, the playback queue, searches and position stay local.

### One-time setup

Public builds do not include Telegram application credentials. Register at [API development tools](https://my.telegram.org/apps) and create `telegram-api.json` with your own values:

```json
{"api_id": 123456, "api_hash": "your 32-character API hash"}
```

Place it under `%LOCALAPPDATA%\KiZplayer` on Windows or `${XDG_DATA_HOME:-~/.local/share}/KiZplayer` on Linux. KiZPlayer NEO checks this location first. For a custom build, `native/telegram-api.json` is copied into the package and visible to recipients. Never put session data in that file.

In **Studio → Services → Telegram Cloud**, enter your international phone number, sign in and enter the code. If two-step verification is enabled, enter your password. Linux requires `secret-tool` from `libsecret-tools` and an unlocked keyring.

### How sync works

The first sync finds or creates a private archived group called **KiZplayer Cloud**. Changes are uploaded as new versions of `playlists.json`. KiZPlayer NEO checks on startup, after edits and every three minutes. You can also choose **Sync now**.

The Node.js adapter uses `teleproto` to open a full Telegram session over MTProto. KiZPlayer NEO does not save the phone number, login code or password in the library. Windows DPAPI or the Linux keyring protects the session key. The group is not end-to-end encrypted. Keep it private and retain its description. Sync stops if the group becomes public, gains another member or loses its original description.

Disconnecting ends the session and removes the local key. You can also revoke access in **Telegram → Settings → Devices**. The group and history remain until you delete them.

## Importing playlists

Open **Playlists → Import**. Paste a public Spotify playlist, SoundCloud set, YouTube `?list=…` URL, Yandex Music playlist or VK Music playlist. Include the VK sharing key. Pages that require a login may not return any tracks.

The preview shows **only missing tracks**. Select **Replace** to search SoundCloud, edit the query or switch catalog. **Skip** removes one entry. Bulk replacement considers only unresolved rows, checks artist, title and duration, and restores matches to their original positions. Cancelling leaves completed replacements intact.

YouTube Music tracks keep their IDs. For other catalogs the player compares title, artist, duration and version, checking SoundCloud when needed. Uncertain matches remain unresolved.

Importing metadata does not guarantee playback. The player can use only publicly available audio streams. Access depends on the service and your region. Enable **Studio → Services → Network and diagnostics → Automatically find another source** to look for an alternative when a recording is unavailable.

### Spotify

Spotify imports preserve track names, artists, order and duplicates. Audio is matched separately at playback or cache time. If the public widget returns 100 entries or fails, a portable Chrome Headless Shell reads the playlist and checks its length. The first such import downloads about 130 MB from `storage.googleapis.com`, verifies SHA-256 and stores the engine in `spotify-engine`. No installed browser profile is used. Linux needs Chromium libraries and a working sandbox.

**Local playlists.** Drop one playlist file into the player or choose **CSV / JSON / M3U / M3U8** and open a UTF-8 M3U or M3U8 file. Relative paths start in the playlist folder. Import keeps the order, duplicates, the `#PLAYLIST` name and `#EXTINF` metadata. Check the preview and skipped count for missing files and stream URLs before creating the playlist.

For private playlists choose **CSV / JSON / M3U / M3U8**. JSON up to 128 MB is parsed offline in Rust (UTF-8 or UTF-16 with BOM). Supported formats include Spotify account exports, `tracks`, `tracks.items`, listening history and arrays containing artist and title fields. Select a playlist if multiple lists are present. The offline CSV importer accepts UTF-8 files up to 32 MB with `Track Name`, `Artist Name(s)` and optional `Track URI` and `Duration (ms)`.

## Browser playback (beta)

**Studio → Services → Browser sign-in** opens the site in your default browser. KiZPlayer NEO does not create profiles or read browser cookies.

1. Choose **Chrome / Edge / Brave** or **Firefox / Zen**. The player prepares the extension and copies its path. In Chromium, open Extensions, enable Developer mode, select **Load unpacked** and paste the folder path. In Firefox or Zen, open `about:debugging` → **This Firefox** → **Load Temporary Add-on** and paste the path to `manifest.json`. Temporary loading lasts until restart.
2. Sign in on the site and choose **Play current track in a tab** for a supported YouTube or SoundCloud link. Automatic tab fallback is optional. If autoplay is blocked, press play on the site.
3. The website plays the audio. A temporary Rust bridge on `127.0.0.1` handles controls for the current song. SoundCloud may require seeking or changing volume on the website. Browser playback does not support native caching, equalization or MP4 export. To stop using it, turn off automatic tab fallback and stop the tab.
