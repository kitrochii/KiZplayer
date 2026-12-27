use icu_normalizer::{
    ComposingNormalizerBorrowed as Compose, DecomposingNormalizerBorrowed as Decompose,
};
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};

const TAG: &str = concat!(
    r"(?:feat(?:uring)?\.?|ft\.?|prod\.?|при уч\.?)\s+[^()\[\]]+|",
    r"(?:[0-9]{4} )?remaster(?:ed)?(?: [0-9]{4})?|official (?:music )?(?:video|audio|visualizer)|",
    r"lyrics?(?: video)?|текст(?: песни)?|официальный клип|(?:full )?hd|4k",
);

pub(super) fn clean_title(title: &str) -> String {
    static WRAPPED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"(?i)[\[(]\s*(?:{TAG})\s*[\])]")).unwrap());
    static SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?i)\s+(?:[-–—|]\s+(?:{TAG})|(?:feat(?:uring)?|ft|prod)\.?\s+[^()\[\]]+)$"
        ))
        .unwrap()
    });
    let title = title.trim();
    let name = title
        .rsplit_once('.')
        .filter(|(_, ext)| crate::catalog::is_audio_extension(ext))
        .map_or(title, |(name, _)| name);
    let name = WRAPPED.replace_all(name, " ");
    let name = SUFFIX.replace(name.trim(), "");
    name.trim_matches(|c: char| c.is_whitespace() || matches!(c, '«' | '»' | '"' | '“' | '”'))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn compact(text: &str) -> String {
    static ALNUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]").unwrap());
    let mut result = String::with_capacity(text.len());
    for c in Compose::new_nfkc()
        .normalize_iter(text.chars())
        .flat_map(char::to_lowercase)
    {
        match c {
            'ё' => result.push('е'),
            'ς' => result.push('σ'),
            'ß' => result.push_str("ss"),
            c if c.is_ascii_alphanumeric() => result.push(c),
            c if !c.is_ascii() && ALNUM.is_match(c.encode_utf8(&mut [0; 4])) => result.push(c),
            _ => {}
        }
    }
    result
}

fn key(text: &str) -> String {
    static LATIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Latin}").unwrap());
    if text.is_ascii() {
        return compact(text);
    }
    let latin: String = Compose::new_nfc()
        .normalize_iter(text.chars())
        .map(|ch| {
            if !ch.is_ascii() && LATIN.is_match(ch.encode_utf8(&mut [0; 4])) {
                Decompose::new_nfd()
                    .normalize_iter(std::iter::once(ch))
                    .next()
                    .unwrap_or(ch)
            } else {
                ch
            }
        })
        .collect();
    compact(&latin)
}

fn credits(text: &str) -> impl Iterator<Item = &str> {
    static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)[,;]|\s+(?:&|x|×|feat(?:uring)?\.?|ft\.?|и|with)\s+").unwrap()
    });
    SEPARATOR
        .split(text)
        .map(str::trim)
        .filter(|s| !compact(s).is_empty())
}

fn split_credit(text: &str) -> Option<(&str, &str)> {
    static DELIMITER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\s+[-–—|:]\s*|[-–—|]\s+|[–—|]").unwrap());
    let delim = DELIMITER.find(text)?;
    let left = text[..delim.start()].trim();
    let right = text[delim.end()..].trim();
    (!compact(left).is_empty() && !compact(right).is_empty()).then_some((left, right))
}

pub(super) fn queries_for(title: &str, artist: &str) -> Vec<(String, String)> {
    static AUTHOR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:\s*-\s*Topic|VEVO)$").unwrap());
    static VERSION: LazyLock<Regex> = LazyLock::new(|| {
        let words = concat!(
            "remix|rework|remake|edit|live|cover|slowed|sped up|nightcore|instrumental|",
            "acoustic|karaoke|mashup|bootleg|кавер|ремикс|караоке|инструментал"
        );
        Regex::new(&format!(
            r"(?i)(?:^|[^\p{{L}}\p{{N}}_])(?:{words})(?:$|[^\p{{L}}\p{{N}}_])"
        ))
        .unwrap()
    });
    let clean = clean_title(title);
    let name = if clean.is_empty() {
        title.trim()
    } else {
        &clean
    };
    let length = compact(name).chars().count();
    let mut result = Vec::new();
    if length == 0 {
        return result;
    }
    let mut add = |title: &str, artist: &str| {
        if !result.iter().any(|(t, a)| t == title && a == artist) {
            result.push((title.to_owned(), artist.to_owned()));
        }
    };
    let pair = split_credit(name);
    if let Some((left, right)) = pair.filter(|_| !VERSION.is_match(name)) {
        add(right, left);
        add(left, right);
    }
    let author = AUTHOR.replace(artist.trim(), "");
    let author = author.trim();
    let mut artists = credits(author).peekable();
    if artists.peek().is_some() {
        add(name, author);
        for credit in artists.take(2) {
            add(name, credit);
        }
        if pair.is_none() && compact(author).chars().count() >= 3 {
            add(author, name);
        }
    }
    if length >= 4 {
        add(name, "");
    }
    result
}

