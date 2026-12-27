use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

const READY: &[u8] = b"KiZplayer.ready\n";
const RELAUNCH: &str = "--after-update";

pub(crate) fn relaunch() -> bool {
    std::env::args_os().any(|s| s == RELAUNCH)
}

pub(crate) fn signal() -> io::Result<()> {
    let mut pipe = io::stdout().lock();
    pipe.write_all(READY)?;
    pipe.flush()
}

pub(super) fn restart(command: &mut Command) -> io::Result<()> {
    start(command.arg(RELAUNCH), Duration::from_secs(60))
}

pub(super) fn start(command: &mut Command, timeout: Duration) -> io::Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut pipe = BufReader::new(child.stdout.take().unwrap()).take(4096);
    let (tx, rx) = mpsc::sync_channel(1);
    let result = std::thread::Builder::new().spawn(move || {
        let mut line = Vec::new();
        while pipe.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            if line == READY {
                let _ = tx.send(());
                break;
            }
            line.clear();
        }
    });
    let outcome = result.and_then(|_| match rx.recv_timeout(timeout) {
        Ok(()) => Ok(()),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(io::ErrorKind::TimedOut.into()),
        _ => Err(io::ErrorKind::BrokenPipe.into()),
    });
    if outcome.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_ready_exit_and_timeout() {
        const MODE: &str = "KIZPLAYER_TEST_HANDSHAKE";
        if let Ok(mode) = std::env::var(MODE) {
            match mode.as_str() {
                "early" => std::process::exit(1),
                "timeout" => std::thread::sleep(Duration::from_secs(30)),
                _ => signal().unwrap(),
            }
            std::process::exit(0);
        }
        let run = |mode: &str, timeout: u64| {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command.env(MODE, mode).args([
                "--exact",
                "updates::handshake::tests::distinguishes_ready_exit_and_timeout",
                "--format",
                "terse",
                "--nocapture",
            ]);
            start(&mut command, Duration::from_millis(timeout))
        };
        assert_eq!(
            run("early", 5000).unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
        assert_eq!(
            run("timeout", 100).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        run("ready", 5000).unwrap();
    }
}
