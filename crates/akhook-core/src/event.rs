use serde::{Deserialize, Serialize};
use serde_json::Value;

use akhook_cond::{Field, Path, Schema, Type};

/// A moment in an agent's life that rules can answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "tool.before")]
    ToolBefore,
    #[serde(rename = "tool.after")]
    ToolAfter,
    #[serde(rename = "tool.failed")]
    ToolFailed,
    #[serde(rename = "permission")]
    Permission,
    #[serde(rename = "prompt")]
    Prompt,
    #[serde(rename = "stop")]
    Stop,
    #[serde(rename = "subagent.start")]
    SubagentStart,
    #[serde(rename = "subagent.stop")]
    SubagentStop,
    #[serde(rename = "session.start")]
    SessionStart,
    #[serde(rename = "session.end")]
    SessionEnd,
    #[serde(rename = "compact.before")]
    CompactBefore,
    #[serde(rename = "compact.after")]
    CompactAfter,
    #[serde(rename = "notification")]
    Notification,
}

/// An event, the same for every agent: adapters make it from the agent's
/// own hook input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub kind: Kind,
    /// The adapter that made it.
    pub agent: String,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// On tool events and permission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<Tool>,
    /// On prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// On stop and subagent.stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    /// The tool's name in its agent.
    pub name: String,
    /// What kind of tool it is, whatever the agent calls it.
    pub kind: ToolKind,
    /// Its arguments, as the agent passed them.
    #[serde(default)]
    pub input: Value,
    /// The files it changes, for edit tools.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<File>,
    /// The shell script it runs, for shell tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Command>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Read,
    Edit,
    Shell,
    Search,
    Web,
    Mcp,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct File {
    /// Relative to the event's cwd when the file is inside it, else
    /// absolute; `/` separates segments on every platform.
    pub path: String,
    pub action: FileAction,
    /// The text the change adds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileAction {
    Create,
    Modify,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Command {
    /// The script as the tool got it.
    pub text: String,
    /// Each simple command of the script, as words.
    #[serde(default)]
    pub argv: Vec<Vec<String>>,
}

impl ToolKind {
    pub const ALL: [Self; 7] = [
        Self::Read,
        Self::Edit,
        Self::Shell,
        Self::Search,
        Self::Web,
        Self::Mcp,
        Self::Other,
    ];
}

impl FileAction {
    pub const ALL: [Self; 3] = [Self::Create, Self::Modify, Self::Delete];
}

/// The fields of an event that conditions read, by the names rules use.
pub struct EventSchema;

impl Schema for EventSchema {
    fn field(&self, name: &str) -> Option<Field> {
        let field = |path: &str, ty: Type| {
            Some(Field {
                path: Path::parse(path),
                ty,
            })
        };
        match name {
            "agent" | "cwd" | "session" | "turn" | "prompt" | "last_message" => {
                field(name, Type::Text)
            }
            "tool.name" => field("tool.name", Type::Text),
            "tool.kind" => field("tool.kind", choice(&ToolKind::ALL)),
            "tool.input" => field("tool.input", Type::Json),
            "file.path" => field("tool.files[].path", Type::Text),
            "file.action" => field("tool.files[].action", choice(&FileAction::ALL)),
            "file.added" => field("tool.files[].added", Type::Text),
            "command.text" => field("tool.command.text", Type::Text),
            "command.argv" => field("tool.command.argv[]", Type::Words),
            _ => {
                let rest = name.strip_prefix("tool.input.")?;
                if rest.split('.').any(str::is_empty) {
                    return None;
                }
                let path = rest
                    .split('.')
                    .fold(Path::parse("tool.input"), |path, key| path.key(key));
                Some(Field {
                    path,
                    ty: Type::Json,
                })
            }
        }
    }
}

/// An enum's values as rules write them.
fn choice<T: Serialize>(all: &[T]) -> Type {
    Type::Choice(
        all.iter()
            .map(|value| match serde_json::to_value(value) {
                Ok(Value::String(name)) => name,
                _ => unreachable!("unit variants serialize as strings"),
            })
            .collect(),
    )
}
