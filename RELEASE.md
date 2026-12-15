# KiZplayer 1.5.1 · Исправления запуска Windows

* `KiZplayer.exe` больше не требует установленной `VCRUNTIME140.dll`. Библиотеки для встроенного Python поставляются в папке `runtime`.
* Если инициализация OpenGL возвращает ошибку, плеер повторяет запуск через DirectX 12.
* Добавлены сообщение об ошибке и журнал запуска `%LOCALAPPDATA%\KiZplayer\startup.log`.

**Windows 10/11 x64:** выйдите из старой версии через трей. Распакуйте `KiZplayer-1.5.1-windows-x64.zip` целиком в новую папку и запустите `KiZplayer.exe`. Если окно не открылось, запустите `KiZplayer-DX12.cmd` и сообщите код выхода и содержимое журнала, если он появился.

**Linux x86_64:** `chmod +x KiZplayer-x86_64.AppImage`, затем `./KiZplayer-x86_64.AppImage`. Нужны glibc 2.35+, X11 или XWayland, OpenGL и ALSA. Без FUSE добавьте `--appimage-extract-and-run`. Для Telegram нужен `secret-tool`.
