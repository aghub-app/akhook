//! What an agent's adapter implements, so akhook can answer its hooks.
//!
//! An adapter is pure: it turns the agent's own hook input into an
//! [`Event`] and an [`Answer`] into the agent's own hook output. Running
//! hooks, reading settings and talking to the broker are someone else's.

mod tools;

use akhook_schema::{Answer, Capabilities, Event};

pub use tools::{Cx, Derived, Kinded, ToolStrategy, Tools};

/// An agent akhook answers.
pub trait Agent {
    /// Its name, as events carry it in `agent`: `claude-code`, `codex`.
    fn name(&self) -> &'static str;

    /// What it can do with an answer.
    fn capabilities(&self) -> Capabilities;

    /// The event in one of its hooks' input. `hook` is the hook's name in
    /// the agent (`PreToolUse`); `input` is what the hook got on stdin.
    fn decode(&self, hook: &str, input: &str) -> Result<Event, DecodeError>;

    /// The answer, as the hook's output to the agent.
    fn encode(&self, event: &Event, answer: &Answer) -> Output;
}

/// A hook's output to its agent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Output {
    pub stdout: String,
    pub exit_code: i32,
    /// What the agent could not take, for the host to show.
    pub diagnostics: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("{agent} has no hook {hook:?} akhook answers")]
    UnknownHook { agent: &'static str, hook: String },
    #[error("invalid {hook} input: {reason}")]
    Invalid { hook: String, reason: String },
}

/// The rules behind an answer's decision, as one reason for the agent:
/// `akhook [rule]: reason`, a paragraph each.
pub fn reason(answer: &Answer) -> String {
    answer
        .hits
        .iter()
        .map(|hit| match &hit.reason {
            Some(reason) => format!("akhook [{}]: {reason}", hit.rule),
            None => format!("akhook [{}]", hit.rule),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}
