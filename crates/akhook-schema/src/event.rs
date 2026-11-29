use serde::{Deserialize, Serialize};
use serde_json::Value;

/// When an event happens: what it is about, before or after it happens.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ts_rs::TS,
)]
#[ts(export)]
pub enum Moment {
    /// A session, or a subagent, starts.
    #[serde(rename = "session.before")]
    SessionBefore,
    /// A session has ended.
    #[serde(rename = "session.after")]
    SessionAfter,
    /// The user submitted a prompt: a turn is about to start.
    #[serde(rename = "turn.before")]
    TurnBefore,
    /// The agent is about to end its turn.
    #[serde(rename = "turn.after")]
    TurnAfter,
    /// A tool is about to run.
    #[serde(rename = "tool.before")]
    ToolBefore,
    /// A tool has run, and succeeded or failed.
    #[serde(rename = "tool.after")]
    ToolAfter,
    /// The context is about to be compacted.
    #[serde(rename = "compact.before")]
    CompactBefore,
    /// The context has been compacted.
    #[serde(rename = "compact.after")]
    CompactAfter,
}

impl Moment {
    pub const ALL: [Self; 8] = [
        Self::SessionBefore,
        Self::SessionAfter,
        Self::TurnBefore,
        Self::TurnAfter,
        Self::ToolBefore,
        Self::ToolAfter,
        Self::CompactBefore,
        Self::CompactAfter,
    ];

    /// Before the thing happens, rather than after.
    pub fn is_before(self) -> bool {
        matches!(
            self,
            Self::SessionBefore | Self::TurnBefore | Self::ToolBefore | Self::CompactBefore
        )
    }
}

/// An event, the same for every agent: adapters make it from the agent's
/// own hook input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, optional_fields)]
pub struct Event {
    pub on: Moment,
    /// The adapter that made it.
    pub agent: String,
    pub cwd: String,
    #[serde(default)]
    pub scope: Scope,
    /// On `tool.*`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<Tool>,
    /// On `turn.*`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<Turn>,
}

/// Where an event happens.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, optional_fields)]
pub struct Scope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// Set when the event happens in a subagent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent: Option<Subagent>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, optional_fields)]
pub struct Subagent {
    pub id: String,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// A tool call: what it is about to do on `tool.before`, and what it did on
/// `tool.after`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, optional_fields)]
pub struct Tool {
    /// The call's id in its agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The tool's name in its agent.
    pub name: String,
    /// What kind of tool it is, whatever the agent calls it.
    pub kind: ToolKind,
    /// Its arguments, as the agent passed them.
    #[serde(default)]
    pub input: Value,
    /// The files it reads, writes or deletes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<File>>", optional)]
    pub files: Vec<File>,
    /// The shell script it runs, for shell tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// What it returned, on `tool.after` when it succeeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
    /// Why it failed, on `tool.after` when it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, optional_fields)]
pub struct File {
    /// Relative to the event's cwd when the file is inside it, else
    /// absolute; `/` separates segments on every platform.
    pub path: String,
    pub action: FileAction,
    /// The text a write adds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum FileAction {
    Read,
    /// Creates the file or changes it.
    Write,
    Delete,
}

impl FileAction {
    pub const ALL: [Self; 3] = [Self::Read, Self::Write, Self::Delete];
}

/// A turn: the prompt that starts it on `turn.before`, how it ends on
/// `turn.after`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, optional_fields)]
pub struct Turn {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// The agent's last message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The agent goes on in this turn because a deny on `turn.after` kept
    /// it from ending before.
    #[serde(default)]
    pub continued: bool,
}
