mod claude;
mod codex;
pub mod opencode;

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use clap::ValueEnum;
use serde_json::{Map, Value, json};

use crate::{
    event::Event,
    model::{Candidate, RuleHit, ToolAttempt},
    rules::LifecycleEvent,
};

pub use claude::Claude;
pub use codex::Codex;
pub use opencode::OpenCode;

/// An agent akhook runs for. Every hook is handled in one format, Claude
/// Code's (which Codex shares, and plugins' hooks.json is written for): an
/// adapter turns the agent's hook input into such an event, and the merged
/// answer back into what the agent understands.
pub trait Agent: Sync {
    /// The agent's name on the command line.
    fn name(&self) -> &'static str;
    fn settings_file(&self, global: bool, root: &Path) -> Result<PathBuf>;
    /// The events the agent has hooks for, which `init` registers.
    fn events(&self) -> &'static [Event];
    /// The agent's hook input as an event in the standard format.
    fn event(&self, input: &str, event: Event) -> Result<Value> {
        standard(input, event)
    }
    /// A tool call's candidates for the rules.
    fn decode(&self, event: &Value) -> Result<Option<ToolAttempt>>;
    /// Whether the agent can ask the user about a tool call itself; when it
    /// cannot, `ask` goes through one-time approvals.
    fn can_ask(&self) -> bool;
    /// Other names a matcher may use for the tool.
    fn tool_aliases(&self, _tool: &str) -> &'static [&'static str] {
        &[]
    }
    /// Whether matchers are always regular expressions (Codex), rather than
    /// exact names unless they contain other characters (Claude Code).
    fn regex_matchers(&self) -> bool {
        false
    }
    /// A hook's timeout when it sets none: Claude Code's defaults.
    fn default_timeout(&self, event: Event) -> Duration {
        match event {
            Event::UserPromptSubmit => Duration::from_secs(30),
            _ => Duration::from_secs(600),
        }
    }
    /// The timeout `init` gives akhook's own registration, in seconds.
    fn registration_timeout(&self, _event: Event) -> u64 {
        600
    }
    /// The answer, in the standard format, as the agent's output; the parts
    /// it cannot take are reported on stderr.
    fn encode(&self, _event: Event, _input: &Value, output: Map<String, Value>) -> Option<Value> {
        (!output.is_empty()).then_some(Value::Object(output))
    }
}

/// The command an agent's settings run for a hook event.
pub fn hook_command(agent: &dyn Agent, event: Event) -> String {
    format!("akhook {} hook {}", agent.name(), event.action())
}

pub fn reason(hits: &[RuleHit]) -> String {
    hits.iter()
        .map(|hit| format!("akhook [{}]: {}", hit.id, hit.message))
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum AgentKind {
    Claude,
    Codex,
    /// OpenCode, through the plugin `init` installs.
    #[value(name = "opencode")]
    OpenCode,
}

impl AgentKind {
    pub fn adapter(self) -> &'static dyn Agent {
        match self {
            Self::Claude => &Claude,
            Self::Codex => &Codex,
            Self::OpenCode => &OpenCode,
        }
    }
}

fn settings_path(global: bool, root: &Path, folder: &str, file: &str) -> Result<PathBuf> {
    if global {
        let home = directories::BaseDirs::new().context("cannot locate home directory")?;
        Ok(home.home_dir().join(folder).join(file))
    } else {
        Ok(root.join(folder).join(file))
    }
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a str> {
    value
        .get(name)
        .and_then(Value::as_str)
        .with_context(|| format!("missing or invalid {name}"))
}

/// Input already in the standard format (Claude Code, Codex). An
/// input without `hook_event_name` is taken as the event akhook was run for.
fn standard(input: &str, event: Event) -> Result<Value> {
    let mut value: Value = serde_json::from_str(input).context("invalid hook JSON")?;
    let object = value
        .as_object_mut()
        .context("hook input must be a JSON object")?;
    match object.get("hook_event_name").and_then(Value::as_str) {
        None => {
            object.insert("hook_event_name".into(), event.name().into());
        }
        Some(name) if name == event.name() => {}
        Some(name) => bail!("expected {} event, got {name}", event.name()),
    }
    cwd(&value)?;
    Ok(value)
}

pub fn cwd(value: &Value) -> Result<PathBuf> {
    let cwd = PathBuf::from(field(value, "cwd")?);
    if !cwd.is_absolute() {
        bail!("hook cwd must be absolute");
    }
    Ok(cwd)
}

/// The call as a `tool_call` candidate: every tool call is one, whatever
/// else the adapter makes of it.
fn tool_call(value: &Value) -> Result<Candidate> {
    Ok(Candidate::ToolCall {
        name: field(value, "tool_name")?.into(),
        args: value.get("tool_input").cloned().unwrap_or(Value::Null),
    })
}

/// A lifecycle event's fields for the lifecycle rules (prompt_submit, stop).
pub fn lifecycle_event(value: &Value) -> Result<LifecycleEvent> {
    let text = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_owned);
    Ok(LifecycleEvent {
        cwd: cwd(value)?,
        session_id: text("session_id"),
        turn_id: text("turn_id"),
        model: text("model"),
        prompt: text("prompt"),
        last_assistant_message: text("last_assistant_message"),
    })
}

fn attempt(value: &Value, cwd: PathBuf, candidates: Vec<Candidate>) -> ToolAttempt {
    ToolAttempt {
        cwd,
        call_id: value
            .get("tool_use_id")
            .and_then(Value::as_str)
            .map(str::to_owned),
        candidates,
    }
}

/// A PreToolUse permission decision in the standard format.
pub fn decision(decision: &str, reason: &str) -> Map<String, Value> {
    let Value::Object(map) = json!({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": decision,
        "permissionDecisionReason": reason
    }}) else {
        unreachable!()
    };
    map
}

fn resolve(cwd: &Path, name: &str) -> PathBuf {
    let path = Path::new(name);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}
