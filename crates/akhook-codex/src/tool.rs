//! The tool hooks: PreToolUse, PermissionRequest and PostToolUse; and
//! Codex's tools.

use akhook_agent::{reason, relative};
use akhook_schema::{Answer, Decision, Event, File, FileAction, Moment, Tool, ToolKind};
use serde_json::Value;

use crate::{
    Hook,
    types::{PermissionRequest, PostToolUse, PreToolUse, Reply, ToolCall, Verdict},
};

impl ToolCall {
    fn event(&self, on: Moment) -> Result<Event, String> {
        let mut event = self.common.event(on)?;
        let mut tool = tool(&self.tool_name, &self.tool_input, &event.cwd)?;
        tool.id = self.tool_use_id.clone();
        tool.output = self.tool_response.clone();
        event.tool = Some(tool);
        Ok(event)
    }
}

impl Hook for PreToolUse {
    const NAME: &str = "PreToolUse";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::ToolBefore)
    }

    /// A deny keeps the call from running and tells the model the reason.
    /// A replacement is the input the call runs with, which Codex takes as
    /// `permissionDecision: "allow"` with `updatedInput`, and only so: an
    /// allow alone is refused, and so is ask. An allow is carried at
    /// PermissionRequest, where Codex asks for approval; an ask is dropped.
    /// Context goes to the model.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::context(Self::NAME, answer, true);
        match answer.decision {
            Some(Decision::Deny) => {
                let specific = reply.specific();
                specific.permission_decision = Some("deny");
                specific.permission_decision_reason = Some(reason(answer));
                reply.no_replace(answer);
                return reply;
            }
            Some(Decision::Ask) => reply.cannot("ask"),
            Some(Decision::Allow) | None => {}
        }
        if let Some(input) = &answer.replace {
            let specific = reply.specific();
            specific.permission_decision = Some("allow");
            specific.updated_input = Some(input.clone());
        }
        reply
    }
}

impl Hook for PermissionRequest {
    const NAME: &str = "PermissionRequest";

    /// The same moment as PreToolUse: the call is about to run, and Codex
    /// is about to ask the user to approve it.
    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::ToolBefore)
    }

    /// Allow or deny answers the approval instead of the user. Ask leaves
    /// it to the user, as without akhook. The input cannot change here.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::context(Self::NAME, answer, false);
        reply.no_replace(answer);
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

impl Hook for PostToolUse {
    const NAME: &str = "PostToolUse";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::ToolAfter)
    }

    /// On a deny Codex gives the model the reason in place of the tool's
    /// result (what the tool did is not undone). Context goes to the model.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::decision_block(Self::NAME, answer, true)
    }
}

/// A Codex tool call as an event's tool.
fn tool(name: &str, input: &Value, cwd: &str) -> Result<Tool, String> {
    let command = || {
        input
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{name} input has no command"))
    };
    let mut files = Vec::new();
    let mut shell = None;
    let kind = match name {
        // Codex reports its shell tools, unified exec too, as Bash.
        "Bash" => {
            shell = Some(command()?.to_owned());
            ToolKind::Shell
        }
        "apply_patch" => {
            files = patch_files(command()?, cwd);
            ToolKind::Edit
        }
        _ if name.starts_with("mcp__") => ToolKind::Mcp,
        _ => ToolKind::Other,
    };
    Ok(Tool {
        id: None,
        name: name.to_owned(),
        kind,
        input: input.clone(),
        files,
        command: shell,
        output: None,
        error: None,
    })
}

/// The files an `apply_patch` patch changes, in its order. Added and
/// updated files are writes with the patch's added lines; a moved file is
/// a delete of where it was and a write of where it goes. Lines the patch
/// format does not know are skipped.
fn patch_files(patch: &str, cwd: &str) -> Vec<File> {
    let mut files: Vec<(String, FileAction, Vec<&str>)> = Vec::new();
    for line in patch.lines() {
        if let Some(path) = line
            .strip_prefix("*** Add File: ")
            .or_else(|| line.strip_prefix("*** Update File: "))
        {
            files.push((path.trim().to_owned(), FileAction::Write, Vec::new()));
        } else if let Some(path) = line.strip_prefix("*** Delete File: ") {
            files.push((path.trim().to_owned(), FileAction::Delete, Vec::new()));
        } else if let Some(to) = line.strip_prefix("*** Move to: ") {
            if let Some((_, action, added)) = files.last_mut() {
                *action = FileAction::Delete;
                let added = std::mem::take(added);
                files.push((to.trim().to_owned(), FileAction::Write, added));
            }
        } else if let Some(text) = line.strip_prefix('+')
            && let Some((_, FileAction::Write, added)) = files.last_mut()
        {
            added.push(text);
        }
    }
    files
        .into_iter()
        .map(|(path, action, added)| File {
            path: relative(cwd, &path),
            action,
            added: (action == FileAction::Write).then(|| added.join("\n")),
        })
        .collect()
}
