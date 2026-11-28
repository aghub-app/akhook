//! Stop and SubagentStop.

use akhook_schema::{Answer, Event};

use crate::{
    Convert, Cx,
    types::{BlockOutput, Stop},
};

pub struct StopHook;

impl Convert for StopHook {
    type Input = Stop;
    type Output = BlockOutput;

    fn event(cx: &Cx, input: &Stop) -> Result<Event, String> {
        let mut event = input.common.event(cx)?;
        event.last_message = input.last_assistant_message.clone();
        Ok(event)
    }

    /// A deny keeps the agent going, with the reason as what to do next.
    fn output(cx: &Cx, _: &Stop, answer: &Answer) -> BlockOutput {
        BlockOutput::new(cx.hook, answer)
    }
}
