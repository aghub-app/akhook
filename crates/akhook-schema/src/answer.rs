use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Whether the agent gets past the moment: on a `before`, whether the thing
/// happens; on an `after`, whether what happened stands. From the most
/// permissive: the strictest one wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

/// A rule that held, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, optional_fields)]
pub struct Hit {
    pub rule: String,
    pub decision: Decision,
    pub reason: Option<String>,
}

/// A rule set's answer to an event.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, optional_fields)]
pub struct Answer {
    /// The strictest decision of the rules that held; none when no rule
    /// decided.
    pub decision: Option<Decision>,
    /// The rules behind the decision, in rule order.
    pub hits: Vec<Hit>,
    /// Context for the model, in rule order.
    pub context: Vec<String>,
    /// What to put in place of what the event is about: on a `before`, what
    /// the agent is about to do (a tool's input); on an `after`, what it
    /// did (a tool's output).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace: Option<Value>,
}
