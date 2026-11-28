use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Decision, Moment};

/// What an agent can do with an answer, moment by moment. A moment it does
/// not list, it never sends.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Capabilities(pub BTreeMap<Moment, Effects>);

/// What an answer can do at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Effects {
    /// The decisions it carries.
    pub decide: Vec<Decision>,
    /// It gives the model context.
    pub context: bool,
    /// It takes a replacement.
    pub replace: bool,
}
