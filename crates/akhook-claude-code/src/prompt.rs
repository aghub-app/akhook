//! UserPromptSubmit.

use akhook_schema::{Answer, Event, Moment, Turn};

use crate::{
    Hook,
    types::{Reply, UserPromptSubmit},
};

impl Hook for UserPromptSubmit {
    const NAME: &str = "UserPromptSubmit";

    fn event(&self) -> Result<Event, String> {
        let mut event = self.common.event(Moment::TurnBefore)?;
        event.turn = Some(Turn {
            prompt: Some(self.prompt.clone()),
            ..Turn::default()
        });
        Ok(event)
    }

    /// On a deny Claude Code drops the prompt, so the model never sees it,
    /// and shows the user the reason. Context goes to the model with the
    /// prompt.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::decision_block(Self::NAME, answer, true);
        reply.no_replace(answer);
        reply
    }
}
