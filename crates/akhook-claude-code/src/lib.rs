//! akhook's adapter for Claude Code.
//!
//! Each Claude Code hook is a type in the module for its kind of hook
//! ([`tool`], [`prompt`], [`stop`], [`session`]): its input, the event in
//! it and the reply to an answer, together. What they share is in
//! [`types`].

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
            tool::PreToolUse::NAME => receive::<tool::PreToolUse>(stdin),
            tool::PostToolUse::NAME => receive::<tool::PostToolUse>(stdin),
            tool::PostToolUseFailure::NAME => receive::<tool::PostToolUseFailure>(stdin),
            tool::PermissionRequest::NAME => receive::<tool::PermissionRequest>(stdin),
            prompt::UserPromptSubmit::NAME => receive::<prompt::UserPromptSubmit>(stdin),
            stop::Stop::NAME => receive::<stop::Stop>(stdin),
            stop::SubagentStop::NAME => receive::<stop::SubagentStop>(stdin),
            session::SessionStart::NAME => receive::<session::SessionStart>(stdin),
            session::SubagentStart::NAME => receive::<session::SubagentStart>(stdin),
            session::SessionEnd::NAME => receive::<session::SessionEnd>(stdin),
            session::PreCompact::NAME => receive::<session::PreCompact>(stdin),
            session::PostCompact::NAME => receive::<session::PostCompact>(stdin),
            session::Notification::NAME => receive::<session::Notification>(stdin),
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
