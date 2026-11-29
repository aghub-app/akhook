//! Stop and SubagentStop: the end of a turn, in the session or in a
//! subagent (which the event's scope tells).

use akhook_schema::{Answer, Event, Moment, Turn};

use crate::{
    Hook,
    types::{Reply, Stop, Stopping, SubagentStop},
};

impl Stopping {
    fn event(&self) -> Result<Event, String> {
        let mut event = self.common.event(Moment::TurnAfter)?;
        event.turn = Some(Turn {
            message: self.last_assistant_message.clone(),
            continued: self.stop_hook_active,
            ..Turn::default()
        });
        Ok(event)
    }
}

impl Hook for Stop {
    const NAME: &str = "Stop";

    fn event(&self) -> Result<Event, String> {
        self.0.event()
    }

    /// On a deny Codex does not stop: it goes on with the reason as a new
    /// prompt.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::decision_block(Self::NAME, answer, false)
    }
}

impl Hook for SubagentStop {
    const NAME: &str = "SubagentStop";

    fn event(&self) -> Result<Event, String> {
        self.0.event()
    }

    /// On a deny the subagent goes on, with the reason as what to do next.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::decision_block(Self::NAME, answer, false)
    }
}
