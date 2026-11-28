//! UserPromptSubmit.

use crate::{
    Call,
    types::{BlockOutput, PromptSubmit},
};

/// A deny keeps the prompt from the model; context goes with it.
pub fn user_prompt_submit(call: &Call, input: PromptSubmit) -> Result<BlockOutput, String> {
    let mut event = input.common.event(call)?;
    event.prompt = Some(input.prompt);
    let answer = call.ask(&event);
    Ok(BlockOutput::new(call.hook, &answer))
}
