//! The tool hooks: PreToolUse, PostToolUse, PostToolUseFailure and
//! PermissionRequest; and Claude Code's tools.

use akhook_agent::{reason, relative};
use akhook_schema::{Answer, Command, Decision, Event, File, FileAction, Kind, Tool, ToolKind};
use serde::Deserialize;
use serde_json::Value;

use crate::types::{Common, Reply, Verdict, decision_name};

/// The input of the tool hooks.
#[derive(Debug, Deserialize)]
pub struct ToolCall {
    #[serde(flatten)]
    pub common: Common,
    pub tool_name: String,
    #[serde(default)]
    pub tool_input: Value,
}

impl ToolCall {
    pub fn event(&self, kind: Kind) -> Result<Event, String> {
        let mut event = self.common.event(kind)?;
        event.tool = Some(tool(&self.tool_name, &self.tool_input, &event.cwd)?);
        Ok(event)
    }
}

/// PreToolUse: allow, ask or deny the call, with the reason.
pub fn pre_tool_use(name: &'static str, answer: &Answer) -> Reply {
    let mut reply = Reply::context(name, answer, true);
    if let Some(decision) = answer.decision {
        let specific = reply.specific();
        specific.permission_decision = Some(decision_name(decision));
        specific.permission_decision_reason = Some(reason(answer));
    }
    reply
}

/// PermissionRequest: allow or deny it; ask is what Claude Code does anyway.
pub fn permission_request(name: &'static str, answer: &Answer) -> Reply {
    let mut reply = Reply::context(name, answer, false);
    let verdict = match answer.decision {
        None | Some(Decision::Ask) => return reply,
        Some(Decision::Allow) => Verdict {
            behavior: "allow",
            message: None,
        },
        Some(Decision::Deny) => Verdict {
            behavior: "deny",
            message: Some(reason(answer)),
        },
    };
    reply.specific().decision = Some(verdict);
    reply
}

/// A Claude Code tool call as an event's tool.
fn tool(name: &str, input: &Value, cwd: &str) -> Result<Tool, String> {
    let text = |key: &str| {
        input
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{name} input has no {key}"))
    };
    let file = |key: &str, added: Option<String>| -> Result<Vec<File>, String> {
        Ok(vec![File {
            path: relative(cwd, text(key)?),
            action: FileAction::Modify,
            added,
        }])
    };
    let mut files = Vec::new();
    let mut command = None;
    let kind = match name {
        "Bash" => {
            command = Some(Command {
                text: text("command")?.to_owned(),
                // Splitting the script into simple commands is not done yet.
                argv: Vec::new(),
            });
            ToolKind::Shell
        }
        "Edit" => {
            files = file("file_path", Some(text("new_string")?.to_owned()))?;
            ToolKind::Edit
        }
        "MultiEdit" => {
            let edits = input
                .get("edits")
                .and_then(Value::as_array)
                .ok_or("MultiEdit input has no edits")?;
            let added = edits
                .iter()
                .map(|edit| {
                    edit.get("new_string")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join("\n");
            files = file("file_path", Some(added))?;
            ToolKind::Edit
        }
        // Write creates the file or overwrites it; which one, only the file
        // system knows.
        "Write" => {
            files = file("file_path", Some(text("content")?.to_owned()))?;
            ToolKind::Edit
        }
        "NotebookEdit" => {
            let added = input
                .get("new_source")
                .and_then(Value::as_str)
                .map(str::to_owned);
            files = file("notebook_path", added)?;
            ToolKind::Edit
        }
        "Read" => ToolKind::Read,
        "Glob" | "Grep" | "LS" => ToolKind::Search,
        "WebFetch" | "WebSearch" => ToolKind::Web,
        _ if name.starts_with("mcp__") => ToolKind::Mcp,
        _ => ToolKind::Other,
    };
    Ok(Tool {
        name: name.to_owned(),
        kind,
        input: input.clone(),
        files,
        command,
    })
}
