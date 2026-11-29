//! `akhook init <agent> [--global]`: registers akhook with an agent, in the
//! project (the current directory) or for the user. Claude Code and Codex
//! get `akhook <agent> hook <name>` for each hook the adapter answers;
//! OpenCode gets the plugin that forwards its hooks. Running it again adds
//! nothing, and nothing else in the agent's settings changes.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};

use crate::agents::agent;

/// What it wrote, for the user.
pub fn init(name: &str, global: bool) -> Result<String, String> {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    match name {
        "claude-code" => {
            let dir = if global { home() } else { PathBuf::from(".") };
            register(name, &dir.join(".claude/settings.json"))
        }
        "codex" => {
            let dir = match std::env::var_os("CODEX_HOME").filter(|_| global) {
                Some(codex) => PathBuf::from(codex),
                None if global => home().join(".codex"),
                None => PathBuf::from(".codex"),
            };
            register(name, &dir.join("hooks.json"))
                .map(|done| format!("{done}\nCodex runs hooks it trusts: review them with /hooks."))
        }
        "opencode" => {
            let dir = if global {
                home().join(".config/opencode")
            } else {
                PathBuf::from(".opencode")
            };
            let path = dir.join("plugins/akhook/index.js");
            write(&path, akhook_opencode::PLUGIN)?;
            Ok(format!("installed the plugin at {}", path.display()))
        }
        other => agent(other).map(|_| String::new()),
    }
}

/// Adds `akhook <agent> hook <name>` to a hooks file in the format Claude
/// Code and Codex share: `{"hooks": {"<Hook>": [{"hooks": [{"type":
/// "command", "command": ...}]}]}}`.
fn register(name: &str, path: &Path) -> Result<String, String> {
    let mut settings: Value = match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?,
        Err(_) => json!({}),
    };
    let hooks = settings
        .as_object_mut()
        .ok_or_else(|| format!("{} is not a JSON object", path.display()))?
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| format!("hooks in {} is not an object", path.display()))?;
    let mut added = 0;
    for hook in agent(name)?.hooks() {
        let command = format!("akhook {name} hook {hook}");
        let groups = hooks.entry(*hook).or_insert_with(|| json!([]));
        let groups = groups
            .as_array_mut()
            .ok_or_else(|| format!("hooks.{hook} is not an array"))?;
        let there = groups.iter().any(|group| {
            group["hooks"]
                .as_array()
                .is_some_and(|hooks| hooks.iter().any(|h| h["command"] == command.as_str()))
        });
        if !there {
            let mut entry = Map::new();
            entry.insert("type".into(), "command".into());
            entry.insert("command".into(), command.into());
            groups.push(json!({ "hooks": [entry] }));
            added += 1;
        }
    }
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())? + "\n";
    write(path, &text)?;
    Ok(format!("registered {added} hooks in {}", path.display()))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}
