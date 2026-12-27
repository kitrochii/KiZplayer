use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, AtomicU16, Ordering},
    time::Duration,
};

pub type Res<T> = Result<T, String>;
pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a", "aac"];
pub const SOURCES: [&str; 7] = [
    "YouTube Music",
    "Audius",
    "SoundCloud",
    "Deezer",
    "iTunes",
    "Bandcamp",
    "Все каталоги",
];
pub const ALL: usize = 6;
static PROXY: AtomicU16 = AtomicU16::new(0);
static DIRECT: AtomicBool = AtomicBool::new(false);
static FALLBACK: AtomicBool = AtomicBool::new(true);
pub fn network(port: u16, fallback: bool, direct: bool) {
    PROXY.store(port, Ordering::Relaxed);
    DIRECT.store(direct, Ordering::Relaxed);
    FALLBACK.store(fallback, Ordering::Relaxed);
}
pub fn music_command() -> Command {
    let mut cmd = python();
    cmd.env("KIZ_HTTP_PORT", PROXY.load(Ordering::Relaxed).to_string());
    if DIRECT.load(Ordering::Relaxed) {
        cmd.env("KIZ_HTTP_PORT", "direct");
    }
    // A launcher or IDE may supply options meant for its own runtimes.
    cmd.current_dir(root())
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .env_remove("PYTHONHOME")
        .env_remove("PYTHONPATH");
    cmd
}
pub fn root() -> PathBuf {
    let path = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    if cfg!(test) || cfg!(debug_assertions) || path.ends_with("target/release") {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .into()
    } else {
        path
    }
}
pub fn data() -> PathBuf {
    #[cfg(windows)]
    let p = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(std::env::temp_dir)
        .join("KiZplayer");
    #[cfg(not(windows))]
    let p = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
        })
        .join("KiZplayer");
    let _ = fs::create_dir_all(&p);
    p
}
fn tool_command(relative: &str, fallback: &str) -> Command {
    let exe = root().join(relative);
    let mut cmd = Command::new(if exe.is_file() { exe } else { fallback.into() });
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x08000000);
    cmd.env("KIZ_DATA", data());
    cmd
}
pub fn encoder() -> Command {
    if cfg!(windows) {
        tool_command("tools/ffmpeg.exe", "ffmpeg.exe")
    } else {
        tool_command("tools/ffmpeg", "ffmpeg")
    }
}

