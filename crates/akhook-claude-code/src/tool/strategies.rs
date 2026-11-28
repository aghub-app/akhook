//! Claude Code's tools, one strategy each.

use akhook_agent::{Cx, Derived, Kinded, ToolStrategy, Tools};
use akhook_schema::{Command, File, FileAction, ToolKind};
use serde_json::Value;

/// Claude Code's own tools.
pub fn tools() -> Tools {
    Tools::new()
        .named("Bash", Bash)
        .named("Edit", Edit)
        .named("MultiEdit", MultiEdit)
        .named("Write", Write)
        .named("NotebookEdit", NotebookEdit)
        .named("Read", Kinded(ToolKind::Read))
        .named("Glob", Kinded(ToolKind::Search))
        .named("Grep", Kinded(ToolKind::Search))
        .named("LS", Kinded(ToolKind::Search))
        .named("WebFetch", Kinded(ToolKind::Web))
        .named("WebSearch", Kinded(ToolKind::Web))
        .prefixed("mcp__", Kinded(ToolKind::Mcp))
}

/// `{"command": "..."}`.
struct Bash;

impl ToolStrategy for Bash {
    fn kind(&self) -> ToolKind {
        ToolKind::Shell
    }

    fn derive(&self, input: &Value, _: &Cx) -> Result<Derived, String> {
        let command = Command {
            text: text(input, "command")?.to_owned(),
            // Splitting the script into simple commands is not done yet.
            argv: Vec::new(),
        };
        Ok(Derived {
            command: Some(command),
            ..Derived::default()
        })
    }
}

/// `{"file_path", "old_string", "new_string"}`.
struct Edit;

impl ToolStrategy for Edit {
    fn kind(&self) -> ToolKind {
        ToolKind::Edit
    }

    fn derive(&self, input: &Value, cx: &Cx) -> Result<Derived, String> {
        let added = text(input, "new_string")?.to_owned();
        file(
            cx,
            text(input, "file_path")?,
            FileAction::Modify,
            Some(added),
        )
    }
}

/// `{"file_path", "edits": [{"old_string", "new_string"}]}`.
struct MultiEdit;

impl ToolStrategy for MultiEdit {
    fn kind(&self) -> ToolKind {
        ToolKind::Edit
    }

    fn derive(&self, input: &Value, cx: &Cx) -> Result<Derived, String> {
        let edits = input
            .get("edits")
            .and_then(Value::as_array)
            .ok_or("no edits")?;
        let added = edits
            .iter()
            .map(|edit| text(edit, "new_string"))
            .collect::<Result<Vec<_>, _>>()?
            .join("\n");
        file(
            cx,
            text(input, "file_path")?,
            FileAction::Modify,
            Some(added),
        )
    }
}

/// `{"file_path", "content"}`. It creates the file or overwrites it; which
/// one, only the file system knows.
struct Write;

impl ToolStrategy for Write {
    fn kind(&self) -> ToolKind {
        ToolKind::Edit
    }

    fn derive(&self, input: &Value, cx: &Cx) -> Result<Derived, String> {
        let added = text(input, "content")?.to_owned();
        file(
            cx,
            text(input, "file_path")?,
            FileAction::Modify,
            Some(added),
        )
    }
}

/// `{"notebook_path", "new_source", ...}`.
struct NotebookEdit;

impl ToolStrategy for NotebookEdit {
    fn kind(&self) -> ToolKind {
        ToolKind::Edit
    }

    fn derive(&self, input: &Value, cx: &Cx) -> Result<Derived, String> {
        let added = input
            .get("new_source")
            .and_then(Value::as_str)
            .map(str::to_owned);
        file(cx, text(input, "notebook_path")?, FileAction::Modify, added)
    }
}

fn text<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("no {key}"))
}

fn file(cx: &Cx, path: &str, action: FileAction, added: Option<String>) -> Result<Derived, String> {
    Ok(Derived {
        files: vec![File {
            path: cx.path(path),
            action,
            added,
        }],
        ..Derived::default()
    })
}
