//! What an agent's adapter implements, so akhook can answer its hooks.
//!
//! An adapter is pure: it turns the agent's own hook input into an
//! [`Event`] and an [`Answer`] into the agent's own hook output. Running
//! hooks, reading settings and talking to the broker are someone else's.

use akhook_schema::{Answer, Capabilities, Event};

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
