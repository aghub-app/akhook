//! akhook's adapter for Claude Code: its hooks' input as events, answers
//! as its hooks' output.

mod decode;
mod encode;

use akhook_agent::{Agent, DecodeError, Output};
use akhook_schema::{Answer, Capabilities, Event, Kind};

pub struct ClaudeCode;

/// Claude Code's hooks, by the events they are.
const HOOKS: [(&str, Kind); 13] = [
    ("PreToolUse", Kind::ToolBefore),
    ("PostToolUse", Kind::ToolAfter),
    ("PostToolUseFailure", Kind::ToolFailed),
    ("PermissionRequest", Kind::Permission),
    ("UserPromptSubmit", Kind::Prompt),
    ("Stop", Kind::Stop),
    ("SubagentStart", Kind::SubagentStart),
    ("SubagentStop", Kind::SubagentStop),
    ("SessionStart", Kind::SessionStart),
    ("SessionEnd", Kind::SessionEnd),
    ("PreCompact", Kind::CompactBefore),
    ("PostCompact", Kind::CompactAfter),
    ("Notification", Kind::Notification),
];

fn kind(hook: &str) -> Option<Kind> {
    HOOKS
        .iter()
        .find(|(name, _)| *name == hook)
        .map(|(_, kind)| *kind)
}

fn hook(kind: Kind) -> &'static str {
    HOOKS
        .iter()
        .find(|(_, k)| *k == kind)
        .map(|(name, _)| *name)
        .expect("every kind has a hook")
}

/// Where Claude Code gives the model context.
const CONTEXT: [Kind; 6] = [
    Kind::ToolBefore,
    Kind::ToolAfter,
    Kind::ToolFailed,
    Kind::Prompt,
    Kind::SessionStart,
    Kind::SubagentStart,
];

/// Where a deny holds Claude Code back.
const DENY: [Kind; 6] = [
    Kind::ToolBefore,
    Kind::ToolAfter,
    Kind::Permission,
    Kind::Prompt,
    Kind::Stop,
    Kind::SubagentStop,
];

impl Agent for ClaudeCode {
    fn name(&self) -> &'static str {
        "claude-code"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            events: HOOKS.iter().map(|(_, kind)| *kind).collect(),
            ask: true,
            rewrite_input: true,
            replace_output: false,
            context: CONTEXT.to_vec(),
            deny: DENY.to_vec(),
        }
    }

    fn decode(&self, hook: &str, input: &str) -> Result<Event, DecodeError> {
        decode::event(self.name(), hook, input)
    }

    fn encode(&self, event: &Event, answer: &Answer) -> Output {
        encode::output(event, answer)
    }
}
