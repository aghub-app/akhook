//! Stop and SubagentStop.

use crate::{
    Call,
    types::{BlockOutput, Stop},
};

/// A deny keeps the agent going, with the reason as what to do next.
pub fn stop(call: &Call, input: Stop) -> Result<BlockOutput, String> {
    let mut event = input.common.event(call)?;
    event.last_message = input.last_assistant_message;
    let answer = call.ask(&event);
    Ok(BlockOutput::new(call.hook, &answer))
}
