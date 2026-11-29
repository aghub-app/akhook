//! Runs an example's cases in name order through one host per agent and
//! prints each output; with `--update`, writes them into the cases as what
//! they should get:
//! `cargo run -p akhook-host --example cases -- examples/state [--update]`
//!
//! A case's `"agent"` names the adapter it is for; Claude Code's when it
//! names none.

use std::{collections::BTreeMap, fs, path::PathBuf};

use akhook_agent::Agent;
use akhook_claude_code::ClaudeCode;
use akhook_codex::Codex;
use akhook_host::Host;
use akhook_opencode::OpenCode;
use serde_json::Value;

/// The adapter a case's `"agent"` names; Claude Code's when it names none.
fn agent(name: &str) -> Result<Box<dyn Agent>, String> {
    Ok(match name {
        "claude-code" => Box::new(ClaudeCode),
        "codex" => Box::new(Codex),
        "opencode" => Box::new(OpenCode),
        other => return Err(format!("no adapter {other:?}")),
    })
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().ok_or("usage: cases <example> [--update]")?)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let update = args.next().as_deref() == Some("--update");
    let mut hosts = BTreeMap::new();
    let mut cases: Vec<_> = fs::read_dir(dir.join("cases"))
        .map_err(|e| e.to_string())?
        .map(|case| case.unwrap().path())
        .collect();
    cases.sort();
    for path in cases {
        let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let mut case: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let input = case["input"]
            .to_string()
            .replace("{{example}}", &dir.display().to_string());
        let agent_name = case["agent"].as_str().unwrap_or("claude-code").to_owned();
        if !hosts.contains_key(&agent_name) {
            let host = Host::load(agent(&agent_name)?, &dir.join("akhook.config.js"))?;
            hosts.insert(agent_name.clone(), host);
        }
        let host = &hosts[&agent_name];
        host.wait();
        let output = host.hook(case["hook"].as_str().unwrap_or_default(), &input)?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        println!(
            "{name}: {}",
            if output.stdout.is_empty() {
                "—"
            } else {
                &output.stdout
            }
        );
        for diagnostic in &output.diagnostics {
            println!("  ! {diagnostic}");
        }
        if update {
            case["stdout"] = match output.stdout.as_str() {
                "" => Value::Null,
                stdout => serde_json::from_str(stdout).map_err(|e| e.to_string())?,
            };
            let text = serde_json::to_string_pretty(&case).map_err(|e| e.to_string())? + "\n";
            fs::write(&path, text).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
