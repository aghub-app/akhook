//! akhook's adapter for Claude Code.
//!
//! Each kind of hook has a module that maps one call of it, from its typed
//! input to its typed output, asking the rules on the way: [`tool`],
//! [`prompt`], [`stop`] and [`session`]. Claude Code's own types are in
//! [`types`]. This file says which module handles which hook and what each
//! hook can carry, reads the input and writes the output.

mod prompt;
mod session;
mod stop;
mod tool;
mod types;

use std::cell::RefCell;

use akhook_agent::{Agent, HookError, Output, Rules, Tools};
use akhook_schema::{Answer, Capabilities, Decision, Event, Kind};
use serde::{Serialize, de::DeserializeOwned};

pub use tool::tools;

/// A Claude Code hook.
pub(crate) struct Hook {
    name: &'static str,
    kind: Kind,
    /// The decisions its output carries.
    decisions: &'static [Decision],
    /// Its output gives the model context.
    context: bool,
    handle: fn(&Call, &str) -> Result<Output, String>,
}

/// One call of a hook.
pub(crate) struct Call<'a> {
    hook: &'static Hook,
    tools: &'a Tools,
    rules: &'a Rules<'a>,
    /// What the rules answered, to tell what the output could not carry.
    answers: RefCell<Vec<Answer>>,
}

impl Call<'_> {
    fn ask(&self, event: &Event) -> Answer {
        let answer = (self.rules)(event);
        self.answers.borrow_mut().push(answer.clone());
        answer
    }
}

/// Reads the hook's input, has the module map it, writes the output.
fn run<I: DeserializeOwned, O: Serialize>(
    call: &Call,
    input: &str,
    handle: fn(&Call, I) -> Result<O, String>,
) -> Result<Output, String> {
    let input = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let output = serde_json::to_value(handle(call, input)?).expect("hook output serializes");
    let empty = output.as_object().is_some_and(|map| map.is_empty());
    Ok(Output {
        stdout: if empty {
            String::new()
        } else {
            output.to_string()
        },
        exit_code: 0,
        diagnostics: call
            .answers
            .borrow()
            .iter()
            .flat_map(|a| call.hook.cannot(a))
            .collect(),
    })
}

impl Hook {
    /// What of the answer the hook's output cannot carry.
    fn cannot(&self, answer: &Answer) -> Vec<String> {
        let mut cannot = Vec::new();
        if let Some(decision) = answer.decision
            && !self.decisions.contains(&decision)
        {
            let decision = serde_json::to_value(decision).expect("decisions serialize");
            cannot.push(format!(
                "Claude Code takes no {} on {}",
                decision.as_str().unwrap_or_default(),
                self.name
            ));
        }
        if !answer.context.is_empty() && !self.context {
            cannot.push(format!("Claude Code takes no context on {}", self.name));
        }
        cannot
    }
}

const ALL: &[Decision] = &[Decision::Allow, Decision::Ask, Decision::Deny];
const DENY: &[Decision] = &[Decision::Deny];
const NONE: &[Decision] = &[];

const fn hook(
    name: &'static str,
    kind: Kind,
    decisions: &'static [Decision],
    context: bool,
    handle: fn(&Call, &str) -> Result<Output, String>,
) -> Hook {
    Hook {
        name,
        kind,
        decisions,
        context,
        handle,
    }
}

#[rustfmt::skip]
static HOOKS: [Hook; 13] = [
    //    name                  event                decisions context
    hook("PreToolUse",         Kind::ToolBefore,    ALL,  true,  |c, i| run(c, i, tool::pre_tool_use)),
    hook("PostToolUse",        Kind::ToolAfter,     DENY, true,  |c, i| run(c, i, tool::post_tool_use)),
    hook("PostToolUseFailure", Kind::ToolFailed,    NONE, true,  |c, i| run(c, i, tool::post_tool_use_failure)),
    hook("PermissionRequest",  Kind::Permission,    ALL,  false, |c, i| run(c, i, tool::permission_request)),
    hook("UserPromptSubmit",   Kind::Prompt,        DENY, true,  |c, i| run(c, i, prompt::user_prompt_submit)),
    hook("Stop",               Kind::Stop,          DENY, false, |c, i| run(c, i, stop::stop)),
    hook("SubagentStop",       Kind::SubagentStop,  DENY, false, |c, i| run(c, i, stop::stop)),
    hook("SubagentStart",      Kind::SubagentStart, NONE, true,  |c, i| run(c, i, session::session)),
    hook("SessionStart",       Kind::SessionStart,  NONE, true,  |c, i| run(c, i, session::session)),
    hook("SessionEnd",         Kind::SessionEnd,    NONE, false, |c, i| run(c, i, session::session)),
    hook("PreCompact",         Kind::CompactBefore, NONE, false, |c, i| run(c, i, session::session)),
    hook("PostCompact",        Kind::CompactAfter,  NONE, false, |c, i| run(c, i, session::session)),
    hook("Notification",       Kind::Notification,  NONE, false, |c, i| run(c, i, session::session)),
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
            deny: kinds(|hook| hook.decisions.contains(&Decision::Deny)),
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
            answers: RefCell::default(),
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
