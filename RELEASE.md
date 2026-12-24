# KiZplayer 1.7.2 · Studio, panel sizing and track previews

[Русский](https://github.com/kitrochii/KiZplayer/blob/v1.7.2/docs/release.ru.md) · [Setup guide](https://github.com/kitrochii/KiZplayer/blob/v1.7.2/README.md)

- **Studio** now has six tabs. Find themes under **Style**, network diagnostics under **Services**, and updates and panel presets under **System**.
- **Panels:** drag the divider to see both widths. It snaps to the center. Double-click to restore automatic sizing. Wide artwork panels can show lyrics beside the cover.
- **Replace track:** press Play to hear up to 15 seconds of a local file or an exact cached recording. The main track pauses and resumes in place. Click the row to confirm. An arrow opens the source when the recording is missing. Local file choices stay on this device.
- **Queue:** failed preloads get a fresh attempt at playback. The player limits simultaneous transfers for each track and briefly reuses search results across attempts.

Already installed? Open **Studio → Check for updates → Install updates**.

**Windows 10/11 x64:** extract `KiZplayer-1.7.2-windows-x64.zip` in full and run `KiZplayer.exe`. Try `KiZplayer-DX12.cmd` if the window does not open.

**Linux x86_64:** run `chmod +x KiZplayer-x86_64.AppImage`, then `./KiZplayer-x86_64.AppImage`. Requires glibc 2.35+, X11 or XWayland, OpenGL and ALSA. Without FUSE, add `--appimage-extract-and-run`.
