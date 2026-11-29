//! What an agent's adapter implements, so akhook can answer its hooks.
//!
//! An adapter translates and does nothing else: it reads a hook call of its
//! agent into an [`Event`], and an [`Answer`] into the call's output. It
//! does not judge (the rules do) and does no IO (its host does). Calls are
//! independent of each other.

use akhook_schema::{Answer, Capabilities, Event};

/// An agent akhook answers.
pub trait Agent: Send + Sync {
    /// Its name, as events carry it in `agent`: `claude-code`, `codex`.
    fn name(&self) -> &'static str;

    /// What it can do with an answer, for hosts and clients that must know
    /// before a call (see [`Capabilities`]); replies already drop what the
    /// agent cannot carry.
    fn capabilities(&self) -> Capabilities;

    /// The hooks it answers, by their names in the agent: what a host
    /// registers.
    fn hooks(&self) -> &'static [&'static str];

    /// A call of one of its hooks. `hook` is the hook's name in the agent
    /// (`PreToolUse`); `stdin` is what the hook got.
    fn receive(&self, hook: &str, stdin: &str) -> Result<Box<dyn Call>, HookError>;
}

/// An agent picked at run time.
impl<A: Agent + ?Sized> Agent for Box<A> {
    fn name(&self) -> &'static str {
        (**self).name()
    }

    fn capabilities(&self) -> Capabilities {
        (**self).capabilities()
    }

    fn hooks(&self) -> &'static [&'static str] {
        (**self).hooks()
    }

    fn receive(&self, hook: &str, stdin: &str) -> Result<Box<dyn Call>, HookError> {
        (**self).receive(hook, stdin)
    }
}

/// A hook call, received: the event in it, and how to reply to it.
pub trait Call {
    fn event(&self) -> &Event;

    /// The call's output for the answer to its event.
    fn reply(self: Box<Self>, answer: &Answer) -> Output;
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

/// A path as events hold it: relative to `cwd` when inside it, else as is.
pub fn relative(cwd: &str, path: &str) -> String {
    let base = cwd.trim_end_matches('/');
    match path
        .strip_prefix(base)
        .and_then(|rest| rest.strip_prefix('/'))
    {
        Some(inside) if !inside.is_empty() => inside.to_owned(),
        _ => path.to_owned(),
    }
}
