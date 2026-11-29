//! `session.prompt`: the user submitted a prompt.

use akhook_agent::reason;
use akhook_schema::{Answer, Decision, Event, Moment, Turn};

use crate::{
    Hook,
    types::{Prompt, Reply, decision_name},
};

impl Hook for Prompt {
    const NAME: &str = "session.prompt";

    fn event(&self) -> Result<Event, String> {
        let mut event = self.session.event(Moment::TurnBefore);
        event.turn = Some(Turn {
            prompt: Some(self.prompt.text.clone()),
            ..Turn::default()
        });
        Ok(event)
    }

    /// On a deny the plugin throws, so OpenCode does not admit the prompt
    /// and shows the reason. Context goes to the model with every request
    /// from this prompt on.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::context(Self::NAME, answer, true);
        match answer.decision {
            None => {}
            Some(Decision::Deny) => reply.applied.deny = Some(reason(answer)),
            Some(decision) => reply.cannot(decision_name(decision)),
        }
        reply.no_replace(answer);
        reply
    }
}