pub(super) struct Matcher {
    title: String,
    artist: Option<String>,
    artists: HashSet<String>,
}

impl Matcher {
    pub fn new(title: &str, artist: &str) -> Self {
        Self {
            title: key(&clean_title(title)),
            artist: (!artist.is_empty()).then(|| key(artist)),
            artists: credits(artist).map(key).collect(),
        }
    }

    pub fn rank(&self, title: &str, artist: &str, aligned: bool) -> u8 {
        let name = clean_title(title);
        if self.title.is_empty() || key(&name) != self.title {
            if aligned && self.artist.is_some() {
                if let Some((left, right)) = split_credit(&name) {
                    let (left, right) = (key(left), key(right));
                    if (left == self.title && self.artists.contains(&right))
                        || (right == self.title && self.artists.contains(&left))
                    {
                        return 2;
                    }
                }
            }
            return 0;
        }
        self.artist_rank(artist, aligned)
    }

    pub fn best_exact(matchers: &[Self], title: &str, artist: &str, aligned: bool) -> u8 {
        let name = key(&clean_title(title));
        matchers
            .iter()
            .filter(|m| !m.title.is_empty() && m.title == name)
            .map(|m| m.artist_rank(artist, aligned))
            .max()
            .unwrap_or_default()
    }

    fn artist_rank(&self, artist: &str, aligned: bool) -> u8 {
        let Some(owner) = &self.artist else {
            return 1;
        };
        if key(artist) == *owner {
            return 5;
        }
        let found: HashSet<_> = credits(artist).map(key).collect();
        if self.artists.is_empty() || found.is_empty() {
            return 0;
        }
        if self.artists == found {
            return 4;
        }
        if aligned && (self.artists.is_subset(&found) || found.is_subset(&self.artists)) {
            return 3;
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_tags_but_keep_recording_versions() {
        for title in [
            "Песня (feat. Б) [Official Audio]",
            "Песня - Remastered 2021",
            "«Песня» [4K].FLAC",
            "Песня (при уч. Б) - официальный клип",
            " Песня  ft. Б ",
        ] {
            assert_eq!(clean_title(title), "Песня");
        }
        for version in [
            "Live",
            "Slowed",
            "Remix",
            "Acoustic",
            "кавер",
            "инструментал",
        ] {
            let title = format!("Песня - {version}");
            assert_eq!(
                clean_title(&format!("Песня (feat. Б) ({version})")),
                format!("Песня ({version})")
            );
            assert_eq!(queries_for(&title, "Канал")[0].0, title);
        }
    }

    #[test]
    fn credit_variants_are_ordered_and_unique() {
        let options = |name, artist| {
            queries_for(name, artist)
                .into_iter()
                .map(|(title, who)| format!("{title}/{who}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            &options("Автор — Песня (official audio)", "Канал")[..2],
            ["Песня/Автор", "Автор/Песня"]
        );
        assert_eq!(
            options("Песня", "Автор - Topic"),
            ["Песня/Автор", "Автор/Песня", "Песня/"]
        );
        assert!(options("Раз", "").is_empty());
        assert!(options("…", "Автор").is_empty());
        assert_eq!(
            &options("Номер", "А, Б")[..3],
            ["Номер/А, Б", "Номер/А", "Номер/Б"]
        );
    }

    #[test]
    fn partial_artist_matches_need_close_duration() {
        let m = Matcher::new("Песня (feat. Б)", "А, Б");
        assert_eq!(m.rank("Песня", "Б & А", true), 4);
        assert_eq!(m.rank("Песня", "А", true), 3);
        assert_eq!(m.rank("Песня", "А", false), 0);
        assert_eq!(m.rank("Песня", "Б, В", true), 0);
        assert_eq!(m.rank("А — Песня", "Б & А", true), 2);
        assert_eq!(m.rank("Песня — А", "Б & А", false), 0);
        assert_eq!(m.rank("Песня (live)", "А, Б", true), 0);
    }

    #[test]
    fn normalize_latin_accents_but_keep_cyrillic_short_i() {
        let m = Matcher::new("Май", "Écho");
        assert_eq!(m.rank("май", "Echo", false), 5);
        assert_eq!(m.rank("Маи", "Écho", false), 0);
        assert_eq!(m.rank("Маи\u{306}", "Echo", false), 5);
        assert_eq!(compact("Стёкла　１２ ßς"), "стекла12ssσ");
    }

    #[test]
    fn ignore_vowel_marks_but_distinguish_missing_credits() {
        assert_eq!(compact("שָׁלוֹם"), "שלום");
        assert_eq!(Matcher::new("X", "...").rank("X", "...", false), 5);
        assert_eq!(Matcher::new("X", "").rank("X", "...", false), 1);
    }
}