#[derive(Default, Serialize, Deserialize, Debug, Clone)]
#[serde(default)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub image: String,
    pub source: String,
    pub duration: u64,
    pub url: String,
}
impl Track {
    pub fn link(&self) -> Option<String> {
        let id = self.safe_id();
        Some(match self.source.as_str(){
            "yt"=>format!("https://music.youtube.com/watch?v={id}"),
            "sp" if id.len()==22=>format!("https://open.spotify.com/track/{id}"),
            "bc" if self.url.strip_prefix("https://").and_then(|v|v.split_once('/')).is_some_and(|(host,path)|host.ends_with(".bandcamp.com") && host.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'.'|b'-')) && path.starts_with("track/"))=>self.url.clone(),
            "it"=>format!("https://music.apple.com/song/{id}"),
            "dz"=>format!("https://www.deezer.com/track/{id}"),
            "sc" if self.url.starts_with("https://soundcloud.com/")=>self.url.clone(),
            "sc"=>format!("https://w.soundcloud.com/player/?url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F{id}"),
            "au" if self.url.starts_with("https://audius.co/")=>self.url.clone(),
            "au"=>format!("https://audius.co/tracks/{id}"),
            _=>return None
        })
    }
    pub fn key(&self) -> String {
        format!("{}:{}", self.source, self.id)
    }
    pub fn same(&self, t: &Self) -> bool {
        self.source == t.source && self.id == t.id
    }
    pub fn origin(&self) -> &str {
        match self.source.as_str() {
            "yt" => "YouTube Music",
            "sp" => "Spotify",
            "au" => "Audius",
            "sc" => "SoundCloud",
            "bc" => "Bandcamp",
            "dz" => "Deezer · превью",
            "it" => "iTunes · превью",
            "demo" => "KiZplayer",
            _ => "На устройстве",
        }
    }
    pub fn demo() -> Self {
        if !root().join("web/api/media/Barry_Dylan.m4a").is_file() {
            return Self {
                id: "first-light".into(),
                title: "First Light".into(),
                artist: "KiZplayer".into(),
                source: "demo".into(),
                duration: 24,
                ..Default::default()
            };
        }
        Self {
            id: "thIdYTuAr0M".into(),
            source: "yt".into(),
            title: "Barry Dylan".into(),
            artist: "Sqwore".into(),
            duration: 92,
            ..Default::default()
        }
    }
    pub fn local(path: PathBuf) -> Self {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let (artist, title) = name.split_once(" - ").unwrap_or(("Локальный файл", &name));
        let image = ["jpg", "png", "webp", "jpeg"]
            .iter()
            .map(|ext| path.with_extension(ext))
            .find(|p| p.exists())
            .unwrap_or_default();
        Self {
            id: path.to_string_lossy().into(),
            title: title.into(),
            artist: artist.into(),
            source: "file".into(),
            image: image.to_string_lossy().into(),
            duration: 0,
            url: String::new(),
        }
    }
    pub fn safe_id(&self) -> String {
        self.id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(64)
            .collect()
    }
    pub fn preview_file(&self) -> Option<PathBuf> {
        self.cached().filter(|p| match self.source.as_str() {
            "it" | "dz" | "file" | "demo" => p.is_file(),
            _ => recording_id(p).as_deref() == Some(self.key().as_str()),
        })
    }
    pub fn cached(&self) -> Option<PathBuf> {
        if self.source == "file" {
            return Some(PathBuf::from(&self.id));
        }
        if self.source == "yt"
            && self.id == "thIdYTuAr0M"
            && root().join("web/api/media/Barry_Dylan.m4a").is_file()
        {
            return Some(root().join("web/api/media/Barry_Dylan.m4a"));
        }
        let p = data().join("Music");
        if matches!(self.source.as_str(), "sc" | "yt" | "bc" | "sp") {
            let stem = if self.source == "yt" {
                self.safe_id()
            } else {
                format!("{}-{}", self.source, self.safe_id())
            };
            let direct = ["m4a", "mp3"]
                .iter()
                .map(|ext| p.join(format!("{stem}.{ext}")))
                .find(|p| p.metadata().is_ok_and(|m| m.is_file() && m.len() > 0));
            if direct.is_some() || (self.source != "sp" && !FALLBACK.load(Ordering::Relaxed)) {
                return direct;
            }
            let alt = fs::read_to_string(self.alt_file()).ok()?;
            if !alt
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
                || !(alt.ends_with(".mp3") || alt.ends_with(".m4a"))
            {
                return None;
            }
            let path = p.join(alt);
            return path
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
                .then_some(path);
        }
        let file = if self.source == "demo" {
            p.join("first-light.wav")
        } else if self.source == "it" || self.source == "dz" {
            p.join(format!("{}-{}.preview.wav", self.source, self.safe_id()))
        } else if self.source == "au" {
            p.join(format!("au-{}.mp3", self.safe_id()))
        } else {
            p.join(format!("{}.m4a", self.safe_id()))
        };
        file.is_file().then_some(file)
    }
    fn alt_file(&self) -> PathBuf {
        data()
            .join("Music")
            .join(format!("{}-{}.alt", self.source, self.safe_id()))
    }
}
pub fn audio_origin(path: &Path) -> &'static str {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if name.starts_with("sc-") {
        "SoundCloud"
    } else if name.starts_with("au-") {
        "Audius"
    } else if name.starts_with("bc-") {
        "Bandcamp"
    } else {
        "YouTube Music"
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct List {
    pub name: String,
    pub tracks: Vec<Track>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    Off,
    All,
    One,
}
impl Repeat {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
    fn read<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match Value::deserialize(d)? {
            Value::Bool(true) => Ok(Self::One),
            Value::Bool(false) => Ok(Self::Off),
            v => serde_json::from_value(v).map_err(serde::de::Error::custom),
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct CustomTheme {
    pub name: String,
    pub background: [u8; 3],
    pub text: [u8; 3],
    pub accent: [u8; 3],
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub theme: usize,
    pub themes: Vec<CustomTheme>,
    pub auto_update: bool,
    pub proxy_port: u16,
    pub direct: bool,
    pub fallback: bool,
    pub browser_fallback: bool,
    pub eq: [i8; 5],
    pub eq_presets: std::collections::BTreeMap<String, [i8; 5]>,
    pub active_preset: Option<String>,
    pub adaptive_lyrics: bool,
    pub quality: u8,
    pub animations: bool,
    pub english: bool,
    pub zoom: f32,
    #[serde(default)]
    pub cover_share: f32,
    pub captions: bool,
    pub hide_lyrics: bool,
    pub adaptive_export: bool,
    pub discord: bool,
    pub discord_id: String,
    pub lists: Vec<List>,
    pub liked: Vec<Track>,
    pub replacements: std::collections::BTreeMap<String, Track>,
    // Device-only overrides must never enter the cloud snapshot.
    pub local_choices: std::collections::BTreeMap<String, Track>,
    pub recordings: std::collections::BTreeMap<String, String>,
    pub files: Vec<Track>,
    pub recent: Vec<Track>,
    pub last: Track,
    pub volume: f32,
    pub reveal: usize,
    pub density: u32,
    pub align: usize,
    pub flip: bool,
    pub art: usize,
    pub source: usize,
    pub shuffle: bool,
    #[serde(deserialize_with = "Repeat::read")]
    pub repeat: Repeat,
    pub tint: usize,
    pub scale: f32,
    pub custom_text: std::collections::HashMap<String, PathBuf>,
    pub custom_art: std::collections::HashMap<String, PathBuf>,
}
impl Default for Library {
    fn default() -> Self {
        Self {
            english: false,
            auto_update: true,
            proxy_port: 0,
            direct: false,
            fallback: true,
            browser_fallback: false,
            eq: [0; 5],
            eq_presets: Default::default(),
            active_preset: None,
            adaptive_lyrics: false,
            quality: 0,
            zoom: 1.,
            cover_share: 0.,
            captions: true,
            hide_lyrics: false,
            adaptive_export: false,
            animations: true,
            discord: false,
            discord_id: String::new(),
            lists: vec![],
            liked: vec![],
            replacements: Default::default(),
            local_choices: Default::default(),
            recordings: Default::default(),
            files: vec![],
            recent: vec![],
            last: Track::demo(),
            volume: 0.6,
            reveal: 0,
            density: 54,
            align: 1,
            flip: false,
            art: 0,
            source: ALL,
            shuffle: false,
            repeat: Repeat::Off,
            tint: 0,
            theme: 0,
            themes: vec![],
            scale: 1.0,
            custom_text: Default::default(),
            custom_art: Default::default(),
        }
    }
}
impl Library {
    pub fn recording(&self, t: &Track) -> String {
        // A manual target must get the first attempt, even if an automatic
        // match for that target already exists on this device.
        if matches!(t.source.as_str(), "yt" | "sc" | "bc")
            && self.replacements.values().any(|chosen| chosen.same(t))
        {
            return t.key();
        }
        self.recordings.get(&t.key()).cloned().unwrap_or_default()
    }
    pub fn remember_audio(&mut self, t: &Track, path: &Path) -> bool {
        if !matches!(t.source.as_str(), "yt" | "sp" | "bc" | "sc")
            || path.parent() != Some(data().join("Music").as_path())
        {
            return false;
        }
        let Some(target) = recording_id(path) else {
            return false;
        };
        let key = t.key();
        if key == target {
            return self.recordings.remove(&key).is_some();
        }
        if self.recordings.get(&key) == Some(&target) {
            return false;
        }
        self.recordings.insert(key, target);
        true
    }
    pub fn selected<'a>(&'a self, original: &'a Track) -> &'a Track {
        if !self.local_choices.is_empty() {
            if let Some(local) = self.local_choices.get(&original.key()) {
                return local;
            }
        }
        if self.replacements.is_empty() {
            return original;
        }
        self.replacements.get(&original.key()).unwrap_or(original)
    }
    pub fn remember(&mut self, original: &Track, chosen: Track) {
        if chosen.source == "file" && !matches!(original.source.as_str(), "file" | "win" | "demo") {
            self.local_choices.insert(original.key(), chosen);
            return;
        }
        self.local_choices.remove(&original.key());
        if original.same(&chosen) {
            self.replacements.remove(&original.key());
        } else if matches!(
            original.source.as_str(),
            "yt" | "sp" | "sc" | "bc" | "au" | "it" | "dz"
        ) && matches!(
            chosen.source.as_str(),
            "yt" | "sp" | "sc" | "bc" | "au" | "it" | "dz"
        ) {
            self.replacements.insert(original.key(), chosen);
        }
    }
    pub fn read() -> Self {
        fs::read(data().join("native.json"))
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> std::io::Result<()> {
        let tmp = data().join("native.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, data().join("native.json"))
    }
}

fn recording_id(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    if !matches!(path.extension()?.to_str()?, "mp3" | "m4a")
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    match stem.split_once('-') {
        Some((service @ ("sc" | "au" | "bc"), id)) if !id.is_empty() && id.len() <= 64 => {
            Some(format!("{service}:{id}"))
        }
        _ if stem.len() == 11 => Some(format!("yt:{stem}")),
        _ => None,
    }
}
// Older versions kept successful alternate IDs only in Music/*.alt.
pub fn saved_recordings(keys: Vec<String>) -> Vec<(String, String)> {
    let music = data().join("Music");
    let Ok(files) = fs::read_dir(&music) else {
        return vec![];
    };
    let aliases: std::collections::HashSet<_> = files
        .flatten()
        .filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            name.ends_with(".alt").then_some(name)
        })
        .collect();
    keys.into_iter()
        .filter_map(|key| {
            let (source, id) = key.split_once(':')?;
            if !matches!(source, "yt" | "sc" | "bc" | "sp")
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            {
                return None;
            }
            let alias = format!("{source}-{id}.alt");
            if !aliases.contains(&alias) {
                return None;
            }
            let name = fs::read_to_string(music.join(alias)).ok()?;
            let path = Path::new(&name);
            if path.file_name()?.to_str()? != name {
                return None;
            }
            let target = recording_id(path)?;
            (target != key).then_some((key, target))
        })
        .collect()
}

pub fn suggestions() -> Vec<Track> {
    let mut tracks = vec![Track::demo()];
    for (id, title, artist, duration, img) in [
        (
            "93v00",
            "Star Hunter (Cinematic Synthwave)",
            "Blythelyبب",
            292,
            "QmaLjEpuk3ZkjrSn79oS5qYnYPKLMFSpocrZJBsTnMCTtC",
        ),
        (
            "zZpdO",
            "Synthwave",
            "Composer Squad",
            197,
            "Qmc89Bm7K16b9QQ6sAX1KXqPxcWb6jq79pJdcuidRaSkC9",
        ),
        (
            "YZv07",
            "Lofi",
            "sorrydeath",
            45,
            "QmduXD5yvSViKbYUDf8xXFcGxjp8dnuWcfsx2HvXT213qs",
        ),
    ] {
        tracks.push(Track {
            id: id.into(),
            source: "au".into(),
            title: title.into(),
            artist: artist.into(),
            duration,
            image: format!("https://v.monophonic.digital/content/{img}/480x480.jpg"),
            url: String::new(),
        })
    }
    tracks
}
pub fn python() -> Command {
    if cfg!(windows) {
        tool_command("runtime/python.exe", "python.exe")
    } else {
        tool_command("runtime/bin/python3", "python3")
    }
}
pub fn explanation(code: &str) -> &'static str {
    match code {
        "OK" => "OK",
        "direct" => "Без системного прокси",
        "system" => "Системная сеть",
        "manual-proxy" => "Прокси плеера",
        "system-proxy" => "Обнаружен системный прокси",
        "login" => "YouTube требует входа для этой записи.",
        "tls" => "Сбой соединения TLS. Проверьте сеть и прокси.",
        "tls-reset" => "TLS: соединение оборвалось. Проверьте фильтрацию HTTPS и сеть.",
        "tls-protocol" => "TLS: неверный протокол. Проверьте порт HTTP/Mixed в настройках сети.",
        "tls-host" => "TLS: сертификат выдан другому сайту. Проверьте DNS и прокси.",
        "tls-date" => "TLS: сертификат вне срока действия. Проверьте дату и время.",
        "tls-trust" => {
            "TLS: сертификат не подтверждён. Проверьте корневые сертификаты и HTTPS-фильтрацию."
        }
        "dns" => "Не удалось найти сервер DNS",
        "proxy" => "Нет соединения с прокси",
        "timeout" => "Сервер не ответил вовремя",
        "403" => "Сервис ограничил доступ (403)",
        "429" => "Слишком много запросов (429)",
        "disk" => "Нет доступа к кэшу",
        "ffmpeg" => "Ошибка обработки аудио FFmpeg",
        "empty" => "Ничего не найдено",
        "missing" => "Компонент не запускается",
        _ => "Источник: трек недоступен",
    }
}
pub fn probe() -> Res<Vec<(String, String)>> {
    let report = yt(&["probe", "test"])?;
    Ok(report
        .as_object()
        .ok_or("Каталог недоступен")?
        .iter()
        .map(|(name, code)| {
            (
                match name.split_once(':') {
                    Some(("search", service)) => {
                        format!("{} · {service}", crate::lang::tr("Поиск"))
                    }
                    Some(("audio", service)) => format!("{} · {service}", crate::lang::tr("Аудио")),
                    _ => name.clone(),
                },
                explanation(code.as_str().unwrap_or_default()).to_string(),
            )
        })
        .collect())
}
pub(crate) fn yt(args: &[&str]) -> Res<Value> {
    adapter(args, |_| {})
}
fn adapter(args: &[&str], mut partial: impl FnMut(Vec<Track>)) -> Res<Value> {
    let mut command = music_command();
    command
        .args(["-B", "-X", "utf8"])
        .arg(root().join("native/youtube.py"))
        .args(args);
    let launch_error = "Не удалось запустить модуль поиска. Проверьте папку runtime.";
    if matches!(args[0], "resolve" | "combined-live") {
        // Python flushes the winning path before other provider requests have
        // unwound. Reap the adapter separately so slow sockets don't delay play.
        use std::{
            io::{BufRead, BufReader},
            process::Stdio,
        };
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| launch_error)?;
        let reader = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        for line in reader.lines().map_while(Result::ok) {
            if let Ok(value) = serde_json::from_str::<Value>(&line) {
                if let Some(code) = value["error"].as_str() {
                    return Err(explanation(code).into());
                }
                if let Some(rows) = value.get("partial") {
                    if let Ok(rows) = serde_json::from_value(rows.clone()) {
                        partial(rows)
                    }
                } else if value.is_string() || value.is_array() {
                    return Ok(value);
                }
            }
        }
        return Err("Адаптер музыки не ответил. Проверьте папку runtime.".into());
    }
    let out = command.output().map_err(|_| launch_error)?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(
            if err.contains("ModuleNotFoundError") || err.contains("ImportError") {
                "Не хватает компонентов поиска. Распакуйте сборку целиком."
            } else {
                "Адаптер музыки не ответил. Проверьте папку runtime."
            }
            .into(),
        );
    }
    let v: Value = serde_json::from_slice(
        out.stdout
            .split(|b| *b == b'\n')
            .rev()
            .find(|s| !s.is_empty())
            .unwrap_or_default(),
    )
    .map_err(|_| "Адаптер музыки не ответил. Проверьте папку runtime.")?;
    if let Some(msg) = v["error"].as_str() {
        return Err(if msg != "unavailable" {
            explanation(msg).into()
        } else if matches!(args[0], "lyrics" | "lyric-search") {
            "Нет связи с LRCLIB".into()
        } else if args[0].starts_with("sc-") {
            "SoundCloud: запись или поиск недоступны".into()
        } else if matches!(args[0], "combined" | "bandcamp") {
            "Каталог недоступен".into()
        } else {
            "YouTube Music не ответил".into()
        });
    }
    Ok(v)
}
fn get(url: &str) -> ureq::Request {
    ureq::get(url)
        .timeout(Duration::from_secs(35))
        .set("User-Agent", "KiZplayer/1.0")
}
fn val(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}
pub fn combined(q: &str, exclude: &str, partial: impl FnMut(Vec<Track>)) -> Res<Vec<Track>> {
    serde_json::from_value(adapter(&["combined-live", q, exclude], partial)?)
        .map_err(|_| "Не удалось прочитать каталог".into())
}
pub fn search(q: &str, source: usize) -> Res<Vec<Track>> {
    let q = q.trim();
    if q.starts_with("spotify:track:")
        || q.starts_with("https://open.spotify.com/") && q.contains("/track/")
    {
        return serde_json::from_value(yt(&["spotify-track", q])?)
            .map_err(|_| "Не удалось прочитать каталог".into());
    }
    if source == ALL || source == 5 {
        return serde_json::from_value(yt(&[
            if source == ALL {
                "combined"
            } else {
                "bandcamp"
            },
            q,
        ])?)
        .map_err(|_| "Не удалось прочитать каталог".into());
    }
    if source == 2 {
        return serde_json::from_value(yt(&["sc-search", q])?)
            .map_err(|_| "Ошибка поиска SoundCloud".into());
    }
    if matches!(source, 3 | 4) {
        let apple = source == 4;
        let req = if apple {
            get("https://itunes.apple.com/search")
                .query("entity", "song")
                .query("term", q)
        } else {
            get("https://api.deezer.com/search").query("q", q)
        };
        let v: Value = req
            .query("limit", "100")
            .call()
            .map_err(|_| "Каталог недоступен")?
            .into_json()
            .map_err(|_| "Не удалось прочитать каталог")?;
        let rows = v[if apple { "results" } else { "data" }]
            .as_array()
            .ok_or("Каталог недоступен")?;
        return Ok(rows
            .iter()
            .filter_map(|s| {
                let (id, artist, title, image, src, preview) = if apple {
                    (
                        s["trackId"].as_u64()?,
                        val(&s["artistName"]),
                        val(&s["trackName"]),
                        val(&s["artworkUrl100"]).replace("100x100bb", "500x500bb"),
                        "it",
                        val(&s["previewUrl"]),
                    )
                } else {
                    (
                        s["id"].as_u64()?,
                        val(&s["artist"]["name"]),
                        val(&s["title"]),
                        val(&s["album"]["cover_big"]),
                        "dz",
                        val(&s["preview"]),
                    )
                };
                preview.starts_with("https://").then(|| Track {
                    id: id.to_string(),
                    source: src.into(),
                    artist,
                    title,
                    image,
                    duration: 30,
                    url: String::new(),
                })
            })
            .collect());
    }
    if source == 0 {
        return serde_json::from_value(yt(&["search", q])?)
            .map_err(|_| "Ошибка поиска YouTube Music".into());
    }
    let v: Value = get("https://api.audius.co/v1/tracks/search")
        .query("query", q)
        .query("limit", "32")
        .call()
        .map_err(|_| "Audius не ответил")?
        .into_json()
        .map_err(|_| "Некорректный ответ Audius")?;
    Ok(v["data"]
        .as_array()
        .ok_or("Нет результатов")?
        .iter()
        .filter(|s| s["is_streamable"] == true && s["is_stream_gated"] != true)
        .map(|s| Track {
            id: val(&s["id"]),
            title: val(&s["title"]),
            artist: val(&s["user"]["name"]),
            source: "au".into(),
            duration: s["duration"].as_u64().unwrap_or(0),
            image: val(&s["artwork"]["480x480"]),
            url: format!("https://audius.co{}", val(&s["permalink"])),
        })
        .collect())
}
#[cfg(test)]
pub fn audio(t: &Track) -> Res<PathBuf> {
    download(t, 0, "")
}
pub fn download(t: &Track, quality: u8, recording: &str) -> Res<PathBuf> {
    use std::{
        collections::HashMap,
        sync::{Arc, LazyLock, Mutex, OnceLock},
    };
    type Job = Arc<OnceLock<Res<PathBuf>>>;
    static JOBS: LazyLock<Mutex<HashMap<String, Job>>> = LazyLock::new(Default::default);
    if !matches!(t.source.as_str(), "yt" | "sp" | "sc" | "bc") {
        return download_once(t, quality, "");
    }
    // Queue preload, play and playlist caching can request the same song.
    let key = format!(
        "{}:{}:{}:{}:{}:{recording}",
        t.key(),
        quality,
        FALLBACK.load(Ordering::Relaxed),
        PROXY.load(Ordering::Relaxed),
        DIRECT.load(Ordering::Relaxed)
    );
    let job = JOBS.lock().unwrap().entry(key.clone()).or_default().clone();
    let result = job
        .get_or_init(|| download_once(t, quality, recording))
        .clone();
    let mut jobs = JOBS.lock().unwrap();
    if jobs.get(&key).is_some_and(|j| Arc::ptr_eq(j, &job)) {
        jobs.remove(&key);
    }
    result
}
fn download_once(t: &Track, quality: u8, recording: &str) -> Res<PathBuf> {
    let cached = t.cached();
    let exact = !recording.is_empty() && recording == t.key();
    if let Some(p) = cached
        .clone()
        .filter(|p| !exact || recording_id(p).as_deref() == Some(recording))
    {
        return if p.is_file() {
            Ok(p)
        } else {
            Err("Файл не найден".into())
        };
    }
    if t.source == "demo" {
        return crate::demo::audio();
    }
    if matches!(t.source.as_str(), "yt" | "sc" | "bc" | "sp") {
        let response = yt(&[
            "resolve",
            &serde_json::to_string(t).map_err(|_| "Ошибка кэша")?,
            match quality {
                1 => "96",
                2 => "64",
                _ => "best",
            },
            if FALLBACK.load(Ordering::Relaxed) {
                "auto"
            } else {
                "only"
            },
            recording,
        ]);
        if response.is_err() && exact {
            if let Some(p) = cached {
                return Ok(p);
            }
        }
        let file = PathBuf::from(val(&response?));
        if !file.is_file() {
            return Err("Ошибка кэша".into());
        }
        let expected = if t.source == "yt" {
            t.safe_id()
        } else {
            format!("{}-{}", t.source, t.safe_id())
        };
        if file.file_stem().and_then(|s| s.to_str()) != Some(expected.as_str()) {
            if let Some(name) = file.file_name().and_then(|n| n.to_str()) {
                let _ = fs::write(t.alt_file(), name);
            }
        }
        return Ok(file);
    }
    let dir = data().join("Music");
    fs::create_dir_all(&dir).map_err(|_| "Нет доступа к кэшу")?;
    let id = t.safe_id();
    let (url, path) = if matches!(t.source.as_str(), "it" | "dz") {
        let apple = t.source == "it";
        let url = if apple {
            format!("https://itunes.apple.com/lookup?id={id}")
        } else {
            format!("https://api.deezer.com/track/{id}")
        };
        let info: Value = get(&url)
            .call()
            .map_err(|_| "Превью недоступно")?
            .into_json()
            .map_err(|_| "Превью недоступно")?;
        let url = if apple {
            val(&info["results"][0]["previewUrl"])
        } else {
            val(&info["preview"])
        };
        if !url.starts_with("https://") {
            return Err("Нет превью в вашем регионе".into());
        }
        (url, dir.join(format!("{}-{id}.preview.wav", t.source)))
    } else {
        (
            format!("https://api.audius.co/v1/tracks/{id}/stream"),
            dir.join(format!("au-{id}.mp3")),
        )
    };
    let tmp = path.with_extension(format!(
        "{}-{:?}.part",
        std::process::id(),
        std::thread::current().id()
    ));
    let mut r = get(&url)
        .call()
        .map_err(|_| "Источник: трек недоступен")?
        .into_reader()
        .take(120_000_001);
    let result = (|| -> Res<()> {
        let mut dest = fs::File::create(&tmp).map_err(|_| "Не удалось создать файл")?;
        let size = std::io::copy(&mut r, &mut dest).map_err(|_| "Загрузка прервана")?;
        if size == 0 || size > 120_000_000 {
            return Err("Неподходящий размер трека".into());
        }
        dest.flush().map_err(|_| "Ошибка записи")?;
        drop(dest);
        if matches!(t.source.as_str(), "dz" | "it") {
            // Some preview streams lack a seek table. Decode once to a bounded, seekable WAV.
            let decoded = tmp.with_extension("ready.wav");
            let status = encoder()
                .args(["-y", "-v", "error", "-i"])
                .arg(&tmp)
                .args(["-vn", "-t", "90", "-ac", "2", "-ar", "44100"])
                .arg(&decoded)
                .status()
                .map_err(|_| "Для превью нужен FFmpeg")?;
            let _ = fs::remove_file(&tmp);
            if !status.success() {
                let _ = fs::remove_file(decoded);
                return Err("Превью недоступно".into());
            }
            return fs::rename(decoded, &path).map_err(|_| "Ошибка кэша".into());
        }
        fs::rename(&tmp, &path).map_err(|_| "Ошибка кэша")?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.map(|_| path)
}
fn artwork_bytes(url: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    get(url)
        .timeout(Duration::from_secs(8))
        .call()
        .ok()?
        .into_reader()
        .take(6_000_000)
        .read_to_end(&mut bytes)
        .ok()?;
    image::guess_format(&bytes).ok()?;
    Some(bytes)
}

fn spotify_art(url: &str) -> Option<String> {
    let id = url.rsplit('/').next()?;
    // Spotify's list thumbnails and album covers share the same album suffix.
    if id.len() != 40 || !id.starts_with("ab67616d") || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        "https://i.scdn.co/image/ab67616d0000b273{}",
        &id[16..]
    ))
}

