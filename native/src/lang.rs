use std::sync::atomic::{AtomicBool, Ordering};
static ENGLISH: AtomicBool = AtomicBool::new(false);
pub fn set(enabled: bool) {
    ENGLISH.store(enabled, Ordering::Relaxed)
}
pub fn tr(text: &str) -> &str {
    if !ENGLISH.load(Ordering::Relaxed) {
        return text;
    }
    match text {
        "VK не открыл список треков. Нужна публичная ссылка с ключом доступа." => {
            "VK did not share tracks. Use a public link with an access key."
        }
        "Пиксельное фото" => "Pixel photo",
        "Блочная мозаика" => "Block mosaic",
        "Цветные символы" => "Colored ASCII",
        "Цветные точки" => "Colored dots",
        "Контрастная штриховка" => "Hatching",
        "Эскиз" => "Sketch",
        "Оригинал" => "Original",
        "Плеер" => "Player",
        "Студия" => "Studio",
        "Масштаб" => "Zoom",
        "Поменять панели местами" => "Swap panels",
        "Поиск" => "Search",
        "Эквалайзер"=>"Equalizer",
        "Сброс"=>"Reset",
        "Качество загрузки"=>"Download quality",
        "Лучшее"=>"Best",
        "Для новых загрузок YouTube Music, SoundCloud и Bandcamp."=>"For new YouTube Music, SoundCloud and Bandcamp downloads.",
        "Все каталоги"=>"Multi-search",
        "Сеть и диагностика"=>"Network and diagnostics",
        "Резервный источник"=>"Alternative source",
        "Локальный HTTP-прокси VPN"=>"Local VPN HTTP proxy",
        "Укажите порт HTTP или Mixed из приложения VPN. Оставьте пустым для системных настроек. Расширение браузера не меняет сеть плеера."=>"Enter your VPN app’s HTTP or Mixed port. Leave blank for system settings. Browser extensions don’t route player traffic.",
        "Порт от 1 до 65535"=>"Port must be 1–65535",
        "Искать замену автоматически"=>"Automatically find another source",
        "Проверка временно скачает по одной записи из трёх каталогов."=>"The check temporarily downloads one track from each of three catalogs.",
        "Применить и проверить"=>"Apply and test",
        "Проверяем поиск и загрузку…"=>"Testing search and downloads…",
        "Скопировать отчёт"=>"Copy report",
        "Не удалось загрузить трек"=>"Could not load track",
        "Ошибка TLS: проверьте дату и сертификаты"=>"TLS error: check clock and certificates",
        "Не удалось найти сервер DNS"=>"DNS lookup failed",
        "Нет соединения с прокси"=>"Proxy connection failed",
        "Сервер не ответил вовремя"=>"Server timed out",
        "Сервис ограничил доступ (403)"=>"Service denied access (403)",
        "Слишком много запросов (429)"=>"Too many requests (429)",
        "Ошибка обработки аудио FFmpeg"=>"FFmpeg audio processing failed",
        "Компонент не запускается"=>"Component failed to start",
        "Найти"=>"Search",
        "Заменить трек…"=>"Replace track…",
        "Заменить трек"=>"Replace track",
        "Заменить"=>"Replace",
        "Пропустить"=>"Skip",
        "Искать в SoundCloud"=>"Search SoundCloud",
        "Слушать вперемешку"=>"Shuffle play",
        "Кэшировать всё"=>"Cache all",
        "Кэширование остановлено"=>"Caching stopped",
        "Плейлист в кэше"=>"Playlist cached",
        "Остановка…"=>"Stopping…",
        "Ошибки загрузки"=>"Download errors",
        "Повторить"=>"Retry",
        "Найти другую версию"=>"Find another version",
        "Открыть YouTube Music"=>"Open YouTube Music",
        "YouTube требует входа"=>"YouTube requires sign-in",
        "Откройте трек в браузере и войдите в YouTube. Сеанс браузера не переносится в плеер. Если ошибка повторится, выберите другую запись."=>"Open the track in your browser and sign in to YouTube. Browser sign-in does not carry over to the player. If the error persists, choose another recording.",
        "Плейлисты" => "Playlists",
        "Анимации интерфейса" => "Interface animations",
        "Повтор выключен" => "Repeat off",
        "Повтор плейлиста" => "Repeat playlist",
        "Повтор трека" => "Repeat track",
        "Отключить" => "Disconnect",
        "Открыть файлы…" => "Open files…",
        "Трек или ссылка…" => "Track or link…",
        "Ищем музыку…" => "Searching…",
        "Лайк → Плейлисты → Избранное" => "Like → Playlists → Favorites",
        "Открыть аудиофайлы · Ctrl+O" => "Open audio files · Ctrl+O",
        "Очередь" => "Queue",
        "Мои файлы" => "My files",
        "Избранное" => "Favorites",
        "Переименовать" => "Rename",
        "Удалить плейлист" => "Delete playlist",
        "Открыть файлы" => "Open files",
        "Новый плейлист" => "New playlist",
        "Импорт по ссылке" => "Import from link",
        "Список пуст" => "Nothing here yet",
        "Поиск…" => "Searching…",
        "Ничего не найдено" | "Нет результатов" => "No results",
        "В плейлист…" => "Add to playlist…",
        "В очередь" => "Add to queue",
        "Убрать из избранного" => "Remove from favorites",
        "В избранное" => "Add to favorites",
        "Убрать из списка" => "Remove from list",
        "Открыть трек" => "Open track",
        "Загрузка…" => "Loading…",
        "Добавить в плейлист" => "Add to playlist",
        "Предыдущий" => "Previous",
        "Назад на 5 секунд" => "Back 5 seconds",
        "Вперёд на 5 секунд" => "Forward 5 seconds",
        "Отменить" => "Cancel",
        "Пуск / пауза · Пробел" => "Play / pause · Space",
        "Следующий" => "Next",
        "Перемешать" => "Shuffle",
        "Повтор" => "Repeat",
        "Звук" => "Volume",
        "Полный экран · Esc" => "Fullscreen · Esc",
        "Обложка выглядит не так?" => "Cover looks off?",
        "Сменить стиль" => "Change style",
        "Текст предоставлен" => "Lyrics by",
        "Подписи COVER и LYRICS" => "Show COVER and LYRICS labels",
        "Обложка" => "Cover",
        "Ширина сетки" => "Grid width",
        "Выбрать изображение" => "Choose image",
        "Вернуть обложку" => "Reset cover",
        "Текст" | "Текст песни" | "Тексты" => "Lyrics",
        "По буквам" => "Letters",
        "По словам" => "Words",
        "Целиком" => "Full lines",
        "Слева" => "Left",
        "По центру" => "Center",
        "Справа" => "Right",
        "Размер текста" => "Text size",
        "Открыть LRC / TXT" => "Open LRC / TXT",
        "Весь текст" => "Full lyrics",
        "Автопоиск" => "Auto search",
        "Цвет интерфейса" => "Accent color",
        "Создать плейлист" => "Create playlist",
        "Удалить плейлист?" => "Delete playlist?",
        "Название" => "Name",
        "Сохранить" => "Save",
        "+ Новый плейлист" => "+ New playlist",
        "Удалить" => "Delete",
        "Открыть управление текстом" => "Lyrics controls",
        "Текст не найден · Открыть LRC" => "No lyrics · Open LRC",
        "Ищем текст…" | "Поиск текста…" => "Looking for lyrics…",
        "Нет текста" => "No lyrics",
        "Файл" => "File",
        "На устройстве" => "On device",
        "Локальный файл" => "Local file",
        "Музыка" => "Music",
        "Терминал" => "Terminal",
        "Экспорт видео" => "Video export",
        "Сохранить MP4" => "Save MP4",
        "Видео MP4" => "MP4 video",
        "Готово · MP4 сохранён" => "Done · MP4 saved",
        "Выберите другой файл" => "Choose another file",
        "Превью нельзя экспортировать" => "Previews cannot be exported",
        "Сначала запустите трек для загрузки аудио" => {
            "Play the track first to load audio"
        }
        "Добавьте обложку в Студии" => "Add a cover in Studio",
        "Без текста · добавьте LRC для синхронизации" => {
            "No lyrics · Add LRC for timing"
        }
        "Экспорт отменён" => "Export canceled",
        "Экспорт прерван" => "Export interrupted",
        "Ошибка записи MP4" => "MP4 write error",
        "Ошибка шрифта" => "Font error",
        "Не найден моноширинный шрифт" => "Monospace font not found",
        "Не удалось запустить FFmpeg" => "Could not start FFmpeg",
        "FFmpeg не завершил запись MP4" => "FFmpeg could not finish the MP4",
        "Нет аудио" => "No audio",
        "Неизвестная длина записи" => "Unknown duration",
        "Пустая запись" => "Empty track",
        "Открыть KiZplayer" => "Open KiZplayer",
        "Пуск / пауза" => "Play / pause",
        "Выйти" => "Quit",
        "Пауза" => "Paused",
        "Введите Application ID" => "Enter an Application ID",
        "Ожидание Discord…" => "Waiting for Discord…",
        "Discord отклонил запрос. Проверьте ID." => {
            "Discord rejected the request. Check the ID."
        }
        "Discord подключён" => "Discord connected",
        "Подключение…" => "Connecting…",
        "Создать приложение" => "Create app",
        "Показывать трек в Discord" => "Show current song in Discord",
        "Войти в Telegram"=>"Sign in to Telegram",
        "Автосинхронизация · Архив / KiZplayer Cloud"=>"Auto-sync · Archive / KiZplayer Cloud",
        "Не настроен Telegram API. См. «Настройка»."=>"Telegram API not configured. See Setup.",
        "Войдите в Telegram повторно"=>"Sign in to Telegram again",
        "Синхронизация остановлена: проверьте описание и участников группы."=>"Sync stopped: check group description and members.",
        "Telegram просит повторить позже"=>"Telegram asks you to try again later",
        "Проверьте номер и код страны"=>"Check phone number and country code",
        "Проверьте код или пароль и войдите снова"=>"Check your code or password and sign in again",
        "Код из Telegram"=>"Telegram code",
        "Пароль двухэтапной проверки"=>"Two-step verification password",
        "Продолжить"=>"Continue",
        "+ Номер телефона"=>"+ Phone number",
        "KiZplayer создаст личную группу в архиве. Код и пароль передаются только Telegram и не сохраняются. Сеанс защищён средствами ОС, но даёт доступ ко всему аккаунту. Отозвать: Telegram → Настройки → Устройства."=>"KiZplayer creates a private archived group. Only Telegram handles authentication. Code and password are not saved. The OS protects the session, which grants full account access. Revoke in Telegram → Settings → Devices.",
        "Архив не шифрует данные. Не добавляйте участников в группу."=>"Archiving adds no encryption. Do not add members to the group.",
        "Настройка" => "Setup",
        "Синхронизировать" => "Sync now",
        "Только плейлисты и лайки. Локальные файлы остаются на устройстве." => {
            "Only playlists and likes. Local files stay on this device."
        }
        "Публичный плейлист · Spotify, SoundCloud, Яндекс Музыка, YouTube Music, VK Музыка" => {
            "Public playlist · Spotify, SoundCloud, Yandex Music, YouTube Music, VK Music"
        }
        "Сначала YouTube Music, затем SoundCloud. Доступны только открытые треки." => {
            "YouTube Music first, then SoundCloud. Public tracks only."
        }
        "Сопоставление" => "Matching",
        "Импортировать" => "Import",
        "Пропущено" => "Skipped",
        "Найдено" => "Found",
        "Дождитесь завершения операции" => {
            "Wait for the current operation to finish"
        }
        "Не удалось прочитать плейлист. Проверьте ссылку и открытый доступ." => {
            "Cannot read playlist. Check the link and public access."
        }
        "Импорт завершён" => "Import finished",
        "Ошибка синхронизации" => "Sync failed",
        "Синхронизировано" => "Synced",
        "Вход выполнен"=>"Signed in",
        "Сеанс завершён"=>"Signed out",
        "Не удалось войти в Telegram"=>"Telegram sign-in failed",
        "Библиотека изменилась. Повторите синхронизацию." => {
            "Library changed. Sync again."
        }
        "Не удалось сохранить медиатеку" => "Could not save library",
        "Нет устройства воспроизведения" => "No playback device",
        "Нужен файл UTF-8" => "Expected a UTF-8 file",
        "Сначала запустите трек" => "Play a track first",
        "Файл не найден" => "File not found",
        "Формат аудио не поддерживается" | "Формат записи не поддерживается" => {
            "Unsupported audio format"
        }
        "Deezer · превью" => "Deezer · preview",
        "iTunes · превью" => "iTunes · preview",
        "Превью · без синхронизации" => "Preview · no lyrics sync",
        "Превью недоступно" => "Preview unavailable",
        "Нет превью в вашем регионе" => "No preview in your region",
        "Нет связи с LRCLIB" => "Cannot reach LRCLIB",
        "Для превью нужен FFmpeg" => "Previews require FFmpeg",
        "Для YouTube нужен Python 3.12" => "YouTube requires Python 3.12",
        "Каталог недоступен" => "Catalog unavailable",
        "Не удалось прочитать каталог" => "Could not read catalog",
        "Некорректный ответ Audius" => "Invalid Audius response",
        "Audius не ответил" => "Audius did not respond",
        "YouTube Music не ответил" => "YouTube Music did not respond",
        "YouTube требует входа для этой записи." => {
            "YouTube requires sign-in for this track."
        }
        "YouTube не отдал аудиодорожку." => "YouTube did not return audio.",
        "SoundCloud: запись или поиск недоступны" => {
            "SoundCloud: track or search unavailable"
        }
        "Адаптер музыки не ответил. Проверьте папку runtime." => {
            "Music adapter unavailable. Check the runtime folder."
        }
        "Ошибка поиска SoundCloud" => "SoundCloud search failed",
        "Ошибка поиска YouTube Music" => "YouTube Music search failed",
        "Загрузка прервана" => "Download interrupted",
        "Источник: трек недоступен" => "Track unavailable",
        "Нет доступа к кэшу" => "Cache inaccessible",
        "Ошибка кэша" => "Cache error",
        "Ошибка записи" => "Write error",
        "Не удалось создать файл" => "Could not create file",
        "Неподходящий размер трека" => "Invalid track size",
        _ => text,
    }
}
