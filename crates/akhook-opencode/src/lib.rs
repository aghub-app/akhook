//! akhook's adapter for OpenCode.
//!
//! OpenCode has no command hooks, only JS plugins: [`PLUGIN`] forwards each
//! plugin hook's event to akhook and applies what comes back. OpenCode's
//! own types, what the plugin forwards and what it applies, are in
//! [`types`]. What akhook makes of a hook, the event in its input and its
//! reply to an answer, is in the module for its kind of hook: [`tool`],
//! [`prompt`], [`idle`], [`session`].

mod idle;
mod prompt;
mod session;
mod tool;
mod types;

use akhook_agent::{Agent, Call, HookError, Output};
use akhook_schema::{Answer, Capabilities, Decision, Effects, Event, Moment};
use serde::de::DeserializeOwned;

use types::Reply;

/// The OpenCode plugin that forwards its hooks to akhook (OpenCode 2's
/// plugin API): `.opencode/plugins/akhook/index.js` in a project.
pub const PLUGIN: &str = include_str!("../plugin/akhook.js");

/// An OpenCode hook, as the plugin forwards it.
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

pub struct OpenCode;

const NAME: &str = "opencode";

impl Agent for OpenCode {
    fn name(&self) -> &'static str {
        NAME
    }

    /// OpenCode has no hook at a session's end or after a compaction, so it
    /// never sends `session.after` or `compact.after`.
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
                (TurnBefore, effects(&[Deny], true, false)),
                (TurnAfter, effects(&[Deny], false, false)),
                (ToolBefore, effects(&[Allow, Ask, Deny], false, true)),
                (ToolAfter, effects(&[Deny], true, true)),
                (CompactBefore, effects(&[], true, false)),
            ]
            .into(),
        )
    }

    fn hooks(&self) -> &'static [&'static str] {
        &[
            types::ExecuteBefore::NAME,
            types::ExecuteAfter::NAME,
            types::SessionStart::NAME,
            types::Prompt::NAME,
            types::Compaction::NAME,
            types::Idle::NAME,
        ]
    }

    fn receive(&self, hook: &str, stdin: &str) -> Result<Box<dyn Call>, HookError> {
        let received = match hook {
            types::ExecuteBefore::NAME => receive::<types::ExecuteBefore>(stdin),
            types::ExecuteAfter::NAME => receive::<types::ExecuteAfter>(stdin),
            types::SessionStart::NAME => receive::<types::SessionStart>(stdin),
            types::Prompt::NAME => receive::<types::Prompt>(stdin),
            types::Compaction::NAME => receive::<types::Compaction>(stdin),
            types::Idle::NAME => receive::<types::Idle>(stdin),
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