fn album_art(t: &Track) -> Option<String> {
    let artist = t.artist.split([',', ';']).next()?.trim();
    let title = t
        .title
        .split(" (feat.")
        .next()?
        .split(" - Remaster")
        .next()?
        .trim();
    let norm = |s: &str| {
        s.to_lowercase()
            .replace('ё', "е")
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let (a, b) = (norm(artist), norm(title));
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let data: Value = get("https://itunes.apple.com/search")
        .query("term", &format!("{artist} {title}"))
        .query("entity", "song")
        .query("limit", "12")
        .timeout(Duration::from_secs(6))
        .call()
        .ok()?
        .into_json()
        .ok()?;
    data["results"]
        .as_array()?
        .iter()
        .filter_map(|s| {
            let name = norm(s["trackName"].as_str()?);
            let who = norm(s["artistName"].as_str()?);
            let delta = (s["trackTimeMillis"].as_u64()? / 1000).abs_diff(t.duration);
            if !(name == b || name.starts_with(&format!("{b}feat")))
                || !(who == a
                    || (a.chars().count() >= 3
                        && who.starts_with(&a)
                        && norm(&t.artist).contains(&who)))
                || (t.duration > 0 && delta > 12)
            {
                return None;
            }
            let url = s["artworkUrl100"].as_str()?;
            url.starts_with("https://")
                .then(|| (delta, url.replace("100x100bb", "600x600bb")))
        })
        .min_by_key(|v| v.0)
        .map(|v| v.1)
}

pub fn warm_art(tracks: &[Track]) {
    use std::sync::{mpsc, OnceLock};
    static QUEUE: OnceLock<mpsc::Sender<Track>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Track>();
        std::thread::spawn(move || {
            for t in rx {
                if data()
                    .join(format!("cover-sp-hd-{}", t.safe_id()))
                    .is_file()
                {
                    continue;
                }
                let _ = spotify_cover(&t);
                std::thread::sleep(Duration::from_secs(if t.id.len() == 22 { 1 } else { 4 }));
            }
        });
        tx
    });
    for t in tracks
        .iter()
        .filter(|t| t.source == "sp" && t.image.is_empty())
    {
        let _ = queue.send(t.clone());
    }
}
fn spotify_url(t: &Track) -> String {
    let mut url = t.image.clone();
    if url.is_empty() && t.id.len() == 22 && t.id.bytes().all(|v| v.is_ascii_alphanumeric()) {
        if let Ok(response) = get("https://open.spotify.com/oembed")
            .query("url", &format!("https://open.spotify.com/track/{}", t.id))
            .timeout(Duration::from_secs(6))
            .call()
        {
            if let Ok(info) = response.into_json::<Value>() {
                url = val(&info["thumbnail_url"]);
            }
        }
    }
    url
}

