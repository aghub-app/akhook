//! akhook's data model, the same for every agent: the events agents send,
//! the answers they get, and what each agent can do with an answer.

mod answer;
mod capabilities;
mod event;

pub use answer::{Answer, Decision, Hit};
pub use capabilities::{Capabilities, Effects};
pub use event::{Command, Event, File, FileAction, Moment, Scope, Subagent, Tool, ToolKind, Turn};
