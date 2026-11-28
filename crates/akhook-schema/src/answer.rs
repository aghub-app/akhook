use serde::{Deserialize, Serialize};

/// Decisions from the most permissive: the strictest one wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

/// A rule that held, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub rule: String,
    pub decision: Decision,
    pub reason: Option<String>,
}

/// A rule set's answer to an event.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Answer {
    /// The strictest decision of the rules that held; none when no rule
    /// decided.
    pub decision: Option<Decision>,
    /// The rules behind the decision, in rule order.
    pub hits: Vec<Hit>,
    /// Context for the model, in rule order.
    pub context: Vec<String>,
}
