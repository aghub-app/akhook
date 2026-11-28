//! akhook's adapter for Claude Code. Each hook is what it reads from its
//! input and how its output replies; each tool is a strategy of its own.

mod read;
mod reply;
mod tools;

pub use tools::tools;

use akhook_agent::{Agent, DecodeError, Output, Tools};
use akhook_schema::{Answer, Capabilities, Event, Kind};
use serde_json::Value;

use read::{LastMessage, Nothing, Prompt, Read, ToolCall, text};
use reply::{Block, Context, Out, Permission, PermissionRequest, Quiet, Reply};

/// A Claude Code hook.
struct Hook {
    name: &'static str,
    kind: Kind,
    read: &'static dyn Read,
    reply: &'static dyn Reply,
}

const fn hook(
    name: &'static str,
    kind: Kind,
    read: &'static dyn Read,
    reply: &'static dyn Reply,
) -> Hook {
    Hook {
        name,
        kind,
        read,
        reply,
    }
}

static HOOKS: [Hook; 13] = [
    hook("PreToolUse", Kind::ToolBefore, &ToolCall, &Permission),
    hook(
        "PostToolUse",
        Kind::ToolAfter,
        &ToolCall,
        &Block { context: true },
    ),
    hook("PostToolUseFailure", Kind::ToolFailed, &ToolCall, &Context),
    hook(
        "PermissionRequest",
        Kind::Permission,
        &ToolCall,
        &PermissionRequest,
    ),
    hook(
        "UserPromptSubmit",
        Kind::Prompt,
        &Prompt,
        &Block { context: true },
    ),
    hook("Stop", Kind::Stop, &LastMessage, &Block { context: false }),
    hook("SubagentStart", Kind::SubagentStart, &Nothing, &Context),
    hook(
        "SubagentStop",
        Kind::SubagentStop,
        &LastMessage,
        &Block { context: false },
    ),
    hook("SessionStart", Kind::SessionStart, &Nothing, &Context),
    hook("SessionEnd", Kind::SessionEnd, &Nothing, &Quiet),
    hook("PreCompact", Kind::CompactBefore, &Nothing, &Quiet),
    hook("PostCompact", Kind::CompactAfter, &Nothing, &Quiet),
    hook("Notification", Kind::Notification, &Nothing, &Quiet),
];

pub struct ClaudeCode {
    tools: Tools,
}

impl Default for ClaudeCode {
    fn default() -> Self {
        Self {
            tools: tools::tools(),
        }
    }
}

impl ClaudeCode {
    pub fn new() -> Self {
        Self::default()
    }

    /// With other tools: Claude Code's own are [`tools()`], to add to.
    pub fn with_tools(tools: Tools) -> Self {
        Self { tools }
    }

    fn hook(kind: Kind) -> &'static Hook {
        HOOKS
            .iter()
            .find(|hook| hook.kind == kind)
            .expect("every kind has a hook")
    }
}

impl Agent for ClaudeCode {
    fn name(&self) -> &'static str {
        "claude-code"
    }

    fn capabilities(&self) -> Capabilities {
        let kinds = |pick: fn(&dyn Reply) -> bool| {
            HOOKS
                .iter()
                .filter(|h| pick(h.reply))
                .map(|h| h.kind)
                .collect()
        };
        Capabilities {
            events: HOOKS.iter().map(|hook| hook.kind).collect(),
            ask: true,
            rewrite_input: true,
            replace_output: false,
            context: kinds(|reply| reply.context()),
            deny: kinds(|reply| reply.deny()),
        }
    }

    fn decode(&self, name: &str, input: &str) -> Result<Event, DecodeError> {
        let hook = HOOKS.iter().find(|hook| hook.name == name).ok_or_else(|| {
            DecodeError::UnknownHook {
                agent: self.name(),
                hook: name.to_owned(),
            }
        })?;
        let invalid = |reason: String| DecodeError::Invalid {
            hook: name.to_owned(),
            reason,
        };
        let value: Value = serde_json::from_str(input).map_err(|e| invalid(e.to_string()))?;
        let input = value
            .as_object()
            .ok_or_else(|| invalid("not a JSON object".into()))?;
        if let Some(given) = text(input, "hook_event_name")
            && given != name
        {
            return Err(invalid(format!("hook_event_name is {given}")));
        }
        let cwd = text(input, "cwd").ok_or_else(|| invalid("no cwd".into()))?;
        if !cwd.starts_with('/') {
            return Err(invalid(format!("cwd {cwd:?} is not absolute")));
        }
        let mut event = Event {
            kind: hook.kind,
            agent: self.name().to_owned(),
            cwd: cwd.to_owned(),
            session: text(input, "session_id").map(str::to_owned),
            turn: None,
            tool: None,
            prompt: None,
            last_message: None,
        };
        hook.read
            .read(input, &self.tools, &mut event)
            .map_err(invalid)?;
        Ok(event)
    }

    fn encode(&self, event: &Event, answer: &Answer) -> Output {
        let hook = Self::hook(event.kind);
        let mut out = Out::default();
        if let Some(decision) = answer.decision {
            hook.reply.decide(hook.name, decision, answer, &mut out);
        }
        if !answer.context.is_empty() {
            if hook.reply.context() {
                out.specific.insert(
                    "additionalContext".into(),
                    answer.context.join("\n\n").into(),
                );
            } else {
                out.diagnostics
                    .push(format!("Claude Code takes no context on {}", hook.name));
            }
        }
        if !out.specific.is_empty() {
            out.specific
                .insert("hookEventName".into(), hook.name.into());
            out.top
                .insert("hookSpecificOutput".into(), Value::Object(out.specific));
        }
        Output {
            stdout: if out.top.is_empty() {
                String::new()
            } else {
                Value::Object(out.top).to_string()
            },
            exit_code: 0,
            diagnostics: out.diagnostics,
        }
    }
}
