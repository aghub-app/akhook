//! UserPromptSubmit.

use akhook_schema::{Answer, Event, Kind};
use serde::Deserialize;

use crate::{
    Hook,
    types::{Common, Reply},
};

#[derive(Debug, Deserialize)]
pub struct UserPromptSubmit {
    #[serde(flatten)]
    common: Common,
    prompt: String,
}

impl Hook for UserPromptSubmit {
    const NAME: &str = "UserPromptSubmit";

    fn event(&self) -> Result<Event, String> {
        let mut event = self.common.event(Kind::Prompt)?;
        event.prompt = Some(self.prompt.clone());
        Ok(event)
    }

    /// A deny keeps the prompt from the model; context goes with it.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::block(Self::NAME, answer, true)
    }
}
