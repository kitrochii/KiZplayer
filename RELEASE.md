# KiZplayer 1.2 · Windows и Linux

Крестик сворачивает плеер в системный трей. Музыка и экспорт продолжаются. Левый щелчок возвращает окно, правый открывает меню **Открыть KiZplayer / Пуск / пауза / Выйти**. Если трей недоступен, крестик закрывает приложение.

**Windows x64:** распакуйте `KiZplayer-1.2.0-windows-x64.zip` целиком и запустите `KiZplayer.exe`.

**Linux x86_64:** скачайте `KiZplayer-x86_64.AppImage` и выполните в папке загрузки:

```sh
chmod +x KiZplayer-x86_64.AppImage
./KiZplayer-x86_64.AppImage
```

Нужны glibc 2.35+, X11 или XWayland, OpenGL и ALSA. Без FUSE добавьте аргумент `--appimage-extract-and-run`. Для трея нужен StatusNotifierItem, для управления внешними плеерами по MPRIS — `playerctl`.

Python и FFmpeg включены в обе сборки. Контрольные суммы — `SHA256SUMS.txt`.
