//! akhook's core: rules and how a rule set answers an event. It reads no
//! files, runs no processes and no JavaScript, so it builds for wasm as
//! well as natively.

mod fields;
mod rule;

pub use fields::EventFields;
pub use rule::{Js, Matched, Outcome, Rule, RuleSet, Then, merge};
