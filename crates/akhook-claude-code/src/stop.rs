//! Stop and SubagentStop.

use akhook_schema::{Answer, Event, Kind};

use crate::{
    Hook,
    types::{Reply, Stop, Stopping, SubagentStop},
};

impl Stopping {
    fn event(&self, kind: Kind) -> Result<Event, String> {
        let mut event = self.common.event(kind)?;
        event.last_message = self.last_assistant_message.clone();
        Ok(event)
    }
}

impl Hook for Stop {
    const NAME: &str = "Stop";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::Stop)
    }

    /// On a deny Claude Code does not stop: it goes on, with the reason as
    /// what to do next.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::decision_block(Self::NAME, answer, false)
    }
}

impl Hook for SubagentStop {
    const NAME: &str = "SubagentStop";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::SubagentStop)
    }

    /// On a deny the subagent does not stop: it goes on, with the reason as
    /// what to do next.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::decision_block(Self::NAME, answer, false)
    }
}
