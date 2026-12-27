use std::sync::atomic::{AtomicBool, Ordering};

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set(enabled: bool) {
    ENGLISH.store(enabled, Ordering::Relaxed)
}

pub fn tr(text: &str) -> &str {
    if ENGLISH.load(Ordering::Relaxed) {
        english(text)
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_preserve_status_aliases_and_user_text() {
        assert_eq!(english(msg::LYRICS), "Lyrics");
        assert_eq!(english(msg::SONG_LYRICS), english(msg::LYRICS));
        assert_eq!(
            english(msg::LOOKING_FOR_LYRICS),
            english(msg::LYRICS_SEARCH)
        );
        assert_eq!(
            english(msg::UNSUPPORTED_AUDIO),
            english(msg::UNSUPPORTED_RECORDING)
        );
        assert_eq!(english("Demo 42"), "Demo 42");
    }
}
