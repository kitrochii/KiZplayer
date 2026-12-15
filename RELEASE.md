# KiZplayer 1.4.1 · Windows и Linux

* Сердечко и «+» теперь рядом с названием трека и исполнителем. Центральная группа кнопок воспроизведения остаётся симметричной.
* Вместо Google Drive — **Студия → Telegram Cloud**. Синхронизация плейлистов и лайков через закрытую группу в архиве. Рядом со входом описаны права сеанса и способ его отзыва.
* **Вход отключён до [настройки Telegram API](https://github.com/kitrochii/KiZplayer/blob/main/docs/services.md#telegram-cloud)**: в сборке нет `api_id` и `api_hash`. Вход и синхронизация проверены на имитации API, без реального аккаунта.

**Windows x64:** выйдите из старой версии через трей, распакуйте `KiZplayer-1.4.1-windows-x64.zip` целиком и запустите `KiZplayer.exe`.

**Linux x86_64:** `chmod +x KiZplayer-x86_64.AppImage`, затем `./KiZplayer-x86_64.AppImage`. Нужны glibc 2.35+, X11 или XWayland, OpenGL и ALSA. Без FUSE добавьте `--appimage-extract-and-run`. Для Telegram нужен `secret-tool`.
