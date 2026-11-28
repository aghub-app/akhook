//! akhook's adapter for Claude Code.
//!
//! A hook call is read into [`Hook`], one variant per Claude Code hook,
//! chosen by the input's `hook_event_name`. Each variant's input type and
//! what it means are in the module for its kind of hook: [`tool`],
//! [`prompt`], [`stop`]; what they share, and the hooks akhook reads
//! nothing more from, are in [`types`].

mod prompt;
mod stop;
mod tool;
mod types;

use akhook_agent::{Agent, Call, HookError, Output};
use akhook_schema::{Answer, Capabilities, Event, Kind};
use serde::Deserialize;

use types::{Plain, Reply};

pub struct ClaudeCode;

const NAME: &str = "claude-code";

/// A Claude Code hook call, by its hook.
#[derive(Debug, Deserialize)]
#[serde(tag = "hook_event_name")]
enum Hook {
    PreToolUse(tool::ToolCall),
    PostToolUse(tool::ToolCall),
    PostToolUseFailure(tool::ToolCall),
    PermissionRequest(tool::ToolCall),
    UserPromptSubmit(prompt::Prompt),
    Stop(stop::Stop),
    SubagentStop(stop::Stop),
    SubagentStart(Plain),
    SessionStart(Plain),
    SessionEnd(Plain),
    PreCompact(Plain),
    PostCompact(Plain),
    Notification(Plain),
}

impl Hook {
    fn event(&self) -> Result<Event, String> {
        use Hook::*;
        match self {
            PreToolUse(call) => call.event(Kind::ToolBefore),
            PostToolUse(call) => call.event(Kind::ToolAfter),
            PostToolUseFailure(call) => call.event(Kind::ToolFailed),
            PermissionRequest(call) => call.event(Kind::Permission),
            UserPromptSubmit(prompt) => prompt.event(),
            Stop(stop) => stop.event(Kind::Stop),
            SubagentStop(stop) => stop.event(Kind::SubagentStop),
            SubagentStart(plain) => plain.event(Kind::SubagentStart),
            SessionStart(plain) => plain.event(Kind::SessionStart),
            SessionEnd(plain) => plain.event(Kind::SessionEnd),
            PreCompact(plain) => plain.event(Kind::CompactBefore),
            PostCompact(plain) => plain.event(Kind::CompactAfter),
            Notification(plain) => plain.event(Kind::Notification),
        }
    }

    fn reply(&self, answer: &Answer) -> Reply {
        use Hook::*;
        let name = self.name();
        match self {
            PreToolUse(_) => tool::pre_tool_use(name, answer),
            PermissionRequest(_) => tool::permission_request(name, answer),
            PostToolUse(_) | UserPromptSubmit(_) => Reply::block(name, answer, true),
            Stop(_) | SubagentStop(_) => Reply::block(name, answer, false),
            PostToolUseFailure(_) | SubagentStart(_) | SessionStart(_) => {
                Reply::quiet(name, answer, true)
            }
            SessionEnd(_) | PreCompact(_) | PostCompact(_) | Notification(_) => {
                Reply::quiet(name, answer, false)
            }
        }
    }

    fn name(&self) -> &'static str {
        use Hook::*;
        match self {
            PreToolUse(_) => "PreToolUse",
            PostToolUse(_) => "PostToolUse",
            PostToolUseFailure(_) => "PostToolUseFailure",
            PermissionRequest(_) => "PermissionRequest",
            UserPromptSubmit(_) => "UserPromptSubmit",
            Stop(_) => "Stop",
            SubagentStop(_) => "SubagentStop",
            SubagentStart(_) => "SubagentStart",
            SessionStart(_) => "SessionStart",
            SessionEnd(_) => "SessionEnd",
            PreCompact(_) => "PreCompact",
            PostCompact(_) => "PostCompact",
            Notification(_) => "Notification",
        }
    }
}

/// A received call: its hook's input, and the event in it.
struct Received {
    hook: Hook,
    event: Event,
}

impl Call for Received {
    fn event(&self) -> &Event {
        &self.event
    }

    fn reply(self: Box<Self>, answer: &Answer) -> Output {
        self.hook.reply(answer).output()
    }
}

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
        let invalid = |reason: String| HookError::Invalid {
            hook: hook.to_owned(),
            reason,
        };
        let parsed: Hook = serde_json::from_str(stdin).map_err(|e| invalid(e.to_string()))?;
        if parsed.name() != hook {
            return Err(invalid(format!("the input is for {}", parsed.name())));
        }
        let event = parsed.event().map_err(invalid)?;
        Ok(Box::new(Received {
            hook: parsed,
            event,
        }))
    }
}
