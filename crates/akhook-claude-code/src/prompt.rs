//! UserPromptSubmit.

use akhook_schema::{Answer, Event};

use crate::{
    Convert, Cx,
    types::{BlockOutput, PromptSubmit},
};

pub struct UserPromptSubmit;

impl Convert for UserPromptSubmit {
    type Input = PromptSubmit;
    type Output = BlockOutput;

    fn event(cx: &Cx, input: &PromptSubmit) -> Result<Event, String> {
        let mut event = input.common.event(cx)?;
        event.prompt = Some(input.prompt.clone());
        Ok(event)
    }

    /// A deny keeps the prompt from the model; context goes with it.
    fn output(cx: &Cx, _: &PromptSubmit, answer: &Answer) -> BlockOutput {
        BlockOutput::new(cx.hook, answer)
    }
}
