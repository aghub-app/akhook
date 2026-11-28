//! Claude Code's own types: what its hooks get on stdin and what they
//! may print.

use akhook_agent::reason;
use akhook_schema::{Answer, Decision};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Hook;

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

/// PreToolUse's output.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreToolUseOutput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hook_specific_output: Option<PreToolUseSpecific>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreToolUseSpecific {
    pub hook_event_name: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_decision: Option<Permission>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_decision_reason: Option<String>,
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

/// PermissionRequest's output.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequestOutput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hook_specific_output: Option<PermissionRequestSpecific>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequestSpecific {
    pub hook_event_name: &'static str,
    pub decision: Verdict,
}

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

/// The output of the hooks that block: PostToolUse, UserPromptSubmit,
/// Stop and SubagentStop.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockOutput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<Block>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hook_specific_output: Option<Context>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Block {
    Block,
}

impl BlockOutput {
    /// A deny blocks, with the reason; context where the hook takes it.
    pub fn new(hook: &Hook, answer: &Answer) -> Self {
        let deny = answer.decision == Some(Decision::Deny);
        Self {
            decision: deny.then_some(Block::Block),
            reason: deny.then(|| reason(answer)),
            hook_specific_output: Context::new(hook, answer),
        }
    }
}

/// The output of the hooks that give context and nothing else.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextOutput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hook_specific_output: Option<Context>,
}

impl ContextOutput {
    pub fn new(hook: &Hook, answer: &Answer) -> Self {
        Self {
            hook_specific_output: Context::new(hook, answer),
        }
    }
}

/// `hookSpecificOutput` with context only.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Context {
    pub hook_event_name: &'static str,
    pub additional_context: String,
}

impl Context {
    /// The answer's context, where the hook takes it.
    pub fn new(hook: &Hook, answer: &Answer) -> Option<Self> {
        (hook.context && !answer.context.is_empty()).then(|| Self {
            hook_event_name: hook.name,
            additional_context: answer.context.join("\n\n"),
        })
    }
}
