use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};

use super::{Agent, claude, codex, cwd, field};
use crate::{event::Event, model::ToolAttempt};

/// OpenCode has no command hooks, only JavaScript plugins. `init` installs
/// `opencode.js` as one: it hands each plugin hook's input to
/// `akhook opencode hook <action>` and applies the answer, so everything
/// else happens here, as for the other agents.
pub struct OpenCode;

/// The plugin `init` installs.
pub const PLUGIN: &str = include_str!("opencode.js");

/// OpenCode's tools under Claude Code's names, which plugins' matchers and
/// scripts expect, with their arguments renamed (OpenCode's name first).
/// Matchers may also use OpenCode's own names.
struct Tool {
    native: &'static str,
    name: &'static str,
    renames: &'static [(&'static str, &'static str)],
    aliases: &'static [&'static str],
}

const fn tool(
    native: &'static str,
    name: &'static str,
    renames: &'static [(&'static str, &'static str)],
    aliases: &'static [&'static str],
) -> Tool {
    Tool {
        native,
        name,
        renames,
        aliases,
    }
}

const TOOLS: &[Tool] = &[
    tool("bash", "Bash", &[], &["bash"]),
    tool(
        "edit",
        "Edit",
        &[
            ("filePath", "file_path"),
            ("oldString", "old_string"),
            ("newString", "new_string"),
            ("replaceAll", "replace_all"),
        ],
        &["edit"],
    ),
    tool("write", "Write", &[("filePath", "file_path")], &["write"]),
    tool("read", "Read", &[("filePath", "file_path")], &["read"]),
    tool("glob", "Glob", &[], &["glob"]),
    tool("grep", "Grep", &[("include", "glob")], &["grep"]),
    tool("list", "LS", &[], &["list"]),
    tool("webfetch", "WebFetch", &[], &["webfetch"]),
    tool("websearch", "WebSearch", &[], &["websearch"]),
    tool("task", "Task", &[], &["task"]),
    tool("todowrite", "TodoWrite", &[], &["todowrite"]),
    tool(
        "apply_patch",
        "apply_patch",
        &[("patchText", "command")],
        &["Edit", "Write"],
    ),
];

