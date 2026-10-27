// SPDX-License-Identifier: GPL-3.0-or-later
use std::ffi::OsStr;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::RunError;
use crate::tool::Tool;

/// How often a running process is checked for exit, cancellation, the deadline and output
/// overflow.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug)]
pub struct RunLimits {
    pub timeout: Duration,
    pub max_stdout: usize,
    pub max_stderr: usize,
}

/// Cooperative cancellation shared with the caller.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Debug)]
pub struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Kills and reaps the process when dropped, so no early return or panic leaves it running.
/// For a process that was already waited for both calls do nothing.
struct Running(Option<Child>);

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Runs `tool` with `args` and an emptied environment whose temporary directory is `temp`.
/// The process gets no stdin and no console window, and it is killed when it runs out of
/// time, is cancelled, or writes more than its output limit. It runs in the directory of its
/// binary: Windows refuses to start a process in a working directory longer than
/// `MAX_PATH`, which a work directory inside a deep library can be.
pub fn run(
    tool: &Tool,
    args: &[&OsStr],
    temp: &Path,
    limits: &RunLimits,
    cancel: &Cancel,
) -> Result<Output, RunError> {
    tool.ensure_unchanged()?;
    let mut command = Command::new(tool.path());
    command
        .args(args)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = tool.path().parent() {
        command.current_dir(dir);
    }
    configure(&mut command, temp);

    let mut running = Running(Some(command.spawn().map_err(RunError::Spawn)?));
    let child = running.0.as_mut().ok_or(RunError::Cancelled)?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let overflow = AtomicBool::new(false);
    let started = Instant::now();
    thread::scope(|scope| {
        let out = scope.spawn(|| collect(stdout, limits.max_stdout, &overflow));
        let err = scope.spawn(|| collect(stderr, limits.max_stderr, &overflow));
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => {}
                Err(error) => break Err(RunError::Wait(error)),
            }
            let stop = if cancel.is_cancelled() {
                Some(RunError::Cancelled)
            } else if overflow.load(Ordering::SeqCst) {
                Some(RunError::OutputTooLarge)
            } else if started.elapsed() >= limits.timeout {
                Some(RunError::TimedOut)
            } else {
                None
            };
            if let Some(reason) = stop {
                let _ = child.kill();
                let _ = child.wait();
                break Err(reason);
            }
            thread::sleep(POLL_INTERVAL);
        };
        // The pipes close once the process is gone, which ends both readers.
        let stdout = out.join().unwrap_or_default();
        let stderr = err.join().unwrap_or_default();
        let status = status?;
        if overflow.load(Ordering::SeqCst) {
            return Err(RunError::OutputTooLarge);
        }
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    })
}

/// Reads a pipe to its end, keeping at most `limit` bytes; more than that raises `overflow`.
fn collect(pipe: Option<impl Read>, limit: usize, overflow: &AtomicBool) -> Vec<u8> {
    let mut kept = Vec::new();
    let Some(mut pipe) = pipe else {
        return kept;
    };
    let mut buffer = [0u8; 8192];
    loop {
        match pipe.read(&mut buffer) {
            Ok(0) | Err(_) => return kept,
            Ok(read) => {
                if kept.len() + read > limit {
                    overflow.store(true, Ordering::SeqCst);
                } else {
                    kept.extend_from_slice(&buffer[..read]);
                }
            }
        }
    }
}

#[cfg(windows)]
fn configure(command: &mut Command, temp: &Path) {
    use std::os::windows::process::CommandExt;
    // A console program started from a GUI process would otherwise open a console window.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
    // Some system libraries fail to initialize without SystemRoot.
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    command.env("TEMP", temp).env("TMP", temp);
}

#[cfg(not(windows))]
fn configure(command: &mut Command, temp: &Path) {
    command.env("TMPDIR", temp);
}
