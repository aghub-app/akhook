//! `session.experimental.idle`: a session, or a subagent's, finished its
//! work and is about to go idle; the end of a turn.

use akhook_agent::reason;
use akhook_schema::{Answer, Decision, Event, Moment, Turn};

use crate::{
    Hook,
    types::{Idle, Reply, decision_name},
};

impl Hook for Idle {
    const NAME: &str = "session.experimental.idle";

    fn event(&self) -> Result<Event, String> {
        let mut event = self.session.event(Moment::TurnAfter);
        event.turn = Some(Turn {
            message: self.message.clone(),
            continued: self.continued,
            ..Turn::default()
        });
        Ok(event)
    }

    /// On a deny the plugin admits the reason as a synthetic message, so the
    /// session goes on with it instead of going idle.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::context(Self::NAME, answer, false);
        match answer.decision {
            None => {}
            Some(Decision::Deny) => reply.applied.continue_with = Some(reason(answer)),
            Some(decision) => reply.cannot(decision_name(decision)),
        }
        reply.no_replace(answer);
        reply
    }
}
