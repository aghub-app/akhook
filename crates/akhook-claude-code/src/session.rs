//! The session's hooks: SessionStart, SessionEnd, SubagentStart,
//! PreCompact, PostCompact and Notification.

use akhook_schema::{Answer, Event};

use crate::{
    Convert, Cx,
    types::{ContextOutput, Plain},
};

pub struct Session;

impl Convert for Session {
    type Input = Plain;
    type Output = ContextOutput;

    fn event(cx: &Cx, input: &Plain) -> Result<Event, String> {
        input.common.event(cx)
    }

    /// Context where the hook takes it.
    fn output(cx: &Cx, _: &Plain, answer: &Answer) -> ContextOutput {
        ContextOutput::new(cx.hook, answer)
    }
}
