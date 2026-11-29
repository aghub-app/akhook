use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Decision, Moment};

/// What an agent can do with an answer, moment by moment. A moment it does
/// not list, it never sends.
///
/// Adapters carry what they can at reply time and drop the rest with a
/// diagnostic; they do not need this. It is for hosts and other clients
/// that must know ahead of a call: to warn when a rule set uses an effect
/// an agent never carries, to register only the hooks some rule uses, or to
/// take over an effect the agent lacks (a host asking the user itself).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct Capabilities(pub BTreeMap<Moment, Effects>);

/// What an answer can do at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, optional_fields)]
pub struct Effects {
    /// The decisions it carries.
    pub decide: Vec<Decision>,
    /// It gives the model context.
    pub context: bool,
    /// It takes a replacement.
    pub replace: bool,
}
