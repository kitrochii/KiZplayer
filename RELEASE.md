# KiZplayer 1.7.3a · Discord, covers and lyrics

[Русский](https://github.com/kitrochii/KiZplayer/blob/v1.7.3a/docs/release.ru.md) · [Setup guide](https://github.com/kitrochii/KiZplayer/blob/v1.7.3a/README.md)

- **Portable builds** include Node.js and FFmpeg. Rust handles local playlist imports, LRCLIB searches and app updates. The installer keeps the previous version until the new player starts. Online catalogs, YouTube Music lyrics and Telegram sync use Node.js adapters on demand. See the bundled `NOTICE.txt` for component licenses.
- **Online playback** uses publicly available audio streams. Availability depends on the service and your region. Turn on **Automatically find another source** in **Studio → Services → Network and diagnostics** to search for another recording when needed.
- **Network diagnostics** checks catalog responses, public stream URLs and FFmpeg startup without downloading tracks.
- **Discord RPC** refreshes on seeks, track changes, pause and resume. Activity clears after five minutes on pause. Discord can now use recovered SoundCloud and Spotify artwork.
- **SoundCloud:** when an image is missing, KiZplayer checks the public track page and verifies the track ID.
- **Lyrics:** when no lyrics are found, the cover takes the available space. Click **Search** on the cover frame to look up lyrics manually. The English footer is centered.
- **Replace track:** repeated searches use the original artist and title until you change tracks.

**Windows 10/11 x64.** Extract `KiZplayer-1.7.3a-windows-x64.zip` into an empty folder. Run `KiZplayer.exe`. Try `KiZplayer-DX12.cmd` if the window does not open.

**Upgrading a Windows installation with a `runtime` folder?** Its updater expects the old layout, so this upgrade requires a one-time manual install. Quit KiZplayer from the tray before starting the new copy. If you have your own `native\telegram-api.json`, copy it to the same location in the new folder. Leave `%LOCALAPPDATA%\KiZplayer` untouched.

**Linux x86_64:** run `chmod +x KiZplayer-x86_64.AppImage`, then `./KiZplayer-x86_64.AppImage`. Requires glibc 2.35+, X11 or XWayland, OpenGL and ALSA. Without FUSE, add `--appimage-extract-and-run`.
