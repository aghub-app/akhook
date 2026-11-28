//! The tool hooks: PreToolUse, PostToolUse, PostToolUseFailure and
//! PermissionRequest; and Claude Code's tools.

use akhook_agent::{reason, relative};
use akhook_schema::{Answer, Command, Decision, Event, File, FileAction, Kind, Tool, ToolKind};
use serde_json::Value;

use crate::{
    Hook,
    types::{
        PermissionRequest, PostToolUse, PostToolUseFailure, PreToolUse, Reply, ToolCall, Verdict,
        decision_name,
    },
};

impl ToolCall {
    fn event(&self, kind: Kind) -> Result<Event, String> {
        let mut event = self.common.event(kind)?;
        event.tool = Some(tool(&self.tool_name, &self.tool_input, &event.cwd)?);
        Ok(event)
    }
}

impl Hook for PreToolUse {
    const NAME: &str = "PreToolUse";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::ToolBefore)
    }

    /// `permissionDecision`: Claude Code runs the call (allow, skipping
    /// its own permission prompt), asks the user (ask) or does not run it
    /// and tells the model the reason (deny). Context goes to the model.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::context(Self::NAME, answer, true);
        if let Some(decision) = answer.decision {
            let specific = reply.specific();
            specific.permission_decision = Some(decision_name(decision));
            specific.permission_decision_reason = Some(reason(answer));
        }
        reply
    }
}

impl Hook for PostToolUse {
    const NAME: &str = "PostToolUse";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::ToolAfter)
    }

    /// The call has run. On a deny Claude Code shows the model the reason
    /// with the result; context goes to the model.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::decision_block(Self::NAME, answer, true)
    }
}

impl Hook for PostToolUseFailure {
    const NAME: &str = "PostToolUseFailure";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::ToolFailed)
    }

    /// The call has failed. Context goes to the model; nothing to decide.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, true)
    }
}

impl Hook for PermissionRequest {
    const NAME: &str = "PermissionRequest";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::Permission)
    }

    /// Claude Code is about to show the user a permission prompt: allow or
    /// deny answers it instead; ask leaves it to the user, as without akhook.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::context(Self::NAME, answer, false);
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
