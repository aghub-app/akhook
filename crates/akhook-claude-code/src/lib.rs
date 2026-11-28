//! akhook's adapter for Claude Code.
//!
//! Each kind of hook has a module that handles one call of it, start to
//! end: [`tool`], [`prompt`], [`stop`] and [`session`]. Claude Code's own
//! input and output are in [`types`]. This file says which module handles
//! which hook, and what each hook can carry.

mod output;
mod prompt;
mod session;
mod stop;
mod tool;
mod types;

use akhook_agent::{Agent, HookError, Output, Rules, Tools};
use akhook_schema::{Capabilities, Event, Kind};

pub use tool::tools;

/// A Claude Code hook.
pub(crate) struct Hook {
    name: &'static str,
    kind: Kind,
    /// Its output gives the model context.
    context: bool,
    /// A deny holds Claude Code back.
    deny: bool,
    handle: fn(&Call, &str) -> Result<Output, String>,
}

/// One call of a hook.
pub(crate) struct Call<'a> {
    hook: &'static Hook,
    tools: &'a Tools,
    rules: &'a Rules<'a>,
}

const fn hook(
    name: &'static str,
    kind: Kind,
    context: bool,
    deny: bool,
    handle: fn(&Call, &str) -> Result<Output, String>,
) -> Hook {
    Hook {
        name,
        kind,
        context,
        deny,
        handle,
    }
}

#[rustfmt::skip]
static HOOKS: [Hook; 13] = [
    //    name                  event                 context deny
    hook("PreToolUse",         Kind::ToolBefore,     true,  true,  tool::pre_tool_use),
    hook("PostToolUse",        Kind::ToolAfter,      true,  true,  tool::post_tool_use),
    hook("PostToolUseFailure", Kind::ToolFailed,     true,  false, tool::post_tool_use_failure),
    hook("PermissionRequest",  Kind::Permission,     false, true,  tool::permission_request),
    hook("UserPromptSubmit",   Kind::Prompt,         true,  true,  prompt::user_prompt_submit),
    hook("Stop",               Kind::Stop,           false, true,  stop::stop),
    hook("SubagentStop",       Kind::SubagentStop,   false, true,  stop::stop),
    hook("SubagentStart",      Kind::SubagentStart,  true,  false, session::session),
    hook("SessionStart",       Kind::SessionStart,   true,  false, session::session),
    hook("SessionEnd",         Kind::SessionEnd,     false, false, session::session),
    hook("PreCompact",         Kind::CompactBefore,  false, false, session::session),
    hook("PostCompact",        Kind::CompactAfter,   false, false, session::session),
    hook("Notification",       Kind::Notification,   false, false, session::session),
];

pub struct ClaudeCode {
    tools: Tools,
}

impl Default for ClaudeCode {
    fn default() -> Self {
        Self { tools: tools() }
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
}

const NAME: &str = "claude-code";

impl Agent for ClaudeCode {
    fn name(&self) -> &'static str {
        NAME
    }

    fn capabilities(&self) -> Capabilities {
        let kinds =
            |pick: fn(&Hook) -> bool| HOOKS.iter().filter(|h| pick(h)).map(|h| h.kind).collect();
        Capabilities {
            events: HOOKS.iter().map(|hook| hook.kind).collect(),
            ask: true,
            rewrite_input: true,
            replace_output: false,
            context: kinds(|hook| hook.context),
            deny: kinds(|hook| hook.deny),
        }
    }

    fn hook(&self, name: &str, input: &str, rules: &Rules) -> Result<Output, HookError> {
        let hook =
            HOOKS
                .iter()
                .find(|hook| hook.name == name)
                .ok_or_else(|| HookError::UnknownHook {
                    agent: NAME,
                    hook: name.to_owned(),
                })?;
        let call = Call {
            hook,
            tools: &self.tools,
            rules,
        };
        (hook.handle)(&call, input).map_err(|reason| HookError::Invalid {
            hook: name.to_owned(),
            reason,
        })
    }
}

impl types::Common {
    /// The event, with what every hook's input says.
    fn event(&self, call: &Call) -> Result<Event, String> {
        let hook = call.hook.name;
        if let Some(given) = &self.hook_event_name
            && given != hook
        {
            return Err(format!("hook_event_name is {given}"));
        }
        if !self.cwd.starts_with('/') {
            return Err(format!("cwd {:?} is not absolute", self.cwd));
        }
        Ok(Event {
            kind: call.hook.kind,
            agent: NAME.to_owned(),
            cwd: self.cwd.clone(),
            session: self.session_id.clone(),
            turn: None,
            tool: None,
            prompt: None,
            last_message: None,
        })
    }
}
