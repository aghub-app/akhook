//! Codex's own types: what each hook gets on stdin, and what a hook may
//! print.

use akhook_agent::{Output, reason};
use akhook_schema::{Answer, Decision, Event, Moment, Scope, Subagent};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::NAME;

/// What every hook gets (`transcript_path`, `model`, `permission_mode` and
/// the rest are not read).
#[derive(Debug, Deserialize)]
pub struct Common {
    pub cwd: String,
    /// A subagent's hooks get its parent's session.
    #[serde(default)]
    pub session_id: Option<String>,
    /// On the hooks of a turn.
    #[serde(default)]
    pub turn_id: Option<String>,
    /// Set when the hook fires in a subagent.
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub agent_type: Option<String>,
}

/// What the tool hooks get.
#[derive(Debug, Deserialize)]
pub struct ToolCall {
    #[serde(flatten)]
    pub common: Common,
    pub tool_name: String,
    #[serde(default)]
    pub tool_input: Value,
    /// PreToolUse's and PostToolUse's.
    #[serde(default)]
    pub tool_use_id: Option<String>,
    /// PostToolUse's.
    #[serde(default)]
    pub tool_response: Option<Value>,
}

/// What the stop hooks get.
#[derive(Debug, Deserialize)]
pub struct Stopping {
    #[serde(flatten)]
    pub common: Common,
    #[serde(default)]
    pub last_assistant_message: Option<String>,
    /// Codex goes on because a stop hook kept it from stopping.
    #[serde(default)]
    pub stop_hook_active: bool,
}

// The hooks, each with its input.

#[derive(Debug, Deserialize)]
pub struct PreToolUse(pub ToolCall);

#[derive(Debug, Deserialize)]
pub struct PermissionRequest(pub ToolCall);

#[derive(Debug, Deserialize)]
pub struct PostToolUse(pub ToolCall);

#[derive(Debug, Deserialize)]
pub struct UserPromptSubmit {
    #[serde(flatten)]
    pub common: Common,
    pub prompt: String,
}

#[derive(Debug, Deserialize)]
pub struct Stop(pub Stopping);

#[derive(Debug, Deserialize)]
pub struct SubagentStop(pub Stopping);

#[derive(Debug, Deserialize)]
pub struct SessionStart(pub Common);

#[derive(Debug, Deserialize)]
pub struct SubagentStart(pub Common);

#[derive(Debug, Deserialize)]
pub struct SessionEnd(pub Common);

#[derive(Debug, Deserialize)]
pub struct PreCompact(pub Common);

#[derive(Debug, Deserialize)]
pub struct PostCompact(pub Common);

impl Common {
    pub fn event(&self, on: Moment) -> Result<Event, String> {
        Ok(Event {
            on,
            agent: NAME.to_owned(),
            cwd: self.cwd.clone(),
            scope: Scope {
                session: self.session_id.clone(),
                turn: self.turn_id.clone(),
                subagent: self.agent_id.clone().map(|id| Subagent {
                    id,
                    kind: self.agent_type.clone(),
                }),
            },
            tool: None,
            turn: None,
        })
    }
}

/// What a hook prints: every field akhook writes, each only where the hook
/// takes it. Codex refuses output with a field the hook does not take, so
/// replies never set one there.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookOutput {
    /// `false` stops what the hook is about (PreCompact's).
    #[serde(rename = "continue", skip_serializing_if = "Option::is_none")]
    pub continue_: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    /// `"block"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hook_specific_output: Option<Specific>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Specific {
    pub hook_event_name: &'static str,
    /// PreToolUse's: allow (only with `updatedInput`) or deny.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_decision: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_decision_reason: Option<String>,
    /// PreToolUse's: the input the tool runs with instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_input: Option<Value>,
    /// PermissionRequest's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<Verdict>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub additional_context: Option<String>,
}

/// A permission request's decision.
#[derive(Debug, Serialize)]
pub struct Verdict {
    /// allow or deny.
    pub behavior: &'static str,
    /// On deny.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// A hook's output, and what of the answer it could not carry.
pub struct Reply {
    name: &'static str,
    output: HookOutput,
    dropped: Vec<String>,
}

impl Reply {
    /// Context where the hook takes it, and nothing else yet.
    pub fn context(name: &'static str, answer: &Answer, takes_context: bool) -> Self {
        let mut reply = Self {
            name,
            output: HookOutput::default(),
            dropped: Vec::new(),
        };
        if !answer.context.is_empty() {
            if takes_context {
                reply.specific().additional_context = Some(answer.context.join("\n\n"));
            } else {
                reply.cannot("context");
            }
        }
        reply
    }

    /// Context where the hook takes it, no decision, no replacement.
    pub fn quiet(name: &'static str, answer: &Answer, takes_context: bool) -> Self {
        let mut reply = Self::context(name, answer, takes_context);
        if let Some(decision) = answer.decision {
            reply.cannot(decision_name(decision));
        }
        reply.no_replace(answer);
        reply
    }

    /// A deny as Codex's top-level `decision: "block"` with the reason;
    /// what that does depends on the hook. No replacement.
    pub fn decision_block(name: &'static str, answer: &Answer, takes_context: bool) -> Self {
        let mut reply = Self::context(name, answer, takes_context);
        match answer.decision {
            None => {}
            Some(Decision::Deny) => {
                reply.output.decision = Some("block");
                reply.output.reason = Some(reason(answer));
            }
            Some(decision) => reply.cannot(decision_name(decision)),
        }
        reply.no_replace(answer);
        reply
    }

    /// A deny as `continue: false` with the reason as `stopReason`. No
    /// context, no replacement.
    pub fn stop(name: &'static str, answer: &Answer) -> Self {
        let mut reply = Self::context(name, answer, false);
        match answer.decision {
            None => {}
            Some(Decision::Deny) => {
                reply.output.continue_ = Some(false);
                reply.output.stop_reason = Some(reason(answer));
            }
            Some(decision) => reply.cannot(decision_name(decision)),
        }
        reply.no_replace(answer);
        reply
    }

    /// `hookSpecificOutput`, made on first use.
    pub fn specific(&mut self) -> &mut Specific {
        let name = self.name;
        self.output
            .hook_specific_output
            .get_or_insert_with(|| Specific {
                hook_event_name: name,
                ..Specific::default()
            })
    }

    /// The answer's replacement, which the hook does not take.
    pub fn no_replace(&mut self, answer: &Answer) {
        if answer.replace.is_some() {
            self.cannot("replace");
        }
    }

    pub fn cannot(&mut self, what: &str) {
        self.dropped.push(format!("{what} on {}", self.name));
    }

    pub fn output(self) -> Output {
        let o = &self.output;
        let empty = o.continue_.is_none()
            && o.stop_reason.is_none()
            && o.decision.is_none()
            && o.reason.is_none()
            && o.hook_specific_output.is_none();
        Output {
            stdout: if empty {
                String::new()
            } else {
                serde_json::to_string(&self.output).expect("hook output serializes")
            },
            exit_code: 0,
            diagnostics: self
                .dropped
                .into_iter()
                .map(|what| format!("Codex takes no {what}"))
                .collect(),
        }
    }
}

pub fn decision_name(decision: Decision) -> &'static str {
    match decision {
        Decision::Allow => "allow",
        Decision::Ask => "ask",
        Decision::Deny => "deny",
    }
}
