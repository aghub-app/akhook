//! Claude Code's own types: what its hooks get on stdin and what they
//! may print.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

pub fn parse<T: DeserializeOwned>(input: &str) -> Result<T, String> {
    serde_json::from_str(input).map_err(|e| e.to_string())
}

/// What every hook gets.
#[derive(Debug, Deserialize)]
pub struct Common {
    pub cwd: String,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub hook_event_name: Option<String>,
}

/// PreToolUse, PostToolUse, PostToolUseFailure, PermissionRequest.
#[derive(Debug, Deserialize)]
pub struct ToolCall {
    #[serde(flatten)]
    pub common: Common,
    pub tool_name: String,
    #[serde(default)]
    pub tool_input: Value,
}

/// UserPromptSubmit.
#[derive(Debug, Deserialize)]
pub struct PromptSubmit {
    #[serde(flatten)]
    pub common: Common,
    pub prompt: String,
}

/// Stop, SubagentStop.
#[derive(Debug, Deserialize)]
pub struct Stop {
    #[serde(flatten)]
    pub common: Common,
    #[serde(default)]
    pub last_assistant_message: Option<String>,
}

/// The hooks akhook reads nothing more from.
#[derive(Debug, Deserialize)]
pub struct Plain {
    #[serde(flatten)]
    pub common: Common,
}

/// What a hook prints on stdout.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookOutput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<Block>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hook_specific_output: Option<Specific>,
}

impl HookOutput {
    pub fn is_empty(&self) -> bool {
        self.decision.is_none() && self.reason.is_none() && self.hook_specific_output.is_none()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Block {
    Block,
}

/// `hookSpecificOutput`.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Specific {
    pub hook_event_name: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_decision: Option<Permission>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_decision_reason: Option<String>,
    /// PermissionRequest's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<Verdict>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub additional_context: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    Allow,
    Ask,
    Deny,
}

/// A permission request's decision.
#[derive(Debug, Serialize)]
pub struct Verdict {
    pub behavior: Behavior,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Behavior {
    Allow,
    Deny,
}
