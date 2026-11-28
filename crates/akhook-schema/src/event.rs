use serde::{Deserialize, Serialize};
use serde_json::Value;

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
