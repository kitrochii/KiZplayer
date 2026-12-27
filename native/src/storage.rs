use serde::Serialize;
use std::{
    io::{self, BufWriter, Write},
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
    fn failed_write_preserves_previous_data_and_removes_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("проверка.json");
        json(&path, &["first", "second"]).unwrap();
        let result = replace(&path, |temp| {
            temp.write_all(b"broken")?;
            Err(io::ErrorKind::WriteZero.into())
        });
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"["first","second"]"#);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        pretty_json(&path, &["next"]).unwrap();
        assert_eq!(
            serde_json::from_slice::<Vec<String>>(&fs::read(&path).unwrap()).unwrap(),
            ["next"]
        );
    }
}
