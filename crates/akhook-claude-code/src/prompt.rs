//! UserPromptSubmit.

use akhook_agent::Output;

use crate::{
    Call,
    output::Writer,
    types::{PromptSubmit, parse},
};

/// A deny keeps the prompt from the model; context goes with it.
pub fn user_prompt_submit(call: &Call, input: &str) -> Result<Output, String> {
    let input: PromptSubmit = parse(input)?;
    let mut event = input.common.event(call)?;
    event.prompt = Some(input.prompt);
    let answer = (call.rules)(&event);
    let mut out = Writer::new(call.hook);
    out.block(&answer);
    out.context(&answer);
    Ok(out.finish())
}
