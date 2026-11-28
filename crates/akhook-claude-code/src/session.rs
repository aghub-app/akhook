//! The session's hooks: SessionStart, SessionEnd, SubagentStart,
//! PreCompact, PostCompact and Notification.

use akhook_agent::Output;

use crate::{
    Call,
    output::Writer,
    types::{Plain, parse},
};

/// Context where the hook takes it; no decision.
pub fn session(call: &Call, input: &str) -> Result<Output, String> {
    let input: Plain = parse(input)?;
    let answer = (call.rules)(&input.common.event(call)?);
    let mut out = Writer::new(call.hook);
    out.no_decision(&answer);
    out.context(&answer);
    Ok(out.finish())
}
