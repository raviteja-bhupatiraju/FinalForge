use std::io;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

pub(super) fn output(command: &mut Command) -> io::Result<Output> {
    output_with(command, Duration::from_secs(2))
}

/// XPLAT-24: like `output`, with the caller's time limit.
pub(super) fn output_with(command: &mut Command, timeout: Duration) -> io::Result<Output> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            result => {
                drop(child.stdout.take());
                let stopped = child.kill();
                let reaped = child.wait();
                return match result {
                    Err(error) => Err(error),
                    Ok(_) => {
                        stopped?;
                        reaped?;
                        Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "the command timed out",
                        ))
                    }
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn captures_a_completed_printer_query() {
        let result = output(Command::new("printf").arg("Office accepting requests\n")).unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, b"Office accepting requests\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_custom_timeout_is_honored() {
        let start = Instant::now();
        let error =
            output_with(Command::new("sleep").arg("5"), Duration::from_millis(200)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[cfg(unix)]
    #[test]
    fn a_stuck_printer_query_times_out() {
        let error = output(Command::new("sleep").arg("30")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
}
