//! Background functions, in processes of their own: a call hands each one
//! to `akhook background <agent> --config <file>` and exits without waiting.
//! What the function returns goes to the store, for the session's next
//! event.

use std::{
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
};

use akhook_host::{Host, Job};

use crate::{
    agents::agent,
    hook::{REALMS, state},
    store::Sqlite,
};

/// Starts a process for the job and leaves it running. It is a process
/// group of its own, so an agent that ends the hook's group leaves it be;
/// what it says goes to background.log beside the state.
pub fn start(name: &str, config: &Path, job: &Job) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let log_path = state().with_file_name("background.log");
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| format!("{}: {e}", log_path.display()))?;
    let mut command = Command::new(exe);
    command
        .arg("background")
        .arg(name)
        .arg("--config")
        .arg(config)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(log);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let job = serde_json::to_vec(job).map_err(|e| e.to_string())?;
    child
        .stdin
        .take()
        .ok_or("no stdin")?
        .write_all(&job)
        .map_err(|e| e.to_string())
}

/// `akhook background`: runs the job on stdin.
pub fn run(name: &str, config: &Path) -> Result<(), String> {
    let mut stdin = String::new();
    std::io::stdin()
        .read_to_string(&mut stdin)
        .map_err(|e| e.to_string())?;
    let job: Job = serde_json::from_str(&stdin).map_err(|e| e.to_string())?;
    let host = Host::load(
        agent(name)?,
        config,
        Arc::new(Sqlite::open(&state())?),
        REALMS,
    )?;
    host.background(job)
}
