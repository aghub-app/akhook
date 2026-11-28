//! akhook's adapter for Claude Code.
//!
//! Claude Code's own types, each hook's input and the output, are in
//! [`types`]. What akhook makes of a hook, the event in its input and its
//! reply to an answer, is in the module for its kind of hook: [`tool`],
//! [`prompt`], [`stop`], [`session`].

mod prompt;
mod session;
mod stop;
mod tool;
mod types;

use akhook_agent::{Agent, Call, HookError, Output};
use akhook_schema::{Answer, Capabilities, Event, Kind};
use serde::de::DeserializeOwned;

use types::Reply;

/// A Claude Code hook: its input, read from stdin.
trait Hook: DeserializeOwned + 'static {
    const NAME: &str;

    fn event(&self) -> Result<Event, String>;

    fn reply(&self, answer: &Answer) -> Reply;
}

/// A received call of a hook.
struct Received<H> {
    hook: H,
    event: Event,
}

impl<H: Hook> Call for Received<H> {
    fn event(&self) -> &Event {
        &self.event
    }

    fn reply(self: Box<Self>, answer: &Answer) -> Output {
        self.hook.reply(answer).output()
    }
}

fn receive<H: Hook>(stdin: &str) -> Result<Box<dyn Call>, String> {
    let hook: H = serde_json::from_str(stdin).map_err(|e| e.to_string())?;
    let event = hook.event()?;
    Ok(Box::new(Received { hook, event }))
}

pub struct ClaudeCode;

const NAME: &str = "claude-code";

impl Agent for ClaudeCode {
    fn name(&self) -> &'static str {
        NAME
    }

    fn capabilities(&self) -> Capabilities {
        use Kind::*;
        Capabilities {
            events: vec![
                ToolBefore,
                ToolAfter,
                ToolFailed,
                Permission,
                Prompt,
                Stop,
                SubagentStop,
                SubagentStart,
                SessionStart,
                SessionEnd,
                CompactBefore,
                CompactAfter,
                Notification,
            ],
            ask: true,
            rewrite_input: true,
            replace_output: false,
            context: vec![
                ToolBefore,
                ToolAfter,
                ToolFailed,
                Prompt,
                SubagentStart,
                SessionStart,
            ],
            deny: vec![
                ToolBefore,
                ToolAfter,
                Permission,
                Prompt,
                Stop,
                SubagentStop,
            ],
        }
    }

    fn receive(&self, hook: &str, stdin: &str) -> Result<Box<dyn Call>, HookError> {
        let received = match hook {
            types::PreToolUse::NAME => receive::<types::PreToolUse>(stdin),
            types::PostToolUse::NAME => receive::<types::PostToolUse>(stdin),
            types::PostToolUseFailure::NAME => receive::<types::PostToolUseFailure>(stdin),
            types::PermissionRequest::NAME => receive::<types::PermissionRequest>(stdin),
            types::UserPromptSubmit::NAME => receive::<types::UserPromptSubmit>(stdin),
            types::Stop::NAME => receive::<types::Stop>(stdin),
            types::SubagentStop::NAME => receive::<types::SubagentStop>(stdin),
            types::SessionStart::NAME => receive::<types::SessionStart>(stdin),
            types::SubagentStart::NAME => receive::<types::SubagentStart>(stdin),
            types::SessionEnd::NAME => receive::<types::SessionEnd>(stdin),
            types::PreCompact::NAME => receive::<types::PreCompact>(stdin),
            types::PostCompact::NAME => receive::<types::PostCompact>(stdin),
            types::Notification::NAME => receive::<types::Notification>(stdin),
            _ => {
                return Err(HookError::UnknownHook {
                    agent: NAME,
                    hook: hook.to_owned(),
                });
            }
        };
        received.map_err(|reason| HookError::Invalid {
            hook: hook.to_owned(),
            reason,
        })
    }
}
