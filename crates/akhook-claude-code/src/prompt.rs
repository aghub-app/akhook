//! UserPromptSubmit.

use akhook_schema::{Event, Kind};
use serde::Deserialize;

use crate::types::Common;

#[derive(Debug, Deserialize)]
pub struct Prompt {
    #[serde(flatten)]
    pub common: Common,
    pub prompt: String,
}

impl Prompt {
    pub fn event(&self) -> Result<Event, String> {
        let mut event = self.common.event(Kind::Prompt)?;
        event.prompt = Some(self.prompt.clone());
        Ok(event)
    }
}
