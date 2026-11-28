//! The hooks akhook reads nothing more from than what every hook gets:
//! SessionStart, SessionEnd, SubagentStart, PreCompact, PostCompact and
//! Notification. They take context at most, and no decision.

use akhook_schema::{Answer, Event, Kind};
use serde::Deserialize;

use crate::{
    Hook,
    types::{Common, Reply},
};

#[derive(Debug, Deserialize)]
pub struct SessionStart(Common);

impl Hook for SessionStart {
    const NAME: &str = "SessionStart";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::SessionStart)
    }

    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, true)
    }
}

#[derive(Debug, Deserialize)]
pub struct SubagentStart(Common);

impl Hook for SubagentStart {
    const NAME: &str = "SubagentStart";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::SubagentStart)
    }

    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, true)
    }
}

#[derive(Debug, Deserialize)]
pub struct SessionEnd(Common);

impl Hook for SessionEnd {
    const NAME: &str = "SessionEnd";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::SessionEnd)
    }

    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, false)
    }
}

#[derive(Debug, Deserialize)]
pub struct PreCompact(Common);

impl Hook for PreCompact {
    const NAME: &str = "PreCompact";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::CompactBefore)
    }

    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, false)
    }
}

#[derive(Debug, Deserialize)]
pub struct PostCompact(Common);

impl Hook for PostCompact {
    const NAME: &str = "PostCompact";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::CompactAfter)
    }

    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, false)
    }
}

#[derive(Debug, Deserialize)]
pub struct Notification(Common);

impl Hook for Notification {
    const NAME: &str = "Notification";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::Notification)
    }

    fn reply(&self, answer: &Answer) -> Reply {
        Reply::quiet(Self::NAME, answer, false)
    }
}
