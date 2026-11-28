//! Stop and SubagentStop.

use akhook_schema::{Event, Kind};
use serde::Deserialize;

use crate::types::Common;

#[derive(Debug, Deserialize)]
pub struct Stop {
    #[serde(flatten)]
    pub common: Common,
    #[serde(default)]
    pub last_assistant_message: Option<String>,
}

impl Stop {
    pub fn event(&self, kind: Kind) -> Result<Event, String> {
        let mut event = self.common.event(kind)?;
        event.last_message = self.last_assistant_message.clone();
        Ok(event)
    }
}
