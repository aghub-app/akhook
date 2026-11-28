use serde::{Deserialize, Serialize};

use crate::Kind;

/// What an agent can do with an answer. What it cannot do is lowered to
/// what it can, or dropped with a diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Capabilities {
    /// The events it sends.
    pub events: Vec<Kind>,
    /// It asks the user about a tool call when told to.
    pub ask: bool,
    /// It runs a tool call with rewritten input.
    pub rewrite_input: bool,
    /// It shows the model a replaced tool result.
    pub replace_output: bool,
    /// The events on which it gives the model context.
    pub context: Vec<Kind>,
    /// The events on which a deny holds the agent back.
    pub deny: Vec<Kind>,
}
