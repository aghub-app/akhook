//! Runs one Claude Code hook call against a config:
//! `cargo run -p akhook-host --example run -- <config> <Hook> < input.json`

use std::{io::Read, path::PathBuf};

use akhook_claude_code::ClaudeCode;
use akhook_host::Host;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (Some(config), Some(hook)) = (args.next(), args.next()) else {
        return Err("usage: run <config> <Hook> < input.json".into());
    };
    let mut stdin = String::new();
    std::io::stdin()
        .read_to_string(&mut stdin)
        .map_err(|e| e.to_string())?;
    let mut host = Host::load(ClaudeCode, &PathBuf::from(config))?;
    let output = host.hook(&hook, &stdin)?;
    for diagnostic in &output.diagnostics {
        eprintln!("{diagnostic}");
    }
    println!("{}", output.stdout);
    std::process::exit(output.exit_code);
}
