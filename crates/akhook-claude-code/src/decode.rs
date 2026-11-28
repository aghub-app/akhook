use akhook_agent::DecodeError;
use akhook_schema::{Command, Event, File, FileAction, Kind, Tool, ToolKind};
use serde_json::{Map, Value};

pub fn event(agent: &'static str, hook: &str, input: &str) -> Result<Event, DecodeError> {
    let kind = crate::kind(hook).ok_or_else(|| DecodeError::UnknownHook {
        agent,
        hook: hook.to_owned(),
    })?;
    let invalid = |reason: String| DecodeError::Invalid {
        hook: hook.to_owned(),
        reason,
    };
    let value: Value = serde_json::from_str(input).map_err(|e| invalid(e.to_string()))?;
    let input = value
        .as_object()
        .ok_or_else(|| invalid("not a JSON object".into()))?;
    let text = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_owned);
    if let Some(name) = input.get("hook_event_name").and_then(Value::as_str)
        && name != hook
    {
        return Err(invalid(format!("hook_event_name is {name}")));
    }
    let cwd = text("cwd").ok_or_else(|| invalid("no cwd".into()))?;
    if !cwd.starts_with('/') {
        return Err(invalid(format!("cwd {cwd:?} is not absolute")));
    }
    let tool = match kind {
        Kind::ToolBefore | Kind::ToolAfter | Kind::ToolFailed | Kind::Permission => {
            Some(tool(input, &cwd).map_err(invalid)?)
        }
        _ => None,
    };
    Ok(Event {
        kind,
        agent: agent.to_owned(),
        session: text("session_id"),
        turn: None,
        tool,
        prompt: (kind == Kind::Prompt).then(|| text("prompt")).flatten(),
        last_message: matches!(kind, Kind::Stop | Kind::SubagentStop)
            .then(|| text("last_assistant_message"))
            .flatten(),
        cwd,
    })
}

fn tool(input: &Map<String, Value>, cwd: &str) -> Result<Tool, String> {
    let name = input
        .get("tool_name")
        .and_then(Value::as_str)
        .ok_or("no tool_name")?
        .to_owned();
    let args = input.get("tool_input").cloned().unwrap_or(Value::Null);
    let text = |key: &str| args.get(key).and_then(Value::as_str);
    let need = |key: &str| text(key).ok_or_else(|| format!("{name} input has no {key}"));
    let file = |path: &str, action, added: Option<String>| File {
        path: relative(cwd, path),
        action,
        added,
    };
    let (kind, files, command) = match name.as_str() {
        "Bash" => {
            let script = need("command")?;
            let command = Command {
                text: script.to_owned(),
                // Splitting the script into simple commands is not done yet.
                argv: Vec::new(),
            };
            (ToolKind::Shell, Vec::new(), Some(command))
        }
        "Edit" => {
            let added = need("new_string")?.to_owned();
            let edit = file(need("file_path")?, FileAction::Modify, Some(added));
            (ToolKind::Edit, vec![edit], None)
        }
        "MultiEdit" => {
            let added: Vec<&str> = args
                .get("edits")
                .and_then(Value::as_array)
                .ok_or("MultiEdit input has no edits")?
                .iter()
                .filter_map(|edit| edit.get("new_string").and_then(Value::as_str))
                .collect();
            let edit = file(
                need("file_path")?,
                FileAction::Modify,
                Some(added.join("\n")),
            );
            (ToolKind::Edit, vec![edit], None)
        }
        // Write creates the file or overwrites it; which one, only the file
        // system knows.
        "Write" => {
            let added = need("content")?.to_owned();
            let write = file(need("file_path")?, FileAction::Modify, Some(added));
            (ToolKind::Edit, vec![write], None)
        }
        "NotebookEdit" => {
            let added = text("new_source").map(str::to_owned);
            let edit = file(need("notebook_path")?, FileAction::Modify, added);
            (ToolKind::Edit, vec![edit], None)
        }
        "Read" => (ToolKind::Read, Vec::new(), None),
        "Glob" | "Grep" | "LS" => (ToolKind::Search, Vec::new(), None),
        "WebFetch" | "WebSearch" => (ToolKind::Web, Vec::new(), None),
        _ if name.starts_with("mcp__") => (ToolKind::Mcp, Vec::new(), None),
        _ => (ToolKind::Other, Vec::new(), None),
    };
    Ok(Tool {
        name,
        kind,
        input: args,
        files,
        command,
    })
}

/// The path relative to cwd when it is inside it.
fn relative(cwd: &str, path: &str) -> String {
    let base = cwd.trim_end_matches('/');
    match path
        .strip_prefix(base)
        .and_then(|rest| rest.strip_prefix('/'))
    {
        Some(inside) if !inside.is_empty() => inside.to_owned(),
        _ => path.to_owned(),
    }
}
