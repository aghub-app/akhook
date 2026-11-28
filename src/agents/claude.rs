use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::Value;

use super::{Agent, attempt, cwd, field, resolve, settings_path, tool_call};
use crate::{
    event::Event,
    model::{Candidate, FileAction, ToolAttempt},
};

pub struct Claude;

impl Agent for Claude {
    fn name(&self) -> &'static str {
        "claude"
    }

    fn settings_file(&self, global: bool, root: &Path) -> Result<PathBuf> {
        settings_path(global, root, ".claude", "settings.json")
    }

    fn events(&self) -> &'static [Event] {
        &[
            Event::PreToolUse,
            Event::PostToolUse,
            Event::PostToolUseFailure,
            Event::PermissionRequest,
            Event::UserPromptSubmit,
            Event::Stop,
            Event::SubagentStart,
            Event::SubagentStop,
            Event::SessionStart,
            Event::SessionEnd,
            Event::PreCompact,
            Event::PostCompact,
            Event::Notification,
        ]
    }

    fn decode(&self, value: &Value) -> Result<Option<ToolAttempt>> {
        decode(value).map(Some)
    }

    fn can_ask(&self) -> bool {
        true
    }
}

/// Candidates of a tool call with Claude Code's tools: Bash, Edit, Write.
pub fn decode(value: &Value) -> Result<ToolAttempt> {
    let tool = field(value, "tool_name")?;
    let cwd = cwd(value)?;
    let call = tool_call(value)?;
    if !matches!(tool, "Bash" | "Edit" | "Write") {
        return Ok(attempt(value, cwd, vec![call]));
    }
    let payload = value.get("tool_input").context("missing tool_input")?;
    let candidate = match tool {
        "Bash" => Candidate::ShellExec {
            command: field(payload, "command")?.into(),
        },
        "Edit" => Candidate::FileChange {
            path: resolve(&cwd, field(payload, "file_path")?),
            action: FileAction::Modify,
            added_text: Some(field(payload, "new_string")?.into()),
        },
        "Write" => {
            let path = resolve(&cwd, field(payload, "file_path")?);
            let action = if path.exists() {
                FileAction::Modify
            } else {
                FileAction::Create
            };
            Candidate::FileChange {
                path,
                action,
                added_text: Some(field(payload, "content")?.into()),
            }
        }
        _ => unreachable!(),
    };
    Ok(attempt(value, cwd, vec![candidate, call]))
}