impl Agent for OpenCode {
    fn name(&self) -> &'static str {
        "opencode"
    }

    fn settings_file(&self, global: bool, root: &Path) -> Result<PathBuf> {
        if global {
            let dirs = directories::BaseDirs::new().context("cannot locate home directory")?;
            // OpenCode reads ~/.config/opencode on every platform.
            Ok(dirs.home_dir().join(".config/opencode/plugins/akhook.js"))
        } else {
            Ok(root.join(".opencode/plugins/akhook.js"))
        }
    }

    /// The events the plugin hands akhook; see `opencode.js` for the
    /// OpenCode hook each comes from.
    fn events(&self) -> &'static [Event] {
        &[
            Event::PreToolUse,
            Event::PostToolUse,
            Event::UserPromptSubmit,
            Event::Stop,
            Event::SessionStart,
            Event::PreCompact,
        ]
    }

    fn event(&self, input: &str, event: Event) -> Result<Value> {
        let native: Value = serde_json::from_str(input).context("invalid hook JSON")?;
        let text = |name: &str| native.get(name).cloned().unwrap_or(Value::Null);
        let mut value = json!({
            "hook_event_name": event.name(),
            "session_id": text("sessionID"),
            "cwd": field(&native, "directory")?,
        });
        let object = value.as_object_mut().expect("object");
        if event.is_tool_event() {
            let tool = field(&native, "tool")?;
            let (name, args) = standard_tool(tool, native.get("args").unwrap_or(&Value::Null));
            object.insert("tool_name".into(), name.into());
            object.insert("tool_input".into(), args);
            object.insert("tool_use_id".into(), text("callID"));
        }
        match event {
            Event::PostToolUse => {
                object.insert("tool_response".into(), text("output"));
            }
            Event::UserPromptSubmit => {
                object.insert("prompt".into(), text("prompt"));
            }
            Event::SessionStart => {
                object.insert("source".into(), "startup".into());
            }
            Event::PreCompact => {
                object.insert("trigger".into(), "auto".into());
            }
            Event::Stop => {
                object.insert("stop_hook_active".into(), false.into());
            }
            _ => {}
        }
        object.retain(|_, value| !value.is_null());
        cwd(&value)?;
        Ok(value)
    }

    fn decode(&self, value: &Value) -> Result<Option<ToolAttempt>> {
        match field(value, "tool_name")? {
            "apply_patch" => codex::decode(value).map(Some),
            _ => claude::decode(value).map(Some),
        }
    }

    fn can_ask(&self) -> bool {
        false
    }

    fn tool_aliases(&self, tool: &str) -> &'static [&'static str] {
        TOOLS
            .iter()
            .find(|known| known.name == tool)
            .map_or(&[], |known| known.aliases)
    }

    /// The answer as what `opencode.js` applies: `block` (throws, so the
    /// tool or prompt does not go ahead), `args` (the tool's new arguments),
    /// `context` (added to the system prompt for the turn, or for the
    /// session on SessionStart, or to the compaction prompt), `output` and
    /// `append` (the tool result the model sees).
    fn encode(&self, event: Event, input: &Value, mut output: Map<String, Value>) -> Option<Value> {
        let mut answer = Map::new();
        let mut unsupported = Vec::new();
        let mut specific = match output.remove("hookSpecificOutput") {
            Some(Value::Object(map)) => map,
            _ => Map::new(),
        };
        specific.remove("hookEventName");
        let text = |value: Option<Value>| value.and_then(|v| v.as_str().map(str::to_owned));
        if let Some(message) = text(output.remove("systemMessage")) {
            eprintln!("akhook: {message}");
        }
        output.remove("suppressOutput");
        let blocked = output.get("decision") == Some(&json!("block"));
        let reason = text(output.remove("reason"));
        output.remove("decision");
        let context = text(specific.remove("additionalContext"));
        match event {
            Event::PreToolUse => {
                let decision = text(specific.remove("permissionDecision"));
                let reason = text(specific.remove("permissionDecisionReason"));
                match decision.as_deref() {
                    Some("deny") => {
                        answer.insert("block".into(), reason.unwrap_or_default().into());
                    }
                    Some("allow") | None => {
                        if let Some(Value::Object(updated)) = specific.remove("updatedInput") {
                            let tool = input.get("tool_name").and_then(Value::as_str);
                            answer.insert("args".into(), native_args(tool.unwrap_or(""), updated));
                        }
                    }
                    Some(other) => unsupported.push(format!("permissionDecision {other}")),
                }
                if context.is_some() {
                    unsupported.push("additionalContext".into());
                }
            }
            Event::PostToolUse => {
                if let Some(replacement) = specific.remove("updatedToolOutput") {
                    let replacement = match replacement {
                        Value::String(text) => text,
                        other => other.to_string(),
                    };
                    answer.insert("output".into(), replacement.into());
                }
                let notes: Vec<_> = [blocked.then_some(reason).flatten(), context]
                    .into_iter()
                    .flatten()
                    .collect();
                if !notes.is_empty() {
                    answer.insert("append".into(), notes.join("\n\n").into());
                }
            }
            Event::UserPromptSubmit => {
                if blocked {
                    answer.insert("block".into(), reason.unwrap_or_default().into());
                }
                if let Some(context) = context {
                    answer.insert("context".into(), context.into());
                }
            }
            Event::SessionStart | Event::PreCompact => {
                if let Some(context) = context {
                    answer.insert("context".into(), context.into());
                }
            }
            _ => {
                if blocked {
                    unsupported.push(format!("decision block on {}", event.name()));
                }
                if context.is_some() {
                    unsupported.push("additionalContext".into());
                }
            }
        }
        unsupported.extend(output.keys().cloned());
        unsupported.extend(
            specific
                .keys()
                .map(|key| format!("hookSpecificOutput.{key}")),
        );
        if !unsupported.is_empty() {
            eprintln!(
                "akhook: OpenCode does not support {} on {}; ignored",
                unsupported.join(", "),
                event.name()
            );
        }
        (!answer.is_empty()).then_some(Value::Object(answer))
    }
}

/// An OpenCode tool call as Claude Code's tool and arguments. Tools akhook
/// does not know (MCP tools, plugins' own) keep their names and arguments.
fn standard_tool(tool: &str, args: &Value) -> (String, Value) {
    let Some(Tool { name, renames, .. }) = TOOLS.iter().find(|known| known.native == tool) else {
        return (tool.into(), args.clone());
    };
    let mut args = args.clone();
    if let Some(object) = args.as_object_mut() {
        for (from, to) in *renames {
            if let Some(value) = object.remove(*from) {
                object.insert((*to).into(), value);
            }
        }
    }
    ((*name).into(), args)
}

/// Arguments a hook rewrote, back under OpenCode's names.
fn native_args(tool: &str, mut args: Map<String, Value>) -> Value {
    if let Some(Tool { renames, .. }) = TOOLS.iter().find(|known| known.name == tool) {
        for (from, to) in *renames {
            if let Some(value) = args.remove(*to) {
                args.insert((*from).into(), value);
            }
        }
    }
    Value::Object(args)
}

pub fn check_plugin(path: &Path) -> Result<bool> {
    match std::fs::read_to_string(path) {
        Ok(text) if text == PLUGIN => Ok(true),
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => bail!("reading {}: {error}", path.display()),
    }
}
