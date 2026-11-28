//! Running an event's plugin hooks and merging what they answer, with the
//! semantics Claude Code and Codex give hooks.json: matchers, `if`, exit
//! codes, JSON or plain output, timeouts and `onFailure`. Every matching
//! hook starts at once; their answers are merged in load order.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use globset::GlobBuilder;
use regex::Regex;
use serde_json::{Map, Value, json};

use super::{Handler, Plugin, exec};
use crate::{
    agents::Agent,
    event::{Event, ExitTwo},
};

/// A permission decision of one hook (PreToolUse).
pub struct Permission {
    pub plugin: String,
    /// `allow`, `deny`, `ask` or `defer`.
    pub decision: String,
    pub reason: Option<String>,
}

#[derive(Default)]
pub struct Merged {
    /// The merged output, in the hooks' own format, without the permission
    /// decisions (see `permissions`).
    pub output: Map<String, Value>,
    pub permissions: Vec<Permission>,
    /// Fields several hooks set to different values, which cannot be
    /// merged: the first in load order is kept.
    pub conflicts: Vec<String>,
}

/// One hook to run: its plugin and handler.
struct Job<'a> {
    plugin: &'a Plugin,
    handler: &'a Handler,
}

pub fn run(
    plugins: &[Plugin],
    agent: &dyn Agent,
    event: Event,
    input: &Value,
    project_dir: &Path,
) -> Merged {
    let mut jobs = Vec::new();
    for plugin in plugins {
        for (name, group) in &plugin.hooks {
            if name != event.name() {
                continue;
            }
            match matches(agent, event, group.matcher.as_deref(), input) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(error) => {
                    eprintln!("akhook: plugin {}: {error}", plugin.name);
                    continue;
                }
            }
            for handler in &group.hooks {
                jobs.push(Job { plugin, handler });
            }
        }
    }
    let cwd = input
        .get("cwd")
        .and_then(Value::as_str)
        .map_or_else(|| project_dir.to_path_buf(), PathBuf::from);
    let payload = input.to_string();
    let results: Vec<_> = thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .iter()
            .map(|job| {
                let (payload, cwd) = (&payload, &cwd);
                scope.spawn(move || run_one(job, agent, event, input, payload, cwd, project_dir))
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err("hook panicked".into()))
            })
            .collect()
    });
    let mut merged = Merged::default();
    let mut failures = Vec::new();
    for (job, result) in jobs.iter().zip(results) {
        match result {
            Ok(Some(output)) => merge(&mut merged, event, &job.plugin.name, output),
            Ok(None) => {}
            Err(failure) => {
                let message = format!("plugin {} hook failed: {failure}", job.plugin.name);
                eprintln!("akhook: {message}");
                failures.push(message);
            }
        }
    }
    if !failures.is_empty() {
        append(
            &mut merged.output,
            "systemMessage",
            &failures.join("\n"),
            "\n",
        );
    }
    merged
}

/// Does the group's matcher take the event? Claude Code compares names
/// exactly when the matcher holds only letters, digits, `_`, `-`, spaces,
/// `,` and `|`, and as an unanchored regular expression otherwise; Codex
/// always uses a regular expression. Tools also match by their aliases.
fn matches(
    agent: &dyn Agent,
    event: Event,
    matcher: Option<&str>,
    input: &Value,
) -> Result<bool, String> {
    let Some(field) = event.matcher_field() else {
        return Ok(true);
    };
    let matcher = matcher.unwrap_or("").trim();
    if matcher.is_empty() || matcher == "*" {
        return Ok(true);
    }
    let Some(value) = input.get(field).and_then(Value::as_str) else {
        return Ok(false);
    };
    let mut names = vec![value];
    if event.is_tool_event() {
        names.extend(agent.tool_aliases(value));
    }
    let exact = !agent.regex_matchers()
        && matcher
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_- ,|".contains(c));
    if exact {
        let options: Vec<_> = matcher.split(['|', ',']).map(str::trim).collect();
        return Ok(names.iter().any(|name| options.contains(name)));
    }
    let pattern = Regex::new(matcher).map_err(|e| format!("invalid matcher {matcher}: {e}"))?;
    Ok(names.iter().any(|name| pattern.is_match(name)))
}

