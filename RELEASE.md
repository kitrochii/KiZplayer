# KiZplayer 1.5.7 · Импорт Spotify через Helium

* Плеер автоматически ищет Helium и другие браузеры на Chromium для чтения длинных плейлистов Spotify. Edge не обязателен.
* Если браузер установлен в нестандартной папке, нажмите **Выбрать браузер и повторить**. Для Helium на Windows укажите `chrome.exe` из папки Helium. Путь сохраняется только на этом компьютере.
* Ошибки запуска браузера и модуля импорта теперь отображаются отдельно.

**Windows 10/11 x64:** проверьте обновления в Студии и выйдите через трей после загрузки. Для ручной установки распакуйте `KiZplayer-1.5.7-windows-x64.zip` целиком в новую папку и запустите `KiZplayer.exe`. Если окно не открылось, запустите `KiZplayer-DX12.cmd`.

**Linux x86_64:** `chmod +x KiZplayer-x86_64.AppImage`, затем `./KiZplayer-x86_64.AppImage`. Нужны glibc 2.35+, X11 или XWayland, OpenGL и ALSA. Без FUSE добавьте `--appimage-extract-and-run`. Для Telegram нужен `secret-tool`.
