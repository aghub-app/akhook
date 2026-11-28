//! The session's hooks: SessionStart, SessionEnd, SubagentStart,
//! PreCompact, PostCompact and Notification.

use crate::{
    Call,
    types::{ContextOutput, Plain},
};

/// Context where the hook takes it.
pub fn session(call: &Call, input: Plain) -> Result<ContextOutput, String> {
    let answer = call.ask(&input.common.event(call)?);
    Ok(ContextOutput::new(call.hook, &answer))
}
