//! The hooks akhook reads nothing more from than what every hook gets:
//! SessionStart, SessionEnd, SubagentStart, PreCompact, PostCompact and
//! Notification. They take context at most, and no decision.

use akhook_schema::{Answer, Event, Kind};

use crate::{
    Hook,
    types::{
        Notification, PostCompact, PreCompact, Reply, SessionEnd, SessionStart, SubagentStart,
    },
};

impl Hook for SessionStart {
    const NAME: &str = "SessionStart";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::SessionStart)
    }

    /// Context goes to the model at the start of the session.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, true)
    }
}

impl Hook for SubagentStart {
    const NAME: &str = "SubagentStart";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::SubagentStart)
    }

    /// Context goes to the subagent as it starts.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, true)
    }
}

impl Hook for SessionEnd {
    const NAME: &str = "SessionEnd";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::SessionEnd)
    }

    /// Claude Code takes nothing back here.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, false)
    }
}

impl Hook for PreCompact {
    const NAME: &str = "PreCompact";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::CompactBefore)
    }

    /// Claude Code takes nothing back here.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, false)
    }
}

impl Hook for PostCompact {
    const NAME: &str = "PostCompact";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::CompactAfter)
    }

    /// Claude Code takes nothing back here.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, false)
    }
}

impl Hook for Notification {
    const NAME: &str = "Notification";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::Notification)
    }

    /// Claude Code takes nothing back here.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, false)
    }
}
