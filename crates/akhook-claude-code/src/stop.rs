//! Stop and SubagentStop.

use akhook_schema::{Answer, Event, Kind};
use serde::Deserialize;

use crate::{
    Hook,
    types::{Common, Reply},
};

/// What the stop hooks get.
#[derive(Debug, Deserialize)]
pub struct Stopping {
    #[serde(flatten)]
    common: Common,
    #[serde(default)]
    last_assistant_message: Option<String>,
}

impl Stopping {
    fn event(&self, kind: Kind) -> Result<Event, String> {
        let mut event = self.common.event(kind)?;
        event.last_message = self.last_assistant_message.clone();
        Ok(event)
    }
}

#[derive(Debug, Deserialize)]
pub struct Stop(Stopping);

impl Hook for Stop {
    const NAME: &str = "Stop";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::Stop)
    }

    /// A deny keeps Claude Code going, with the reason as what to do next.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::block(Self::NAME, answer, false)
    }
}

#[derive(Debug, Deserialize)]
pub struct SubagentStop(Stopping);

impl Hook for SubagentStop {
    const NAME: &str = "SubagentStop";

    fn event(&self) -> Result<Event, String> {
        self.0.event(Kind::SubagentStop)
    }

    /// A deny keeps the subagent going.
    fn reply(&self, answer: &Answer) -> Reply {
        Reply::block(Self::NAME, answer, false)
    }
}
