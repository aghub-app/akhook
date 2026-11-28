//! Stop and SubagentStop.

use akhook_agent::Output;

use crate::{
    Call,
    output::Writer,
    types::{Stop, parse},
};

/// A deny keeps the agent going, with the reason as what to do next.
pub fn stop(call: &Call, input: &str) -> Result<Output, String> {
    let input: Stop = parse(input)?;
    let mut event = input.common.event(call)?;
    event.last_message = input.last_assistant_message;
    let answer = (call.rules)(&event);
    let mut out = Writer::new(call.hook);
    out.block(&answer);
    out.context(&answer);
    Ok(out.finish())
}
