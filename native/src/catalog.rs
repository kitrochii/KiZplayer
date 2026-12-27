mod adapter;
mod artwork;
mod audio_cache;
mod download;
mod library;
mod lyrics;
mod proxy;
mod runtime;
mod search;
mod track;

#[cfg(test)]
mod tests;

pub use adapter::probe;
pub use artwork::{cover, public_artwork, warm_art};
pub(crate) use audio_cache::uses_resolver;
pub use audio_cache::{audio_origin, saved_recordings};
#[cfg(test)]
pub use download::audio;
pub use download::download;
pub use library::{CustomTheme, Library, List, Repeat};
pub use lyrics::{lyric_search, lyrics, LyricChoice, LyricLookup, Lyrics};
pub use runtime::{data, encoder, media_command, node, root};
#[cfg(test)]
pub use search::search;
pub use search::{interactive_search, suggestions, ALL, SOURCES};
pub use track::{Track, AUDIO_EXTENSIONS};

use serde_json::Value;
use std::{
    sync::atomic::{AtomicBool, AtomicU16, Ordering},
    time::Duration,
};

pub type Res<T> = Result<T, String>;

static PROXY: AtomicU16 = AtomicU16::new(0);
static DIRECT: AtomicBool = AtomicBool::new(false);
static FALLBACK: AtomicBool = AtomicBool::new(true);

pub fn network(port: u16, fallback: bool, direct: bool) {
    PROXY.store(port, Ordering::Relaxed);
    DIRECT.store(direct, Ordering::Relaxed);
    FALLBACK.store(fallback, Ordering::Relaxed);
}

fn get(url: &str) -> ureq::Request {
    static HTTP: std::sync::LazyLock<ureq::Agent> = std::sync::LazyLock::new(ureq::agent);
    HTTP.get(url)
        .timeout(Duration::from_secs(35))
        .set("User-Agent", "KiZplayer/1.0")
}

fn val(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}
