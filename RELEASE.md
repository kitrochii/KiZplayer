# KiZplayer 1.3 · Windows и Linux

* Лайки по сердечку → **Плейлисты → Избранное**.
* Импорт публичных плейлистов по ссылке с предварительным просмотром и поиском в YouTube Music и SoundCloud. Некоторые сервисы ограничивают выдачу без авторизации.
* **Студия**: Discord Rich Presence и двусторонняя синхронизация с Google Drive по кнопке. Нужны собственные Discord Application ID и Google Desktop OAuth JSON. [Инструкция](https://github.com/kitrochii/KiZplayer/blob/main/docs/services.md).
* Повторное нажатие на активную вкладку оставляет только терминал. Подписи рамок можно отключить и в плеере, и в MP4.
* RU / EN в правом нижнем углу. Масштаб: Ctrl + колёсико, Ctrl + плюс/минус, Ctrl + 0.

**Windows x64:** распакуйте `KiZplayer-1.3.0-windows-x64.zip` целиком и запустите `KiZplayer.exe`. Для обновления сначала выберите «Выйти» в трее старого плеера.

**Linux x86_64:** `chmod +x KiZplayer-x86_64.AppImage`, затем `./KiZplayer-x86_64.AppImage`. Нужны glibc 2.35+, X11 или XWayland, OpenGL и ALSA. Без FUSE добавьте `--appimage-extract-and-run`. Для Google Drive нужен `secret-tool`.
