//! UserPromptSubmit.

use akhook_schema::{Answer, Event, Kind};

use crate::{
    Hook,
    types::{Reply, UserPromptSubmit},
};

impl Hook for UserPromptSubmit {
    const NAME: &str = "UserPromptSubmit";

    fn event(&self) -> Result<Event, String> {
        let mut event = self.common.event(Kind::Prompt)?;
        event.prompt = Some(self.prompt.clone());
        Ok(event)
    }

    /// On a deny Claude Code drops the prompt, so the model never sees it,
    /// and shows the user the reason. Context goes to the model with the
    /// prompt.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::decision_block(Self::NAME, answer, true)
    }
}
