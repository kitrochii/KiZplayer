use std::{collections::BTreeMap, env, fmt::Write, fs, path::PathBuf};

pub fn generate() {
    println!("cargo:rerun-if-changed=locales");
    let mut messages = BTreeMap::new();
    let mut originals = BTreeMap::new();
    for file in fs::read_dir("locales").unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "csv") {
            continue;
        }
        let mut reader = csv::Reader::from_path(&path).unwrap();
        assert!(
            reader.headers().unwrap().iter().eq(["key", "ru", "en"]),
            "{}: ожидались key,ru,en",
            path.display()
        );
        for record in reader.records() {
            let row = record.unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let (key, ru, en) = (&row[0], &row[1], &row[2]);
            let location = format!("{}:{}", path.display(), row.position().unwrap().line());
            assert!(
                key.starts_with(|c: char| c.is_ascii_uppercase())
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'),
                "{location}: некорректный ключ {key}"
            );
            assert!(
                !ru.trim().is_empty() && !en.trim().is_empty(),
                "{location}: пропущен перевод {key}"
            );
            if let Some(other) = originals.insert(ru.to_owned(), key.to_owned()) {
                panic!("{location}: повтор русского текста для {key} и {other}");
            }
            if messages
                .insert(key.to_owned(), (ru.to_owned(), en.to_owned()))
                .is_some()
            {
                panic!("{location}: повтор ключа {key}");
            }
        }
    }
    assert!(!messages.is_empty(), "В locales нет переводов");
    let mut code = String::from("pub mod msg {\n");
    for (key, (ru, _)) in &messages {
        writeln!(code, "pub const {key}: &str = {ru:?};").unwrap();
    }
    code.push_str("}\npub(crate) fn english(text: &str) -> &str { match text {\n");
    for (key, (_, en)) in &messages {
        writeln!(code, "msg::{key} => {en:?},").unwrap();
    }
    code.push_str("_ => text,\n}}\n");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("locales.rs");
    fs::write(output, code).unwrap();
}
