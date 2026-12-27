use std::{
    io::{self, BufRead},
    process::{Child, Command, Stdio},
};

pub(crate) fn spawn_piped(command: &mut Command, stderr: Stdio) -> io::Result<Child> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(stderr)
        .spawn()
}

pub(crate) fn json_lines(mut reader: impl BufRead) -> impl Iterator<Item = serde_json::Value> {
    let mut line = Vec::new();
    std::iter::from_fn(move || loop {
        line.clear();
        if reader.read_until(b'\n', &mut line).ok()? == 0 {
            return None;
        }
        if let Ok(value) = serde_json::from_slice(&line) {
            return Some(value);
        }
    })
}

pub(crate) fn terminate(child: &mut Child) {
    if child.kill().is_ok() {
        let _ = child.wait();
    } else {
        let _ = child.try_wait();
    }
}
