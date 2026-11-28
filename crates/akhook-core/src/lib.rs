//! akhook's core. It knows events, rules and how a rule set answers an
//! event; it reads no files, runs no processes and no JavaScript, so it
//! builds for wasm as well as natively.

mod event;
mod rule;

pub use akhook_cond::{Cond, CondError};
pub use event::{Command, Event, EventSchema, File, FileAction, Kind, Tool, ToolKind};
pub use rule::{Answer, Decision, Hit, Outcome, Rule, RuleError, RuleSet};