fn artwork_link(t: &Track) -> PathBuf {
    data().join(format!("art-{}-{}.txt", t.source, t.safe_id()))
}

// Recover the public URL for older image caches without publishing local artwork.
pub fn public_artwork(t: &Track) -> Option<String> {
    if !matches!(t.source.as_str(), "sp" | "sc") {
        return None;
    }
    let path = artwork_link(t);
    if let Ok(url) = fs::read_to_string(&path) {
        if url.starts_with("https://") {
            return Some(url);
        }
    }
    let url = if t.source == "sc" {
        if t.image.starts_with("https://i1.sndcdn.com/artworks-") {
            return Some(t.image.clone());
        }
        val(&yt(&["sc-cover-url", &t.id, &t.image, &t.url]).ok()?)
    } else {
        let url = spotify_url(t);
        spotify_art(&url)
            .or_else(|| (!url.is_empty()).then_some(url))
            .or_else(|| album_art(t))?
    };
    if !url.starts_with("https://") {
        return None;
    }
    let _ = fs::write(path, &url);
    Some(url)
}

fn spotify_cover(t: &Track) -> Option<Vec<u8>> {
    let path = data().join(format!("cover-sp-hd-{}", t.safe_id()));
    if let Some(bytes) = fs::read(&path)
        .ok()
        .filter(|b| image::guess_format(b).is_ok())
    {
        return Some(bytes);
    }
    let url = spotify_url(t);
    let load = |u: String| {
        let bytes = artwork_bytes(&u)?;
        let _ = fs::write(artwork_link(t), u);
        Some(bytes)
    };
    let hd = spotify_art(&url)
        .or_else(|| url.starts_with("https://").then(|| url.clone()))
        .and_then(load)
        .or_else(|| album_art(t).and_then(load));
    if let Some(bytes) = hd {
        let tmp = path.with_extension(format!("{:?}.tmp", std::thread::current().id()));
        if fs::write(&tmp, &bytes).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
        let _ = fs::remove_file(tmp);
        return Some(bytes);
    }
    // Never let a cached thumbnail prevent a later high-resolution retry.
    fs::read(data().join(format!("cover-sp-{}", t.safe_id())))
        .ok()
        .or_else(|| {
            if url.starts_with("https://") {
                artwork_bytes(&url)
            } else {
                None
            }
        })
}

