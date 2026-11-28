//! What an agent's adapter implements, so akhook can answer its hooks.
//!
//! An adapter handles one hook call at a time and keeps nothing between
//! calls: it reads the agent's input, asks the rules about the [`Event`] in
//! it and writes the [`Answer`] as the agent's output. It does no IO;
//! running hooks, reading settings and talking to the broker are someone
//! else's.

mod tools;

use akhook_schema::{Answer, Capabilities, Event};

pub use tools::{Cx, Derived, Kinded, ToolStrategy, Tools};

/// An agent akhook answers.
pub trait Agent {
    /// Its name, as events carry it in `agent`: `claude-code`, `codex`.
    fn name(&self) -> &'static str;

    /// What it can do with an answer.
    fn capabilities(&self) -> Capabilities;

    /// One call of one of its hooks, start to end: read the input, ask the
    /// rules about the event in it, write the output. `name` is the hook's
    /// name in the agent (`PreToolUse`); `input` is what it got on stdin.
    fn hook(&self, name: &str, input: &str, rules: &Rules) -> Result<Output, HookError>;
}

/// How the rules answer an event; the caller's, usually a rule set.
pub type Rules<'a> = dyn Fn(&Event) -> Answer + 'a;

/// A hook's output to its agent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Output {
    pub stdout: String,
    pub exit_code: i32,
    /// What the agent could not take, for the host to show.
    pub diagnostics: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum HookError {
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
