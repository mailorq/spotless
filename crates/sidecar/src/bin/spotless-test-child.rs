// SPDX-License-Identifier: GPL-3.0-or-later
//! A child process for the sidecar tests. It is not shipped with the application.
use std::io::Write;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

fn number(args: &[String], index: usize) -> u64 {
    args.get(index)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

fn flood(mut out: impl Write) -> ExitCode {
    let chunk = vec![b'x'; 64 * 1024];
    while out.write_all(&chunk).is_ok() {}
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("echo") => {
            for arg in &args[1..] {
                println!("{arg}");
            }
        }
        Some("env") => {
            for (key, value) in std::env::vars_os() {
                println!("{}={}", key.to_string_lossy(), value.to_string_lossy());
            }
        }
        Some("cwd") => match std::env::current_dir() {
            Ok(dir) => println!("{}", dir.display()),
            Err(_) => return ExitCode::FAILURE,
        },
        Some("exit") => return ExitCode::from(u8::try_from(number(&args, 1)).unwrap_or(1)),
        Some("sleep") => thread::sleep(Duration::from_millis(number(&args, 1))),
        // Leaves a sleeping child behind that keeps the inherited output pipes open.
        Some("orphan") => {
            let Ok(exe) = std::env::current_exe() else {
                return ExitCode::FAILURE;
            };
            let sleep = number(&args, 1).to_string();
            if std::process::Command::new(exe)
                .args(["sleep", &sleep])
                .spawn()
                .is_err()
            {
                return ExitCode::FAILURE;
            }
            println!("parent");
        }
        Some("flood") => return flood(std::io::stdout().lock()),
        Some("flood-stderr") => return flood(std::io::stderr().lock()),
        _ => return ExitCode::from(2),
    }
    ExitCode::SUCCESS
}
