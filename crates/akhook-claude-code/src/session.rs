//! The session's hooks: SessionStart and SubagentStart (a session, or a
//! subagent, starts; the event's scope tells which), SessionEnd,
//! PreCompact and PostCompact.

use akhook_schema::{Answer, Event, Moment};

use crate::{
    Hook,
    types::{PostCompact, PreCompact, Reply, SessionEnd, SessionStart, SubagentStart},
};

impl Hook for SessionStart {
    const NAME: &str = "SessionStart";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::SessionBefore)
    }

    /// Context goes to the model as the session starts.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, true)
    }
}

impl Hook for SubagentStart {
    const NAME: &str = "SubagentStart";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::SessionBefore)
    }

    /// Context goes to the subagent as it starts.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, true)
    }
}

impl Hook for SessionEnd {
    const NAME: &str = "SessionEnd";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::SessionAfter)
    }

    /// Claude Code takes nothing back here.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, false)
    }
}

impl Hook for PreCompact {
    const NAME: &str = "PreCompact";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::CompactBefore)
    }

    /// On a deny Claude Code does not compact.
    fn reply(&self, answer: &Answer) -> Reply {
        let mut reply = Reply::decision_block(Self::NAME, answer, false);
        reply.no_replace(answer);
        reply
    }
}

impl Hook for PostCompact {
    const NAME: &str = "PostCompact";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Moment::CompactAfter)
    }

    /// Claude Code takes nothing back here.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, false)
    }
}
