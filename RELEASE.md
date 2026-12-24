# KiZplayer 1.7.1 · Connection recovery and SoundCloud covers

[Русский](https://github.com/kitrochii/KiZplayer/blob/v1.7.1/docs/release.ru.md) · [Setup guide](https://github.com/kitrochii/KiZplayer/blob/v1.7.1/README.md)

- **Unstable connections:** SoundCloud and YouTube now request fewer fragments at once. After a connection reset, the player can retry over IPv4 with one fragment at a time. Your proxy settings and certificate checks stay in effect.
- **SoundCloud covers** follow the player’s network settings. Missing links can be restored by track ID, and damaged cache entries are replaced after a successful decode.
- **Diagnostics:** a TLS failure in a backup catalog no longer hides a 403 from the selected recording. A proxy error in one catalog leaves other searches running.

Already installed? Open **Studio → Check for updates → Install updates**.

**Windows 10/11 x64:** extract `KiZplayer-1.7.1-windows-x64.zip` in full and run `KiZplayer.exe`. Try `KiZplayer-DX12.cmd` if the window does not open.

**Linux x86_64:** run `chmod +x KiZplayer-x86_64.AppImage`, then `./KiZplayer-x86_64.AppImage`. Requires glibc 2.35+, X11 or XWayland, OpenGL and ALSA. Without FUSE, add `--appimage-extract-and-run`.
