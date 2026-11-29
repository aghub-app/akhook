//! akhook's adapter for Codex CLI.
//!
//! Codex's own types, each hook's input and the output, are in [`types`].
//! What akhook makes of a hook, the event in its input and its reply to an
//! answer, is in the module for its kind of hook: [`tool`], [`prompt`],
//! [`stop`], [`session`].

mod prompt;
mod session;
mod stop;
mod tool;
mod types;

use akhook_agent::{Agent, Call, HookError, Output};
use akhook_schema::{Answer, Capabilities, Decision, Effects, Event, Moment};
use serde::de::DeserializeOwned;

use types::Reply;

/// A Codex hook: its input, read from stdin.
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

pub struct Codex;

const NAME: &str = "codex";

impl Agent for Codex {
    fn name(&self) -> &'static str {
        NAME
    }

    /// Codex asks nowhere: PreToolUse refuses an ask.
    fn capabilities(&self) -> Capabilities {
        use Decision::*;
        use Moment::*;
        let effects = |decide: &[Decision], context, replace| Effects {
            decide: decide.to_vec(),
            context,
            replace,
        };
        Capabilities(
            [
                (SessionBefore, effects(&[], true, false)),
                (SessionAfter, effects(&[], false, false)),
                (TurnBefore, effects(&[Deny], true, false)),
                (TurnAfter, effects(&[Deny], false, false)),
                (ToolBefore, effects(&[Allow, Deny], true, true)),
                (ToolAfter, effects(&[Deny], true, false)),
                (CompactBefore, effects(&[Deny], false, false)),
                (CompactAfter, effects(&[], false, false)),
            ]
            .into(),
        )
    }

    fn hooks(&self) -> &'static [&'static str] {
        &[
            types::PreToolUse::NAME,
            types::PermissionRequest::NAME,
            types::PostToolUse::NAME,
            types::UserPromptSubmit::NAME,
            types::Stop::NAME,
            types::SubagentStop::NAME,
            types::SessionStart::NAME,
            types::SubagentStart::NAME,
            types::SessionEnd::NAME,
            types::PreCompact::NAME,
            types::PostCompact::NAME,
        ]
    }

    fn receive(&self, hook: &str, stdin: &str) -> Result<Box<dyn Call>, HookError> {
        let received = match hook {
            types::PreToolUse::NAME => receive::<types::PreToolUse>(stdin),
            types::PermissionRequest::NAME => receive::<types::PermissionRequest>(stdin),
            types::PostToolUse::NAME => receive::<types::PostToolUse>(stdin),
            types::UserPromptSubmit::NAME => receive::<types::UserPromptSubmit>(stdin),
            types::Stop::NAME => receive::<types::Stop>(stdin),
            types::SubagentStop::NAME => receive::<types::SubagentStop>(stdin),
            types::SessionStart::NAME => receive::<types::SessionStart>(stdin),
            types::SubagentStart::NAME => receive::<types::SubagentStart>(stdin),
            types::SessionEnd::NAME => receive::<types::SessionEnd>(stdin),
            types::PreCompact::NAME => receive::<types::PreCompact>(stdin),
            types::PostCompact::NAME => receive::<types::PostCompact>(stdin),
            // PreModelRequest, PostModelRequest and Interrupt only observe.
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
