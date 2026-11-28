//! Running a child with input on stdin and a deadline: on timeout its whole
//! process group is killed, so a hook's own children cannot keep it alive.

use std::{
    io::{Read, Write},
    os::unix::process::{CommandExt, ExitStatusExt},
    process::{Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};

pub struct Output {
    pub status: Option<ExitStatus>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
}

impl Output {
    pub fn success(&self) -> bool {
        self.status.is_some_and(|status| status.success())
    }

    pub fn code(&self) -> Option<i32> {
        self.status.and_then(|status| status.code())
    }

    pub fn status_text(&self) -> String {
        match self.status {
            _ if self.timed_out => "timed out".into(),
            Some(status) => match (status.code(), status.signal()) {
                (Some(code), _) => format!("exit {code}"),
                (None, Some(signal)) => format!("signal {signal}"),
                _ => status.to_string(),
            },
            None => "no status".into(),
        }
    }
}

pub fn run(mut command: Command, input: Option<Vec<u8>>, timeout: Duration) -> Result<Output> {
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = command.spawn().context("starting process")?;
    let group = child.id() as i32;
    let writer = child.stdin.take().map(|mut stdin| {
        let input = input.unwrap_or_default();
        // A child may exit without reading its input.
        thread::spawn(move || {
            let _ = stdin.write_all(&input);
        })
    });
    let (sender, pipes) = mpsc::channel();
    let read = |index: usize, mut pipe: Box<dyn Read + Send>| {
        let sender = sender.clone();
        thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = pipe.read_to_end(&mut buffer);
            let _ = sender.send((index, buffer));
        });
    };
    read(0, Box::new(child.stdout.take().expect("piped stdout")));
    read(1, Box::new(child.stderr.take().expect("piped stderr")));
    drop(sender);
    let deadline = Instant::now() + timeout;
    // SAFETY: kill(2) on the child's own process group.
    let kill = || unsafe {
        libc::kill(-group, libc::SIGKILL);
    };
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if Instant::now() >= deadline {
            timed_out = true;
            kill();
            break child.wait().ok();
        }
        thread::sleep(Duration::from_millis(5));
    };
    // The output is complete when the pipes close, which a background
    // process the child left may delay until the deadline.
    let mut output = [Vec::new(), Vec::new()];
    for _ in 0..2 {
        let wait = deadline.saturating_duration_since(Instant::now());
        match pipes.recv_timeout(wait) {
            Ok((index, buffer)) => output[index] = buffer,
            Err(_) => {
                timed_out = true;
                kill();
                if let Ok((index, buffer)) = pipes.recv() {
                    output[index] = buffer;
                }
            }
        }
    }
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let [stdout, stderr] = output;
    Ok(Output {
        status,
        stdout,
        stderr,
        timed_out,
    })
}
