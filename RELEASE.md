# KiZplayer 1.6.9 · Track replacements, SoundCloud and idle skip

[Русский](https://github.com/kitrochii/KiZplayer/blob/v1.6.9/docs/release.ru.md) · [Setup guide](https://github.com/kitrochii/KiZplayer/blob/v1.6.9/README.md)

- Choose a recording from the spectrum or queue and keep that choice after restarting. Right-click the row and choose **Restore original** to undo it.
- Telegram Cloud syncs manual replacements and the IDs of successful audio matches for saved tracks. Update both devices. Audio and the playback session stay local.
- SoundCloud retries interrupted requests over IPv4 and caches successful searches locally. **Studio → Network and diagnostics** shows the proxy mode and retry result.
- If playback fails to start, the player can advance after 30 seconds of inactivity. Pausing or repeating one song disables the timer. At most two unavailable tracks are skipped in a row.

**Windows 10/11 x64:** extract `KiZplayer-1.6.9-windows-x64.zip` in full and run `KiZplayer.exe`. Try `KiZplayer-DX12.cmd` if the window does not open.

**Linux x86_64:** run `chmod +x KiZplayer-x86_64.AppImage`, then `./KiZplayer-x86_64.AppImage`. Requires glibc 2.35+, X11 or XWayland, OpenGL and ALSA. Without FUSE, add `--appimage-extract-and-run`.

Already installed? Open **Studio → Check for updates → Install updates**.
