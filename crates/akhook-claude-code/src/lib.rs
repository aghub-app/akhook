//! akhook's adapter for Claude Code.
//!
//! Each kind of hook has a module of type conversions, its input into an
//! event and an answer into its output: [`tool`], [`prompt`], [`stop`] and
//! [`session`]. Claude Code's own types are in [`types`]. This file says
//! which conversions each hook uses and what it can carry, and runs a call:
//! read, convert, ask the rules, convert back, write.

mod prompt;
mod session;
mod stop;
mod tool;
mod types;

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
    run: Run,
}

type Run = fn(&Cx, &str, &Rules) -> Result<Output, String>;

/// What a conversion may need besides the input.
pub(crate) struct Cx<'a> {
    hook: &'static Hook,
    tools: &'a Tools,
}

/// A hook's conversions: its input into an event, an answer into its
/// output. The rules are asked in between, here and nowhere else.
pub(crate) trait Convert {
    type Input: DeserializeOwned;
    type Output: Serialize;

    fn event(cx: &Cx, input: &Self::Input) -> Result<Event, String>;

    fn output(cx: &Cx, input: &Self::Input, answer: &Answer) -> Self::Output;
}

/// One call of a hook: read the input, convert it, ask the rules, convert
/// the answer, write the output.
fn run<H: Convert>(cx: &Cx, input: &str, rules: &Rules) -> Result<Output, String> {
    let input: H::Input = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let event = H::event(cx, &input)?;
    let answer = rules(&event);
    let output =
        serde_json::to_value(H::output(cx, &input, &answer)).expect("hook output serializes");
    let empty = output.as_object().is_some_and(|map| map.is_empty());
    Ok(Output {
        stdout: if empty {
            String::new()
        } else {
            output.to_string()
        },
        exit_code: 0,
        diagnostics: cx.hook.cannot(&answer),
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
    run: Run,
) -> Hook {
    Hook {
        name,
        kind,
        decisions,
        context,
        run,
    }
}

#[rustfmt::skip]
static HOOKS: [Hook; 13] = [
    //    name                  event                decisions context
    hook("PreToolUse",         Kind::ToolBefore,    ALL,  true,  run::<tool::PreToolUse>),
    hook("PostToolUse",        Kind::ToolAfter,     DENY, true,  run::<tool::PostToolUse>),
    hook("PostToolUseFailure", Kind::ToolFailed,    NONE, true,  run::<tool::PostToolUseFailure>),
    hook("PermissionRequest",  Kind::Permission,    ALL,  false, run::<tool::PermissionRequest>),
    hook("UserPromptSubmit",   Kind::Prompt,        DENY, true,  run::<prompt::UserPromptSubmit>),
    hook("Stop",               Kind::Stop,          DENY, false, run::<stop::StopHook>),
    hook("SubagentStop",       Kind::SubagentStop,  DENY, false, run::<stop::StopHook>),
    hook("SubagentStart",      Kind::SubagentStart, NONE, true,  run::<session::Session>),
    hook("SessionStart",       Kind::SessionStart,  NONE, true,  run::<session::Session>),
    hook("SessionEnd",         Kind::SessionEnd,    NONE, false, run::<session::Session>),
    hook("PreCompact",         Kind::CompactBefore, NONE, false, run::<session::Session>),
    hook("PostCompact",        Kind::CompactAfter,  NONE, false, run::<session::Session>),
    hook("Notification",       Kind::Notification,  NONE, false, run::<session::Session>),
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
        let cx = Cx {
            hook,
            tools: &self.tools,
        };
        (hook.run)(&cx, input, rules).map_err(|reason| HookError::Invalid {
            hook: name.to_owned(),
            reason,
        })
    }
}

impl types::Common {
    /// The event, with what every hook's input says.
    fn event(&self, cx: &Cx) -> Result<Event, String> {
        let hook = cx.hook.name;
        if let Some(given) = &self.hook_event_name
            && given != hook
        {
            return Err(format!("hook_event_name is {given}"));
        }
        if !self.cwd.starts_with('/') {
            return Err(format!("cwd {:?} is not absolute", self.cwd));
        }
        Ok(Event {
            kind: cx.hook.kind,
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
