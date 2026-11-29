//! The session's hooks: `session.start` (a session, or a subagent's, gets
//! its first prompt) and `session.compaction`.

use akhook_schema::{Answer, Event, Moment};

use crate::{
    Hook,
    types::{Compaction, Reply, SessionStart},
};

impl Hook for SessionStart {
    const NAME: &str = "session.start";

    fn event(&self) -> Result<Event, String> {
        Ok(self.0.event(Moment::SessionBefore))
    }

    /// Context goes to the model with every request of the session.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, true)
    }
}

impl Hook for Compaction {
    const NAME: &str = "session.compaction";

    fn event(&self) -> Result<Event, String> {
        Ok(self.0.event(Moment::CompactBefore))
    }

    /// Context goes to the model that writes the compaction's summary.
    /// OpenCode cannot keep a compaction from happening.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, true)
    }
}