/// Claude Code's `if`: one permission rule, `Tool` or `Tool(pattern)`,
/// checked on tool events only. The pattern is a glob over a Bash command
/// (`git *`; a trailing `:*` matches a prefix) or the path of a file tool.
fn condition(rule: &str, agent: &dyn Agent, input: &Value) -> Result<bool, String> {
    let (tool, pattern) = match rule.split_once('(') {
        Some((tool, rest)) => (
            tool.trim(),
            Some(
                rest.strip_suffix(')')
                    .ok_or_else(|| format!("unsupported if {rule:?}"))?,
            ),
        ),
        None => (rule.trim(), None),
    };
    let name = input.get("tool_name").and_then(Value::as_str).unwrap_or("");
    if name != tool && !agent.tool_aliases(name).contains(&tool) {
        return Ok(false);
    }
    let Some(pattern) = pattern else {
        return Ok(true);
    };
    let args = input.get("tool_input").cloned().unwrap_or(Value::Null);
    let text = |key: &str| args.get(key).and_then(Value::as_str).map(str::to_owned);
    let (subject, pattern) = match tool {
        "Bash" => {
            let command = text("command").unwrap_or_default();
            match pattern.strip_suffix(":*") {
                Some(prefix) => return Ok(command.starts_with(prefix)),
                None => (command, pattern),
            }
        }
        "Edit" | "Write" | "Read" | "MultiEdit" | "NotebookEdit" => {
            let path = text("file_path")
                .or_else(|| text("notebook_path"))
                .unwrap_or_default();
            let cwd = input.get("cwd").and_then(Value::as_str).unwrap_or("");
            let relative = Path::new(&path)
                .strip_prefix(cwd)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or(path);
            (relative, pattern)
        }
        _ => {
            return Err(format!(
                "unsupported if {rule:?}: akhook checks Bash and file tools"
            ));
        }
    };
    let glob = GlobBuilder::new(pattern)
        .literal_separator(false)
        .build()
        .map_err(|e| format!("invalid if {rule:?}: {e}"))?
        .compile_matcher();
    Ok(glob.is_match(&subject)
        || glob.is_match(Path::new(&subject).file_name().unwrap_or_default()))
}

