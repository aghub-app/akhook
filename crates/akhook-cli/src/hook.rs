//! `akhook <agent> hook <name>`: one hook call, one process. The config is
//! the nearest akhook.config.ts or .js from the event's cwd up, unless one
//! is given; without one there is nothing to answer.

use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use akhook_host::Host;

use crate::{agents::agent, store::Sqlite};

/// How many realms a process's host keeps: it answers one call, or runs
/// one background function.
pub const REALMS: usize = 1;

const CONFIGS: [&str; 2] = ["akhook.config.ts", "akhook.config.js"];

/// Answers the call on stdin, and gives the exit code for the agent.
pub fn hook(name: &str, hook: &str, config: Option<PathBuf>) -> Result<i32, String> {
    let mut stdin = String::new();
    std::io::stdin()
        .read_to_string(&mut stdin)
        .map_err(|e| e.to_string())?;
    let agent = agent(name)?;
    let cwd = agent
        .receive(hook, &stdin)
        .map_err(|e| e.to_string())?
        .event()
        .cwd
        .clone();
    let Some(config) = config.or_else(|| find(Path::new(&cwd))) else {
        return Ok(0);
    };
    let host = Host::load(agent, &config, Arc::new(Sqlite::open(&state())?), REALMS)?;
    let answered = host.hook(hook, &stdin)?;
    for diagnostic in &answered.output.diagnostics {
        eprintln!("{diagnostic}");
    }
    let mut stdout = std::io::stdout();
    stdout
        .write_all(answered.output.stdout.as_bytes())
        .and_then(|()| stdout.flush())
        .map_err(|e| e.to_string())?;
    for job in &answered.background {
        crate::background::start(name, &config, job)?;
    }
    Ok(answered.output.exit_code)
}

/// The nearest config from `dir` up.
pub fn find(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .flat_map(|dir| CONFIGS.map(|name| dir.join(name)))
        .find(|path| path.is_file())
}

/// Where state lives: $XDG_STATE_HOME/akhook/state.db, or
/// ~/.local/state/akhook/state.db.
pub fn state() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state")
        });
    base.join("akhook").join("state.db")
}
