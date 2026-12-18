//! Runs test commands on a worker thread: standard output and error go
//! into one pipe (so cargo's `Running ...` lines and the harness's
//! results stay in order), each line to the command's parser and to the
//! caller as raw output.

use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{TestCommand, TestEvent, TestOutputParser};
use crate::workflow::process_tree::{self, PIPE_GRACE, ProcessTree};

/// What a run reports, in order, from its worker thread.
#[derive(Clone, Debug, PartialEq)]
pub enum RunReport {
    /// A command starts (its command line).
    Command(String),
    /// A line it printed.
    Line(String),
    /// Boxed: lines are the common report and stay small.
    Event(Box<TestEvent>),
    /// A command ended (`None`: killed or not started; the text: why it
    /// did not start).
    CommandEnded {
        exit: Option<i32>,
        error: Option<String>,
    },
    /// Every command ended.
    Done { elapsed: Duration, stopped: bool },
}

/// A running set of test commands, which can be stopped.
#[derive(Clone, Default)]
pub struct TestRun {
    child: Arc<Mutex<Option<Child>>>,
    /// The command and the test programs it started (KIT-07, FEATB-02): Stop ends them all.
    tree: Arc<Mutex<Option<ProcessTree>>>,
    stopped: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
}

impl TestRun {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(t) = lock(&self.tree).as_ref() {
            t.kill();
        }
        if let Some(c) = lock(&self.child).as_mut() {
            let _ = c.kill();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    pub fn is_running(&self) -> bool {
        !self.finished.load(Ordering::SeqCst)
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn no_console(cmd: &mut Command) {
    crate::workflow::hide_console(cmd);
}

/// Runs `commands` one after another (each with the parser `parser`
/// makes for it), reporting through `report`.
pub fn start(
    commands: Vec<TestCommand>,
    parser: impl Fn() -> Box<dyn TestOutputParser> + Send + 'static,
    report: impl Fn(RunReport) + Send + 'static,
) -> TestRun {
    let run = TestRun::default();
    let r = run.clone();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        for c in commands {
            if r.stopped.load(Ordering::SeqCst) {
                break;
            }
            report(RunReport::Command(c.display()));
            let mut p = parser();
            let (exit, error) = run_one(&r, &c, &mut |line: String| {
                for ev in p.line(&line) {
                    report(RunReport::Event(Box::new(ev)));
                }
                report(RunReport::Line(line));
            });
            for ev in p.finish(exit) {
                report(RunReport::Event(Box::new(ev)));
            }
            report(RunReport::CommandEnded { exit, error });
        }
        let stopped = r.stopped.load(Ordering::SeqCst);
        r.finished.store(true, Ordering::SeqCst);
        report(RunReport::Done {
            elapsed: t0.elapsed(),
            stopped,
        });
    });
    run
}

/// Runs one command to its end, each output line to `each`.
fn run_one(
    run: &TestRun,
    c: &TestCommand,
    each: &mut dyn FnMut(String),
) -> (Option<i32>, Option<String>) {
    let (reader, writer) = match std::io::pipe() {
        Ok(p) => p,
        Err(e) => return (None, Some(format!("Could not make a pipe: {e}"))),
    };
    let writer2 = match writer.try_clone() {
        Ok(w) => w,
        Err(e) => return (None, Some(format!("Could not make a pipe: {e}"))),
    };
    let mut cmd = Command::new(&c.program);
    cmd.args(&c.args)
        .current_dir(&c.dir)
        .stdin(
            if crate::remote::transport::keeps_stdin(&c.program, &c.args) {
                Stdio::piped() // ends the command on the host when it closes (REMOTE-09)
            } else {
                Stdio::null()
            },
        )
        .stdout(writer)
        .stderr(writer2);
    // Colors off: the output is read, not shown in a console.
    cmd.env("CARGO_TERM_COLOR", "never")
        .env("NO_COLOR", "1")
        .env("CLICOLOR", "0")
        .env("PY_COLORS", "0")
        .env("FORCE_COLOR", "0");
    // Languages whose tools need an environment (dune in its opam switch).
    for l in crate::lang::all() {
        cmd.envs(l.command_env(&c.program, &c.dir));
    }
    no_console(&mut cmd);
    process_tree::prepare(&mut cmd);
    // Once stop() returns, this operation cannot start a new child.
    let mut slot = lock(&run.child);
    if run.is_stopped() {
        return (None, None);
    }
    let child = match cmd.spawn() {
        Ok(ch) => ch,
        Err(e) => {
            return (
                None,
                Some(format!("Could not start {}: {e}", c.program.display())),
            );
        }
    };
    // The writers went into the child: dropping our copies (inside `cmd`)
    // lets the reader see the end.
    drop(cmd);
    *lock(&run.tree) = Some(ProcessTree::attach(&child));
    *slot = Some(child);
    drop(slot);
    if run.stopped.load(Ordering::SeqCst) {
        run.stop();
    }
    // Read on a thread of its own: what the command started may hold the pipe after the command ended,
    // and the end of the stream then never comes.
    let (tx, lines) = std::sync::mpsc::sync_channel(256);
    std::thread::spawn(move || {
        crate::workflow::capped_lines(reader, 64 * 1024).try_for_each(|l| tx.send(l))
    });
    let poll = Duration::from_millis(15);
    let (mut reading, mut held) = (true, false);
    // The exit code, and when the pipe must have closed.
    let mut ended: Option<(Option<i32>, Instant)> = None;
    while reading || ended.is_none() {
        let mut quiet = true;
        if reading {
            match lines.recv_timeout(poll) {
                Ok(line) => {
                    quiet = false;
                    each(super::strip_ansi(&line).into_owned());
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => reading = false,
            }
        } else {
            std::thread::sleep(poll);
        }
        match ended {
            None => ended = exit_of(run).map(|code| (code, Instant::now() + PIPE_GRACE)),
            Some((_, deadline)) if reading && Instant::now() >= deadline => {
                if !held {
                    held = true;
                    if let Some(t) = lock(&run.tree).as_ref() {
                        t.kill();
                    }
                } else if quiet && Instant::now() >= deadline + PIPE_GRACE {
                    // Held by a process that left the tree: it is not waited for.
                    reading = false;
                }
            }
            Some(_) => {}
        }
    }
    // A normal end: what the command left running is its own business, unless it held the pipe; a
    // stop already ended it.
    if let Some(t) = lock(&run.tree).take() {
        if held || run.stopped.load(Ordering::SeqCst) {
            drop(t);
        } else {
            t.release();
        }
    }
    (ended.and_then(|(code, _)| code), None)
}

/// The exit code of `run`'s process once it ended (`Some(None)`: killed, or not known).
fn exit_of(run: &TestRun) -> Option<Option<i32>> {
    let mut slot = lock(&run.child);
    let code = match slot.as_mut().map(Child::try_wait) {
        Some(Ok(None)) => return None,
        Some(Ok(Some(status))) => status.code(),
        Some(Err(_)) | None => None,
    };
    *slot = None;
    Some(code)
}

/// Runs `c` and returns its merged output and exit code (on the calling
/// thread: a worker's).
pub fn output(c: &TestCommand) -> (String, Option<i32>) {
    output_with_cancel(c, &TestRun::default())
}

/// Collects a listing on the caller's worker, using its operation-specific stop handle.
pub fn output_with_cancel(c: &TestCommand, run: &TestRun) -> (String, Option<i32>) {
    let mut text = String::new();
    let (exit, error) = run_one(run, c, &mut |l| {
        text.push_str(&l);
        text.push('\n');
    });
    if let Some(e) = error {
        text.push_str(&e);
    }
    run.finished.store(true, Ordering::SeqCst);
    (text, exit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    struct Echo;
    impl TestOutputParser for Echo {
        fn line(&mut self, line: &str) -> Vec<TestEvent> {
            vec![TestEvent::Started(line.to_string())]
        }
    }

    #[test]
    fn a_command_runs_with_its_lines_in_order() {
        let (cmd, args): (&str, Vec<&str>) = if cfg!(windows) {
            ("cmd", vec!["/C", "echo one&& echo two 1>&2&& echo three"])
        } else {
            ("sh", vec!["-c", "echo one; echo two 1>&2; echo three"])
        };
        let c = TestCommand::new(cmd, &args, &crate::tempdirs::system_temp_dir());
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let run = start(
            vec![c],
            || Box::new(Echo),
            move |r| {
                let _ = tx.lock().unwrap().send(r);
            },
        );
        let mut lines = Vec::new();
        let mut events = 0;
        loop {
            match rx
                .recv_timeout(Duration::from_secs(20))
                .expect("the run reports")
            {
                RunReport::Line(l) => lines.push(l.trim().to_string()),
                RunReport::Event(_) => events += 1,
                RunReport::Done { stopped, .. } => {
                    assert!(!stopped);
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(lines, ["one", "two", "three"]);
        assert_eq!(events, 3);
        assert!(!run.is_running());
        let (text, code) = output(&TestCommand::new(
            "definitely-not-a-program-xyz",
            &[],
            &crate::tempdirs::system_temp_dir(),
        ));
        assert!(code.is_none() && text.contains("Could not start"), "{text}");
    }

    #[test]
    fn canceled_listing_does_not_try_to_spawn() {
        let run = TestRun::default();
        run.stop();
        let cmd = TestCommand::new(
            "missing-test-list-command",
            &[],
            &crate::tempdirs::system_temp_dir(),
        );
        let (text, exit) = output_with_cancel(&cmd, &run);
        assert!(text.is_empty(), "a spawn attempt produced {text}");
        assert_eq!(exit, None);
    }

    #[test]
    #[cfg(unix)]
    // Ticket: kit07, featb02.
    fn stopping_a_run_ends_the_child_processes_of_the_test_binary() {
        let c = TestCommand::new(
            "sh",
            &["-c", "sleep 300 & wait"],
            &crate::tempdirs::system_temp_dir(),
        );
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let run = start(
            vec![c],
            || Box::new(Echo),
            move |r| {
                let _ = tx.lock().unwrap().send(r);
            },
        );
        std::thread::sleep(Duration::from_millis(300));
        run.stop();
        loop {
            if let RunReport::Done { stopped, .. } = rx
                .recv_timeout(Duration::from_secs(5))
                .expect("the run ends after Stop")
            {
                assert!(stopped);
                break;
            }
        }
    }

    /// Runs `sh -c script` to its end: its lines, the exit code and how long it took.
    #[cfg(unix)]
    fn run_script(script: &str, secs: u64) -> (Vec<String>, Option<i32>, Duration) {
        let c = TestCommand::new("sh", &["-c", script], &crate::tempdirs::system_temp_dir());
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let t0 = Instant::now();
        let _run = start(
            vec![c],
            || Box::new(Echo),
            move |r| {
                let _ = tx.lock().unwrap().send(r);
            },
        );
        let (mut lines, mut code) = (Vec::new(), None);
        loop {
            match rx
                .recv_timeout(Duration::from_secs(secs))
                .expect("the run ends with its process")
            {
                RunReport::Line(l) => lines.push(l),
                RunReport::CommandEnded { exit, .. } => code = exit,
                RunReport::Done { .. } => return (lines, code, t0.elapsed()),
                _ => {}
            }
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_run_ends_with_its_process_though_a_grandchild_holds_the_pipe() {
        let (lines, code, _) = run_script("sleep 300 & echo passed; exit 3", 15);
        assert_eq!(lines, ["passed"]);
        assert_eq!(code, Some(3));
        // One that left the process group cannot be ended with it, and does not hold the run either.
        let (lines, code, _) = run_script("setsid sleep 20 & sleep 0.3; echo passed", 15);
        assert_eq!((lines, code), (vec!["passed".to_string()], Some(0)));
    }

    #[test]
    #[cfg(unix)]
    fn a_grandchild_that_let_go_of_the_pipe_is_left_running() {
        let (lines, _, took) = run_script("sleep 20 >/dev/null 2>&1 & echo $!", 15);
        assert!(
            took < process_tree::PIPE_GRACE,
            "no grace is spent: {took:?}"
        );
        let alive = Command::new("kill")
            .args(["-0", &lines[0]])
            .status()
            .unwrap();
        assert!(alive.success(), "the helper {} was ended", lines[0]);
        let _ = Command::new("kill").arg(&lines[0]).status();
    }

    #[test]
    #[cfg(unix)]
    fn every_line_arrives_when_they_outrun_the_reader() {
        let (lines, code, _) = run_script("seq 1 20000", 60);
        assert_eq!((lines.len(), code), (20000, Some(0)));
        assert_eq!(lines[19999], "20000");
    }
}
