use std::{
    io,
    process::{Child, Command, Stdio},
};

pub(crate) fn spawn_piped(command: &mut Command, stderr: Stdio) -> io::Result<Child> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(stderr)
        .spawn()
}

pub(crate) fn terminate(child: &mut Child) {
    if child.kill().is_ok() {
        let _ = child.wait();
    } else {
        let _ = child.try_wait();
    }
}
