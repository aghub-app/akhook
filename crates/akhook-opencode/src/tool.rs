//! The tool hooks: `tool.execute.before` and `tool.execute.after`; and
//! OpenCode's tools.

use akhook_agent::{reason, relative};
use akhook_schema::{Answer, Decision, Event, File, FileAction, Moment, Tool, ToolKind};
use serde_json::{Value, json};

use crate::{
    Hook,
    types::{Ended, ExecuteAfter, ExecuteBefore, Reply, ToolCall},
};

impl ToolCall {
    fn event(&self, on: Moment) -> Result<Event, String> {
        let mut event = self.session.event(on);
        let mut tool = tool(self, &event.cwd)?;
        tool.id = Some(self.id.clone());
        event.tool = Some(tool);
        Ok(event)
    }
}

impl Hook for ExecuteBefore {
    const NAME: &str = "tool.execute.before";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::ToolBefore)
    }

    /// Deny: the plugin throws, so the call fails with the reason and the
    /// model goes on. Ask: the plugin asks the user through OpenCode's
    /// permission prompt. Allow: the call's own permission checks pass
    /// without asking. A replacement is the input the call runs with.
    /// OpenCode takes no context here.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::context(Self::NAME, answer, false);
        match answer.decision {
            None => {}
            Some(Decision::Allow) => reply.applied.allow = true,
            Some(Decision::Ask) => reply.applied.ask = Some(reason(answer)),
            Some(Decision::Deny) => reply.applied.deny = Some(reason(answer)),
        }
        reply.applied.input = answer.replace.clone();
        reply
    }
}

impl Hook for ExecuteAfter {
    const NAME: &str = "tool.execute.after";

    /// `tool.after`; a call that failed carries the error.
    fn event(&self) -> Result<Event, String> {
        let mut event = self.call.event(Moment::ToolAfter)?;
        let tool = event.tool.as_mut().expect("a tool call's event has a tool");
        match &self.ended {
            Ended::Completed { result } => tool.output = Some(result.clone()),
            Ended::Error { error } => tool.error = Some(error.message.clone()),
        }
        Ok(event)
    }

    /// A completed call: a replacement is the result the model sees (a
    /// string is its content); context, and the reason on a deny, are added
    /// to it. A failed call: context is added to the error; there is no
    /// result to reject or replace.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::context(Self::NAME, answer, true);
        let mut notes = std::mem::take(&mut reply.applied.context);
        match &self.ended {
            Ended::Completed { .. } => {
                if answer.decision == Some(Decision::Deny) {
                    notes.insert(0, reason(answer));
                } else if let Some(decision) = answer.decision {
                    reply.cannot(crate::types::decision_name(decision));
                }
                reply.applied.result = answer.replace.as_ref().map(|result| match result {
                    Value::String(content) => json!({ "content": content }),
                    result => result.clone(),
                });
            }
            Ended::Error { .. } => {
                if let Some(decision) = answer.decision {
                    reply.cannot(&format!(
                        "{} on a failed call",
                        crate::types::decision_name(decision)
                    ));
                }
                if answer.replace.is_some() {
                    reply.cannot("replace on a failed call");
                }
            }
        }
        if !notes.is_empty() {
            reply.applied.append = Some(notes.join("\n\n"));
        }
        reply
    }
}

/// An OpenCode tool call as an event's tool.
fn tool(call: &ToolCall, cwd: &str) -> Result<Tool, String> {
    let (name, input) = (call.tool.as_str(), &call.input);
    let text = |key: &str| {
        input
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{name} input has no {key}"))
    };
    let file = |path: &str, action, added: Option<&str>| File {
        path: relative(cwd, path),
        action,
        added: added.map(str::to_owned),
    };
    let mut files = Vec::new();
    let mut command = None;
    let kind = match name {
        // `bash` runs as `shell`.
        "shell" | "bash" => {
            command = Some(text("command")?.to_owned());
            ToolKind::Shell
        }
        "edit" => {
            files.push(file(
                text("path")?,
                FileAction::Write,
                Some(text("newString")?),
            ));
            ToolKind::Edit
        }
        "write" => {
            files.push(file(
                text("path")?,
                FileAction::Write,
                Some(text("content")?),
            ));
            ToolKind::Edit
        }
        "patch" => {
            files = patch_files(text("patchText")?)
                .into_iter()
                .map(|(path, action, added)| file(&path, action, added.as_deref()))
                .collect();
            ToolKind::Edit
        }
        "read" => {
            files.push(file(text("path")?, FileAction::Read, None));
            ToolKind::Read
        }
        "glob" | "grep" => ToolKind::Search,
        "webfetch" | "websearch" => ToolKind::Web,
        _ if call
            .namespace
            .as_deref()
            .is_some_and(|namespace| namespace != "opencode") =>
        {
            ToolKind::Mcp
        }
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

/// The files a patch touches, from its `*** Add File:`, `*** Update File:`
/// (and `*** Move to:`) and `*** Delete File:` headers, with the lines it
/// adds. A moved file is deleted at its old path and written at the new.
fn patch_files(patch: &str) -> Vec<(String, FileAction, Option<String>)> {
    let mut files: Vec<(String, FileAction, Option<String>)> = Vec::new();
    for line in patch.lines() {
        if let Some(path) = line.strip_prefix("*** Add File: ") {
            files.push((
                path.trim().to_owned(),
                FileAction::Write,
                Some(String::new()),
            ));
        } else if let Some(path) = line.strip_prefix("*** Update File: ") {
            files.push((
                path.trim().to_owned(),
                FileAction::Write,
                Some(String::new()),
            ));
        } else if let Some(path) = line.strip_prefix("*** Delete File: ") {
            files.push((path.trim().to_owned(), FileAction::Delete, None));
        } else if let Some(path) = line.strip_prefix("*** Move to: ") {
            if let Some(moved) = files.last_mut() {
                let added = moved.2.take();
                moved.1 = FileAction::Delete;
                files.push((path.trim().to_owned(), FileAction::Write, added));
            }
        } else if let Some(text) = line.strip_prefix('+')
            && let Some((_, FileAction::Write, Some(added))) = files.last_mut()
        {
            if !added.is_empty() {
                added.push('\n');
            }
            added.push_str(text);
        }
    }
    files
}
