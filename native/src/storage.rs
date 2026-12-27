use serde::{de::DeserializeOwned, Serialize};
use std::{
    io::{self, BufWriter, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

fn replace(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<&mut NamedTempFile>) -> io::Result<()>,
) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut temp = NamedTempFile::new_in(dir)?;
    {
        let mut output = BufWriter::new(&mut temp);
        write(&mut output)?;
        output.flush()?;
    }
    temp.persist(path)?;
    Ok(())
}

pub fn bytes(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    replace(path, |file| file.write_all(contents.as_ref()))
}

pub fn read_limited(reader: impl Read, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

pub fn read_json<T: DeserializeOwned>(path: impl AsRef<Path>) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    replace(path, |file| Ok(serde_json::to_writer(file, value)?))
}

pub fn pretty_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    replace(path, |file| Ok(serde_json::to_writer_pretty(file, value)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn read_limit_is_inclusive_even_without_a_known_length() {
        assert_eq!(read_limited(&b"abc"[..], 3).unwrap(), b"abc");
        assert_eq!(
            read_limited(&b"abcd"[..], 3).unwrap_err().kind(),
            io::ErrorKind::FileTooLarge
        );
    }

    #[test]
    fn failed_write_preserves_previous_data_and_removes_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("проверка.json");
        assert!(read_json::<Vec<String>>(&path).is_none());
        json(&path, &["first", "second"]).unwrap();
        assert!(read_json::<u32>(&path).is_none());
        let result = replace(&path, |temp| {
            temp.write_all(b"broken")?;
            Err(io::ErrorKind::WriteZero.into())
        });
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"["first","second"]"#);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        pretty_json(&path, &["next"]).unwrap();
        assert_eq!(read_json::<Vec<String>>(&path).unwrap(), ["next"]);
    }
}
