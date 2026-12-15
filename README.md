# KiZplayer

**Музыкальный плеер для Windows и Linux с пиксельной обложкой и текстом в стиле терминала.** Строки печатаются в такт песне, а под ними — 48 полос спектра, рассчитанных по аудиосигналу.

[**Windows x64 · ZIP**](https://github.com/kitrochii/KiZplayer/releases/latest/download/KiZplayer-1.4.1-windows-x64.zip) · [**Linux x86_64 · AppImage**](https://github.com/kitrochii/KiZplayer/releases/latest/download/KiZplayer-x86_64.AppImage) · [Релизы](https://github.com/kitrochii/KiZplayer/releases) · [Telegram](https://t.me/foreverkitrochii)

![KiZplayer — greyrock, фобии](docs/player.png)

## Запуск

**Windows:** распакуйте ZIP целиком и откройте `KiZplayer.exe`.

**Linux x86_64:** скачайте AppImage, откройте терминал в папке загрузки и выполните:

```sh
chmod +x KiZplayer-x86_64.AppImage
./KiZplayer-x86_64.AppImage
```

Сборка рассчитана на системы с glibc 2.35 или новее, X11 или XWayland, OpenGL и ALSA. Если нет FUSE, запустите `./KiZplayer-x86_64.AppImage --appimage-extract-and-run`.

**Крестик** прячет окно в системный трей. Воспроизведение и экспорт продолжаются. Щелчок по значку возвращает окно, правая кнопка открывает меню с паузой и выходом. В Linux нужен StatusNotifierItem (в GNOME — расширение AppIndicator). Если трей недоступен, крестик завершает работу.

Первую запись **First Light** плеер синтезирует локально. Для прослушивания собственных файлов перетащите их в окно или нажмите `Ctrl+O`.

## Поиск и библиотека

Выберите сервис слева от строки поиска, введите запрос и нажмите `Enter`. Сердечко рядом с песней и в панели управления сохраняет трек в **Плейлисты → Избранное**. Правая кнопка мыши открывает меню плейлистов и очереди.

**Плейлисты → Импорт по ссылке** читает доступные публично треки из Spotify, SoundCloud, Яндекс Музыки, YouTube Music и VK Музыки. Проверьте найденные песни перед созданием плейлиста. Подробнее: [импорт, Discord RPC и Telegram](docs/services.md).

Повторный клик по активной вкладке «Плеер» или «Студия» оставляет по центру терминал с панелью воспроизведения. Нажмите вкладку ещё раз, чтобы вернуть панели. Кнопка **EN / RU** справа внизу меняет язык. `Ctrl` + колёсико или `Ctrl` + `+` / `−` меняют масштаб, `Ctrl+0` возвращает автоматический размер.

Кнопка повтора переключает режимы: серые стрелки — остановка в конце очереди, цветные стрелки — повтор всей очереди, стрелки с «1» — повтор текущей песни. Перемешивание проходит всю очередь до начала нового круга.

| Источник | Что доступно |
| --- | --- |
| YouTube Music | Поиск песен, ссылки на треки и публичные плейлисты, синхронные тексты |
| SoundCloud | Поиск и воспроизведение доступных публичных записей |
| Audius | Поиск и воспроизведение открытых треков |
| Deezer, iTunes | Каталог и аудиопревью, а не полные записи |
| Локальные файлы | MP3, WAV, FLAC, M4A, OGG, AAC |

Поиск по открытым каталогам работает без аккаунта. Доступ к отдельным записям может ограничить сам сервис.

## Студия

* Отключите подписи COVER и LYRICS, чтобы оставить непрерывные рамки в окне и на видео.
* «Анимации интерфейса» включают плавное переключение вкладок, движение терминала и отклик сердечек.
* Discord RPC и синхронизация через закрытую группу Telegram включаются отдельно. В сборке 1.4.1 для входа в Telegram нужна [настройка API приложения](docs/services.md#telegram-cloud).

* Нажмите на обложку, чтобы сменить стиль. В Студии доступны пиксели, мозаика, цветные символы, точки, штриховка, эскиз и оригинал.
* Выберите вывод по буквам, словам или строкам. Тексты загружаются из YouTube Music и LRCLIB. Можно открыть свой UTF-8 `LRC` или `TXT`. Одноимённый LRC рядом с локальным файлом подхватывается автоматически.
* Нажмите на строку для перемотки или на спектр для просмотра полного текста.
* **Экспорт видео** создаёт MP4 с обложкой, курсором, спектром и звуком. Форматы: терминал 720×1080, 4:5, 9:16, 1:1. Кодеки: H.264 и AAC, 24 кадра/с. Для точной синхронизации нужен текст с таймкодами. Для TXT время распределяется равномерно.
* Экспорт работает с локальными файлами и полностью загруженными записями. Превью не экспортируются.

`Пробел` — пуск/пауза · `←` / `→` — 5 секунд · `Ctrl+F` — поиск · `Esc` — выйти из полноэкранного режима.

Плейлисты и настройки находятся в `native.json`, кэш аудио — в подпапке `Music`. Каталог данных: `%LOCALAPPDATA%\KiZplayer` в Windows, `${XDG_DATA_HOME:-~/.local/share}/KiZplayer` в Linux.

## Сборка

### Linux

Установите Rust stable через rustup. Для Ubuntu 22.04 и новее:

```sh
sudo apt install build-essential pkg-config libasound2-dev libgl1-mesa-dev fonts-dejavu-core python3-pip python3-venv imagemagick curl
cargo test --locked --release --manifest-path native/Cargo.toml
bash packaging/linux.sh
```

Результат — `dist/KiZplayer-x86_64.AppImage`. Внутри находятся Python, адаптеры, FFmpeg и шрифты. [GitHub Actions](https://github.com/kitrochii/KiZplayer/actions/workflows/linux.yml) собирает AppImage и проверяет запуск окна в Xvfb.

Для запуска из исходников без упаковки: установите FFmpeg, создайте виртуальное окружение Python 3.12, активируйте его, выполните `pip install -r packaging/requirements.txt` и `cargo run --release --manifest-path native/Cargo.toml`.

### Windows

Windows x64, Rust stable MSVC, Visual Studio Build Tools с C++ и Windows SDK, Python 3.12 x64. Выполните из корня проекта в PowerShell:

```powershell
.\native\build.ps1
python .\packaging\portable.py
```

Готовая сборка: `dist\KiZplayer\KiZplayer.exe`, архив — рядом с папкой. Для упаковки нужен интернет. Скрипт скачивает CPython Embedded, зависимости и FFmpeg, проверяет контрольные суммы бинарных компонентов. При изменении только исходников повторите сборку и используйте `python .\packaging\portable.py --reuse`.

```powershell
.\native\build.ps1 -CargoArgs @('test','--release')
```

`native/src/` — интерфейс egui, звук rodio, FFT, каталог, хранение и рендер кадров. `native/youtube.py`, `live.py` и `music_cache.py` — вызываемые по запросу адаптеры. Нативное приложение не запускает HTTP-сервер. [Сторонние компоненты](packaging/NOTICE.txt).

Визуальная идея — [ZergonPlayer](https://player.zergon.win/) от [@NaixZergon](https://t.me/NaixZergon). На скриншоте играет **greyrock — фобии**. Аудиозапись в дистрибутив не входит.
