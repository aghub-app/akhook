//! The tool hooks: PreToolUse, PermissionRequest, PostToolUse and
//! PostToolUseFailure; and Claude Code's tools.

use akhook_agent::{reason, relative};
use akhook_schema::{Answer, Command, Decision, Event, File, FileAction, Moment, Tool, ToolKind};
use serde_json::Value;

use crate::{
    Hook,
    types::{
        PermissionRequest, PostToolUse, PostToolUseFailure, PreToolUse, Reply, ToolCall, Verdict,
        decision_name,
    },
};

impl ToolCall {
    fn event(&self, on: Moment) -> Result<Event, String> {
        let mut event = self.common.event(on)?;
        let mut tool = tool(&self.tool_name, &self.tool_input, &event.cwd)?;
        tool.id = self.tool_use_id.clone();
        tool.output = self.tool_response.clone();
        tool.error = self.error.clone();
        event.tool = Some(tool);
        Ok(event)
    }
}

impl Hook for PreToolUse {
    const NAME: &str = "PreToolUse";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::ToolBefore)
    }

    /// `permissionDecision`: Claude Code runs the call (allow, skipping
    /// its own permission prompt), asks the user (ask) or does not run it
    /// and tells the model the reason (deny). A replacement is the input
    /// the call runs with. Context goes to the model.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::context(Self::NAME, answer, true);
        if let Some(decision) = answer.decision {
            let specific = reply.specific();
            specific.permission_decision = Some(decision_name(decision));
            specific.permission_decision_reason = Some(reason(answer));
        }
        if let Some(input) = &answer.replace {
            reply.specific().updated_input = Some(input.clone());
        }
        reply
    }
}

impl Hook for PermissionRequest {
    const NAME: &str = "PermissionRequest";

    /// The same moment as PreToolUse: the call is about to run, and Claude
    /// Code is about to ask the user about it.
    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::ToolBefore)
    }

    /// Allow or deny answers the permission prompt instead of the user; an
    /// allow may carry the input to run with. Ask leaves it to the user, as
    /// without akhook.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::context(Self::NAME, answer, false);
        let verdict = match answer.decision {
            None | Some(Decision::Ask) => {
                reply.no_replace(answer);
                return reply;
            }
            Some(Decision::Allow) => Verdict {
                behavior: "allow",
                updated_input: answer.replace.clone(),
                message: None,
            },
            Some(Decision::Deny) => Verdict {
                behavior: "deny",
                updated_input: None,
                message: Some(reason(answer)),
            },
        };
        reply.specific().decision = Some(verdict);
        reply
    }
}

impl Hook for PostToolUse {
    const NAME: &str = "PostToolUse";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::ToolAfter)
    }

    /// On a deny Claude Code shows the model the reason with the result. A
    /// replacement is the output the model sees. Context goes to the model.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::decision_block(Self::NAME, answer, true);
        if let Some(output) = &answer.replace {
            reply.specific().updated_tool_output = Some(output.clone());
        }
        reply
    }
}

impl Hook for PostToolUseFailure {
    const NAME: &str = "PostToolUseFailure";

    /// `tool.after` for a call that failed: the event carries the error.
    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::ToolAfter)
    }

    /// Context goes to the model; nothing to decide or replace.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, true)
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
    let file = |key: &str, action, added: Option<String>| -> Result<Vec<File>, String> {
        Ok(vec![File {
            path: relative(cwd, text(key)?),
            action,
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
            files = file(
                "file_path",
                FileAction::Write,
                Some(text("new_string")?.to_owned()),
            )?;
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
            files = file("file_path", FileAction::Write, Some(added))?;
            ToolKind::Edit
        }
        "Write" => {
            files = file(
                "file_path",
                FileAction::Write,
                Some(text("content")?.to_owned()),
            )?;
            ToolKind::Edit
        }
        "NotebookEdit" => {
            let added = input
                .get("new_source")
                .and_then(Value::as_str)
                .map(str::to_owned);
            files = file("notebook_path", FileAction::Write, added)?;
            ToolKind::Edit
        }
        "Read" => {
            files = file("file_path", FileAction::Read, None)?;
            ToolKind::Read
        }
        "Glob" | "Grep" | "LS" => ToolKind::Search,
        "WebFetch" | "WebSearch" => ToolKind::Web,
        _ if name.starts_with("mcp__") => ToolKind::Mcp,
        _ => ToolKind::Other,
    };
    Ok(Tool {
        id: None,
        name: name.to_owned(),
        kind,
        input: input.clone(),
        files,
        command,
        output: None,
        error: None,
    })
}
