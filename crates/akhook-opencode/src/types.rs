//! OpenCode's own types, as the plugin forwards them: what each hook gets,
//! and what the plugin applies.
//!
//! OpenCode has no command hooks. The plugin (`plugin/akhook.js`) hands
//! akhook each plugin hook's event, as OpenCode passes it, with what the
//! event leaves implicit: the plugin's `directory`, the session's
//! `parentID`, and for the idle hook the agent's last message and whether
//! the plugin kept the session going before.

use akhook_agent::Output;
use akhook_schema::{Answer, Decision, Event, Moment, Scope, Subagent};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::NAME;

/// What every hook gets: where it runs, and the session it is about.
#[derive(Debug, Deserialize)]
pub struct Session {
    /// The directory OpenCode loaded the plugin in.
    pub directory: String,
    #[serde(rename = "sessionID")]
    pub session_id: String,
    /// Set when the session is a subagent's, started by another session.
    #[serde(rename = "parentID", default)]
    pub parent_id: Option<String>,
    /// The agent the session runs (`build`, `plan`, `explore`, ...).
    #[serde(default)]
    pub agent: Option<String>,
}

/// What the tool hooks get.
#[derive(Debug, Deserialize)]
pub struct ToolCall {
    #[serde(flatten)]
    pub session: Session,
    /// The tool's effective name (`shell`, `edit`, `<server>_<tool>`).
    pub tool: String,
    /// The tool's namespace, from its definition: an MCP server's, or
    /// `opencode` for OpenCode's own namespaced tools.
    #[serde(default)]
    pub namespace: Option<String>,
    /// The call's id.
    pub id: String,
    #[serde(default)]
    pub input: Value,
}

/// How a call ended, on `tool.execute.after`.
#[derive(Debug, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Ended {
    /// `result` is `{ output?, content?, metadata? }`.
    Completed {
        result: Value,
    },
    Error {
        error: ToolError,
    },
}

#[derive(Debug, Deserialize)]
pub struct ToolError {
    pub message: String,
}

/// A prompt, as the user submitted it.
#[derive(Debug, Deserialize)]
pub struct PromptInput {
    #[serde(default)]
    pub text: String,
}

// The hooks, each with its input.

/// `ctx.tool.hook("execute.before")`.
#[derive(Debug, Deserialize)]
pub struct ExecuteBefore(pub ToolCall);

/// `ctx.tool.hook("execute.after")`.
#[derive(Debug, Deserialize)]
pub struct ExecuteAfter {
    #[serde(flatten)]
    pub call: ToolCall,
    #[serde(flatten)]
    pub ended: Ended,
}

/// The first prompt of a session, before `session.prompt`: OpenCode has no
/// hook of its own for a session's start.
#[derive(Debug, Deserialize)]
pub struct SessionStart(pub Session);

/// `ctx.session.hook("prompt")`.
#[derive(Debug, Deserialize)]
pub struct Prompt {
    #[serde(flatten)]
    pub session: Session,
    pub prompt: PromptInput,
}

/// `ctx.session.hook("compaction")`.
#[derive(Debug, Deserialize)]
pub struct Compaction(pub Session);

/// `ctx.session.hook("experimental.idle")`.
#[derive(Debug, Deserialize)]
pub struct Idle {
    #[serde(flatten)]
    pub session: Session,
    /// The agent's last message: the text of the session's last assistant
    /// message, which the plugin reads before forwarding.
    #[serde(default)]
    pub message: Option<String>,
    /// The session goes on because the plugin kept it from going idle
    /// before.
    #[serde(default)]
    pub continued: bool,
}

impl Session {
    pub fn event(&self, on: Moment) -> Event {
        let subagent = self.parent_id.as_ref().map(|_| Subagent {
            id: self.session_id.clone(),
            kind: self.agent.clone(),
        });
        Event {
            on,
            agent: NAME.to_owned(),
            cwd: self.directory.clone(),
            scope: Scope {
                session: Some(self.parent_id.as_ref().unwrap_or(&self.session_id).clone()),
                turn: None,
                subagent,
            },
            tool: None,
            turn: None,
        }
    }
}

/// What the plugin applies: every field any hook takes, each where it may.
#[derive(Debug, Default, Serialize)]
pub struct Applied {
    /// The plugin throws with it: the call or the prompt does not go ahead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deny: Option<String>,
    /// `tool.execute.before`: the plugin asks the user, with this message,
    /// through OpenCode's permission prompt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ask: Option<String>,
    /// `tool.execute.before`: the call's own permission checks pass without
    /// asking.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub allow: bool,
    /// `tool.execute.before`: the input the call runs with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    /// `tool.execute.after`: the result the model sees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// `tool.execute.after`: text added to the result, or to the error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub append: Option<String>,
    /// Text for the model: with the session's requests from this prompt on
    /// (`session.start`, `session.prompt`), or with the compaction's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<String>,
    /// `session.experimental.idle`: the plugin keeps the session going with
    /// this as a synthetic message.
    #[serde(rename = "continue", skip_serializing_if = "Option::is_none")]
    pub continue_with: Option<String>,
}

/// What the plugin applies, and what of the answer it could not carry.
pub struct Reply {
    name: &'static str,
    pub applied: Applied,
    dropped: Vec<String>,
}

impl Reply {
    /// Context where the hook takes it, and nothing else yet.
    pub fn context(name: &'static str, answer: &Answer, takes_context: bool) -> Self {
        let mut reply = Self {
            name,
            applied: Applied::default(),
            dropped: Vec::new(),
        };
        if !answer.context.is_empty() {
            if takes_context {
                reply.applied.context = answer.context.clone();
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
        let value = serde_json::to_value(&self.applied).expect("applied serializes");
        let empty = value.as_object().is_some_and(|fields| fields.is_empty());
        Output {
            stdout: if empty {
                String::new()
            } else {
                value.to_string()
            },
            exit_code: 0,
            diagnostics: self
                .dropped
                .into_iter()
                .map(|what| format!("OpenCode takes no {what}"))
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