pub fn cover(t: &Track, custom: Option<PathBuf>) -> Option<image::RgbaImage> {
    let bytes = if let Some(file) = custom.filter(|p| p.is_file()) {
        fs::read(file).ok()?
    } else if t.source == "demo" {
        return Some(crate::demo::art());
    } else if t.source == "yt"
        && t.id == "thIdYTuAr0M"
        && root().join("web/api/media/Barry_Dylan.png").is_file()
    {
        fs::read(root().join("web/api/media/Barry_Dylan.png")).ok()?
    } else if t.source == "sp" {
        spotify_cover(t)?
    } else if t.source == "sc" {
        let path = data().join(format!("cover-sc-{}", t.safe_id()));
        if let Some(img) = fs::read(&path).ok().and_then(decode_cover) {
            return Some(img);
        }
        // Use the same proxy, native trust store and runtime as catalog search.
        let out = music_command()
            .args(["-B", "-X", "utf8"])
            .arg(root().join("native/youtube.py"))
            .args(["sc-cover", &t.id, &t.image, &t.url])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let img = decode_cover(&out.stdout)?;
        if let Some(url) = String::from_utf8_lossy(&out.stderr)
            .lines()
            .find_map(|line| line.strip_prefix("artwork:https://"))
        {
            let _ = fs::write(artwork_link(t), format!("https://{url}"));
        }
        let tmp = path.with_extension(format!(
            "{}-{:?}.tmp",
            std::process::id(),
            std::thread::current().id()
        ));
        if fs::write(&tmp, out.stdout).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
        let _ = fs::remove_file(tmp);
        return Some(img);
    } else if t.image.starts_with("https://") {
        let path = data().join(format!(
            "cover-{}-{}",
            match t.source.as_str() {
                "yt" => "yt",
                "bc" => "bc",
                "it" => "it",
                "dz" => "dz",
                _ => "au",
            },
            t.safe_id()
        ));
        if let Ok(bytes) = fs::read(&path) {
            bytes
        } else {
            let bytes = artwork_bytes(&t.image)?;
            let _ = fs::write(path, &bytes);
            bytes
        }
    } else if t.source == "file" && !t.image.is_empty() {
        fs::read(&t.image).ok()?
    } else {
        return None;
    };
    decode_cover(bytes)
}

