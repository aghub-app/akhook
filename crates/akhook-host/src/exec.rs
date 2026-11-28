//! `ctx.exec`: a command run for a rule, in the event's cwd unless it says
//! otherwise, with a deadline.

use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Exec {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    cwd: Option<String>,
    stdin: Option<String>,
    #[serde(default = "thirty_seconds")]
    timeout_ms: u64,
}

fn thirty_seconds() -> u64 {
    30_000
}

/// `{ code, stdout, stderr }`; `code` is null when the command was killed.
pub fn run(exec: Exec, cwd: &str) -> Result<Value, String> {
    let mut child = Command::new(&exec.command)
        .args(&exec.args)
        .current_dir(exec.cwd.as_deref().unwrap_or(cwd))
        .stdin(if exec.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", exec.command))?;
    if let (Some(text), Some(mut stdin)) = (exec.stdin, child.stdin.take()) {
        thread::spawn(move || stdin.write_all(text.as_bytes()));
    }
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_string(&mut text);
            }
            text
        })
    };
    let stdout = read(child.stdout.take().map(|p| Box::new(p) as _));
    let stderr = read(child.stderr.take().map(|p| Box::new(p) as _));
    let deadline = Instant::now() + Duration::from_millis(exec.timeout_ms);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        thread::sleep(Duration::from_millis(5));
    };
    Ok(json!({
        "code": status.and_then(|s| s.code()),
        "stdout": stdout.join().unwrap_or_default(),
        "stderr": stderr.join().unwrap_or_default(),
    }))
}
