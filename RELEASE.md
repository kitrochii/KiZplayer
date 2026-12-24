# KiZplayer 1.7.3a · Discord, covers and lyrics

[Русский](https://github.com/kitrochii/KiZplayer/blob/v1.7.3a/docs/release.ru.md) · [Setup guide](https://github.com/kitrochii/KiZplayer/blob/v1.7.3a/README.md)

- **Discord RPC** refreshes on seeks, track changes, pause and resume. Activity clears after five minutes on pause. Discord can now use recovered SoundCloud and Spotify artwork.
- **SoundCloud:** when an image is missing, KiZplayer checks the public track page and verifies the track ID.
- **Lyrics:** when no lyrics are found, the cover takes the available space. Click **Search** on the cover frame to look up lyrics manually. The English footer is centered.
- **Replace track:** repeated searches use the original artist and title until you change tracks.

On 1.7.3? Open **Studio → System → Check for updates → Install updates**.

**Windows 10/11 x64:** extract `KiZplayer-1.7.3a-windows-x64.zip` in full and run `KiZplayer.exe`. Try `KiZplayer-DX12.cmd` if the window does not open.

**Linux x86_64:** run `chmod +x KiZplayer-x86_64.AppImage`, then `./KiZplayer-x86_64.AppImage`. Requires glibc 2.35+, X11 or XWayland, OpenGL and ALSA. Without FUSE, add `--appimage-extract-and-run`.