fn decode_cover(bytes: impl AsRef<[u8]>) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(80_000_000);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let side = image.width().min(image.height()).min(640);
    Some(
        image
            .resize_to_fill(side, side, image::imageops::FilterType::Lanczos3)
            .into_rgba8(),
    )
}

#[derive(Default, Clone)]
pub struct Lyrics {
    pub lines: Vec<(f64, String)>,
    pub source: String,
    pub timed: bool,
}
#[derive(Deserialize)]
pub struct LyricChoice {
    pub artist: String,
    pub title: String,
    pub duration: u64,
    pub timed: bool,
    pub text: String,
}
pub fn lyric_search(title: &str, artist: &str, duration: u64) -> Res<Vec<LyricChoice>> {
    serde_json::from_value(yt(&["lyric-search", title, artist, &duration.to_string()])?)
        .map_err(|_| "Нет связи с LRCLIB".into())
}
impl Lyrics {
    pub fn missing(&self) -> bool {
        self.lines.is_empty() && self.source != "Ищем текст…"
    }
    pub fn file(p: &Path) -> Res<Self> {
        let text = fs::read_to_string(p).map_err(|_| "Нужен файл UTF-8")?;
        Ok(Self::parse(&text, "Файл"))
    }
    pub fn parse(text: &str, source: &str) -> Self {
        let mut lines = vec![];
        let mut offset = 0.;
        for row in text.lines() {
            let mut rest = row.trim_start_matches('\u{feff}').trim();
            let mut times = vec![];
            while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|s| s.split_once(']')) {
                rest = tail;
                if let Some((m, s)) = tag.split_once(':') {
                    if m == "offset" {
                        offset = s.parse::<f64>().unwrap_or(0.) / 1000.;
                        continue;
                    }
                    if let (Ok(m), Ok(s)) = (m.parse::<u32>(), s.replace(':', ".").parse::<f64>()) {
                        if s.is_finite() {
                            times.push(m as f64 * 60. + s)
                        }
                    }
                }
            }
            for time in times {
                lines.push((time, rest.trim().to_owned()))
            }
        }
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (time, _) in &mut lines {
            *time = (*time - offset).max(0.)
        }
        let timed = !lines.is_empty();
        if !timed {
            lines = text.lines().map(|s| (0., s.to_owned())).collect()
        }
        Self {
            lines,
            source: source.into(),
            timed,
        }
    }
}
pub fn lyrics(t: &Track, refresh: bool) -> Res<Lyrics> {
    if t.source == "demo" {
        return Ok(crate::demo::words());
    }
    if matches!(t.source.as_str(), "it" | "dz") {
        return Ok(Lyrics {
            source: "Превью · без синхронизации".into(),
            ..Default::default()
        });
    }
    if t.source == "file" {
        let file = Path::new(&t.id).with_extension("lrc");
        if file.exists() {
            return Lyrics::file(&file);
        }
    }
    let cache = match t.source.as_str() {
        "yt" => Some(data().join(format!("lyrics-{}.json", t.safe_id()))),
        "sc" | "bc" | "au" | "sp" => {
            Some(data().join(format!("lyrics-{}-{}.json", t.source, t.safe_id())))
        }
        _ => None,
    };
    let cached = cache
        .as_ref()
        .and_then(|path| fs::read(path).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let v = if let Some(v) = cached.as_ref().filter(|v| {
        !refresh
            && v["match_version"] == 3
            && (t.duration == 0
                || v["duration"]
                    .as_u64()
                    .is_some_and(|d| d.abs_diff(t.duration) <= 3))
    }) {
        v.clone()
    } else {
        let video = if t.source == "yt" { &t.id } else { "" };
        let previous = if refresh {
            cached
                .as_ref()
                .map(|v| {
                    if v["lines"].is_array() {
                        "youtube"
                    } else {
                        v["fingerprint"].as_str().unwrap_or("")
                    }
                })
                .unwrap_or("")
        } else {
            ""
        };
        let result = yt(&[
            "lyrics",
            video,
            &t.title,
            &t.artist,
            &t.duration.to_string(),
            previous,
        ]);
        match result {
            Ok(mut v)
                if v.get("source").is_some()
                    && (previous.is_empty() || v["lrc"].is_string() || v["lines"].is_array()) =>
            {
                v["match_version"] = Value::from(3);
                v["duration"] = Value::from(t.duration);
                if let Some(path) = cache.filter(|_| t.duration > 0 || t.source == "yt") {
                    let _ = fs::write(path, v.to_string());
                }
                v
            }
            _ if cached.is_some() && !refresh => cached.unwrap(),
            Ok(_) if refresh => return Err("Другой текст не найден".into()),
            other => other?,
        }
    };
    let source = val(&v["source"]);
    if let Some(rows) = v["lines"].as_array() {
        return Ok(Lyrics {
            source,
            timed: true,
            lines: rows
                .iter()
                .map(|row| (row[0].as_f64().unwrap_or(0.), val(&row[1])))
                .collect(),
        });
    }
    Ok(Lyrics::parse(
        v["lrc"].as_str().or(v["text"].as_str()).unwrap_or_default(),
        &source,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::{Decoder, Source};

    #[test]
    fn timed_lyrics_sort_repeat_and_apply_offset() {
        let words = Lyrics::parse(
            "\u{feff}[00:02.50][00:05.00]припев\n[00:00.02]старт\n[offset:100]",
            "LRC",
        );
        assert!(words.timed);
        assert_eq!(
            words.lines,
            vec![
                (0., "старт".into()),
                (2.4, "припев".into()),
                (4.9, "припев".into())
            ]
        );
    }

    #[test]
    fn bundled_track_decodes_and_seeks() {
        let mut sound =
            Decoder::try_from(fs::File::open(audio(&Track::demo()).unwrap()).unwrap()).unwrap();
        assert!(
            sound
                .total_duration()
                .unwrap()
                .as_secs()
                .abs_diff(Track::demo().duration)
                < 2
        );
        sound.try_seek(Duration::from_secs(12)).unwrap();
        assert!(sound.take(48000).any(|v| v.abs() > 0.005));
    }

    #[test]
    #[ignore = "uses live search and decodes public audio"]
    fn alternative_catalogs() {
        for i in 2..=4 {
            let list = search("greyrock фобии", i).unwrap();
            let t = list.first().expect("no results");
            let sound = Decoder::try_from(fs::File::open(audio(t).unwrap()).unwrap()).unwrap();
            assert!(
                sound.take(48000 * 5).any(|v| v.abs() > 0.001),
                "{}",
                t.origin()
            );
            println!("{}: {}", t.origin(), t.title);
        }
    }
    #[test]
    #[ignore = "calls the live catalog"]
    fn spotify_covers_and_lyrics() {
        for (id, artist, title) in [
            (
                "1JSTJqkT5qHq8MDJnJbRE1",
                "The Police",
                "Every Breath You Take",
            ),
            ("json-test", "pyatno", "Осколки"),
        ] {
            let t = Track {
                source: "sp".into(),
                id: id.into(),
                artist: artist.into(),
                title: title.into(),
                ..Default::default()
            };
            let img = cover(&t, None).expect(title);
            assert!(img.width() >= 600, "{title}: {}", img.width());
        }
        assert!(lyric_search("Осколки", "pyatno", 132)
            .unwrap()
            .iter()
            .any(|r| r.timed));
    }
    #[test]
    #[ignore]
    fn online_sources() {
        let songs = search("Sqwore Barry Dylan", 0).unwrap();
        assert!(songs.iter().any(|t| t.id == "thIdYTuAr0M"));
        let tracks = search("synthwave", 1).unwrap();
        let t = &tracks[0];
        let file = audio(t).unwrap();
        assert_eq!(t.cached().unwrap(), file);
        let sound = Decoder::try_from(fs::File::open(file).unwrap()).unwrap();
        assert!(
            sound
                .total_duration()
                .unwrap()
                .as_secs()
                .abs_diff(t.duration)
                < 3
        );
    }
}