fn run_one(
    job: &Job,
    agent: &dyn Agent,
    event: Event,
    input: &Value,
    payload: &str,
    cwd: &Path,
    project_dir: &Path,
) -> Result<Option<Map<String, Value>>, String> {
    let Job { plugin, handler } = job;
    if let Some(rule) = &handler.condition
        && event.is_tool_event()
        && !condition(rule, agent, input)?
    {
        return Ok(None);
    }
    if handler.kind != "command" {
        return Err(format!(
            "{} hooks are not supported by akhook, only command hooks",
            handler.kind
        ));
    }
    if handler.async_rewake {
        return Err("asyncRewake is not supported by akhook".into());
    }
    let data = plugin_data(&plugin.name)?;
    let vars = [
        ("CLAUDE_PLUGIN_ROOT", plugin.root.as_path()),
        ("PLUGIN_ROOT", plugin.root.as_path()),
        ("CLAUDE_PLUGIN_DATA", data.as_path()),
        ("PLUGIN_DATA", data.as_path()),
        ("CLAUDE_PROJECT_DIR", project_dir),
    ];
    let expand = |text: &str| -> Result<String, String> {
        if text.contains("${user_config.") {
            return Err("${user_config.*} is not supported by akhook".into());
        }
        Ok(vars.iter().fold(text.to_owned(), |text, (name, value)| {
            text.replace(&format!("${{{name}}}"), &value.to_string_lossy())
        }))
    };
    let program = expand(
        handler
            .command
            .as_deref()
            .ok_or("command hook has no command")?,
    )?;
    let mut command = match &handler.args {
        Some(args) => {
            let mut command = Command::new(&program);
            for arg in args {
                command.arg(expand(arg)?);
            }
            command
        }
        None => {
            let shell = match handler.shell.as_deref() {
                None | Some("bash") => "bash",
                Some(other) => return Err(format!("shell {other} is not supported by akhook")),
            };
            let mut command = Command::new(shell);
            command.arg("-c").arg(&program);
            command
        }
    };
    command.current_dir(cwd);
    for (name, value) in vars {
        command.env(name, value);
    }
    if handler.background {
        // Runs on its own; nothing waits for it or reads its answer.
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            let _ = stdin.write_all(payload.as_bytes());
        }
        return Ok(None);
    }
    let timeout = handler
        .timeout
        .filter(|seconds| *seconds > 0.0)
        .map_or_else(|| agent.default_timeout(event), Duration::from_secs_f64);
    let output = exec::run(command, Some(payload.as_bytes().to_vec()), timeout)
        .map_err(|e| format!("{e:#}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let blocks = handler.on_failure.as_deref() == Some("block");
    let failed = |reason: String| -> Result<Option<Map<String, Value>>, String> {
        if blocks {
            Ok(Some(block(event, Map::new(), &reason)))
        } else {
            Err(reason)
        }
    };
    if output.timed_out {
        return failed(format!("timed out after {}s", timeout.as_secs_f64()));
    }
    let json = || -> Result<Map<String, Value>, String> {
        if stdout.starts_with('{') && stdout.ends_with('}') {
            serde_json::from_str(&stdout).map_err(|e| format!("invalid JSON output: {e}"))
        } else {
            Ok(Map::new())
        }
    };
    match output.code() {
        Some(0) => {
            if stdout.is_empty() {
                return Ok(None);
            }
            if stdout.starts_with('{') && stdout.ends_with('}') {
                return match json() {
                    Ok(map) => Ok(Some(map)),
                    Err(error) => failed(error),
                };
            }
            if event.plain_stdout_is_context() {
                let mut map = Map::new();
                map.insert(
                    "hookSpecificOutput".into(),
                    json!({"additionalContext": stdout}),
                );
                return Ok(Some(map));
            }
            Ok(None)
        }
        Some(2) if event.exit_two() != ExitTwo::None => {
            let reason = if stderr.is_empty() {
                format!("blocked by plugin {}", plugin.name)
            } else {
                stderr
            };
            Ok(Some(block(event, json().unwrap_or_default(), &reason)))
        }
        _ => failed(format!(
            "{}{}",
            output.status_text(),
            if stderr.is_empty() {
                String::new()
            } else {
                format!(": {stderr}")
            }
        )),
    }
}

/// The output as a blocking one: a denied tool call, or `decision: block`.
/// A reason the output already gives is kept.
fn block(event: Event, mut output: Map<String, Value>, reason: &str) -> Map<String, Value> {
    match event.exit_two() {
        ExitTwo::Deny => {
            let specific = output
                .entry("hookSpecificOutput")
                .or_insert_with(|| json!({}));
            if let Some(specific) = specific.as_object_mut() {
                specific.insert("permissionDecision".into(), "deny".into());
                specific
                    .entry("permissionDecisionReason")
                    .or_insert_with(|| reason.into());
            }
        }
        ExitTwo::Block => {
            output.insert("decision".into(), "block".into());
            output.entry("reason").or_insert_with(|| reason.into());
        }
        ExitTwo::None => {
            append(&mut output, "systemMessage", reason, "\n");
        }
    }
    output
}

fn merge(merged: &mut Merged, event: Event, plugin: &str, mut output: Map<String, Value>) {
    let mut specific = match output.remove("hookSpecificOutput") {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    specific.remove("hookEventName");
    if event == Event::PreToolUse {
        // The older top-level form Codex still accepts.
        let legacy = match output.get("decision").and_then(Value::as_str) {
            Some("block") => Some("deny"),
            Some("approve") => Some("allow"),
            _ => None,
        };
        if let Some(decision) = legacy {
            output.remove("decision");
            let reason = output.remove("reason");
            specific
                .entry("permissionDecision")
                .or_insert(decision.into());
            if let Some(reason) = reason {
                specific.entry("permissionDecisionReason").or_insert(reason);
            }
        }
        if let Some(decision) = specific.remove("permissionDecision") {
            let reason = specific
                .remove("permissionDecisionReason")
                .and_then(|r| r.as_str().map(str::to_owned));
            merged.permissions.push(Permission {
                plugin: plugin.into(),
                decision: decision.as_str().unwrap_or_default().into(),
                reason,
            });
        }
    }
    let out = &mut merged.output;
    for (key, value) in output {
        match key.as_str() {
            "continue" => {
                if value == Value::Bool(false) || !out.contains_key("continue") {
                    out.insert(key, value);
                }
            }
            "stopReason" | "systemMessage" | "reason" => {
                if let Some(text) = value.as_str() {
                    append(out, &key, text, "\n");
                }
            }
            "suppressOutput" => {
                if value == Value::Bool(true) || !out.contains_key(&key) {
                    out.insert(key, value);
                }
            }
            "decision" => {
                if value == "block" || !out.contains_key("decision") {
                    out.insert(key, value);
                }
            }
            _ => keep_first(out, &mut merged.conflicts, key, value),
        }
    }
    if specific.is_empty() {
        return;
    }
    let target = out
        .entry("hookSpecificOutput")
        .or_insert_with(|| json!({"hookEventName": event.name()}));
    let Some(target) = target.as_object_mut() else {
        return;
    };
    for (key, value) in specific {
        match key.as_str() {
            "additionalContext" => {
                if let Some(text) = value.as_str() {
                    append(target, &key, text, "\n\n");
                }
            }
            // PermissionRequest: any denial wins.
            "decision" if event == Event::PermissionRequest => {
                let denies = value.pointer("/behavior") == Some(&json!("deny"));
                if denies || !target.contains_key("decision") {
                    target.insert(key, value);
                }
            }
            _ => keep_first(target, &mut merged.conflicts, key, value),
        }
    }
}

fn keep_first(
    map: &mut Map<String, Value>,
    conflicts: &mut Vec<String>,
    key: String,
    value: Value,
) {
    match map.get(&key) {
        None => {
            map.insert(key, value);
        }
        Some(existing) if *existing == value => {}
        Some(_) => {
            if !conflicts.contains(&key) {
                conflicts.push(key);
            }
        }
    }
}

fn append(map: &mut Map<String, Value>, key: &str, text: &str, separator: &str) {
    if text.trim().is_empty() {
        return;
    }
    let joined = match map.get(key).and_then(Value::as_str) {
        Some(existing) if !existing.is_empty() => format!("{existing}{separator}{text}"),
        _ => text.to_owned(),
    };
    map.insert(key.into(), joined.into());
}

/// The plugin's persistent data directory, created on first use.
fn plugin_data(name: &str) -> Result<PathBuf, String> {
    let dir = crate::approval::state_dir()
        .map_err(|e| e.to_string())?
        .join("plugin-data")
        .join(name);
    fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    Ok(dir)
}
